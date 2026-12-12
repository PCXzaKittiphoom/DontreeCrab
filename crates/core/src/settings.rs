use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use base64::Engine;
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

/// How a key change (transpose) treats the notes that are already sounding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TransposeMode {
    /// One command transposes every instrument except the drums, including
    /// the notes that are already playing (Roland "All Tuner").
    #[default]
    All,
    /// The same result, but the player sends one command per channel
    /// ("Wolf Tuner").
    Wolf,
    /// Transpose only the notes that start after the change; sounding notes
    /// are cut. Works with devices that ignore the bulk messages
    /// ("Recovery Tuner").
    Recovery,
}

/// Which channel strips the mixer window shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum MixerStripDisplay {
    /// Every instrument and drum strip.
    #[default]
    All,
    /// Only the instrument and drum strips the loaded song uses. The
    /// metronome and MP3 strips stay visible because they are not MIDI
    /// instrument channels; the MKG strip appears only while an MKG song is
    /// loaded.
    UsedBySong,
}

/// MIDI reset command used before a song and by the "Reset MIDI" button.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum MidiReset {
    /// General MIDI reset (`F0 7E 7F 09 01 F7`).
    #[default]
    Gm,
    /// Roland GS reset (`F0 41 10 42 12 40 00 7F 00 41 F7`).
    Gs,
    /// Yamaha XG reset (`F0 43 10 4C 00 00 7E 00 F7`).
    Xg,
    /// Roland-specific reset: GS reset plus a controller reset.
    Roland,
    /// Software synthesizer: no SysEx, just the standard controllers
    /// (CC120/121/123 and sustain off).
    SoundFont,
}

impl MidiReset {
    /// SysEx message this reset sends to an external device, if any.
    pub fn sysex(self) -> Option<&'static [u8]> {
        match self {
            Self::Gm => Some(&[0xF0, 0x7E, 0x7F, 0x09, 0x01, 0xF7]),
            Self::Gs | Self::Roland => Some(&[
                0xF0, 0x41, 0x10, 0x42, 0x12, 0x40, 0x00, 0x7F, 0x00, 0x41, 0xF7,
            ]),
            Self::Xg => Some(&[0xF0, 0x43, 0x10, 0x4C, 0x00, 0x00, 0x7E, 0x00, 0xF7]),
            Self::SoundFont => None,
        }
    }
}

/// Preset families for the Multi SoundFont workflow.
///
/// The UI stores the chosen family now; the SoundFont loading/merging step is
/// a later stage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum MultiSoundfontPreset {
    #[default]
    General,
    LukThung,
    LukKrung,
    PueaCheewit,
    Sixties,
    International,
    Rock,
    Remix,
    LamSing,
    Jazz,
    ThaiMusic,
}

impl MultiSoundfontPreset {
    /// Every preset in display order.
    pub const ALL: [Self; 11] = [
        Self::General,
        Self::LukThung,
        Self::LukKrung,
        Self::PueaCheewit,
        Self::Sixties,
        Self::International,
        Self::Rock,
        Self::Remix,
        Self::LamSing,
        Self::Jazz,
        Self::ThaiMusic,
    ];

    /// Position in [`Self::ALL`].
    pub fn index(self) -> usize {
        Self::ALL
            .iter()
            .position(|preset| *preset == self)
            .unwrap_or(0)
    }

    /// Message id used by the UI (translated in `locales/`).
    pub fn label(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::LukThung => "Luk Thung",
            Self::LukKrung => "Luk Krung",
            Self::PueaCheewit => "Puea Cheewit",
            Self::Sixties => "60's",
            Self::International => "International",
            Self::Rock => "Rock",
            Self::Remix => "Remix",
            Self::LamSing => "Lam Sing",
            Self::Jazz => "Jazz",
            Self::ThaiMusic => "Thai Music",
        }
    }
}

/// SoundFont pool and group mapping for one Multi SoundFont preset.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MultiSoundfontPresetSettings {
    /// Extra SF2/SF3 files for this preset. Index 0 of the mapping tables is
    /// always the main SoundFont from [`Settings::soundfont`].
    pub soundfonts: Vec<std::path::PathBuf>,
    /// Font index per instrument group (20 entries; 0 = main).
    pub instrument_fonts: Vec<u8>,
    /// Per-program override (128 entries; `None` = follow the group).
    pub instrument_item_fonts: Vec<Option<u8>>,
    /// Font index per drum group (9 entries; 0 = main).
    pub drum_fonts: Vec<u8>,
    /// Per-drum-note override (128 entries; `None` = follow the group).
    pub drum_note_fonts: Vec<Option<u8>>,
}

impl Default for MultiSoundfontPresetSettings {
    fn default() -> Self {
        Self {
            soundfonts: Vec::new(),
            instrument_fonts: vec![0; crate::audio::GROUPS],
            instrument_item_fonts: vec![None; 128],
            drum_fonts: vec![0; crate::audio::DRUM_GROUPS],
            drum_note_fonts: vec![None; 128],
        }
    }
}

impl MultiSoundfontPresetSettings {
    /// Pads/truncates the tables and drops indices past the font list.
    pub fn normalise(&mut self) {
        self.instrument_fonts.resize(crate::audio::GROUPS, 0);
        self.instrument_fonts.truncate(crate::audio::GROUPS);
        self.instrument_item_fonts.resize(128, None);
        self.instrument_item_fonts.truncate(128);
        self.drum_fonts.resize(crate::audio::DRUM_GROUPS, 0);
        self.drum_fonts.truncate(crate::audio::DRUM_GROUPS);
        self.drum_note_fonts.resize(128, None);
        self.drum_note_fonts.truncate(128);
        let max = self.soundfonts.len().min(u8::MAX as usize) as u8;
        for value in self.instrument_fonts.iter_mut().chain(&mut self.drum_fonts) {
            if *value > max {
                *value = 0;
            }
        }
        for value in self
            .instrument_item_fonts
            .iter_mut()
            .chain(&mut self.drum_note_fonts)
        {
            if value.is_some_and(|font| font > max) {
                *value = None;
            }
        }
    }
}

/// How a channel is placed on a hardware output device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum OutputLineMode {
    /// FL + FR on the device's first stereo pair.
    #[default]
    Stereo,
    /// The left signal on the device's first output channel.
    MonoLeft,
    /// The right signal on the device's second output channel.
    MonoRight,
}

impl OutputLineMode {
    /// Message id used by the UI (translated in `locales/`).
    pub fn label(self) -> &'static str {
        match self {
            Self::Stereo => "Stereo Front",
            Self::MonoLeft => "Mono Front Left",
            Self::MonoRight => "Mono Front Right",
        }
    }
}

/// One hardware output target for a mixer channel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct OutputTarget {
    /// Device id from [`crate::audio::output_devices`]; `None` = Master.
    pub device: Option<String>,
    /// Placement when a device is selected.
    pub mode: OutputLineMode,
}

impl OutputTarget {
    pub fn is_master(&self) -> bool {
        self.device.is_none()
    }
}

/// Per-row hardware output routing for the mixer channels, Insert buses and
/// effect send returns ("2 LINE" in karaoke setups).
///
/// A target with no device stays on the Master output. A device target sends
/// the row after its fader, pan and insert chain directly to that device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OutputRouting {
    /// Output target per channel strip.
    pub strip_targets: Vec<OutputTarget>,
    /// Output target per Insert bus.
    pub bus_targets: Vec<OutputTarget>,
    /// Output target per effect send return.
    pub send_targets: Vec<OutputTarget>,
}

impl Default for OutputRouting {
    fn default() -> Self {
        Self {
            strip_targets: vec![OutputTarget::default(); crate::audio::MIXER_CHANNELS],
            bus_targets: vec![OutputTarget::default(); crate::audio::MIXER_BUSES],
            send_targets: vec![OutputTarget::default(); crate::audio::MIXER_SENDS],
        }
    }
}

impl OutputRouting {
    /// Pads/truncates the tables and clears blank device ids.
    pub fn normalise(&mut self) {
        self.strip_targets
            .resize_with(crate::audio::MIXER_CHANNELS, OutputTarget::default);
        self.strip_targets.truncate(crate::audio::MIXER_CHANNELS);
        self.bus_targets
            .resize_with(crate::audio::MIXER_BUSES, OutputTarget::default);
        self.bus_targets.truncate(crate::audio::MIXER_BUSES);
        self.send_targets
            .resize_with(crate::audio::MIXER_SENDS, OutputTarget::default);
        self.send_targets.truncate(crate::audio::MIXER_SENDS);
        for target in self
            .strip_targets
            .iter_mut()
            .chain(&mut self.bus_targets)
            .chain(&mut self.send_targets)
        {
            if target
                .device
                .as_ref()
                .is_some_and(|device| device.trim().is_empty())
            {
                target.device = None;
            }
        }
    }

    /// Every routable target in table order.
    pub fn all_targets(&self) -> impl Iterator<Item = &OutputTarget> {
        self.strip_targets
            .iter()
            .chain(&self.bus_targets)
            .chain(&self.send_targets)
    }

    /// Unique device ids used by any row, in first-seen order.
    pub fn used_devices(&self) -> Vec<String> {
        let mut devices: Vec<String> = Vec::new();
        for target in self.all_targets() {
            if let Some(device) = &target.device
                && !devices.iter().any(|known| known == device)
            {
                devices.push(device.clone());
            }
        }
        devices
    }
}

/// Vertical placement of the karaoke lyric block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TextVisibility {
    /// Existing settings that still say `center` migrate to the lower block.
    #[default]
    #[serde(alias = "center")]
    Lower,
    Upper,
}

/// Which screen displays the karaoke lyrics or chord boxes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ScreenChoice {
    #[default]
    Main,
    Secondary,
    Both,
}

/// What the secondary display shows besides the lyrics/chords it is allowed to
/// show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SecondaryPanel {
    #[default]
    Playlist,
    Search,
    /// No playlist/search panel; the lyrics and chords use the whole screen.
    Off,
}

/// What fills the area behind the lyrics.
/// Artwork behind the lyrics.
///
/// `Default` only exists so settings written before the background picker was
/// simplified still load; [`Settings::sanitise`] migrates it to [`Self::Image`],
/// which shows the artwork shipped with the player until an external image is
/// chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum BackgroundStyle {
    /// Legacy value: the artwork shipped with the player.
    Default,
    /// The flat `background_color` fill.
    Color,
    /// An external .png/.jpg scaled to the window, or the shipped artwork
    /// when no file is selected.
    #[default]
    Image,
}

/// How the moving karaoke cursor is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CursorVisibility {
    #[default]
    ModernUpper,
    LegacyCursor,
}

/// Font used for the karaoke lyric text (never for the UI).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum FontStyle {
    #[default]
    Regular,
    Bold,
    /// Use the external font stored in [`Settings::lyric_font`].
    Custom,
}

/// One mixer strip (channel, Insert bus or send return) as saved in
/// `settings.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MixerStripState {
    /// Fader value (0..200, 100 = unity gain).
    pub volume: f32,
    pub mute: bool,
    /// Pan (-1 = left, 0 = centre, 1 = right).
    pub pan: f32,
    /// Send A-D levels (0..200).
    pub sends: Vec<f32>,
}

impl Default for MixerStripState {
    fn default() -> Self {
        Self {
            volume: 100.0,
            mute: false,
            pan: 0.0,
            sends: vec![0.0; crate::audio::MIXER_SENDS],
        }
    }
}

impl MixerStripState {
    fn sanitise(&mut self) {
        if !self.volume.is_finite() {
            self.volume = 100.0;
        }
        self.volume = self.volume.clamp(0.0, 200.0);
        if !self.pan.is_finite() {
            self.pan = 0.0;
        }
        self.pan = self.pan.clamp(-1.0, 1.0);
        self.sends.resize(crate::audio::MIXER_SENDS, 0.0);
        for value in &mut self.sends {
            if !value.is_finite() {
                *value = 0.0;
            }
            *value = value.clamp(0.0, 200.0);
        }
    }
}

/// EQ and compressor of one strip, as saved in `settings.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MixerFxState {
    pub eq_on: bool,
    /// Low shelf, low-mid peak, high-mid peak, high shelf: `[freq, gain, Q]`.
    pub bands: Vec<[f32; 3]>,
    pub low_cut: bool,
    pub low_cut_freq: f32,
    pub high_cut: bool,
    pub high_cut_freq: f32,
    pub comp_on: bool,
    pub threshold_db: f32,
    pub attack_ms: f32,
    pub ratio: f32,
    pub release_ms: f32,
    /// Source strip for the compressor detector (`255` = own signal).
    pub sidechain_source: u8,
    /// Blend between the strip's own signal (0) and the sidechain (1).
    pub sidechain_mix: f32,
}

impl Default for MixerFxState {
    fn default() -> Self {
        Self::from_mixer(crate::audio::MixerFx::default())
    }
}

impl MixerFxState {
    /// Captures the audio-side settings of one strip.
    pub fn from_mixer(fx: crate::audio::MixerFx) -> Self {
        Self {
            eq_on: fx.eq_on,
            bands: fx
                .bands
                .iter()
                .map(|band| [band.freq, band.gain_db, band.q])
                .collect(),
            low_cut: fx.low_cut,
            low_cut_freq: fx.low_cut_freq,
            high_cut: fx.high_cut,
            high_cut_freq: fx.high_cut_freq,
            comp_on: fx.comp_on,
            threshold_db: fx.threshold_db,
            attack_ms: fx.attack_ms,
            ratio: fx.ratio,
            release_ms: fx.release_ms,
            sidechain_source: fx.sidechain_source,
            sidechain_mix: fx.sidechain_mix,
        }
    }

    /// Converts the saved values back into the mixer's format.
    pub fn to_mixer(&self) -> crate::audio::MixerFx {
        let defaults = crate::audio::MixerFx::default();
        let band = |index: usize| {
            self.bands
                .get(index)
                .map(|value| crate::audio::MixerEqBand {
                    freq: value[0],
                    gain_db: value[1],
                    q: value[2],
                })
                .unwrap_or(defaults.bands[index])
        };
        crate::audio::MixerFx {
            eq_on: self.eq_on,
            bands: [band(0), band(1), band(2), band(3)],
            low_cut: self.low_cut,
            low_cut_freq: self.low_cut_freq,
            high_cut: self.high_cut,
            high_cut_freq: self.high_cut_freq,
            comp_on: self.comp_on,
            threshold_db: self.threshold_db,
            attack_ms: self.attack_ms,
            ratio: self.ratio,
            release_ms: self.release_ms,
            sidechain_source: self.sidechain_source,
            sidechain_mix: self.sidechain_mix,
        }
    }

    fn sanitise(&mut self) {
        let defaults = MixerFxState::default();
        while self.bands.len() < 4 {
            let index = self.bands.len().min(3);
            self.bands.push(defaults.bands[index]);
        }
        self.bands.truncate(4);
        for (index, band) in self.bands.iter_mut().enumerate() {
            let fallback = defaults.bands[index];
            if !band[0].is_finite() {
                band[0] = fallback[0];
            }
            if !band[1].is_finite() {
                band[1] = fallback[1];
            }
            if !band[2].is_finite() {
                band[2] = fallback[2];
            }
            band[0] = band[0].clamp(20.0, 20_000.0);
            band[1] = band[1].clamp(-30.0, 30.0);
            band[2] = band[2].clamp(0.1, 20.0);
        }
        for (value, fallback) in [
            (&mut self.low_cut_freq, 80.0),
            (&mut self.high_cut_freq, 12_000.0),
            (&mut self.threshold_db, -20.0),
            (&mut self.attack_ms, 5.0),
            (&mut self.ratio, 4.0),
            (&mut self.release_ms, 200.0),
        ] {
            if !value.is_finite() {
                *value = fallback;
            }
        }
        self.low_cut_freq = self.low_cut_freq.clamp(20.0, 20_000.0);
        self.high_cut_freq = self.high_cut_freq.clamp(20.0, 20_000.0);
        self.threshold_db = self.threshold_db.clamp(-60.0, 0.0);
        self.attack_ms = self.attack_ms.clamp(0.1, 200.0);
        self.ratio = self.ratio.clamp(1.0, 20.0);
        self.release_ms = self.release_ms.clamp(5.0, 2000.0);
        if self.sidechain_source as usize >= crate::audio::MIXER_CHANNELS {
            self.sidechain_source = u8::MAX;
        }
        if !self.sidechain_mix.is_finite() {
            self.sidechain_mix = 1.0;
        }
        self.sidechain_mix = self.sidechain_mix.clamp(0.0, 1.0);
    }
}

/// Delay and reverb of one effect send, as saved in `settings.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MixerSendFxState {
    pub delay_on: bool,
    pub delay_time_ms: f32,
    pub delay_feedback: f32,
    pub delay_damp: f32,
    pub delay_mix: f32,
    pub reverb_on: bool,
    pub reverb_pre_delay_ms: f32,
    pub reverb_time_s: f32,
    pub reverb_room: f32,
    pub reverb_mix: f32,
}

impl Default for MixerSendFxState {
    fn default() -> Self {
        Self::from_mixer(crate::audio::MixerSendFx::default())
    }
}

impl MixerSendFxState {
    /// Captures the audio-side settings of one send return.
    pub fn from_mixer(fx: crate::audio::MixerSendFx) -> Self {
        Self {
            delay_on: fx.delay_on,
            delay_time_ms: fx.delay_time_ms,
            delay_feedback: fx.delay_feedback,
            delay_damp: fx.delay_damp,
            delay_mix: fx.delay_mix,
            reverb_on: fx.reverb_on,
            reverb_pre_delay_ms: fx.reverb_pre_delay_ms,
            reverb_time_s: fx.reverb_time_s,
            reverb_room: fx.reverb_room,
            reverb_mix: fx.reverb_mix,
        }
    }

