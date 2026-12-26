//! Decoded audio for MP3 karaoke songs.
//!
//! The karaoke MP3s carry a stereo mix whose vocal sits on one side. The
//! player asks for the left or right side (Melody off/on), so this module
//! always produces stereo frames and the caller picks a side; the file is
//! resampled when the output device runs at a different rate.
//!
//! Key and speed changes use WSOLA, a time-domain overlap-add stretcher that
//! keeps bass attacks tight. The key is changed by resampling (like a tape
//! speed change) and WSOLA restores the original duration.

use std::num::{NonZeroU16, NonZeroU32};
use std::path::Path;

use anyhow::{Context, Result, bail};
use symphonia::core::audio::{Channels, SampleBuffer, SignalSpec};
use symphonia::core::codecs::{Decoder, DecoderOptions};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use symphonia::core::units::TimeBase;
use wsola::{Config, TimeStretch};

/// Frames of stereo input fed to WSOLA per short look-ahead block. Small
/// blocks keep the WSOLA input backlog (and therefore key/BPM change latency)
/// bounded instead of accumulating decoded audio ahead of the output.
const FEED_BLOCK: usize = 512;
/// WSOLA frame tuning for music (milliseconds).
const HOP_MS: f32 = 15.0;
const SEARCH_MS: f32 = 12.0;

/// One decoded audio track, played synchronously from the audio callback.
pub struct MediaSource {
    reader: Box<dyn FormatReader>,
    decoder: Box<dyn Decoder>,
    track_id: u32,
    /// Sample rate of the file (may change after a seek).
    source_rate: u32,
    /// Sample rate of the output device.
    output_rate: u32,
    /// Reusable decode buffer; avoids allocating a SampleBuffer per packet in
    /// the audio callback.
    sample_buf: Option<SampleBuffer<f32>>,
    sample_capacity: usize,
    /// Interleaved stereo frames that have not been played yet.
    queue: Vec<f32>,
    /// Fractional read position in `queue`, measured in frames.
    position: f64,
    eof: bool,
    /// Pitch shift in semitones (0 = the file's own key).
    pitch_semitones: f32,
    /// Pitch multiplier currently applied to the WSOLA output cursor.
    pitch_factor: f64,
    /// Pitch multiplier new WSOLA output must be stretched for.
    pitch_target: f64,
    /// Pending output-cursor pitch switches: (processed frame, multiplier).
    /// A key change applies to the final output resampler at the boundary of
    /// frames already generated at the previous tempo.
    pitch_switches: Vec<(usize, f64)>,
    /// Playback speed requested by the transport (1.0 = normal).
    speed: f64,
    /// Tempo actually sent to WSOLA (speed / pitch_target).
    tempo: f32,
    /// Song time consumed per output second (tempo * pitch_target).
    content_speed: f64,
    /// Exact song time consumed by the frames returned by [`Self::read`],
    /// in microseconds. This includes switch/transition points, so a caller
    /// can drive a MIDI clock from the audio without accumulating block
    /// rounding.
    content_time_us: f64,
    /// Microseconds per output frame.
    us_per_output_frame: f64,
    stretch: TimeStretch,
    /// Reusable interleaved input block.
    input: Vec<f32>,
    /// Output buffer for one WSOLA pull (aligned to its minimum size).
    pull_buf: Vec<f32>,
    /// WSOLA output frames (output rate, original pitch), waiting to be
    /// resampled by `pitch_factor` into final output.
    processed: Vec<f32>,
    /// Fractional read position in `processed`, measured in frames.
    processed_position: f64,
    /// Content speed of the frames currently sitting in `processed`. A rate
    /// change affects new pulls only; the old buffered frames must still be
    /// counted at their own speed.
    processed_speed: f64,
    /// True after the final input block was handed to WSOLA.
    draining: bool,
    /// True when WSOLA has no more output to give.
    exhausted: bool,
    /// True once audio has been read.
    started: bool,
    /// True after the stretcher has been used at least once. Once engaged it
    /// stays engaged until a seek, even when the settings return to neutral:
    /// switching back to the raw path would discard WSOLA's buffered input and
    /// make the song jump ahead.
    stretch_engaged: bool,
    /// One WSOLA hop in output frames.
    hop_frames: usize,
    /// Raw bypass frames of the recent past, used as WSOLA warm-up when the
    /// stretcher is engaged mid-song so the primed window does not start from
    /// silence with a click.
    warmup_history: Vec<f32>,
}

