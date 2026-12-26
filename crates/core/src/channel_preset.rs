//! Per-channel effect-chain presets: built-in instrument/drum presets,
//! user presets stored in the config folder and single-preset JSON files.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::audio::{
    MIXER_DRUM_GROUPS, MIXER_GROUP_NAMES, MIXER_GROUPS, MIXER_PLUGIN_SLOTS, MIXER_STRIPS,
};
use crate::settings::{MixerFxState, MixerPluginState, Settings};

/// Version written to channel-preset files and stores.
pub const CHANNEL_PRESET_VERSION: u32 = 1;

/// Name of the internal user-preset file in the config folder.
pub const CHANNEL_PRESET_FILE: &str = "channel-presets.json";

fn default_version() -> u32 {
    CHANNEL_PRESET_VERSION
}

/// The eight factory styles offered for every instrument/drum channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChannelPresetStyle {
    Neutral,
    Warm,
    Bright,
    Soft,
    Punchy,
    Wide,
    Live,
    Clear,
}

impl ChannelPresetStyle {
    pub const ALL: [Self; 8] = [
        Self::Neutral,
        Self::Warm,
        Self::Bright,
        Self::Soft,
        Self::Punchy,
        Self::Wide,
        Self::Live,
        Self::Clear,
    ];

    /// Canonical name stored in preset files.
    pub fn name(self) -> &'static str {
        match self {
            Self::Neutral => "Neutral",
            Self::Warm => "Warm",
            Self::Bright => "Bright",
            Self::Soft => "Soft",
            Self::Punchy => "Punchy",
            Self::Wide => "Wide",
            Self::Live => "Live",
            Self::Clear => "Clear",
        }
    }

    /// Unique message id for the preset-style menu (translated in `locales/`).
    pub fn label(self) -> &'static str {
        match self {
            Self::Neutral => "Preset: Neutral",
            Self::Warm => "Preset: Warm",
            Self::Bright => "Preset: Bright",
            Self::Soft => "Preset: Soft",
            Self::Punchy => "Preset: Punchy",
            Self::Wide => "Preset: Wide",
            Self::Live => "Preset: Live",
            Self::Clear => "Preset: Clear",
        }
    }

    pub fn index(self) -> usize {
        match self {
            Self::Neutral => 0,
            Self::Warm => 1,
            Self::Bright => 2,
            Self::Soft => 3,
            Self::Punchy => 4,
            Self::Wide => 5,
            Self::Live => 6,
            Self::Clear => 7,
        }
    }
}

/// One channel's effects snapshot (EQ, compressor and insert chain) without
/// touching the fader, pan, sends or routing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChannelPreset {
    pub version: u32,
    pub name: String,
    pub fx: MixerFxState,
    pub plugin_bypass: bool,
    pub plugins: Vec<MixerPluginState>,
}

impl Default for ChannelPreset {
    fn default() -> Self {
        Self {
            version: CHANNEL_PRESET_VERSION,
            name: String::new(),
            fx: MixerFxState::default(),
            plugin_bypass: false,
            plugins: Vec::new(),
        }
    }
}

impl ChannelPreset {
    /// Reads and validates a single exported channel preset file.
    pub fn load(path: &Path) -> Result<Self> {
        let text =
            std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        let text = text.trim_start_matches('﻿');
        let value: serde_json::Value =
            serde_json::from_str(text).with_context(|| format!("parsing {}", path.display()))?;
        let Some(object) = value.as_object() else {
            bail!("{} is not a channel preset file", path.display());
        };
        if !object.contains_key("fx") || !object.contains_key("name") {
            bail!("{} is not a channel preset file", path.display());
        }
        if let Some(version) = value.get("version").and_then(serde_json::Value::as_u64)
            && version > u64::from(CHANNEL_PRESET_VERSION)
        {
            bail!(
                "{} was saved by a newer DontreeCrab (version {}, this build reads {})",
                path.display(),
                version,
                CHANNEL_PRESET_VERSION
            );
        }
        let mut preset: Self =
            serde_json::from_value(value).with_context(|| format!("parsing {}", path.display()))?;
        if preset.name.trim().is_empty()
            && let Some(stem) = path.file_stem().and_then(|stem| stem.to_str())
        {
            preset.name = stem.to_owned();
        }
        preset.sanitise();
        if preset.name.is_empty() {
            bail!("{} has no preset name", path.display());
        }
        Ok(preset)
    }

