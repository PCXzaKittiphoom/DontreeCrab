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

use std::fs::File;
use std::num::{NonZeroU16, NonZeroU32};
use std::path::Path;

use anyhow::{Context, Result, bail};
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{Decoder, DecoderOptions};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use symphonia::core::units::TimeBase;
use wsola::{Config, TimeStretch};

/// Frames of stereo input handed to WSOLA at a time.
const INPUT_BLOCK: usize = 2048;
/// WSOLA frame tuning for music (milliseconds).
const HOP_MS: f32 = 15.0;
const SEARCH_MS: f32 = 12.0;
/// Fade length around a key/tempo change (about 6 ms at 44.1 kHz).
const CHANGE_FADE: usize = 256;

/// One decoded audio track, played synchronously from the audio callback.
pub struct MediaSource {
    reader: Box<dyn FormatReader>,
    decoder: Box<dyn Decoder>,
    track_id: u32,
    /// Sample rate of the file (may change after a seek).
    source_rate: u32,
    /// Sample rate of the output device.
    output_rate: u32,
    /// Interleaved stereo frames that have not been played yet.
    queue: Vec<f32>,
    /// Fractional read position in `queue`, measured in frames.
    position: f64,
    eof: bool,
    /// Pitch shift in semitones (0 = the file's own key).
    pitch_semitones: f32,
    /// Frequency multiplier for the pitch shift.
    pitch_factor: f64,
    /// Playback speed requested by the transport (1.0 = normal).
    speed: f64,
    /// Tempo actually sent to WSOLA (speed / pitch_factor).
    tempo: f32,
    /// Song time consumed per output second (tempo * pitch_factor).
    content_speed: f64,
    /// Exact song time consumed by the frames returned by [`Self::read`],
    /// in microseconds. This includes fade/switch points, so a caller can
    /// drive a MIDI clock from the audio without accumulating block rounding.
    content_time_us: f64,
    /// Microseconds per output frame.
    us_per_output_frame: f64,
    stretch: TimeStretch,
    /// Reusable interleaved input block.
    input: Vec<f32>,
    /// Output buffer for one WSOLA pull (aligned to its minimum size).
    pull_buf: Vec<f32>,
    /// Processed interleaved stereo frames waiting to be played.
    processed: Vec<f32>,
    /// Read position in `processed`, measured in frames.
    processed_read: usize,
    /// Content speed of the frames currently sitting in `processed`. A rate
    /// change affects new pulls only; the old buffered frames must still be
    /// counted at their own speed.
    processed_speed: f64,
    /// True after the final input block was handed to WSOLA.
    draining: bool,
    /// True when WSOLA has no more output to give.
    exhausted: bool,
    /// True once audio has been read; key/tempo changes before that need no
    /// crossfade.
    started: bool,
    /// True after the stretcher has been used at least once. Once engaged it
    /// stays engaged until a seek, even when the settings return to neutral:
    /// switching back to the raw path would discard WSOLA's buffered input and
    /// make the song jump ahead.
    stretch_engaged: bool,
    /// Key/speed values waiting for the next fade-out to finish.
    pending_pitch: Option<f64>,
    pending_speed: Option<f64>,
    /// 0 = none, 1 = fading out before a change, 2 = fading back in.
    change_phase: u8,
    change_left: usize,
}