impl MediaSource {
    /// Open `path` and prepare to decode at `output_rate`.
    pub fn open(path: &Path, output_rate: u32) -> Result<Self> {
        // Read the whole file on the UI/loading thread so the audio callback
        // never performs disk I/O. Karaoke MP3s are only a few megabytes; MKG
        // and GTMID audio are already decoded from memory below.
        let data = std::fs::read(path).with_context(|| format!("opening {}", path.display()))?;
        let extension = path
            .extension()
            .and_then(|value| value.to_str())
            .map(|value| value.to_ascii_lowercase())
            .unwrap_or_default();
        let mut start = 0usize;
        if extension == "mp3" {
            // Symphonia's metadata reader cannot handle the non-standard ID3
            // frame sizes some karaoke encoders write, so start the stream
            // after the tag: the MPEG demuxer only needs the audio frames.
            if data.len() >= 10 && &data[..3] == b"ID3" {
                let size = ((data[6] as usize & 0x7F) << 21)
                    | ((data[7] as usize & 0x7F) << 14)
                    | ((data[8] as usize & 0x7F) << 7)
                    | (data[9] as usize & 0x7F);
                start = 10 + size;
            }
            // Skip any padding between the tag and the first MPEG frame: the
            // demuxer resynchronises from the first frame header.
            if let Some(frame) = first_frame(&data, start) {
                start = frame;
            }
            start = start.min(data.len());
        }
        let mut cursor = std::io::Cursor::new(data);
        let _ = std::io::Seek::seek(&mut cursor, std::io::SeekFrom::Start(start as u64));
        let stream = MediaSourceStream::new(Box::new(cursor), Default::default());
        let mut hint = Hint::new();
        if let Some(extension) = path.extension().and_then(|value| value.to_str()) {
            hint.with_extension(extension);
        }
        let probed = symphonia::default::get_probe()
            .format(
                &hint,
                stream,
                &FormatOptions::default(),
                &MetadataOptions::default(),
            )
            .with_context(|| format!("probing the audio in {}", path.display()))?;
        Self::from_reader(probed.format, output_rate)
    }

    /// Open an in-memory Ogg Vorbis track (the MKG audio entry).
    ///
    /// MKG stores the Ogg stream inside its ZIP container, so it is decoded
    /// straight from memory instead of being extracted to a temporary file.
    pub fn open_bytes(bytes: Vec<u8>, output_rate: u32) -> Result<Self> {
        let stream =
            MediaSourceStream::new(Box::new(std::io::Cursor::new(bytes)), Default::default());
        let mut hint = Hint::new();
        hint.with_extension("ogg");
        let probed = symphonia::default::get_probe()
            .format(
                &hint,
                stream,
                &FormatOptions::default(),
                &MetadataOptions::default(),
            )
            .context("probing the MKG audio")?;
        Self::from_reader(probed.format, output_rate)
    }

    fn from_reader(reader: Box<dyn FormatReader>, output_rate: u32) -> Result<Self> {
        // MP4 files can carry a video track before the audio track (and
        // sometimes extra subtitle/data tracks). `default_track()` returns
        // the first track, which would ask the codec registry for a video
        // decoder and fail with "unsupported codec". Pick the first track
        // that actually has a supported audio decoder instead.
        let mut selected = None;
        let mut first_error = None;
        for track in reader.tracks() {
            match symphonia::default::get_codecs()
                .make(&track.codec_params, &DecoderOptions::default())
            {
                Ok(decoder) => {
                    selected = Some((track.id, track.codec_params.sample_rate, decoder));
                    break;
                }
                Err(error) => {
                    if first_error.is_none() {
                        first_error =
                            Some(anyhow::Error::new(error).context("creating the audio decoder"));
                    }
                }
            }
        }
        let (track_id, sample_rate, decoder) = match selected {
            Some(selected) => selected,
            None => {
                if let Some(error) = first_error {
                    return Err(error);
                }
                bail!("the audio file has no track");
            }
        };
        let source_rate = sample_rate.unwrap_or(output_rate).max(1);
        let output_rate = output_rate.max(1);
        let stretch = TimeStretch::with_config(
            NonZeroU32::new(output_rate).expect("output rate"),
            NonZeroU16::new(2).expect("stereo"),
            Config {
                hop_ms: HOP_MS,
                search_ms: SEARCH_MS,
            },
        )
        .map_err(|error| anyhow::anyhow!("creating the time-stretch engine: {error}"))?;
        // One hop of processed output keeps BPM/key changes responsive while
        // WSOLA's look-ahead lives in the stretcher itself.
        let pull_size = stretch.min_output_buff_size();
        let hop_frames = ((output_rate as f32 * HOP_MS / 1000.0).round() as usize).max(1);
        let warmup_history = Vec::with_capacity(hop_frames * 2);
        // Pre-allocate the decode scratch buffer so the first packet does not
        // allocate on the audio thread.
        const PREALLOC_FRAMES: usize = 8_192;
        let sample_buf = Some(SampleBuffer::<f32>::new(
            PREALLOC_FRAMES as u64,
            SignalSpec::new(source_rate, Channels::FRONT_LEFT | Channels::FRONT_RIGHT),
        ));
        Ok(Self {
            reader,
            decoder,
            track_id,
            source_rate,
            output_rate,
            sample_buf,
            sample_capacity: PREALLOC_FRAMES * 2,
            queue: Vec::with_capacity(32_768),
            position: 0.0,
            eof: false,
            pitch_semitones: 0.0,
            pitch_factor: 1.0,
            pitch_target: 1.0,
            pitch_switches: Vec::new(),
            speed: 1.0,
            tempo: 1.0,
            content_speed: 1.0,
            content_time_us: 0.0,
            us_per_output_frame: 1_000_000.0 / output_rate as f64,
            stretch,
            input: vec![0.0; FEED_BLOCK * 2],
            pull_buf: vec![0.0; pull_size],
            processed: Vec::with_capacity(32_768),
            processed_position: 0.0,
            processed_speed: 1.0,
            draining: false,
            exhausted: false,
            started: false,
            stretch_engaged: false,
            hop_frames,
            warmup_history,
        })
    }