    /// Writes one pretty-printed preset file.
    pub fn save(&self, path: &Path) -> Result<()> {
        let mut copy = self.clone();
        copy.sanitise();
        let text = serde_json::to_string_pretty(&copy)?;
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

    /// Trims the name and every saved effect/plug-in field.
    pub fn sanitise(&mut self) {
        self.version = CHANNEL_PRESET_VERSION;
        self.name = self.name.trim().chars().take(64).collect();
        self.fx.sanitise();
        for plugin in &mut self.plugins {
            plugin.sanitise();
        }
        self.plugins
            .retain(|plugin| !plugin.path.trim().is_empty() || plugin.is_stock());
        self.plugins.truncate(MIXER_PLUGIN_SLOTS);
    }
}

/// Internal user-preset collection stored in `channel-presets.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChannelPresetStore {
    #[serde(default = "default_version")]
    pub version: u32,
    pub presets: Vec<ChannelPreset>,
}

impl Default for ChannelPresetStore {
    fn default() -> Self {
        Self {
            version: CHANNEL_PRESET_VERSION,
            presets: Vec::new(),
        }
    }
}

impl ChannelPresetStore {
    pub fn path() -> Option<PathBuf> {
        Settings::config_dir().map(|dir| dir.join(CHANNEL_PRESET_FILE))
    }

    pub fn load(path: &Path) -> Result<Self> {
        let text =
            std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        let text = text.trim_start_matches('﻿');
        let value: serde_json::Value =
            serde_json::from_str(text).with_context(|| format!("parsing {}", path.display()))?;
        let Some(object) = value.as_object() else {
            bail!("{} is not a channel-preset store", path.display());
        };
        if !object.contains_key("presets") {
            bail!("{} is not a channel-preset store", path.display());
        }
        if let Some(version) = value.get("version").and_then(serde_json::Value::as_u64)
            && version > u64::from(CHANNEL_PRESET_VERSION)
        {
            bail!(
                "{} was saved by a newer DontreeCrab (version {}, this build reads {})",
                path.display(),
                version,
                CHANNEL_PRESET_VERSION
            );
        }
        let mut store: Self =
            serde_json::from_value(value).with_context(|| format!("parsing {}", path.display()))?;
        store.sanitise();
        Ok(store)
    }

    pub fn load_default() -> Self {
        let Some(path) = Self::path() else {
            return Self::default();
        };
        if !path.is_file() {
            return Self::default();
        }
        match Self::load(&path) {
            Ok(store) => store,
            Err(error) => {
                eprintln!("channel presets: {}: {error:#}", path.display());
                Self::default()
            }
        }
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let mut copy = self.clone();
        copy.sanitise();
        let text = serde_json::to_string_pretty(&copy)?;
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

    pub fn save_default(&self) -> Result<()> {
        let path = Self::path().context("no config directory for channel presets")?;
        self.save(&path)
    }

    pub fn sanitise(&mut self) {
        self.version = CHANNEL_PRESET_VERSION;
        let mut cleaned: Vec<ChannelPreset> = Vec::new();
        for mut preset in self.presets.drain(..) {
            preset.sanitise();
            if preset.name.is_empty() {
                continue;
            }
            if let Some(index) = cleaned
                .iter()
                .position(|existing| same_name(&existing.name, &preset.name))
            {
                cleaned[index] = preset;
            } else {
                cleaned.push(preset);
            }
        }
        self.presets = cleaned;
    }

    /// Sorted names for the preset menu.
    pub fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .presets
            .iter()
            .map(|preset| preset.name.clone())
            .collect();
        names.sort_by_key(|name| name.to_lowercase());
        names
    }