impl MediaSource {
    /// Open `path` and prepare to decode at `output_rate`.
    pub fn open(path: &Path, output_rate: u32) -> Result<Self> {
        let mut file = File::open(path).with_context(|| format!("opening {}", path.display()))?;
        let extension = path
            .extension()
            .and_then(|value| value.to_str())
            .map(|value| value.to_ascii_lowercase())
            .unwrap_or_default();
        use std::io::{Read, Seek};
        let mut start = 0u64;
        if extension == "mp3" {
            // Symphonia's metadata reader cannot handle the non-standard ID3
            // frame sizes some karaoke encoders write, so start the stream
            // after the tag: the MPEG demuxer only needs the audio frames.
            let mut header = [0u8; 10];
            if file.read(&mut header).unwrap_or(0) == 10 && &header[..3] == b"ID3" {
                let size = ((header[6] as u64 & 0x7F) << 21)
                    | ((header[7] as u64 & 0x7F) << 14)
                    | ((header[8] as u64 & 0x7F) << 7)
                    | (header[9] as u64 & 0x7F);
                start = 10 + size;
            }
            // Skip any padding between the tag and the first MPEG frame: the
            // demuxer resynchronises from the first frame header.
            let mut probe = vec![0u8; 2 * 1024 * 1024];
            let read = file.read(&mut probe).unwrap_or(0);
            probe.truncate(read);
            if let Some(frame) = first_frame(&probe, start as usize) {
                start = frame as u64;
            }
        }
        let _ = file.seek(std::io::SeekFrom::Start(start));
        let stream = MediaSourceStream::new(Box::new(file), Default::default());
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
        let track = reader
            .default_track()
            .context("the audio file has no track")?;
        let track_id = track.id;
        let source_rate = track.codec_params.sample_rate.unwrap_or(output_rate).max(1);
        let decoder = symphonia::default::get_codecs()
            .make(&track.codec_params, &DecoderOptions::default())
            .context("creating the audio decoder")?;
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
        // A smaller pull buffer keeps a BPM/key change responsive: the old
        // processed output is kept (not discarded) but should not be more than
        // a couple of hops long.
        let pull_size = stretch.min_output_buff_size() * 2;
        Ok(Self {
            reader,
            decoder,
            track_id,
            source_rate,
            output_rate,
            queue: Vec::new(),
            position: 0.0,
            eof: false,
            pitch_semitones: 0.0,
            pitch_factor: 1.0,
            speed: 1.0,
            tempo: 1.0,
            content_speed: 1.0,
            content_time_us: 0.0,
            us_per_output_frame: 1_000_000.0 / output_rate as f64,
            stretch,
            input: vec![0.0; INPUT_BLOCK * 2],
            pull_buf: vec![0.0; pull_size],
            processed: Vec::new(),
            processed_read: 0,
            processed_speed: 1.0,
            draining: false,
            exhausted: false,
            started: false,
            stretch_engaged: false,
            pending_pitch: None,
            pending_speed: None,
            change_phase: 0,
            change_left: 0,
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
            // Fade the old pitch out, switch, fade the new one in; jumping
            // the resampling ratio mid-waveform clicks on sustained notes.
            self.pending_pitch = Some(factor);
            if self.change_phase == 0 {
                self.change_phase = 1;
                self.change_left = CHANGE_FADE;
            }
        } else {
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
            if self.started {
                self.pending_speed = Some(speed);
                if self.change_phase == 0 {
                    self.change_phase = 1;
                    self.change_left = CHANGE_FADE;
                }
            } else {
                self.speed = speed;
                self.update_tempo();
                if !self.dsp_active() {
                    self.reset_stretch();
                }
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
        let tempo = (self.speed / self.pitch_factor) as f32;
        self.tempo = tempo.clamp(wsola::MIN_TEMPO, wsola::MAX_TEMPO);
        self.content_speed = self.tempo as f64 * self.pitch_factor;
        self.stretch.set_tempo(self.tempo);
    }

    /// True when the pitch/tempo controls ask for WSOLA processing.
    fn settings_dsp(&self) -> bool {
        (self.pitch_factor - 1.0).abs() > 0.0001 || (self.speed - 1.0).abs() > 0.0001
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
        self.processed_read = 0;
        self.processed_speed = self.content_speed();
        self.draining = false;
        self.exhausted = false;
        self.stretch_engaged = false;
    }

    /// Fill `left`/`right` with the next stereo frames.
    pub fn read(&mut self, left: &mut [f32], right: &mut [f32]) {
        let frames = left.len().min(right.len());
        if frames == 0 {
            return;
        }
        self.started = true;
        if self.settings_dsp() {
            self.stretch_engaged = true;
        }
        for index in 0..frames {
            self.service_change();
            // The speed used by this exact frame. Buffered frames keep the
            // rate they were produced at, which can differ from the current
            // setting during a transition. Accumulating per frame prevents
            // the MIDI clock from picking up a permanent offset at each
            // BPM/key change.
            let speed = if self.processed.len() / 2 > self.processed_read {
                self.processed_speed
            } else {
                self.content_speed()
            };
            self.content_time_us += speed * self.us_per_output_frame;
            let (l, r) = self.next_frame();
            let gain = self.change_gain();
            left[index] = l * gain;
            right[index] = r * gain;
        }
    }

    /// Produce exactly one stereo frame with the current settings.
    fn next_frame(&mut self) -> (f32, f32) {
        if !self.dsp_active() {
            // Neutral settings bypass the stretcher entirely: no latency and
            // no processing artefacts for normal playback.
            self.processed.clear();
            self.processed_read = 0;
            return self.next_resampled();
        }
        self.fill_processed(1);
        if self.processed_read < self.processed.len() / 2 {
            let base = self.processed_read * 2;
            let frame = (self.processed[base], self.processed[base + 1]);
            self.processed_read += 1;
            if self.processed_read > 8192 {
                self.processed.drain(..self.processed_read * 2);
                self.processed_read = 0;
            }
            frame
        } else {
            (0.0, 0.0)
        }
    }

    /// Applies a pending key/tempo change once the fade-out reached zero.
    fn service_change(&mut self) {
        if self.change_phase == 0 {
            if self.pending_pitch.is_some() || self.pending_speed.is_some() {
                self.change_phase = 1;
                self.change_left = CHANGE_FADE;
            }
            return;
        }
        if self.change_phase != 1 || self.change_left > 0 {
            return;
        }
        if let Some(factor) = self.pending_pitch.take() {
            self.pitch_factor = factor;
        }
        if let Some(speed) = self.pending_speed.take() {
            self.speed = speed;
        }
        self.update_tempo();
        if self.settings_dsp() {
            self.stretch_engaged = true;
        }
        // Do not reset the stretcher here. `wsola` supports a tempo change in
        // the middle of a stream, and clearing its input/output buffers would
        // discard audio and make the song jump forward on every BPM/key move.
        self.change_phase = 2;
        self.change_left = CHANGE_FADE;
    }

    /// Gain for the current frame while a key/tempo change fades.
    fn change_gain(&mut self) -> f32 {
        match self.change_phase {
            1 => {
                let gain = self.change_left as f32 / CHANGE_FADE as f32;
                self.change_left = self.change_left.saturating_sub(1);
                gain
            }
            2 => {
                let gain = 1.0 - self.change_left as f32 / CHANGE_FADE as f32;
                self.change_left = self.change_left.saturating_sub(1);
                if self.change_left == 0 {
                    self.change_phase = 0;
                    // A change requested during the fade-in gets its own
                    // fade-out; applying it now would click.
                    if self.pending_pitch.is_some() || self.pending_speed.is_some() {
                        self.change_phase = 1;
                        self.change_left = CHANGE_FADE;
                    }
                }
                gain
            }
            _ => 1.0,
        }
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
            let (l, r) = self.next_resampled();
            left.push(l);
            right.push(r);
        }
        let layout = classify_layout(&left, &right);
        self.seek(0);
        layout
    }

    /// True once every decoded frame has been played.
    pub fn is_finished(&self) -> bool {
        self.eof && self.processed.len() / 2 <= self.processed_read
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

    /// Run decoded frames through WSOLA until at least `needed` output frames
    /// are waiting.
    fn fill_processed(&mut self, needed: usize) {
        while self.processed.len() / 2 - self.processed_read < needed {
            if self.exhausted {
                break;
            }
            if self.eof {
                if !self.draining {
                    self.stretch.set_draining();
                    self.draining = true;
                }
            } else {
                for frame in 0..INPUT_BLOCK {
                    let (l, r) = self.next_resampled();
                    self.input[frame * 2] = l;
                    self.input[frame * 2 + 1] = r;
                }
                self.stretch.push(&self.input);
            }
            match self.stretch.pull(&mut self.pull_buf) {
                Ok(written) if written > 0 => {
                    self.processed_speed = self.content_speed();
                    self.processed.extend_from_slice(&self.pull_buf[..written]);
                }
                _ if self.draining => {
                    self.exhausted = true;
                }
                _ => {}
            }
        }
        let available = self.processed.len() / 2 - self.processed_read;
        if available < needed {
            let start = self.processed.len();
            self.processed.resize(start + (needed - available) * 2, 0.0);
        }
    }

    /// Next stereo frame after resampling to the output rate and applying the
    /// key shift.
    fn next_resampled(&mut self) -> (f32, f32) {
        let step = self.source_rate as f64 / self.output_rate as f64 * self.pitch_factor;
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
            (0.0, 0.0)
        };
        self.position += step;
        if self.position > 8192.0 {
            let drop = self.position.floor() as usize - 1;
            self.queue.drain(..drop * 2);
            self.position -= drop as f64;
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
                    let mut buffer = SampleBuffer::<f32>::new(frames as u64, spec);
                    buffer.copy_interleaved_ref(decoded);
                    let samples = buffer.samples();
                    for frame in 0..frames {
                        let base = frame * channels;
                        let left = samples[base];
                        let right = if channels > 1 {
                            samples[base + 1]
                        } else {
                            left
                        };
                        self.queue.push(left);
                        self.queue.push(right);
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
        let (l, r) = media.next_resampled();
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
}