    /// Change the key without changing the tempo.
    pub fn set_pitch_semitones(&mut self, semitones: f32) {
        let semitones = if semitones.is_finite() {
            semitones.clamp(-24.0, 24.0)
        } else {
            0.0
        };
        if (semitones - self.pitch_semitones).abs() < 0.0001 {
            return;
        }
        self.pitch_semitones = semitones;
        let factor = 2.0f64.powf(semitones as f64 / 12.0);
        if self.started {
            // Resample WSOLA output at the new rate from the next buffered
            // boundary. The WSOLA input stream stays at the source pitch, so a
            // key change takes effect after at most one short output buffer
            // instead of waiting behind the stretcher look-ahead, and the
            // cursor advances continuously (no fade to silence and no click).
            self.pitch_target = factor;
            self.update_tempo();
            let boundary = self.processed.len() / 2;
            if self
                .pitch_switches
                .last_mut()
                .is_some_and(|last| last.0 == boundary)
            {
                self.pitch_switches.last_mut().unwrap().1 = factor;
            } else {
                self.pitch_switches.push((boundary, factor));
            }
        } else {
            self.pitch_target = factor;
            self.pitch_factor = factor;
            self.update_tempo();
            if !self.dsp_active() {
                self.reset_stretch();
            }
        }
    }

    /// Change the tempo without changing the key.
    pub fn set_speed(&mut self, speed: f64) {
        if speed.is_finite() {
            let speed = speed.clamp(0.1, 10.0);
            if (speed - self.speed).abs() < 0.0001 {
                return;
            }
            self.speed = speed;
            self.update_tempo();
            if !self.dsp_active() {
                self.reset_stretch();
            }
        }
    }

    /// Song time consumed per output second, after WSOLA's own limits.
    pub fn content_speed(&self) -> f64 {
        if self.dsp_active() {
            self.content_speed
        } else {
            1.0
        }
    }

    /// Exact song time, in microseconds, consumed by every frame returned by
    /// [`Self::read`] since the source was opened or last sought.
    ///
    /// A caller that mixes this source with a MIDI timeline can read the value
    /// before and after a block and advance the MIDI by that exact amount.
    /// Unlike multiplying a block by `content_speed`, this stays correct when
    /// a key/tempo change is applied in the middle of a block.
    pub fn content_time_us(&self) -> f64 {
        self.content_time_us
    }

    fn update_tempo(&mut self) {
        let tempo = (self.speed / self.pitch_target) as f32;
        self.tempo = tempo.clamp(wsola::MIN_TEMPO, wsola::MAX_TEMPO);
        self.content_speed = self.tempo as f64 * self.pitch_target;
        self.stretch.set_tempo(self.tempo);
    }

    /// True when the pitch/tempo controls ask for WSOLA processing.
    fn settings_dsp(&self) -> bool {
        (self.pitch_target - 1.0).abs() > 0.0001 || (self.speed - 1.0).abs() > 0.0001
    }

    /// True when WSOLA is currently in the signal path. This stays true after
    /// the controls return to neutral until the next seek: the stretcher holds
    /// buffered source frames, and bypassing it would skip that audio.
    fn dsp_active(&self) -> bool {
        self.settings_dsp() || self.stretch_engaged
    }

    /// Drop the WSOLA history and any buffered processed audio. This is only
    /// safe after seeking the source to a new position.
    fn reset_stretch(&mut self) {
        self.stretch.reset();
        self.processed.clear();
        self.processed_position = 0.0;
        self.pitch_factor = self.pitch_target;
        self.pitch_switches.clear();
        self.processed_speed = self.content_speed();
        self.draining = false;
        self.exhausted = false;
        self.stretch_engaged = false;
        self.warmup_history.clear();
    }

    /// Fill `left`/`right` with the next stereo frames.
    pub fn read(&mut self, left: &mut [f32], right: &mut [f32]) {
        let frames = left.len().min(right.len());
        if frames == 0 {
            return;
        }
        self.started = true;
        if self.settings_dsp() && !self.stretch_engaged {
            self.prime_wsola_from_bypass();
            self.stretch_engaged = true;
        }
        for index in 0..frames {
            // The speed used by this exact frame. Buffered frames keep the
            // rate they were produced at, which can differ from the current
            // setting during a transition. Accumulating per frame prevents
            // the MIDI clock from picking up a permanent offset at each
            // BPM/key change.
            let speed = if self.processed.len() as f64 / 2.0 > self.processed_position {
                self.processed_speed
            } else {
                self.content_speed()
            };
            self.content_time_us += speed * self.us_per_output_frame;
            let (l, r) = self.next_frame();
            left[index] = l;
            right[index] = r;
        }
    }