    /// Converts the saved values back into the mixer's format.
    pub fn to_mixer(&self) -> crate::audio::MixerSendFx {
        crate::audio::MixerSendFx {
            delay_on: self.delay_on,
            delay_time_ms: self.delay_time_ms,
            delay_feedback: self.delay_feedback,
            delay_damp: self.delay_damp,
            delay_mix: self.delay_mix,
            reverb_on: self.reverb_on,
            reverb_pre_delay_ms: self.reverb_pre_delay_ms,
            reverb_time_s: self.reverb_time_s,
            reverb_room: self.reverb_room,
            reverb_mix: self.reverb_mix,
        }
    }

    fn sanitise(&mut self) {
        let defaults = MixerSendFxState::default();
        for (value, fallback) in [
            (&mut self.delay_time_ms, defaults.delay_time_ms),
            (&mut self.delay_feedback, defaults.delay_feedback),
            (&mut self.delay_damp, defaults.delay_damp),
            (&mut self.delay_mix, defaults.delay_mix),
            (&mut self.reverb_pre_delay_ms, defaults.reverb_pre_delay_ms),
            (&mut self.reverb_time_s, defaults.reverb_time_s),
            (&mut self.reverb_room, defaults.reverb_room),
            (&mut self.reverb_mix, defaults.reverb_mix),
        ] {
            if !value.is_finite() {
                *value = fallback;
            }
        }
        self.delay_time_ms = self.delay_time_ms.clamp(1.0, 1000.0);
        self.delay_feedback = self.delay_feedback.clamp(0.0, 95.0);
        self.delay_damp = self.delay_damp.clamp(0.0, 100.0);
        self.delay_mix = self.delay_mix.clamp(0.0, 100.0);
        self.reverb_pre_delay_ms = self.reverb_pre_delay_ms.clamp(0.0, 200.0);
        self.reverb_time_s = self.reverb_time_s.clamp(0.2, 10.0);
        self.reverb_room = self.reverb_room.clamp(0.0, 100.0);
        self.reverb_mix = self.reverb_mix.clamp(0.0, 100.0);
    }
}

/// One insert slot, as saved in `settings.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct MixerPluginState {
    /// Absolute path to the plug-in DLL or VST3 module.
    pub path: String,
    /// `vst2` or `vst3`; lets a moved plug-in be matched without the path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    /// File name of the plug-in (without the folder).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_name: Option<String>,
    /// Display name reported by the plug-in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Plug-in vendor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vendor: Option<String>,
    /// VST3 audio class inside the module (shell sub-plug-in), when chosen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class_id: Option<String>,
    /// VST3 audio processor class id (the normal identity for every VST3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uid: Option<String>,
    /// VST2 `AEffect::uniqueID`; stable when a DLL is moved or re-bitted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unique_id: Option<u32>,
    /// DLL architecture (32 or 64) for VST2.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bits: Option<u8>,
    /// Opaque plug-in state, base64 encoded (VST2 chunk / VST3 state).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    /// Parameter values captured from the plug-in; empty when unknown.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parameters: Vec<f32>,
}

/// Largest state blob accepted from or written to a config (before base64).
pub const MAX_PLUGIN_STATE_BYTES: usize = 32 * 1024 * 1024;

impl MixerPluginState {
    /// Upper-case and validate a VST3 class id. A malformed id falls back to
    /// the module's default class instead of failing every load.
    fn sanitise_class_id(id: &mut Option<String>) {
        let Some(value) = id.take() else {
            return;
        };
        let value = value.trim().to_ascii_uppercase();
        if value.len() == 32 && value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            *id = Some(value);
        }
    }

    fn sanitise_identity(&mut self) {
        let trim = |value: &mut Option<String>| {
            if let Some(text) = value {
                let trimmed = text.trim().to_owned();
                *value = (!trimmed.is_empty()).then_some(trimmed);
            }
        };
        trim(&mut self.format);
        trim(&mut self.file_name);
        trim(&mut self.name);
        trim(&mut self.vendor);
        Self::sanitise_class_id(&mut self.class_id);
        Self::sanitise_class_id(&mut self.uid);
        if let Some(format) = &mut self.format {
            *format = format.to_ascii_lowercase();
            if *format != "vst2" && *format != "vst3" {
                self.format = None;
            }
        }
        if self.bits.is_some_and(|bits| bits != 32 && bits != 64) {
            self.bits = None;
        }
        if self.unique_id == Some(0) {
            self.unique_id = None;
        }
        if let Some(state) = &self.state {
            // A huge or malformed blob is dropped instead of bloating every
            // save or failing the whole config.
            let bytes = base64::engine::general_purpose::STANDARD.decode(state).ok();
            if bytes.is_none_or(|bytes| bytes.is_empty() || bytes.len() > MAX_PLUGIN_STATE_BYTES) {
                self.state = None;
            }
        }
    }

    /// Decoded plug-in state, or `None` when the field is absent/invalid.
    pub fn state_bytes(&self) -> Option<Vec<u8>> {
        let encoded = self.state.as_ref()?;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .ok()?;
        (!bytes.is_empty() && bytes.len() <= MAX_PLUGIN_STATE_BYTES).then_some(bytes)
    }

    /// Stores a state blob as base64; oversized blobs are dropped.
    pub fn set_state_bytes(&mut self, data: Option<&[u8]>) {
        match data {
            Some(bytes) if !bytes.is_empty() && bytes.len() <= MAX_PLUGIN_STATE_BYTES => {
                self.state = Some(base64::engine::general_purpose::STANDARD.encode(bytes));
            }
            _ => self.state = None,
        }
    }
}

/// Version written to a saved mixer-settings file.
pub const MIXER_PRESET_VERSION: u32 = 5;

/// A complete mixer setup that can be saved to and loaded from its own JSON
/// file. It mirrors every adjustable control of the mixer window, including
/// the plug-in chains, so importing it restores the same sound.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MixerPreset {
    pub version: u32,
    /// Master fader (0..100, 100 = unity). The player maps this to its volume.
    pub master: f32,
    /// Melody channel is audible (`true`) or muted (`false`).
    pub melody: bool,
    /// Bit mask of soloed channel strips.
    pub solo_strips: u64,
    pub solo_drums: bool,
    /// Soloed Insert bus, if any.
    pub solo_bus: Option<u8>,
    /// Soloed effect send, if any.
    pub solo_send: Option<u8>,
    pub bus_names: Vec<String>,
    pub routes: Vec<u8>,
    pub bus_routes: Vec<u8>,
    pub bus_volume: Vec<f32>,
    pub send_names: Vec<String>,
    pub send_volume: Vec<f32>,
    pub strips: Vec<MixerStripState>,
    pub buses: Vec<MixerStripState>,
    pub send_mutes: Vec<bool>,
    pub send_pans: Vec<f32>,
    pub fx: Vec<MixerFxState>,
    pub send_fx: Vec<MixerSendFxState>,
    pub plugins: Vec<Vec<MixerPluginState>>,
    pub vsti: Vec<MixerPluginState>,
    pub vsti_names: Vec<String>,
    pub plugin_bypass: Vec<bool>,
    pub lock_bass: bool,
    pub lock_bass_program: u32,
    pub lock_drum_kit: bool,
    pub lock_drum_program: u32,
    pub lock_kick: bool,
    pub lock_kick_note: u32,
    pub lock_snare: bool,
    pub lock_snare_note: u32,
}

impl Default for MixerPreset {
    fn default() -> Self {
        Self {
            version: MIXER_PRESET_VERSION,
            master: 100.0,
            melody: true,
            solo_strips: 0,
            solo_drums: false,
            solo_bus: None,
            solo_send: None,
            bus_names: crate::audio::MIXER_DEFAULT_BUS_NAMES
                .iter()
                .map(|name| (*name).to_owned())
                .collect(),
            routes: vec![0; crate::audio::MIXER_CHANNELS],
            bus_routes: vec![0; crate::audio::MIXER_BUSES],
            bus_volume: vec![100.0; crate::audio::MIXER_BUSES],
            send_names: crate::audio::MIXER_DEFAULT_SEND_NAMES
                .iter()
                .map(|name| (*name).to_owned())
                .collect(),
            send_volume: vec![100.0; crate::audio::MIXER_SENDS],
            strips: vec![MixerStripState::default(); crate::audio::MIXER_CHANNELS],
            buses: vec![MixerStripState::default(); crate::audio::MIXER_BUSES],
            send_mutes: vec![false; crate::audio::MIXER_SENDS],
            send_pans: vec![0.0; crate::audio::MIXER_SENDS],
            fx: vec![MixerFxState::default(); crate::audio::MIXER_FX_TARGETS],
            send_fx: vec![MixerSendFxState::default(); crate::audio::MIXER_SENDS],
            plugins: vec![Vec::new(); crate::audio::MIXER_FX_TARGETS],
            vsti: vec![MixerPluginState::default(); crate::audio::MIXER_VSTI],
            vsti_names: vec![String::new(); crate::audio::MIXER_VSTI],
            plugin_bypass: vec![false; crate::audio::MIXER_FX_TARGETS],
            lock_bass: false,
            lock_bass_program: 34,
            lock_drum_kit: false,
            lock_drum_program: 1,
            lock_kick: false,
            lock_kick_note: 36,
            lock_snare: false,
            lock_snare_note: 38,
        }
    }
}

impl MixerPreset {
    /// Reads a saved mixer file, rejects files from a newer version and
    /// clamps every value before it can reach the audio engine.
    pub fn load(path: &Path) -> Result<Self> {
        let text =
            std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        let text = text.trim_start_matches('\u{feff}');
        let value: serde_json::Value =
            serde_json::from_str(text).with_context(|| format!("parsing {}", path.display()))?;
        let Some(object) = value.as_object() else {
            anyhow::bail!("{} is not a mixer settings file", path.display());
        };
        // A normal settings.json has no mixer fields. Rejecting it here keeps
        // a wrong pick from silently resetting the whole mixer.
        if !object.contains_key("strips") && !object.contains_key("master") {
            anyhow::bail!("{} is not a mixer settings file", path.display());
        }
        let mut preset: Self =
            serde_json::from_value(value).with_context(|| format!("parsing {}", path.display()))?;
        if preset.version > MIXER_PRESET_VERSION {
            anyhow::bail!(
                "{} was saved by a newer DontreeCrab (version {}, this build reads {})",
                path.display(),
                preset.version,
                MIXER_PRESET_VERSION
            );
        }
        preset.sanitise();
        Ok(preset)
    }

    /// Writes the preset as pretty JSON.
    pub fn save(&self, path: &Path) -> Result<()> {
        let text = serde_json::to_string_pretty(self)?;
        if let Some(parent) = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("creating {}", parent.display()))?;
        }
        std::fs::write(path, text).with_context(|| format!("writing {}", path.display()))?;
        Ok(())
    }

    /// Clamps, resizes and repairs every mixer field.
    pub fn sanitise(&mut self) {
        let old_version = self.version;
        self.version = MIXER_PRESET_VERSION;
        if !self.master.is_finite() {
            self.master = 100.0;
        }
        self.master = self.master.clamp(0.0, 100.0);
        let strip_count = crate::audio::MIXER_CHANNELS;
        let solo_mask = if strip_count >= u64::BITS as usize {
            u64::MAX
        } else {
            (1u64 << strip_count) - 1
        };
        self.solo_strips &= solo_mask;
        self.solo_bus = self
            .solo_bus
            .filter(|bus| (*bus as usize) < crate::audio::MIXER_BUSES);
        self.solo_send = self
            .solo_send
            .filter(|send| (*send as usize) < crate::audio::MIXER_SENDS);

        self.bus_names
            .resize(crate::audio::MIXER_BUSES, String::new());
        for (index, name) in self.bus_names.iter_mut().enumerate() {
            *name = name.trim().chars().take(24).collect();
            if name.is_empty() {
                *name = crate::audio::MIXER_DEFAULT_BUS_NAMES[index].to_owned();
            }
        }
        self.routes.resize(crate::audio::MIXER_CHANNELS, 0);
        for route in &mut self.routes {
            *route = (*route).min(crate::audio::MIXER_BUSES as u8);
        }
        self.bus_routes.resize(crate::audio::MIXER_BUSES, 0);
        let mut bus_routes = [0u8; crate::audio::MIXER_BUSES];
        for (slot, route) in bus_routes.iter_mut().zip(self.bus_routes.iter()) {
            *slot = (*route).min(crate::audio::MIXER_BUSES as u8);
        }
        crate::audio::sanitize_bus_routes(&mut bus_routes);
        self.bus_routes = bus_routes.to_vec();
        self.bus_volume.resize(crate::audio::MIXER_BUSES, 100.0);
        for value in &mut self.bus_volume {
            if !value.is_finite() {
                *value = 100.0;
            }
            *value = value.clamp(0.0, 200.0);
        }

        self.send_names
            .resize(crate::audio::MIXER_SENDS, String::new());
        for (index, name) in self.send_names.iter_mut().enumerate() {
            *name = name.trim().chars().take(24).collect();
            if name.is_empty() {
                *name = crate::audio::MIXER_DEFAULT_SEND_NAMES[index].to_owned();
            }
        }
        self.send_volume.resize(crate::audio::MIXER_SENDS, 100.0);
        for value in &mut self.send_volume {
            if !value.is_finite() {
                *value = 100.0;
            }
            *value = value.clamp(0.0, 200.0);
        }

        self.strips
            .resize(crate::audio::MIXER_CHANNELS, MixerStripState::default());
        for strip in &mut self.strips {
            strip.sanitise();
        }
        self.buses
            .resize(crate::audio::MIXER_BUSES, MixerStripState::default());
        for bus in &mut self.buses {
            bus.sanitise();
        }
        self.send_mutes.resize(crate::audio::MIXER_SENDS, false);
        self.send_pans.resize(crate::audio::MIXER_SENDS, 0.0);
        for pan in &mut self.send_pans {
            if !pan.is_finite() {
                *pan = 0.0;
            }
            *pan = pan.clamp(-1.0, 1.0);
        }

        // Version 1 presets predate the SFX strip. Its effect slot belongs
        // before the buses, not at the end after the master.
        fn add_vsti_slots<T: Default + Clone>(slots: &mut Vec<T>, base: usize, target: usize) {
            if slots.len() + crate::audio::MIXER_VSTI == target {
                for _ in 0..crate::audio::MIXER_VSTI {
                    slots.insert(base, T::default());
                }
            }
            slots.resize(target, T::default());
        }
        const OLD_BUSES: usize = 8;
        // Channel count before the three GTMID guitar strips were appended.
        const BASE_CHANNELS: usize =
            crate::audio::MIXER_CHANNELS - crate::audio::MIXER_GTMID_LAYERS;
        if old_version < 4 {
            const PRE_SFX_FX: usize =
                crate::audio::MIXER_STRIPS + 3 + OLD_BUSES + crate::audio::MIXER_SENDS + 1;
            const OLD_FX_TARGETS: usize = BASE_CHANNELS + OLD_BUSES + crate::audio::MIXER_SENDS + 1;
            if old_version < 2 {
                if self.fx.len() == PRE_SFX_FX {
                    self.fx
                        .insert(crate::audio::MIXER_SFX, MixerFxState::default());
                }
                if self.plugins.len() == PRE_SFX_FX {
                    self.plugins.insert(crate::audio::MIXER_SFX, Vec::new());
                }
                if self.plugin_bypass.len() == PRE_SFX_FX {
                    self.plugin_bypass.insert(crate::audio::MIXER_SFX, false);
                }
            }
            add_vsti_slots(
                &mut self.strips,
                crate::audio::MIXER_VSTI_BASE,
                crate::audio::MIXER_CHANNELS,
            );
            add_vsti_slots(
                &mut self.routes,
                crate::audio::MIXER_VSTI_BASE,
                crate::audio::MIXER_CHANNELS,
            );
            add_vsti_slots(&mut self.fx, crate::audio::MIXER_VSTI_BASE, OLD_FX_TARGETS);
            add_vsti_slots(
                &mut self.plugins,
                crate::audio::MIXER_VSTI_BASE,
                OLD_FX_TARGETS,
            );
            add_vsti_slots(
                &mut self.plugin_bypass,
                crate::audio::MIXER_VSTI_BASE,
                OLD_FX_TARGETS,
            );
            let bus_slot = BASE_CHANNELS + OLD_BUSES;
            for _ in OLD_BUSES..crate::audio::MIXER_BUSES {
                self.fx.insert(bus_slot, MixerFxState::default());
                self.plugins.insert(bus_slot, Vec::new());
                self.plugin_bypass.insert(bus_slot, false);
            }
        }
        if old_version < 5 {
            // The GTMID guitar strips were appended after the VSTi strips, so
            // the bus/send/master FX targets shift by three slots.
            let old_fx_targets =
                BASE_CHANNELS + crate::audio::MIXER_BUSES + crate::audio::MIXER_SENDS + 1;
            if self.fx.len() == old_fx_targets {
                for _ in 0..crate::audio::MIXER_GTMID_LAYERS {
                    self.fx.insert(BASE_CHANNELS, MixerFxState::default());
                    self.plugins.insert(BASE_CHANNELS, Vec::new());
                    self.plugin_bypass.insert(BASE_CHANNELS, false);
                }
            }
        }
        self.fx
            .resize(crate::audio::MIXER_FX_TARGETS, MixerFxState::default());
        self.plugins
            .resize(crate::audio::MIXER_FX_TARGETS, Vec::new());
        self.plugin_bypass
            .resize(crate::audio::MIXER_FX_TARGETS, false);
        for fx in &mut self.fx {
            fx.sanitise();
        }
        self.send_fx
            .resize(crate::audio::MIXER_SENDS, MixerSendFxState::default());
        for fx in &mut self.send_fx {
            fx.sanitise();
        }

        for chain in &mut self.plugins {
            chain.retain(|plugin| !plugin.path.trim().is_empty());
            chain.truncate(crate::audio::MIXER_PLUGIN_SLOTS);
            for plugin in chain {
                plugin.path = plugin.path.trim().to_owned();
                plugin.sanitise_identity();
                plugin
                    .parameters
                    .truncate(crate::audio::MIXER_VST_MAX_PARAMETERS);
                for value in &mut plugin.parameters {
                    if !value.is_finite() {
                        *value = 0.0;
                    }
                }
            }
        }
        self.vsti
            .resize(crate::audio::MIXER_VSTI, MixerPluginState::default());
        for plugin in &mut self.vsti {
            if plugin.path.trim().is_empty() {
                *plugin = MixerPluginState::default();
                continue;
            }
            plugin.path = plugin.path.trim().to_owned();
            plugin.sanitise_identity();
            plugin
                .parameters
                .truncate(crate::audio::MIXER_VST_MAX_PARAMETERS);
            for value in &mut plugin.parameters {
                if !value.is_finite() {
                    *value = 0.0;
                }
            }
        }
        self.vsti_names
            .resize(crate::audio::MIXER_VSTI, String::new());
        for name in &mut self.vsti_names {
            *name = name.trim().chars().take(24).collect();
        }

        self.lock_bass_program = self.lock_bass_program.clamp(1, 128);
        self.lock_drum_program = self.lock_drum_program.clamp(1, 128);
        self.lock_kick_note = self.lock_kick_note.min(127);
        self.lock_snare_note = self.lock_snare_note.min(127);
    }
}