    pub fn get(&self, name: &str) -> Option<&ChannelPreset> {
        self.presets
            .iter()
            .find(|preset| same_name(&preset.name, name))
    }

    pub fn upsert(&mut self, preset: ChannelPreset) {
        let mut preset = preset;
        preset.sanitise();
        if preset.name.is_empty() {
            return;
        }
        if let Some(existing) = self
            .presets
            .iter_mut()
            .find(|existing| same_name(&existing.name, &preset.name))
        {
            *existing = preset;
        } else {
            self.presets.push(preset);
        }
        self.version = CHANNEL_PRESET_VERSION;
    }

    pub fn remove(&mut self, name: &str) -> bool {
        let before = self.presets.len();
        self.presets.retain(|preset| !same_name(&preset.name, name));
        self.presets.len() != before
    }
}

fn same_name(left: &str, right: &str) -> bool {
    left.trim().to_lowercase() == right.trim().to_lowercase()
}

struct FactoryProfile {
    bands: [[f32; 3]; 4],
    low_cut: f32,
    high_cut: f32,
    threshold: f32,
    drum: bool,
}

const fn profile(
    freqs: [f32; 4],
    low_cut: f32,
    high_cut: f32,
    threshold: f32,
    drum: bool,
) -> FactoryProfile {
    let q_low = if drum { 0.80 } else { 0.71 };
    let q_mid = if drum { 1.10 } else { 1.00 };
    let q_high = if drum { 0.80 } else { 0.71 };
    FactoryProfile {
        bands: [
            [freqs[0], 0.0, q_low],
            [freqs[1], 0.0, q_mid],
            [freqs[2], 0.0, q_mid],
            [freqs[3], 0.0, q_high],
        ],
        low_cut,
        high_cut,
        threshold,
        drum,
    }
}