    /// Produce exactly one stereo frame with the current settings.
    fn next_frame(&mut self) -> (f32, f32) {
        if !self.dsp_active() {
            // Neutral settings bypass the stretcher entirely: no latency and
            // no processing artefacts for normal playback.
            self.processed.clear();
            self.processed_position = 0.0;
            self.pitch_switches.clear();
            self.pitch_factor = self.pitch_target;
            let (left, right) = self.next_source_frame();
            self.warmup_history.push(left);
            self.warmup_history.push(right);
            let keep = self.hop_frames * 2;
            if self.warmup_history.len() > keep * 2 {
                let excess = self.warmup_history.len() - keep;
                self.warmup_history.drain(..excess);
            }
            return (left, right);
        }
        // Apply any key change whose output boundary has been reached.
        while let Some(&(at, factor)) = self.pitch_switches.first() {
            if self.processed_position >= at as f64 {
                self.pitch_factor = factor;
                self.pitch_switches.remove(0);
            } else {
                break;
            }
        }
        let base = self.processed_position.floor() as usize;
        self.fill_processed(base + 2);
        let available = self.processed.len() / 2;
        let (left, right) = if base + 1 < available {
            let fraction = (self.processed_position - base as f64) as f32;
            let l0 = self.processed[base * 2];
            let l1 = self.processed[(base + 1) * 2];
            let r0 = self.processed[base * 2 + 1];
            let r1 = self.processed[(base + 1) * 2 + 1];
            (l0 + (l1 - l0) * fraction, r0 + (r1 - r0) * fraction)
        } else if base < available {
            (self.processed[base * 2], self.processed[base * 2 + 1])
        } else {
            (0.0, 0.0)
        };
        self.processed_position += self.pitch_factor;
        if self.processed_position > 8192.0 {
            let available = self.processed.len() / 2;
            let drop = (self.processed_position.floor() as usize)
                .saturating_sub(1)
                .min(available);
            if drop > 0 {
                self.processed.drain(..drop * 2);
                self.processed_position -= drop as f64;
                for (at, _) in &mut self.pitch_switches {
                    *at = at.saturating_sub(drop);
                }
            } else {
                self.processed_position = available as f64;
            }
        }
        (left, right)
    }

    /// Guess the stereo layout of a karaoke MP3 from a short sample.
    ///
    /// Returns `(stereo, vocal_right)`. A normal stereo mix has decorrelated
    /// channels; a dual-mono karaoke file carries the same instrumental on
    /// both sides with the vocal added to one, so the channels stay very
    /// correlated while one side is a little louder. The caller only uses
    /// this when the file's own metadata did not say.
    pub fn detect_layout(&mut self) -> (bool, bool) {
        // About 0.75 s at 44.1 kHz: long enough to see past an intro.
        const SAMPLE_FRAMES: usize = 32_768;
        let mut left = Vec::with_capacity(SAMPLE_FRAMES);
        let mut right = Vec::with_capacity(SAMPLE_FRAMES);
        for _ in 0..SAMPLE_FRAMES {
            if self.eof {
                break;
            }
            let (l, r) = self.next_source_frame();
            left.push(l);
            right.push(r);
        }
        let layout = classify_layout(&left, &right);
        self.seek(0);
        layout
    }

    /// True once every decoded frame has been played.
    pub fn is_finished(&self) -> bool {
        self.eof && self.processed.len() as f64 / 2.0 <= self.processed_position
    }

    /// Jump to `us` in the file. The caller resets its own position.
    pub fn seek(&mut self, us: u64) {
        let time = TimeBase::new(1, 1_000_000).calc_time(us);
        let result = self.reader.seek(
            SeekMode::Accurate,
            SeekTo::Time {
                time,
                track_id: Some(self.track_id),
            },
        );
        if result.is_err() {
            return;
        }
        self.decoder.reset();
        self.queue.clear();
        self.position = 0.0;
        self.eof = false;
        self.content_time_us = 0.0;
        self.reset_stretch();
    }

    /// Engage WSOLA mid-song without its primed half-window ramp. Feed one
    /// hop of the raw past as pre-roll, then discard the primed hop so steady
    /// output starts at the current playhead without a click or volume dip.
    fn prime_wsola_from_bypass(&mut self) {
        if self.warmup_history.len() < 2 {
            self.warmup_history.clear();
            return;
        }
        let need_frames = self.hop_frames;
        let start_frame = (self.warmup_history.len() / 2).saturating_sub(need_frames);
        let have_frames = self.warmup_history.len() / 2 - start_frame;
        let zero_frames = need_frames - have_frames;
        let mut fed = 0usize;
        while fed < need_frames {
            let chunk = (need_frames - fed).min(FEED_BLOCK);
            for index in 0..chunk {
                let at = fed + index;
                let (left, right) = if at < zero_frames {
                    (0.0, 0.0)
                } else {
                    let history = start_frame + (at - zero_frames);
                    (
                        self.warmup_history[history * 2],
                        self.warmup_history[history * 2 + 1],
                    )
                };
                self.input[index * 2] = left;
                self.input[index * 2 + 1] = right;
            }
            self.stretch.push(&self.input[..chunk * 2]);
            fed += chunk;
        }
        self.warmup_history.clear();
        // Feed current source frames and discard the primed first hop.
        loop {
            match self.stretch.pull(&mut self.pull_buf) {
                Ok(written) if written > 0 => break,
                Err(wsola::Error::NotEnoughInput) if !self.eof => {
                    for frame in 0..FEED_BLOCK {
                        let (left, right) = self.next_source_frame();
                        self.input[frame * 2] = left;
                        self.input[frame * 2 + 1] = right;
                    }
                    self.stretch.push(&self.input);
                }
                _ => break,
            }
        }
    }

