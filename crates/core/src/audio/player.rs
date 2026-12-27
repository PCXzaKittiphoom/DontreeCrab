use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, AtomicU32, AtomicU64, Ordering};

use anyhow::{Context, Result};
use rustysynth::{SoundFont, Synthesizer, SynthesizerSettings};

use super::humanize::{self, HumanizeOptions};
use super::midi_out::{MidiRoute, MidiRouting};
use super::monitor::MidiMonitor;
use crate::meter::MeterMap;
use crate::model::{EventKind, Song, SourceFormat};
use crate::settings::{MidiReset, TransposeMode};

/// Highest voice limit rustysynth accepts.
pub const MAXIMUM_POLYPHONY: usize = 256;

/// Frames the mixer renders per block (was the library default of 64).
pub const MIXER_BLOCK_SIZE: usize = 256;

/// Bars generated at once for the standalone (no song) rhythm loop.
const RHYTHM_STANDALONE_BLOCK_BARS: u32 = 32;

/// Master fade length, in milliseconds, when a queued song replaces the
/// current one (fade the old song out, start the new one faded in).
pub const SONG_LOAD_FADE_MS: u64 = 50;

/// An F2 fill-in request.
///
/// `pattern_from..pattern_to` is the slice of the fill pattern (bar fraction)
/// played starting at `start_us`, at the bar's normal tempo. Main before
/// `start_us` stays in that bar, and anything past `cutoff_us` is dropped so
/// Main resumes on the bar line.
#[derive(Debug, Clone, Copy)]
struct RhythmFill {
    bar: u64,
    pattern_from: f64,
    pattern_to: f64,
    start_us: f64,
    cutoff_us: f64,
}

/// Voice and drum fixes applied while a song plays.
///
/// All note/program numbers are General MIDI names, 0-based.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MidiOptions {
    /// Force every bass program (GM 33-40) to `bass_program`.
    pub lock_bass: bool,
    pub bass_program: u8,
    /// Force the drum channel to one kit.
    pub lock_drum_kit: bool,
    pub drum_program: u8,
    /// Force kick notes (35/36) to `kick_note`.
    pub lock_kick: bool,
    pub kick_note: u8,
    /// Force snare notes (31 sticks, 38-40) to `snare_note`.
    ///
    /// 37 (side stick) is deliberately left alone: it is a different
    /// instrument and songs use it as a rim click.
    pub lock_snare: bool,
    pub snare_note: u8,
    /// Click track on the drum channel.
    pub metronome: bool,
    /// Use a closed hi-hat (42) for every beat instead of the two notes below.
    pub metronome_hihat: bool,
    pub metronome_first: u8,
    pub metronome_other: u8,
    /// Send a General MIDI reset when the options are applied (`MIDI SysEx`).
    pub sysex: bool,
    /// Per-instrument-group MIDI volume (100 = unchanged, 127 = maximum).
    pub group_volume: [u8; crate::audio::GROUPS],
    /// Per-instrument-group note-velocity window.
    pub group_velocity_min: [u8; crate::audio::GROUPS],
    pub group_velocity_max: [u8; crate::audio::GROUPS],
    /// Per-drum-group MIDI volume (100 = unchanged, 127 = maximum).
    pub drum_volume: [u8; crate::audio::DRUM_GROUPS],
    /// Per-drum-group note-velocity window.
    pub drum_velocity_min: [u8; crate::audio::DRUM_GROUPS],
    pub drum_velocity_max: [u8; crate::audio::DRUM_GROUPS],
    /// How a key change treats the notes that are already sounding.
    pub transpose_mode: TransposeMode,
    /// Reset command sent when starting a song (`MIDI SysEx`).
    pub reset: MidiReset,
}

impl Default for MidiOptions {
    fn default() -> Self {
        Self {
            lock_bass: false,
            bass_program: 33,
            lock_drum_kit: false,
            drum_program: 0,
            lock_kick: false,
            kick_note: 36,
            lock_snare: false,
            snare_note: 38,
            metronome: false,
            metronome_hihat: false,
            metronome_first: 75,
            metronome_other: 76,
            group_volume: [100; crate::audio::GROUPS],
            group_velocity_min: [0; crate::audio::GROUPS],
            group_velocity_max: [127; crate::audio::GROUPS],
            drum_volume: [100; crate::audio::DRUM_GROUPS],
            drum_velocity_min: [0; crate::audio::DRUM_GROUPS],
            drum_velocity_max: [127; crate::audio::DRUM_GROUPS],
            sysex: false,
            transpose_mode: TransposeMode::default(),
            reset: MidiReset::default(),
        }
    }
}

/// Commands the UI thread can send to the audio thread.
#[derive(Debug)]
pub enum Command {
    Play,
    Pause,
    Stop,
    /// Fade the master output to silence over `samples` frames and keep it
    /// silent. Used before the retired stream is closed.
    FadeOut {
        samples: usize,
    },
    /// Seek to an absolute position in microseconds.
    Seek(u64),
    SetVolume(f32),
    /// Transpose in semitones, e.g. `-2` or `+3`.
    SetTranspose(i32),
    /// Playback speed multiplier (1.0 = the song's own tempo).
    SetSpeed(f64),
    /// Switch an MKG song between Live (Ogg audio replaces the mapped MIDI
    /// channels) and MIDI (Ogg muted, all channels from the SoundFont).
    SetMkgLive(bool),
    /// Select a drum rhythm that replaces the song's channel-10 notes, or
    /// `None` to return to the song's own drums (F1). `bpm` is the standalone
    /// loop tempo used when no song is loaded (F3 popup, default 120).
    SetRhythm {
        rhythm: Option<Arc<crate::rhythm::Rhythm>>,
        bpm: f64,
    },
    /// Change the standalone drum-loop tempo (only while no song is loaded).
    SetRhythmBpm(f64),
    /// Play the fill-in pattern on the next bar (F2).
    RhythmFill,
    /// Play one one-shot sound effect. `index` is the 1-based controller slot
    /// (0 means "no effect"); `samples` is interleaved stereo at the stream's
    /// sample rate. A new effect replaces the current one after a short fade.
    PlaySoundEffect {
        index: u8,
        samples: Arc<Vec<f32>>,
    },
    /// Fade out and stop the current sound effect.
    StopSoundEffect,
    /// Switch the decoded audio between the dual-mono karaoke layout and an
    /// ordinary stereo mix. `auto` restores layout detection from the file
    /// (the default when the song has no saved override).
    SetMediaLayout {
        stereo: bool,
        vocal_right: bool,
        auto: bool,
    },
    /// Mute or unmute a single MIDI channel (Thailand's karaoke melody track
    /// lives on MIDI channel 9, i.e. index 8).
    SetChannelMuted {
        channel: u8,
        muted: bool,
    },
    /// Set the complete mute mask at once (used by the controller's Solo).
    SetChannelMutes {
        mask: u16,
    },
    /// Set one channel's CC7 volume from the controller fader.
    SetChannelVolume {
        channel: u8,
        value: u8,
    },
    /// Move one channel's pitch bend from the controller wheel.
    SetChannelBend {
        channel: u8,
        value: i16,
    },
    /// Play a note from the on-screen piano.
    NoteOn {
        channel: u8,
        key: u8,
        velocity: u8,
    },
    /// Release a note played from the on-screen piano.
    NoteOff {
        channel: u8,
        key: u8,
    },
    /// Set one channel's modulation (CC1) from the controller wheel.
    SetChannelModulation {
        channel: u8,
        value: u8,
    },
    /// Select a program on one channel from the channel detail popup.
    SetChannelProgram {
        channel: u8,
        program: u8,
    },
    /// Select a bank (CC0, 0-127) on one channel.
    SetChannelBank {
        channel: u8,
        bank: u8,
    },
    /// Set one channel's pan (CC10, 0=left, 64=centre, 127=right).
    SetChannelPan {
        channel: u8,
        value: u8,
    },
    /// Set one channel's reverb send (CC91).
    SetChannelReverb {
        channel: u8,
        value: u8,
    },
    /// Set one channel's chorus send (CC93).
    SetChannelChorus {
        channel: u8,
        value: u8,
    },
    /// Temporarily transpose one channel (semitones, -24..24).
    SetChannelTranspose {
        channel: u8,
        semitones: i32,
    },
    /// Lock or unlock the controller values of the given channels.
    SetChannelLocks {
        mask: u16,
    },
    /// Voice/drum fixes and the metronome.
    SetMidiOptions(MidiOptions),
    /// Drum-note humanize settings.
    SetHumanize(HumanizeOptions),
    /// Route the song to external MIDI devices (per channel).
    SetMidiRouting(MidiRouting),
    /// Send a MIDI reset now (the Reset MIDI button).
    MidiReset(MidiReset),
    /// Reverb/chorus send multipliers (1.0 = keep the MIDI file's values).
    /// Reverb/chorus send multipliers (1.0 = keep the MIDI file's values).
    SetEffectSends {
        midi_effects: bool,
        rev_inst: f32,
        cho_inst: f32,
        rev_drum: f32,
        cho_drum: f32,
    },
    /// Enable the SoundFont Auto Balance gains.
    SetAutoBalance(bool),
    /// Use 32-bit float processing (off quantises the output to 16-bit).
    SetFloat32(bool),
    /// Replace the extra SoundFonts and the per-program/per-note routing used
    /// by the active Multi SoundFont preset. `soundfonts` excludes the main
    /// font, which always stays at index 0.
    SetMultiSoundFont {
        soundfonts: Vec<Arc<SoundFont>>,
        instrument_fonts: Vec<u8>,
        instrument_item_fonts: Vec<Option<u8>>,
        drum_fonts: Vec<u8>,
        drum_note_fonts: Vec<Option<u8>>,
    },
    /// Linear gain for each strip of the separate audio mixer.
    SetMixerGains {
        gains: [f32; crate::audio::MIXER_CHANNELS],
    },
    /// Pan for each mixer strip and Insert bus (-1 = left, 1 = right).
    SetMixerPans {
        strips: [f32; crate::audio::MIXER_CHANNELS],
        buses: [f32; crate::audio::MIXER_BUSES],
    },
    /// VST2 insert chain for one strip or Insert bus.
    #[cfg(windows)]
    SetStripPlugins {
        bus: bool,
        index: usize,
        plugins: Vec<std::sync::Arc<dyn rustysynth::InsertPlugin>>,
    },
    /// Strip whose spectrum feeds the EQ graph: 0 = channel, 1 = Insert bus,
    /// 2 = effect send, followed by the index.
    SetSpectrumTarget {
        target: Option<(u8, usize)>,
    },
    /// Insert effects for one mixer strip or Insert bus.
    SetMixerFx {
        bus: bool,
        index: usize,
        settings: crate::audio::MixerFx,
    },
    /// Delay and reverb for one effect send return.
    SetSendFx {
        index: usize,
        settings: crate::audio::MixerSendFx,
    },
    /// Pan of the four effect send returns.
    SetSendPans {
        pans: [f32; crate::audio::MIXER_SENDS],
    },
    /// Insert effects for the master strip.
    SetMasterFx {
        settings: crate::audio::MixerFx,
    },
    /// VST2 insert chain for the master strip.
    #[cfg(windows)]
    SetMasterPlugins {
        plugins: Vec<std::sync::Arc<dyn rustysynth::InsertPlugin>>,
    },
    /// Pan of the master strip.
    SetMasterPan {
        pan: f32,
    },
    /// Mutes the master output.
    SetMasterMute {
        muted: bool,
    },
    /// EQ and compressor for one effect send return.
    SetSendStripFx {
        index: usize,
        settings: crate::audio::MixerFx,
    },
    /// VST2 insert chain for one effect send return.
    #[cfg(windows)]
    SetSendPlugins {
        index: usize,
        plugins: Vec<std::sync::Arc<dyn rustysynth::InsertPlugin>>,
    },
    /// Effect send levels per strip/bus and the return gain of each send.
    SetMixerSends {
        strips: [[f32; crate::audio::MIXER_SENDS]; crate::audio::MIXER_CHANNELS],
        buses: [[f32; crate::audio::MIXER_SENDS]; crate::audio::MIXER_BUSES],
        gains: [f32; crate::audio::MIXER_SENDS],
    },
    /// Per-drum-note detune in semitones (-12..+12), indexed by MIDI key.
    SetDrumTuning {
        tuning: [f32; 128],
    },
    /// Insert bus routing (0 = Master, 1..=8) and effective bus gains.
    SetMixerBuses {
        routes: [u8; crate::audio::MIXER_CHANNELS],
        gains: [f32; crate::audio::MIXER_BUSES],
    },
    /// Where each Insert bus goes: 0 = Master, 1..=8 = another bus.
    SetMixerBusRoutes {
        routes: [u8; crate::audio::MIXER_BUSES],
    },
    /// Loads or removes one VSTi instrument slot.
    SetInstrument {
        slot: usize,
        plugin: Option<Arc<dyn rustysynth::InsertPlugin>>,
    },
}

#[derive(Debug, Clone)]
enum PlayKind {
    NoteOn {
        channel: i32,
        key: i32,
        velocity: i32,
    },
    NoteOff {
        channel: i32,
        key: i32,
    },
    Control {
        channel: i32,
        controller: i32,
        value: i32,
    },
    Program {
        channel: i32,
        program: i32,
    },
    Bend {
        channel: i32,
        value: i32,
    },
    ChannelPressure {
        channel: i32,
        value: i32,
    },
    KeyPressure {
        channel: i32,
        key: i32,
        value: i32,
    },
}

impl PlayKind {
    /// Events that describe persistent channel state, replayed after a seek.
    fn is_state(&self) -> bool {
        matches!(
            self,
            PlayKind::Control { .. }
                | PlayKind::Program { .. }
                | PlayKind::Bend { .. }
                | PlayKind::ChannelPressure { .. }
        )
    }
}

/// One note that is currently sounding (used to retune held notes).
#[derive(Debug, Clone, Copy)]
struct ActiveNote {
    channel: i32,
    /// Key as written in the file, before transposition and locks.
    source_key: i32,
    velocity: i32,
}

#[derive(Debug, Clone)]
struct PlayEvent {
    at_us: u64,
    kind: PlayKind,
    /// True for the click-track notes, so they can follow their own MIDI
    /// output instead of the drum channel.
    metronome: bool,
    /// True for drum notes generated by the Rhythms override, so they are not
    /// muted together with the song's own channel-10 notes.
    rhythm: bool,
    /// Shared id for a drum NoteOn and its matching NoteOff, used to give the
    /// pair the same humanize timing offset.
    humanize_hit: Option<u32>,
    /// Whether the hit's NoteOn belongs to the first bar (kick lock).
    humanize_first_bar: bool,
}

/// The playable content of a song: note events, metronome beats, timeline
/// length and tempo map. Built once and shared by [`Player::new`] and
/// [`SongLoad`].
struct SongPlan {
    events: Vec<PlayEvent>,
    beats: Vec<(u64, bool)>,
    end_us: f64,
    /// Nominal song length from e.g. the audio container. Used to keep the
    /// reported position on the declared end when WSOLA resets skip a few
    /// milliseconds during a live rate change.
    song_end_us: u64,
    tempo_map: crate::tempo::TempoMap,
}

impl SongPlan {
    fn new(song: &Song) -> Self {
        let mut events = Vec::with_capacity(song.events.len());
        for event in &song.events {
            if let Some(kind) = to_play_kind(&event.kind) {
                events.push(PlayEvent {
                    at_us: event.at_us,
                    kind,
                    metronome: false,
                    rhythm: false,
                    humanize_hit: None,
                    humanize_first_bar: false,
                });
            }
        }
        events.sort_by_key(|e| e.at_us);

        // The MIDI end comes from its last event for MKG, where `duration_us`
        // has already been replaced by the Ogg duration. Other formats keep
        // the duration the loader calculated from all MIDI events, including
        // trailing meta events.
        let last_event_us = if matches!(song.format, SourceFormat::Mkg | SourceFormat::Gtmid) {
            events
                .last()
                .map(|event| event.at_us as f64)
                .unwrap_or(song.duration_us as f64)
        } else {
            song.duration_us as f64
        };
        let end_tick = song.tempo_map.us_to_tick(last_event_us.max(0.0) as u64);
        let meter = MeterMap::new(song.ticks_per_quarter, song.time_signatures.clone());
        let first_bar_end_us = song.tempo_map.tick_to_us(meter.next_bar_tick(0));
        let midi_end_us = song.tempo_map.tick_to_us(meter.bar_end_tick(end_tick));
        assign_humanize_hits(&mut events, first_bar_end_us);
        let nominal_end_us = if matches!(song.format, SourceFormat::Mkg | SourceFormat::Gtmid) {
            // MKG carries a MIDI timeline and a full mix. A file that ends one
            // of them a little early must not cut the other one short.
            song.duration_us.max(midi_end_us)
        } else {
            song.duration_us
        };
        let mut beats = Vec::new();
        let mut tick = 0u64;
        while tick <= end_tick {
            let beat = meter.beat_ticks_at(tick).max(1);
            let bar_start = meter.bar_start_tick(tick);
            beats.push((tick, tick == bar_start));
            tick += beat;
        }
        let end_us = if matches!(song.format, SourceFormat::Mkg | SourceFormat::Gtmid) {
            // The Ogg stream is the authoritative end. Keep only the two
            // seconds used for effect tails; do not round up to a bar line.
            nominal_end_us.saturating_add(2_000_000)
        } else {
            midi_end_us.saturating_add(2_000_000)
        };
        Self {
            events,
            beats,
            end_us: end_us as f64,
            song_end_us: nominal_end_us,
            tempo_map: song.tempo_map.clone(),
        }
    }
}

/// Build the note-on/note-off pairs for one bar of a rhythm pattern.
///
/// With a fill request for this bar, Main hits before `start_us` still play
/// and the requested fill slice (`pattern_from..pattern_to`) starts from
/// `start_us` at the bar's normal tempo, clipped at the cutoff/bar line.
fn push_rhythm_bar_events(
    out: &mut Vec<PlayEvent>,
    rhythm: &crate::rhythm::Rhythm,
    bar_start_us: f64,
    bar_us: f64,
    fill: Option<RhythmFill>,
) {
    if let Some(fill) = fill {
        push_rhythm_pattern_slice(
            out,
            &rhythm.main,
            0.0,
            1.0,
            bar_start_us,
            bar_us,
            Some(fill.start_us),
        );
        push_rhythm_pattern_slice(
            out,
            &rhythm.fill,
            fill.pattern_from,
            fill.pattern_to,
            fill.start_us,
            bar_us,
            Some(fill.cutoff_us),
        );
    } else {
        push_rhythm_pattern_slice(out, &rhythm.main, 0.0, 1.0, bar_start_us, bar_us, None);
    }
}

/// Map the `pattern_from..pattern_to` slice of a pattern into timeline time
/// starting at `start_us` with one full bar lasting `bar_us`. When `cutoff_us`
/// is given, hits starting at/after it are dropped and sustained notes are
/// clipped at it.
fn push_rhythm_pattern_slice(
    out: &mut Vec<PlayEvent>,
    pattern: &crate::rhythm::RhythmPattern,
    pattern_from: f64,
    pattern_to: f64,
    start_us: f64,
    bar_us: f64,
    cutoff_us: Option<f64>,
) {
    let slice_end_us = start_us + (pattern_to - pattern_from).max(0.0) * bar_us;
    let limit_end_us = cutoff_us.map_or(slice_end_us, |cutoff| cutoff.min(slice_end_us));
    for hit in &pattern.hits {
        if hit.offset < pattern_from - 1e-9 || hit.offset >= pattern_to - 1e-9 {
            continue;
        }
        let local = (hit.offset - pattern_from).clamp(0.0, pattern_to - pattern_from);
        let on = (start_us + local * bar_us).max(start_us);
        if cutoff_us.is_some_and(|cutoff| on >= cutoff) {
            continue;
        }
        let end = (on + hit.duration * bar_us)
            .max(on + 1_000.0)
            .min(limit_end_us.max(on));
        let on_us = on.max(0.0).round() as u64;
        let off_us = (end.max(on).round() as u64).max(on_us);
        out.push(PlayEvent {
            at_us: on_us,
            kind: PlayKind::NoteOn {
                channel: 9,
                key: i32::from(hit.key),
                velocity: i32::from(hit.velocity),
            },
            metronome: false,
            rhythm: true,
            humanize_hit: None,
            humanize_first_bar: false,
        });
        out.push(PlayEvent {
            at_us: off_us,
            kind: PlayKind::NoteOff {
                channel: 9,
                key: i32::from(hit.key),
            },
            metronome: false,
            rhythm: true,
            humanize_hit: None,
            humanize_first_bar: false,
        });
    }
}

/// Give each channel-10 NoteOn and its matching NoteOff a shared hit id so
/// humanize can move both by the same offset without shortening the note.
fn assign_humanize_hits(events: &mut [PlayEvent], first_bar_end_us: u64) {
    let mut active: HashMap<i32, Vec<(u32, bool)>> = HashMap::new();
    let mut next_id = 1u32;
    for event in events {
        if event.metronome {
            continue;
        }
        match &event.kind {
            PlayKind::NoteOn {
                channel: 9,
                key,
                velocity,
            } => {
                if *velocity > 0 {
                    let id = next_id;
                    next_id = next_id.wrapping_add(1).max(1);
                    let first_bar = event.at_us < first_bar_end_us;
                    event.humanize_hit = Some(id);
                    event.humanize_first_bar = first_bar;
                    active.entry(*key).or_default().push((id, first_bar));
                } else if let Some((id, first_bar)) = active.get_mut(key).and_then(Vec::pop) {
                    event.humanize_hit = Some(id);
                    event.humanize_first_bar = first_bar;
                }
            }
            PlayKind::NoteOff { channel: 9, key } => {
                if let Some((id, first_bar)) = active.get_mut(key).and_then(Vec::pop) {
                    event.humanize_hit = Some(id);
                    event.humanize_first_bar = first_bar;
                }
            }
            _ => {}
        }
    }
}

/// A song prepared on the UI thread for a player that is already running.
///
/// Loading a song into the running player, instead of starting a new stream,
/// keeps one continuous timeline: the synthesizer, the insert chains and the
/// plug-in reverbs and delays carry on, so nothing is cut or doubled at the
/// change. The media file is decoded and analysed on the UI thread, not on
/// the audio thread.
pub struct SongLoad {
    plan: SongPlan,
    media: Option<super::media::MediaSource>,
    mkg: Option<MkgAudio>,
    gtmid: Option<GtmidAudio>,
    sample_rate: u32,
    media_strip: usize,
    media_vocal_auto: bool,
    media_vocal_right: bool,
    media_stereo: bool,
    media_detected: (bool, bool),
    transpose: i32,
    speed: f64,
    autoplay: bool,
}

/// One playing sound effect and its fade/stop state.
struct SfxPlayback {
    samples: Arc<Vec<f32>>,
    /// Next frame in `samples` (interleaved stereo).
    position: usize,
    /// Remaining fade-in frames.
    fade_in_left: usize,
    /// Remaining fade-out frames; 0 = not stopping.
    fade_out_left: usize,
}

/// The full-mix Ogg track of an MKG song and its channel mapping.
struct MkgAudio {
    media: super::media::MediaSource,
    /// Bit mask of MIDI channels whose notes the Ogg audio replaces.
    replaced: u16,
    live: bool,
}

/// Decoded GTMID guitar layers (1–3) and the bottom Live/MIDI state.
struct GtmidAudio {
    /// Fixed Audio channels; `None` = that slot was not packaged.
    tracks: [Option<super::media::MediaSource>; 3],
    live: bool,
}

impl SongLoad {
    /// Prepares `song` for a player rendering at `sample_rate`. `media_path`
    /// is the decoded audio file for MP3 songs.
    pub fn new(
        song: &Song,
        media_path: Option<&std::path::Path>,
        sample_rate: u32,
        transpose: i32,
        speed: f64,
        autoplay: bool,
    ) -> Result<Self> {
        let transpose = transpose.clamp(-24, 24);
        let speed = if speed.is_finite() {
            speed.clamp(0.1, 10.0)
        } else {
            1.0
        };
        let mut media = None;
        let mut media_detected = (false, true);
        if let Some(path) = media_path {
            let mut source = super::media::MediaSource::open(path, sample_rate)?;
            if song.vocal_auto {
                media_detected = source.detect_layout();
            }
            source.set_pitch_semitones(transpose as f32);
            source.set_speed(speed);
            media = Some(source);
        }
        Ok(Self {
            plan: SongPlan::new(song),
            media,
            mkg: None,
            gtmid: None,
            sample_rate,
            media_strip: if song.format == SourceFormat::Mp4 {
                crate::audio::MIXER_MP4
            } else {
                crate::audio::MIXER_MP3
            },
            media_vocal_auto: song.vocal_auto,
            media_vocal_right: song.vocal_right,
            media_stereo: song.media_stereo,
            media_detected,
            transpose,
            speed,
            autoplay,
        })
    }

    /// Attach the MKG full-mix Ogg track, decoded from the package bytes.
    pub fn attach_mkg(&mut self, bytes: Vec<u8>, replaced: u16, live: bool) -> Result<()> {
        let mut media = super::media::MediaSource::open_bytes(bytes, self.sample_rate)
            .context("opening the MKG audio")?;
        media.set_pitch_semitones(self.transpose as f32);
        media.set_speed(self.speed);
        self.mkg = Some(MkgAudio {
            media,
            replaced,
            live,
        });
        self.gtmid = None;
        Ok(())
    }

    /// Attach the 1–3 GTMID guitar layers. `tracks[0]` is Audio 1, so an
    /// empty middle slot does not shift the later layers.
    pub fn attach_gtmid(&mut self, tracks: [Option<Vec<u8>>; 3], live: bool) -> Result<()> {
        let mut sources: [Option<super::media::MediaSource>; 3] = Default::default();
        for (slot, bytes) in tracks.into_iter().enumerate() {
            let Some(bytes) = bytes else {
                continue;
            };
            let mut media = super::media::MediaSource::open_bytes(bytes, self.sample_rate)
                .context("opening the GTMID guitar audio")?;
            media.set_pitch_semitones(self.transpose as f32);
            media.set_speed(self.speed);
            sources[slot] = Some(media);
        }
        self.gtmid = Some(GtmidAudio {
            tracks: sources,
            live,
        });
        self.mkg = None;
        Ok(())
    }

    /// Use a saved per-song layout instead of the file's own/detected one.
    ///
    /// Passing `None` for both values keeps the file behaviour.
    pub fn apply_layout_override(&mut self, stereo: Option<bool>, vocal_right: Option<bool>) {
        if stereo.is_none() && vocal_right.is_none() {
            return;
        }
        self.media_vocal_auto = false;
        if let Some(stereo) = stereo {
            self.media_stereo = stereo;
        }
        if let Some(vocal_right) = vocal_right {
            self.media_vocal_right = vocal_right;
        }
    }
}