/// Frequency centres and baseline compressor level for each mixer channel:
/// 24 instrument groups followed by 13 drum groups.
const FACTORY_PROFILES: [FactoryProfile; MIXER_STRIPS] = [
    profile([100.0, 350.0, 2500.0, 9000.0], 45.0, 14000.0, -18.0, false), // Piano
    profile([110.0, 400.0, 2200.0, 8000.0], 50.0, 13000.0, -18.0, false), // E.Piano
    profile([140.0, 500.0, 3000.0, 10000.0], 60.0, 15000.0, -19.0, false), // Chro
    profile([100.0, 600.0, 3000.0, 8000.0], 35.0, 12000.0, -17.0, false), // Organ
    profile([160.0, 700.0, 2600.0, 8000.0], 70.0, 11000.0, -18.0, false), // Accord
    profile([90.0, 450.0, 2500.0, 10000.0], 35.0, 14000.0, -18.0, false), // Synth
    profile([70.0, 250.0, 1200.0, 4000.0], 30.0, 7500.0, -20.0, false),   // S.Bass
    profile([75.0, 280.0, 1400.0, 4200.0], 30.0, 8000.0, -20.0, false),   // Bass
    profile([110.0, 320.0, 2200.0, 9000.0], 60.0, 13000.0, -17.0, false), // A.Guitar
    profile([110.0, 380.0, 2600.0, 9500.0], 70.0, 14000.0, -18.0, false), // C.Guitar
    profile([120.0, 400.0, 2400.0, 8000.0], 70.0, 12000.0, -18.0, false), // G.Jazz
    profile([130.0, 500.0, 2800.0, 8000.0], 80.0, 11000.0, -20.0, false), // G.Over
    profile([100.0, 600.0, 3200.0, 7500.0], 90.0, 10000.0, -22.0, false), // G.Dist
    profile(
        [260.0, 900.0, 3500.0, 10000.0],
        150.0,
        15000.0,
        -18.0,
        false,
    ), // Violin
    profile([180.0, 700.0, 3200.0, 10000.0], 90.0, 15000.0, -18.0, false), // Strings
    profile([220.0, 800.0, 2800.0, 8000.0], 100.0, 12000.0, -18.0, false), // Choir
    profile([280.0, 900.0, 3500.0, 9000.0], 160.0, 13000.0, -18.0, false), // Trumpet
    profile([180.0, 650.0, 2600.0, 7500.0], 110.0, 12000.0, -18.0, false), // Brass
    profile([160.0, 650.0, 2600.0, 7000.0], 85.0, 12000.0, -18.0, false), // Sax
    profile([220.0, 750.0, 2600.0, 7500.0], 120.0, 12000.0, -18.0, false), // Reed
    profile([280.0, 850.0, 2800.0, 8000.0], 150.0, 12000.0, -18.0, false), // Pipe
    profile([150.0, 500.0, 2400.0, 7500.0], 70.0, 11000.0, -18.0, false), // Ethnic
    profile([120.0, 600.0, 3000.0, 9500.0], 60.0, 14000.0, -18.0, false), // Perc
    profile([120.0, 500.0, 2500.0, 10000.0], 50.0, 15000.0, -18.0, false), // MIDI FX
    profile([65.0, 180.0, 1500.0, 5000.0], 30.0, 8000.0, -22.0, true),    // Kick
    profile([170.0, 500.0, 3000.0, 9000.0], 90.0, 14000.0, -22.0, true),  // Snare
    profile(
        [250.0, 1500.0, 5000.0, 12000.0],
        180.0,
        16000.0,
        -22.0,
        true,
    ), // Hi-hat
    profile([200.0, 600.0, 2800.0, 7000.0], 80.0, 12000.0, -22.0, true),  // H.Tom
    profile([150.0, 450.0, 2400.0, 6500.0], 60.0, 11000.0, -22.0, true),  // M.Tom
    profile([90.0, 350.0, 1800.0, 5500.0], 40.0, 10000.0, -22.0, true),   // F.Tom
    profile([350.0, 1200.0, 3500.0, 9000.0], 250.0, 13000.0, -22.0, true), // Cow
    profile(
        [300.0, 1800.0, 5500.0, 12000.0],
        200.0,
        16000.0,
        -22.0,
        true,
    ), // Cymbal
    profile([180.0, 700.0, 3000.0, 8000.0], 80.0, 12000.0, -22.0, true),  // Conga.B
    profile([220.0, 900.0, 3500.0, 10000.0], 100.0, 14000.0, -22.0, true), // Hand.P
    profile([180.0, 700.0, 3000.0, 9000.0], 80.0, 13000.0, -22.0, true),  // Misc.P
    profile(
        [400.0, 1500.0, 5000.0, 11000.0],
        300.0,
        15000.0,
        -22.0,
        true,
    ), // Ching
    profile(
        [300.0, 1200.0, 4500.0, 10000.0],
        200.0,
        15000.0,
        -22.0,
        true,
    ), // Chap
];

struct StyleSpec {
    style: ChannelPresetStyle,
    gains: [f32; 4],
    low_cut: bool,
    high_cut: bool,
    comp_on: bool,
    threshold_delta: f32,
    attack_ms: f32,
    ratio: f32,
    release_ms: f32,
}