    /// Run decoded frames through WSOLA until `processed` has at least
    /// `needed` frames (an absolute frame count, because the output cursor
    /// indexes `processed` fractionally).
    fn fill_processed(&mut self, needed: usize) {
        while self.processed.len() / 2 < needed {
            if self.exhausted {
                break;
            }
            if self.eof && !self.draining {
                self.stretch.set_draining();
                self.draining = true;
            }
            match self.stretch.pull(&mut self.pull_buf) {
                Ok(written) if written > 0 => {
                    self.processed_speed = self.content_speed();
                    self.processed.extend_from_slice(&self.pull_buf[..written]);
                }
                Err(wsola::Error::NotEnoughInput) if !self.eof => {
                    // Push only the next short block. WSOLA keeps just its
                    // needed look-ahead; change latency stays constant even
                    // after repeated key/BPM changes.
                    for frame in 0..FEED_BLOCK {
                        let (l, r) = self.next_source_frame();
                        self.input[frame * 2] = l;
                        self.input[frame * 2 + 1] = r;
                    }
                    self.stretch.push(&self.input);
                }
                _ => {
                    self.exhausted = true;
                }
            }
        }
    }

    /// Next stereo frame after resampling the decoded source to the output
    /// rate (original pitch; key shifting happens after WSOLA).
    fn next_source_frame(&mut self) -> (f32, f32) {
        let step = self.source_rate as f64 / self.output_rate as f64;
        let base = self.position.floor() as usize;
        while base + 1 >= self.queue.len() / 2 && !self.eof {
            self.decode_more();
        }
        let available = self.queue.len() / 2;
        let (left, right) = if base + 1 < available {
            let fraction = (self.position - base as f64) as f32;
            let l0 = self.queue[base * 2];
            let l1 = self.queue[(base + 1) * 2];
            let r0 = self.queue[base * 2 + 1];
            let r1 = self.queue[(base + 1) * 2 + 1];
            (l0 + (l1 - l0) * fraction, r0 + (r1 - r0) * fraction)
        } else if base < available {
            (self.queue[base * 2], self.queue[base * 2 + 1])
        } else {
            self.eof = true;
            // Keep the read cursor on the last decoded frame. Callers such as
            // the MP3 tail watcher and a short GTMID layer keep pulling
            // silence after EOF; letting the cursor run past the queue used to
            // make the trim below drain more samples than the queue holds and
            // panic the audio callback.
            self.position = available as f64;
            (0.0, 0.0)
        };
        self.position += step;
        if self.position > 8192.0 {
            let available = self.queue.len() / 2;
            let drop = (self.position.floor() as usize)
                .saturating_sub(1)
                .min(available);
            if drop > 0 {
                self.queue.drain(..drop * 2);
                self.position -= drop as f64;
            } else {
                self.position = available as f64;
            }
        }
        (left, right)
    }

    fn decode_more(&mut self) {
        loop {
            let packet = match self.reader.next_packet() {
                Ok(packet) => packet,
                Err(SymphoniaError::IoError(error))
                    if error.kind() == std::io::ErrorKind::UnexpectedEof =>
                {
                    self.eof = true;
                    return;
                }
                Err(_) => {
                    self.eof = true;
                    return;
                }
            };
            if packet.track_id() != self.track_id {
                continue;
            }
            match self.decoder.decode(&packet) {
                Ok(decoded) => {
                    let spec = *decoded.spec();
                    let frames = decoded.frames();
                    if frames == 0 {
                        continue;
                    }
                    self.source_rate = spec.rate.max(1);
                    let channels = spec.channels.count().max(1);
                    let needed = frames * channels;
                    if self.sample_capacity < needed {
                        self.sample_buf = Some(SampleBuffer::<f32>::new(frames as u64, spec));
                        self.sample_capacity = needed;
                    }
                    let buffer = self
                        .sample_buf
                        .as_mut()
                        .expect("sample buffer was just allocated");
                    buffer.copy_interleaved_ref(decoded);
                    let samples = buffer.samples();
                    let queue = &mut self.queue;
                    for frame in 0..frames {
                        let base = frame * channels;
                        let left = samples[base];
                        let right = if channels > 1 {
                            samples[base + 1]
                        } else {
                            left
                        };
                        queue.push(left);
                        queue.push(right);
                    }
                    return;
                }
                Err(SymphoniaError::DecodeError(_)) | Err(SymphoniaError::IoError(_)) => continue,
                Err(_) => {
                    self.eof = true;
                    return;
                }
            }
        }
    }
}

/// Decode a one-shot sound effect (WAV, MP3 or OGG) to interleaved stereo
/// frames at `output_rate`.
///
/// The result is cached by the caller. A generous length limit keeps a damaged
/// file from allocating an unbounded amount of memory.
pub fn decode_sound_effect(path: &Path, output_rate: u32) -> Result<Vec<f32>> {
    const MAX_SECONDS: usize = 120;
    let mut source = MediaSource::open(path, output_rate)?;
    let mut left = vec![0.0f32; 2048];
    let mut right = vec![0.0f32; 2048];
    let mut out = Vec::new();
    let max_frames = output_rate.max(1) as usize * MAX_SECONDS;
    while !source.is_finished() {
        source.read(&mut left, &mut right);
        for index in 0..left.len() {
            out.push(left[index]);
            out.push(right[index]);
        }
        if out.len() / 2 > max_frames {
            bail!("sound effect is longer than {MAX_SECONDS} seconds");
        }
    }
    // `read` pads the final block with silence after EOF.
    while out.len() >= 2 && out[out.len() - 1] == 0.0 && out[out.len() - 2] == 0.0 {
        out.truncate(out.len() - 2);
    }
    Ok(out)
}