/// Block-based renderer. Owns the synth and the event schedule.
///
/// The song position is kept in microseconds of *song time*, so changing the
/// playback speed only changes how fast that position advances — the audio
/// clock (samples rendered) can never drift.
pub struct Player {
    synth: Synthesizer,
    sample_rate: u32,
    events: Vec<PlayEvent>,
    next_event: usize,
    /// `events` was cut at the playhead by a live Humanize change, so past
    /// state/notes are only in `base_events` until the next rebuild.
    events_partial: bool,
    position: f64,
    end_us: f64,
    /// Nominal song length used to settle the position at the audio end.
    song_end_us: u64,
    speed: f64,
    playing: bool,
    finished: bool,
    transpose: i32,
    /// Temporary per-channel transpose, added to `transpose` (drums ignored).
    channel_transpose: [i32; 16],
    /// Channels whose volume/pan/reverb/chorus ignore song CCs.
    channel_locks: u16,
    muted_channels: u16,
    midi_effects: bool,
    /// Normalise every preset and drum key so their peaks stay below -3 dBFS.
    auto_balance: bool,
    /// Keep the mix in 32-bit float (off = quantise the output to 16-bit).
    float32_processing: bool,
    loudness: LoudnessMeter,
    rev_inst: f32,
    cho_inst: f32,
    rev_drum: f32,
    cho_drum: f32,
    /// Last raw CC91 / CC93 values per channel, kept so the sliders can
    /// rescale the sends without losing the values written in the file.
    cc_reverb: [i32; 16],
    cc_chorus: [i32; 16],
    midi: MidiOptions,
    /// Drum-note humanize options (off by default).
    humanize: HumanizeOptions,
    /// Random seed for this playback session.
    humanize_seed: u64,
    /// True between starting playback and Stop, so pause/resume keeps the
    /// same humanize values while a fresh start draws new ones.
    humanize_session: bool,
    /// Metronome click events, kept separate so humanize can rebuild the
    /// schedule without losing them.
    click_events: Vec<PlayEvent>,
    /// Program the file asked for, per channel (-1 = not seen yet).
    source_program: [i32; 16],
    /// Program last sent to the synth, per channel.
    sent_program: [i32; 16],
    /// Last CC7 value seen or set, per channel.
    channel_volume: [u8; 16],
    /// Active rhythm override (drum pattern replacing channel 10 notes).
    rhythm: Option<Arc<crate::rhythm::Rhythm>>,
    /// Immediate fill-in fitted into the current bar (`None` = Main).
    rhythm_fill: Option<RhythmFill>,
    /// Tempo of the standalone drum loop while no song is loaded.
    rhythm_bpm: f64,
    /// Next 0-based bar to append to the standalone drum schedule.
    rhythm_next_bar: u64,
    /// Song/preview time where the next standalone bar starts (allows smooth
    /// live tempo changes from the next bar line).
    rhythm_next_us: f64,
    /// First standalone bar at `rhythm_segment_us` running at `rhythm_bpm`.
    rhythm_segment_bar: u64,
    rhythm_segment_us: f64,
    /// The bar that was in progress when the standalone tempo last changed:
    /// `(bar, start_us, end_us)` keeps its original timing until it ends.
    rhythm_kept_bar: Option<(u64, f64, f64)>,
    /// True once a real song plan is loaded; false for the idle preview.
    has_song: bool,
    /// Last CC0 (bank MSB) value, per channel.
    channel_bank: [u8; 16],
    /// Last CC10 pan value, per channel.
    channel_pan: [u8; 16],
    /// Live state shown by the MIDI Controller.
    monitor: Option<Arc<MidiMonitor>>,
    /// Peak meters for the separate audio mixer window.
    mixer_monitor: Option<Arc<crate::audio::MixerMonitor>>,
    /// External MIDI outputs and the per-channel routing.
    routing: MidiRouting,
    /// Notes that are sounding right now, so a key change can retune them.
    active_notes: Vec<ActiveNote>,
    /// `(tick, first beat of the bar)` for the click track.
    beats: Vec<(u64, bool)>,
    tempo_map: crate::tempo::TempoMap,
    /// A song waiting for the current media fade to finish before it takes
    /// over this player (see [`Player::queue_load`]).
    pending: Option<SongLoad>,
    /// Counter incremented whenever a queued song takes over the player.
    load_generation: Option<Arc<AtomicU64>>,
    /// Set by `apply_pending`, consumed at the end of `fill` after the new
    /// position has been published.
    load_applied: bool,
    /// Output frames spent waiting for a media fade before a queued song can
    /// take over. A fade that never runs must not freeze the next song.
    load_wait_frames: u64,
    /// Master fade-out while the old song keeps playing before a queued song
    /// takes over; 0 total = no pending fade-out.
    load_fade_out_remaining: usize,
    load_fade_out_total: usize,
    /// Short master fade-in after a queued song has taken over.
    load_fade_in_remaining: usize,
    load_fade_in_total: usize,
    /// Shared playhead, written at the end of every `fill` before the load
    /// generation is released to the UI.
    position_counter: Option<Arc<AtomicU64>>,
    /// Latest output RMS as `f32` bits, read by the DMX background visualizer.
    audio_energy: Option<Arc<AtomicU32>>,
    /// Song events without the click track, so it can be rebuilt.
    base_events: Vec<PlayEvent>,
    /// Decoded MP3/MP4 source; `None` plays the SoundFont synthesizer.
    media: Option<super::media::MediaSource>,
    /// Mixer strip that receives the decoded source (MP3 or MP4).
    media_strip: usize,
    /// MKG full-mix Ogg source, mixed on the MKG strip.
    mkg: Option<super::media::MediaSource>,
    /// GTMID guitar layers (1–3), each on its fixed Audio channel.
    gtmid: [Option<super::media::MediaSource>; 3],
    /// Scratch buffers per GTMID layer.
    gtmid_left: [Vec<f32>; 3],
    gtmid_right: [Vec<f32>; 3],
    /// MIDI channels whose notes are muted while `mkg_live` is on.
    mkg_replaced: u16,
    /// Live mode: Ogg audio plays and replaces `mkg_replaced`.
    mkg_live: bool,
    /// Scratch buffers for one MKG block.
    mkg_left: Vec<f32>,
    mkg_right: Vec<f32>,
    /// One-shot sound effect currently playing.
    sfx: Option<SfxPlayback>,
    /// Effect waiting for the current one to fade out.
    sfx_pending: Option<(u8, Arc<Vec<f32>>)>,
    /// Slot of the effect that is audible (0 = none), shared with the UI.
    sfx_status: Option<Arc<AtomicU8>>,
    /// Fade length used when starting or stopping an effect, in frames.
    sfx_fade_frames: usize,
    /// Scratch buffers for one SFX block.
    sfx_left: Vec<f32>,
    sfx_right: Vec<f32>,
    /// 8-channel signal for each direct hardware output line group (group-major,
    /// post-insert and pre-master FX), laid out as
    /// `(line * 8 + channel) * frames + frame`.
    output_line_data: Vec<f32>,
    /// Scratch for one event-bounded render piece before it is placed into the
    /// callback-sized line buffers above.
    output_piece_data: Vec<f32>,
    /// Callback frame count used by the current [`Self::output_line_data`].
    output_frames: usize,
    /// Active direct line groups for this player.
    output_line_count: usize,
    /// Which stereo side carries the vocal in the decoded file.
    media_vocal_right: bool,
    /// True for an ordinary stereo MP3; both channels play as-is.
    media_stereo: bool,
    /// The file did not say which side has the vocal; detect it on open.
    media_vocal_auto: bool,
    /// Layout guessed by `MediaSource::detect_layout`.
    media_detected_stereo: bool,
    media_detected_vocal_right: bool,
    /// Master volume applied to the decoded audio.
    volume: f32,
    /// Remaining samples of a master fade-out; 0 = no fade.
    fade_remaining: usize,
    /// Total samples of the current fade-out; 0 = no fade.
    fade_total: usize,
    /// Short ramp applied when Pause/Stop silences the output.
    stop_fade_remaining: usize,
    stop_fade_total: usize,
    /// True when the ramp belongs to the decoded signal (Pause) rather than
    /// the master output (Stop, which also holds silence).
    fade_at_media: bool,
    /// True for Stop: after the ramp the output stays silent. False is the
    /// short dip used by Pause on MIDI.
    stop_fade_hold: bool,
    /// Second half of the dip (gain back to unity).
    stop_fade_in: bool,
    /// Reset the transport to the start once a media Stop fade has finished.
    /// Resetting first would make the fade play the top of the file again.
    reset_after_stop_fade: bool,
}

impl Player {
    /// `duration_us` is the musical length of the song; the renderer keeps
    /// going through the end of the final bar (plus two seconds for reverb
    /// tails), so the UI can stop on the next bar line.
    pub fn new(
        song: &Song,
        sound_font: Arc<SoundFont>,
        sample_rate: u32,
        transpose: i32,
    ) -> Result<Self> {
        Self::new_with_polyphony(song, sound_font, sample_rate, transpose, MAXIMUM_POLYPHONY)
    }

    /// Like [`Self::new`], but with a configurable voice limit (8–256).
    ///
    /// rustysynth defaults to 64 voices. Large SoundFonts layer several samples
    /// per note (velocity layers, long release tails), so a dense karaoke
    /// arrangement can exceed 64 even with only ~20 keys held at once and
    /// rustysynth starts stealing notes.
    pub fn new_with_polyphony(
        song: &Song,
        sound_font: Arc<SoundFont>,
        sample_rate: u32,
        transpose: i32,
        maximum_polyphony: usize,
    ) -> Result<Self> {
        let mut settings = SynthesizerSettings::new(sample_rate as i32);
        // Render the mixer in 256-frame blocks instead of the library's 64.
        // Every strip/insert chain (including out-of-process VST3) runs once
        // per block, so this cuts the bridge IPC traffic fourfold without
        // adding output latency (the synth buffers and copies).
        settings.block_size = MIXER_BLOCK_SIZE;
        settings.maximum_polyphony = maximum_polyphony.clamp(8, MAXIMUM_POLYPHONY);
        let mut synth = Synthesizer::new(&sound_font, &settings)?;
        synth.set_master_volume(0.8);
        Self::apply_mixer_map(&mut synth);

        let plan = SongPlan::new(song);
        let base_events = plan.events.clone();
        Ok(Self {
            synth,
            sample_rate,
            events: plan.events,
            next_event: 0,
            position: 0.0,
            end_us: plan.end_us,
            song_end_us: plan.song_end_us,
            pending: None,
            load_generation: None,
            load_applied: false,
            load_wait_frames: 0,
            load_fade_out_remaining: 0,
            load_fade_out_total: 0,
            load_fade_in_remaining: 0,
            load_fade_in_total: 0,
            position_counter: None,
            audio_energy: None,
            speed: 1.0,
            playing: false,
            finished: false,
            transpose: transpose.clamp(-24, 24),
            channel_transpose: [0; 16],
            channel_locks: 0,
            muted_channels: 0,
            midi_effects: true,
            auto_balance: false,
            float32_processing: true,
            loudness: LoudnessMeter::new(sample_rate),
            media: None,
            media_strip: crate::audio::MIXER_MP3,
            mkg: None,
            gtmid: Default::default(),
            gtmid_left: std::array::from_fn(|_| Vec::new()),
            gtmid_right: std::array::from_fn(|_| Vec::new()),
            mkg_replaced: 0,
            mkg_live: true,
            mkg_left: Vec::new(),
            mkg_right: Vec::new(),
            sfx: None,
            sfx_pending: None,
            sfx_status: None,
            sfx_fade_frames: (sample_rate as usize / 200).max(1),
            sfx_left: Vec::new(),
            sfx_right: Vec::new(),
            output_line_data: Vec::new(),
            output_piece_data: Vec::new(),
            output_frames: 0,
            output_line_count: 0,
            media_vocal_right: true,
            media_stereo: false,
            media_vocal_auto: false,
            media_detected_stereo: false,
            media_detected_vocal_right: true,
            volume: 0.8,
            fade_remaining: 0,
            fade_total: 0,
            stop_fade_remaining: 0,
            stop_fade_total: 0,
            fade_at_media: false,
            stop_fade_hold: false,
            stop_fade_in: false,
            reset_after_stop_fade: false,
            rev_inst: 1.0,
            cho_inst: 1.0,
            rev_drum: 1.0,
            cho_drum: 1.0,
            // rustysynth resets the GM sends to these values.
            cc_reverb: [40; 16],
            cc_chorus: [0; 16],
            midi: MidiOptions::default(),
            humanize: HumanizeOptions::default(),
            humanize_seed: 0,
            humanize_session: false,
            events_partial: false,
            click_events: Vec::new(),
            source_program: [-1; 16],
            sent_program: [-1; 16],
            channel_volume: [100; 16],
            channel_bank: [0; 16],
            channel_pan: [64; 16],
            monitor: None,
            mixer_monitor: None,
            routing: MidiRouting::internal(),
            active_notes: Vec::new(),
            beats: plan.beats,
            tempo_map: plan.tempo_map,
            base_events,
            rhythm: None,
            rhythm_fill: None,
            rhythm_bpm: 120.0,
            rhythm_next_bar: 0,
            rhythm_next_us: 0.0,
            rhythm_segment_bar: 0,
            rhythm_segment_us: 0.0,
            rhythm_kept_bar: None,
            has_song: true,
        })
    }

    /// A silent player for the on-screen keyboard when no song is open.
    ///
    /// It keeps the synthesizer alive with no scheduled events, so audition
    /// notes sent through [`Command::NoteOn`] can sound immediately.
    pub fn new_preview(
        sound_font: Arc<SoundFont>,
        sample_rate: u32,
        transpose: i32,
        maximum_polyphony: usize,
    ) -> Result<Self> {
        let mut settings = SynthesizerSettings::new(sample_rate as i32);
        // Render the mixer in 256-frame blocks instead of the library's 64.
        // Every strip/insert chain (including out-of-process VST3) runs once
        // per block, so this cuts the bridge IPC traffic fourfold without
        // adding output latency (the synth buffers and copies).
        settings.block_size = MIXER_BLOCK_SIZE;
        settings.maximum_polyphony = maximum_polyphony.clamp(8, MAXIMUM_POLYPHONY);
        let mut synth = Synthesizer::new(&sound_font, &settings)?;
        Self::apply_mixer_map(&mut synth);

        Ok(Self {
            synth,
            sample_rate,
            events: Vec::new(),
            next_event: 0,
            position: 0.0,
            end_us: f64::MAX,
            song_end_us: 0,
            pending: None,
            load_generation: None,
            load_applied: false,
            load_wait_frames: 0,
            load_fade_out_remaining: 0,
            load_fade_out_total: 0,
            load_fade_in_remaining: 0,
            load_fade_in_total: 0,
            position_counter: None,
            audio_energy: None,
            speed: 1.0,
            playing: true,
            finished: false,
            transpose: transpose.clamp(-24, 24),
            channel_transpose: [0; 16],
            channel_locks: 0,
            muted_channels: 0,
            midi_effects: true,
            auto_balance: false,
            float32_processing: true,
            loudness: LoudnessMeter::new(sample_rate),
            media: None,
            media_strip: crate::audio::MIXER_MP3,
            mkg: None,
            gtmid: Default::default(),
            gtmid_left: std::array::from_fn(|_| Vec::new()),
            gtmid_right: std::array::from_fn(|_| Vec::new()),
            mkg_replaced: 0,
            mkg_live: true,
            mkg_left: Vec::new(),
            mkg_right: Vec::new(),
            sfx: None,
            sfx_pending: None,
            sfx_status: None,
            sfx_fade_frames: (sample_rate as usize / 200).max(1),
            sfx_left: Vec::new(),
            sfx_right: Vec::new(),
            output_line_data: Vec::new(),
            output_piece_data: Vec::new(),
            output_frames: 0,
            output_line_count: 0,
            media_vocal_right: true,
            media_stereo: false,
            media_vocal_auto: false,
            media_detected_stereo: false,
            media_detected_vocal_right: true,
            volume: 0.8,
            fade_remaining: 0,
            fade_total: 0,
            stop_fade_remaining: 0,
            stop_fade_total: 0,
            fade_at_media: false,
            stop_fade_hold: false,
            stop_fade_in: false,
            reset_after_stop_fade: false,
            rev_inst: 1.0,
            cho_inst: 1.0,
            rev_drum: 1.0,
            cho_drum: 1.0,
            cc_reverb: [40; 16],
            cc_chorus: [0; 16],
            midi: MidiOptions::default(),
            humanize: HumanizeOptions::default(),
            humanize_seed: 0,
            humanize_session: false,
            events_partial: false,
            click_events: Vec::new(),
            source_program: [-1; 16],
            sent_program: [-1; 16],
            channel_volume: [100; 16],
            channel_bank: [0; 16],
            channel_pan: [64; 16],
            monitor: None,
            mixer_monitor: None,
            routing: MidiRouting::internal(),
            active_notes: Vec::new(),
            beats: Vec::new(),
            tempo_map: crate::tempo::TempoMap::new(96),
            base_events: Vec::new(),
            rhythm: None,
            rhythm_fill: None,
            rhythm_bpm: 120.0,
            rhythm_next_bar: 0,
            rhythm_next_us: 0.0,
            rhythm_segment_bar: 0,
            rhythm_segment_us: 0.0,
            rhythm_kept_bar: None,
            has_song: false,
        })
    }

    /// Install the program/drum note to mixer strip map used by the audio
    /// mixer. The mapping lives in `crate::audio::mixer` and is independent
    /// from the MIDI Settings groups.
    fn apply_mixer_map(synth: &mut Synthesizer) {
        use crate::audio::{mixer_drum_group, mixer_group, strip_index};
        let mut program_strip = [u8::MAX; 128];
        for program in 0..128usize {
            program_strip[program] = strip_index(true, mixer_group(program as u8)) as u8;
        }
        let mut drum_strip = [u8::MAX; 128];
        for note in 0..128usize {
            drum_strip[note] = strip_index(false, mixer_drum_group(note as u8)) as u8;
        }
        synth.set_mixer_map(&program_strip, &drum_strip);
    }

    /// Attach the shared meter used by the separate mixer window.
    pub fn set_mixer_monitor(&mut self, monitor: Arc<crate::audio::MixerMonitor>) {
        self.mixer_monitor = Some(monitor);
    }