const STYLE_SPECS: [StyleSpec; 8] = [
    StyleSpec {
        style: ChannelPresetStyle::Neutral,
        gains: [0.0, 0.0, 0.0, 0.0],
        low_cut: false,
        high_cut: false,
        comp_on: false,
        threshold_delta: 0.0,
        attack_ms: 5.0,
        ratio: 4.0,
        release_ms: 200.0,
    },
    StyleSpec {
        style: ChannelPresetStyle::Warm,
        gains: [2.0, 1.0, -0.5, -1.5],
        low_cut: true,
        high_cut: false,
        comp_on: true,
        threshold_delta: 0.0,
        attack_ms: 18.0,
        ratio: 2.5,
        release_ms: 190.0,
    },
    StyleSpec {
        style: ChannelPresetStyle::Bright,
        gains: [-0.5, -0.5, 1.5, 2.5],
        low_cut: true,
        high_cut: false,
        comp_on: true,
        threshold_delta: 0.0,
        attack_ms: 8.0,
        ratio: 2.2,
        release_ms: 130.0,
    },
    StyleSpec {
        style: ChannelPresetStyle::Soft,
        gains: [0.5, 1.0, -1.5, -2.5],
        low_cut: false,
        high_cut: true,
        comp_on: true,
        threshold_delta: -3.0,
        attack_ms: 28.0,
        ratio: 2.8,
        release_ms: 260.0,
    },
    StyleSpec {
        style: ChannelPresetStyle::Punchy,
        gains: [2.5, -1.0, 1.0, 0.5],
        low_cut: true,
        high_cut: false,
        comp_on: true,
        threshold_delta: -3.0,
        attack_ms: 6.0,
        ratio: 4.0,
        release_ms: 85.0,
    },
    StyleSpec {
        style: ChannelPresetStyle::Wide,
        gains: [1.0, -1.0, 0.5, 1.5],
        low_cut: true,
        high_cut: false,
        comp_on: true,
        threshold_delta: 1.0,
        attack_ms: 12.0,
        ratio: 2.0,
        release_ms: 220.0,
    },
    StyleSpec {
        style: ChannelPresetStyle::Live,
        gains: [1.2, -0.5, 1.8, 1.2],
        low_cut: true,
        high_cut: false,
        comp_on: true,
        threshold_delta: -2.0,
        attack_ms: 4.0,
        ratio: 3.2,
        release_ms: 115.0,
    },
    StyleSpec {
        style: ChannelPresetStyle::Clear,
        gains: [0.5, -1.8, 2.0, 1.8],
        low_cut: true,
        high_cut: false,
        comp_on: true,
        threshold_delta: -1.0,
        attack_ms: 4.0,
        ratio: 2.5,
        release_ms: 95.0,
    },
];

/// The eight factory presets for a channel strip (0..MIXER_STRIPS).
pub fn built_in_channel_presets(strip: usize) -> [ChannelPreset; 8] {
    std::array::from_fn(|index| build_factory_preset(strip, index))
}

pub fn built_in_channel_preset(strip: usize, style: ChannelPresetStyle) -> ChannelPreset {
    build_factory_preset(strip, style.index())
}

fn build_factory_preset(strip: usize, style_index: usize) -> ChannelPreset {
    let profile = &FACTORY_PROFILES[strip.min(FACTORY_PROFILES.len() - 1)];
    let spec = &STYLE_SPECS[style_index % STYLE_SPECS.len()];
    let bands: Vec<[f32; 3]> = profile
        .bands
        .iter()
        .enumerate()
        .map(|(index, band)| {
            [
                band[0],
                (band[1] + spec.gains[index]).clamp(-12.0, 12.0),
                band[2],
            ]
        })
        .collect();
    let attack_ms = if profile.drum {
        (spec.attack_ms * 0.65).clamp(0.5, 200.0)
    } else {
        spec.attack_ms
    };
    let release_ms = if profile.drum {
        (spec.release_ms * 0.65).clamp(5.0, 2000.0)
    } else {
        spec.release_ms
    };
    let high_cut_freq =
        (profile.high_cut * if spec.high_cut { 0.82 } else { 1.0 }).clamp(20.0, 20_000.0);
    let mut preset = ChannelPreset {
        version: CHANNEL_PRESET_VERSION,
        name: spec.style.name().to_owned(),
        fx: MixerFxState {
            eq_on: true,
            bands,
            low_cut: spec.low_cut,
            low_cut_freq: profile.low_cut,
            high_cut: spec.high_cut,
            high_cut_freq,
            comp_on: spec.comp_on,
            threshold_db: (profile.threshold + spec.threshold_delta).clamp(-60.0, 0.0),
            attack_ms,
            ratio: spec.ratio,
            release_ms,
            sidechain_source: u8::MAX,
            sidechain_mix: 1.0,
        },
        plugin_bypass: false,
        plugins: Vec::new(),
    };
    preset.sanitise();
    preset
}