/// Playback overrides saved for a single song, keyed by its absolute path.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SongOverride {
    /// `Some(true)` = ordinary stereo, `Some(false)` = dual mono,
    /// `None` = use the file's own layout.
    #[serde(default)]
    pub stereo: Option<bool>,
    /// Karaoke vocal side for dual mono (`true` = right).
    #[serde(default)]
    pub vocal_right: Option<bool>,
    /// Lyric timeline shift for this song, in milliseconds.
    #[serde(default)]
    pub lyric_offset_ms: Option<i32>,
}

/// User preferences, stored as JSON in the platform config directory
/// (`%APPDATA%\DontreeCrab\DontreeCrab\config\settings.json` on Windows).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub volume: f32,
    pub transpose: i32,
    /// UI language code, or `auto` to follow the operating system.
    pub language: String,
    /// UI scale: 0 = automatic (fit the 1366x768 design canvas), otherwise
    /// 0.5-2.0. Ctrl+plus / Ctrl+minus set an explicit value.
    pub ui_zoom: f32,
    /// Shifts the karaoke lyric timeline of decoded (MP3) songs, in
    /// milliseconds. Positive shows the lyrics later.
    pub mp3_lyric_offset_ms: i32,
    /// Per-song playback overrides, keyed by `song_override_key(path)`.
    #[serde(default)]
    pub song_overrides: std::collections::BTreeMap<String, SongOverride>,
    /// Recently played files, newest first.
    #[serde(default)]
    pub recent_songs: Vec<PathBuf>,
    pub soundfont: Option<PathBuf>,
    /// Multi SoundFont preset family chosen in the mixer / context menu.
    pub multi_soundfont_preset: MultiSoundfontPreset,
    /// Per-family SoundFont pools and group mappings (11 entries in
    /// `MultiSoundfontPreset::ALL` order).
    pub multi_soundfont: Vec<MultiSoundfontPresetSettings>,
    /// Hardware output routing for the mixer channels, buses and sends.
    pub output_routing: OutputRouting,
    /// Loop the playlist when the last song finishes.
    pub repeat: bool,
    /// Show the playlist panel.
    pub show_playlist: bool,
    /// Keep the in-window MIDI Controller panel open across restarts.
    pub controller_open: bool,
    /// Show the virtual piano row in the MIDI Controller panel.
    pub controller_virtual_piano: bool,
    /// Mute the karaoke melody track (MIDI channel 9, index 8).
    pub melo_muted: bool,
    /// Show the five-box chord display over the lyrics.
    pub chord_display: bool,
    /// Top-left of the chord panel as a fraction of the central area.
    pub chord_panel_pos: Option<[f32; 2]>,
    /// Scale factor for the karaoke lyric font (1.0 = default).
    pub font_scale: f32,
    /// Outline thickness multiplier for the lyrics (1.0 = 100%).
    pub lyric_edge_size: f32,
    /// Gap between the two lyric lines (1.0 = 100%).
    pub lyric_distance: f32,
    pub text_visibility: TextVisibility,
    pub cursor_visibility: CursorVisibility,
    pub lyric_font_style: FontStyle,
    /// External font file used when `lyric_font_style` is `Custom`.
    pub lyric_font: Option<PathBuf>,
    /// Dimming of the upcoming lyric line in percent (0 = fully bright,
    /// 50 = dimmest allowed).
    pub lyric_depth: f32,
    /// `#RRGGBB` colour behind the karaoke lyrics.
    pub background_color: String,
    /// Colour fill or an external image behind the lyrics.
    pub background_style: BackgroundStyle,
    /// External image drawn behind the lyrics when `background_style` is
    /// `Image`; it is scaled to the window.
    pub background_image: Option<PathBuf>,
    /// Seconds the action readouts (VOL/KEY/BPM/UI/FONT) stay visible.
    /// 0 hides them immediately.
    pub indicator_seconds: u32,
    /// Seconds the playlist stays visible after arrow-key browsing.
    /// 0 hides it immediately.
    pub playlist_seconds: u32,
    /// Show the song title and artist in the top bar.
    pub show_song_info: bool,
    /// Show the bar/beat indicator in the top bar.
    pub show_bar_beat: bool,
    /// Show the 24-hour clock in the top bar.
    pub show_clock: bool,
    /// Remove a song from the playlist after it finishes.
    pub delete_played_songs: bool,
    /// Start the first newly added song immediately.
    pub play_immediately: bool,
    /// Advance to the next playlist entry when a song finishes.
    pub auto_play: bool,
    /// Seconds to wait after a song before starting the next one (0–10).
    pub music_interval_seconds: u32,
    /// Hide the mouse cursor while it is over the lyric display.
    pub hide_cursor: bool,
    /// Hide the transport bar until the pointer reaches the bottom edge.
    pub hide_transport: bool,
    /// Ask for confirmation before closing the player.
    pub confirm_exit: bool,
    /// Show the usage notice before the first-time setup.
    #[serde(default = "default_true")]
    pub show_startup_notice: bool,
    /// Unix seconds of the last successful automatic update check.
    pub last_update_check: u64,
    /// Show the animated splash while the SoundFont loads.
    #[serde(default = "default_true")]
    pub show_splash: bool,
    /// Open the main window in fullscreen mode.
    pub fullscreen: bool,
    /// Show the separate display-only window on another monitor.
    pub dual_screen: bool,
    /// Device name of the monitor carrying the control window, if chosen.
    pub control_monitor: Option<String>,
    /// Device name of the monitor carrying the secondary display.
    pub display_monitor: Option<String>,
    /// Which screen shows the karaoke lyrics.
    pub lyrics_screen: ScreenChoice,
    /// Which screen shows the five-box chord display.
    pub chords_screen: ScreenChoice,
    /// What the secondary display shows when the lyrics/chords leave room.
    pub secondary_panel: SecondaryPanel,
    /// Folder roots scanned for each supported format.
    pub ncn_folder: Option<PathBuf>,
    pub kmid_folder: Option<PathBuf>,
    pub kar_folder: Option<PathBuf>,
    /// Folder root for `.mkc` files.
    pub mkc_folder: Option<PathBuf>,
    /// Folder root for CarbonKaraoke Bundle (`.cbk`) files.
    pub cbk_folder: Option<PathBuf>,
    /// Folder root for Midi Karaoke OGG (`.mkg`) files.
    pub mkg_folder: Option<PathBuf>,
    /// Folder root for Guitar Track MIDI (`.gtmid`) files.
    pub gtmid_folder: Option<PathBuf>,
    /// Folder root for karaoke `.mp3` files.
    pub mp3_folder: Option<PathBuf>,
    /// `#RRGGBB` colours for the unsung lyrics and the karaoke cursor.
    pub lyric_text_color: String,
    pub lyric_edge_color: String,
    pub cursor_text_color: String,
    pub cursor_edge_color: String,
    /// Enable MIDI reverb/chorus sends.
    pub midi_effects: bool,
    /// Normalise every preset and drum key so peaks stay near -3 dBFS.
    pub auto_balance: bool,
    /// Keep the mix in 32-bit float (off = quantise the output to 16-bit).
    pub float32_processing: bool,
    /// Output device name; `None` = the system default.
    pub audio_device: Option<String>,
    /// Requested sample rate; 0 = prefer 44.1 kHz or the device default.
    pub audio_sample_rate: u32,
    /// Requested output buffer in frames; 0 = driver default.
    pub audio_buffer_frames: u32,
    /// Requested output buffer in milliseconds; takes priority over
    /// `audio_buffer_frames` when non-zero. The player converts it to frames
    /// at the rate the device actually opened.
    pub audio_buffer_ms: u32,
    /// Release the audio device when it has been idle in the background.
    pub release_audio_device: bool,
    /// Maximum simultaneous voices (8–256). Large SoundFonts need more.
    pub max_polyphony: u32,
    /// Effect-send multipliers: 1.0 keeps the values written in the MIDI file.
    pub rev_inst: f32,
    pub cho_inst: f32,
    pub rev_drum: f32,
    pub cho_drum: f32,
    /// Seconds the song search popup stays visible after the last key press.
    pub popup_seconds: u32,
    /// Send the selected MIDI reset SysEx when a song starts.
    pub midi_sysex: bool,
    /// How a key change affects the notes that are already sounding.
    pub transpose_mode: TransposeMode,
    /// MIDI reset command used before a song and by the Reset MIDI button.
    pub midi_reset: MidiReset,
    /// External MIDI output port name; empty means the built-in SoundFont.
    pub midi_out_port: String,
    /// Per-channel MIDI output override (16 entries). An empty string follows
    /// the default port above.
    pub split_ports: Vec<String>,
    /// Per-instrument-group MIDI output override (20 entries).
    pub group_ports: Vec<String>,
    /// Per-program MIDI output override (128 entries, empty = follow the
    /// instrument group).
    pub group_program_ports: Vec<String>,
    /// Per-group volume switches (20 entries).
    pub group_volume_on: Vec<bool>,
    /// Per-group MIDI volume (0-127, 100 = unchanged).
    pub group_volume: Vec<u32>,
    /// Per-group velocity switches (20 entries).
    pub group_velocity_on: Vec<bool>,
    /// Per-group minimum note velocity (0-127).
    pub group_velocity_min: Vec<u32>,
    /// Per-group maximum note velocity (0-127).
    pub group_velocity_max: Vec<u32>,
    /// Per-drum-group MIDI output override (9 entries).
    pub drum_ports: Vec<String>,
    /// Per-drum-note MIDI output override (128 entries, empty = follow the
    /// drum group).
    pub drum_note_ports: Vec<String>,
    /// Per-drum-group MIDI volume (0-127, 100 = unchanged).
    pub drum_volume: Vec<u32>,
    /// Per-drum-group minimum note velocity (0-127).
    pub drum_velocity_min: Vec<u32>,
    /// Per-drum-group maximum note velocity (0-127).
    pub drum_velocity_max: Vec<u32>,
    /// Per-drum-group volume switches (9 entries).
    pub drum_volume_on: Vec<bool>,
    /// Per-drum-group velocity switches (9 entries).
    pub drum_velocity_on: Vec<bool>,
    /// Per-drum-note tuning in semitones (128 entries, -12..+12).
    pub drum_tuning: Vec<f32>,
    /// Names of the eight Insert bus groups.
    pub mixer_bus_names: Vec<String>,
    /// Insert routing for each mixer strip (0 = Master, 1..=8 = bus).
    pub mixer_routes: Vec<u8>,
    /// Where each Insert bus goes (0 = Master, 1..=8 = another bus).
    pub mixer_bus_routes: Vec<u8>,
    /// Volume fader value for each Insert bus (0..200, 100 = unity).
    pub mixer_bus_volume: Vec<f32>,
    /// Names of the four effect sends.
    pub mixer_send_names: Vec<String>,
    /// Volume fader value for each effect send (0..200, 100 = unity).
    pub mixer_send_volume: Vec<f32>,
    /// Fader, mute, pan and send levels of the channel strips.
    pub mixer_strips: Vec<MixerStripState>,
    /// Internal layout version for the utility channel strips. Old files do
    /// not have this field (0) and are migrated from the MP3-then-MKG order to
    /// the current MKG-then-MP3 order.
    #[serde(default)]
    pub mixer_order_version: u32,
    /// Fader, mute, pan and send levels of the eight Insert buses.
    pub mixer_buses: Vec<MixerStripState>,
    /// Mutes of the four effect-send returns.
    pub mixer_send_mutes: Vec<bool>,
    /// Pan of the four effect-send returns (-1..1).
    pub mixer_send_pans: Vec<f32>,
    /// EQ/compressor of every strip, bus, send return and the master
    /// (`MIXER_FX_TARGETS` entries).
    pub mixer_fx: Vec<MixerFxState>,
    /// Delay/reverb of the four effect-send returns.
    pub mixer_send_fx: Vec<MixerSendFxState>,
    /// VST2 chains of every strip, bus, send return and the master
    /// (`MIXER_FX_TARGETS` entries).
    pub mixer_plugins: Vec<Vec<MixerPluginState>>,
    /// Instrument loaded in each VSTi strip (`MIXER_VSTI` entries; an empty
    /// path means the slot is empty).
    pub mixer_vsti: Vec<MixerPluginState>,
    /// Custom names for the VSTi strips (empty = use the plug-in name).
    pub mixer_vsti_names: Vec<String>,
    /// Bypass switch of every plug-in chain (`MIXER_FX_TARGETS` entries).
    pub mixer_plugin_bypass: Vec<bool>,
    /// Show all instrument/drum strips, or only the ones the song uses.
    pub mixer_strip_display: MixerStripDisplay,
    /// Per-song mixer automation, keyed by absolute song path.
    pub mixer_automation: HashMap<String, crate::audio::MixerAutomation>,
    /// Force every bass program to `lock_bass_program`.
    pub lock_bass: bool,
    /// General MIDI program (1-based, 34 = Electric Bass finger).
    pub lock_bass_program: u32,
    /// Force the drum channel to one GM2 kit.
    pub lock_drum_kit: bool,
    /// GM2 drum kit number (1-based).
    pub lock_drum_program: u32,
    /// Force kick notes to `lock_kick_note`.
    pub lock_kick: bool,
    pub lock_kick_note: u32,
    /// Force snare notes to `lock_snare_note`.
    pub lock_snare: bool,
    pub lock_snare_note: u32,
    /// Click track: first beat and the other beats use these GM notes.
    pub metronome: bool,
    pub metronome_hihat: bool,
    pub metronome_first: u32,
    pub metronome_other: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            volume: 0.7,
            transpose: 0,
            language: "auto".to_owned(),
            ui_zoom: 0.0,
            mp3_lyric_offset_ms: 0,
            song_overrides: std::collections::BTreeMap::new(),
            recent_songs: Vec::new(),
            soundfont: None,
            multi_soundfont_preset: MultiSoundfontPreset::default(),
            multi_soundfont: vec![MultiSoundfontPresetSettings::default(); 11],
            output_routing: OutputRouting::default(),
            repeat: true,
            show_playlist: true,
            controller_open: false,
            controller_virtual_piano: true,
            melo_muted: false,
            chord_display: false,
            chord_panel_pos: None,
            font_scale: 1.0,
            lyric_edge_size: 1.0,
            lyric_distance: 1.0,
            text_visibility: TextVisibility::Lower,
            cursor_visibility: CursorVisibility::ModernUpper,
            lyric_font_style: FontStyle::Regular,
            lyric_font: None,
            lyric_depth: 0.0,
            background_color: "#000000".to_owned(),
            background_style: BackgroundStyle::Image,
            background_image: None,
            indicator_seconds: 5,
            playlist_seconds: 10,
            show_song_info: true,
            show_bar_beat: true,
            show_clock: true,
            delete_played_songs: true,
            play_immediately: true,
            auto_play: true,
            music_interval_seconds: 0,
            hide_cursor: false,
            hide_transport: false,
            confirm_exit: true,
            show_startup_notice: true,
            last_update_check: 0,
            show_splash: true,
            fullscreen: false,
            dual_screen: false,
            control_monitor: None,
            display_monitor: None,
            lyrics_screen: ScreenChoice::Main,
            chords_screen: ScreenChoice::Main,
            secondary_panel: SecondaryPanel::Playlist,
            ncn_folder: None,
            kmid_folder: None,
            kar_folder: None,
            mkc_folder: None,
            cbk_folder: None,
            mkg_folder: None,
            gtmid_folder: None,
            mp3_folder: None,
            lyric_text_color: "#FFFFFF".to_owned(),
            lyric_edge_color: "#000000".to_owned(),
            cursor_text_color: "#0000FF".to_owned(),
            cursor_edge_color: "#FFFFFF".to_owned(),
            midi_effects: true,
            auto_balance: false,
            float32_processing: true,
            audio_device: None,
            audio_sample_rate: 0,
            audio_buffer_frames: 0,
            audio_buffer_ms: 0,
            release_audio_device: true,
            max_polyphony: 256,
            rev_inst: 0.5,
            cho_inst: 0.5,
            rev_drum: 0.5,
            cho_drum: 0.5,
            popup_seconds: 5,
            midi_sysex: false,
            transpose_mode: TransposeMode::default(),
            midi_reset: MidiReset::default(),
            midi_out_port: String::new(),
            split_ports: vec![String::new(); 16],
            group_ports: vec![String::new(); 20],
            group_program_ports: vec![String::new(); 128],
            group_volume_on: vec![false; 20],
            group_volume: vec![100; 20],
            group_velocity_on: vec![false; 20],
            group_velocity_min: vec![0; 20],
            group_velocity_max: vec![127; 20],
            drum_ports: vec![String::new(); 9],
            drum_note_ports: vec![String::new(); 128],
            drum_volume: vec![100; 9],
            drum_velocity_min: vec![0; 9],
            drum_velocity_max: vec![127; 9],
            drum_volume_on: vec![false; 9],
            drum_velocity_on: vec![false; 9],
            drum_tuning: vec![0.0; 128],
            mixer_bus_names: crate::audio::MIXER_DEFAULT_BUS_NAMES
                .iter()
                .map(|name| (*name).to_owned())
                .collect(),
            mixer_routes: vec![0; crate::audio::MIXER_CHANNELS],
            mixer_bus_routes: vec![0; crate::audio::MIXER_BUSES],
            mixer_bus_volume: vec![100.0; crate::audio::MIXER_BUSES],
            mixer_send_names: crate::audio::MIXER_DEFAULT_SEND_NAMES
                .iter()
                .map(|name| (*name).to_owned())
                .collect(),
            mixer_send_volume: vec![100.0; crate::audio::MIXER_SENDS],
            mixer_strips: vec![MixerStripState::default(); crate::audio::MIXER_CHANNELS],
            mixer_order_version: 5,
            mixer_buses: vec![MixerStripState::default(); crate::audio::MIXER_BUSES],
            mixer_send_mutes: vec![false; crate::audio::MIXER_SENDS],
            mixer_send_pans: vec![0.0; crate::audio::MIXER_SENDS],
            mixer_fx: vec![MixerFxState::default(); crate::audio::MIXER_FX_TARGETS],
            mixer_send_fx: vec![MixerSendFxState::default(); crate::audio::MIXER_SENDS],
            mixer_plugins: vec![Vec::new(); crate::audio::MIXER_FX_TARGETS],
            mixer_vsti: vec![MixerPluginState::default(); crate::audio::MIXER_VSTI],
            mixer_vsti_names: vec![String::new(); crate::audio::MIXER_VSTI],
            mixer_plugin_bypass: vec![false; crate::audio::MIXER_FX_TARGETS],
            mixer_strip_display: MixerStripDisplay::All,
            mixer_automation: HashMap::new(),
            lock_bass: false,
            lock_bass_program: 34,
            lock_drum_kit: false,
            lock_drum_program: 1,
            lock_kick: false,
            lock_kick_note: 36,
            lock_snare: false,
            lock_snare_note: 38,
            metronome: false,
            metronome_hihat: false,
            metronome_first: 75,
            metronome_other: 76,
        }
    }
}