/// Offset of the first valid MPEG audio frame at or after `from`.
fn first_frame(bytes: &[u8], from: usize) -> Option<usize> {
    let mut pos = from;
    while pos + 4 <= bytes.len() {
        let header = &bytes[pos..pos + 4];
        let version = (header[1] >> 3) & 0x03;
        let layer = (header[1] >> 1) & 0x03;
        let bitrate = (header[2] >> 4) & 0x0F;
        let rate = (header[2] >> 2) & 0x03;
        if header[0] == 0xFF
            && (header[1] & 0xE0) == 0xE0
            && version != 1
            && layer != 0
            && bitrate != 0
            && bitrate != 15
            && rate != 3
        {
            return Some(pos);
        }
        pos += 1;
    }
    None
}

/// Estimate the lyric delay of a dual-mono karaoke file from its first
/// vocal onset.
///
/// The vocal side is compared with the instrumental side, so music before
/// the singing cancels out. The first 20 ms window whose vocal energy is
/// clearly above the file's floor marks the sung onset. Returns
/// `lyric_start_us - onset`, clamped to ±1000 ms, or `None` for an ordinary
/// stereo file or a file without a clear vocal onset. This is a heuristic,
/// not a sample-accurate measurement.
pub fn estimate_vocal_offset_ms(path: &Path, lyric_start_us: u64) -> Result<Option<i32>> {
    // Long enough for an intro; stop early at a clear onset instead of
    // decoding the whole song.
    const MAX_SECONDS: usize = 30;
    let mut media = MediaSource::open(path, 44_100)?;
    let rate = media.output_rate as usize;
    let limit = rate.saturating_mul(MAX_SECONDS);
    let mut left = Vec::with_capacity(limit);
    let mut right = Vec::with_capacity(limit);
    while left.len() < limit && !media.eof {
        let (l, r) = media.next_source_frame();
        left.push(l);
        right.push(r);
    }
    if left.len() < rate / 2 {
        return Ok(None);
    }
    // The layout check only needs the opening seconds.
    let sample = left.len().min(32_768);
    let (stereo, vocal_right) = classify_layout(&left[..sample], &right[..sample]);
    Ok(estimate_offset_from_channels(
        &left,
        &right,
        rate,
        lyric_start_us,
        stereo,
        vocal_right,
    ))
}

/// Pure part of [`estimate_vocal_offset_ms`], usable in tests.
fn estimate_offset_from_channels(
    left: &[f32],
    right: &[f32],
    rate: usize,
    lyric_start_us: u64,
    stereo: bool,
    vocal_right: bool,
) -> Option<i32> {
    if stereo || rate == 0 {
        return None;
    }
    let frames = left.len().min(right.len());
    let window = ((rate as f32 * 0.020).round() as usize).max(1);
    if frames < window * 2 {
        return None;
    }
    // Vocal-only signal: the shared instrumental bed cancels.
    let mut rms = Vec::with_capacity(frames / window + 1);
    let mut max = 0.0f32;
    for start in (0..frames).step_by(window) {
        let end = (start + window).min(frames);
        let mut energy = 0.0f64;
        for index in start..end {
            let diff = if vocal_right {
                right[index] - left[index]
            } else {
                left[index] - right[index]
            };
            energy += (diff as f64) * (diff as f64);
        }
        let value = (energy / (end - start) as f64).sqrt() as f32;
        max = max.max(value);
        rms.push(value);
    }
    if max < 0.002 {
        return None;
    }
    // A low fraction of the loudest vocal keeps a quiet first verse while
    // ignoring codec noise before the singing starts.
    let threshold = (max * 0.08).max(0.002);
    let onset = rms.iter().position(|value| *value >= threshold)?;
    let onset_ms = (onset * window * 1000 / rate) as i64;
    let lyric_ms = (lyric_start_us / 1000) as i64;
    Some((lyric_ms - onset_ms).clamp(-1000, 1000) as i32)
}