    fn publish_mixer_meters(&mut self, left: &[f32], right: &[f32]) {
        let (fader_left, fader_right) = self.synth.master_output_gain();
        self.loudness.process(left, right, fader_left, fader_right);
        let lufs_short = self.loudness.short_lufs();
        let lufs_integrated = self.loudness.integrated_lufs();
        let peaks = self.synth.take_mixer_peaks();
        let Some(monitor) = &self.mixer_monitor else {
            return;
        };
        let master_left = left
            .iter()
            .fold(0.0_f32, |peak, sample| peak.max(sample.abs()));
        let master_right = right
            .iter()
            .fold(0.0_f32, |peak, sample| peak.max(sample.abs()));
        // True peak is shown next to LUFS, so read it at the same pre-fader
        // point as the loudness meter.
        let inv_left = if fader_left.abs() > 1e-6 {
            1.0 / fader_left
        } else {
            0.0
        };
        let inv_right = if fader_right.abs() > 1e-6 {
            1.0 / fader_right
        } else {
            0.0
        };
        let (true_left, true_right) =
            crate::audio::true_peak_stereo_scaled(left, right, inv_left, inv_right);
        monitor.accumulate(
            &peaks.strips[..crate::audio::MIXER_CHANNELS],
            &peaks.strip_left[..crate::audio::MIXER_CHANNELS],
            &peaks.strip_right[..crate::audio::MIXER_CHANNELS],
            &peaks.buses[..crate::audio::MIXER_BUSES],
            &peaks.bus_left[..crate::audio::MIXER_BUSES],
            &peaks.bus_right[..crate::audio::MIXER_BUSES],
            &peaks.sends[..crate::audio::MIXER_SENDS],
            &peaks.spectrum[..crate::audio::MIXER_SPECTRUM_BANDS],
            master_left,
            master_right,
            lufs_short,
            lufs_integrated,
        );
        monitor.accumulate_true_peak(true_left, true_right);
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// Maximum simultaneous voices configured on the synthesizer.
    pub fn maximum_polyphony(&self) -> usize {
        self.synth.get_maximum_polyphony()
    }

    /// Total latency introduced by plug-in delay compensation, in samples.
    ///
    /// Every mixer path is padded to the slowest path so parallel dry/wet
    /// signals stay phase aligned. The value is 0 while no insert plug-in
    /// reports latency, and includes the master insert chain.
    pub fn pdc_latency(&self) -> usize {
        self.synth.pdc_latency()
    }

    pub fn position_us(&self) -> u64 {
        self.position.max(0.0) as u64
    }

    pub fn is_finished(&self) -> bool {
        self.finished
    }

    pub fn is_playing(&self) -> bool {
        self.playing
    }

    pub fn play(&mut self) {
        // A finished song starts over. A live-audio song can also be paused on
        // its last block by the UI's end check while `finished` is still
        // false, so treat "at the declared end" the same way; otherwise Play
        // would resume a drained decoder and appear to hang.
        let at_end = self.song_end_us > 0 && self.position + 50_000.0 >= self.song_end_us as f64;
        let restarting = self.finished || at_end;
        if restarting {
            self.humanize_session = false;
        }
        if !self.humanize_session {
            self.humanize_seed = humanize::fresh_seed();
            self.rebuild_events(None);
            self.humanize_session = true;
        }
        if restarting {
            self.seek(0);
        } else {
            let position = self.position.max(0.0);
            self.next_event = self
                .events
                .partition_point(|event| (event.at_us as f64) < position);
        }
        self.playing = true;
        // A previous Stop may have left the declick armed; a new Play must
        // start at full level.
        self.stop_fade_remaining = 0;
        self.stop_fade_total = 0;
        self.fade_at_media = false;
        self.stop_fade_hold = false;
        self.stop_fade_in = false;
        self.reset_after_stop_fade = false;
        // A stream promoted from the retiring list may still have a master
        // fade queued; Play must always start at full level.
        self.fade_total = 0;
        self.fade_remaining = 0;
    }

    pub fn pause(&mut self) {
        // Decoded audio is faded at its source so the MP3 does not cut
        // mid-waveform. MIDI only releases its held notes: the synth, the
        // insert chains and the send/master tails keep running, so plug-in
        // reverbs and delays ring out naturally instead of being cut.
        if self.playing && (self.media.is_some() || (self.has_audio() && self.mkg_live)) {
            self.stop_fade_total = 1024;
            self.stop_fade_remaining = 1024;
            self.fade_at_media = true;
        }
        self.playing = false;
        self.reset_after_stop_fade = false;
        self.active_notes.clear();
        if let Some(monitor) = &self.monitor {
            monitor.clear_notes();
        }
        self.synth.note_off_all(false);
        self.routing.panic_all();
    }

    pub fn stop(&mut self) {
        let was_playing = self.playing;
        self.playing = false;
        self.humanize_session = false;
        self.active_notes.clear();
        if let Some(monitor) = &self.monitor {
            monitor.clear_notes();
        }
        // Do not reset the synthesizer or silence the output here: the caller
        // keeps the stream alive so the insert/send/master effect tails decay
        // naturally. Released MIDI notes fade through their own envelopes.
        self.synth.note_off_all(false);
        self.routing.panic_all();
        let media = self.media.is_some() || (self.has_audio() && self.mkg_live);
        // A media Stop fades the audio that is playing right now. The
        // transport must stay at the current position until that ramp ends:
        // resetting it first made the fade read the top of the file, which
        // sounded as the first note of the song after Stop or at the end.
        let fade = media
            && !self.finished
            && (was_playing || (self.fade_at_media && self.stop_fade_remaining > 0));
        if fade {
            if !self.fade_at_media || self.stop_fade_remaining == 0 {
                self.stop_fade_total = 1024;
                self.stop_fade_remaining = 1024;
                self.fade_at_media = true;
            }
            self.reset_after_stop_fade = true;
        } else {
            if self.position > 0.0 || self.finished {
                self.rewind_sources();
            }
            self.position = 0.0;
            self.next_event = 0;
            self.finished = false;
            self.stop_fade_total = 0;
            self.stop_fade_remaining = 0;
            self.fade_at_media = false;
            self.reset_after_stop_fade = false;
        }
    }

    /// Rewinds every decoded audio source to the start after a transport reset.
    fn rewind_sources(&mut self) {
        if self.media.is_some() {
            if let Some(media) = self.media.as_mut() {
                media.seek(0);
            }
            self.synth.clear_external();
        }
        if let Some(mkg) = self.mkg.as_mut() {
            mkg.seek(0);
            self.synth.clear_mkg();
        }
        if self.has_gtmid() {
            for media in self.gtmid.iter_mut().flatten() {
                media.seek(0);
            }
            self.synth.clear_gtmid();
        }
    }

    /// Called when a media Stop ramp reaches zero: the output stays silent and
    /// `fill` moves the playhead back to the start after the block's position
    /// update (resetting here would be overwritten by it).
    fn finish_stop_fade(&mut self) {
        self.stop_fade_total = 0;
        self.fade_at_media = false;
    }

    pub fn set_volume(&mut self, volume: f32) {
        let volume = volume.clamp(0.0, 2.0);
        self.volume = volume;
        self.synth.set_master_volume(volume);
    }

    /// Play the decoded audio of a karaoke MP3 instead of the synthesizer.
    ///
    /// The audio callback then ignores the synth completely; the lyric
    /// timeline still comes from the parsed [`Song`].
    pub fn open_media(&mut self, path: &std::path::Path) -> anyhow::Result<()> {
        let extension = path
            .extension()
            .and_then(|value| value.to_str())
            .map(|value| value.to_ascii_lowercase())
            .unwrap_or_default();
        self.media_strip = if extension == "mp4" {
            crate::audio::MIXER_MP4
        } else {
            crate::audio::MIXER_MP3
        };
        let mut media = super::media::MediaSource::open(path, self.sample_rate)?;
        if self.media_vocal_auto {
            let (stereo, vocal_right) = media.detect_layout();
            self.media_detected_stereo = stereo;
            self.media_detected_vocal_right = vocal_right;
        }
        // The stream may be rebuilt while a key or speed change is active.
        media.set_pitch_semitones(self.transpose as f32);
        media.set_speed(self.speed);
        self.media = Some(media);
        Ok(())
    }

    /// Sets which stereo side carries the vocal (karaoke MP3s).
    pub fn set_vocal_right(&mut self, right: bool) {
        self.media_vocal_right = right;
    }

    /// Asks the player to detect the stereo layout from the decoded audio,
    /// for files whose metadata does not name the vocal side. Call before
    /// [`Self::open_media`].
    pub fn set_vocal_auto(&mut self, auto: bool) {
        self.media_vocal_auto = auto;
    }

    /// Switches decoded audio between the dual-mono karaoke layout and an
    /// ordinary stereo mix.
    pub fn set_media_stereo(&mut self, stereo: bool) {
        self.media_stereo = stereo;
    }

    /// True when the player is decoding an audio file instead of the synth.
    pub fn has_media(&self) -> bool {
        self.media.is_some()
    }

    /// Attach the full-mix Ogg track of an MKG song.
    ///
    /// `replaced` is a bit mask of MIDI channels (bit 0 = channel 1) whose
    /// notes are muted while `live` is on. The drum channel is never included.
    pub fn open_mkg(&mut self, bytes: Vec<u8>, replaced: u16, live: bool) -> anyhow::Result<()> {
        let mut media = super::media::MediaSource::open_bytes(bytes, self.sample_rate)
            .context("opening the MKG audio")?;
        media.set_pitch_semitones(self.transpose as f32);
        media.set_speed(self.speed);
        self.mkg = Some(media);
        self.mkg_replaced = replaced;
        self.mkg_live = live;
        self.gtmid = Default::default();
        self.synth.clear_external();
        Ok(())
    }

    /// Attach 1–3 GTMID guitar layers. Notes on GM guitar programs are muted
    /// while Live mode is on.
    pub fn open_gtmid(&mut self, tracks: [Option<Vec<u8>>; 3], live: bool) -> anyhow::Result<()> {
        let mut sources: [Option<super::media::MediaSource>; 3] = Default::default();
        for (slot, bytes) in tracks.into_iter().enumerate() {
            let Some(bytes) = bytes else {
                continue;
            };
            let mut media = super::media::MediaSource::open_bytes(bytes, self.sample_rate)
                .context("opening the GTMID guitar audio")?;
            media.set_pitch_semitones(self.transpose as f32);
            media.set_speed(self.speed);
            sources[slot] = Some(media);
        }
        self.gtmid = sources;
        self.mkg = None;
        self.mkg_replaced = 0;
        self.mkg_live = live;
        self.synth.clear_external();
        Ok(())
    }

    /// True when the player has GTMID guitar layers.
    pub fn has_gtmid(&self) -> bool {
        self.gtmid.iter().any(Option::is_some)
    }

    /// True when the player has an MKG audio track.
    pub fn has_mkg(&self) -> bool {
        self.mkg.is_some()
    }

    /// Switch an MKG song between Live and MIDI mode.
    pub fn set_mkg_live(&mut self, live: bool) {
        if self.mkg.is_none() && !self.has_gtmid() {
            self.mkg_live = live;
            return;
        }
        if self.mkg_live == live {
            self.mkg_live = live;
            return;
        }
        if self.mkg.is_none() {
            if live {
                for media in self.gtmid.iter_mut().flatten() {
                    media.seek(self.position.max(0.0) as u64);
                }
            }
            self.mkg_live = live;
            return;
        }
        if live {
            // The Ogg track has not been read while MIDI mode was active, so
            // align it with the MIDI playhead before it becomes audible.
            if let Some(media) = self.mkg.as_mut() {
                media.seek(self.position.max(0.0) as u64);
            }
            self.mkg_live = true;
            // Notes on the replaced channels must stop now; their note-offs
            // are ignored while Live mode is on.
            let notes: Vec<ActiveNote> = self
                .active_notes
                .iter()
                .copied()
                .filter(|note| self.mkg_replaced & (1u16 << note.channel.clamp(0, 15) as u16) != 0)
                .collect();
            for note in notes {
                self.send_active_note(&note, self.transpose, false);
                self.forget_note(note.channel, note.source_key);
            }
        } else {
            self.mkg_live = false;
            self.synth.clear_mkg();
            if self.playing {
                self.resume_replaced_notes();
            }
        }
    }

    /// Replace or clear the active rhythm override.
    ///
    /// With a song loaded, the generated drum events are rebuilt around the
    /// current playhead. In the idle preview the rhythm starts a standalone
    /// drum loop at `bpm` until a song takes over.
    pub fn set_rhythm(&mut self, rhythm: Option<Arc<crate::rhythm::Rhythm>>, bpm: f64) {
        self.rhythm_bpm = if bpm.is_finite() {
            bpm.clamp(20.0, 200.0)
        } else {
            120.0
        };
        self.release_rhythm_notes();
        self.rhythm_fill = None;
        self.rhythm = rhythm;
        if self.has_song {
            self.rebuild_events(None);
            self.reseat_events();
        } else {
            self.events.clear();
            self.next_event = 0;
            self.rhythm_next_bar = 0;
            self.rhythm_next_us = 0.0;
            self.rhythm_segment_bar = 0;
            self.rhythm_segment_us = 0.0;
            self.rhythm_kept_bar = None;
            self.position = 0.0;
            self.finished = false;
            self.ensure_standalone_rhythm_events();
        }
    }

    fn standalone_bar_us(&self) -> f64 {
        60_000_000.0 / self.rhythm_bpm.max(1.0) * 4.0
    }

    /// Standalone bar containing `position`: `(bar index, bar start, bar end)`.
    fn standalone_bar_at(&self, position: f64) -> (u64, f64, f64) {
        if let Some((bar, start, end)) = self.rhythm_kept_bar
            && position >= start
            && position < end
        {
            return (bar, start, end);
        }
        let bar_us = self.standalone_bar_us();
        let delta = ((position - self.rhythm_segment_us).max(0.0) / bar_us).floor() as u64;
        let bar = self.rhythm_segment_bar + delta;
        let start = self.rhythm_segment_us + delta as f64 * bar_us;
        (bar, start, start + bar_us)
    }

    /// Change the standalone drum-loop tempo (no song loaded).
    ///
    /// The current bar finishes at its old timing; the new tempo applies from
    /// the next bar line so adjusting the BPM does not stutter or retrigger
    /// the loop.
    pub fn set_rhythm_bpm(&mut self, bpm: f64) {
        if !bpm.is_finite() {
            return;
        }
        let new_bpm = bpm.clamp(20.0, 200.0);
        let old_bpm = self.rhythm_bpm;
        if self.has_song || self.rhythm.is_none() {
            self.rhythm_bpm = new_bpm;
            return;
        }
        if (new_bpm - old_bpm).abs() < 1e-9 {
            return;
        }
        let pos = self.position.max(0.0);
        let (bar, bar_start, boundary) = self.standalone_bar_at(pos);
        self.rhythm_bpm = new_bpm;
        // Keep the current bar's remaining events, including note-offs that
        // land on the bar line (dropping those would leave held voices stuck
        // and build up loud overlapping hits while dragging the BPM).
        self.truncate_rhythm_events_before(boundary);
        self.rhythm_segment_bar = bar + 1;
        self.rhythm_segment_us = boundary;
        self.rhythm_kept_bar = Some((bar, bar_start, boundary));
        self.rhythm_next_bar = bar + 1;
        self.rhythm_next_us = boundary;
        self.append_standalone_rhythm_events();
        self.events.sort_by_key(|event| event.at_us);
        self.next_event = self
            .events
            .partition_point(|event| (event.at_us as f64) < pos);
    }

    /// F2: trigger the fill-in according to the current beat of the bar.
    ///
    /// * Beat 1: full-bar fill in the current bar, immediately.
    /// * Beat 2: the second half of the fill (beats 3–4), entering on beat 3.
    /// * Beat 3: the second half of the fill immediately for beats 3–4.
    /// * Beat 4: full-bar fill on the next bar.
    ///
    /// The fill always keeps the bar's normal tempo and starts on the bar/beat
    /// grid (never at the exact press time), so pressing slightly early or
    /// late cannot shift the pattern off the beat. Hits already behind the
    /// playhead are skipped. Main resumes on the bar line.
    pub fn rhythm_fill(&mut self) {
        if self.rhythm.is_none() || self.finished {
            return;
        }
        let Some(rhythm) = self.rhythm.clone() else {
            return;
        };
        if self.has_song {
            let division = u64::from(self.tempo_map.division.max(1));
            let bar_ticks = division * 4;
            let pos = self.position.max(0.0);
            let tick = self.tempo_map.us_to_tick(pos as u64);
            let bar = tick / bar_ticks;
            let beat = (tick % bar_ticks) / division;
            let bar_start_us = self.tempo_map.tick_to_us(bar.saturating_mul(bar_ticks)) as f64;
            let bar_end_us =
                self.tempo_map
                    .tick_to_us((bar + 1).saturating_mul(bar_ticks)) as f64;
            let bar_us = (bar_end_us - bar_start_us).max(1.0);
            let half_bar_us = bar_start_us + 0.5 * bar_us;
            let fill = match beat {
                0 => RhythmFill {
                    bar,
                    pattern_from: 0.0,
                    pattern_to: 1.0,
                    start_us: bar_start_us,
                    cutoff_us: bar_end_us,
                },
                1 => RhythmFill {
                    bar,
                    pattern_from: 0.5,
                    pattern_to: 1.0,
                    start_us: half_bar_us,
                    cutoff_us: bar_end_us,
                },
                2 => RhythmFill {
                    bar,
                    pattern_from: 0.5,
                    pattern_to: 1.0,
                    start_us: half_bar_us,
                    cutoff_us: bar_end_us,
                },
                _ => {
                    let next_start = bar_end_us;
                    let next_end = self
                        .tempo_map
                        .tick_to_us((bar + 2).saturating_mul(bar_ticks))
                        as f64;
                    RhythmFill {
                        bar: bar + 1,
                        pattern_from: 0.0,
                        pattern_to: 1.0,
                        start_us: next_start,
                        cutoff_us: next_end,
                    }
                }
            };
            self.rhythm_fill = Some(fill);
            self.rebuild_events(None);
            self.reseat_events();
        } else {
            let pos = self.position.max(0.0);
            let (bar, bar_start, bar_end) = self.standalone_bar_at(pos);
            let bar_us = (bar_end - bar_start).max(1.0);
            let phase_beats = ((pos - bar_start) / bar_us * 4.0).clamp(0.0, 4.0);
            let beat = (phase_beats.floor() as u64).min(3);
            let half_bar_us = bar_start + 0.5 * bar_us;
            let fill = match beat {
                0 => RhythmFill {
                    bar,
                    pattern_from: 0.0,
                    pattern_to: 1.0,
                    start_us: bar_start,
                    cutoff_us: bar_end,
                },
                1 => RhythmFill {
                    bar,
                    pattern_from: 0.5,
                    pattern_to: 1.0,
                    start_us: half_bar_us,
                    cutoff_us: bar_end,
                },
                2 => RhythmFill {
                    bar,
                    pattern_from: 0.5,
                    pattern_to: 1.0,
                    start_us: half_bar_us,
                    cutoff_us: bar_end,
                },
                _ => {
                    let (next_bar, next_start, next_end) = self.standalone_bar_at(bar_end);
                    RhythmFill {
                        bar: next_bar,
                        pattern_from: 0.0,
                        pattern_to: 1.0,
                        start_us: next_start,
                        cutoff_us: next_end,
                    }
                }
            };
            self.rhythm_fill = Some(fill);
            // Rebuild from the target bar onward; earlier bars/current Main
            // stay as they are.
            let target_start = if fill.bar == bar {
                bar_start
            } else {
                fill.start_us
            };
            let target_end = if fill.bar == bar {
                bar_end
            } else {
                fill.cutoff_us
            };
            let target_bar_us = (target_end - target_start).max(1.0);
            self.truncate_rhythm_events_before(target_start);
            push_rhythm_bar_events(
                &mut self.events,
                &rhythm,
                target_start,
                target_bar_us,
                Some(fill),
            );
            self.rhythm_next_bar = fill.bar + 1;
            self.rhythm_next_us = target_end;
            self.append_standalone_rhythm_events();
            self.events.sort_by_key(|event| event.at_us);
            self.next_event = self
                .events
                .partition_point(|event| (event.at_us as f64) < pos);
        }
    }

    /// Drop scheduled rhythm events from `boundary` onward while keeping
    /// note-offs that land on the bar line, so voices started before the
    /// boundary are released instead of sticking.
    fn truncate_rhythm_events_before(&mut self, boundary: f64) {
        let split = self
            .events
            .partition_point(|event| (event.at_us as f64) < boundary - 2.0);
        let near_end = self
            .events
            .partition_point(|event| (event.at_us as f64) <= boundary + 2.0);
        let mut write = split;
        for read in split..near_end {
            if matches!(self.events[read].kind, PlayKind::NoteOff { .. }) {
                self.events[write] = self.events[read].clone();
                write += 1;
            }
        }
        self.events.truncate(write);
    }

    fn reseat_events(&mut self) {
        let position = self.position.max(0.0);
        self.next_event = self
            .events
            .partition_point(|event| (event.at_us as f64) < position);
    }

    /// Release every sounding channel-10 note before switching or ending the
    /// rhythm override so no old hit hangs.
    fn release_rhythm_notes(&mut self) {
        let notes: Vec<ActiveNote> = self
            .active_notes
            .iter()
            .copied()
            .filter(|note| note.channel == 9)
            .collect();
        for note in notes {
            self.send_active_note(&note, self.transpose, false);
            self.forget_note(note.channel, note.source_key);
        }
    }

    /// Append the next block of standalone drum-loop bars for the idle
    /// preview player.
    fn ensure_standalone_rhythm_events(&mut self) {
        if self.has_song || self.rhythm.is_none() || self.next_event < self.events.len() {
            return;
        }
        if self.next_event > 1024 {
            self.events.drain(..self.next_event);
            self.next_event = 0;
        }
        self.append_standalone_rhythm_events();
    }

    /// Append the next block of standalone drum-loop bars for the idle
    /// preview player.
    fn append_standalone_rhythm_events(&mut self) {
        let Some(rhythm) = self.rhythm.clone() else {
            return;
        };
        let bar_us = 60_000_000.0 / self.rhythm_bpm.max(1.0) * 4.0;
        let mut start_us = self.rhythm_next_us;
        let mut bar = self.rhythm_next_bar;
        for _ in 0..RHYTHM_STANDALONE_BLOCK_BARS {
            push_rhythm_bar_events(&mut self.events, &rhythm, start_us, bar_us, None);
            start_us += bar_us;
            bar += 1;
        }
        self.events.sort_by_key(|event| event.at_us);
        self.rhythm_next_bar = bar;
        self.rhythm_next_us = start_us;
    }

    /// Share the current sound-effect slot with the controller UI.
    pub fn set_sfx_status(&mut self, status: Arc<AtomicU8>) {
        status.store(0, Ordering::Relaxed);
        self.sfx_status = Some(status);
    }

    /// Share a counter that is bumped whenever a queued song takes over this
    /// player. The UI uses it to tell a stale position from the new song.
    pub fn set_load_generation(&mut self, generation: Arc<AtomicU64>) {
        self.load_generation = Some(generation);
    }

    /// Share the playhead the UI reads. It is written at the end of every
    /// block before the load generation is released.
    pub fn set_position_counter(&mut self, position: Arc<AtomicU64>) {
        self.position_counter = Some(position);
    }

    /// Share the latest output RMS (`f32` bits) for visualizers such as DMX.
    pub fn set_audio_energy(&mut self, energy: Arc<AtomicU32>) {
        self.audio_energy = Some(energy);
    }

    /// Start (or restart) a one-shot sound effect.
    ///
    /// If another effect is playing it fades out first, so two effects never
    /// overlap. The new effect starts from the beginning even when the same
    /// slot is pressed again.
    pub fn play_sound_effect(&mut self, index: u8, samples: Arc<Vec<f32>>) {
        if samples.len() < 2 {
            return;
        }
        if self.sfx.is_some() {
            self.sfx_pending = Some((index, samples));
            if let Some(current) = self.sfx.as_mut() {
                current.fade_in_left = 0;
                current.fade_out_left = self.sfx_fade_frames;
            }
        } else {
            self.start_sound_effect(index, samples);
        }
    }

    /// Fade out the current effect (the controller's STOP button).
    pub fn stop_sound_effect(&mut self) {
        self.sfx_pending = None;
        if let Some(current) = self.sfx.as_mut() {
            current.fade_in_left = 0;
            current.fade_out_left = self.sfx_fade_frames;
        } else if let Some(status) = &self.sfx_status {
            status.store(0, Ordering::Relaxed);
        }
    }

    fn start_sound_effect(&mut self, index: u8, samples: Arc<Vec<f32>>) {
        self.sfx = Some(SfxPlayback {
            samples,
            position: 0,
            fade_in_left: self.sfx_fade_frames,
            fade_out_left: 0,
        });
        if let Some(status) = &self.sfx_status {
            status.store(index, Ordering::Relaxed);
        }
    }

    /// Mix one output block of the current sound effect into its mixer strip.
    ///
    /// This runs for every transport state: an effect keeps playing while the
    /// song is paused, stopped or finished, as requested for the controller.
    fn fill_sfx(&mut self, frames: usize) {
        if frames == 0 {
            return;
        }
        self.sfx_left.resize(frames, 0.0);
        self.sfx_right.resize(frames, 0.0);
        self.sfx_left[..frames].fill(0.0);
        self.sfx_right[..frames].fill(0.0);
        if self.sfx.is_none()
            && let Some((index, samples)) = self.sfx_pending.take()
        {
            self.start_sound_effect(index, samples);
        }
        let had_effect = self.sfx.is_some();
        let mut stop_after = false;
        let fade = self.sfx_fade_frames.max(1) as f32;
        if let Some(effect) = self.sfx.as_mut() {
            let total_frames = effect.samples.len() / 2;
            let fading_out = effect.fade_out_left > 0;
            for frame in 0..frames {
                if effect.position >= total_frames || (fading_out && effect.fade_out_left == 0) {
                    stop_after = true;
                    break;
                }
                let base = effect.position * 2;
                let mut left = effect.samples[base];
                let mut right = effect.samples[base + 1];
                if effect.fade_in_left > 0 {
                    let gain = 1.0 - effect.fade_in_left as f32 / fade;
                    left *= gain;
                    right *= gain;
                    effect.fade_in_left -= 1;
                }
                if effect.fade_out_left > 0 {
                    let gain = effect.fade_out_left as f32 / fade;
                    left *= gain;
                    right *= gain;
                    effect.fade_out_left -= 1;
                }
                self.sfx_left[frame] = left;
                self.sfx_right[frame] = right;
                effect.position += 1;
            }
            if effect.position >= total_frames || (fading_out && effect.fade_out_left == 0) {
                stop_after = true;
            }
        }
        if stop_after {
            self.sfx = None;
            if let Some((index, samples)) = self.sfx_pending.take() {
                self.start_sound_effect(index, samples);
            } else if let Some(status) = &self.sfx_status {
                status.store(0, Ordering::Relaxed);
            }
        }
        if had_effect {
            self.synth
                .push_sfx_stereo(&self.sfx_left[..frames], &self.sfx_right[..frames]);
        }
    }

    /// Whether an MKG/GTMID audio container is attached.
    fn has_audio(&self) -> bool {
        self.mkg.is_some() || self.has_gtmid()
    }

    /// Whether `channel` is replaced by the MKG audio in Live mode.
    fn mkg_replaces(&self, channel: i32) -> bool {
        self.mkg_live
            && (0..16).contains(&channel)
            && self.mkg_replaced & (1u16 << channel as u16) != 0
    }

    /// Whether a note on `channel` is a guitar program replaced by GTMID.
    fn gtmid_replaces(&self, channel: i32) -> bool {
        self.mkg_live
            && self.has_gtmid()
            && (0..16).contains(&channel)
            && self.source_program[channel as usize] >= 0
            && crate::gtmid::is_guitar_program_0based(self.source_program[channel as usize] as u8)
    }

    /// Voice/drum fixes for the current song, plus the click track.
    ///
    /// Everything applies immediately: programs whose mapping changed are sent
    /// again so a lock is audible without restarting the song, and the click
    /// track is rebuilt around the current playhead.
    pub fn set_midi_options(&mut self, options: MidiOptions) {
        let sysex_was = self.midi.sysex;
        // Re-mapping a drum key while it sounds would leave the note ringing,
        // because its note-off would be translated with the new mapping.
        let drum_keys_changed = self.midi.lock_kick != options.lock_kick
            || self.midi.kick_note != options.kick_note
            || self.midi.lock_snare != options.lock_snare
            || self.midi.snare_note != options.snare_note;
        if drum_keys_changed {
            self.release_remapped_drums(&options);
        }
        let metronome_changed = self.midi.metronome != options.metronome
            || self.midi.metronome_hihat != options.metronome_hihat
            || self.midi.metronome_first != options.metronome_first
            || self.midi.metronome_other != options.metronome_other;
        self.midi = options;
        self.synth.set_metronome_routing(
            self.midi.metronome,
            self.midi.metronome_first,
            self.midi.metronome_other,
        );

        for channel in 0..16 {
            let source = self.source_program[channel];
            if source < 0 {
                continue;
            }
            let mapped = map_program(&self.midi, channel as i32, source);
            if self.sent_program[channel] != mapped || (channel == 9 && self.midi.lock_drum_kit) {
                if channel == 9 && self.midi.lock_drum_kit {
                    self.pin_drum_bank();
                }
                let route = self.program_route(channel as i32, mapped);
                if route == MidiRoute::Internal {
                    self.synth
                        .process_midi_message(channel as i32, 0xC0, mapped, 0);
                }
                self.send_to_route(
                    route,
                    &[0xC0 | channel_byte(channel as i32), midi_data(mapped)],
                );
                self.sent_program[channel] = mapped;
            }
        }

        self.apply_drum_kit();

        if self.midi.sysex && !sysex_was {
            if let Some(sysex) = self.midi.reset.sysex() {
                self.routing.send_all(sysex);
            }
        }

        if metronome_changed {
            self.rebuild_metronome();
            // Skip the clicks that are already behind the playhead.
            let position = self.position.max(0.0) as u64;
            self.next_event = self.events.partition_point(|event| event.at_us <= position);
        }
    }

    /// Replace the external outputs and the per-channel routing.
    ///
    /// The programs and controllers that are in effect at the playhead are
    /// replayed, so the devices start in sync even in the middle of a song.
    pub fn set_midi_routing(&mut self, routing: MidiRouting) {
        self.routing.panic_all();
        self.routing = routing;
        if self.midi.sysex {
            if let Some(sysex) = self.midi.reset.sysex() {
                self.routing.send_all(sysex);
            }
        }
        let position = self.position_us();
        self.seek(position);
    }

    /// Apply a MIDI reset right now.
    ///
    /// The local synthesizer is always reset, and every external device gets the
    /// controller reset plus the selected SysEx (when it has one). The song's
    /// programs and controllers are then rebuilt at the playhead so the music
    /// continues correctly.
    pub fn reset_midi(&mut self, reset: MidiReset) {
        self.active_notes.clear();
        self.routing.reset_all();
        if let Some(sysex) = reset.sysex() {
            self.routing.send_all(sysex);
        }
        let position = self.position_us();
        self.seek(position);
    }

    /// Program that is actually sounding on `channel` (0 when the file has
    /// not selected one).
    fn effective_program(&self, channel: i32) -> u8 {
        if !(0..16).contains(&channel) {
            return 0;
        }
        let channel = channel as usize;
        let program = if self.sent_program[channel] >= 0 {
            self.sent_program[channel]
        } else {
            self.source_program[channel]
        };
        program.clamp(0, 127) as u8
    }

    /// Route for `channel`.
    fn route_for(&self, channel: i32) -> MidiRoute {
        if !(0..16).contains(&channel) {
            return MidiRoute::Internal;
        }
        self.routing
            .route_for(channel as usize, self.effective_program(channel))
    }

    /// Route for a program change that selects `program` on `channel`.
    fn program_route(&self, channel: i32, program: i32) -> MidiRoute {
        if !(0..16).contains(&channel) {
            return MidiRoute::Internal;
        }
        self.routing
            .route_for(channel as usize, program.clamp(0, 127) as u8)
    }

    /// Apply the instrument-group volume and velocity window to one note.
    fn group_velocity(&self, channel: i32, velocity: i32) -> i32 {
        if !(0..16).contains(&channel) {
            return velocity;
        }
        group_scaled_velocity(
            &self.midi,
            channel,
            self.effective_program(channel),
            velocity,
        )
    }

    /// Apply the drum-group volume and velocity window to one note.
    fn drum_velocity(&self, key: i32, velocity: i32) -> i32 {
        if velocity <= 0 {
            return velocity;
        }
        drum_scaled_velocity(&self.midi, key, velocity)
    }

    /// True when `channel` is played by the built-in synthesizer.
    fn channel_on_synth(&self, channel: i32) -> bool {
        self.route_for(channel) == MidiRoute::Internal
    }

    /// Forward one message to the destination selected for `channel`.
    fn send_to_midi_out(&mut self, channel: i32, message: &[u8]) {
        // Drum notes follow their own group, even when the message is sent by
        // a path that only knows the channel (drum-key remapping, for example).
        let note = message
            .first()
            .is_some_and(|status| matches!(status & 0xF0, 0x80 | 0x90));
        let route = if channel == 9 && note {
            self.routing
                .route_for_drum(message.get(1).copied().unwrap_or(0))
        } else {
            self.route_for(channel)
        };
        self.send_to_route(route, message);
    }

    /// Send one message to an external output or a VSTi instrument.
    fn send_to_route(&mut self, route: MidiRoute, message: &[u8]) {
        match route {
            MidiRoute::Internal => {}
            MidiRoute::Output(_) => self.routing.send(route, message),
            MidiRoute::Vsti(slot) => self.synth.instrument_midi(slot, message),
        }
    }

    /// Start a note on the destination selected by `route`.
    fn note_on_route(&mut self, route: MidiRoute, channel: i32, key: i32, velocity: i32) {
        match route {
            MidiRoute::Internal => self.synth.note_on(channel, key, velocity),
            MidiRoute::Output(_) => self.routing.send(
                route,
                &[
                    0x90 | channel_byte(channel),
                    midi_data(key),
                    midi_data(velocity),
                ],
            ),
            MidiRoute::Vsti(slot) => {
                self.synth.instrument_note_on(slot, channel, key, velocity);
            }
        }
    }

    /// Release a note on the destination selected by `route`.
    fn note_off_route(&mut self, route: MidiRoute, channel: i32, key: i32) {
        match route {
            MidiRoute::Internal => self.synth.note_off(channel, key),
            MidiRoute::Output(_) => self
                .routing
                .send(route, &[0x80 | channel_byte(channel), midi_data(key), 0]),
            MidiRoute::Vsti(slot) => {
                self.synth.instrument_note_off(slot, channel, key);
            }
        }
    }

    /// Silence one channel on the destination selected by `route`.
    fn channel_off_route(&mut self, route: MidiRoute, channel: u8) {
        match route {
            MidiRoute::Internal => self.synth.note_off_all_channel(channel as i32, true),
            MidiRoute::Output(_) => self.routing.channel_off(route, channel),
            MidiRoute::Vsti(slot) => {
                self.synth.instrument_all_notes_off(slot, Some(channel));
            }
        }
    }

    /// Put the drum channel back in the percussion bank (128).
    ///
    /// rustysynth turns a bank select on channel 10 into `128 + CC0` and falls
    /// back to the standard kit when that bank has no such patch. Files that
    /// send CC0 = 120 (very common) would therefore ignore the locked kit.
    fn pin_drum_bank(&mut self) {
        if self.channel_on_synth(9) {
            self.synth.process_midi_message(9, 0xB0, 0, 0);
        }
        self.send_to_midi_out(9, &[0xB0 | 9, 0, 0]);
    }

    /// Send the locked drum kit when the file never selects one.
    fn apply_drum_kit(&mut self) {
        if !self.midi.lock_drum_kit || self.source_program[9] >= 0 {
            return;
        }
        let patch = i32::from(self.midi.drum_program);
        self.pin_drum_bank();
        if self.channel_on_synth(9) {
            self.synth.process_midi_message(9, 0xC0, patch, 0);
        }
        self.send_to_midi_out(9, &[0xC0 | 9, midi_data(patch)]);
        self.sent_program[9] = patch;
    }

    fn rebuild_metronome(&mut self) {
        self.click_events.clear();
        if self.midi.metronome {
            let mut clicks = Vec::with_capacity(self.beats.len() * 2);
            for &(tick, first) in &self.beats {
                let at = self.tempo_map.tick_to_us(tick);
                let note = beat_note(&self.midi, first);
                // The closed hi-hat is much quieter than the claves it replaces in
                // most SoundFonts, so it is played at full velocity.
                let velocity = if self.midi.metronome_hihat { 127 } else { 100 };
                clicks.push(PlayEvent {
                    at_us: at,
                    kind: PlayKind::NoteOn {
                        channel: 9,
                        key: note,
                        velocity,
                    },
                    metronome: true,
                    rhythm: false,
                    humanize_hit: None,
                    humanize_first_bar: false,
                });
                clicks.push(PlayEvent {
                    at_us: at + 40_000,
                    kind: PlayKind::NoteOff {
                        channel: 9,
                        key: note,
                    },
                    metronome: true,
                    rhythm: false,
                    humanize_hit: None,
                    humanize_first_bar: false,
                });
            }
            self.click_events = clicks;
        }
        self.rebuild_events(None);
        self.next_event = 0;
    }

    /// Rebuild the play schedule from the untouched song events plus the
    /// metronome clicks, applying humanize timing and velocity in one pass.
    ///
    /// `drop_through_us` excludes events already behind the playhead when the
    /// humanize values change live, so a delayed note that was already played
    /// cannot move back into the future and trigger twice.
    fn rebuild_events(&mut self, drop_through_us: Option<f64>) {
        let rhythm_override = if self.has_song {
            self.rhythm.clone()
        } else {
            None
        };
        let mut events = Vec::with_capacity(self.base_events.len() + self.click_events.len());
        for source in self.base_events.iter().chain(self.click_events.iter()) {
            // While a rhythm is active it replaces the song's own drum notes.
            // Program/controller events on channel 10 stay so the chosen drum
            // kit, volume and pan still apply.
            if rhythm_override.is_some()
                && !source.metronome
                && matches!(
                    source.kind,
                    PlayKind::NoteOn { channel: 9, .. } | PlayKind::NoteOff { channel: 9, .. }
                )
            {
                continue;
            }
            if drop_through_us.is_some_and(|cutoff| (source.at_us as f64) <= cutoff) {
                continue;
            }
            let mut event = source.clone();
            if self.humanize.enabled
                && !event.metronome
                && !event.rhythm
                && let Some(hit) = event.humanize_hit
            {
                let key = match &event.kind {
                    PlayKind::NoteOn {
                        channel: 9, key, ..
                    }
                    | PlayKind::NoteOff { channel: 9, key } => Some(*key),
                    _ => None,
                };
                if let Some(key) = key {
                    let note = key.clamp(0, 127) as u8;
                    if !humanize::is_locked(&self.humanize, note, event.humanize_first_bar) {
                        let category = humanize::category(note);
                        let timing_ms = self.humanize.timing_ms(category);
                        if timing_ms > 0.0 {
                            let factor = humanize::timing_factor(self.humanize_seed, hit);
                            let offset = humanize::timing_offset_us(timing_ms, factor);
                            event.at_us = (event.at_us as i64 + offset).max(0) as u64;
                        }
                        if let PlayKind::NoteOn { velocity, .. } = &mut event.kind {
                            let amount = self.humanize.velocity_amount(category);
                            if amount > 0.0 && *velocity > 0 {
                                let factor = humanize::velocity_factor(self.humanize_seed, hit);
                                let delta = humanize::velocity_offset(amount, factor);
                                *velocity = (*velocity + delta).clamp(1, 127);
                            }
                        }
                    }
                }
            }
            events.push(event);
        }
        if let Some(rhythm) = rhythm_override {
            let bar_ticks = u64::from(self.tempo_map.division.max(1)) * 4;
            let limit_us = self.end_us.max(self.song_end_us as f64).max(0.0);
            let mut bar = 0u64;
            while bar < 200_000 {
                let start_tick = bar.saturating_mul(bar_ticks);
                let start_us = self.tempo_map.tick_to_us(start_tick);
                if bar > 0 && start_us as f64 > limit_us {
                    break;
                }
                let end_us = self
                    .tempo_map
                    .tick_to_us(start_tick.saturating_add(bar_ticks));
                let bar_us = end_us.saturating_sub(start_us).max(1) as f64;
                let fill = self.rhythm_fill.filter(|fill| fill.bar == bar);
                push_rhythm_bar_events(&mut events, &rhythm, start_us as f64, bar_us, fill);
                bar += 1;
            }
        }
        events.sort_by_key(|event| event.at_us);
        self.events = events;
        self.events_partial = drop_through_us.is_some();
    }

    /// Apply new drum-note humanize options; changes take effect immediately.
    pub fn set_humanize(&mut self, options: HumanizeOptions) {
        let options = options.sanitised();
        if self.humanize == options {
            return;
        }
        self.humanize = options;
        if self.base_events.is_empty() {
            return;
        }
        let position = self.position.max(0.0);
        let cutoff = (position > 0.0).then_some(position);
        self.rebuild_events(cutoff);
        self.next_event = self
            .events
            .partition_point(|event| (event.at_us as f64) < position);
    }

    /// Change the key.
    ///
    /// What happens to the notes that are already sounding depends on
    /// [`MidiOptions::transpose_mode`]:
    ///
    /// * `All` retunes every channel in one pass (Roland "All Tuner").
    /// * `Wolf` does the same channel by channel.
    /// * `Recovery` cuts them and only transposes what follows.
    pub fn set_transpose(&mut self, semitones: i32) {
        let previous = self.transpose;
        let next = semitones.clamp(-24, 24);
        if next == previous {
            return;
        }
        self.transpose = next;
        // Decoded audio follows the same key change through the pitch shifter.
        if let Some(media) = self.media.as_mut() {
            media.set_pitch_semitones(next as f32);
        }
        if let Some(media) = self.mkg.as_mut() {
            media.set_pitch_semitones(next as f32);
        }
        for media in self.gtmid.iter_mut().flatten() {
            media.set_pitch_semitones(next as f32);
        }
        if let Some(monitor) = &self.monitor {
            monitor.clear_notes();
        }
        match self.midi.transpose_mode {
            TransposeMode::Recovery => {
                self.active_notes.clear();
                self.synth.note_off_all(true);
                self.routing.panic_all();
            }
            TransposeMode::All => self.retrigger_notes(previous, false),
            TransposeMode::Wolf => self.retrigger_notes(previous, true),
        }
    }

    /// Stop the sounding drum notes whose key would be remapped.
    ///
    /// Without this a note that is already playing would get its note-off
    /// translated with the new mapping and ring until the song ends.
    fn release_remapped_drums(&mut self, options: &MidiOptions) {
        let notes: Vec<ActiveNote> = self
            .active_notes
            .iter()
            .copied()
            .filter(|note| note.channel == 9)
            .collect();
        let mut released: Vec<i32> = Vec::new();
        for note in notes {
            let old_key = map_key(&self.midi, 9, note.source_key);
            if old_key == map_key(options, 9, note.source_key) {
                continue;
            }
            if self.channel_on_synth(9) {
                self.synth.note_off(9, old_key);
            }
            self.send_to_midi_out(9, &[0x80 | 9, midi_data(old_key), 0]);
            released.push(note.source_key);
        }
        self.active_notes
            .retain(|note| !(note.channel == 9 && released.contains(&note.source_key)));
    }

    /// Re-send the sounding notes so they follow the new key.
    fn retrigger_notes(&mut self, previous: i32, per_channel: bool) {
        // The drum channel is never transposed, so retriggering it would only
        // add an extra (wrong) hit.
        let notes: Vec<ActiveNote> = self
            .active_notes
            .iter()
            .copied()
            .filter(|note| note.channel != 9)
            .collect();
        if per_channel {
            for channel in 0..16 {
                for note in notes.iter().filter(|note| note.channel == channel) {
                    self.send_active_note(note, previous, false);
                }
                for note in notes.iter().filter(|note| note.channel == channel) {
                    self.send_active_note(note, self.transpose, true);
                }
            }
        } else {
            for note in &notes {
                self.send_active_note(note, previous, false);
            }
            for note in &notes {
                self.send_active_note(note, self.transpose, true);
            }
        }
    }

    /// Send one note on/off for a sounding note at `transpose`.
    fn send_active_note(&mut self, note: &ActiveNote, transpose: i32, on: bool) {
        let total = transpose + self.channel_transpose[note.channel as usize];
        let key = map_key(
            &self.midi,
            note.channel,
            transpose_key(note.channel, note.source_key, total),
        );
        if on {
            if self.channel_on_synth(note.channel) {
                self.synth.note_on(note.channel, key, note.velocity);
            }
            self.send_to_midi_out(
                note.channel,
                &[
                    0x90 | channel_byte(note.channel),
                    midi_data(key),
                    midi_data(note.velocity),
                ],
            );
        } else {
            if self.channel_on_synth(note.channel) {
                self.synth.note_off(note.channel, key);
            }
            self.send_to_midi_out(
                note.channel,
                &[0x80 | channel_byte(note.channel), midi_data(key), 0],
            );
        }
        if let Some(monitor) = &self.monitor {
            let channel = note.channel.clamp(0, 15) as u8;
            let key = key.clamp(0, 127) as u8;
            if on {
                monitor.note_on(channel, key, note.velocity.clamp(1, 127) as u8);
            } else {
                monitor.note_off(channel, key);
            }
        }
    }

    /// Forget one sounding note (the note-off was played or the note ended).
    fn forget_note(&mut self, channel: i32, source_key: i32) {
        if let Some(index) = self
            .active_notes
            .iter()
            .position(|note| note.channel == channel && note.source_key == source_key)
        {
            self.active_notes.remove(index);
        }
    }

    /// Change the playback speed. 1.0 keeps the song's own tempo; 1.5 plays it
    /// half again as fast.
    pub fn set_speed(&mut self, speed: f64) {
        if speed.is_finite() {
            self.speed = speed.clamp(0.1, 10.0);
            if let Some(media) = self.media.as_mut() {
                media.set_speed(self.speed);
            }
            if let Some(media) = self.mkg.as_mut() {
                media.set_speed(self.speed);
            }
            for media in self.gtmid.iter_mut().flatten() {
                media.set_speed(self.speed);
            }
        }
    }

    /// Attach the live monitor shown by the MIDI Controller.
    pub fn set_monitor(&mut self, monitor: Arc<MidiMonitor>) {
        monitor.reset();
        monitor.set_muted_mask(self.muted_channels);
        for channel in 0..16 {
            monitor.set_volume(channel as u8, self.channel_volume[channel]);
            if self.sent_program[channel] >= 0 {
                monitor.set_program(
                    channel as u8,
                    self.sent_program[channel].clamp(0, 127) as u8,
                );
            }
        }
        self.monitor = Some(monitor);
    }

    /// Replace the complete mute mask (used by Solo).
    pub fn set_channel_mutes(&mut self, mask: u16) {
        let changed = mask ^ self.muted_channels;
        for channel in 0..16u8 {
            if changed & (1u16 << channel) != 0 {
                self.set_channel_muted(channel, mask & (1u16 << channel) != 0);
            }
        }
        if let Some(monitor) = &self.monitor {
            monitor.set_muted_mask(mask);
        }
    }

    /// Set one channel's CC7 volume from the controller fader.
    pub fn set_channel_volume(&mut self, channel: u8, value: u8) {
        if channel >= 16 || self.channel_locked(channel as i32) {
            return;
        }
        let value = value.min(127);
        self.channel_volume[channel as usize] = value;
        if self.channel_on_synth(channel as i32) {
            self.synth
                .process_midi_message(channel as i32, 0xB0, 7, i32::from(value));
        }
        self.send_to_midi_out(
            channel as i32,
            &[0xB0 | channel_byte(channel as i32), 7, value],
        );
        if let Some(monitor) = &self.monitor {
            monitor.set_volume(channel, value);
        }
    }

    /// Move one channel's pitch bend from the controller wheel.
    pub fn set_channel_bend(&mut self, channel: u8, value: i16) {
        if channel >= 16 {
            return;
        }
        let value = value.clamp(-8192, 8191);
        let raw = i32::from(value) + 8192;
        if self.channel_on_synth(channel as i32) {
            self.synth
                .process_midi_message(channel as i32, 0xE0, raw & 0x7F, (raw >> 7) & 0x7F);
        }
        self.send_to_midi_out(
            channel as i32,
            &[
                0xE0 | channel_byte(channel as i32),
                (raw & 0x7F) as u8,
                ((raw >> 7) & 0x7F) as u8,
            ],
        );
        if let Some(monitor) = &self.monitor {
            monitor.set_bend(channel, value);
        }
    }

    /// Set one channel's modulation (CC1) from the controller wheel.
    pub fn set_channel_modulation(&mut self, channel: u8, value: u8) {
        if channel >= 16 {
            return;
        }
        let value = value.min(127);
        if self.channel_on_synth(channel as i32) {
            self.synth
                .process_midi_message(channel as i32, 0xB0, 1, i32::from(value));
        }
        self.send_to_midi_out(
            channel as i32,
            &[0xB0 | channel_byte(channel as i32), 1, value],
        );
        if let Some(monitor) = &self.monitor {
            monitor.set_modulation(channel, value);
        }
    }

    /// Select a program on one channel from the channel detail popup.
    pub fn set_channel_program(&mut self, channel: u8, program: u8) {
        if channel >= 16 {
            return;
        }
        let channel_index = channel as usize;
        let channel = channel as i32;
        let program = i32::from(program.min(127));
        if channel == 9 {
            self.pin_drum_bank();
        }
        // A manual selection wins over the MIDI fix locks; the song's next
        // program change still takes over as usual.
        self.source_program[channel_index] = program;
        self.sent_program[channel_index] = program;
        if self.channel_on_synth(channel) {
            self.synth.process_midi_message(channel, 0xC0, program, 0);
        }
        self.send_to_midi_out(channel, &[0xC0 | channel_byte(channel), midi_data(program)]);
        if let Some(monitor) = &self.monitor {
            monitor.set_program(channel as u8, program as u8);
        }
    }

    /// Select a bank (CC0) on one channel. The program is sent again so the
    /// synthesizer actually applies the new bank.
    pub fn set_channel_bank(&mut self, channel: u8, bank: u8) {
        if channel >= 16 {
            return;
        }
        let channel_index = channel as usize;
        let channel = channel as i32;
        // Channel 10 stays in the percussion bank (rustysynth adds 128).
        let bank = if channel == 9 { 0 } else { bank.min(127) };
        self.channel_bank[channel_index] = bank;
        if self.channel_on_synth(channel) {
            self.synth
                .process_midi_message(channel, 0xB0, 0, i32::from(bank));
            self.synth.process_midi_message(channel, 0xB0, 32, 0);
        }
        self.send_to_midi_out(channel, &[0xB0 | channel_byte(channel), 0, bank]);
        self.send_to_midi_out(channel, &[0xB0 | channel_byte(channel), 32, 0]);
        let program = self.sent_program[channel_index].max(0);
        if self.channel_on_synth(channel) {
            self.synth.process_midi_message(channel, 0xC0, program, 0);
        }
        self.send_to_midi_out(channel, &[0xC0 | channel_byte(channel), midi_data(program)]);
        if let Some(monitor) = &self.monitor {
            monitor.set_bank(channel as u8, bank);
        }
    }

    /// Set one channel's pan (CC10) from the channel detail popup.
    pub fn set_channel_pan(&mut self, channel: u8, value: u8) {
        if channel >= 16 || self.channel_locked(channel as i32) {
            return;
        }
        let value = value.min(127);
        self.channel_pan[channel as usize] = value;
        let channel = channel as i32;
        if self.channel_on_synth(channel) {
            self.synth
                .process_midi_message(channel, 0xB0, 10, i32::from(value));
        }
        self.send_to_midi_out(channel, &[0xB0 | channel_byte(channel), 10, value]);
        if let Some(monitor) = &self.monitor {
            monitor.set_pan(channel as u8, value);
        }
    }

    /// Set one channel's reverb send (CC91) from the channel detail popup.
    pub fn set_channel_reverb(&mut self, channel: u8, value: u8) {
        if channel >= 16 || self.channel_locked(channel as i32) {
            return;
        }
        let value = value.min(127);
        self.cc_reverb[channel as usize] = i32::from(value);
        let channel = channel as i32;
        let multiplier = if channel == 9 {
            self.rev_drum
        } else {
            self.rev_inst
        };
        let send = self.effect_send(i32::from(value), multiplier);
        if self.channel_on_synth(channel) {
            self.synth.process_midi_message(channel, 0xB0, 91, send);
        }
        self.send_to_midi_out(channel, &[0xB0 | channel_byte(channel), 91, value]);
        if let Some(monitor) = &self.monitor {
            monitor.set_reverb(channel as u8, value);
        }
    }

    /// Set one channel's chorus send (CC93) from the channel detail popup.
    pub fn set_channel_chorus(&mut self, channel: u8, value: u8) {
        if channel >= 16 || self.channel_locked(channel as i32) {
            return;
        }
        let value = value.min(127);
        self.cc_chorus[channel as usize] = i32::from(value);
        let channel = channel as i32;
        let multiplier = if channel == 9 {
            self.cho_drum
        } else {
            self.cho_inst
        };
        let send = self.effect_send(i32::from(value), multiplier);
        if self.channel_on_synth(channel) {
            self.synth.process_midi_message(channel, 0xB0, 93, send);
        }
        self.send_to_midi_out(channel, &[0xB0 | channel_byte(channel), 93, value]);
        if let Some(monitor) = &self.monitor {
            monitor.set_chorus(channel as u8, value);
        }
    }

    /// Temporarily transpose one channel from the controller's right-click menu.
    ///
    /// Percussion is never transposed. Held notes on the channel are cut and
    /// follow the new key from the next note on, like a fresh key change.
    pub fn set_channel_transpose(&mut self, channel: u8, semitones: i32) {
        if channel >= 16 || channel == 9 {
            return;
        }
        let index = channel as usize;
        let next = semitones.clamp(-24, 24);
        let previous = self.channel_transpose[index];
        if next == previous {
            return;
        }
        self.channel_transpose[index] = next;

        let old_total = self.transpose + previous;
        let notes: Vec<ActiveNote> = self
            .active_notes
            .iter()
            .copied()
            .filter(|note| note.channel == channel as i32)
            .collect();
        for note in &notes {
            let key = map_key(
                &self.midi,
                channel as i32,
                transpose_key(channel as i32, note.source_key, old_total),
            );
            if self.channel_on_synth(channel as i32) {
                self.synth.note_off(channel as i32, key);
            }
            self.send_to_midi_out(
                channel as i32,
                &[0x80 | channel_byte(channel as i32), midi_data(key), 0],
            );
        }
        self.active_notes
            .retain(|note| note.channel != channel as i32);
        if let Some(monitor) = &self.monitor {
            monitor.clear_channel(channel);
        }
    }

    /// Re-send a locked channel's stored values after the synth was reset by a
    /// seek. The state events before the seek are ignored for locked channels,
    /// so without this the channel would fall back to program 0 (piano).
    fn reapply_locked_channels(&mut self) {
        for channel in 0..16usize {
            if self.channel_locks & (1 << channel) == 0 {
                continue;
            }
            let channel_i = channel as i32;
            let bank = if channel == 9 {
                0
            } else {
                self.channel_bank[channel]
            };
            let program = self.sent_program[channel].max(0);
            if self.channel_on_synth(channel_i) {
                self.synth
                    .process_midi_message(channel_i, 0xB0, 0, i32::from(bank));
                self.synth.process_midi_message(channel_i, 0xB0, 32, 0);
                self.synth.process_midi_message(channel_i, 0xC0, program, 0);
                self.synth.process_midi_message(
                    channel_i,
                    0xB0,
                    7,
                    i32::from(self.channel_volume[channel]),
                );
                self.synth.process_midi_message(
                    channel_i,
                    0xB0,
                    10,
                    i32::from(self.channel_pan[channel]),
                );
            }
            self.send_to_midi_out(channel_i, &[0xB0 | channel_byte(channel_i), 0, bank]);
            self.send_to_midi_out(channel_i, &[0xB0 | channel_byte(channel_i), 32, 0]);
            self.send_to_midi_out(
                channel_i,
                &[0xC0 | channel_byte(channel_i), midi_data(program)],
            );
            self.send_to_midi_out(
                channel_i,
                &[
                    0xB0 | channel_byte(channel_i),
                    7,
                    self.channel_volume[channel],
                ],
            );
            self.send_to_midi_out(
                channel_i,
                &[
                    0xB0 | channel_byte(channel_i),
                    10,
                    self.channel_pan[channel],
                ],
            );
            if let Some(monitor) = &self.monitor {
                monitor.set_program(channel as u8, program as u8);
                monitor.set_bank(channel as u8, bank);
                monitor.set_volume(channel as u8, self.channel_volume[channel]);
                monitor.set_pan(channel as u8, self.channel_pan[channel]);
            }
        }
    }

    /// True when the channel's mixer values ignore song automation.
    fn channel_locked(&self, channel: i32) -> bool {
        (0..16).contains(&channel) && self.channel_locks & (1 << channel) != 0
    }

    /// Play one note from the on-screen piano on `channel`.
    pub fn audition_note_on(&mut self, channel: u8, key: u8, velocity: u8) {
        if channel >= 16 || key >= 128 || self.is_muted(channel as i32) {
            return;
        }
        let key = key as i32;
        let velocity = velocity.clamp(1, 127) as i32;
        let route = if channel == 9 {
            self.routing.route_for_drum(key as u8)
        } else {
            self.route_for(channel as i32)
        };
        self.note_on_route(route, channel as i32, key, velocity);
        if let Some(monitor) = &self.monitor {
            monitor.note_on(channel, key as u8, velocity as u8);
        }
    }

    /// Release a note played from the on-screen piano.
    pub fn audition_note_off(&mut self, channel: u8, key: u8) {
        if channel >= 16 || key >= 128 {
            return;
        }
        let key = key as i32;
        let route = if channel == 9 {
            self.routing.route_for_drum(key as u8)
        } else {
            self.route_for(channel as i32)
        };
        self.note_off_route(route, channel as i32, key);
        if let Some(monitor) = &self.monitor {
            monitor.note_off(channel, key as u8);
        }
    }

    /// Silence one MIDI channel without stopping the song. Notes that are
    /// already sounding are cut immediately; future note-ons on that channel
    /// are skipped until it is unmuted again.
    pub fn set_channel_muted(&mut self, channel: u8, muted: bool) {
        let bit = 1u16 << (channel & 15);
        if muted {
            self.muted_channels |= bit;
            self.active_notes
                .retain(|note| note.channel != i32::from(channel));
            let route = self.route_for(channel as i32);
            self.channel_off_route(route, channel);
        } else {
            self.muted_channels &= !bit;
        }
        if let Some(monitor) = &self.monitor {
            if muted {
                monitor.clear_channel(channel);
            }
            monitor.set_muted_mask(self.muted_channels);
        }
    }

    fn is_muted(&self, channel: i32) -> bool {
        (0..16).contains(&channel) && (self.muted_channels & (1u16 << channel)) != 0
    }

    /// Set the reverb/chorus send multipliers and immediately resend the
    /// scaled controller values to every channel.
    pub fn set_effect_sends(
        &mut self,
        midi_effects: bool,
        rev_inst: f32,
        cho_inst: f32,
        rev_drum: f32,
        cho_drum: f32,
    ) {
        self.midi_effects = midi_effects;
        self.rev_inst = rev_inst.clamp(0.0, 1.0);
        self.cho_inst = cho_inst.clamp(0.0, 1.0);
        self.rev_drum = rev_drum.clamp(0.0, 1.0);
        self.cho_drum = cho_drum.clamp(0.0, 1.0);
        self.resend_effects();
    }

    fn effect_send(&self, raw: i32, multiplier: f32) -> i32 {
        scale_effect(raw, multiplier, self.midi_effects)
    }

    /// Enable or disable the SoundFont Auto Balance gains.
    pub fn set_auto_balance(&mut self, enabled: bool) {
        self.auto_balance = enabled;
        self.synth.set_auto_balance(enabled);
    }

    /// Keep the signal in 32-bit float. Turning this off quantises the final
    /// output to 16-bit, which is what a fixed-point pipeline would do.
    pub fn set_float32_processing(&mut self, enabled: bool) {
        self.float32_processing = enabled;
    }

    /// Applies one Multi SoundFont preset to the synthesizer.
    ///
    /// `soundfonts` are the preset's extra fonts in pool order; index 0 is the
    /// main font. The group tables use the same 20 instrument / 9 drum group
    /// layout as the Split MIDI window, and `instrument_item_fonts` /
    /// `drum_note_fonts` override a group per GM program / percussion note.
    pub fn set_multi_soundfonts(
        &mut self,
        soundfonts: Vec<Arc<SoundFont>>,
        instrument_fonts: &[u8],
        instrument_item_fonts: &[Option<u8>],
        drum_fonts: &[u8],
        drum_note_fonts: &[Option<u8>],
    ) {
        let max_extra = soundfonts.len().min(u8::MAX as usize) as u8;
        let clamp = |font: u8| if font <= max_extra { font } else { 0 };

        let programs: [u8; 128] = std::array::from_fn(|program| {
            let group = crate::audio::program_group(program as u8);
            let font = instrument_item_fonts
                .get(program)
                .copied()
                .flatten()
                .or_else(|| instrument_fonts.get(group).copied())
                .unwrap_or(0);
            clamp(font)
        });
        let drums: [u8; 128] = std::array::from_fn(|note| {
            let font = drum_note_fonts
                .get(note)
                .copied()
                .flatten()
                .or_else(|| {
                    crate::audio::drum_group(note as u8)
                        .and_then(|group| drum_fonts.get(group).copied())
                })
                .unwrap_or(0);
            clamp(font)
        });
        self.synth.set_multi_soundfonts(soundfonts, programs, drums);
    }

    /// Applies the hardware output routing to the mixer.
    ///
    /// `strip_lines`, `bus_lines` and `send_lines` use `0` for master and
    /// `1..=line_count` for the direct device buses. The matching `*_modes`
    /// arrays use `0` = stereo front, `1` = mono front left, `2` = mono front
    /// right, `3` = stereo rear, `4` = mono rear left, `5` = mono rear right,
    /// `6` = stereo centre/sub, `7` = mono centre, `8` = mono subwoofer,
    /// `9` = stereo side, `10` = mono side left, `11` = mono side right. A
    /// `line_count` of `0` keeps every row on the master output.
    #[allow(clippy::too_many_arguments)]
    pub fn set_output_routing(
        &mut self,
        strip_lines: Vec<u8>,
        strip_modes: Vec<u8>,
        bus_lines: Vec<u8>,
        bus_modes: Vec<u8>,
        send_lines: Vec<u8>,
        send_modes: Vec<u8>,
        line_count: usize,
    ) {
        self.output_line_count = line_count;
        self.synth.set_output_routing(
            &strip_lines,
            &strip_modes,
            &bus_lines,
            &bus_modes,
            &send_lines,
            &send_modes,
            line_count,
        );
    }

    /// Renders the master mix plus the direct line groups for one block.
    fn render_synth(&mut self, frames: usize, left: &mut [f32], right: &mut [f32]) {
        self.render_piece(frames, frames, 0, left, right);
    }

    /// Renders `frames` frames of one event-bounded piece. The piece sits at
    /// `offset` inside a callback of `total` frames, so the direct line
    /// buffers keep the callback layout (group-major, `total` frames per
    /// group) no matter how many pieces one callback is split into.
    fn render_piece(
        &mut self,
        frames: usize,
        total: usize,
        offset: usize,
        left: &mut [f32],
        right: &mut [f32],
    ) {
        let count = self.output_line_count;
        self.output_frames = total;
        if count == 0 {
            self.synth.render_with_lines(left, right, &mut []);
            return;
        }
        let piece_length = frames * count * crate::audio::MIXER_OUTPUT_CHANNELS;
        if self.output_piece_data.len() < piece_length {
            self.output_piece_data.resize(piece_length, 0.0);
        }
        let total_length = total * count * crate::audio::MIXER_OUTPUT_CHANNELS;
        if self.output_line_data.len() < total_length {
            self.output_line_data.resize(total_length, 0.0);
        }
        self.synth
            .render_with_lines(left, right, &mut self.output_piece_data[..piece_length]);
        let channels = crate::audio::MIXER_OUTPUT_CHANNELS;
        for line in 0..count {
            for channel in 0..channels {
                let src = (line * channels + channel) * frames;
                let dst = (line * channels + channel) * total + offset;
                self.output_line_data[dst..dst + frames]
                    .copy_from_slice(&self.output_piece_data[src..src + frames]);
            }
        }
    }

    /// 8-channel direct line signals from the last `fill`, as group-major
    /// planar data. Layout: `(line * 8 + channel) * frames + frame`. Returns
    /// `(line_count, frames, data)`.
    pub fn direct_outputs(&self) -> (usize, usize, &[f32]) {
        (
            self.output_line_count,
            self.output_frames,
            &self.output_line_data,
        )
    }

    fn resend_effects(&mut self) {
        for channel in 0..16usize {
            if !self.channel_on_synth(channel as i32) {
                continue;
            }
            let (rev_mult, cho_mult) = if channel == 9 {
                (self.rev_drum, self.cho_drum)
            } else {
                (self.rev_inst, self.cho_inst)
            };
            let reverb = self.effect_send(self.cc_reverb[channel], rev_mult);
            let chorus = self.effect_send(self.cc_chorus[channel], cho_mult);
            self.synth
                .process_midi_message(channel as i32, 0xB0, 91, reverb);
            self.synth
                .process_midi_message(channel as i32, 0xB0, 93, chorus);
        }
    }

    pub fn apply(&mut self, command: Command) {
        match command {
            Command::Play => self.play(),
            Command::Pause => self.pause(),
            Command::Stop => self.stop(),
            Command::FadeOut { samples } => {
                self.fade_total = samples.max(1);
                self.fade_remaining = self.fade_total;
            }
            Command::Seek(us) => {
                if !self.humanize_session {
                    self.humanize_seed = humanize::fresh_seed();
                    self.rebuild_events(None);
                    self.humanize_session = true;
                }
                self.seek(us);
                self.playing = true;
            }
            Command::SetVolume(volume) => self.set_volume(volume),
            Command::SetTranspose(semitones) => self.set_transpose(semitones),
            Command::SetMidiOptions(options) => self.set_midi_options(options),
            Command::SetHumanize(options) => self.set_humanize(options),
            Command::SetMidiRouting(routing) => self.set_midi_routing(routing),
            Command::MidiReset(reset) => self.reset_midi(reset),
            Command::SetSpeed(speed) => self.set_speed(speed),
            Command::SetMkgLive(live) => self.set_mkg_live(live),
            Command::SetRhythm { rhythm, bpm } => self.set_rhythm(rhythm, bpm),
            Command::SetRhythmBpm(bpm) => self.set_rhythm_bpm(bpm),
            Command::RhythmFill => self.rhythm_fill(),
            Command::PlaySoundEffect { index, samples } => self.play_sound_effect(index, samples),
            Command::StopSoundEffect => self.stop_sound_effect(),
            Command::SetMediaLayout {
                stereo,
                vocal_right,
                auto,
            } => {
                self.media_vocal_auto = auto;
                self.set_media_stereo(stereo);
                self.set_vocal_right(vocal_right);
            }
            Command::SetChannelMuted { channel, muted } => self.set_channel_muted(channel, muted),
            Command::SetChannelMutes { mask } => self.set_channel_mutes(mask),
            Command::SetChannelVolume { channel, value } => self.set_channel_volume(channel, value),
            Command::SetChannelBend { channel, value } => self.set_channel_bend(channel, value),
            Command::NoteOn {
                channel,
                key,
                velocity,
            } => self.audition_note_on(channel, key, velocity),
            Command::NoteOff { channel, key } => self.audition_note_off(channel, key),
            Command::SetChannelModulation { channel, value } => {
                self.set_channel_modulation(channel, value)
            }
            Command::SetChannelProgram { channel, program } => {
                self.set_channel_program(channel, program)
            }
            Command::SetChannelBank { channel, bank } => self.set_channel_bank(channel, bank),
            Command::SetChannelPan { channel, value } => self.set_channel_pan(channel, value),
            Command::SetChannelReverb { channel, value } => self.set_channel_reverb(channel, value),
            Command::SetChannelChorus { channel, value } => self.set_channel_chorus(channel, value),
            Command::SetChannelTranspose { channel, semitones } => {
                self.set_channel_transpose(channel, semitones)
            }
            Command::SetChannelLocks { mask } => self.channel_locks = mask,
            Command::SetMixerGains { gains } => self.synth.set_mixer_gains(&gains),
            Command::SetMixerPans { strips, buses } => self.synth.set_mixer_pans(&strips, &buses),
            Command::SetMixerSends {
                strips,
                buses,
                gains,
            } => self.synth.set_mixer_sends(&strips, &buses, &gains),
            Command::SetSpectrumTarget { target } => self.synth.set_spectrum_target(target),
            #[cfg(windows)]
            Command::SetStripPlugins {
                bus,
                index,
                plugins,
            } => {
                if bus {
                    self.synth.set_bus_plugins(index, plugins);
                } else {
                    self.synth.set_strip_plugins(index, plugins);
                }
            }
            Command::SetMixerFx {
                bus,
                index,
                settings,
            } => {
                let converted = settings.to_audio();
                if bus {
                    self.synth.set_bus_fx(index, &converted);
                } else {
                    self.synth.set_strip_fx(index, &converted);
                }
            }
            Command::SetSendFx { index, settings } => {
                self.synth.set_send_fx(index, &settings.to_audio());
            }
            Command::SetSendPans { pans } => self.synth.set_send_pans(&pans),
            Command::SetMasterFx { settings } => {
                self.synth.set_master_fx(&settings.to_audio());
            }
            #[cfg(windows)]
            Command::SetMasterPlugins { plugins } => self.synth.set_master_plugins(plugins),
            Command::SetMasterPan { pan } => self.synth.set_master_pan(pan),
            Command::SetMasterMute { muted } => self.synth.set_master_mute(muted),
            Command::SetSendStripFx { index, settings } => {
                self.synth.set_send_strip_fx(index, &settings.to_audio());
            }
            #[cfg(windows)]
            Command::SetSendPlugins { index, plugins } => {
                self.synth.set_send_plugins(index, plugins);
            }
            Command::SetDrumTuning { tuning } => self.synth.set_drum_tuning(&tuning),
            Command::SetMixerBuses { routes, gains } => self.synth.set_mixer_buses(&routes, &gains),
            Command::SetMixerBusRoutes { routes } => self.synth.set_mixer_bus_routes(&routes),
            Command::SetInstrument { slot, plugin } => self.synth.set_instrument(slot, plugin),
            Command::SetEffectSends {
                midi_effects,
                rev_inst,
                cho_inst,
                rev_drum,
                cho_drum,
            } => self.set_effect_sends(midi_effects, rev_inst, cho_inst, rev_drum, cho_drum),
            Command::SetAutoBalance(enabled) => self.set_auto_balance(enabled),
            Command::SetFloat32(enabled) => self.set_float32_processing(enabled),
            Command::SetMultiSoundFont {
                soundfonts,
                instrument_fonts,
                instrument_item_fonts,
                drum_fonts,
                drum_note_fonts,
            } => self.set_multi_soundfonts(
                soundfonts,
                &instrument_fonts,
                &instrument_item_fonts,
                &drum_fonts,
                &drum_note_fonts,
            ),
        }
    }

    /// Jump to `us`, restoring the synth state (programs, controllers) that
    /// would be in effect at that point. Notes that were already sounding are
    /// not restarted.
    pub fn seek(&mut self, us: u64) {
        let target = (us as f64).min(self.end_us);
        if let Some(media) = self.media.as_mut() {
            media.seek(target as u64);
            self.synth.clear_external();
            self.position = target;
            self.finished = false;
            if let Some(monitor) = &self.monitor {
                monitor.clear_notes();
            }
            return;
        }
        if let Some(mkg) = self.mkg.as_mut() {
            // Both timelines follow the same song clock: seek the Ogg track
            // and rebuild the MIDI state below.
            mkg.seek(target as u64);
            self.synth.clear_mkg();
        }
        for media in self.gtmid.iter_mut().flatten() {
            media.seek(target as u64);
        }
        self.synth.clear_gtmid();
        self.active_notes.clear();
        if let Some(monitor) = &self.monitor {
            monitor.clear_notes();
        }
        self.synth.reset();
        self.routing.panic_all();
        let saved_reverb = self.cc_reverb;
        let saved_chorus = self.cc_chorus;
        self.cc_reverb = [40; 16];
        self.cc_chorus = [0; 16];
        // Changing Humanize mid-play removes already-played events from the
        // live schedule so a shifted note cannot trigger twice. Put the whole
        // humanized schedule back for the seek, or jumping back/forward would
        // lose every note and program before the point where Humanize was
        // toggled.
        if self.events_partial && !self.base_events.is_empty() {
            self.rebuild_events(None);
        }
        self.next_event = self
            .events
            .partition_point(|event| (event.at_us as f64) < target);
        for index in 0..self.next_event {
            if self.events[index].kind.is_state() {
                self.dispatch(index);
            }
        }
        for channel in 0..16usize {
            if self.channel_locks & (1 << channel) != 0 {
                self.cc_reverb[channel] = saved_reverb[channel];
                self.cc_chorus[channel] = saved_chorus[channel];
            }
        }
        self.resend_effects();
        // Files that never select a drum program lose the locked kit when the
        // synth is reset, so re-apply it after every seek.
        self.apply_drum_kit();
        self.reapply_locked_channels();
        self.position = target;
        self.finished = false;
    }

    /// Render the next `left.len()` frames. Extra frames beyond the song end
    /// are silence. While paused the song stays frozen but the synthesizer
    /// keeps rendering, so the MIDI Controller's virtual piano can be played.
    /// Schedules `load` to take over this player.
    ///
    /// The held notes are released now, so their tails start to decay at once.
    /// A decoded MP3 is faded at its source first, so the old file does not
    /// stop mid-waveform; the new song then starts on the next block.
    pub fn queue_load(&mut self, load: SongLoad) {
        // A new song ends any effect left over from the previous one.
        self.stop_sound_effect();
        self.pending = Some(load);
        self.load_wait_frames = 0;
        self.active_notes.clear();
        if let Some(monitor) = &self.monitor {
            monitor.clear_notes();
        }
        self.synth.note_off_all(false);
        self.routing.panic_all();
        // Keep rendering the old song (released MIDI/reverb tails, decoded
        // audio) under a short master fade-out before the new song takes over.
        // A player that already finished rendering has nothing left to fade.
        let fade_frames =
            ((u64::from(self.sample_rate) * SONG_LOAD_FADE_MS) / 1000).max(1) as usize;
        if self.finished {
            self.load_fade_out_total = 0;
            self.load_fade_out_remaining = 0;
        } else {
            self.load_fade_out_total = fade_frames;
            self.load_fade_out_remaining = fade_frames;
        }
        self.playing = false;
    }

    fn apply_pending(&mut self) {
        let Some(load) = self.pending.take() else {
            return;
        };
        self.base_events = load.plan.events;
        self.beats = load.plan.beats;
        self.tempo_map = load.plan.tempo_map;
        self.end_us = load.plan.end_us;
        self.song_end_us = load.plan.song_end_us;
        self.next_event = 0;
        self.position = 0.0;
        self.finished = false;
        self.has_song = true;
        // Entering a new song in Rhythm mode opens with one full bar of the
        // rhythm's Fill In pattern; Main starts on bar 2.
        self.rhythm_fill = if self.rhythm.is_some() {
            let bar_ticks = u64::from(self.tempo_map.division.max(1)) * 4;
            let bar_end_us = self.tempo_map.tick_to_us(bar_ticks) as f64;
            Some(RhythmFill {
                bar: 0,
                pattern_from: 0.0,
                pattern_to: 1.0,
                start_us: 0.0,
                cutoff_us: bar_end_us.max(1.0),
            })
        } else {
            None
        };
        // Integrated loudness is per song; stream reuse must not carry the
        // previous song's blocks into the new measurement.
        self.loudness.reset();
        self.speed = load.speed;
        self.transpose = load.transpose;
        self.media = load.media;
        self.media_strip = load.media_strip;
        if let Some(mkg) = load.mkg {
            self.mkg = Some(mkg.media);
            self.mkg_replaced = mkg.replaced;
            self.mkg_live = mkg.live;
        } else {
            self.mkg = None;
            self.mkg_replaced = 0;
            self.mkg_live = true;
        }
        if let Some(gtmid) = load.gtmid {
            self.gtmid = gtmid.tracks;
            self.mkg_live = gtmid.live;
            self.mkg = None;
            self.mkg_replaced = 0;
        } else {
            self.gtmid = Default::default();
        }
        self.media_vocal_auto = load.media_vocal_auto;
        self.media_vocal_right = load.media_vocal_right;
        self.media_stereo = load.media_stereo;
        self.media_detected_stereo = load.media_detected.0;
        self.media_detected_vocal_right = load.media_detected.1;
        // Drop any decoded samples still queued from the previous song.
        self.synth.clear_external();
        self.fade_at_media = false;
        self.stop_fade_total = 0;
        self.stop_fade_remaining = 0;
        self.stop_fade_hold = false;
        self.stop_fade_in = false;
        self.reset_after_stop_fade = false;
        // The master fade belongs to a stream that was retired; a stream
        // reused for the next song must start at full level. The new song
        // instead gets a short master fade-in after the old song faded out.
        self.fade_total = 0;
        self.fade_remaining = 0;
        self.load_fade_out_total = 0;
        self.load_fade_out_remaining = 0;
        let fade_frames =
            ((u64::from(self.sample_rate) * SONG_LOAD_FADE_MS) / 1000).max(1) as usize;
        self.load_fade_in_total = fade_frames;
        self.load_fade_in_remaining = fade_frames;
        self.active_notes.clear();
        if let Some(monitor) = &self.monitor {
            monitor.clear_notes();
        }
        // Controllers the previous song left behind (sustain, pitch bend,
        // modulation) must not carry into the new one: GM "reset all
        // controllers" on every channel. Volume and pan come from the song.
        for channel in 0..16 {
            self.synth.process_midi_message(channel, 0xB0, 121, 0);
        }
        self.synth.reset_instruments();
        self.source_program = [-1; 16];
        self.sent_program = [-1; 16];
        self.humanize_session = false;
        if load.autoplay {
            self.humanize_seed = humanize::fresh_seed();
            self.humanize_session = true;
        }
        self.rebuild_metronome();
        self.playing = load.autoplay;
        self.load_applied = true;
        self.load_wait_frames = 0;
    }

    pub fn fill(&mut self, left: &mut [f32], right: &mut [f32]) {
        self.fill_inner(left, right);
        // A media Stop fade resets the transport once its ramp has ended; do it
        // after the block so the block's own position update cannot undo it.
        if self.reset_after_stop_fade && self.stop_fade_remaining == 0 {
            self.reset_after_stop_fade = false;
            self.rewind_sources();
            self.position = 0.0;
            self.next_event = 0;
            self.finished = false;
        }
        if !self.float32_processing {
            // 16-bit mode: quantise the finished mix like a fixed-point path.
            for sample in left.iter_mut().chain(right.iter_mut()) {
                *sample = (*sample * 32767.0).round() / 32767.0;
            }
        }
        // Publish the playhead before releasing the load generation: a UI
        // thread that sees the new generation must also see the new song's
        // position, not the previous song's final value.
        if let Some(position) = &self.position_counter {
            position.store(self.position_us(), Ordering::Relaxed);
        }
        if let Some(energy) = &self.audio_energy {
            let frames = left.len().min(right.len());
            let rms = if frames == 0 {
                0.0f32
            } else {
                let mut sum = 0.0f32;
                for index in 0..frames {
                    let l = left[index];
                    let r = right[index];
                    sum += l * l + r * r;
                }
                (sum / (2.0 * frames as f32)).sqrt()
            };
            energy.store(rms.to_bits(), Ordering::Relaxed);
        }
        if std::mem::take(&mut self.load_applied)
            && let Some(generation) = &self.load_generation
        {
            generation.fetch_add(1, Ordering::Release);
        }
    }

    fn fill_inner(&mut self, left: &mut [f32], right: &mut [f32]) {
        let frames = left.len().min(right.len());
        // Take over with a pending song once any fade-out has finished. A
        // fade that cannot run (the song ended, or the source path changed)
        // must not hold the change: after one second, drop the fade.
        if self.pending.is_some() {
            self.load_wait_frames = self.load_wait_frames.saturating_add(frames as u64);
            if self.load_wait_frames > u64::from(self.sample_rate) {
                self.fade_at_media = false;
                self.stop_fade_total = 0;
                self.stop_fade_remaining = 0;
                self.load_fade_out_total = 0;
                self.load_fade_out_remaining = 0;
            }
        }
        let fading_out = (self.fade_at_media && self.stop_fade_remaining > 0)
            || self.load_fade_out_remaining > 0;
        if self.pending.is_some() && (self.finished || !fading_out) {
            self.apply_pending();
        }

        // One-shot effects are mixed for every transport state.
        self.fill_sfx(frames);

        if self.media.is_some() {
            self.fill_media(left, right, frames);
            return;
        }
        if self.mkg.is_some() || self.has_gtmid() {
            self.fill_mkg(left, right, frames);
            return;
        }

        if self.finished || !self.playing {
            // Render the released voices and effect tails instead of cutting
            // them when the transport stops or the song ends.
            self.render_synth(frames, &mut left[..frames], &mut right[..frames]);
            self.publish_mixer_meters(&left[..frames], &right[..frames]);
            self.apply_output_effects(&mut left[..frames], &mut right[..frames]);
            return;
        }

        let us_per_frame = 1_000_000.0 / self.sample_rate as f64;
        let mut done = 0usize;

        while done < frames {
            if self.position >= self.end_us {
                left[done..frames].fill(0.0);
                right[done..frames].fill(0.0);
                break;
            }

            // Keep the idle drum loop rolling ahead of the playhead.
            self.ensure_standalone_rhythm_events();

            while self.next_event < self.events.len()
                && (self.events[self.next_event].at_us as f64) <= self.position
            {
                self.dispatch(self.next_event);
                self.next_event += 1;
            }

            // Render up to the next event or the end of the song. With speed
            // != 1.0, one output frame advances `speed` frames of song time.
            let mut len = frames - done;

            if let Some(next) = self.events.get(self.next_event) {
                let delta_us = (next.at_us as f64 - self.position).max(0.0);
                let frames_to_event = (delta_us / us_per_frame / self.speed).floor() as usize;
                if frames_to_event < len {
                    len = frames_to_event.max(1);
                }
            }

            let frames_to_end =
                ((self.end_us - self.position) / us_per_frame / self.speed).ceil() as usize;
            if frames_to_end < len {
                len = frames_to_end.max(1);
            }

            len = len.max(1).min(frames - done);

            self.render_piece(
                len,
                frames,
                done,
                &mut left[done..done + len],
                &mut right[done..done + len],
            );

            done += len;
            self.position += len as f64 * us_per_frame * self.speed;
        }

        self.publish_mixer_meters(&left[..frames], &right[..frames]);
        self.apply_output_effects(&mut left[..frames], &mut right[..frames]);

        if self.position >= self.end_us {
            self.active_notes.clear();
            if !self.finished {
                self.routing.panic_all();
            }
            self.finished = true;
        }
    }

    /// MKG path: render the MIDI schedule and mix the full-mix Ogg track on
    /// the MKG strip. In Live mode the mapped MIDI channels are muted by
    /// [`Self::dispatch`]; the drum channel always stays on the MIDI side.
    fn fill_mkg(&mut self, left: &mut [f32], right: &mut [f32], frames: usize) {
        if self.finished
            || (!self.playing && self.stop_fade_remaining == 0 && self.load_fade_out_remaining == 0)
        {
            self.render_synth(frames, &mut left[..frames], &mut right[..frames]);
            self.publish_mixer_meters(&left[..frames], &right[..frames]);
            self.apply_output_effects(&mut left[..frames], &mut right[..frames]);
            return;
        }

        let us_per_frame = 1_000_000.0 / self.sample_rate as f64;
        let start_position = self.position;
        let mut consumed_us = 0.0;
        let live_audio = self.mkg_live && (self.mkg.is_some() || self.has_gtmid());
        let mut audio_finished = false;
        if self.mkg_live {
            self.mkg_left.resize(frames, 0.0);
            self.mkg_right.resize(frames, 0.0);
            // Take the source out so the scratch buffers and the decoder can
            // be borrowed at the same time without cloning the audio.
            let mut media = self.mkg.take();
            if let Some(source) = media.as_mut() {
                let before = source.content_time_us();
                source.read(&mut self.mkg_left[..frames], &mut self.mkg_right[..frames]);
                consumed_us = (source.content_time_us() - before).max(0.0);
                audio_finished = source.is_finished();
            }
            self.mkg = media;
            let mut gtmid_sources: [Option<super::media::MediaSource>; 3] = Default::default();
            let use_gtmid = self.mkg.is_none() && self.has_gtmid();
            if use_gtmid {
                // Each guitar layer keeps its own buffers so it can feed a
                // separate mixer strip (fader, pan and mute per audio channel).
                gtmid_sources = std::mem::take(&mut self.gtmid);
                for (slot, source) in gtmid_sources.iter_mut().enumerate() {
                    let Some(source) = source else {
                        continue;
                    };
                    self.gtmid_left[slot].resize(frames, 0.0);
                    self.gtmid_right[slot].resize(frames, 0.0);
                    let before = source.content_time_us();
                    source.read(
                        &mut self.gtmid_left[slot][..frames],
                        &mut self.gtmid_right[slot][..frames],
                    );
                    consumed_us = consumed_us.max((source.content_time_us() - before).max(0.0));
                }
                audio_finished = gtmid_sources
                    .iter()
                    .flatten()
                    .all(|source| source.is_finished());
            }
            if self.fade_at_media && self.stop_fade_total > 0 {
                let total = self.stop_fade_total as f32;
                if use_gtmid {
                    for index in 0..frames {
                        let gain = if self.stop_fade_remaining > 0 {
                            self.stop_fade_remaining as f32 / total
                        } else {
                            0.0
                        };
                        for slot in 0..3 {
                            if gtmid_sources[slot].is_none() {
                                continue;
                            }
                            self.gtmid_left[slot][index] *= gain;
                            self.gtmid_right[slot][index] *= gain;
                        }
                        self.stop_fade_remaining = self.stop_fade_remaining.saturating_sub(1);
                    }
                } else {
                    for index in 0..frames {
                        let gain = if self.stop_fade_remaining > 0 {
                            self.stop_fade_remaining as f32 / total
                        } else {
                            0.0
                        };
                        self.mkg_left[index] *= gain;
                        self.mkg_right[index] *= gain;
                        self.stop_fade_remaining = self.stop_fade_remaining.saturating_sub(1);
                    }
                }
                if self.stop_fade_remaining == 0 {
                    self.finish_stop_fade();
                }
            }
            if use_gtmid {
                for slot in 0..3 {
                    if gtmid_sources[slot].is_none() {
                        continue;
                    }
                    self.synth.push_gtmid_stereo(
                        slot,
                        &self.gtmid_left[slot][..frames],
                        &self.gtmid_right[slot][..frames],
                    );
                }
                self.gtmid = gtmid_sources;
            } else {
                self.synth
                    .push_mkg_stereo(&self.mkg_left[..frames], &self.mkg_right[..frames]);
            }
        }

        // The exact audio time consumed by this block, expressed as an average
        // rate for the event split inside the block. The final position is
        // overwritten with `consumed_us`, so no rounding accumulates.
        let block_speed = if live_audio && frames > 0 && consumed_us > 0.0 {
            consumed_us / (frames as f64 * us_per_frame)
        } else {
            self.speed
        };
        let mut done = 0usize;
        while done < frames {
            if self.position >= self.end_us {
                let len = frames - done;
                self.render_piece(
                    len,
                    frames,
                    done,
                    &mut left[done..done + len],
                    &mut right[done..done + len],
                );
                break;
            }

            while self.next_event < self.events.len()
                && (self.events[self.next_event].at_us as f64) <= self.position
            {
                self.dispatch(self.next_event);
                self.next_event += 1;
            }

            let mut len = frames - done;
            if let Some(next) = self.events.get(self.next_event) {
                let delta_us = (next.at_us as f64 - self.position).max(0.0);
                let frames_to_event = (delta_us / us_per_frame / block_speed).floor() as usize;
                if frames_to_event < len {
                    len = frames_to_event.max(1);
                }
            }
            let frames_to_end =
                ((self.end_us - self.position) / us_per_frame / block_speed).ceil() as usize;
            if frames_to_end < len {
                len = frames_to_end.max(1);
            }
            len = len.max(1).min(frames - done);

            self.render_piece(
                len,
                frames,
                done,
                &mut left[done..done + len],
                &mut right[done..done + len],
            );
            done += len;
            self.position += len as f64 * us_per_frame * block_speed;
        }

        if live_audio {
            // The Ogg stream is the clock: use its exact consumed time so a
            // mid-block BPM/key transition cannot accumulate drift.
            self.position = start_position + consumed_us;
        }

        self.publish_mixer_meters(&left[..frames], &right[..frames]);
        self.apply_output_effects(&mut left[..frames], &mut right[..frames]);

        // Live mode ends at the declared audio/MIDI end, not at the first
        // decoder EOF: a short or damaged Ogg tail must not cut the MIDI and
        // lyrics off (the same rule `fill_media` uses for MP3). After EOF the
        // source keeps returning silence and advancing its content clock, so
        // the transport still reaches the declared end without freezing.
        // Only when no declared end exists does decoder exhaustion end it.
        let reached_end = if live_audio {
            if self.song_end_us > 0 {
                self.position >= self.song_end_us as f64
            } else {
                audio_finished
            }
        } else {
            self.position >= self.end_us
        };
        if reached_end {
            self.active_notes.clear();
            if !self.finished {
                self.routing.panic_all();
            }
            self.finished = true;
            if live_audio && self.song_end_us > 0 {
                // The audio clock can stop a few milliseconds off after a
                // rate change; report the exact media end instead.
                self.position = self.song_end_us as f64;
            }
            if !live_audio {
                self.position = self.position.min(self.end_us);
            }
        }
    }

    /// Audio-file path of [`fill`]: decode the selected vocal/music side and
    /// feed it through the MP3 or MP4 mixer strip. The synth then applies the
    /// strip fader, EQ, inserts, sends, bus routing and the master chain,
    /// exactly like an instrument channel.
    fn fill_media(&mut self, left: &mut [f32], right: &mut [f32], frames: usize) {
        if self.finished
            || (!self.playing && self.stop_fade_remaining == 0 && self.load_fade_out_remaining == 0)
        {
            // Paused/stopped: render the synth and the MP3 strip without
            // feeding new decoded samples. This lets delay/reverb tails decay
            // and keeps the controller's virtual piano available.
            self.render_synth(frames, &mut left[..frames], &mut right[..frames]);
            self.publish_mixer_meters(&left[..frames], &right[..frames]);
            self.apply_output_effects(&mut left[..frames], &mut right[..frames]);
            return;
        }
        let vocal_muted = self.muted_channels & (1 << 8) != 0;
        // The file's metadata wins; only when it did not say do we use the
        // layout detected from the decoded audio.
        let (stereo, vocal_right) = if self.media_vocal_auto {
            (
                self.media_stereo || self.media_detected_stereo,
                self.media_detected_vocal_right,
            )
        } else {
            (self.media_stereo, self.media_vocal_right)
        };
        let play_right = if vocal_muted {
            !vocal_right
        } else {
            vocal_right
        };
        let Some(media) = self.media.as_mut() else {
            return;
        };
        let content_before = media.content_time_us();
        media.read(&mut left[..frames], &mut right[..frames]);
        let consumed_us = (media.content_time_us() - content_before).max(0.0);
        if self.fade_at_media && self.stop_fade_total > 0 {
            let total = self.stop_fade_total as f32;
            for index in 0..frames {
                let gain = if self.stop_fade_remaining > 0 {
                    self.stop_fade_remaining as f32 / total
                } else {
                    0.0
                };
                left[index] *= gain;
                right[index] *= gain;
                self.stop_fade_remaining = self.stop_fade_remaining.saturating_sub(1);
            }
            if self.stop_fade_remaining == 0 {
                self.stop_fade_total = 0;
                self.fade_at_media = false;
            }
        }
        let finished = media.is_finished();
        if !stereo {
            for index in 0..frames {
                let sample = if play_right {
                    right[index]
                } else {
                    left[index]
                };
                left[index] = sample;
                right[index] = sample;
            }
        }
        self.synth
            .push_external_stereo_to(self.media_strip, &left[..frames], &right[..frames]);
        self.render_synth(frames, &mut left[..frames], &mut right[..frames]);
        self.publish_mixer_meters(&left[..frames], &right[..frames]);
        // MIDI playback runs the same global EQ and safety limiter; decoded
        // audio must not bypass them after leaving the mixer master.
        self.apply_output_effects(&mut left[..frames], &mut right[..frames]);
        // The source accumulated the exact content time for these frames,
        // including a key/tempo change that happened inside the block.
        self.position += consumed_us;
        // A decoder EOF before the declared media length is a damaged or
        // truncated tail, not the end of the song: keep the transport alive
        // until the declared length (the source outputs silence meanwhile).
        let target = if self.song_end_us > 0 {
            self.song_end_us as f64
        } else {
            self.end_us
        };
        if finished && self.song_end_us == 0 || self.position >= target {
            self.finished = true;
            if finished && self.song_end_us > 0 {
                self.position = self.song_end_us as f64;
            }
            self.position = self.position.min(self.end_us);
        }
    }

    /// Safety limiter and fades shared by song playback and paused
    /// auditioning. (The mixer's Master insert provides the EQ now.)
    fn apply_output_effects(&mut self, left: &mut [f32], right: &mut [f32]) {
        // Safety net: a hot mix must not hard-clip ("mushy" sound).
        for i in 0..left.len() {
            left[i] = soft_limit(left[i]);
            right[i] = soft_limit(right[i]);
        }

        // Fade the master output when pausing or stopping (and before a
        // retired stream is dropped). After the ramp the gain stays at zero
        // until Play, so a tail cannot pop back up and no waveform is cut.
        if !self.fade_at_media && self.stop_fade_total > 0 {
            let total = self.stop_fade_total as f32;
            for i in 0..left.len() {
                let gain = if self.stop_fade_in {
                    let gain = 1.0 - self.stop_fade_remaining as f32 / total;
                    self.stop_fade_remaining = self.stop_fade_remaining.saturating_sub(1);
                    gain
                } else if self.stop_fade_remaining > 0 {
                    let gain = self.stop_fade_remaining as f32 / total;
                    self.stop_fade_remaining -= 1;
                    if self.stop_fade_remaining == 0 && !self.stop_fade_hold {
                        self.stop_fade_in = true;
                        self.stop_fade_remaining = self.stop_fade_total;
                    }
                    gain
                } else {
                    0.0
                };
                left[i] *= gain;
                right[i] *= gain;
            }
            if self.stop_fade_in && self.stop_fade_remaining == 0 {
                self.stop_fade_total = 0;
                self.stop_fade_in = false;
            }
        }
        if self.fade_total > 0 {
            for i in 0..left.len() {
                let gain = if self.fade_remaining > 0 {
                    let gain = self.fade_remaining as f32 / self.fade_total as f32;
                    self.fade_remaining -= 1;
                    gain
                } else {
                    0.0
                };
                left[i] *= gain;
                right[i] *= gain;
            }
        }
        // Short master fade-out of the old song before a queued song takes
        // over, then a matching fade-in when the new song starts.
        if self.load_fade_out_total > 0 && self.load_fade_out_remaining > 0 {
            let total = self.load_fade_out_total as f32;
            for i in 0..left.len() {
                let gain = self.load_fade_out_remaining as f32 / total;
                self.load_fade_out_remaining = self.load_fade_out_remaining.saturating_sub(1);
                left[i] *= gain;
                right[i] *= gain;
            }
            if self.load_fade_out_remaining == 0 {
                self.load_fade_out_total = 0;
            }
        }
        if self.load_fade_in_total > 0 && self.load_fade_in_remaining > 0 {
            let total = self.load_fade_in_total as f32;
            for i in 0..left.len() {
                let step = self.load_fade_in_total - self.load_fade_in_remaining + 1;
                let gain = step as f32 / total;
                self.load_fade_in_remaining = self.load_fade_in_remaining.saturating_sub(1);
                left[i] *= gain;
                right[i] *= gain;
            }
            if self.load_fade_in_remaining == 0 {
                self.load_fade_in_total = 0;
            }
        }
    }

    /// Start one note with the same mapping, velocity, routing and monitor
    /// updates as a scheduled [`PlayKind::NoteOn`].
    fn note_on_event(&mut self, channel: i32, key: i32, velocity: i32, metronome: bool) {
        if !self.is_muted(channel) {
            let source_key = key;
            let total = self.transpose + self.channel_transpose[channel as usize];
            let key = map_key(&self.midi, channel, transpose_key(channel, key, total));
            let velocity = if channel == 9 {
                self.drum_velocity(key, velocity)
            } else {
                self.group_velocity(channel, velocity)
            };
            if velocity > 0 {
                self.active_notes.push(ActiveNote {
                    channel,
                    source_key,
                    velocity,
                });
            } else {
                self.forget_note(channel, source_key);
            }
            if let Some(monitor) = &self.monitor {
                let note = key.clamp(0, 127) as u8;
                if velocity > 0 {
                    monitor.note_on(
                        channel.clamp(0, 15) as u8,
                        note,
                        velocity.clamp(0, 127) as u8,
                    );
                } else {
                    monitor.note_off(channel.clamp(0, 15) as u8, note);
                }
            }
            let route = if metronome {
                self.routing.route_for_metronome(key.clamp(0, 127) as u8)
            } else if channel == 9 {
                self.routing.route_for_drum(key.clamp(0, 127) as u8)
            } else {
                self.route_for(channel)
            };
            self.note_on_route(route, channel, key, velocity);
        }
    }

    /// Record a note that is audible only in an MKG/GTMID live-audio mix
    /// (its MIDI channel is replaced by the decoded track) for visualizers.
    fn record_mixed_note(&self, channel: i32, key: i32, velocity: i32, on: bool) {
        if !(0..16).contains(&channel) || self.is_muted(channel) {
            return;
        }
        let Some(monitor) = &self.monitor else {
            return;
        };
        let total = self.transpose + self.channel_transpose[channel as usize];
        let key = map_key(&self.midi, channel, transpose_key(channel, key, total));
        let program = self.effective_program(channel);
        let velocity = if on {
            if channel == 9 {
                self.drum_velocity(key, velocity)
            } else {
                self.group_velocity(channel, velocity)
            }
        } else {
            0
        };
        monitor.visual_note_event(
            channel as u8,
            key.clamp(0, 127) as u8,
            velocity.clamp(0, 127) as u8,
            program,
            on,
        );
    }

    /// After leaving Live mode, start the notes that are still held on the
    /// channels the audio replaced. They were skipped while Live was active,
    /// so without this a sustained pad would stay silent until its next
    /// note-on event.
    fn resume_replaced_notes(&mut self) {
        let mask = self.mkg_replaced & !(1u16 << 9);
        if mask == 0 {
            return;
        }
        let mut active: Vec<(i32, i32, i32)> = Vec::new();
        for event in self.events.iter().take(self.next_event) {
            let channel_bit = |channel: i32| 1u16 << channel.clamp(0, 15) as u16;
            match event.kind {
                PlayKind::NoteOn {
                    channel,
                    key,
                    velocity,
                } if mask & channel_bit(channel) != 0 => {
                    active.retain(|(active_channel, active_key, _)| {
                        !(*active_channel == channel && *active_key == key)
                    });
                    if velocity > 0 {
                        active.push((channel, key, velocity));
                    }
                }
                PlayKind::NoteOff { channel, key } if mask & channel_bit(channel) != 0 => {
                    active.retain(|(active_channel, active_key, _)| {
                        !(*active_channel == channel && *active_key == key)
                    });
                }
                _ => {}
            }
        }
        for (channel, key, velocity) in active {
            self.note_on_event(channel, key, velocity, false);
        }
    }

    fn dispatch(&mut self, index: usize) {
        let metronome = self.events[index].metronome;
        let rhythm_event = self.events[index].rhythm;
        match self.events[index].kind.clone() {
            PlayKind::NoteOn {
                channel,
                key,
                velocity,
            } => {
                if !metronome
                    && !rhythm_event
                    && (self.mkg_replaces(channel) || self.gtmid_replaces(channel))
                {
                    self.record_mixed_note(channel, key, velocity, true);
                    return;
                }
                self.note_on_event(channel, key, velocity, metronome);
            }
            PlayKind::NoteOff { channel, key } => {
                self.forget_note(channel, key);
                if !metronome && !rhythm_event && self.mkg_replaces(channel) {
                    self.record_mixed_note(channel, key, 0, false);
                    return;
                }
                let total = self.transpose + self.channel_transpose[channel as usize];
                let key = map_key(&self.midi, channel, transpose_key(channel, key, total));
                let route = if metronome {
                    self.routing.route_for_metronome(key.clamp(0, 127) as u8)
                } else if channel == 9 {
                    self.routing.route_for_drum(key.clamp(0, 127) as u8)
                } else {
                    self.route_for(channel)
                };
                self.note_off_route(route, channel, key);
                if let Some(monitor) = &self.monitor {
                    monitor.note_off(channel.clamp(0, 15) as u8, key.clamp(0, 127) as u8);
                }
            }
            PlayKind::Control {
                channel,
                controller,
                value,
            } => {
                if self.channel_locked(channel) && matches!(controller, 0 | 7 | 10 | 32 | 91 | 93) {
                    // The channel's mixer values are locked by the user.
                } else {
                    match controller {
                        // Reverb (91) and chorus (93) sends are scaled per group.
                        91 => {
                            if (0..16).contains(&channel) {
                                self.cc_reverb[channel as usize] = value;
                                if let Some(monitor) = &self.monitor {
                                    monitor.set_reverb(channel as u8, value.clamp(0, 127) as u8);
                                }
                            }
                            let multiplier = if channel == 9 {
                                self.rev_drum
                            } else {
                                self.rev_inst
                            };
                            let send = self.effect_send(value, multiplier);
                            if self.channel_on_synth(channel) {
                                self.synth.process_midi_message(channel, 0xB0, 91, send);
                            }
                            self.send_to_midi_out(
                                channel,
                                &[0xB0 | channel_byte(channel), 91, midi_data(value)],
                            );
                        }
                        93 => {
                            if (0..16).contains(&channel) {
                                self.cc_chorus[channel as usize] = value;
                                if let Some(monitor) = &self.monitor {
                                    monitor.set_chorus(channel as u8, value.clamp(0, 127) as u8);
                                }
                            }
                            let multiplier = if channel == 9 {
                                self.cho_drum
                            } else {
                                self.cho_inst
                            };
                            let send = self.effect_send(value, multiplier);
                            if self.channel_on_synth(channel) {
                                self.synth.process_midi_message(channel, 0xB0, 93, send);
                            }
                            self.send_to_midi_out(
                                channel,
                                &[0xB0 | channel_byte(channel), 93, midi_data(value)],
                            );
                        }
                        _ => {
                            if (0..16).contains(&channel) {
                                if controller == 7 {
                                    self.channel_volume[channel as usize] =
                                        value.clamp(0, 127) as u8;
                                    if let Some(monitor) = &self.monitor {
                                        monitor
                                            .set_volume(channel as u8, value.clamp(0, 127) as u8);
                                    }
                                } else if controller == 1
                                    && let Some(monitor) = &self.monitor
                                {
                                    monitor
                                        .set_modulation(channel as u8, value.clamp(0, 127) as u8);
                                } else if controller == 0 {
                                    // The drum channel always stays in the percussion bank.
                                    let bank = if channel == 9 {
                                        0
                                    } else {
                                        value.clamp(0, 127) as u8
                                    };
                                    self.channel_bank[channel as usize] = bank;
                                    if let Some(monitor) = &self.monitor {
                                        monitor.set_bank(channel as u8, bank);
                                    }
                                } else if controller == 10 {
                                    self.channel_pan[channel as usize] = value.clamp(0, 127) as u8;
                                    if let Some(monitor) = &self.monitor {
                                        monitor.set_pan(channel as u8, value.clamp(0, 127) as u8);
                                    }
                                }
                            }
                            let value = if channel == 9
                                && self.midi.lock_drum_kit
                                && matches!(controller, 0 | 32)
                            {
                                0
                            } else {
                                value
                            };
                            if self.channel_on_synth(channel) {
                                self.synth
                                    .process_midi_message(channel, 0xB0, controller, value);
                            }
                            self.send_to_midi_out(
                                channel,
                                &[
                                    0xB0 | channel_byte(channel),
                                    midi_data(controller),
                                    midi_data(value),
                                ],
                            );
                        }
                    }
                }
            }
            PlayKind::Program { channel, program } => {
                if !self.channel_locked(channel) {
                    if (0..16).contains(&channel) {
                        self.source_program[channel as usize] = program;
                    }
                    let mapped = map_program(&self.midi, channel, program);
                    if (0..16).contains(&channel) {
                        self.sent_program[channel as usize] = mapped;
                        if let Some(monitor) = &self.monitor {
                            monitor.set_program(channel as u8, mapped.clamp(0, 127) as u8);
                        }
                    }
                    if channel == 9 && self.midi.lock_drum_kit {
                        self.pin_drum_bank();
                    }
                    if self.channel_on_synth(channel) {
                        self.synth.process_midi_message(channel, 0xC0, mapped, 0);
                    }
                    self.send_to_midi_out(
                        channel,
                        &[0xC0 | channel_byte(channel), midi_data(mapped)],
                    );
                }
            }
            PlayKind::Bend { channel, value } => {
                if let Some(monitor) = &self.monitor {
                    monitor.set_bend(channel.clamp(0, 15) as u8, wire_bend_to_signed(value));
                }
                if self.channel_on_synth(channel) {
                    self.synth.process_midi_message(
                        channel,
                        0xE0,
                        value & 0x7F,
                        (value >> 7) & 0x7F,
                    );
                }
                self.send_to_midi_out(
                    channel,
                    &[
                        0xE0 | channel_byte(channel),
                        (value & 0x7F) as u8,
                        ((value >> 7) & 0x7F) as u8,
                    ],
                );
            }
            PlayKind::ChannelPressure { channel, value } => {
                if self.channel_on_synth(channel) {
                    self.synth.process_midi_message(channel, 0xD0, value, 0);
                }
                self.send_to_midi_out(channel, &[0xD0 | channel_byte(channel), midi_data(value)]);
            }
            PlayKind::KeyPressure {
                channel,
                key,
                value,
            } => {
                if self.channel_on_synth(channel) {
                    self.synth.process_midi_message(channel, 0xA0, key, value);
                }
                self.send_to_midi_out(
                    channel,
                    &[
                        0xA0 | channel_byte(channel),
                        midi_data(key),
                        midi_data(value),
                    ],
                );
            }
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        // The audio stream (and this player) is dropped when the user stops or
        // opens another song; without this the external device keeps the last
        // notes sounding.
        self.routing.panic_all();
    }
}

/// Apply one instrument group's volume and velocity window to a note.
///
/// The volume (0-127, with 100 unchanged) scales the velocity first, then the
/// group's minimum and maximum clamp the result, and finally the value stays
/// in the MIDI range. A zero volume therefore leaves the quietest audible note
/// rather than a note-on that would be silently dropped.
fn group_scaled_velocity(options: &MidiOptions, channel: i32, program: u8, velocity: i32) -> i32 {
    if velocity <= 0 || channel == 9 {
        return velocity;
    }
    let group = crate::audio::program_group(program);
    let volume = i32::from(options.group_volume[group]);
    let scaled = velocity * volume / 100;
    let min = i32::from(options.group_velocity_min[group]);
    let max = i32::from(options.group_velocity_max[group]);
    scaled.clamp(min, max).clamp(1, 127)
}

/// Apply one drum group's volume and velocity window to a note.
fn drum_scaled_velocity(options: &MidiOptions, key: i32, velocity: i32) -> i32 {
    if velocity <= 0 {
        return velocity;
    }
    let Some(group) = crate::audio::drum_group(key.clamp(0, 127) as u8) else {
        return velocity;
    };
    let volume = i32::from(options.drum_volume[group]);
    let scaled = velocity * volume / 100;
    let min = i32::from(options.drum_velocity_min[group]);
    let max = i32::from(options.drum_velocity_max[group]);
    scaled.clamp(min, max).clamp(1, 127)
}

/// Drum note used for one metronome click.
///
/// With `metronome_hihat` the closed hi-hat replaces both configured notes, so
/// every beat of the bar gets the same hat sound.
fn beat_note(options: &MidiOptions, first: bool) -> i32 {
    if options.metronome_hihat {
        42
    } else if first {
        i32::from(options.metronome_first)
    } else {
        i32::from(options.metronome_other)
    }
}

/// Low nibble of a MIDI status byte for `channel`.
fn channel_byte(channel: i32) -> u8 {
    (channel as u8) & 0x0F
}

/// Clamp a value into the 7-bit data range MIDI messages allow.
fn midi_data(value: i32) -> u8 {
    value.clamp(0, 127) as u8
}

/// The program actually sent for `channel`, after the MIDI fixes.
fn map_program(options: &MidiOptions, channel: i32, program: i32) -> i32 {
    if channel == 9 {
        return if options.lock_drum_kit {
            i32::from(options.drum_program)
        } else {
            program
        };
    }
    if options.lock_bass && (32..=39).contains(&program) {
        return i32::from(options.bass_program);
    }
    program
}

/// Kick/snare replacement for drum notes.
fn map_key(options: &MidiOptions, channel: i32, key: i32) -> i32 {
    if channel != 9 {
        return key;
    }
    if options.lock_kick && matches!(key, 35 | 36) {
        return i32::from(options.kick_note);
    }
    if options.lock_snare && matches!(key, 31 | 38..=40) {
        return i32::from(options.snare_note);
    }
    key
}

/// General MIDI channel 10 (index 9) is a percussion channel: shifting its
/// note numbers selects different drum sounds instead of transposing a pitch,
/// so percussion is never transposed.
fn transpose_key(channel: i32, key: i32, semitones: i32) -> i32 {
    if channel == 9 {
        key
    } else {
        (key + semitones).clamp(0, 127)
    }
}

// ------------------------------------------------------- loudness metering

/// Real-time loudness (K-weighted) for the master strip.
#[derive(Debug)]
struct LoudnessMeter {
    shelf_left: Biquad,
    shelf_right: Biquad,
    high_pass_left: Biquad,
    high_pass_right: Biquad,
    /// Samples in one 100 ms segment.
    segment_target: usize,
    segment_frames: usize,
    segment_energy: f64,
    /// Mean square of the last 100 ms segments (30 = the 3 s short-term window).
    segments: std::collections::VecDeque<f64>,
    /// Absolute-gated 400 ms block mean squares for the integrated value.
    blocks: Vec<f32>,
    short_cache: f32,
    integrated_cache: f32,
}

impl LoudnessMeter {
    fn new(sample_rate: u32) -> Self {
        let sample_rate = sample_rate.max(1) as f64;
        let mut meter = Self {
            shelf_left: Biquad::default(),
            shelf_right: Biquad::default(),
            high_pass_left: Biquad::default(),
            high_pass_right: Biquad::default(),
            segment_target: (sample_rate * 0.1).round().max(1.0) as usize,
            segment_frames: 0,
            segment_energy: 0.0,
            segments: std::collections::VecDeque::with_capacity(30),
            blocks: Vec::new(),
            short_cache: -70.0,
            integrated_cache: -70.0,
        };
        // BS.1770 K-weighting, derived for the actual device rate. The old
        // fixed 48 kHz coefficients were noticeably wrong at 44.1 kHz and
        // very wrong at 96 kHz.
        let (b0, b1, b2, a1, a2) = k_weighting_shelf(sample_rate);
        meter.shelf_left.set_coefficients(b0, b1, b2, 1.0, a1, a2);
        meter.shelf_right = meter.shelf_left;
        let (b0, b1, b2, a1, a2) = k_weighting_high_pass(sample_rate);
        meter
            .high_pass_left
            .set_coefficients(b0, b1, b2, 1.0, a1, a2);
        meter.high_pass_right = meter.high_pass_left;
        meter
    }

    /// Forget the current song, keeping the filter design.
    fn reset(&mut self) {
        for filter in [
            &mut self.shelf_left,
            &mut self.shelf_right,
            &mut self.high_pass_left,
            &mut self.high_pass_right,
        ] {
            filter.z1 = 0.0;
            filter.z2 = 0.0;
        }
        self.segment_frames = 0;
        self.segment_energy = 0.0;
        self.segments.clear();
        self.blocks.clear();
        self.short_cache = -70.0;
        self.integrated_cache = -70.0;
    }

    /// `master_left`/`master_right` are the master fader/pan gains applied
    /// after the insert chain. Dividing them out measures the same signal a
    /// meter plug-in on the master strip sees: before the fader.
    fn process(&mut self, left: &[f32], right: &[f32], master_left: f32, master_right: f32) {
        let frames = left.len().min(right.len());
        if frames == 0 {
            return;
        }
        let inv_left = if master_left.abs() > 1e-6 {
            1.0 / master_left as f64
        } else {
            0.0
        };
        let inv_right = if master_right.abs() > 1e-6 {
            1.0 / master_right as f64
        } else {
            0.0
        };
        for index in 0..frames {
            let l = self
                .high_pass_left
                .process(self.shelf_left.process(left[index])) as f64
                * inv_left;
            let r = self
                .high_pass_right
                .process(self.shelf_right.process(right[index])) as f64
                * inv_right;
            self.segment_energy += l * l + r * r;
            self.segment_frames += 1;
            if self.segment_frames >= self.segment_target {
                self.finish_segment();
            }
        }
    }

    /// Close one 100 ms segment, update short-term and the 400 ms block.
    fn finish_segment(&mut self) {
        if self.segment_frames == 0 {
            return;
        }
        // BS.1770 sums the channel powers; dividing by the frame count only
        // (not by the two channels) keeps stereo at the standard 0 dB channel
        // weight. Averaging both channels made every reading 3.01 dB low.
        let mean_square = self.segment_energy / self.segment_frames as f64;
        self.segment_energy = 0.0;
        self.segment_frames = 0;
        self.segments.push_back(mean_square);
        while self.segments.len() > 30 {
            self.segments.pop_front();
        }
        let short: f64 = self.segments.iter().sum::<f64>() / self.segments.len() as f64;
        self.short_cache = lufs(short);
        // BS.1770 integrated loudness: 400 ms blocks with a 100 ms hop. The
        // first few blocks use whatever segments exist yet, so the read-out
        // does not stay blank during the opening 400 ms.
        if !self.segments.is_empty() {
            let count = self.segments.len().min(4);
            let block: f64 = self.segments.iter().rev().take(count).sum::<f64>() / count as f64;
            // Absolute gate at -70 LUFS keeps silence out of the average.
            if block > 1e-7 {
                self.blocks.push(block as f32);
                self.integrated_cache = gated_lufs(&self.blocks);
            }
        }
    }

    fn short_lufs(&self) -> f32 {
        self.short_cache
    }

    fn integrated_lufs(&self) -> f32 {
        self.integrated_cache
    }
}

/// Integrated loudness with the absolute (-70 LUFS) and relative (-10 LU)
/// gates from BS.1770. Without the relative gate, quiet verses dragged the
/// displayed value several dB below what meter plug-ins report.
fn gated_lufs(blocks: &[f32]) -> f32 {
    if blocks.is_empty() {
        return -70.0;
    }
    let mean = blocks.iter().map(|value| *value as f64).sum::<f64>() / blocks.len() as f64;
    let relative = lufs(mean) - 10.0;
    let mut sum = 0.0;
    let mut count = 0usize;
    for value in blocks {
        if lufs(*value as f64) > relative {
            sum += *value as f64;
            count += 1;
        }
    }
    if count == 0 {
        lufs(mean)
    } else {
        lufs(sum / count as f64)
    }
}

/// BS.1770 stage 1 high-shelf coefficients for any sample rate.
fn k_weighting_shelf(sample_rate: f64) -> (f32, f32, f32, f32, f32) {
    const F0: f64 = 1681.974_450_955_533;
    const GAIN_DB: f64 = 3.999_843_853_973_347;
    const Q: f64 = 0.707_175_236_955_419_6;
    let k = (std::f64::consts::PI * F0 / sample_rate).tan();
    let vh = 10f64.powf(GAIN_DB / 20.0);
    let vb = vh.powf(0.499_666_774_154_541_6);
    let a0 = 1.0 + k / Q + k * k;
    (
        ((vh + vb * k / Q + k * k) / a0) as f32,
        (2.0 * (k * k - vh) / a0) as f32,
        ((vh - vb * k / Q + k * k) / a0) as f32,
        (2.0 * (k * k - 1.0) / a0) as f32,
        ((1.0 - k / Q + k * k) / a0) as f32,
    )
}

/// BS.1770 stage 2 high-pass coefficients for any sample rate.
fn k_weighting_high_pass(sample_rate: f64) -> (f32, f32, f32, f32, f32) {
    const F0: f64 = 38.135_470_876_024_44;
    const Q: f64 = 0.500_327_037_323_877_3;
    let k = (std::f64::consts::PI * F0 / sample_rate).tan();
    let a0 = 1.0 + k / Q + k * k;
    (
        1.0,
        -2.0,
        1.0,
        (2.0 * (k * k - 1.0) / a0) as f32,
        ((1.0 - k / Q + k * k) / a0) as f32,
    )
}

fn lufs(mean_square: f64) -> f32 {
    if mean_square <= 1e-10 {
        return -70.0;
    }
    ((-0.691 + 10.0 * mean_square.log10()) as f32).max(-70.0)
}

/// One second-order filter (biquad) in transposed direct form II.
#[derive(Debug, Clone, Copy)]
struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

impl Default for Biquad {
    fn default() -> Self {
        // Identity filter.
        Self {
            b0: 1.0,
            b1: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
            z1: 0.0,
            z2: 0.0,
        }
    }
}

impl Biquad {
    fn set_coefficients(&mut self, b0: f32, b1: f32, b2: f32, a0: f32, a1: f32, a2: f32) {
        let inverse = 1.0 / a0;
        self.b0 = b0 * inverse;
        self.b1 = b1 * inverse;
        self.b2 = b2 * inverse;
        self.a1 = a1 * inverse;
        self.a2 = a2 * inverse;
    }

    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}

/// Scale a raw MIDI controller value by a send multiplier.
fn scale_effect(raw: i32, multiplier: f32, enabled: bool) -> i32 {
    if !enabled {
        return 0;
    }
    let raw = raw.clamp(0, 127) as f32;
    (raw * multiplier.clamp(0.0, 1.0)).round().clamp(0.0, 127.0) as i32
}

fn to_play_kind(kind: &EventKind) -> Option<PlayKind> {
    let play = match kind {
        EventKind::NoteOn {
            channel,
            key,
            velocity,
        } => PlayKind::NoteOn {
            channel: *channel as i32,
            key: *key as i32,
            velocity: *velocity as i32,
        },
        EventKind::NoteOff {
            channel,
            key,
            velocity: _,
        } => PlayKind::NoteOff {
            channel: *channel as i32,
            key: *key as i32,
        },
        EventKind::ControlChange {
            channel,
            controller,
            value,
        } => PlayKind::Control {
            channel: *channel as i32,
            controller: *controller as i32,
            value: *value as i32,
        },
        EventKind::ProgramChange { channel, program } => PlayKind::Program {
            channel: *channel as i32,
            program: *program as i32,
        },
        EventKind::PitchBend { channel, value } => PlayKind::Bend {
            channel: *channel as i32,
            value: *value as i32 + 8192,
        },
        EventKind::ChannelPressure { channel, value } => PlayKind::ChannelPressure {
            channel: *channel as i32,
            value: *value as i32,
        },
        EventKind::KeyPressure {
            channel,
            key,
            value,
        } => PlayKind::KeyPressure {
            channel: *channel as i32,
            key: *key as i32,
            value: *value as i32,
        },
        _ => return None,
    };
    Some(play)
}

/// Convert a 14-bit pitch-bend value back to the signed range the monitor uses.
fn wire_bend_to_signed(value: i32) -> i16 {
    (value - 8192).clamp(-8192, 8191) as i16
}

/// Gentle limiter so a hot mix cannot hard-clip (clipping sounds distorted).
#[inline]
fn soft_limit(sample: f32) -> f32 {
    const KNEE: f32 = 0.85;
    let magnitude = sample.abs();
    if magnitude <= KNEE {
        sample
    } else {
        let range = 1.0 - KNEE;
        let excess = (magnitude - KNEE) / range;
        sample.signum() * (KNEE + range * excess.tanh())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stuck_source_fade_does_not_hold_the_next_song() {
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/meter34.mid");
        let song = crate::load(&path, &crate::LoadOptions::default()).unwrap();
        let font = crate::soundfont::silent().unwrap();
        let mut player = Player::new(&song, font, 44_100, 0).unwrap();
        player.play();
        // Simulate a media fade that cannot advance (for example after the
        // media path changed underneath it).
        player.fade_at_media = true;
        player.stop_fade_total = 1024;
        player.stop_fade_remaining = 1024;

        let load = SongLoad::new(&song, None, 44_100, 0, 1.0, true).unwrap();
        player.queue_load(load);
        assert!(player.pending.is_some());

        let mut left = vec![0.0f32; 256];
        let mut right = vec![0.0f32; 256];
        for _ in 0..(44_100 / 256 + 4) {
            player.fill(&mut left, &mut right);
        }
        assert!(
            player.pending.is_none(),
            "the queued song never took over from a stuck fade"
        );
        assert!(player.playing);
        assert!(player.position_us() < 2_000_000);
    }

    #[test]
    fn k_weighting_coefficients_match_the_48_khz_reference() {
        let (b0, b1, b2, a1, a2) = k_weighting_shelf(48_000.0);
        assert!((b0 - 1.535_124_9).abs() < 1e-4);
        assert!((b1 + 2.691_696_2).abs() < 1e-4);
        assert!((b2 - 1.198_392_8).abs() < 1e-4);
        assert!((a1 + 1.690_659_3).abs() < 1e-4);
        assert!((a2 - 0.732_480_8).abs() < 1e-4);
        let (b0, b1, b2, a1, a2) = k_weighting_high_pass(48_000.0);
        assert!((b0 - 1.0).abs() < 1e-6);
        assert!((b1 + 2.0).abs() < 1e-6);
        assert!((b2 - 1.0).abs() < 1e-6);
        assert!((a1 + 1.990_047_5).abs() < 1e-4);
        assert!((a2 - 0.990_072_3).abs() < 1e-4);
    }

    #[test]
    fn loudness_is_measured_before_the_master_fader() {
        let rate = 48_000u32;
        let frames = rate as usize * 4;
        let mut left = Vec::with_capacity(frames);
        let mut right = Vec::with_capacity(frames);
        for index in 0..frames {
            let value = (index as f32 / rate as f32 * 440.0 * std::f32::consts::TAU).sin() * 0.2;
            left.push(value);
            right.push(value);
        }
        let mut unity = LoudnessMeter::new(rate);
        let mut quiet = LoudnessMeter::new(rate);
        let quiet_left: Vec<f32> = left.iter().map(|value| value * 0.5).collect();
        let quiet_right: Vec<f32> = right.iter().map(|value| value * 0.5).collect();
        for start in (0..frames).step_by(512) {
            let end = (start + 512).min(frames);
            unity.process(&left[start..end], &right[start..end], 1.0, 1.0);
            // 0.5 linear = -6 dB on the master fader; the meter must show the
            // same pre-fader loudness as it does at unity.
            quiet.process(&quiet_left[start..end], &quiet_right[start..end], 0.5, 0.5);
        }
        assert!(
            (unity.short_lufs() - quiet.short_lufs()).abs() < 0.1,
            "{} vs {}",
            unity.short_lufs(),
            quiet.short_lufs()
        );
    }

    #[test]
    fn stereo_loudness_sums_both_channels() {
        let rate = 48_000u32;
        let frames = rate as usize * 2;
        let left: Vec<f32> = (0..frames)
            .map(|index| (index as f32 / rate as f32 * 440.0 * std::f32::consts::TAU).sin() * 0.2)
            .collect();
        let silence = vec![0.0f32; frames];
        let mut stereo = LoudnessMeter::new(rate);
        let mut mono = LoudnessMeter::new(rate);
        for start in (0..frames).step_by(512) {
            let end = (start + 512).min(frames);
            stereo.process(&left[start..end], &left[start..end], 1.0, 1.0);
            mono.process(&left[start..end], &silence[start..end], 1.0, 1.0);
        }
        // Two equal channels carry twice the power, i.e. +3.01 LU.
        let difference = stereo.short_lufs() - mono.short_lufs();
        assert!(
            (difference - 3.01).abs() < 0.05,
            "stereo/mono difference was {difference} LU"
        );
    }

    #[test]
    fn integrated_loudness_applies_the_relative_gate() {
        let mut blocks = vec![0.01f32; 10];
        blocks.extend(std::iter::repeat(1e-6f32).take(90));
        let gated = gated_lufs(&blocks);
        assert!(
            gated > -21.5,
            "quiet blocks must not drag the integrated value down: {gated}"
        );
    }

    #[test]
    fn midi_locks_replace_programs_and_drum_notes() {
        let mut options = MidiOptions::default();
        assert_eq!(map_program(&options, 1, 32), 32);
        options.lock_bass = true;
        options.bass_program = 33;
        assert_eq!(map_program(&options, 1, 32), 33);
        assert_eq!(map_program(&options, 1, 39), 33);
        assert_eq!(map_program(&options, 1, 0), 0);

        options.lock_drum_kit = true;
        // `MidiOptions` carries the zero-based program number, so the MIDI
        // page's "25 Electronic" arrives here as 24.
        options.drum_program = 3;
        assert_eq!(map_program(&options, 9, 0), 3);
        options.drum_program = 24;
        assert_eq!(map_program(&options, 9, 0), 24);

        options.lock_kick = true;
        options.kick_note = 36;
        assert_eq!(map_key(&options, 9, 35), 36);
        assert_eq!(map_key(&options, 9, 36), 36);
        assert_eq!(map_key(&options, 9, 38), 38);

        options.lock_snare = true;
        options.snare_note = 40;
        assert_eq!(map_key(&options, 9, 38), 40);
        assert_eq!(map_key(&options, 9, 39), 40);
        assert_eq!(map_key(&options, 9, 31), 40); // Drum Sticks follow the snare
        assert_eq!(map_key(&options, 9, 37), 37); // Side Stick is left alone
        assert_eq!(map_key(&options, 9, 34), 34);
        // Melodic channels are untouched.
        assert_eq!(map_key(&options, 1, 35), 35);
    }

    #[test]
    fn instrument_groups_scale_and_limit_note_velocity() {
        let mut options = MidiOptions::default();
        // Bass is program 32, which belongs to group 8.
        options.group_volume[8] = 50;
        assert_eq!(group_scaled_velocity(&options, 1, 32, 100), 50);
        // The velocity window is applied after the volume.
        options.group_velocity_min[8] = 60;
        assert_eq!(group_scaled_velocity(&options, 1, 32, 100), 60);
        options.group_velocity_min[8] = 0;
        options.group_velocity_max[8] = 40;
        assert_eq!(group_scaled_velocity(&options, 1, 32, 100), 40);
        // Other groups keep their own settings.
        assert_eq!(group_scaled_velocity(&options, 1, 0, 100), 100);
        // Note-offs and drums pass through untouched.
        assert_eq!(group_scaled_velocity(&options, 1, 32, 0), 0);
        assert_eq!(group_scaled_velocity(&options, 9, 32, 100), 100);
        // The result never leaves the seven-bit MIDI range.
        options.group_velocity_max[8] = 127;
        options.group_volume[8] = 100;
        assert_eq!(group_scaled_velocity(&options, 1, 32, 127), 127);
        options.group_volume[8] = 127;
        assert_eq!(group_scaled_velocity(&options, 1, 32, 100), 127);
        options.group_volume[8] = 0;
        assert_eq!(group_scaled_velocity(&options, 1, 32, 100), 1);
    }

    #[test]
    fn drum_groups_scale_and_limit_note_velocity() {
        let mut options = MidiOptions::default();
        // Kick notes are drum group 0.
        options.drum_volume[0] = 50;
        assert_eq!(drum_scaled_velocity(&options, 35, 100), 50);
        options.drum_velocity_min[0] = 60;
        assert_eq!(drum_scaled_velocity(&options, 36, 100), 60);
        options.drum_velocity_min[0] = 0;
        options.drum_velocity_max[0] = 40;
        assert_eq!(drum_scaled_velocity(&options, 35, 100), 40);
        // Unlisted notes keep the velocity from the file.
        assert_eq!(drum_scaled_velocity(&options, 88, 100), 100);
        // Note-offs are never scaled.
        assert_eq!(drum_scaled_velocity(&options, 35, 0), 0);
        // The result stays in the seven-bit MIDI range.
        options.drum_velocity_max[0] = 127;
        options.drum_volume[0] = 127;
        assert_eq!(drum_scaled_velocity(&options, 35, 100), 127);
    }

    #[test]
    fn hihat_replaces_both_metronome_notes() {
        let mut options = MidiOptions {
            metronome: true,
            metronome_first: 75,
            metronome_other: 76,
            ..Default::default()
        };
        assert_eq!(beat_note(&options, true), 75);
        assert_eq!(beat_note(&options, false), 76);
        options.metronome_hihat = true;
        assert_eq!(beat_note(&options, true), 42);
        assert_eq!(beat_note(&options, false), 42);
    }

    #[test]
    fn midi_messages_stay_inside_seven_bits() {
        assert_eq!(channel_byte(0), 0);
        assert_eq!(channel_byte(9), 9);
        assert_eq!(channel_byte(15), 15);
        assert_eq!(midi_data(-1), 0);
        assert_eq!(midi_data(0), 0);
        assert_eq!(midi_data(127), 127);
        assert_eq!(midi_data(200), 127);
        assert_eq!(0x90 | channel_byte(9), 0x99);
        assert_eq!(0xB0 | channel_byte(0), 0xB0);
    }

    #[test]
    fn song_pitch_bend_keeps_its_sign_for_the_monitor() {
        assert_eq!(wire_bend_to_signed(8192), 0);
        assert_eq!(wire_bend_to_signed(0), -8192);
        assert_eq!(wire_bend_to_signed(16383), 8191);
        assert_eq!(wire_bend_to_signed(4096), -4096);
        assert_eq!(wire_bend_to_signed(12288), 4096);
    }

    #[test]
    fn percussion_is_never_transposed() {
        assert_eq!(transpose_key(9, 36, 5), 36);
        assert_eq!(transpose_key(9, 36, -5), 36);
        assert_eq!(transpose_key(0, 60, 5), 65);
        assert_eq!(transpose_key(0, 60, -12), 48);
        assert_eq!(transpose_key(0, 5, -12), 0);
        assert_eq!(transpose_key(0, 120, 12), 127);
    }

    #[test]
    fn limiter_keeps_signal_in_range() {
        for sample in [-4.0, -1.0, -0.5, 0.0, 0.5, 1.0, 4.0] {
            let out = soft_limit(sample);
            assert!(out.abs() <= 1.0, "{sample} -> {out}");
            assert!(out * sample >= 0.0, "sign changed: {sample} -> {out}");
        }
        // Transparent below the knee.
        assert_eq!(soft_limit(0.5), 0.5);
        assert_eq!(soft_limit(-0.5), -0.5);
    }

    #[test]
    fn effect_sends_are_scaled_and_can_be_muted() {
        assert_eq!(scale_effect(64, 1.0, true), 64);
        assert_eq!(scale_effect(64, 0.5, true), 32);
        assert_eq!(scale_effect(64, 0.0, true), 0);
        assert_eq!(scale_effect(64, 1.0, false), 0);
        assert_eq!(scale_effect(200, 1.0, true), 127);
        assert_eq!(scale_effect(-5, 1.0, true), 0);
    }

    #[test]
    fn a_vsti_route_replaces_the_soundfont_and_plays_its_output() {
        use std::sync::atomic::AtomicBool;

        #[derive(Debug)]
        struct TestInstrument {
            active: AtomicBool,
        }

        impl rustysynth::InsertPlugin for TestInstrument {
            fn name(&self) -> &str {
                "Test VSTi"
            }
            fn prepare(&self, _sample_rate: f32, _block_size: usize) {}
            fn process(&self, left: &mut [f32], right: &mut [f32]) {
                self.process_instrument(left, right);
            }
            fn process_instrument(&self, left: &mut [f32], right: &mut [f32]) {
                left.fill(0.0);
                right.fill(0.0);
                if self.active.load(Ordering::Relaxed) {
                    left.fill(0.25);
                    right.fill(0.25);
                }
            }
            fn send_midi(&self, message: &[u8]) {
                match message.first().copied().unwrap_or(0) & 0xF0 {
                    0x90 => {
                        let on = message.get(2).copied().unwrap_or(0) > 0;
                        self.active.store(on, Ordering::Relaxed);
                    }
                    0x80 => self.active.store(false, Ordering::Relaxed),
                    _ => {}
                }
            }
            fn has_editor(&self) -> bool {
                false
            }
            fn editor_size(&self) -> (i32, i32) {
                (0, 0)
            }
            fn open_editor(&self, _parent: isize) -> bool {
                false
            }
            fn close_editor(&self) {}
            fn editor_idle(&self) {}
        }

        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/meter34.mid");
        let song = crate::load(&path, &crate::LoadOptions::default()).unwrap();
        let font = crate::soundfont::silent().unwrap();
        let mut player = Player::new(&song, font, 44_100, 0).unwrap();
        player.apply(Command::SetInstrument {
            slot: 0,
            plugin: Some(Arc::new(TestInstrument {
                active: AtomicBool::new(false),
            })),
        });
        let routing = MidiRouting::open(
            "vsti:1",
            &Default::default(),
            &Default::default(),
            &Default::default(),
            &[],
            &[],
        )
        .unwrap();
        player.apply(Command::SetMidiRouting(routing));
        player.audition_note_on(0, 60, 100);

        let mut left = vec![0.0_f32; 256];
        let mut right = vec![0.0_f32; 256];
        player.fill(&mut left, &mut right);
        let peak = left
            .iter()
            .chain(&right)
            .fold(0.0_f32, |peak, sample| peak.max(sample.abs()));
        assert!(peak > 0.01, "the VSTi output did not reach the mixer");

        player.audition_note_off(0, 60);
        player.fill(&mut left, &mut right);
        let peak = left
            .iter()
            .chain(&right)
            .fold(0.0_f32, |peak, sample| peak.max(sample.abs()));
        assert!(peak < 0.01, "note-off did not silence the VSTi");
    }

    #[test]
    fn mixer_gain_changes_ramp_instead_of_clicking() {
        let path = write_test_wav("gain-ramp", 1.0);
        let song = media_test_song(1_000_000);
        let font = crate::soundfont::silent().unwrap();
        let mut player = Player::new(&song, font, 44_100, 0).unwrap();
        player.open_media(&path).unwrap();
        player.play();
        let mut left = vec![0.0f32; 256];
        let mut right = vec![0.0f32; 256];
        let mut last = 0.0f32;
        for _ in 0..200 {
            player.fill(&mut left, &mut right);
            last = left[255];
            if last.abs() > 0.15 {
                break;
            }
        }
        assert!(last.abs() > 0.15, "test signal did not reach a loud sample");
        let mut gains = [1.0f32; crate::audio::MIXER_CHANNELS];
        gains[crate::audio::MIXER_MP3] = 0.0;
        player.apply(Command::SetMixerGains { gains });
        player.fill(&mut left, &mut right);
        let jump = (left[0] - last).abs();
        assert!(
            jump < 0.03,
            "solo/mute gain change stepped by {jump} instead of ramping"
        );
        assert!(
            left[255].abs() < 0.01,
            "the strip gain did not reach zero ({})",
            left[255]
        );
        let _ = std::fs::remove_file(&path);
    }

    fn write_test_wav(name: &str, seconds: f32) -> std::path::PathBuf {
        let path =
            std::env::temp_dir().join(format!("dontreecrab-{name}-{}.wav", std::process::id()));
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: 44_100,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(&path, spec).unwrap();
        let frames = (44_100.0 * seconds) as usize;
        for index in 0..frames {
            let value = ((index as f32 / 44_100.0 * 440.0 * std::f32::consts::TAU).sin()
                * 0.25
                * i16::MAX as f32) as i16;
            writer.write_sample(value).unwrap();
            writer.write_sample(value).unwrap();
        }
        writer.finalize().unwrap();
        path
    }

    fn media_test_song(duration_us: u64) -> Song {
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/meter34.mid");
        let mut song = crate::load(&path, &crate::LoadOptions::default()).unwrap();
        song.format = SourceFormat::Mp3;
        song.duration_us = duration_us;
        song.events.clear();
        song
    }

    #[test]
    fn truncated_media_tail_does_not_panic_before_the_declared_end() {
        // The decoder ends well before the declared length; the transport keeps
        // reading silence until the song length. This used to drain the sample
        // queue past its length and panic the audio callback.
        let path = write_test_wav("truncated-tail", 0.5);
        let song = media_test_song(1_500_000);
        let font = crate::soundfont::silent().unwrap();
        let mut player = Player::new(&song, font, 44_100, 0).unwrap();
        player.open_media(&path).unwrap();
        player.play();
        let mut left = vec![0.0f32; 256];
        let mut right = vec![0.0f32; 256];
        let mut blocks = 0usize;
        while !player.is_finished() && blocks < 44_100 / 256 * 3 {
            player.fill(&mut left, &mut right);
            blocks += 1;
        }
        assert!(
            player.is_finished(),
            "the transport never reached the declared end"
        );
        assert_eq!(player.position_us(), 1_500_000);
        let _ = std::fs::remove_file(&path);
    }

    fn test_mp4_file(name: &str) -> Option<std::path::PathBuf> {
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
        let ffmpeg = candidates.into_iter().find(|path| path.is_file())?;
        let path =
            std::env::temp_dir().join(format!("dontreecrab-{name}-{}.mp4", std::process::id()));
        let generated = std::process::Command::new(ffmpeg)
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
                "sine=frequency=440:duration=1",
                "-t",
                "1",
                "-c:v",
                "libopenh264",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
                "-b:a",
                "96k",
                "-shortest",
            ])
            .arg(&path)
            .status()
            .map(|status| status.success())
            .unwrap_or(false);
        generated.then_some(path)
    }

    #[test]
    fn mp4_audio_feeds_the_mp4_mixer_strip() {
        let Some(path) = test_mp4_file("mp4-strip") else {
            return;
        };
        let mut song = media_test_song(1_000_000);
        song.format = SourceFormat::Mp4;
        let font = crate::soundfont::silent().unwrap();
        let mut player = Player::new(&song, font, 44_100, 0).unwrap();
        player.open_media(&path).unwrap();
        assert_eq!(player.media_strip, crate::audio::MIXER_MP4);
        player.play();
        let mut left = vec![0.0f32; 256];
        let mut right = vec![0.0f32; 256];
        let mut last = 0.0f32;
        for _ in 0..300 {
            left.fill(0.0);
            right.fill(0.0);
            player.fill(&mut left, &mut right);
            last = left[255];
            if last.abs() > 0.02 {
                break;
            }
        }
        assert!(last.abs() > 0.02, "decoded MP4 audio stayed silent");
        // Muting the MP3 strip must not affect MP4 audio.
        let mut gains = [1.0f32; crate::audio::MIXER_CHANNELS];
        gains[crate::audio::MIXER_MP3] = 0.0;
        player.apply(Command::SetMixerGains { gains });
        player.fill(&mut left, &mut right);
        assert!(
            left[255].abs() > 0.005,
            "MP3 gain muted the MP4 strip ({})",
            left[255]
        );
        // Muting the MP4 strip silences it instead.
        let mut gains = [1.0f32; crate::audio::MIXER_CHANNELS];
        gains[crate::audio::MIXER_MP4] = 0.0;
        player.apply(Command::SetMixerGains { gains });
        player.fill(&mut left, &mut right);
        assert!(
            left[255].abs() < 0.01,
            "MP4 strip gain did not mute ({})",
            left[255]
        );
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn mp4_song_load_targets_the_mp4_mixer_strip() {
        let mut song = media_test_song(1_000_000);
        song.format = SourceFormat::Mp4;
        let load = SongLoad::new(&song, None, 44_100, 0, 1.0, true).unwrap();
        assert_eq!(load.media_strip, crate::audio::MIXER_MP4);
        song.format = SourceFormat::Mp3;
        let load = SongLoad::new(&song, None, 44_100, 0, 1.0, true).unwrap();
        assert_eq!(load.media_strip, crate::audio::MIXER_MP3);
    }

    fn humanize_test_song() -> Song {
        let event = |at_us: u64, kind: EventKind| crate::model::TimedEvent {
            at_us,
            tick: 0,
            track: 0,
            kind,
        };
        let note = |at_us: u64, channel: u8, key: u8, velocity: u8| {
            event(
                at_us,
                EventKind::NoteOn {
                    channel,
                    key,
                    velocity,
                },
            )
        };
        let off = |at_us: u64, channel: u8, key: u8| {
            event(
                at_us,
                EventKind::NoteOff {
                    channel,
                    key,
                    velocity: 0,
                },
            )
        };
        let events = vec![
            note(0, 9, 36, 100),
            off(50_000, 9, 36),
            note(100_000, 0, 60, 100),
            off(150_000, 0, 60),
            note(300_000, 9, 56, 90),
            off(340_000, 9, 56),
            note(500_000, 9, 62, 80),
            off(540_000, 9, 62),
            note(2_500_000, 9, 36, 110),
            off(2_550_000, 9, 36),
        ];
        Song {
            format: SourceFormat::Midi,
            title: None,
            artist: None,
            key: None,
            language: None,
            info: Vec::new(),
            tempo_map: crate::tempo::TempoMap::new(480),
            time_signatures: vec![crate::model::TimeSignatureChange {
                tick: 0,
                numerator: 4,
                denominator: 4,
            }],
            ticks_per_quarter: 480,
            bpm: 120.0,
            duration_us: 4_000_000,
            track_count: 1,
            has_video: false,
            events,
            lyric_lines: Vec::new(),
            chords: Vec::new(),
            vocal_channel: None,
            vocal_right: false,
            media_stereo: false,
            vocal_auto: false,
            year: None,
            creator: None,
        }
    }

    #[test]
    fn humanize_applies_to_drums_and_percussion_with_locks() {
        let song = humanize_test_song();
        let font = crate::soundfont::silent().unwrap();
        let mut player = Player::new(&song, font, 44_100, 0).unwrap();
        let seed = 0x1234_5678_9ABC_DEF0u64;
        let options = HumanizeOptions {
            enabled: true,
            drums_velocity: 100.0,
            drums_timing_ms: 50.0,
            percussion_velocity: 100.0,
            percussion_timing_ms: 50.0,
            lock_cowbell: true,
            lock_first_bar_kick: true,
        };
        player.humanize_seed = seed;
        player.set_humanize(options);

        // First-bar kick (bar 1 ends at 2 s in 4/4 at 120 BPM) is locked,
        // including its paired NoteOff.
        let locks = player.events.iter().find(|event| {
            matches!(
                event.kind,
                PlayKind::NoteOn {
                    channel: 9,
                    key: 36,
                    ..
                }
            ) && event.at_us < 1_000_000
        });
        let Some(PlayKind::NoteOn { velocity, .. }) = locks.map(|event| &event.kind) else {
            panic!("missing first-bar kick");
        };
        assert_eq!(locks.unwrap().at_us, 0);
        assert_eq!(*velocity, 100);
        assert_eq!(
            player
                .events
                .iter()
                .find(|event| {
                    matches!(
                        event.kind,
                        PlayKind::NoteOff {
                            channel: 9,
                            key: 36
                        }
                    ) && event.at_us < 1_000_000
                })
                .unwrap()
                .at_us,
            50_000
        );

        // Locked cowbell stays exact.
        let cowbell = player
            .events
            .iter()
            .find(|event| {
                matches!(
                    event.kind,
                    PlayKind::NoteOn {
                        channel: 9,
                        key: 56,
                        ..
                    }
                )
            })
            .unwrap();
        assert_eq!(cowbell.at_us, 300_000);
        assert!(matches!(
            cowbell.kind,
            PlayKind::NoteOn { velocity: 90, .. }
        ));

        // Percussion follows the percussion values and keeps its NoteOn/Off gap.
        let conga = player
            .events
            .iter()
            .find(|event| {
                matches!(
                    event.kind,
                    PlayKind::NoteOn {
                        channel: 9,
                        key: 62,
                        ..
                    }
                )
            })
            .unwrap();
        let hit = conga.humanize_hit.unwrap();
        let expected_offset = humanize::timing_offset_us(50.0, humanize::timing_factor(seed, hit));
        assert_eq!(conga.at_us as i64, 500_000 + expected_offset);
        let expected_velocity = (80
            + humanize::velocity_offset(32.0, humanize::velocity_factor(seed, hit)))
        .clamp(1, 127);
        assert!(matches!(
            conga.kind,
            PlayKind::NoteOn { velocity, .. } if velocity == expected_velocity
        ));
        let conga_off = player
            .events
            .iter()
            .find(|event| {
                matches!(
                    event.kind,
                    PlayKind::NoteOff {
                        channel: 9,
                        key: 62
                    }
                )
            })
            .unwrap();
        assert_eq!(conga_off.at_us as i64 - conga.at_us as i64, 40_000);

        // Non-drum notes and the bar-2 kick use the right groups.
        let lead = player
            .events
            .iter()
            .find(|event| {
                matches!(
                    event.kind,
                    PlayKind::NoteOn {
                        channel: 0,
                        key: 60,
                        ..
                    }
                )
            })
            .unwrap();
        assert_eq!(lead.at_us, 100_000);
        let bar2_kick = player
            .events
            .iter()
            .find(|event| {
                matches!(
                    event.kind,
                    PlayKind::NoteOn {
                        channel: 9,
                        key: 36,
                        ..
                    }
                ) && event.at_us > 2_000_000
            })
            .unwrap();
        let kick_hit = bar2_kick.humanize_hit.unwrap();
        let kick_offset = humanize::timing_offset_us(50.0, humanize::timing_factor(seed, kick_hit));
        assert_eq!(bar2_kick.at_us as i64, 2_500_000 + kick_offset);
        assert_eq!(
            player
                .events
                .iter()
                .filter(|event| matches!(
                    event.kind,
                    PlayKind::NoteOn {
                        channel: 9,
                        key: 36,
                        ..
                    }
                ))
                .count(),
            2
        );

        // Turning humanize off restores the original schedule.
        player.set_humanize(HumanizeOptions {
            enabled: false,
            ..options
        });
        let restored = player
            .events
            .iter()
            .find(|event| {
                matches!(
                    event.kind,
                    PlayKind::NoteOn {
                        channel: 9,
                        key: 62,
                        ..
                    }
                )
            })
            .unwrap();
        assert_eq!(restored.at_us, 500_000);
        assert!(matches!(
            restored.kind,
            PlayKind::NoteOn { velocity: 80, .. }
        ));

        // Fresh play sessions draw a new seed; Stop clears the session flag.
        player.set_humanize(options);
        player.play();
        assert!(player.humanize_session);
        let first_seed = player.humanize_seed;
        player.apply(Command::Stop);
        assert!(!player.humanize_session);
        player.play();
        assert!(player.humanize_session);
        assert_ne!(first_seed, player.humanize_seed);
    }

    fn test_rhythm() -> Arc<crate::rhythm::Rhythm> {
        let hit = |offset: f64, key: u8, velocity: u8, duration: f64| crate::rhythm::RhythmHit {
            offset,
            key,
            velocity,
            duration,
        };
        Arc::new(crate::rhythm::Rhythm {
            path: std::path::PathBuf::new(),
            name: "TEST".to_owned(),
            bpm: 120.0,
            main: crate::rhythm::RhythmPattern {
                hits: vec![hit(0.0, 42, 100, 0.05), hit(0.5, 38, 90, 0.05)],
            },
            fill: crate::rhythm::RhythmPattern {
                hits: vec![hit(0.0, 49, 110, 0.05), hit(0.5, 46, 100, 0.05)],
            },
        })
    }

    fn rhythm_note_ons(player: &Player, channel: i32) -> Vec<(u64, i32, i32, bool)> {
        player
            .events
            .iter()
            .filter_map(|event| match event.kind {
                PlayKind::NoteOn {
                    channel: event_channel,
                    key,
                    velocity,
                } if event_channel == channel => Some((event.at_us, key, velocity, event.rhythm)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn rhythm_override_replaces_song_drums_and_fill_restores() {
        let song = humanize_test_song();
        let font = crate::soundfont::silent().unwrap();
        let mut player = Player::new(&song, font, 44_100, 0).unwrap();
        let original = rhythm_note_ons(&player, 9);
        assert!(original.iter().any(|(_, key, _, _)| *key == 36));

        player.apply(Command::SetRhythm {
            rhythm: Some(test_rhythm()),
            bpm: 120.0,
        });
        let drum_ons = rhythm_note_ons(&player, 9);
        assert!(!drum_ons.is_empty());
        // Every remaining channel-10 note is a rhythm hit, so the song's own
        // drums (kick 36 / cowbell 56 / conga 62) are gone.
        assert!(drum_ons.iter().all(|(_, _, _, rhythm)| *rhythm));
        assert!(
            !drum_ons
                .iter()
                .any(|(_, key, _, _)| matches!(key, 36 | 56 | 62))
        );
        // 120 BPM 4/4: each bar is 2 seconds. Main hits at bar start and half.
        assert!(
            drum_ons
                .iter()
                .any(|(at, key, vel, _)| *at == 0 && *key == 42 && *vel == 100)
        );
        assert!(
            drum_ons
                .iter()
                .any(|(at, key, _, _)| *at == 1_000_000 && *key == 38)
        );
        assert!(
            drum_ons
                .iter()
                .any(|(at, key, _, _)| *at == 2_000_000 && *key == 42)
        );
        // Non-drum melody notes are untouched.
        assert!(
            rhythm_note_ons(&player, 0)
                .iter()
                .any(|(at, key, _, rhythm)| *at == 100_000 && *key == 60 && !*rhythm)
        );

        // F2 rules by beat (120 BPM, 2 s bar, beats every 500 ms):
        // beat 1 -> full-bar fill immediately in the current bar.
        player.position = 0.0;
        player.apply(Command::RhythmFill);
        let beat1 = rhythm_note_ons(&player, 9);
        assert!(beat1.iter().any(|(at, key, _, _)| *at == 0 && *key == 49));
        assert!(
            beat1
                .iter()
                .any(|(at, key, _, _)| *at == 1_000_000 && *key == 46)
        );
        assert!(
            !beat1
                .iter()
                .any(|(at, key, _, _)| *at == 1_000_000 && *key == 38)
        );
        assert!(
            beat1
                .iter()
                .any(|(at, key, _, _)| *at == 2_000_000 && *key == 42)
        );

        // Pressing slightly into beat 1 still anchors the full-bar fill to the
        // bar line instead of shifting the pattern to the press time.
        player.position = 100_000.0;
        player.apply(Command::RhythmFill);
        let beat1_late = rhythm_note_ons(&player, 9);
        assert!(
            beat1_late
                .iter()
                .any(|(at, key, _, _)| *at == 0 && *key == 49)
        );
        assert!(
            beat1_late
                .iter()
                .any(|(at, key, _, _)| *at == 1_000_000 && *key == 46)
        );
        assert!(
            !beat1_late
                .iter()
                .any(|(at, key, _, _)| *at == 100_000 && *key == 49)
        );
        assert!(
            !beat1_late
                .iter()
                .any(|(at, key, _, _)| *at == 1_100_000 && *key == 46)
        );

        // Beat 2 -> second half of the fill enters on beat 3 (1 s), no beat-1
        // fill hit; Main returns on the next bar.
        player.position = 500_000.0;
        player.apply(Command::RhythmFill);
        let beat2 = rhythm_note_ons(&player, 9);
        assert!(
            beat2
                .iter()
                .any(|(at, key, _, _)| *at == 1_000_000 && *key == 46)
        );
        assert!(!beat2.iter().any(|(_, key, _, _)| *key == 49));
        assert!(
            !beat2
                .iter()
                .any(|(at, key, _, _)| *at == 1_000_000 && *key == 38)
        );
        assert!(
            beat2
                .iter()
                .any(|(at, key, _, _)| *at == 2_000_000 && *key == 42)
        );
        assert!(
            beat2
                .iter()
                .any(|(at, key, _, _)| *at == 3_000_000 && *key == 38)
        );

        // Beat 3 (mid-beat at 1.2 s) -> second half of the fill stays on the
        // beat-3 grid line (1 s), not shifted to the press time; normal tempo.
        player.position = 1_200_000.0;
        player.apply(Command::RhythmFill);
        let beat3 = rhythm_note_ons(&player, 9);
        assert!(
            beat3
                .iter()
                .any(|(at, key, _, _)| *at == 1_000_000 && *key == 46)
        );
        assert!(
            !beat3
                .iter()
                .any(|(at, key, _, _)| *at == 1_200_000 && *key == 46)
        );
        assert!(!beat3.iter().any(|(_, key, _, _)| *key == 49));
        assert!(
            beat3
                .iter()
                .any(|(at, key, _, _)| *at == 2_000_000 && *key == 42)
        );

        // Beat 4 -> the current bar keeps Main (including key 38 at 1 s), and
        // the next bar plays a full-bar fill (key 49 at 2 s, key 46 at 3 s);
        // Main returns on the following bar (4 s).
        player.position = 1_500_000.0;
        player.apply(Command::RhythmFill);
        let beat4 = rhythm_note_ons(&player, 9);
        assert!(
            beat4
                .iter()
                .any(|(at, key, _, _)| *at == 1_000_000 && *key == 38)
        );
        assert!(
            beat4
                .iter()
                .any(|(at, key, _, _)| *at == 2_000_000 && *key == 49)
        );
        assert!(
            beat4
                .iter()
                .any(|(at, key, _, _)| *at == 3_000_000 && *key == 46)
        );
        assert!(
            !beat4
                .iter()
                .any(|(at, key, _, _)| *at == 2_000_000 && *key == 42)
        );
        assert!(
            !beat4
                .iter()
                .any(|(at, key, _, _)| *at == 3_000_000 && *key == 38)
        );
        assert!(
            beat4
                .iter()
                .any(|(at, key, _, _)| *at == 4_000_000 && *key == 42)
        );

        // F1: original drums return and the override events disappear.
        player.apply(Command::SetRhythm {
            rhythm: None,
            bpm: 120.0,
        });
        let restored = rhythm_note_ons(&player, 9);
        assert!(restored.iter().all(|(_, _, _, rhythm)| !*rhythm));
        assert!(
            restored
                .iter()
                .any(|(at, key, _, _)| *at == 0 && *key == 36)
        );
        assert!(
            restored
                .iter()
                .any(|(at, key, _, _)| *at == 500_000 && *key == 62)
        );
    }

    #[test]
    fn standalone_rhythm_loops_at_its_bpm_in_preview() {
        let font = crate::soundfont::silent().unwrap();
        let mut player = Player::new_preview(font, 44_100, 0, 64).unwrap();
        player.apply(Command::SetRhythm {
            rhythm: Some(test_rhythm()),
            bpm: 120.0,
        });
        let events = rhythm_note_ons(&player, 9);
        assert!(!events.is_empty());
        assert!(events.iter().all(|(_, _, _, rhythm)| *rhythm));
        assert!(events.iter().any(|(at, key, _, _)| *at == 0 && *key == 42));
        assert!(
            events
                .iter()
                .any(|(at, key, _, _)| *at == 1_000_000 && *key == 38)
        );
        let mut left = vec![0.0f32; 256];
        let mut right = vec![0.0f32; 256];
        player.fill(&mut left, &mut right);
        assert!(player.position_us() > 0);
        assert!(
            player.active_notes.iter().any(|note| note.channel == 9),
            "standalone preview should dispatch channel-10 hits"
        );

        // Changing the standalone tempo keeps the current bar at its old
        // timing and applies the new 60 BPM (4 s bars) from the next bar line.
        player.apply(Command::SetRhythmBpm(60.0));
        let slower = rhythm_note_ons(&player, 9);
        assert!(slower.iter().any(|(at, key, _, _)| *at == 0 && *key == 42));
        assert!(
            slower
                .iter()
                .any(|(at, key, _, _)| *at == 1_000_000 && *key == 38)
        );
        assert!(
            slower
                .iter()
                .any(|(at, key, _, _)| *at == 2_000_000 && *key == 42)
        );
        assert!(
            slower
                .iter()
                .any(|(at, key, _, _)| *at == 4_000_000 && *key == 38)
        );

        // F2 while idle follows the same beat rules, at the standalone loop's
        // 120 BPM (2 s bar, beats every 500 ms). Reset the loop for each case.
        let reset = |player: &mut Player| {
            player.apply(Command::SetRhythm {
                rhythm: Some(test_rhythm()),
                bpm: 120.0,
            });
        };

        // Beat 1 -> full-bar fill immediately in the current bar.
        reset(&mut player);
        player.position = 0.0;
        player.apply(Command::RhythmFill);
        let beat1 = rhythm_note_ons(&player, 9);
        assert!(beat1.iter().any(|(at, key, _, _)| *at == 0 && *key == 49));
        assert!(
            beat1
                .iter()
                .any(|(at, key, _, _)| *at == 1_000_000 && *key == 46)
        );
        assert!(!beat1.iter().any(|(at, key, _, _)| *at == 0 && *key == 42));
        assert!(
            beat1
                .iter()
                .any(|(at, key, _, _)| *at == 2_000_000 && *key == 42)
        );

        // Pressing slightly into beat 1 still starts the full-bar fill on the
        // bar grid, not at the press time.
        reset(&mut player);
        player.position = 100_000.0;
        player.apply(Command::RhythmFill);
        let beat1_late = rhythm_note_ons(&player, 9);
        assert!(
            beat1_late
                .iter()
                .any(|(at, key, _, _)| *at == 0 && *key == 49)
        );
        assert!(
            beat1_late
                .iter()
                .any(|(at, key, _, _)| *at == 1_000_000 && *key == 46)
        );
        assert!(
            !beat1_late
                .iter()
                .any(|(at, key, _, _)| *at == 100_000 && *key == 49)
        );
        assert!(
            !beat1_late
                .iter()
                .any(|(at, key, _, _)| *at == 1_100_000 && *key == 46)
        );
        assert!(
            player.events[player.next_event].at_us >= 100_000,
            "the already-passed grid hit must be skipped on playback"
        );

        // Beat 2 -> second half enters on beat 3 (1 s).
        reset(&mut player);
        player.position = 500_000.0;
        player.apply(Command::RhythmFill);
        let beat2 = rhythm_note_ons(&player, 9);
        assert!(
            beat2
                .iter()
                .any(|(at, key, _, _)| *at == 1_000_000 && *key == 46)
        );
        assert!(!beat2.iter().any(|(_, key, _, _)| *key == 49));
        assert!(
            beat2
                .iter()
                .any(|(at, key, _, _)| *at == 2_000_000 && *key == 42)
        );
        assert!(
            beat2
                .iter()
                .any(|(at, key, _, _)| *at == 3_000_000 && *key == 38)
        );

        // Beat 3 (mid-beat at 1.2 s) -> second half stays on the beat-3 grid
        // line (1 s) instead of shifting to the press time.
        reset(&mut player);
        player.position = 1_200_000.0;
        player.apply(Command::RhythmFill);
        let beat3 = rhythm_note_ons(&player, 9);
        assert!(
            beat3
                .iter()
                .any(|(at, key, _, _)| *at == 1_000_000 && *key == 46)
        );
        assert!(
            !beat3
                .iter()
                .any(|(at, key, _, _)| *at == 1_200_000 && *key == 46)
        );
        assert!(!beat3.iter().any(|(_, key, _, _)| *key == 49));
        assert!(
            beat3
                .iter()
                .any(|(at, key, _, _)| *at == 2_000_000 && *key == 42)
        );

        // Beat 4 -> next bar plays a full-bar fill; Main resumes after it.
        reset(&mut player);
        player.position = 1_500_000.0;
        player.apply(Command::RhythmFill);
        let beat4 = rhythm_note_ons(&player, 9);
        assert!(
            beat4
                .iter()
                .any(|(at, key, _, _)| *at == 1_000_000 && *key == 38)
        );
        assert!(
            beat4
                .iter()
                .any(|(at, key, _, _)| *at == 2_000_000 && *key == 49)
        );
        assert!(
            beat4
                .iter()
                .any(|(at, key, _, _)| *at == 3_000_000 && *key == 46)
        );
        assert!(
            !beat4
                .iter()
                .any(|(at, key, _, _)| *at == 2_000_000 && *key == 42)
        );
        assert!(
            !beat4
                .iter()
                .any(|(at, key, _, _)| *at == 3_000_000 && *key == 38)
        );
        assert!(
            beat4
                .iter()
                .any(|(at, key, _, _)| *at == 4_000_000 && *key == 42)
        );

        // Turning the mode off stops the standalone loop.
        player.apply(Command::SetRhythm {
            rhythm: None,
            bpm: 120.0,
        });
        assert!(player.events.is_empty());
    }

    #[test]
    fn bpm_drag_keeps_note_off_at_bar_line() {
        let font = crate::soundfont::silent().unwrap();
        let mut player = Player::new_preview(font, 44_100, 0, 64).unwrap();
        player.apply(Command::SetRhythm {
            rhythm: Some(test_rhythm()),
            bpm: 120.0,
        });
        let boundary = 2_000_000u64;
        // Simulate a held drum hit ending on the bar line and an old next-bar
        // note at the same time. Dragging BPM across this boundary must keep
        // the NoteOff (no stuck voice) while replacing the old next-bar note.
        player.events.push(PlayEvent {
            at_us: boundary,
            kind: PlayKind::NoteOff {
                channel: 9,
                key: 99,
            },
            metronome: false,
            rhythm: true,
            humanize_hit: None,
            humanize_first_bar: false,
        });
        player.events.push(PlayEvent {
            at_us: boundary,
            kind: PlayKind::NoteOn {
                channel: 9,
                key: 98,
                velocity: 100,
            },
            metronome: false,
            rhythm: true,
            humanize_hit: None,
            humanize_first_bar: false,
        });
        player.events.sort_by_key(|event| event.at_us);
        player.apply(Command::SetRhythmBpm(150.0));
        assert!(player.events.iter().any(|event| {
            event.at_us == boundary && matches!(event.kind, PlayKind::NoteOff { key: 99, .. })
        }));
        assert!(
            !player
                .events
                .iter()
                .any(|event| { matches!(event.kind, PlayKind::NoteOn { key: 98, .. }) })
        );
    }

    #[test]
    fn live_visualizer_feed_follows_rhythm_and_transpose() {
        let song = humanize_test_song();
        let font = crate::soundfont::silent().unwrap();
        let mut player = Player::new(&song, font, 44_100, 0).unwrap();
        let monitor = Arc::new(MidiMonitor::default());
        player.set_monitor(Arc::clone(&monitor));
        let mut cursor = crate::audio::monitor::NoteEventCursor::default();
        let mut events = Vec::new();

        player.set_transpose(2);
        player.apply(Command::SetRhythm {
            rhythm: Some(test_rhythm()),
            bpm: 120.0,
        });
        // A full-bar fill on bar 1 makes the first hit the fill's key 49.
        player.apply(Command::RhythmFill);
        player.play();
        let mut left = vec![0.0f32; 256];
        let mut right = vec![0.0f32; 256];
        player.fill(&mut left, &mut right);
        monitor.drain_live_notes(&mut cursor, &mut events);
        // The rhythm override's first-bar Fill In hit feeds the drum visualizer.
        assert!(
            events
                .iter()
                .any(|event| event.on && event.channel == 9 && event.note == 49)
        );
        assert!(
            !events
                .iter()
                .any(|event| event.on && event.channel == 9 && event.note == 36)
        );

        events.clear();
        while player.position_us() < 150_000 {
            player.fill(&mut left, &mut right);
        }
        monitor.drain_live_notes(&mut cursor, &mut events);
        // The melody at 100 ms reaches the feed at its actual transposed key.
        assert!(
            events
                .iter()
                .any(|event| event.on && event.channel == 0 && event.note == 62)
        );
    }

    #[test]
    fn new_song_in_rhythm_mode_starts_with_fill_bar() {
        let first = humanize_test_song();
        let second = humanize_test_song();
        let font = crate::soundfont::silent().unwrap();
        let mut player = Player::new(&first, font, 44_100, 0).unwrap();
        player.play();
        player.apply(Command::SetRhythm {
            rhythm: Some(test_rhythm()),
            bpm: 120.0,
        });
        let load = SongLoad::new(&second, None, 44_100, 0, 1.0, true).unwrap();
        player.queue_load(load);
        let mut left = vec![0.0f32; 256];
        let mut right = vec![0.0f32; 256];
        let mut blocks = 0usize;
        while player.pending.is_some() && blocks < 44_100 / 256 {
            player.fill(&mut left, &mut right);
            blocks += 1;
        }
        assert!(player.pending.is_none(), "the queued song never started");
        assert!(
            blocks > 1,
            "the old song should fade out before the new one takes over"
        );

        let ons = rhythm_note_ons(&player, 9);
        // Bar 1 (0..2 s at 120 BPM) is the Fill In pattern.
        assert!(
            ons.iter()
                .any(|(at, key, _, rhythm)| *at == 0 && *key == 49 && *rhythm)
        );
        assert!(
            ons.iter()
                .any(|(at, key, _, rhythm)| *at == 1_000_000 && *key == 46 && *rhythm)
        );
        assert!(!ons.iter().any(|(at, key, _, _)| *at == 0 && *key == 42));
        // Bar 2 returns to the Main groove.
        assert!(
            ons.iter()
                .any(|(at, key, _, rhythm)| *at == 2_000_000 && *key == 42 && *rhythm)
        );
        assert!(
            ons.iter()
                .any(|(at, key, _, rhythm)| *at == 3_000_000 && *key == 38 && *rhythm)
        );

        // The short fade-in also completes and leaves full volume.
        for _ in 0..100 {
            player.fill(&mut left, &mut right);
        }
        assert_eq!(player.load_fade_in_total, 0);
        assert_eq!(player.load_fade_out_total, 0);
    }

    #[test]
    fn stop_then_play_rewinds_the_media_source() {
        let path = write_test_wav("stop-rewind", 2.0);
        let song = media_test_song(2_000_000);
        let font = crate::soundfont::silent().unwrap();
        let mut player = Player::new(&song, font, 44_100, 0).unwrap();
        player.open_media(&path).unwrap();
        player.play();
        let mut left = vec![0.0f32; 512];
        let mut right = vec![0.0f32; 512];
        while player.position_us() < 1_000_000 {
            player.fill(&mut left, &mut right);
        }
        player.apply(Command::Stop);
        // Let the de-click fade finish and the transport reset to the start.
        for _ in 0..4 {
            player.fill(&mut left, &mut right);
        }
        assert_eq!(player.position_us(), 0);
        player.apply(Command::Play);
        while player.position_us() < 1_200_000 && !player.is_finished() {
            player.fill(&mut left, &mut right);
        }
        let peak = left
            .iter()
            .chain(&right)
            .fold(0.0f32, |peak, sample| peak.max(sample.abs()));
        assert!(
            peak > 0.01,
            "Play after Stop stayed at the old position instead of rewinding"
        );
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn enabling_humanize_during_playback_keeps_future_events() {
        let song = humanize_test_song();
        let font = crate::soundfont::silent().unwrap();
        let mut player = Player::new(&song, font, 44_100, 0).unwrap();
        player.play();
        let mut left = vec![0.0f32; 512];
        let mut right = vec![0.0f32; 512];
        while player.position_us() < 60_000 {
            player.fill(&mut left, &mut right);
        }
        let position = player.position;
        player.set_humanize(HumanizeOptions {
            enabled: true,
            drums_velocity: 100.0,
            drums_timing_ms: 50.0,
            percussion_velocity: 100.0,
            percussion_timing_ms: 50.0,
            lock_cowbell: true,
            lock_first_bar_kick: false,
        });
        // Both the drum and lead notes that are still ahead stay scheduled.
        assert!(
            player
                .events
                .iter()
                .any(|event| event.at_us as f64 > position
                    && matches!(event.kind, PlayKind::NoteOn { channel: 9, .. }))
        );
        assert!(
            player
                .events
                .iter()
                .any(|event| event.at_us as f64 > position
                    && matches!(event.kind, PlayKind::NoteOn { channel: 0, .. }))
        );
        let next = player.events.get(player.next_event).expect("future event");
        assert!(next.at_us as f64 >= position);
        while player.position_us() < 600_000 {
            player.fill(&mut left, &mut right);
        }
        assert!(
            player.next_event > 0,
            "scheduled events never dispatched after enabling humanize"
        );
    }

    #[test]
    fn seek_after_live_humanize_restores_events_before_the_toggle() {
        let song = humanize_test_song();
        let font = crate::soundfont::silent().unwrap();
        let mut player = Player::new(&song, font, 44_100, 0).unwrap();
        let full_len = player.events.len();
        player.play();
        let mut left = vec![0.0f32; 512];
        let mut right = vec![0.0f32; 512];
        while player.position_us() < 350_000 {
            player.fill(&mut left, &mut right);
        }
        player.set_humanize(HumanizeOptions {
            enabled: true,
            drums_velocity: 50.0,
            drums_timing_ms: 25.0,
            percussion_velocity: 50.0,
            percussion_timing_ms: 25.0,
            lock_cowbell: false,
            lock_first_bar_kick: false,
        });
        // The live schedule keeps only future events until the next seek.
        assert!(player.events_partial);
        assert!(player.events.len() < full_len);

        // Jumping back before the toggle point (Time Bar drag / previous bar)
        // must rebuild the full schedule so the lead and drum notes before
        // the toggle point still play, and a forward skip keeps its state.
        player.apply(Command::Seek(80_000));
        assert!(!player.events_partial);
        assert_eq!(player.events.len(), full_len);
        let next = player.next_event;
        assert!(player.events[next..].iter().any(|event| {
            event.at_us == 100_000
                && matches!(
                    event.kind,
                    PlayKind::NoteOn {
                        channel: 0,
                        key: 60,
                        ..
                    }
                )
        }));
        while player.position_us() < 600_000 {
            player.fill(&mut left, &mut right);
        }
        assert!(
            player.next_event > next,
            "events after seeking never dispatched"
        );

        // A later forward skip after another live Humanize change also needs
        // the state events before the playhead.
        player.set_humanize(HumanizeOptions {
            enabled: true,
            drums_velocity: 75.0,
            drums_timing_ms: 30.0,
            percussion_velocity: 75.0,
            percussion_timing_ms: 30.0,
            lock_cowbell: false,
            lock_first_bar_kick: false,
        });
        assert!(player.events_partial);
        player.apply(Command::Seek(2_400_000));
        assert!(!player.events_partial);
        assert_eq!(player.events.len(), full_len);
        assert!(player.next_event < player.events.len());
    }
}