impl Settings {
    pub fn config_path() -> Option<PathBuf> {
        Self::config_dir().map(|dir| dir.join("settings.json"))
    }

    /// Directory that holds `settings.json` and the plug-in cache.
    pub fn config_dir() -> Option<PathBuf> {
        // Development and testing hook: keep a throwaway config away from the
        // real profile. Windows known folders ignore %APPDATA%, so an explicit
        // override is the only way to isolate a test run.
        if let Some(dir) = std::env::var_os("DONTREECRAB_CONFIG_DIR") {
            return Some(PathBuf::from(dir));
        }
        ProjectDirs::from("dev", "DontreeCrab", "DontreeCrab")
            .map(|dirs| dirs.config_dir().to_path_buf())
    }

    /// The path used by the previous "KaraokePlayer" name, read once so an
    /// existing installation keeps its settings after the rename.
    fn legacy_config_path() -> Option<PathBuf> {
        if std::env::var_os("DONTREECRAB_CONFIG_DIR").is_some() {
            return None;
        }
        ProjectDirs::from("dev", "KaraokePlayer", "KaraokePlayer")
            .map(|dirs| dirs.config_dir().join("settings.json"))
    }

    /// Load the settings, falling back to defaults on any problem. A broken
    /// config must never stop the player from starting.
    pub fn load() -> Self {
        let Some(path) = Self::config_path() else {
            return Self::default();
        };
        let text = std::fs::read_to_string(&path).ok().or_else(|| {
            Self::legacy_config_path().and_then(|legacy| std::fs::read_to_string(legacy).ok())
        });
        let Some(text) = text else {
            return Self::default();
        };
        // Tolerate a UTF-8 BOM (some editors add one).
        let text = text.trim_start_matches('\u{feff}');
        let mut settings: Self = match serde_json::from_str(text) {
            Ok(settings) => settings,
            Err(_) => {
                // Keep the unreadable file for inspection instead of silently
                // overwriting it on the next save, and fall back to the copy
                // made before the last save.
                let _ = std::fs::copy(&path, path.with_extension("json.broken"));
                std::fs::read_to_string(path.with_extension("json.bak"))
                    .ok()
                    .and_then(|text| serde_json::from_str(text.trim_start_matches('\u{feff}')).ok())
                    .unwrap_or_default()
            }
        };
        // Older files stored the output buffer in milliseconds. Convert the
        // value once so the moved control keeps its setting.
        Self::migrate_legacy_buffer(&mut settings, text);
        settings.sanitise();
        settings
    }

    /// Convert the removed `sf2_buffer_ms` field to frames at 44.1 kHz. An
    /// explicit `audio_buffer_frames` (non-zero) always wins.
    fn migrate_legacy_buffer(settings: &mut Self, text: &str) {
        if settings.audio_buffer_frames != 0 {
            return;
        }
        let Ok(value) = serde_json::from_str::<serde_json::Value>(text) else {
            return;
        };
        let Some(ms) = value.get("sf2_buffer_ms").and_then(|value| value.as_u64()) else {
            return;
        };
        if ms == 0 {
            return;
        }
        settings.audio_buffer_frames = (ms.saturating_mul(44_100) / 1_000).max(32) as u32;
    }

    pub fn save(&self) -> Result<()> {
        let Some(path) = Self::config_path() else {
            return Ok(());
        };
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("creating {}", parent.display()))?;
        }
        let text = serde_json::to_string_pretty(self)?;
        write_settings_file(&path, &text)
    }

    pub fn sanitise(&mut self) {
        self.multi_soundfont
            .resize(11, MultiSoundfontPresetSettings::default());
        self.multi_soundfont.truncate(11);
        for preset in &mut self.multi_soundfont {
            preset.normalise();
        }
        self.output_routing.normalise();
        self.split_ports.resize(16, String::new());
        self.split_ports.truncate(16);
        self.group_ports.resize(20, String::new());
        self.group_ports.truncate(20);
        self.group_program_ports.resize(128, String::new());
        self.group_program_ports.truncate(128);
        self.group_volume.resize(20, 100);
        self.group_volume.truncate(20);
        self.group_volume_on.resize(20, false);
        self.group_volume_on.truncate(20);
        self.group_velocity_on.resize(20, false);
        self.group_velocity_on.truncate(20);
        self.group_velocity_min.resize(20, 0);
        self.group_velocity_min.truncate(20);
        self.group_velocity_max.resize(20, 127);
        self.group_velocity_max.truncate(20);
        for value in &mut self.group_volume {
            *value = (*value).min(127);
        }
        for (index, value) in self.group_velocity_min.iter_mut().enumerate() {
            *value = (*value).min(127);
            // Keep the window ordered even after a hand-edited settings file.
            let max = self.group_velocity_max[index];
            *value = (*value).min(max);
        }
        for value in &mut self.group_velocity_max {
            *value = (*value).min(127);
        }
        self.drum_ports.resize(9, String::new());
        self.drum_ports.truncate(9);
        self.drum_note_ports.resize(128, String::new());
        self.drum_note_ports.truncate(128);
        self.drum_volume.resize(9, 100);
        self.drum_volume.truncate(9);
        self.drum_volume_on.resize(9, false);
        self.drum_volume_on.truncate(9);
        self.drum_velocity_on.resize(9, false);
        self.drum_velocity_on.truncate(9);
        self.drum_velocity_min.resize(9, 0);
        self.drum_velocity_min.truncate(9);
        self.drum_velocity_max.resize(9, 127);
        self.drum_velocity_max.truncate(9);
        for value in &mut self.drum_volume {
            *value = (*value).min(127);
        }
        for (index, value) in self.drum_velocity_min.iter_mut().enumerate() {
            *value = (*value).min(127);
            let max = self.drum_velocity_max[index];
            *value = (*value).min(max);
        }
        for value in &mut self.drum_velocity_max {
            *value = (*value).min(127);
        }
        if !self.volume.is_finite() {
            self.volume = 0.7;
        }
        self.volume = self.volume.clamp(0.0, 1.0);
        self.transpose = self.transpose.clamp(-12, 12);
        if !self.ui_zoom.is_finite() || self.ui_zoom < 0.0 {
            self.ui_zoom = 0.0;
        }
        if self.ui_zoom > 0.0 {
            self.ui_zoom = self.ui_zoom.clamp(0.5, 2.0);
        }
        self.mp3_lyric_offset_ms = self.mp3_lyric_offset_ms.clamp(-2000, 2000);
        // Per-song overrides: clamp the delay and drop empty entries.
        self.song_overrides.retain(|_, value| {
            if let Some(delay) = value.lyric_offset_ms.as_mut() {
                *delay = (*delay).clamp(-1000, 1000);
            }
            value.stereo.is_some() || value.vocal_right.is_some() || value.lyric_offset_ms.is_some()
        });
        // Recently played: canonical paths, newest first, no duplicates.
        let mut recent = Vec::new();
        for path in self.recent_songs.drain(..) {
            if path.as_os_str().is_empty() {
                continue;
            }
            let path = std::path::absolute(&path).unwrap_or(path);
            let key = song_override_key(&path);
            if !recent
                .iter()
                .any(|known: &PathBuf| song_override_key(known) == key)
            {
                recent.push(path);
            }
            if recent.len() >= 30 {
                break;
            }
        }
        self.recent_songs = recent;
        if !self.font_scale.is_finite() {
            self.font_scale = 1.0;
        }
        self.font_scale = self.font_scale.clamp(0.4, 2.5);

        if !self.lyric_edge_size.is_finite() {
            self.lyric_edge_size = 1.0;
        }
        self.lyric_edge_size = self.lyric_edge_size.clamp(0.0, 2.0);

        if !self.lyric_distance.is_finite() {
            self.lyric_distance = 1.0;
        }
        self.lyric_distance = self.lyric_distance.clamp(0.5, 3.0);

        if !self.lyric_depth.is_finite() {
            self.lyric_depth = 0.0;
        }
        self.lyric_depth = self.lyric_depth.clamp(0.0, 50.0);

        if let Some(position) = self.chord_panel_pos {
            if position[0].is_finite() && position[1].is_finite() {
                self.chord_panel_pos =
                    Some([position[0].clamp(0.0, 1.0), position[1].clamp(0.0, 1.0)]);
            } else {
                self.chord_panel_pos = None;
            }
        }

        if self
            .lyric_font
            .as_ref()
            .is_some_and(|path| path.as_os_str().is_empty())
        {
            self.lyric_font = None;
        }
        if self.lyric_font.is_none() && self.lyric_font_style == FontStyle::Custom {
            self.lyric_font_style = FontStyle::Regular;
        }

        self.indicator_seconds = self.indicator_seconds.min(60);
        self.playlist_seconds = self.playlist_seconds.min(60);
        self.popup_seconds = self.popup_seconds.min(60);
        self.music_interval_seconds = self.music_interval_seconds.min(10);

        normalise_hex(&mut self.background_color, "#000000");
        // The picker now offers only Image and Color. Older settings used
        // "default" for the shipped artwork, which is what Image shows while
        // no external file is selected.
        if self.background_style == BackgroundStyle::Default {
            self.background_style = BackgroundStyle::Image;
        }
        normalise_hex(&mut self.lyric_text_color, "#FFFFFF");
        normalise_hex(&mut self.lyric_edge_color, "#000000");
        normalise_hex(&mut self.cursor_text_color, "#0000FF");
        normalise_hex(&mut self.cursor_edge_color, "#FFFFFF");

        for send in [
            &mut self.rev_inst,
            &mut self.cho_inst,
            &mut self.rev_drum,
            &mut self.cho_drum,
        ] {
            if !send.is_finite() {
                *send = 1.0;
            }
            *send = send.clamp(0.0, 1.0);
        }

        if self.audio_sample_rate != 0 {
            self.audio_sample_rate = self.audio_sample_rate.clamp(8_000, 384_000);
        }
        self.audio_buffer_frames = self.audio_buffer_frames.min(8_192);
        self.audio_buffer_ms = self.audio_buffer_ms.min(2_000);
        if let Some(name) = &self.audio_device {
            let trimmed = name.trim();
            self.audio_device = (!trimmed.is_empty()).then(|| trimmed.to_owned());
        }
        self.max_polyphony = self.max_polyphony.clamp(8, 256);

        self.drum_tuning.resize(128, 0.0);
        for value in &mut self.drum_tuning {
            if !value.is_finite() {
                *value = 0.0;
            }
            *value = value.clamp(-12.0, 12.0);
        }

        self.mixer_bus_names
            .resize(crate::audio::MIXER_BUSES, String::new());
        for (index, name) in self.mixer_bus_names.iter_mut().enumerate() {
            *name = name.trim().to_owned();
            if name.is_empty() {
                *name = crate::audio::MIXER_DEFAULT_BUS_NAMES[index].to_owned();
            }
            if name.chars().count() > 24 {
                *name = name.chars().take(24).collect();
            }
        }
        // Utility strip layout history:
        //   0 = metronome, MP3, MKG (older files may miss some of them)
        //   1 = metronome, MKG, MP3
        //   2 = metronome, MKG, MP3, SFX
        //   3 = the same utility strips plus the 16 VSTi instrument strips
        let old_layout = self.mixer_order_version < 2;
        let old_strip_order = self.mixer_order_version < 1;
        // Shape before the SFX strip existed (40 channels / 53 FX targets).
        const PRE_SFX_CHANNELS: usize = crate::audio::MIXER_STRIPS + 3;
        // The saved layouts before the bus expansion always had eight buses.
        const OLD_BUSES: usize = 8;
        // Channel count before the three GTMID guitar strips were appended.
        const BASE_CHANNELS: usize =
            crate::audio::MIXER_CHANNELS - crate::audio::MIXER_GTMID_LAYERS;
        const PRE_SFX_FX: usize = PRE_SFX_CHANNELS + OLD_BUSES + crate::audio::MIXER_SENDS + 1;
        const OLD_FX_TARGETS: usize = BASE_CHANNELS + OLD_BUSES + crate::audio::MIXER_SENDS + 1;

        fn normalize_channel_slots<T: Default + Clone>(slots: &mut Vec<T>, old_order: bool) {
            if slots.len() + 3 == PRE_SFX_CHANNELS {
                slots.insert(crate::audio::MIXER_STRIPS, T::default());
                slots.insert(crate::audio::MIXER_MKG, T::default());
                slots.insert(crate::audio::MIXER_MP3, T::default());
            } else if slots.len() + 2 == PRE_SFX_CHANNELS {
                slots.insert(crate::audio::MIXER_MKG, T::default());
                slots.insert(crate::audio::MIXER_MP3, T::default());
            } else if slots.len() + 1 == PRE_SFX_CHANNELS {
                slots.insert(crate::audio::MIXER_MKG, T::default());
            } else if slots.len() == PRE_SFX_CHANNELS && old_order {
                slots.swap(crate::audio::MIXER_MKG, crate::audio::MIXER_MP3);
            }
            slots.resize(PRE_SFX_CHANNELS, T::default());
        }

        fn normalize_fx_slots<T: Default + Clone>(slots: &mut Vec<T>, old_order: bool) {
            if slots.len() + 3 == PRE_SFX_FX {
                slots.insert(crate::audio::MIXER_STRIPS, T::default());
                slots.insert(crate::audio::MIXER_MKG, T::default());
                slots.insert(crate::audio::MIXER_MP3, T::default());
            } else if slots.len() + 2 == PRE_SFX_FX {
                slots.insert(crate::audio::MIXER_MKG, T::default());
                slots.insert(crate::audio::MIXER_MP3, T::default());
            } else if slots.len() + 1 == PRE_SFX_FX {
                slots.insert(crate::audio::MIXER_MKG, T::default());
            } else if slots.len() == PRE_SFX_FX && old_order {
                slots.swap(crate::audio::MIXER_MKG, crate::audio::MIXER_MP3);
            }
            slots.resize(PRE_SFX_FX, T::default());
        }

        /// Inserts the 16 VSTi entries at `base` when the vector still has the
        /// pre-VSTi length, then pads to `target`.
        fn add_vsti_slots<T: Default + Clone>(slots: &mut Vec<T>, base: usize, target: usize) {
            if slots.len() + crate::audio::MIXER_VSTI == target {
                for _ in 0..crate::audio::MIXER_VSTI {
                    slots.insert(base, T::default());
                }
            }
            slots.resize(target, T::default());
        }

        if self.mixer_order_version < 4 {
            if old_layout {
                normalize_channel_slots(&mut self.mixer_routes, old_strip_order);
                normalize_channel_slots(&mut self.mixer_strips, old_strip_order);
                normalize_fx_slots(&mut self.mixer_fx, old_strip_order);
                normalize_fx_slots(&mut self.mixer_plugins, old_strip_order);
                normalize_fx_slots(&mut self.mixer_plugin_bypass, old_strip_order);

                // v0/v1 did not have the SFX strip. It sits after MP3 and before
                // the Insert buses, so every bus/send/master FX target shifts.
                self.mixer_routes.insert(crate::audio::MIXER_SFX, 0);
                self.mixer_strips
                    .insert(crate::audio::MIXER_SFX, MixerStripState::default());
                self.mixer_fx
                    .insert(crate::audio::MIXER_SFX, MixerFxState::default());
                self.mixer_plugins
                    .insert(crate::audio::MIXER_SFX, Vec::new());
                self.mixer_plugin_bypass
                    .insert(crate::audio::MIXER_SFX, false);
            }
            // v2 files end at 41 channel strips and 54 FX targets. The 16 VSTi
            // strips go at index 41, before the buses, so the bus/send/master
            // FX slots shift up by 16 instead of being overwritten.
            add_vsti_slots(
                &mut self.mixer_routes,
                crate::audio::MIXER_VSTI_BASE,
                crate::audio::MIXER_CHANNELS,
            );
            add_vsti_slots(
                &mut self.mixer_strips,
                crate::audio::MIXER_VSTI_BASE,
                crate::audio::MIXER_CHANNELS,
            );
            add_vsti_slots(
                &mut self.mixer_fx,
                crate::audio::MIXER_VSTI_BASE,
                OLD_FX_TARGETS,
            );
            add_vsti_slots(
                &mut self.mixer_plugins,
                crate::audio::MIXER_VSTI_BASE,
                OLD_FX_TARGETS,
            );
            add_vsti_slots(
                &mut self.mixer_plugin_bypass,
                crate::audio::MIXER_VSTI_BASE,
                OLD_FX_TARGETS,
            );
            // Bus 9-12 were added after the eight original buses. Insert them
            // before the send returns so saved send/master FX and plug-ins keep
            // their index.
            let bus_slot = BASE_CHANNELS + OLD_BUSES;
            for _ in OLD_BUSES..crate::audio::MIXER_BUSES {
                self.mixer_fx.insert(bus_slot, MixerFxState::default());
                self.mixer_plugins.insert(bus_slot, Vec::new());
                self.mixer_plugin_bypass.insert(bus_slot, false);
            }
            self.mixer_order_version = 4;
        }
        if self.mixer_order_version < 5 {
            // The GTMID guitar strips were appended after the VSTi strips, so
            // the bus/send/master FX targets shift by three slots.
            let old_fx_targets =
                BASE_CHANNELS + crate::audio::MIXER_BUSES + crate::audio::MIXER_SENDS + 1;
            if self.mixer_fx.len() == old_fx_targets {
                for _ in 0..crate::audio::MIXER_GTMID_LAYERS {
                    self.mixer_fx.insert(BASE_CHANNELS, MixerFxState::default());
                    self.mixer_plugins.insert(BASE_CHANNELS, Vec::new());
                    self.mixer_plugin_bypass.insert(BASE_CHANNELS, false);
                }
            }
            self.mixer_order_version = 5;
        }
        self.mixer_routes.resize(crate::audio::MIXER_CHANNELS, 0);
        self.mixer_strips
            .resize(crate::audio::MIXER_CHANNELS, MixerStripState::default());
        for route in &mut self.mixer_routes {
            *route = (*route).min(crate::audio::MIXER_BUSES as u8);
        }
        self.mixer_bus_routes.resize(crate::audio::MIXER_BUSES, 0);
        let mut bus_routes = [0u8; crate::audio::MIXER_BUSES];
        for (slot, route) in bus_routes.iter_mut().zip(self.mixer_bus_routes.iter()) {
            *slot = (*route).min(crate::audio::MIXER_BUSES as u8);
        }
        crate::audio::sanitize_bus_routes(&mut bus_routes);
        self.mixer_bus_routes = bus_routes.to_vec();
        self.mixer_bus_volume
            .resize(crate::audio::MIXER_BUSES, 100.0);
        for value in &mut self.mixer_bus_volume {
            if !value.is_finite() {
                *value = 100.0;
            }
            *value = value.clamp(0.0, 200.0);
        }

        self.mixer_send_names
            .resize(crate::audio::MIXER_SENDS, String::new());
        for (index, name) in self.mixer_send_names.iter_mut().enumerate() {
            *name = name.trim().to_owned();
            if name.is_empty() {
                *name = crate::audio::MIXER_DEFAULT_SEND_NAMES[index].to_owned();
            }
            if name.chars().count() > 24 {
                *name = name.chars().take(24).collect();
            }
        }
        self.mixer_send_volume
            .resize(crate::audio::MIXER_SENDS, 100.0);
        for value in &mut self.mixer_send_volume {
            if !value.is_finite() {
                *value = 100.0;
            }
            *value = value.clamp(0.0, 200.0);
        }

        self.mixer_fx
            .resize(crate::audio::MIXER_FX_TARGETS, MixerFxState::default());
        self.mixer_plugins
            .resize(crate::audio::MIXER_FX_TARGETS, Vec::new());
        self.mixer_plugin_bypass
            .resize(crate::audio::MIXER_FX_TARGETS, false);
        for strip in &mut self.mixer_strips {
            strip.sanitise();
        }
        self.mixer_buses
            .resize(crate::audio::MIXER_BUSES, MixerStripState::default());
        for bus in &mut self.mixer_buses {
            bus.sanitise();
        }
        self.mixer_send_mutes
            .resize(crate::audio::MIXER_SENDS, false);
        self.mixer_send_pans.resize(crate::audio::MIXER_SENDS, 0.0);
        for pan in &mut self.mixer_send_pans {
            if !pan.is_finite() {
                *pan = 0.0;
            }
            *pan = pan.clamp(-1.0, 1.0);
        }
        self.mixer_fx
            .resize(crate::audio::MIXER_FX_TARGETS, MixerFxState::default());
        for fx in &mut self.mixer_fx {
            fx.sanitise();
        }
        self.mixer_send_fx
            .resize(crate::audio::MIXER_SENDS, MixerSendFxState::default());
        for fx in &mut self.mixer_send_fx {
            fx.sanitise();
        }
        self.mixer_plugins
            .resize(crate::audio::MIXER_FX_TARGETS, Vec::new());
        for chain in &mut self.mixer_plugins {
            chain.retain(|plugin| !plugin.path.trim().is_empty());
            chain.truncate(crate::audio::MIXER_PLUGIN_SLOTS);
            for plugin in chain {
                plugin.path = plugin.path.trim().to_owned();
                plugin.sanitise_identity();
                plugin
                    .parameters
                    .truncate(crate::audio::MIXER_VST_MAX_PARAMETERS);
                for value in &mut plugin.parameters {
                    if !value.is_finite() {
                        *value = 0.0;
                    }
                }
            }
        }
        self.mixer_plugin_bypass
            .resize(crate::audio::MIXER_FX_TARGETS, false);
        self.mixer_vsti
            .resize(crate::audio::MIXER_VSTI, MixerPluginState::default());
        for plugin in &mut self.mixer_vsti {
            if plugin.path.trim().is_empty() {
                *plugin = MixerPluginState::default();
                continue;
            }
            plugin.path = plugin.path.trim().to_owned();
            plugin.sanitise_identity();
            plugin
                .parameters
                .truncate(crate::audio::MIXER_VST_MAX_PARAMETERS);
            for value in &mut plugin.parameters {
                if !value.is_finite() {
                    *value = 0.0;
                }
            }
        }
        self.mixer_vsti_names
            .resize(crate::audio::MIXER_VSTI, String::new());
        for name in &mut self.mixer_vsti_names {
            *name = name.trim().chars().take(24).collect();
        }
        for automation in self.mixer_automation.values_mut() {
            if old_layout {
                normalize_channel_slots(&mut automation.strip_volume, old_strip_order);
                normalize_channel_slots(&mut automation.strip_pan, old_strip_order);
                automation.strip_volume.insert(
                    crate::audio::MIXER_SFX,
                    crate::audio::AutomationCurve::default(),
                );
                automation.strip_pan.insert(
                    crate::audio::MIXER_SFX,
                    crate::audio::AutomationCurve::default(),
                );
            }
            // `MixerAutomation::sanitise` appends the VSTi curves at index 41.
            automation.sanitise();
        }
        self.mixer_automation
            .retain(|_, automation| !automation.is_empty());

        self.soundfont = self
            .soundfont
            .take()
            .map(|path| std::path::absolute(&path).unwrap_or(path));

        for path in [
            &mut self.ncn_folder,
            &mut self.kmid_folder,
            &mut self.kar_folder,
            &mut self.mkc_folder,
            &mut self.cbk_folder,
            &mut self.mkg_folder,
            &mut self.gtmid_folder,
            &mut self.mp3_folder,
        ] {
            sanitise_optional_path(path);
        }
    }
}