/// Human-readable English base name of a channel strip for export defaults.
pub fn channel_strip_name(strip: usize) -> &'static str {
    if strip < MIXER_GROUPS {
        MIXER_GROUP_NAMES[strip]
    } else if strip < MIXER_GROUPS + MIXER_DRUM_GROUPS {
        crate::audio::MIXER_DRUM_NAMES[strip - MIXER_GROUPS]
    } else {
        "Channel"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::MixerFxState;

    #[test]
    fn every_instrument_and_drum_strip_has_eight_distinct_factory_presets() {
        assert_eq!(FACTORY_PROFILES.len(), MIXER_STRIPS);
        for strip in 0..MIXER_STRIPS {
            let presets = built_in_channel_presets(strip);
            assert_eq!(presets.len(), 8, "strip {strip}");
            for (style, preset) in ChannelPresetStyle::ALL.into_iter().zip(&presets) {
                assert_eq!(preset.name, style.name());
                assert_eq!(preset.version, CHANNEL_PRESET_VERSION);
                assert!(preset.plugins.is_empty());
                assert!(!preset.plugin_bypass);
                assert!(preset.fx.eq_on);
                assert_eq!(preset.fx.bands.len(), 4);
                assert!(preset.fx.eq_on);
                assert!(preset.fx.low_cut_freq >= 20.0);
                assert!(preset.fx.high_cut_freq >= 20.0);
                assert!(preset.fx.threshold_db >= -60.0 && preset.fx.threshold_db <= 0.0);
                assert!(preset.fx.attack_ms >= 0.1 && preset.fx.attack_ms <= 200.0);
                assert!(preset.fx.ratio >= 1.0 && preset.fx.ratio <= 20.0);
                assert!(
                    preset.fx.release_ms >= 5.0 && preset.fx.release_ms <= 2000.0,
                    "strip {strip} {:?}",
                    style
                );
                for band in &preset.fx.bands {
                    assert!(band[0].is_finite() && band[1].is_finite() && band[2].is_finite());
                    assert!(band[0] >= 20.0 && band[0] <= 20_000.0);
                    assert!(band[1] >= -18.0 && band[1] <= 18.0);
                }
                assert_eq!(preset.fx.comp_on, style != ChannelPresetStyle::Neutral);
            }
            let neutral = &presets[0];
            assert!(neutral.fx.bands.iter().all(|band| band[1] == 0.0));
            assert!(!neutral.fx.low_cut && !neutral.fx.high_cut);
            assert_ne!(presets[1].fx, presets[2].fx);
            assert_ne!(presets[2].fx, presets[3].fx);
            assert_ne!(presets[3].fx, presets[4].fx);
        }
        assert_eq!(channel_strip_name(0), "Piano");
        assert_eq!(channel_strip_name(MIXER_GROUPS), "Kick");
    }

    #[test]
    fn factory_profiles_use_instrument_specific_frequency_centres() {
        let piano = built_in_channel_preset(0, ChannelPresetStyle::Neutral);
        let kick = built_in_channel_preset(MIXER_GROUPS, ChannelPresetStyle::Punchy);
        assert_eq!(piano.fx.bands[0][0], 100.0);
        assert_eq!(kick.fx.bands[0][0], 65.0);
        assert_ne!(piano.fx, kick.fx);
        let piano_warm = built_in_channel_preset(0, ChannelPresetStyle::Warm);
        assert_eq!(piano_warm.fx.bands[0][1], 2.0);
        assert!(piano_warm.fx.low_cut);
        assert!(piano_warm.fx.comp_on);
        assert_eq!(piano_warm.fx.sidechain_source, u8::MAX);
    }

    #[test]
    fn preset_file_round_trips_plugins_and_rejects_wrong_files() {
        let dir = std::env::temp_dir().join(format!(
            "dontreecrab-channel-preset-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let mut preset = built_in_channel_preset(0, ChannelPresetStyle::Warm);
        preset.name = "My Piano".to_owned();
        preset.plugin_bypass = true;
        preset.plugins.push(MixerPluginState {
            path: r"C:VSTTest.dll".to_owned(),
            format: Some("vst2".to_owned()),
            name: Some("Test FX".to_owned()),
            parameters: vec![0.25, 0.75],
            ..MixerPluginState::default()
        });
        preset.plugins.push(MixerPluginState {
            format: Some("stock".to_owned()),
            stock_id: Some("dc-reverb".to_owned()),
            name: Some("DC Reverb".to_owned()),
            parameters: vec![0.5],
            ..MixerPluginState::default()
        });
        let path = dir.join("my-piano.json");
        preset.save(&path).unwrap();
        let back = ChannelPreset::load(&path).unwrap();
        assert_eq!(back, preset);

        let wrong = dir.join("wrong.json");
        std::fs::write(&wrong, r#"{"hello": true}"#).unwrap();
        assert!(ChannelPreset::load(&wrong).is_err());

        let newer = dir.join("newer.json");
        let mut value = serde_json::to_value(&preset).unwrap();
        value["version"] = serde_json::json!(99);
        std::fs::write(&newer, serde_json::to_string(&value).unwrap()).unwrap();
        assert!(ChannelPreset::load(&newer).is_err());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn user_store_upserts_removes_and_round_trips() {
        let dir = std::env::temp_dir().join(format!(
            "dontreecrab-channel-store-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(CHANNEL_PRESET_FILE);
        let mut store = ChannelPresetStore::default();
        let mut first = built_in_channel_preset(0, ChannelPresetStyle::Clear);
        first.name = "My Bright".to_owned();
        store.upsert(first.clone());
        let mut replacement = built_in_channel_preset(1, ChannelPresetStyle::Soft);
        replacement.name = "my bright".to_owned();
        store.upsert(replacement.clone());
        assert_eq!(store.presets.len(), 1);
        assert_eq!(store.get("MY BRIGHT").map(|p| &p.fx), Some(&replacement.fx));

        let mut second = built_in_channel_preset(MIXER_GROUPS, ChannelPresetStyle::Punchy);
        second.name = "Tight Kick".to_owned();
        store.upsert(second);
        store.save(&path).unwrap();
        let mut loaded = ChannelPresetStore::load(&path).unwrap();
        assert_eq!(
            loaded.names(),
            vec!["my bright".to_owned(), "Tight Kick".to_owned()]
        );
        assert!(loaded.remove("tight kick"));
        assert_eq!(loaded.presets.len(), 1);
        assert!(!loaded.remove("missing"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stale_or_sanitised_preset_values_are_clamped() {
        let mut preset = ChannelPreset::default();
        preset.name = "  weird  ".to_owned();
        preset.fx.eq_on = true;
        preset.fx.bands = vec![[f32::NAN, 99.0, 0.0]; 1];
        preset.fx.threshold_db = f32::INFINITY;
        preset.plugins = vec![MixerPluginState::default(); 12];
        preset.sanitise();
        assert_eq!(preset.name, "weird");
        assert_eq!(preset.fx.bands.len(), 4);
        assert_eq!(preset.fx.bands[0][0], 120.0);
        assert_eq!(preset.fx.bands[0][1], 30.0);
        assert_eq!(preset.fx.threshold_db, -20.0);
        assert!(preset.plugins.is_empty());
        let _ = MixerFxState::default();
    }
}