/// Classifies a stereo sample as `(stereo, vocal_right)`.
///
/// Ambiguous material keeps the karaoke default (dual-mono, vocal on the
/// right) so a normal song is never accidentally split.
fn classify_layout(left: &[f32], right: &[f32]) -> (bool, bool) {
    let frames = left.len().min(right.len());
    if frames < 64 {
        return (true, true);
    }
    let mut left_energy = 0.0f64;
    let mut right_energy = 0.0f64;
    let mut cross = 0.0f64;
    for index in 0..frames {
        let l = left[index] as f64;
        let r = right[index] as f64;
        left_energy += l * l;
        right_energy += r * r;
        cross += l * r;
    }
    // Below -60 dB in either channel there is nothing to correlate.
    if left_energy < 1e-9 || right_energy < 1e-9 {
        return (true, true);
    }
    let correlation = cross / (left_energy.sqrt() * right_energy.sqrt());
    let ratio_db = 10.0 * (left_energy.max(right_energy) / left_energy.min(right_energy)).log10();
    if correlation < 0.55 {
        // Clearly different material on the two sides: an ordinary stereo mix.
        return (true, true);
    }
    if correlation > 0.75 && ratio_db > 1.2 {
        // Same bed on both sides, one side louder: the vocal side.
        return (false, right_energy > left_energy);
    }
    // Mono-ish or uncertain: keep the karaoke default.
    (false, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_decorrelated_channels_as_stereo() {
        let mut left = Vec::new();
        let mut right = Vec::new();
        for index in 0..4096 {
            let t = index as f32 * 0.01;
            left.push(t.sin() * 0.3);
            right.push((t * 1.7).cos() * 0.3);
        }
        assert_eq!(classify_layout(&left, &right), (true, true));
    }

    #[test]
    fn finds_the_vocal_side_of_a_dual_mono_file() {
        let mut left = Vec::new();
        let mut right = Vec::new();
        for index in 0..4096 {
            let t = index as f32 * 0.01;
            let instrumental = t.sin() * 0.25;
            let vocal = (t * 3.1).sin() * 0.20;
            left.push(instrumental + vocal);
            right.push(instrumental);
        }
        let (stereo, vocal_right) = classify_layout(&left, &right);
        assert!(!stereo, "a dual-mono file must not be treated as stereo");
        assert!(!vocal_right, "the louder (left) side carries the vocal");
    }

    #[test]
    fn identical_channels_keep_the_karaoke_default() {
        let left: Vec<f32> = (0..4096).map(|i| (i as f32 * 0.02).sin() * 0.2).collect();
        let right = left.clone();
        assert_eq!(classify_layout(&left, &right), (false, true));
    }

    #[test]
    fn estimates_the_delay_from_the_first_vocal_onset() {
        let rate = 1_000;
        let mut left = Vec::new();
        let mut right = Vec::new();
        for index in 0..3_000 {
            let t = index as f32 / rate as f32;
            let instrumental = (t * 220.0 * std::f32::consts::TAU).sin() * 0.05;
            let vocal = if index >= 500 {
                (t * 440.0 * std::f32::consts::TAU).sin() * 0.25
            } else {
                0.0
            };
            left.push(instrumental);
            right.push(instrumental + vocal);
        }
        let offset = estimate_offset_from_channels(&left, &right, rate, 800_000, false, true);
        assert_eq!(offset, Some(300));
    }

    #[test]
    fn does_not_estimate_for_an_ordinary_stereo_file() {
        let left = vec![0.2; 2_000];
        let right = vec![0.1; 2_000];
        assert_eq!(
            estimate_offset_from_channels(&left, &right, 1_000, 500_000, true, true),
            None
        );
    }

    #[test]
    fn reading_past_eof_stays_silent_instead_of_panicking() {
        let path =
            std::env::temp_dir().join(format!("dontreecrab-media-eof-{}.wav", std::process::id()));
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: 44_100,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(&path, spec).unwrap();
        for index in 0..2_000 {
            let value = (index as f32 * 0.1).sin() * 8_000.0;
            writer.write_sample(value as i16).unwrap();
            writer.write_sample(value as i16).unwrap();
        }
        writer.finalize().unwrap();

        let mut source = MediaSource::open(&path, 44_100).unwrap();
        let mut left = vec![0.0f32; 256];
        let mut right = vec![0.0f32; 256];
        let mut guard = 0;
        while !source.is_finished() && guard < 100 {
            source.read(&mut left, &mut right);
            guard += 1;
        }
        assert!(source.is_finished());
        let before = source.content_time_us();
        // More than 8192 frames after EOF: this used to drain the queue past
        // its end and panic the audio thread.
        for _ in 0..60 {
            left.fill(1.0);
            right.fill(1.0);
            source.read(&mut left, &mut right);
            assert!(left.iter().chain(right.iter()).all(|sample| *sample == 0.0));
        }
        assert!(source.content_time_us() > before);
        let _ = std::fs::remove_file(&path);
    }
    fn ffmpeg_path() -> Option<std::path::PathBuf> {
        let mut candidates = Vec::new();
        if let Some(value) = std::env::var_os("DONTREECRAB_FFMPEG")
            && !value.is_empty()
        {
            candidates.push(std::path::PathBuf::from(value));
        }
        candidates.push(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/ffmpeg/ffmpeg.exe"),
        );
        if let Ok(cwd) = std::env::current_dir() {
            candidates.push(cwd.join("tools/ffmpeg/ffmpeg.exe"));
        }
        candidates.into_iter().find(|path| path.is_file())
    }

    #[test]
    fn picks_the_aac_audio_track_after_a_video_track_in_mp4() {
        let Some(ffmpeg) = ffmpeg_path() else {
            return;
        };
        let dir = std::env::temp_dir().join(format!(
            "dontreecrab-media-video-aac-{}",
            std::process::id()
        ));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("video-with-aac.mp4");
        let generated = std::process::Command::new(&ffmpeg)
            .args([
                "-y",
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc=size=160x120:rate=10",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=0.5",
                "-t",
                "0.5",
                "-c:v",
                "libopenh264",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
                "-b:a",
                "64k",
                "-shortest",
            ])
            .arg(&path)
            .status()
            .map(|status| status.success())
            .unwrap_or(false);
        if !generated {
            let _ = std::fs::remove_dir_all(&dir);
            return;
        }
        let song = crate::mp4::load_song(&path).unwrap();
        assert_eq!(song.format, crate::model::SourceFormat::Mp4);
        assert!(
            song.has_video,
            "FFmpeg video MP4 was not detected as having video"
        );
        let mut source = MediaSource::open(&path, 44_100).unwrap();
        let mut left = vec![0.0f32; 512];
        let mut right = vec![0.0f32; 512];
        let mut energy = 0.0f32;
        for _ in 0..80 {
            left.fill(0.0);
            right.fill(0.0);
            source.read(&mut left, &mut right);
            energy += left.iter().map(|sample| sample * sample).sum::<f32>();
            if source.is_finished() {
                break;
            }
        }
        assert!(
            energy > 1.0,
            "video+AAC MP4 decoded no audible audio: {energy}"
        );
        // Seeking must also stay on the audio track, not jump to the video.
        source.seek(200_000);
        let mut seeked = 0.0f32;
        for _ in 0..40 {
            left.fill(0.0);
            right.fill(0.0);
            source.read(&mut left, &mut right);
            seeked += left.iter().map(|sample| sample * sample).sum::<f32>();
        }
        assert!(
            seeked > 0.5,
            "seeked video+AAC audio stayed silent: {seeked}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn decodes_aac_audio_from_an_mp4_file() {
        let Some(ffmpeg) = ffmpeg_path() else {
            return;
        };
        let dir =
            std::env::temp_dir().join(format!("dontreecrab-media-aac-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("sample.mp4");
        let generated = std::process::Command::new(&ffmpeg)
            .args([
                "-y",
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=0.5",
                "-c:a",
                "aac",
                "-b:a",
                "64k",
                "-movflags",
                "+faststart",
            ])
            .arg(&path)
            .status()
            .map(|status| status.success())
            .unwrap_or(false);
        if generated {
            let mut source = MediaSource::open(&path, 44_100).unwrap();
            let mut left = vec![0.0f32; 512];
            let mut right = vec![0.0f32; 512];
            let mut energy = 0.0f32;
            for _ in 0..80 {
                left.fill(0.0);
                right.fill(0.0);
                source.read(&mut left, &mut right);
                energy += left.iter().map(|sample| sample * sample).sum::<f32>();
                if source.is_finished() {
                    break;
                }
            }
            assert!(
                energy > 1.0,
                "sample.mp4 decoded no audible AAC audio: {energy}"
            );
            assert!(source.content_time_us() > 300_000.0);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn key_and_speed_changes_stay_continuous_and_prompt() {
        let Some(ffmpeg) = ffmpeg_path() else {
            return;
        };
        let dir = std::env::temp_dir().join(format!(
            "dontreecrab-media-continuity-{}",
            std::process::id()
        ));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("continuity.mp4");
        let generated = std::process::Command::new(&ffmpeg)
            .args([
                "-y",
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=4",
                "-ar",
                "48000",
                "-c:a",
                "aac",
                "-b:a",
                "128k",
            ])
            .arg(&path)
            .status()
            .map(|status| status.success())
            .unwrap_or(false);
        if !generated {
            let _ = std::fs::remove_dir_all(&dir);
            return;
        }
        let rate = 48_000usize;
        let mut source = MediaSource::open(&path, rate as u32).unwrap();
        let mut left = vec![0.0f32; 512];
        let mut right = vec![0.0f32; 512];
        let mut prev = 0.0f32;
        let mut baseline_rms = 0.0f32;
        let mut baseline_delta = 0.0f32;
        let mut min_rms = f32::MAX;
        let mut max_delta = 0.0f32;
        let mut pitch_on = None;
        let mut pitch_off = None;
        let mut speed_settle = None;
        let mut speed_before = 0.0f64;
        let mut speed_after = 0.0f64;
        for block in 0..320 {
            if block == 30 {
                source.set_pitch_semitones(12.0);
            }
            if block == 170 {
                source.set_pitch_semitones(0.0);
            }
            if block == 260 {
                source.set_speed(1.2);
            }
            left.fill(0.0);
            right.fill(0.0);
            source.read(&mut left, &mut right);
            let rms = (left.iter().map(|x| x * x).sum::<f32>() / left.len() as f32).sqrt();
            let mut delta = 0.0f32;
            let mut crossings = 0usize;
            for &sample in &left {
                let difference = (sample - prev).abs();
                if difference > delta {
                    delta = difference;
                }
                if (prev < 0.0) != (sample < 0.0) {
                    crossings += 1;
                }
                prev = sample;
            }
            let frequency = crossings as f64 * rate as f64 / (2.0 * left.len() as f64);
            if block == 20 {
                baseline_rms = rms;
                baseline_delta = delta;
            }
            if block >= 20 {
                min_rms = min_rms.min(rms);
                max_delta = max_delta.max(delta);
            }
            if block > 30 && block <= 36 && pitch_on.is_none() && frequency > 700.0 {
                pitch_on = Some(block - 30);
            }
            if block > 170 && block <= 176 && pitch_off.is_none() && frequency < 550.0 {
                pitch_off = Some(block - 170);
            }
            if block == 264 {
                speed_settle = Some(source.content_time_us());
            }
            if block == 274 {
                speed_before = speed_settle.unwrap();
                speed_after = source.content_time_us();
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
        assert!(
            min_rms >= baseline_rms * 0.85,
            "audio dipped during a change: min {min_rms} vs baseline {baseline_rms}"
        );
        assert!(
            max_delta <= baseline_delta * 3.0,
            "audio clicked during a change: max delta {max_delta} vs baseline {baseline_delta}"
        );
        assert!(
            pitch_on.is_some_and(|blocks| blocks <= 3),
            "pitch-up did not follow within 3 blocks: {pitch_on:?}"
        );
        assert!(
            pitch_off.is_some_and(|blocks| blocks <= 3),
            "pitch-down did not follow within 3 blocks: {pitch_off:?}"
        );
        let expected = 10.0 * 512.0 / rate as f64 * 1.2 * 1_000_000.0;
        assert!(
            (speed_after - speed_before - expected).abs() < 2_000.0,
            "speed change did not take effect: {} us vs expected {expected}",
            speed_after - speed_before
        );
    }
}