/// Writes `contents` to `path`, keeping the previous file as
/// `settings.json.bak` so a bad save can always be recovered.
fn write_settings_file(path: &Path, contents: &str) -> Result<()> {
    // Write a temporary file first: a crash mid-write must not leave a
    // half-written settings file behind.
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, contents).with_context(|| format!("writing {}", tmp.display()))?;
    if path.exists() {
        let _ = std::fs::copy(path, path.with_extension("json.bak"));
        // Windows refuses to rename onto an existing file.
        let _ = std::fs::remove_file(path);
    }
    std::fs::rename(&tmp, path).with_context(|| format!("replacing {}", path.display()))?;
    Ok(())
}

/// New fields that must stay enabled for existing settings files.
fn default_true() -> bool {
    true
}

/// Stable key for a per-song override: the absolute path, lowercased because
/// Windows file names are case-insensitive.
pub fn song_override_key(path: &Path) -> String {
    std::path::absolute(path)
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .to_lowercase()
}

fn sanitise_optional_path(path: &mut Option<PathBuf>) {
    if path
        .as_ref()
        .is_some_and(|value| value.as_os_str().is_empty())
    {
        *path = None;
        return;
    }
    if let Some(value) = path.take() {
        *path = Some(std::path::absolute(&value).unwrap_or(value));
    }
}

fn normalise_hex(value: &mut String, fallback: &str) {
    let trimmed = value.trim();
    let valid = trimmed.len() == 7
        && trimmed.starts_with('#')
        && trimmed.get(1..).map_or(false, |digits| {
            digits.chars().all(|c| c.is_ascii_hexdigit())
        });
    *value = if valid {
        trimmed.to_ascii_uppercase()
    } else {
        fallback.to_owned()
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_through_json() {
        let mut settings = Settings::default();
        settings.volume = 0.42;
        settings.transpose = -3;
        settings.melo_muted = true;
        settings.fullscreen = true;
        settings.controller_open = true;
        settings.group_volume_on[0] = true;
        settings.group_velocity_on[1] = true;
        settings.drum_volume_on[2] = true;
        settings.drum_velocity_on[3] = true;
        settings.ncn_folder = Some(PathBuf::from(r"C:\Songs\NCN"));
        settings.mkc_folder = Some(PathBuf::from(r"C:\Songs\MKC"));
        settings.cbk_folder = Some(PathBuf::from(r"C:\Songs\CBK"));

        let text = serde_json::to_string(&settings).unwrap();
        let back: Settings = serde_json::from_str(&text).unwrap();
        assert!((back.volume - 0.42).abs() < 1e-6);
        assert_eq!(back.transpose, -3);
        assert!(back.melo_muted);
        assert!(back.fullscreen);
        assert!(back.controller_open);
        assert!(back.group_volume_on[0]);
        assert!(!back.group_volume_on[1]);
        assert!(back.group_velocity_on[1]);
        assert!(back.drum_volume_on[2]);
        assert!(back.drum_velocity_on[3]);
        assert_eq!(back.ncn_folder, Some(PathBuf::from(r"C:\Songs\NCN")));
        assert_eq!(back.mkc_folder, Some(PathBuf::from(r"C:\Songs\MKC")));
        assert_eq!(back.cbk_folder, Some(PathBuf::from(r"C:\Songs\CBK")));
    }

    #[test]
    fn midi_reset_commands_match_the_standard_sysex() {
        assert_eq!(
            MidiReset::Gm.sysex(),
            Some([0xF0, 0x7E, 0x7F, 0x09, 0x01, 0xF7].as_slice())
        );
        assert_eq!(
            MidiReset::Gs.sysex(),
            Some(
                [
                    0xF0, 0x41, 0x10, 0x42, 0x12, 0x40, 0x00, 0x7F, 0x00, 0x41, 0xF7
                ]
                .as_slice()
            )
        );
        assert_eq!(
            MidiReset::Xg.sysex(),
            Some([0xF0, 0x43, 0x10, 0x4C, 0x00, 0x00, 0x7E, 0x00, 0xF7].as_slice())
        );
        assert_eq!(MidiReset::Roland.sysex(), MidiReset::Gs.sysex());
        assert_eq!(MidiReset::SoundFont.sysex(), None);
    }

    #[test]
    fn drum_tuning_round_trips_and_clamps() {
        let mut settings = Settings::default();
        settings.drum_tuning[38] = 2.0;
        settings.drum_tuning[40] = -3.0;
        let text = serde_json::to_string(&settings).unwrap();
        let back: Settings = serde_json::from_str(&text).unwrap();
        assert_eq!(back.drum_tuning[38], 2.0);
        assert_eq!(back.drum_tuning[40], -3.0);

        settings.drum_tuning = vec![99.0, -99.0, f32::NAN];
        settings.sanitise();
        assert_eq!(settings.drum_tuning.len(), 128);
        assert_eq!(settings.drum_tuning[0], 12.0);
        assert_eq!(settings.drum_tuning[1], -12.0);
        assert_eq!(settings.drum_tuning[2], 0.0);
        assert_eq!(settings.drum_tuning[127], 0.0);
    }

    #[test]
    fn mixer_buses_round_trip_and_clamp() {
        let mut settings = Settings::default();
        settings.mixer_bus_names[0] = "Drums".to_owned();
        settings.mixer_routes[7] = 3;
        settings.mixer_bus_routes[0] = 2;
        settings.mixer_bus_volume[2] = 50.0;
        let text = serde_json::to_string(&settings).unwrap();
        let back: Settings = serde_json::from_str(&text).unwrap();
        assert_eq!(back.mixer_bus_names[0], "Drums");
        assert_eq!(back.mixer_routes[7], 3);
        assert_eq!(back.mixer_bus_routes[0], 2);
        assert_eq!(back.mixer_bus_volume[2], 50.0);

        settings.mixer_bus_names = vec!["  ".to_owned(), "Long name".to_owned()];
        settings.mixer_routes = vec![99, 1];
        settings.mixer_bus_routes = vec![2, 1, 0, 0, 0, 0, 0, 0];
        settings.mixer_bus_volume = vec![f32::NAN, 999.0];
        settings.sanitise();
        assert_eq!(settings.mixer_bus_names.len(), crate::audio::MIXER_BUSES);
        assert_eq!(settings.mixer_bus_names[0], "Bus 1");
        assert_eq!(settings.mixer_routes.len(), crate::audio::MIXER_CHANNELS);
        assert_eq!(settings.mixer_routes[0], crate::audio::MIXER_BUSES as u8);
        assert_eq!(settings.mixer_bus_routes.len(), crate::audio::MIXER_BUSES);
        assert!(
            settings
                .mixer_bus_routes
                .iter()
                .all(|route| *route as usize <= crate::audio::MIXER_BUSES)
        );
        assert_eq!(settings.mixer_bus_volume[0], 100.0);
        assert_eq!(settings.mixer_bus_volume[1], 200.0);
    }

    #[test]
    fn mixer_sends_round_trip_and_clamp() {
        let mut settings = Settings::default();
        settings.mixer_send_names[1] = "Reverb".to_owned();
        settings.mixer_send_volume[3] = 75.0;
        let text = serde_json::to_string(&settings).unwrap();
        let back: Settings = serde_json::from_str(&text).unwrap();
        assert_eq!(back.mixer_send_names[1], "Reverb");
        assert_eq!(back.mixer_send_volume[3], 75.0);

        settings.mixer_send_names = vec!["  ".to_owned()];
        settings.mixer_send_volume = vec![f32::NAN];
        settings.sanitise();
        assert_eq!(settings.mixer_send_names.len(), crate::audio::MIXER_SENDS);
        assert_eq!(settings.mixer_send_names[0], "Send A");
        assert_eq!(settings.mixer_send_volume.len(), crate::audio::MIXER_SENDS);
        assert_eq!(settings.mixer_send_volume[0], 100.0);
    }

    #[test]
    fn missing_fields_fall_back_to_defaults() {
        let back: Settings = serde_json::from_str(r#"{"volume":0.3}"#).unwrap();
        assert!((back.volume - 0.3).abs() < 1e-6);
        assert_eq!(back.transpose, 0);
        assert!(back.repeat);
        assert!(!back.fullscreen);
        assert!(!back.controller_open);
        assert!(
            back.controller_virtual_piano,
            "old settings keep the virtual piano visible"
        );
        assert_eq!(back.mkc_folder, None);
        // Old settings files start with every group adjustment off.
        assert!(back.group_volume_on.iter().all(|value| !*value));
        assert!(back.group_velocity_on.iter().all(|value| !*value));
        assert!(back.drum_volume_on.iter().all(|value| !*value));
        assert!(back.drum_velocity_on.iter().all(|value| !*value));
        assert_eq!(
            back.mixer_fx[0].sidechain_source,
            u8::MAX,
            "old files must keep the compressor on its own signal"
        );
        assert_eq!(back.mixer_fx[0].sidechain_mix, 1.0);
        assert!(back.mixer_bus_routes.iter().all(|route| *route == 0));
        assert!(back.mixer_automation.is_empty());
        assert_eq!(
            back.mixer_order_version, 0,
            "old files must run the utility-strip order migration"
        );
    }

    #[test]
    fn sanitise_clamps_bad_values() {
        let mut settings = Settings {
            volume: 9.0,
            transpose: -99,
            ..Settings::default()
        };
        settings.sanitise();
        assert_eq!(settings.volume, 1.0);
        assert_eq!(settings.transpose, -12);

        settings.volume = f32::NAN;
        settings.sanitise();
        assert!((settings.volume - 0.7).abs() < 1e-6);

        settings.group_volume = vec![200; 20];
        settings.group_ports = vec!["port".to_owned(); 25];
        settings.sanitise();
        assert!(settings.group_volume.iter().all(|value| *value == 127));
        assert_eq!(settings.group_ports.len(), 20);

        settings.drum_volume = vec![200; 9];
        settings.drum_ports = vec!["port".to_owned(); 12];
        settings.drum_volume_on = vec![true; 12];
        settings.sanitise();
        assert!(settings.drum_volume.iter().all(|value| *value == 127));
        assert_eq!(settings.drum_ports.len(), 9);
        assert_eq!(settings.drum_volume_on.len(), 9);
    }

    #[test]
    fn per_song_overrides_and_recent_songs_round_trip() {
        let mut settings = Settings::default();
        let path = std::env::temp_dir().join("DontreeCrab-Song-1.MP3");
        let key = song_override_key(&path);
        settings.song_overrides.insert(
            key.clone(),
            SongOverride {
                stereo: Some(false),
                vocal_right: Some(false),
                lyric_offset_ms: Some(9999),
            },
        );
        settings.recent_songs = vec![path.clone(), path.clone()];
        settings.sanitise();
        let text = serde_json::to_string(&settings).unwrap();
        let mut back: Settings = serde_json::from_str(&text).unwrap();
        back.sanitise();
        let saved = back.song_overrides.get(&key).unwrap();
        assert_eq!(saved.stereo, Some(false));
        assert_eq!(saved.vocal_right, Some(false));
        assert_eq!(saved.lyric_offset_ms, Some(1000));
        assert_eq!(back.recent_songs.len(), 1);
    }

    #[test]
    fn mixer_preset_round_trips_through_json() {
        let mut preset = MixerPreset::default();
        preset.master = 82.0;
        preset.melody = false;
        preset.bus_names[0] = "Drums".to_owned();
        preset.routes[3] = 4;
        preset.bus_routes[0] = 2;
        preset.bus_volume[1] = 75.0;
        preset.send_names[0] = "Hall".to_owned();
        preset.send_volume[2] = 60.0;
        preset.strips[5].volume = 55.0;
        preset.strips[5].mute = true;
        preset.strips[5].pan = -0.25;
        preset.strips[5].sends[1] = 70.0;
        preset.buses[1].volume = 120.0;
        preset.send_mutes[1] = true;
        preset.send_pans[2] = 0.4;
        preset.fx[4].eq_on = true;
        preset.send_fx[1].delay_on = true;
        preset.plugins[3].push(MixerPluginState {
            path: r"C:\VST\Test.dll".to_owned(),
            class_id: None,
            parameters: vec![0.1, 0.9],
            ..MixerPluginState::default()
        });
        preset.plugin_bypass[3] = true;
        preset.lock_bass = true;
        preset.lock_bass_program = 35;

        let text = serde_json::to_string(&preset).unwrap();
        let back: MixerPreset = serde_json::from_str(&text).unwrap();
        assert_eq!(back, preset);
        assert_eq!(back.version, MIXER_PRESET_VERSION);
    }

    #[test]
    fn mixer_preset_v1_gains_the_sfx_slot_before_the_buses() {
        // Historical version-1 shape: 40 channels / 53 FX targets.
        const OLD_CHANNELS: usize = crate::audio::MIXER_STRIPS + 3;
        const OLD_BUSES: usize = 8;
        const OLD_FX: usize = OLD_CHANNELS + OLD_BUSES + crate::audio::MIXER_SENDS + 1;
        let mut preset = MixerPreset::default();
        preset.version = 1;
        preset.strips.truncate(OLD_CHANNELS);
        preset.routes.truncate(OLD_CHANNELS);
        preset.fx.truncate(OLD_FX);
        preset.plugins.truncate(OLD_FX);
        preset.plugin_bypass.truncate(OLD_FX);
        // Bus 0 was at the old channel bound, where SFX is inserted now.
        preset.fx[OLD_CHANNELS].eq_on = true;
        preset.plugins[OLD_CHANNELS] = vec![MixerPluginState {
            path: r"C:\VST\Bus.dll".to_owned(),
            class_id: None,
            parameters: Vec::new(),
            ..MixerPluginState::default()
        }];
        preset.plugin_bypass[OLD_CHANNELS] = true;

        preset.sanitise();
        assert_eq!(preset.version, MIXER_PRESET_VERSION);
        assert_eq!(preset.strips.len(), crate::audio::MIXER_CHANNELS);
        assert_eq!(preset.fx.len(), crate::audio::MIXER_FX_TARGETS);
        assert!(!preset.fx[crate::audio::MIXER_SFX].eq_on);
        assert!(preset.fx[crate::audio::MIXER_CHANNELS].eq_on);
        assert_eq!(
            preset.plugins[crate::audio::MIXER_CHANNELS][0].path,
            r"C:\VST\Bus.dll"
        );
        assert!(preset.plugins[crate::audio::MIXER_SFX].is_empty());
        assert!(preset.plugin_bypass[crate::audio::MIXER_CHANNELS]);
        assert!(!preset.plugin_bypass[crate::audio::MIXER_SFX]);
    }

    #[test]
    fn mixer_preset_load_rejects_other_json_files() {
        let path = std::env::temp_dir().join(format!(
            "dontreecrab-mixer-preset-test-{}.json",
            std::process::id()
        ));

        // A settings.json has no mixer fields and must not wipe the mixer.
        std::fs::write(&path, r#"{"volume":0.7,"mixer_strips":[]}"#).unwrap();
        assert!(MixerPreset::load(&path).is_err());

        std::fs::write(
            &path,
            serde_json::to_string(&MixerPreset::default()).unwrap(),
        )
        .unwrap();
        let loaded = MixerPreset::load(&path).unwrap();
        assert_eq!(loaded, MixerPreset::default());

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn mixer_strip_display_round_trips() {
        let mut settings = Settings::default();
        assert_eq!(settings.mixer_strip_display, MixerStripDisplay::All);

        settings.mixer_strip_display = MixerStripDisplay::UsedBySong;
        let text = serde_json::to_string(&settings).unwrap();
        let back: Settings = serde_json::from_str(&text).unwrap();
        assert_eq!(back.mixer_strip_display, MixerStripDisplay::UsedBySong);
    }

    #[test]
    fn mixer_preset_sanitises_every_field() {
        let mut preset = MixerPreset::default();
        preset.master = f32::NAN;
        preset.solo_strips = u64::MAX;
        preset.solo_bus = Some(200);
        preset.solo_send = Some(200);
        preset.bus_names = vec!["  ".to_owned()];
        preset.routes = vec![99];
        preset.bus_routes = vec![2, 1, 0, 0, 0, 0, 0, 0];
        preset.bus_volume = vec![f32::NAN, 999.0];
        preset.send_names = vec!["  ".to_owned()];
        preset.send_volume = vec![f32::NAN];
        preset.strips = vec![MixerStripState {
            volume: f32::NAN,
            mute: false,
            pan: 9.0,
            sends: vec![999.0],
        }];
        preset.buses = Vec::new();
        preset.send_mutes = Vec::new();
        preset.send_pans = vec![f32::NAN];
        preset.fx = Vec::new();
        preset.send_fx = Vec::new();
        preset.plugins = vec![vec![MixerPluginState {
            path: "  ".to_owned(),
            class_id: None,
            parameters: vec![f32::NAN],
            ..MixerPluginState::default()
        }]];
        preset.plugin_bypass = Vec::new();
        preset.lock_bass_program = 999;
        preset.lock_drum_program = 0;
        preset.lock_kick_note = 999;
        preset.lock_snare_note = 999;
        preset.sanitise();

        assert_eq!(preset.master, 100.0);
        assert!(preset.solo_strips < (1u64 << crate::audio::MIXER_CHANNELS));
        assert!(preset.solo_bus.is_none());
        assert!(preset.solo_send.is_none());
        assert_eq!(preset.bus_names.len(), crate::audio::MIXER_BUSES);
        assert_eq!(
            preset.bus_names[0],
            crate::audio::MIXER_DEFAULT_BUS_NAMES[0]
        );
        assert_eq!(preset.routes.len(), crate::audio::MIXER_CHANNELS);
        assert_eq!(preset.routes[0], crate::audio::MIXER_BUSES as u8);
        assert!(
            preset
                .bus_routes
                .iter()
                .all(|route| *route as usize <= crate::audio::MIXER_BUSES)
        );
        assert_eq!(preset.bus_volume[0], 100.0);
        assert_eq!(preset.bus_volume[1], 200.0);
        assert_eq!(preset.send_names.len(), crate::audio::MIXER_SENDS);
        assert_eq!(
            preset.send_names[0],
            crate::audio::MIXER_DEFAULT_SEND_NAMES[0]
        );
        assert_eq!(preset.send_volume.len(), crate::audio::MIXER_SENDS);
        assert_eq!(preset.send_volume[0], 100.0);
        assert_eq!(preset.strips.len(), crate::audio::MIXER_CHANNELS);
        assert_eq!(preset.strips[0].volume, 100.0);
        assert_eq!(preset.strips[0].pan, 1.0);
        assert_eq!(preset.strips[0].sends.len(), crate::audio::MIXER_SENDS);
        assert_eq!(preset.buses.len(), crate::audio::MIXER_BUSES);
        assert_eq!(preset.send_mutes.len(), crate::audio::MIXER_SENDS);
        assert_eq!(preset.send_pans.len(), crate::audio::MIXER_SENDS);
        assert_eq!(preset.fx.len(), crate::audio::MIXER_FX_TARGETS);
        assert_eq!(preset.send_fx.len(), crate::audio::MIXER_SENDS);
        assert_eq!(preset.plugins.len(), crate::audio::MIXER_FX_TARGETS);
        assert!(preset.plugins[0].is_empty());
        assert_eq!(preset.plugin_bypass.len(), crate::audio::MIXER_FX_TARGETS);
        assert_eq!(preset.lock_bass_program, 128);
        assert_eq!(preset.lock_drum_program, 1);
        assert_eq!(preset.lock_kick_note, 127);
        assert_eq!(preset.lock_snare_note, 127);
    }

    #[test]
    fn sanitise_clamps_effects_and_buffer() {
        let mut settings = Settings {
            rev_inst: 5.0,
            cho_drum: -1.0,
            audio_sample_rate: 999_999,
            audio_buffer_frames: 99_999,
            audio_buffer_ms: 99_999,
            audio_device: Some("   ".to_owned()),
            max_polyphony: 999,
            ..Settings::default()
        };
        settings.sanitise();
        assert_eq!(settings.rev_inst, 1.0);
        assert_eq!(settings.cho_drum, 0.0);
        assert_eq!(settings.audio_sample_rate, 384_000);
        assert_eq!(settings.audio_buffer_frames, 8_192);
        assert_eq!(settings.audio_buffer_ms, 2_000);
        assert_eq!(settings.audio_device, None);
        assert_eq!(settings.max_polyphony, 256);

        settings.audio_sample_rate = 0;
        settings.audio_buffer_frames = 0;
        settings.sanitise();
        assert_eq!(settings.audio_sample_rate, 0);
        assert_eq!(settings.audio_buffer_frames, 0);
    }

    #[test]
    fn legacy_soundfont_buffer_migrates_to_frames() {
        let mut settings = Settings::default();
        Settings::migrate_legacy_buffer(&mut settings, r#"{"sf2_buffer_ms":20}"#);
        assert_eq!(settings.audio_buffer_frames, 882);

        // A saved frame value wins over the old millisecond field.
        let mut settings = Settings {
            audio_buffer_frames: 256,
            ..Settings::default()
        };
        Settings::migrate_legacy_buffer(&mut settings, r#"{"sf2_buffer_ms":20}"#);
        assert_eq!(settings.audio_buffer_frames, 256);

        // Zero means "driver default", and tiny values keep the 32-frame floor.
        let mut settings = Settings::default();
        Settings::migrate_legacy_buffer(&mut settings, r#"{"sf2_buffer_ms":0}"#);
        assert_eq!(settings.audio_buffer_frames, 0);
        Settings::migrate_legacy_buffer(&mut settings, r#"{"sf2_buffer_ms":1}"#);
        assert_eq!(settings.audio_buffer_frames, 44);
        Settings::migrate_legacy_buffer(&mut settings, "{}");
        assert_eq!(settings.audio_buffer_frames, 44);
    }

    #[test]
    fn old_centred_lyrics_migrate_to_the_lower_block() {
        assert_eq!(
            serde_json::from_str::<TextVisibility>("\"center\"").unwrap(),
            TextVisibility::Lower
        );
        assert_eq!(
            serde_json::from_str::<TextVisibility>("\"upper\"").unwrap(),
            TextVisibility::Upper
        );
    }

    #[test]
    fn lyric_display_defaults_and_hex() {
        let mut settings = Settings::default();
        assert_eq!(settings.text_visibility, TextVisibility::Lower);
        assert_eq!(settings.cursor_visibility, CursorVisibility::ModernUpper);
        assert_eq!(settings.lyric_font_style, FontStyle::Regular);
        assert!(settings.lyric_font.is_none());
        assert!((settings.lyric_depth - 0.0).abs() < 1e-6);
        assert_eq!(settings.background_color, "#000000");

        settings.lyric_text_color = "ffffff".to_owned();
        settings.lyric_edge_color = "nope".to_owned();
        settings.background_color = "nope".to_owned();
        settings.lyric_edge_size = 9.0;
        settings.lyric_distance = 0.1;
        settings.lyric_depth = 99.0;
        settings.sanitise();

        assert_eq!(settings.lyric_text_color, "#FFFFFF");
        assert_eq!(settings.lyric_edge_color, "#000000");
        assert_eq!(settings.background_color, "#000000");
        assert_eq!(settings.lyric_edge_size, 2.0);
        assert_eq!(settings.lyric_distance, 0.5);
        assert_eq!(settings.lyric_depth, 50.0);

        // Custom without a font path falls back to the built-in face.
        settings.lyric_font_style = FontStyle::Custom;
        settings.lyric_font = Some(PathBuf::new());
        settings.sanitise();
        assert!(settings.lyric_font.is_none());
        assert_eq!(settings.lyric_font_style, FontStyle::Regular);
    }

    #[test]
    fn legacy_default_background_migrates_to_image() {
        let mut settings = Settings::default();
        assert_eq!(settings.background_style, BackgroundStyle::Image);

        // Settings files written before the picker was simplified still load,
        // then migrate to the image style (which shows the shipped artwork
        // until the user picks a file).
        let style: BackgroundStyle = serde_json::from_str("\"default\"").unwrap();
        assert_eq!(style, BackgroundStyle::Default);
        settings.background_style = BackgroundStyle::Default;
        settings.sanitise();
        assert_eq!(settings.background_style, BackgroundStyle::Image);
    }

    #[test]
    fn chord_panel_position_is_clamped() {
        let mut settings = Settings::default();
        assert!(!settings.chord_display);
        assert!(settings.chord_panel_pos.is_none());

        settings.chord_panel_pos = Some([2.0, -3.0]);
        settings.sanitise();
        assert_eq!(settings.chord_panel_pos, Some([1.0, 0.0]));

        settings.chord_panel_pos = Some([f32::NAN, 0.5]);
        settings.sanitise();
        assert_eq!(settings.chord_panel_pos, None);
    }

    #[test]
    fn general_defaults_and_limits() {
        let mut settings = Settings::default();
        assert_eq!(settings.indicator_seconds, 5);
        assert_eq!(settings.playlist_seconds, 10);
        assert!(settings.show_song_info);
        assert!(settings.show_bar_beat);
        assert!(settings.show_clock);
        assert!(!settings.hide_cursor);
        assert!(settings.confirm_exit);
        assert!(settings.ncn_folder.is_none());
        assert!(settings.kmid_folder.is_none());
        assert!(settings.kar_folder.is_none());

        settings.indicator_seconds = 999;
        settings.playlist_seconds = 61;
        settings.sanitise();
        assert_eq!(settings.indicator_seconds, 60);
        assert_eq!(settings.playlist_seconds, 60);
    }

    #[test]
    fn player_defaults_and_limits() {
        let mut settings = Settings::default();
        assert!(settings.delete_played_songs);
        assert!(settings.play_immediately);
        assert!(settings.auto_play);
        assert_eq!(settings.music_interval_seconds, 0);

        settings.music_interval_seconds = 99;
        settings.sanitise();
        assert_eq!(settings.music_interval_seconds, 10);
    }

    #[test]
    fn mixer_strip_state_round_trips_and_clamps() {
        let mut settings = Settings::default();
        settings.mixer_strips[3].volume = 63.0;
        settings.mixer_strips[3].mute = true;
        settings.mixer_strips[3].pan = -0.5;
        settings.mixer_strips[3].sends[2] = 75.0;
        settings.mixer_buses[1].volume = 120.0;
        settings.mixer_buses[1].mute = true;
        settings.mixer_buses[1].pan = 0.25;
        settings.mixer_buses[1].sends[0] = 40.0;
        settings.mixer_send_mutes[1] = true;
        settings.mixer_send_pans[2] = 0.4;

        let text = serde_json::to_string(&settings).unwrap();
        let back: Settings = serde_json::from_str(&text).unwrap();
        assert!((back.mixer_strips[3].volume - 63.0).abs() < 1e-6);
        assert!(back.mixer_strips[3].mute);
        assert!((back.mixer_strips[3].pan + 0.5).abs() < 1e-6);
        assert!((back.mixer_strips[3].sends[2] - 75.0).abs() < 1e-6);
        assert!((back.mixer_buses[1].volume - 120.0).abs() < 1e-6);
        assert!(back.mixer_buses[1].mute);
        assert!((back.mixer_buses[1].sends[0] - 40.0).abs() < 1e-6);
        assert!(back.mixer_send_mutes[1]);
        assert!((back.mixer_send_pans[2] - 0.4).abs() < 1e-6);

        // A hand-edited file must never reach the audio engine out of range.
        settings.mixer_strips = vec![MixerStripState {
            volume: f32::NAN,
            mute: false,
            pan: 9.0,
            sends: vec![999.0],
        }];
        settings.mixer_buses = Vec::new();
        settings.mixer_send_mutes = Vec::new();
        settings.mixer_send_pans = vec![f32::NAN];
        settings.sanitise();
        assert_eq!(settings.mixer_strips.len(), crate::audio::MIXER_CHANNELS);
        assert_eq!(settings.mixer_strips[0].volume, 100.0);
        assert_eq!(settings.mixer_strips[0].pan, 1.0);
        assert_eq!(
            settings.mixer_strips[0].sends.len(),
            crate::audio::MIXER_SENDS
        );
        assert_eq!(settings.mixer_strips[0].sends[0], 200.0);
        assert_eq!(settings.mixer_buses.len(), crate::audio::MIXER_BUSES);
        assert_eq!(settings.mixer_send_mutes.len(), crate::audio::MIXER_SENDS);
        assert!(!settings.mixer_send_mutes[0]);
        assert_eq!(settings.mixer_send_pans.len(), crate::audio::MIXER_SENDS);
        assert_eq!(settings.mixer_send_pans[0], 0.0);
    }

    #[test]
    fn mixer_fx_and_plugin_chain_round_trip() {
        let mut settings = Settings::default();
        settings.mixer_fx[5].eq_on = true;
        settings.mixer_fx[5].bands[1] = [900.0, 4.5, 1.4];
        settings.mixer_fx[5].comp_on = true;
        settings.mixer_fx[5].threshold_db = -12.0;
        settings.mixer_send_fx[2].delay_on = true;
        settings.mixer_send_fx[2].delay_time_ms = 420.0;
        settings.mixer_send_fx[2].reverb_time_s = 3.2;
        settings.mixer_plugins[4] = vec![
            MixerPluginState {
                path: r"C:\VST\A.dll".to_owned(),
                class_id: Some("0123456789ABCDEF0123456789ABCDEF".to_owned()),
                parameters: vec![0.25, 0.5],
                ..MixerPluginState::default()
            },
            MixerPluginState {
                path: r"C:\VST\B.dll".to_owned(),
                class_id: None,
                parameters: Vec::new(),
                ..MixerPluginState::default()
            },
        ];
        settings.mixer_plugin_bypass[4] = true;

        let text = serde_json::to_string(&settings).unwrap();
        let back: Settings = serde_json::from_str(&text).unwrap();
        assert!(back.mixer_fx[5].eq_on);
        assert!(back.mixer_fx[5].comp_on);
        assert_eq!(back.mixer_fx[5].bands[1], [900.0, 4.5, 1.4]);
        assert!((back.mixer_fx[5].threshold_db + 12.0).abs() < 1e-6);
        assert!(back.mixer_send_fx[2].delay_on);
        assert!((back.mixer_send_fx[2].delay_time_ms - 420.0).abs() < 1e-6);
        assert!((back.mixer_send_fx[2].reverb_time_s - 3.2).abs() < 1e-6);
        assert_eq!(back.mixer_plugins[4].len(), 2);
        assert_eq!(
            back.mixer_plugins[4][0].class_id.as_deref(),
            Some("0123456789ABCDEF0123456789ABCDEF")
        );
        assert_eq!(back.mixer_plugins[4][0].parameters, vec![0.25, 0.5]);
        assert!(back.mixer_plugins[4][1].class_id.is_none());
        assert!(back.mixer_plugins[4][1].parameters.is_empty());
        assert!(back.mixer_plugin_bypass[4]);

        // Broken values are repaired instead of reaching the audio engine.
        settings.mixer_fx = vec![MixerFxState {
            bands: Vec::new(),
            threshold_db: f32::NAN,
            ..MixerFxState::default()
        }];
        settings.mixer_send_fx = vec![MixerSendFxState {
            delay_time_ms: f32::INFINITY,
            ..MixerSendFxState::default()
        }];
        settings.mixer_plugins = vec![vec![MixerPluginState {
            path: "  ".to_owned(),
            class_id: None,
            parameters: vec![],
            ..MixerPluginState::default()
        }]];
        settings.mixer_plugin_bypass = Vec::new();
        settings.sanitise();
        assert_eq!(settings.mixer_fx.len(), crate::audio::MIXER_FX_TARGETS);
        assert_eq!(settings.mixer_fx[0].bands.len(), 4);
        assert_eq!(settings.mixer_fx[0].threshold_db, -20.0);
        assert_eq!(settings.mixer_send_fx.len(), crate::audio::MIXER_SENDS);
        assert_eq!(settings.mixer_send_fx[0].delay_time_ms, 250.0);
        assert_eq!(settings.mixer_plugins.len(), crate::audio::MIXER_FX_TARGETS);
        assert!(settings.mixer_plugins[0].is_empty());
        assert_eq!(
            settings.mixer_plugin_bypass.len(),
            crate::audio::MIXER_FX_TARGETS
        );
    }

    #[test]
    fn old_plugin_entries_have_no_vst3_class_id() {
        let state: MixerPluginState = serde_json::from_str(r#"{"path":"C:\\VST\\X.dll"}"#).unwrap();
        assert_eq!(state.class_id, None);
        let text = serde_json::to_string(&state).unwrap();
        assert!(
            !text.contains("class_id"),
            "the new field must stay out of ordinary VST2 entries"
        );

        // Mixer presets written before shell support still load.
        let preset: MixerPreset =
            serde_json::from_str(r#"{"version":2,"plugins":[[{"path":"C:\\VST\\X.dll"}]]}"#)
                .unwrap();
        assert_eq!(preset.plugins[0][0].class_id, None);
        assert_eq!(preset.plugins[0][0].path, r"C:\VST\X.dll");
    }

    #[test]
    fn plugin_class_ids_are_normalized() {
        let mut state = MixerPluginState {
            class_id: Some(" 0123456789abcdef0123456789abcdef ".to_owned()),
            ..MixerPluginState::default()
        };
        MixerPluginState::sanitise_class_id(&mut state.class_id);
        assert_eq!(
            state.class_id.as_deref(),
            Some("0123456789ABCDEF0123456789ABCDEF")
        );

        state.class_id = Some("not-a-class-id".to_owned());
        MixerPluginState::sanitise_class_id(&mut state.class_id);
        assert_eq!(state.class_id, None);

        state.class_id = Some("   ".to_owned());
        MixerPluginState::sanitise_class_id(&mut state.class_id);
        assert_eq!(state.class_id, None);
    }

    #[test]
    fn plugin_identity_and_state_round_trip() {
        let mut state = MixerPluginState {
            path: r"C:\VST\Shell.vst3".to_owned(),
            format: Some("vst3".to_owned()),
            file_name: Some("Shell.vst3".to_owned()),
            name: Some("Clarity Vx".to_owned()),
            vendor: Some("Waves".to_owned()),
            class_id: Some("0123456789ABCDEF0123456789ABCDEF".to_owned()),
            uid: Some("0123456789ABCDEF0123456789ABCDEF".to_owned()),
            unique_id: Some(0x1234_5678),
            bits: Some(64),
            parameters: vec![0.25],
            ..MixerPluginState::default()
        };
        state.set_state_bytes(Some(b"opaque state"));
        let text = serde_json::to_string(&state).unwrap();
        let back: MixerPluginState = serde_json::from_str(&text).unwrap();
        assert_eq!(back.format.as_deref(), Some("vst3"));
        assert_eq!(back.file_name.as_deref(), Some("Shell.vst3"));
        assert_eq!(back.name.as_deref(), Some("Clarity Vx"));
        assert_eq!(back.vendor.as_deref(), Some("Waves"));
        assert_eq!(
            back.class_id.as_deref(),
            Some("0123456789ABCDEF0123456789ABCDEF")
        );
        assert_eq!(back.unique_id, Some(0x1234_5678));
        assert_eq!(back.bits, Some(64));
        assert_eq!(back.state_bytes().as_deref(), Some(&b"opaque state"[..]));
    }

    #[test]
    fn oversized_or_malformed_plugin_state_is_dropped() {
        let mut state = MixerPluginState::default();
        let big = vec![7u8; MAX_PLUGIN_STATE_BYTES + 1];
        state.set_state_bytes(Some(&big));
        assert_eq!(state.state, None);

        state.state = Some("not base64!!".to_owned());
        state.sanitise_identity();
        assert_eq!(state.state, None);
    }

    #[test]
    fn saving_keeps_the_previous_settings_as_a_backup() {
        let dir = std::env::temp_dir().join(format!(
            "dontreecrab-settings-backup-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        write_settings_file(&path, "{\"volume\":0.5}").unwrap();
        assert!(!path.with_extension("json.bak").exists());
        write_settings_file(&path, "{\"volume\":0.6}").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{\"volume\":0.6}");
        assert_eq!(
            std::fs::read_to_string(path.with_extension("json.bak")).unwrap(),
            "{\"volume\":0.5}"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn partial_mixer_entries_load_with_defaults() {
        let partial: Settings = serde_json::from_str(
            r#"{"mixer_strips":[{"volume":50.0}],
                "mixer_plugins":[[{"path":"C:\\VST\\X.dll"}]]}"#,
        )
        .unwrap();
        assert_eq!(partial.mixer_strips[0].volume, 50.0);
        assert!(!partial.mixer_strips[0].mute);
        assert_eq!(partial.mixer_strips[0].pan, 0.0);
        assert_eq!(
            partial.mixer_strips[0].sends.len(),
            crate::audio::MIXER_SENDS
        );
        assert_eq!(partial.mixer_fx[0].bands.len(), 4);
        assert_eq!(partial.mixer_plugins[0][0].path, r"C:\VST\X.dll");
        assert!(partial.mixer_plugins[0][0].parameters.is_empty());
    }

    #[test]
    fn oldest_settings_gain_the_metronome_mkg_mp3_and_sfx_entries_in_place() {
        const OLD_BUSES: usize = 8;
        const OLD_FX: usize =
            crate::audio::MIXER_STRIPS + OLD_BUSES + crate::audio::MIXER_SENDS + 1;
        let mut settings = Settings::default();
        settings.mixer_order_version = 0;
        // Pre-metronome layout: only the 37 song strips.
        settings.mixer_strips.truncate(crate::audio::MIXER_STRIPS);
        settings.mixer_routes.truncate(crate::audio::MIXER_STRIPS);
        let channel_slots = crate::audio::MIXER_STRIPS..crate::audio::MIXER_CHANNELS;
        settings.mixer_fx.drain(channel_slots.clone());
        settings.mixer_plugins.drain(channel_slots.clone());
        settings.mixer_plugin_bypass.drain(channel_slots);
        settings.mixer_fx.truncate(OLD_FX);
        settings.mixer_plugins.truncate(OLD_FX);
        settings.mixer_plugin_bypass.truncate(OLD_FX);
        settings.mixer_fx[crate::audio::MIXER_STRIPS].eq_on = true;
        settings.mixer_plugins[crate::audio::MIXER_STRIPS] = vec![MixerPluginState {
            path: r"C:\VST\Bus.dll".to_owned(),
            class_id: None,
            parameters: Vec::new(),
            ..MixerPluginState::default()
        }];
        settings.mixer_plugin_bypass[crate::audio::MIXER_STRIPS] = true;
        assert_eq!(settings.mixer_fx.len(), OLD_FX);

        settings.sanitise();
        assert_eq!(settings.mixer_strips.len(), crate::audio::MIXER_CHANNELS);
        assert_eq!(settings.mixer_routes.len(), crate::audio::MIXER_CHANNELS);
        assert_eq!(settings.mixer_fx.len(), crate::audio::MIXER_FX_TARGETS);
        assert!(
            settings.mixer_fx[crate::audio::MIXER_CHANNELS].eq_on,
            "bus 0 must keep its position after all utility inserts"
        );
        assert!(!settings.mixer_fx[crate::audio::MIXER_STRIPS].eq_on);
        assert!(!settings.mixer_fx[crate::audio::MIXER_MKG].eq_on);
        assert!(!settings.mixer_fx[crate::audio::MIXER_MP3].eq_on);
        assert!(!settings.mixer_fx[crate::audio::MIXER_SFX].eq_on);
        assert_eq!(
            settings.mixer_plugins[crate::audio::MIXER_CHANNELS][0].path,
            r"C:\VST\Bus.dll"
        );
        for index in [
            crate::audio::MIXER_STRIPS,
            crate::audio::MIXER_MKG,
            crate::audio::MIXER_MP3,
            crate::audio::MIXER_SFX,
        ] {
            assert!(settings.mixer_plugins[index].is_empty());
            assert!(!settings.mixer_plugin_bypass[index]);
        }
        assert!(settings.mixer_plugin_bypass[crate::audio::MIXER_CHANNELS]);
    }

    #[test]
    fn version_two_settings_gain_sixteen_empty_vsti_strips_before_the_buses() {
        const OLD_BUSES: usize = 8;
        const OLD_FX: usize =
            crate::audio::MIXER_VSTI_BASE + OLD_BUSES + crate::audio::MIXER_SENDS + 1;
        let mut settings = Settings::default();
        settings.mixer_order_version = 2;
        // Drop the 16 VSTi slots to recreate the version-2 shape (41 / 54).
        let vsti_channels = crate::audio::MIXER_VSTI_BASE..crate::audio::MIXER_CHANNELS;
        let vsti_fx =
            crate::audio::MIXER_VSTI_BASE..crate::audio::MIXER_VSTI_BASE + crate::audio::MIXER_VSTI;
        settings.mixer_strips.drain(vsti_channels.clone());
        settings.mixer_routes.drain(vsti_channels);
        settings.mixer_fx.drain(vsti_fx.clone());
        settings.mixer_plugins.drain(vsti_fx.clone());
        settings.mixer_plugin_bypass.drain(vsti_fx);
        settings.mixer_fx.truncate(OLD_FX);
        settings.mixer_plugins.truncate(OLD_FX);
        settings.mixer_plugin_bypass.truncate(OLD_FX);
        assert_eq!(settings.mixer_strips.len(), crate::audio::MIXER_VSTI_BASE);
        assert_eq!(settings.mixer_fx.len(), OLD_FX);

        // The first Insert bus starts at the old channel bound.
        settings.mixer_fx[crate::audio::MIXER_VSTI_BASE].eq_on = true;
        settings.mixer_plugins[crate::audio::MIXER_VSTI_BASE] = vec![MixerPluginState {
            path: r"C:\VST\Bus.dll".to_owned(),
            class_id: None,
            parameters: Vec::new(),
            ..MixerPluginState::default()
        }];
        settings.mixer_plugin_bypass[crate::audio::MIXER_VSTI_BASE] = true;

        settings.sanitise();
        assert_eq!(settings.mixer_order_version, 5);
        assert_eq!(settings.mixer_strips.len(), crate::audio::MIXER_CHANNELS);
        assert_eq!(settings.mixer_fx.len(), crate::audio::MIXER_FX_TARGETS);
        for index in
            crate::audio::MIXER_VSTI_BASE..crate::audio::MIXER_VSTI_BASE + crate::audio::MIXER_VSTI
        {
            assert_eq!(settings.mixer_fx[index], MixerFxState::default());
            assert!(settings.mixer_plugins[index].is_empty());
            assert!(!settings.mixer_plugin_bypass[index]);
        }
        assert!(
            settings.mixer_fx[crate::audio::MIXER_CHANNELS].eq_on,
            "bus 0 must move up with the new VSTi strips"
        );
        assert_eq!(
            settings.mixer_plugins[crate::audio::MIXER_CHANNELS][0].path,
            r"C:\VST\Bus.dll"
        );
        assert!(settings.mixer_plugin_bypass[crate::audio::MIXER_CHANNELS]);
    }

    #[test]
    fn pre_mp3_settings_gain_the_mp3_entry_in_place() {
        const OLD_BUSES: usize = 8;
        const OLD_FX: usize =
            crate::audio::MIXER_STRIPS + 1 + OLD_BUSES + crate::audio::MIXER_SENDS + 1;
        let mut settings = Settings::default();
        settings.mixer_order_version = 0;
        // Metronome only: no MKG, MP3 or SFX.
        settings
            .mixer_strips
            .truncate(crate::audio::MIXER_STRIPS + 1);
        settings
            .mixer_routes
            .truncate(crate::audio::MIXER_STRIPS + 1);
        let channel_slots = crate::audio::MIXER_MKG..crate::audio::MIXER_CHANNELS;
        settings.mixer_fx.drain(channel_slots.clone());
        settings.mixer_plugins.drain(channel_slots.clone());
        settings.mixer_plugin_bypass.drain(channel_slots);
        settings.mixer_fx.truncate(OLD_FX);
        settings.mixer_plugins.truncate(OLD_FX);
        settings.mixer_plugin_bypass.truncate(OLD_FX);
        // Bus 0 now sits where MKG/MP3/SFX will be inserted.
        settings.mixer_fx[crate::audio::MIXER_MKG].eq_on = true;
        settings.mixer_plugins[crate::audio::MIXER_MKG] = vec![MixerPluginState {
            path: r"C:\VST\Bus.dll".to_owned(),
            class_id: None,
            parameters: Vec::new(),
            ..MixerPluginState::default()
        }];
        settings.mixer_plugin_bypass[crate::audio::MIXER_MKG] = true;
        assert_eq!(settings.mixer_fx.len(), OLD_FX);

        settings.sanitise();
        assert_eq!(settings.mixer_strips.len(), crate::audio::MIXER_CHANNELS);
        assert_eq!(settings.mixer_routes.len(), crate::audio::MIXER_CHANNELS);
        assert_eq!(settings.mixer_fx.len(), crate::audio::MIXER_FX_TARGETS);
        assert!(settings.mixer_fx[crate::audio::MIXER_CHANNELS].eq_on);
        for index in [
            crate::audio::MIXER_MKG,
            crate::audio::MIXER_MP3,
            crate::audio::MIXER_SFX,
        ] {
            assert!(!settings.mixer_fx[index].eq_on);
            assert!(settings.mixer_plugins[index].is_empty());
            assert!(!settings.mixer_plugin_bypass[index]);
        }
        assert_eq!(
            settings.mixer_plugins[crate::audio::MIXER_CHANNELS][0].path,
            r"C:\VST\Bus.dll"
        );
        assert!(settings.mixer_plugin_bypass[crate::audio::MIXER_CHANNELS]);
    }

    #[test]
    fn pre_mkg_settings_gain_the_mkg_entry_in_place() {
        const OLD_BUSES: usize = 8;
        const OLD_FX: usize =
            crate::audio::MIXER_STRIPS + 2 + OLD_BUSES + crate::audio::MIXER_SENDS + 1;
        let mut settings = Settings::default();
        settings.mixer_order_version = 0;
        // Start from the version-2 shape: drop the 16 VSTi slots first.
        let vsti_channels = crate::audio::MIXER_VSTI_BASE..crate::audio::MIXER_CHANNELS;
        let vsti_fx =
            crate::audio::MIXER_VSTI_BASE..crate::audio::MIXER_VSTI_BASE + crate::audio::MIXER_VSTI;
        settings.mixer_strips.drain(vsti_channels.clone());
        settings.mixer_routes.drain(vsti_channels);
        settings.mixer_fx.drain(vsti_fx.clone());
        settings.mixer_plugins.drain(vsti_fx.clone());
        settings.mixer_plugin_bypass.drain(vsti_fx);
        // Metronome + MP3 in the old order (no MKG, no SFX).
        settings.mixer_strips.remove(crate::audio::MIXER_MKG);
        settings.mixer_routes.remove(crate::audio::MIXER_MKG);
        settings.mixer_strips.remove(crate::audio::MIXER_SFX - 1);
        settings.mixer_routes.remove(crate::audio::MIXER_SFX - 1);
        settings.mixer_fx.remove(crate::audio::MIXER_MKG);
        settings.mixer_fx.remove(crate::audio::MIXER_SFX - 1);
        settings.mixer_plugins.remove(crate::audio::MIXER_MKG);
        settings.mixer_plugins.remove(crate::audio::MIXER_SFX - 1);
        settings.mixer_plugin_bypass.remove(crate::audio::MIXER_MKG);
        settings
            .mixer_plugin_bypass
            .remove(crate::audio::MIXER_SFX - 1);
        settings.mixer_fx.truncate(OLD_FX);
        settings.mixer_plugins.truncate(OLD_FX);
        settings.mixer_plugin_bypass.truncate(OLD_FX);
        // Bus 0 now follows the old MP3 slot.
        let old_bus_zero = crate::audio::MIXER_SFX - 1;
        settings.mixer_fx[old_bus_zero].eq_on = true;
        settings.mixer_plugins[old_bus_zero] = vec![MixerPluginState {
            path: r"C:\VST\Bus.dll".to_owned(),
            class_id: None,
            parameters: Vec::new(),
            ..MixerPluginState::default()
        }];
        settings.mixer_plugin_bypass[old_bus_zero] = true;
        assert_eq!(settings.mixer_strips.len(), crate::audio::MIXER_STRIPS + 2);
        assert_eq!(settings.mixer_fx.len(), OLD_FX);

        settings.sanitise();
        assert_eq!(settings.mixer_strips.len(), crate::audio::MIXER_CHANNELS);
        assert_eq!(settings.mixer_routes.len(), crate::audio::MIXER_CHANNELS);
        assert_eq!(settings.mixer_fx.len(), crate::audio::MIXER_FX_TARGETS);
        assert!(settings.mixer_fx[crate::audio::MIXER_CHANNELS].eq_on);
        for index in [
            crate::audio::MIXER_MKG,
            crate::audio::MIXER_MP3,
            crate::audio::MIXER_SFX,
        ] {
            assert!(!settings.mixer_fx[index].eq_on);
            assert!(settings.mixer_plugins[index].is_empty());
            assert!(!settings.mixer_plugin_bypass[index]);
        }
        assert_eq!(
            settings.mixer_plugins[crate::audio::MIXER_CHANNELS][0].path,
            r"C:\VST\Bus.dll"
        );
        assert!(settings.mixer_plugin_bypass[crate::audio::MIXER_CHANNELS]);
    }

    #[test]
    fn old_utility_strip_order_is_swapped() {
        const OLD_BUSES: usize = 8;
        const OLD_FX: usize =
            crate::audio::MIXER_STRIPS + 3 + OLD_BUSES + crate::audio::MIXER_SENDS + 1;
        let mut settings = Settings::default();
        settings.mixer_order_version = 0;
        // Start from the version-2 shape: drop the 16 VSTi slots first.
        let vsti_channels = crate::audio::MIXER_VSTI_BASE..crate::audio::MIXER_CHANNELS;
        let vsti_fx =
            crate::audio::MIXER_VSTI_BASE..crate::audio::MIXER_VSTI_BASE + crate::audio::MIXER_VSTI;
        settings.mixer_strips.drain(vsti_channels.clone());
        settings.mixer_routes.drain(vsti_channels);
        settings.mixer_fx.drain(vsti_fx.clone());
        settings.mixer_plugins.drain(vsti_fx.clone());
        settings.mixer_plugin_bypass.drain(vsti_fx);
        // Remove SFX to return to the 40-channel / 53-target version-1 shape.
        settings.mixer_strips.remove(crate::audio::MIXER_SFX);
        settings.mixer_routes.remove(crate::audio::MIXER_SFX);
        settings.mixer_fx.remove(crate::audio::MIXER_SFX);
        settings.mixer_plugins.remove(crate::audio::MIXER_SFX);
        settings.mixer_plugin_bypass.remove(crate::audio::MIXER_SFX);
        settings.mixer_fx.truncate(OLD_FX);
        settings.mixer_plugins.truncate(OLD_FX);
        settings.mixer_plugin_bypass.truncate(OLD_FX);
        assert_eq!(settings.mixer_strips.len(), crate::audio::MIXER_STRIPS + 3);
        assert_eq!(settings.mixer_fx.len(), OLD_FX);

        // Simulate the old order: index MKG (38) was the MP3 strip and index
        // MP3 (39) was the MKG strip.
        settings.mixer_strips[crate::audio::MIXER_MKG].volume = 11.0;
        settings.mixer_strips[crate::audio::MIXER_MP3].volume = 22.0;
        settings.mixer_routes[crate::audio::MIXER_MKG] = 1;
        settings.mixer_routes[crate::audio::MIXER_MP3] = 2;
        settings.mixer_fx[crate::audio::MIXER_MKG].eq_on = true;
        settings.mixer_plugins[crate::audio::MIXER_MKG] = vec![MixerPluginState {
            path: r"C:\VST\MP3.dll".to_owned(),
            class_id: None,
            parameters: Vec::new(),
            ..MixerPluginState::default()
        }];
        settings.mixer_plugins[crate::audio::MIXER_MP3] = vec![MixerPluginState {
            path: r"C:\VST\MKG.dll".to_owned(),
            class_id: None,
            parameters: Vec::new(),
            ..MixerPluginState::default()
        }];
        settings.mixer_plugin_bypass[crate::audio::MIXER_MKG] = true;

        settings.sanitise();
        assert_eq!(settings.mixer_order_version, 5);
        assert_eq!(settings.mixer_strips.len(), crate::audio::MIXER_CHANNELS);
        assert_eq!(settings.mixer_fx.len(), crate::audio::MIXER_FX_TARGETS);
        assert_eq!(settings.mixer_strips[crate::audio::MIXER_MKG].volume, 22.0);
        assert_eq!(settings.mixer_strips[crate::audio::MIXER_MP3].volume, 11.0);
        assert_eq!(settings.mixer_strips[crate::audio::MIXER_SFX].volume, 100.0);
        assert_eq!(settings.mixer_routes[crate::audio::MIXER_MKG], 2);
        assert_eq!(settings.mixer_routes[crate::audio::MIXER_MP3], 1);
        assert!(!settings.mixer_fx[crate::audio::MIXER_MKG].eq_on);
        assert!(settings.mixer_fx[crate::audio::MIXER_MP3].eq_on);
        assert_eq!(
            settings.mixer_plugins[crate::audio::MIXER_MKG][0].path,
            r"C:\VST\MKG.dll"
        );
        assert_eq!(
            settings.mixer_plugins[crate::audio::MIXER_MP3][0].path,
            r"C:\VST\MP3.dll"
        );
        assert!(!settings.mixer_plugin_bypass[crate::audio::MIXER_MKG]);
        assert!(settings.mixer_plugin_bypass[crate::audio::MIXER_MP3]);
    }

    #[test]
    fn mixer_conversions_match_the_audio_defaults() {
        let fx = MixerFxState::default().to_mixer();
        assert_eq!(fx, crate::audio::MixerFx::default());
        assert_eq!(MixerFxState::from_mixer(fx), MixerFxState::default());
        let send = MixerSendFxState::default().to_mixer();
        assert_eq!(send, crate::audio::MixerSendFx::default());
        assert_eq!(
            MixerSendFxState::from_mixer(send),
            MixerSendFxState::default()
        );
    }

    #[test]
    fn per_item_split_routes_are_normalised_and_round_trip() {
        let mut settings = Settings::default();
        settings.group_program_ports[60] = "vsti:2".to_owned();
        settings.drum_note_ports[38] = "rustysynth".to_owned();
        // Old files have neither table, and a damaged one may be short/long.
        settings.group_program_ports.truncate(4);
        settings.drum_note_ports.push("extra".to_owned());
        settings.sanitise();
        assert_eq!(settings.group_program_ports.len(), 128);
        assert_eq!(settings.drum_note_ports.len(), 128);
        // The values inside the range are preserved.
        settings.group_program_ports[60] = "vsti:2".to_owned();
        settings.drum_note_ports[38] = "rustysynth".to_owned();
        let text = serde_json::to_string(&settings).unwrap();
        let back: Settings = serde_json::from_str(&text).unwrap();
        assert_eq!(back.group_program_ports[60], "vsti:2");
        assert_eq!(back.drum_note_ports[38], "rustysynth");
        assert_eq!(back.group_program_ports.len(), 128);
    }

    #[test]
    fn multi_soundfont_presets_are_unique_and_round_trip() {
        let mut labels: Vec<&str> = MultiSoundfontPreset::ALL
            .iter()
            .map(|preset| preset.label())
            .collect();
        assert_eq!(labels.len(), 11);
        labels.sort_unstable();
        labels.dedup();
        assert_eq!(labels.len(), 11);
        assert_eq!(
            Settings::default().multi_soundfont_preset,
            MultiSoundfontPreset::General
        );
        let text = serde_json::to_string(&MultiSoundfontPreset::LamSing).unwrap();
        assert_eq!(text, "\"lam_sing\"");
        assert_eq!(
            serde_json::from_str::<MultiSoundfontPreset>("\"lam_sing\"").unwrap(),
            MultiSoundfontPreset::LamSing
        );
    }

    #[test]
    fn multi_soundfont_pools_and_mappings_are_per_preset() {
        let mut settings = Settings::default();
        assert_eq!(settings.multi_soundfont.len(), 11);
        for preset in &settings.multi_soundfont {
            assert_eq!(preset.instrument_fonts.len(), crate::audio::GROUPS);
            assert_eq!(preset.drum_fonts.len(), crate::audio::DRUM_GROUPS);
            assert_eq!(preset.instrument_item_fonts.len(), 128);
            assert_eq!(preset.drum_note_fonts.len(), 128);
            assert!(preset.instrument_item_fonts.iter().all(Option::is_none));
            assert!(preset.soundfonts.is_empty());
        }
        assert_eq!(MultiSoundfontPreset::LukThung.index(), 1);
        assert_eq!(MultiSoundfontPreset::ThaiMusic.index(), 10);

        settings.multi_soundfont[0]
            .soundfonts
            .push(std::path::PathBuf::from(r"C:\SF\lookthung.sf2"));
        settings.multi_soundfont[0].instrument_fonts[0] = 1;
        settings.multi_soundfont[0].drum_fonts[0] = 1;
        settings.multi_soundfont[0].instrument_item_fonts[60] = Some(1);
        settings.multi_soundfont[0].drum_note_fonts[38] = Some(9);
        // Other presets keep their own empty pool/mappings.
        assert!(settings.multi_soundfont[1].soundfonts.is_empty());
        assert_eq!(settings.multi_soundfont[1].instrument_fonts[0], 0);

        // A mapping past the font list is repaired on the next sanitise.
        settings.multi_soundfont[0].instrument_fonts[1] = 9;
        settings.multi_soundfont[0].instrument_fonts.truncate(3);
        settings.multi_soundfont[0].drum_fonts.push(4);
        settings.sanitise();
        assert_eq!(
            settings.multi_soundfont[0].instrument_fonts.len(),
            crate::audio::GROUPS
        );
        assert_eq!(
            settings.multi_soundfont[0].drum_fonts.len(),
            crate::audio::DRUM_GROUPS
        );
        assert_eq!(settings.multi_soundfont[0].instrument_fonts[0], 1);
        assert_eq!(settings.multi_soundfont[0].instrument_fonts[1], 0);
        assert_eq!(settings.multi_soundfont[0].drum_fonts[0], 1);
        assert_eq!(
            settings.multi_soundfont[0].instrument_item_fonts[60],
            Some(1)
        );
        assert_eq!(settings.multi_soundfont[0].drum_note_fonts[38], None);

        let text = serde_json::to_string(&settings).unwrap();
        let back: Settings = serde_json::from_str(&text).unwrap();
        assert_eq!(back.multi_soundfont, settings.multi_soundfont);
    }

    #[test]
    fn output_routing_targets_are_normalised() {
        let mut routing = OutputRouting::default();
        assert_eq!(routing.strip_targets.len(), crate::audio::MIXER_CHANNELS);
        assert_eq!(routing.bus_targets.len(), crate::audio::MIXER_BUSES);
        assert_eq!(routing.send_targets.len(), crate::audio::MIXER_SENDS);
        assert!(routing.all_targets().all(OutputTarget::is_master));
        assert!(routing.used_devices().is_empty());

        routing.strip_targets[0] = OutputTarget {
            device: Some("speakers-3-4".to_owned()),
            mode: OutputLineMode::MonoLeft,
        };
        routing.bus_targets[0] = OutputTarget {
            device: Some("   ".to_owned()),
            mode: OutputLineMode::Stereo,
        };
        routing.send_targets.truncate(1);
        routing.strip_targets.push(OutputTarget::default());
        routing.normalise();
        assert_eq!(routing.strip_targets.len(), crate::audio::MIXER_CHANNELS);
        assert_eq!(routing.bus_targets.len(), crate::audio::MIXER_BUSES);
        assert_eq!(routing.send_targets.len(), crate::audio::MIXER_SENDS);
        assert_eq!(
            routing.strip_targets[0].device.as_deref(),
            Some("speakers-3-4")
        );
        assert_eq!(routing.strip_targets[0].mode, OutputLineMode::MonoLeft);
        assert_eq!(routing.bus_targets[0].device, None);
        assert_eq!(routing.used_devices(), vec!["speakers-3-4".to_owned()]);

        let text = serde_json::to_string(&routing).unwrap();
        let back: OutputRouting = serde_json::from_str(&text).unwrap();
        assert_eq!(back, routing);
    }

    #[test]
    fn version_four_settings_gain_the_three_gtmid_strips_before_the_buses() {
        const OLD_FX: usize = crate::audio::MIXER_GTMID_BASE
            + crate::audio::MIXER_BUSES
            + crate::audio::MIXER_SENDS
            + 1;
        let mut settings = Settings::default();
        settings.mixer_order_version = 4;
        // Recreate the version-4 shape: 57 channels and 74 FX targets.
        settings
            .mixer_strips
            .truncate(crate::audio::MIXER_GTMID_BASE);
        settings
            .mixer_routes
            .truncate(crate::audio::MIXER_GTMID_BASE);
        settings.mixer_fx.truncate(OLD_FX);
        settings.mixer_plugins.truncate(OLD_FX);
        settings.mixer_plugin_bypass.truncate(OLD_FX);

        // Bus 1 / send A / master markers in the old layout.
        settings.mixer_fx[crate::audio::MIXER_GTMID_BASE].eq_on = true;
        settings.mixer_fx[crate::audio::MIXER_GTMID_BASE + crate::audio::MIXER_BUSES].eq_on = true;
        settings.mixer_fx[OLD_FX - 1].eq_on = true;

        settings.sanitise();
        assert_eq!(settings.mixer_order_version, 5);
        assert_eq!(settings.mixer_strips.len(), crate::audio::MIXER_CHANNELS);
        assert_eq!(settings.mixer_fx.len(), crate::audio::MIXER_FX_TARGETS);
        for index in crate::audio::MIXER_GTMID_BASE
            ..crate::audio::MIXER_GTMID_BASE + crate::audio::MIXER_GTMID_LAYERS
        {
            assert_eq!(settings.mixer_fx[index], MixerFxState::default());
            assert!(settings.mixer_plugins[index].is_empty());
            assert!(!settings.mixer_plugin_bypass[index]);
        }
        assert!(
            settings.mixer_fx[crate::audio::MIXER_CHANNELS].eq_on,
            "bus 1 must move up with the GTMID strips"
        );
        assert!(
            settings.mixer_fx[crate::audio::MIXER_CHANNELS + crate::audio::MIXER_BUSES].eq_on,
            "send A must stay after the buses"
        );
        assert!(
            settings.mixer_fx[crate::audio::MIXER_FX_TARGETS - 1].eq_on,
            "the master strip must keep the last slot"
        );
    }

    #[test]
    fn version_four_mixer_presets_gain_the_three_gtmid_strips_before_the_buses() {
        const OLD_FX: usize = crate::audio::MIXER_GTMID_BASE
            + crate::audio::MIXER_BUSES
            + crate::audio::MIXER_SENDS
            + 1;
        let mut preset = MixerPreset::default();
        preset.version = 4;
        preset.strips.truncate(crate::audio::MIXER_GTMID_BASE);
        preset.routes.truncate(crate::audio::MIXER_GTMID_BASE);
        preset.fx.truncate(OLD_FX);
        preset.plugins.truncate(OLD_FX);
        preset.plugin_bypass.truncate(OLD_FX);

        preset.fx[crate::audio::MIXER_GTMID_BASE].eq_on = true;
        preset.fx[crate::audio::MIXER_GTMID_BASE + crate::audio::MIXER_BUSES].eq_on = true;
        preset.fx[OLD_FX - 1].eq_on = true;

        preset.sanitise();
        assert_eq!(preset.version, MIXER_PRESET_VERSION);
        assert_eq!(preset.strips.len(), crate::audio::MIXER_CHANNELS);
        assert_eq!(preset.fx.len(), crate::audio::MIXER_FX_TARGETS);
        for index in crate::audio::MIXER_GTMID_BASE
            ..crate::audio::MIXER_GTMID_BASE + crate::audio::MIXER_GTMID_LAYERS
        {
            assert_eq!(preset.fx[index], MixerFxState::default());
        }
        assert!(preset.fx[crate::audio::MIXER_CHANNELS].eq_on);
        assert!(
            preset.fx[crate::audio::MIXER_CHANNELS + crate::audio::MIXER_BUSES].eq_on,
            "send A must stay after the buses"
        );
        assert!(preset.fx[crate::audio::MIXER_FX_TARGETS - 1].eq_on);
    }
}
