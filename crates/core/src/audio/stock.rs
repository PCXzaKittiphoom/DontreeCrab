//! Built-in DontreeCrab stock effects.
//!
//! Stock plug-ins are native Rust processors that implement the same
//! [`rustysynth::InsertPlugin`] trait as VST2/VST3 inserts, so they can share
//! the mixer's existing eight insert slots. Their metadata and presets are
//! mirrored as JSON `.dcfx` files in a `stock-plugins` folder under the
//! config directory; the DSP itself is compiled into the application.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use rustysynth::InsertPlugin;
use serde::{Deserialize, Serialize};

/// Format marker stored in `MixerPluginState.format` for stock inserts.
pub const STOCK_FORMAT: &str = "stock";
/// Vendor shown in the plug-in browser and slot editor.
pub const STOCK_VENDOR: &str = "DontreeCrab";
/// Header written into `.dcfx` files.
const STOCK_FILE_FORMAT: &str = "dontreecrab-stock-fx";
const STOCK_FILE_VERSION: u32 = 1;

/// One adjustable parameter of a stock plug-in.
#[derive(Clone, Copy, Debug)]
pub struct StockParam {
    pub id: &'static str,
    pub name: &'static str,
    pub min: f32,
    pub max: f32,
    pub default: f32,
    pub unit: &'static str,
    /// Non-empty for discrete choices; values are option indices.
    pub options: &'static [&'static str],
}

impl StockParam {
    pub fn is_choice(&self) -> bool {
        !self.options.is_empty()
    }

    /// Clamps a value into range, snapping choices to whole indices and
    /// replacing non-finite values with the default.
    pub fn clamp(&self, value: f32) -> f32 {
        if !value.is_finite() {
            return self.default;
        }
        if self.is_choice() {
            value.round().clamp(self.min, self.max)
        } else {
            value.clamp(self.min, self.max)
        }
    }
}

/// A named preset shipped in a stock plug-in's `.dcfx` file.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct StockPresetData {
    pub name: String,
    pub values: Vec<f32>,
}

/// Static preset definition compiled into the registry.
#[derive(Clone, Copy, Debug)]
pub struct StockPresetDef {
    pub name: &'static str,
    pub values: &'static [f32],
}

/// Description of one stock plug-in.
#[derive(Clone, Copy, Debug)]
pub struct StockPluginInfo {
    pub id: &'static str,
    pub name: &'static str,
    pub category: &'static str,
    pub description: &'static str,
    pub params: &'static [StockParam],
    pub presets: &'static [StockPresetDef],
}

/// JSON shape of one `.dcfx` file (one stock plug-in and its presets).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StockFile {
    pub format: String,
    pub version: u32,
    pub id: String,
    pub name: String,
    pub category: String,
    pub description: String,
    pub parameters: Vec<StockParamFile>,
    pub presets: Vec<StockPresetData>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StockParamFile {
    pub id: String,
    pub name: String,
    pub min: f32,
    pub max: f32,
    pub default: f32,
    pub unit: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<String>,
}

const LIMITER_PARAMS: &[StockParam] = &[
    StockParam {
        id: "drive",
        name: "Input Gain",
        min: 0.0,
        max: 24.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "ceiling",
        name: "Ceiling",
        min: -12.0,
        max: 0.0,
        default: -0.3,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "release",
        name: "Release",
        min: 10.0,
        max: 500.0,
        default: 80.0,
        unit: "ms",
        options: &[],
    },
    StockParam {
        id: "attack",
        name: "Attack",
        min: 0.1,
        max: 20.0,
        default: 2.0,
        unit: "ms",
        options: &[],
    },
];

const LIMITER_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Master Safe",
        values: &[0.0, -0.3, 80.0, 2.0],
    },
    StockPresetDef {
        name: "Loud",
        values: &[6.0, -0.1, 120.0, 1.5],
    },
    StockPresetDef {
        name: "Gentle",
        values: &[0.0, -1.0, 200.0, 5.0],
    },
];

const REVERB_PARAMS: &[StockParam] = &[
    StockParam {
        id: "mode",
        name: "Mode",
        min: 0.0,
        max: 2.0,
        default: 0.0,
        unit: "",
        options: &["Hall", "Room", "Plate"],
    },
    StockParam {
        id: "mix",
        name: "Mix",
        min: 0.0,
        max: 100.0,
        default: 25.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "decay",
        name: "Decay",
        min: 0.3,
        max: 8.0,
        default: 2.0,
        unit: "s",
        options: &[],
    },
    StockParam {
        id: "predelay",
        name: "Pre-delay",
        min: 0.0,
        max: 200.0,
        default: 20.0,
        unit: "ms",
        options: &[],
    },
    StockParam {
        id: "damping",
        name: "Damping",
        min: 0.0,
        max: 100.0,
        default: 40.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "width",
        name: "Width",
        min: 0.0,
        max: 100.0,
        default: 80.0,
        unit: "%",
        options: &[],
    },
];

const REVERB_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Hall",
        values: &[0.0, 25.0, 2.5, 25.0, 35.0, 90.0],
    },
    StockPresetDef {
        name: "Room",
        values: &[1.0, 18.0, 0.9, 5.0, 55.0, 70.0],
    },
    StockPresetDef {
        name: "Plate",
        values: &[2.0, 22.0, 1.8, 10.0, 20.0, 100.0],
    },
    StockPresetDef {
        name: "Vocal Space",
        values: &[0.0, 20.0, 1.6, 30.0, 45.0, 85.0],
    },
];

const DELAY_PARAMS: &[StockParam] = &[
    StockParam {
        id: "sync",
        name: "Sync",
        min: 0.0,
        max: 5.0,
        default: 0.0,
        unit: "",
        options: &["Off", "1/4", "1/8", "1/16", "1/4 Dotted", "1/8 Dotted"],
    },
    StockParam {
        id: "time_l",
        name: "Time L",
        min: 1.0,
        max: 2000.0,
        default: 250.0,
        unit: "ms",
        options: &[],
    },
    StockParam {
        id: "time_r",
        name: "Time R",
        min: 1.0,
        max: 2000.0,
        default: 375.0,
        unit: "ms",
        options: &[],
    },
    StockParam {
        id: "feedback",
        name: "Feedback",
        min: 0.0,
        max: 95.0,
        default: 35.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "tone",
        name: "Tone",
        min: 0.0,
        max: 100.0,
        default: 60.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "mix",
        name: "Mix",
        min: 0.0,
        max: 100.0,
        default: 30.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "pingpong",
        name: "Ping-Pong",
        min: 0.0,
        max: 1.0,
        default: 0.0,
        unit: "",
        options: &["Off", "On"],
    },
];

const DELAY_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Slapback",
        values: &[0.0, 90.0, 90.0, 15.0, 70.0, 25.0, 0.0],
    },
    StockPresetDef {
        name: "Stereo 1/4",
        values: &[1.0, 250.0, 375.0, 35.0, 60.0, 30.0, 0.0],
    },
    StockPresetDef {
        name: "Ping-Pong 1/8",
        values: &[2.0, 250.0, 375.0, 45.0, 55.0, 35.0, 1.0],
    },
    StockPresetDef {
        name: "Dub",
        values: &[3.0, 500.0, 750.0, 65.0, 35.0, 40.0, 1.0],
    },
];

const CHORUS_PARAMS: &[StockParam] = &[
    StockParam {
        id: "rate",
        name: "Rate",
        min: 0.05,
        max: 5.0,
        default: 0.6,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "depth",
        name: "Depth",
        min: 0.0,
        max: 100.0,
        default: 45.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "delay",
        name: "Delay",
        min: 2.0,
        max: 30.0,
        default: 12.0,
        unit: "ms",
        options: &[],
    },
    StockParam {
        id: "feedback",
        name: "Feedback",
        min: 0.0,
        max: 80.0,
        default: 10.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "width",
        name: "Width",
        min: 0.0,
        max: 100.0,
        default: 80.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "mix",
        name: "Mix",
        min: 0.0,
        max: 100.0,
        default: 35.0,
        unit: "%",
        options: &[],
    },
];

const CHORUS_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Vocal Chorus",
        values: &[0.5, 40.0, 14.0, 10.0, 85.0, 30.0],
    },
    StockPresetDef {
        name: "Ensemble",
        values: &[0.8, 60.0, 18.0, 20.0, 100.0, 45.0],
    },
    StockPresetDef {
        name: "Subtle",
        values: &[0.3, 25.0, 10.0, 0.0, 60.0, 20.0],
    },
];

const SATURATION_PARAMS: &[StockParam] = &[
    StockParam {
        id: "mode",
        name: "Mode",
        min: 0.0,
        max: 3.0,
        default: 0.0,
        unit: "",
        options: &["Warm", "Tape", "Tube", "Exciter"],
    },
    StockParam {
        id: "drive",
        name: "Drive",
        min: 0.0,
        max: 36.0,
        default: 6.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "mix",
        name: "Mix",
        min: 0.0,
        max: 100.0,
        default: 100.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "output",
        name: "Output",
        min: -18.0,
        max: 6.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "oversample",
        name: "Oversampling",
        min: 0.0,
        max: 2.0,
        default: 0.0,
        unit: "",
        options: &["Off", "2x", "4x"],
    },
];

const SATURATION_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Warm Vocal",
        values: &[0.0, 6.0, 100.0, 0.0, 0.0],
    },
    StockPresetDef {
        name: "Tape Glue",
        values: &[1.0, 10.0, 80.0, -2.0, 0.0],
    },
    StockPresetDef {
        name: "Tube Drive",
        values: &[2.0, 14.0, 100.0, -4.0, 0.0],
    },
    StockPresetDef {
        name: "Air Exciter",
        values: &[3.0, 4.0, 35.0, 0.0, 0.0],
    },
];

const WIDTH_PARAMS: &[StockParam] = &[
    StockParam {
        id: "width",
        name: "Width",
        min: 0.0,
        max: 200.0,
        default: 100.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "bass_mono",
        name: "Mono Bass",
        min: 0.0,
        max: 500.0,
        default: 0.0,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "pan",
        name: "Pan",
        min: -100.0,
        max: 100.0,
        default: 0.0,
        unit: "",
        options: &[],
    },
    StockParam {
        id: "output",
        name: "Output",
        min: -18.0,
        max: 6.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
];

const WIDTH_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Wide",
        values: &[130.0, 0.0, 0.0, 0.0],
    },
    StockPresetDef {
        name: "Mono",
        values: &[0.0, 0.0, 0.0, 0.0],
    },
    StockPresetDef {
        name: "Wide + Tight Bass",
        values: &[140.0, 120.0, 0.0, 0.0],
    },
    StockPresetDef {
        name: "Left Focus",
        values: &[100.0, 0.0, -35.0, 0.0],
    },
];

const COMPRESSOR_PARAMS: &[StockParam] = &[
    StockParam {
        id: "threshold",
        name: "Threshold",
        min: -60.0,
        max: 0.0,
        default: -18.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "ratio",
        name: "Ratio",
        min: 1.0,
        max: 20.0,
        default: 4.0,
        unit: ":1",
        options: &[],
    },
    StockParam {
        id: "attack",
        name: "Attack",
        min: 0.1,
        max: 100.0,
        default: 10.0,
        unit: "ms",
        options: &[],
    },
    StockParam {
        id: "release",
        name: "Release",
        min: 10.0,
        max: 1000.0,
        default: 120.0,
        unit: "ms",
        options: &[],
    },
    StockParam {
        id: "makeup",
        name: "Makeup",
        min: 0.0,
        max: 24.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "mix",
        name: "Mix",
        min: 0.0,
        max: 100.0,
        default: 100.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "sidechain",
        name: "Sidechain",
        min: 0.0,
        max: 1.0,
        default: 0.0,
        unit: "",
        options: &["Off", "On"],
    },
    StockParam {
        id: "sidechain_mix",
        name: "Sidechain Mix",
        min: 0.0,
        max: 100.0,
        default: 100.0,
        unit: "%",
        options: &[],
    },
];
const COMPRESSOR_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Vocal Punch",
        values: &[-20.0, 4.0, 5.0, 90.0, 4.0, 100.0, 0.0, 100.0],
    },
    StockPresetDef {
        name: "Drum Bus",
        values: &[-14.0, 6.0, 15.0, 120.0, 2.0, 100.0, 0.0, 100.0],
    },
    StockPresetDef {
        name: "Gentle Glue",
        values: &[-18.0, 2.0, 30.0, 250.0, 0.0, 100.0, 0.0, 100.0],
    },
    StockPresetDef {
        name: "Parallel",
        values: &[-24.0, 8.0, 10.0, 150.0, 6.0, 50.0, 0.0, 100.0],
    },
    StockPresetDef {
        name: "Sidechain Duck",
        values: &[-18.0, 6.0, 5.0, 120.0, 0.0, 100.0, 1.0, 100.0],
    },
];

const GATE_PARAMS: &[StockParam] = &[
    StockParam {
        id: "threshold",
        name: "Threshold",
        min: -80.0,
        max: 0.0,
        default: -45.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "range",
        name: "Range",
        min: -80.0,
        max: 0.0,
        default: -60.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "attack",
        name: "Attack",
        min: 0.1,
        max: 100.0,
        default: 2.0,
        unit: "ms",
        options: &[],
    },
    StockParam {
        id: "hold",
        name: "Hold",
        min: 0.0,
        max: 1000.0,
        default: 50.0,
        unit: "ms",
        options: &[],
    },
    StockParam {
        id: "release",
        name: "Release",
        min: 10.0,
        max: 2000.0,
        default: 150.0,
        unit: "ms",
        options: &[],
    },
];
const GATE_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Vocal Gate",
        values: &[-45.0, -60.0, 2.0, 50.0, 150.0],
    },
    StockPresetDef {
        name: "Tight Drums",
        values: &[-35.0, -80.0, 0.5, 20.0, 80.0],
    },
    StockPresetDef {
        name: "Soft Noise Floor",
        values: &[-55.0, -30.0, 10.0, 100.0, 300.0],
    },
];

const EXPANDER_PARAMS: &[StockParam] = &[
    StockParam {
        id: "threshold",
        name: "Threshold",
        min: -60.0,
        max: 0.0,
        default: -35.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "ratio",
        name: "Ratio",
        min: 1.0,
        max: 10.0,
        default: 2.0,
        unit: ":1",
        options: &[],
    },
    StockParam {
        id: "attack",
        name: "Attack",
        min: 0.1,
        max: 100.0,
        default: 5.0,
        unit: "ms",
        options: &[],
    },
    StockParam {
        id: "release",
        name: "Release",
        min: 10.0,
        max: 1000.0,
        default: 150.0,
        unit: "ms",
        options: &[],
    },
    StockParam {
        id: "range",
        name: "Range",
        min: -60.0,
        max: 0.0,
        default: -30.0,
        unit: "dB",
        options: &[],
    },
];
const EXPANDER_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Gentle",
        values: &[-40.0, 2.0, 5.0, 150.0, -20.0],
    },
    StockPresetDef {
        name: "Tight",
        values: &[-30.0, 3.0, 2.0, 100.0, -40.0],
    },
    StockPresetDef {
        name: "Noise Reducer",
        values: &[-45.0, 4.0, 10.0, 200.0, -60.0],
    },
];

const DEESSER_PARAMS: &[StockParam] = &[
    StockParam {
        id: "freq",
        name: "Frequency",
        min: 2000.0,
        max: 12000.0,
        default: 6500.0,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "threshold",
        name: "Threshold",
        min: -60.0,
        max: 0.0,
        default: -25.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "ratio",
        name: "Ratio",
        min: 1.0,
        max: 10.0,
        default: 4.0,
        unit: ":1",
        options: &[],
    },
    StockParam {
        id: "attack",
        name: "Attack",
        min: 0.1,
        max: 50.0,
        default: 1.0,
        unit: "ms",
        options: &[],
    },
    StockParam {
        id: "release",
        name: "Release",
        min: 10.0,
        max: 500.0,
        default: 80.0,
        unit: "ms",
        options: &[],
    },
];
const DEESSER_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Vocal Sibilance",
        values: &[6500.0, -25.0, 4.0, 1.0, 80.0],
    },
    StockPresetDef {
        name: "Female Vocal",
        values: &[7500.0, -28.0, 5.0, 1.0, 70.0],
    },
    StockPresetDef {
        name: "Male Vocal",
        values: &[5500.0, -22.0, 3.0, 2.0, 100.0],
    },
    StockPresetDef {
        name: "Harsh Cymbals",
        values: &[9000.0, -20.0, 3.0, 1.0, 60.0],
    },
];

const TRANSIENT_PARAMS: &[StockParam] = &[
    StockParam {
        id: "attack",
        name: "Attack",
        min: -100.0,
        max: 100.0,
        default: 30.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "sustain",
        name: "Sustain",
        min: -100.0,
        max: 100.0,
        default: 0.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "speed",
        name: "Speed",
        min: 0.1,
        max: 20.0,
        default: 3.0,
        unit: "ms",
        options: &[],
    },
    StockParam {
        id: "output",
        name: "Output",
        min: -18.0,
        max: 6.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "mix",
        name: "Mix",
        min: 0.0,
        max: 100.0,
        default: 100.0,
        unit: "%",
        options: &[],
    },
];
const TRANSIENT_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Punchy Drums",
        values: &[50.0, -10.0, 2.0, 0.0, 100.0],
    },
    StockPresetDef {
        name: "Soft Attack",
        values: &[-40.0, 10.0, 5.0, 0.0, 100.0],
    },
    StockPresetDef {
        name: "Sustain Boost",
        values: &[0.0, 40.0, 10.0, 0.0, 100.0],
    },
    StockPresetDef {
        name: "Tight Pluck",
        values: &[60.0, -40.0, 1.5, 0.0, 100.0],
    },
];

const PARAMETRIC_EQ_PARAMS: &[StockParam] = &[
    StockParam {
        id: "low_freq",
        name: "Low Freq",
        min: 40.0,
        max: 500.0,
        default: 120.0,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "low_gain",
        name: "Low Gain",
        min: -18.0,
        max: 18.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "mid_freq",
        name: "Mid Freq",
        min: 200.0,
        max: 8000.0,
        default: 1000.0,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "mid_gain",
        name: "Mid Gain",
        min: -18.0,
        max: 18.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "mid_q",
        name: "Mid Q",
        min: 0.2,
        max: 10.0,
        default: 1.0,
        unit: "",
        options: &[],
    },
    StockParam {
        id: "high_freq",
        name: "High Freq",
        min: 2000.0,
        max: 16000.0,
        default: 8000.0,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "high_gain",
        name: "High Gain",
        min: -18.0,
        max: 18.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "output",
        name: "Output",
        min: -18.0,
        max: 6.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
];
const PARAMETRIC_EQ_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Vocal Clarity",
        values: &[100.0, 0.0, 3000.0, 3.0, 1.0, 8000.0, 2.0, 0.0],
    },
    StockPresetDef {
        name: "Warm",
        values: &[200.0, 2.0, 800.0, 1.0, 0.8, 6000.0, -2.0, 0.0],
    },
    StockPresetDef {
        name: "Telephone",
        values: &[300.0, -12.0, 1500.0, 8.0, 1.5, 3000.0, -12.0, 0.0],
    },
    StockPresetDef {
        name: "Smile",
        values: &[100.0, 4.0, 1000.0, -2.0, 1.0, 8000.0, 4.0, 0.0],
    },
];

const FILTER_PARAMS: &[StockParam] = &[
    StockParam {
        id: "mode",
        name: "Mode",
        min: 0.0,
        max: 2.0,
        default: 0.0,
        unit: "",
        options: &["Low-pass", "High-pass", "Band-pass"],
    },
    StockParam {
        id: "cutoff",
        name: "Cutoff",
        min: 20.0,
        max: 20000.0,
        default: 1000.0,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "resonance",
        name: "Resonance",
        min: 0.1,
        max: 10.0,
        default: 0.707,
        unit: "",
        options: &[],
    },
];
const FILTER_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Low-pass Warmth",
        values: &[0.0, 4500.0, 0.8],
    },
    StockPresetDef {
        name: "High-pass Clean",
        values: &[1.0, 80.0, 0.707],
    },
    StockPresetDef {
        name: "Telephone Band",
        values: &[2.0, 1500.0, 1.2],
    },
    StockPresetDef {
        name: "Resonant Sweep",
        values: &[0.0, 800.0, 5.0],
    },
];

const TILT_EQ_PARAMS: &[StockParam] = &[
    StockParam {
        id: "tilt",
        name: "Tilt",
        min: -100.0,
        max: 100.0,
        default: 0.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "pivot",
        name: "Pivot",
        min: 200.0,
        max: 5000.0,
        default: 1000.0,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "output",
        name: "Output",
        min: -18.0,
        max: 6.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
];
const TILT_EQ_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Bright",
        values: &[40.0, 1000.0, 0.0],
    },
    StockPresetDef {
        name: "Dark",
        values: &[-40.0, 1000.0, 0.0],
    },
    StockPresetDef {
        name: "Vocal Presence",
        values: &[25.0, 1500.0, 0.0],
    },
    StockPresetDef {
        name: "Warm Low End",
        values: &[-30.0, 600.0, 0.0],
    },
];

const FLANGER_PARAMS: &[StockParam] = &[
    StockParam {
        id: "rate",
        name: "Rate",
        min: 0.05,
        max: 5.0,
        default: 0.25,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "depth",
        name: "Depth",
        min: 0.0,
        max: 100.0,
        default: 50.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "delay",
        name: "Delay",
        min: 0.5,
        max: 10.0,
        default: 2.5,
        unit: "ms",
        options: &[],
    },
    StockParam {
        id: "feedback",
        name: "Feedback",
        min: -95.0,
        max: 95.0,
        default: 40.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "mix",
        name: "Mix",
        min: 0.0,
        max: 100.0,
        default: 50.0,
        unit: "%",
        options: &[],
    },
];
const FLANGER_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Classic Flanger",
        values: &[0.25, 50.0, 2.5, 40.0, 50.0],
    },
    StockPresetDef {
        name: "Jet",
        values: &[0.1, 80.0, 5.0, 70.0, 60.0],
    },
    StockPresetDef {
        name: "Subtle",
        values: &[0.3, 30.0, 1.5, 20.0, 35.0],
    },
    StockPresetDef {
        name: "Negative",
        values: &[0.2, 60.0, 3.0, -60.0, 50.0],
    },
];

const PHASER_PARAMS: &[StockParam] = &[
    StockParam {
        id: "rate",
        name: "Rate",
        min: 0.05,
        max: 5.0,
        default: 0.4,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "depth",
        name: "Depth",
        min: 0.0,
        max: 100.0,
        default: 60.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "center",
        name: "Center",
        min: 200.0,
        max: 2000.0,
        default: 800.0,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "feedback",
        name: "Feedback",
        min: -90.0,
        max: 90.0,
        default: 30.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "mix",
        name: "Mix",
        min: 0.0,
        max: 100.0,
        default: 50.0,
        unit: "%",
        options: &[],
    },
];
const PHASER_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Vintage Phaser",
        values: &[0.4, 60.0, 800.0, 30.0, 50.0],
    },
    StockPresetDef {
        name: "Deep Sweep",
        values: &[0.15, 90.0, 500.0, 60.0, 55.0],
    },
    StockPresetDef {
        name: "Subtle",
        values: &[0.5, 35.0, 1200.0, 15.0, 35.0],
    },
    StockPresetDef {
        name: "Negative",
        values: &[0.3, 70.0, 700.0, -50.0, 50.0],
    },
];

const TREMOLO_PARAMS: &[StockParam] = &[
    StockParam {
        id: "rate",
        name: "Rate",
        min: 0.1,
        max: 15.0,
        default: 4.5,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "depth",
        name: "Depth",
        min: 0.0,
        max: 100.0,
        default: 40.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "shape",
        name: "Shape",
        min: 0.0,
        max: 2.0,
        default: 0.0,
        unit: "",
        options: &["Sine", "Triangle", "Square"],
    },
    StockParam {
        id: "phase",
        name: "Stereo Phase",
        min: 0.0,
        max: 180.0,
        default: 0.0,
        unit: "deg",
        options: &[],
    },
    StockParam {
        id: "mix",
        name: "Mix",
        min: 0.0,
        max: 100.0,
        default: 100.0,
        unit: "%",
        options: &[],
    },
];
const TREMOLO_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Gentle Tremolo",
        values: &[4.5, 30.0, 0.0, 0.0, 100.0],
    },
    StockPresetDef {
        name: "Deep Pulse",
        values: &[2.0, 80.0, 0.0, 0.0, 100.0],
    },
    StockPresetDef {
        name: "Chopper",
        values: &[8.0, 100.0, 2.0, 0.0, 100.0],
    },
    StockPresetDef {
        name: "Stereo Wobble",
        values: &[1.5, 60.0, 1.0, 180.0, 100.0],
    },
];

const AUTOPAN_PARAMS: &[StockParam] = &[
    StockParam {
        id: "rate",
        name: "Rate",
        min: 0.05,
        max: 10.0,
        default: 0.5,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "depth",
        name: "Depth",
        min: 0.0,
        max: 100.0,
        default: 70.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "shape",
        name: "Shape",
        min: 0.0,
        max: 1.0,
        default: 0.0,
        unit: "",
        options: &["Sine", "Triangle"],
    },
    StockParam {
        id: "mix",
        name: "Mix",
        min: 0.0,
        max: 100.0,
        default: 100.0,
        unit: "%",
        options: &[],
    },
];
const AUTOPAN_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Slow Pan",
        values: &[0.25, 70.0, 0.0, 100.0],
    },
    StockPresetDef {
        name: "Fast Pan",
        values: &[2.0, 80.0, 0.0, 100.0],
    },
    StockPresetDef {
        name: "Gentle",
        values: &[0.5, 40.0, 0.0, 100.0],
    },
    StockPresetDef {
        name: "Triangle Sweep",
        values: &[1.0, 90.0, 1.0, 100.0],
    },
];

const DISTORTION_PARAMS: &[StockParam] = &[
    StockParam {
        id: "mode",
        name: "Mode",
        min: 0.0,
        max: 2.0,
        default: 0.0,
        unit: "",
        options: &["Overdrive", "Hard Clip", "Foldback"],
    },
    StockParam {
        id: "drive",
        name: "Drive",
        min: 0.0,
        max: 48.0,
        default: 12.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "tone",
        name: "Tone",
        min: 0.0,
        max: 100.0,
        default: 60.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "mix",
        name: "Mix",
        min: 0.0,
        max: 100.0,
        default: 100.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "output",
        name: "Output",
        min: -18.0,
        max: 6.0,
        default: -3.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "oversample",
        name: "Oversampling",
        min: 0.0,
        max: 2.0,
        default: 0.0,
        unit: "",
        options: &["Off", "2x", "4x"],
    },
];
const DISTORTION_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Overdrive",
        values: &[0.0, 12.0, 60.0, 100.0, -3.0, 0.0],
    },
    StockPresetDef {
        name: "Hard Crunch",
        values: &[1.0, 24.0, 50.0, 100.0, -6.0, 0.0],
    },
    StockPresetDef {
        name: "Foldback Lead",
        values: &[2.0, 18.0, 70.0, 100.0, -6.0, 0.0],
    },
    StockPresetDef {
        name: "Subtle Drive",
        values: &[0.0, 6.0, 75.0, 50.0, 0.0, 0.0],
    },
];

const BITCRUSHER_PARAMS: &[StockParam] = &[
    StockParam {
        id: "bits",
        name: "Bits",
        min: 2.0,
        max: 16.0,
        default: 8.0,
        unit: "bit",
        options: &[],
    },
    StockParam {
        id: "downsample",
        name: "Downsample",
        min: 1.0,
        max: 64.0,
        default: 4.0,
        unit: "x",
        options: &[],
    },
    StockParam {
        id: "mix",
        name: "Mix",
        min: 0.0,
        max: 100.0,
        default: 100.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "output",
        name: "Output",
        min: -18.0,
        max: 6.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
];
const BITCRUSHER_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Lo-fi",
        values: &[8.0, 4.0, 100.0, 0.0],
    },
    StockPresetDef {
        name: "Crunchy",
        values: &[6.0, 8.0, 100.0, -2.0],
    },
    StockPresetDef {
        name: "Subtle Grit",
        values: &[12.0, 2.0, 60.0, 0.0],
    },
    StockPresetDef {
        name: "8-bit Retro",
        values: &[5.0, 6.0, 100.0, -3.0],
    },
];

const BASS_ENHANCER_PARAMS: &[StockParam] = &[
    StockParam {
        id: "freq",
        name: "Frequency",
        min: 40.0,
        max: 250.0,
        default: 90.0,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "amount",
        name: "Amount",
        min: 0.0,
        max: 100.0,
        default: 40.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "drive",
        name: "Drive",
        min: 0.0,
        max: 24.0,
        default: 8.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "mix",
        name: "Mix",
        min: 0.0,
        max: 100.0,
        default: 100.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "output",
        name: "Output",
        min: -18.0,
        max: 6.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
];
const BASS_ENHANCER_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Warm Bass",
        values: &[90.0, 35.0, 8.0, 100.0, 0.0],
    },
    StockPresetDef {
        name: "Sub Boost",
        values: &[60.0, 50.0, 12.0, 100.0, 0.0],
    },
    StockPresetDef {
        name: "Tight Kick",
        values: &[120.0, 30.0, 6.0, 100.0, 0.0],
    },
    StockPresetDef {
        name: "Subtle",
        values: &[100.0, 20.0, 6.0, 50.0, 0.0],
    },
];

const GAIN_PHASE_PARAMS: &[StockParam] = &[
    StockParam {
        id: "gain",
        name: "Gain",
        min: -36.0,
        max: 24.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "phase",
        name: "Phase",
        min: 0.0,
        max: 1.0,
        default: 0.0,
        unit: "",
        options: &["Normal", "Invert"],
    },
    StockParam {
        id: "channel",
        name: "Channel",
        min: 0.0,
        max: 3.0,
        default: 0.0,
        unit: "",
        options: &["Stereo", "Mono", "Left", "Right"],
    },
    StockParam {
        id: "swap",
        name: "Swap L/R",
        min: 0.0,
        max: 1.0,
        default: 0.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const GAIN_PHASE_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Unity",
        values: &[0.0, 0.0, 0.0, 0.0],
    },
    StockPresetDef {
        name: "Invert Phase",
        values: &[0.0, 1.0, 0.0, 0.0],
    },
    StockPresetDef {
        name: "Mono Sum",
        values: &[0.0, 0.0, 1.0, 0.0],
    },
    StockPresetDef {
        name: "Left Only",
        values: &[0.0, 0.0, 2.0, 0.0],
    },
    StockPresetDef {
        name: "Swap L/R",
        values: &[0.0, 0.0, 0.0, 1.0],
    },
];

const MONO_MAKER_PARAMS: &[StockParam] = &[
    StockParam {
        id: "freq",
        name: "Frequency",
        min: 20.0,
        max: 500.0,
        default: 120.0,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "amount",
        name: "Amount",
        min: 0.0,
        max: 100.0,
        default: 100.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "output",
        name: "Output",
        min: -18.0,
        max: 6.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
];
const MONO_MAKER_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Mono Bass 120 Hz",
        values: &[120.0, 100.0, 0.0],
    },
    StockPresetDef {
        name: "Tight Low End",
        values: &[200.0, 100.0, 0.0],
    },
    StockPresetDef {
        name: "Gentle 80 Hz",
        values: &[80.0, 70.0, 0.0],
    },
    StockPresetDef {
        name: "Full Mono",
        values: &[500.0, 100.0, 0.0],
    },
];

const MID_SIDE_PARAMS: &[StockParam] = &[
    StockParam {
        id: "mid_gain",
        name: "Mid Gain",
        min: -18.0,
        max: 18.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "side_gain",
        name: "Side Gain",
        min: -18.0,
        max: 18.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "mode",
        name: "Mode",
        min: 0.0,
        max: 2.0,
        default: 0.0,
        unit: "",
        options: &["Stereo", "Mid only", "Side only"],
    },
];
const MID_SIDE_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Wide",
        values: &[0.0, 3.0, 0.0],
    },
    StockPresetDef {
        name: "Narrow",
        values: &[0.0, -6.0, 0.0],
    },
    StockPresetDef {
        name: "Mid Only",
        values: &[0.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Side Only",
        values: &[0.0, 0.0, 2.0],
    },
];

const VOCAL_STRIP_PARAMS: &[StockParam] = &[
    StockParam {
        id: "hpf",
        name: "High-pass",
        min: 40.0,
        max: 300.0,
        default: 100.0,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "presence_freq",
        name: "Presence Freq",
        min: 1500.0,
        max: 6000.0,
        default: 3000.0,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "presence_gain",
        name: "Presence Gain",
        min: -12.0,
        max: 12.0,
        default: 3.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "threshold",
        name: "Threshold",
        min: -48.0,
        max: 0.0,
        default: -18.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "ratio",
        name: "Ratio",
        min: 1.0,
        max: 10.0,
        default: 3.0,
        unit: ":1",
        options: &[],
    },
    StockParam {
        id: "attack",
        name: "Attack",
        min: 0.5,
        max: 50.0,
        default: 5.0,
        unit: "ms",
        options: &[],
    },
    StockParam {
        id: "release",
        name: "Release",
        min: 20.0,
        max: 500.0,
        default: 100.0,
        unit: "ms",
        options: &[],
    },
    StockParam {
        id: "makeup",
        name: "Makeup",
        min: 0.0,
        max: 18.0,
        default: 3.0,
        unit: "dB",
        options: &[],
    },
];
const VOCAL_STRIP_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Lead Vocal",
        values: &[100.0, 3000.0, 3.0, -18.0, 3.0, 5.0, 100.0, 3.0],
    },
    StockPresetDef {
        name: "Soft Ballad",
        values: &[80.0, 2500.0, 2.0, -22.0, 2.5, 10.0, 150.0, 2.0],
    },
    StockPresetDef {
        name: "Bright Pop",
        values: &[120.0, 4000.0, 4.0, -16.0, 4.0, 3.0, 80.0, 4.0],
    },
    StockPresetDef {
        name: "Podcast",
        values: &[80.0, 2000.0, 2.0, -20.0, 3.0, 5.0, 120.0, 2.0],
    },
];

const MAXIMIZER_PARAMS: &[StockParam] = &[
    StockParam {
        id: "input_gain",
        name: "Input Gain",
        min: 0.0,
        max: 24.0,
        default: 6.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "ceiling",
        name: "Ceiling",
        min: -6.0,
        max: 0.0,
        default: -0.3,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "release",
        name: "Release",
        min: 10.0,
        max: 500.0,
        default: 100.0,
        unit: "ms",
        options: &[],
    },
    StockParam {
        id: "clip",
        name: "Soft Clip",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const MAXIMIZER_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Loud Master",
        values: &[8.0, -0.3, 100.0, 1.0],
    },
    StockPresetDef {
        name: "Safe Master",
        values: &[3.0, -0.5, 150.0, 1.0],
    },
    StockPresetDef {
        name: "Punchy",
        values: &[12.0, -0.1, 80.0, 1.0],
    },
    StockPresetDef {
        name: "Clean",
        values: &[4.0, -1.0, 200.0, 0.0],
    },
];

const TAPE_PARAMS: &[StockParam] = &[
    StockParam {
        id: "drive",
        name: "Drive",
        min: 0.0,
        max: 24.0,
        default: 6.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "bias",
        name: "Bias",
        min: 0.0,
        max: 100.0,
        default: 50.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "wow",
        name: "Wow & Flutter",
        min: 0.0,
        max: 100.0,
        default: 20.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "head_bump",
        name: "Head Bump",
        min: 0.0,
        max: 100.0,
        default: 35.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "tone",
        name: "Tone",
        min: 0.0,
        max: 100.0,
        default: 55.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "hiss",
        name: "Hiss",
        min: 0.0,
        max: 100.0,
        default: 0.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "mix",
        name: "Mix",
        min: 0.0,
        max: 100.0,
        default: 100.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "output",
        name: "Output",
        min: -18.0,
        max: 6.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "oversample",
        name: "Oversampling",
        min: 0.0,
        max: 2.0,
        default: 0.0,
        unit: "",
        options: &["Off", "2x", "4x"],
    },
];
const TAPE_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Studio Tape",
        values: &[6.0, 50.0, 15.0, 30.0, 55.0, 0.0, 100.0, 0.0, 0.0],
    },
    StockPresetDef {
        name: "Warm Cassette",
        values: &[10.0, 65.0, 35.0, 45.0, 40.0, 10.0, 100.0, -2.0, 0.0],
    },
    StockPresetDef {
        name: "Hot Tape",
        values: &[16.0, 75.0, 20.0, 25.0, 50.0, 0.0, 100.0, -4.0, 0.0],
    },
    StockPresetDef {
        name: "Lo-fi Wobble",
        values: &[8.0, 50.0, 80.0, 20.0, 30.0, 25.0, 100.0, -2.0, 0.0],
    },
];

const VALVE_PARAMS: &[StockParam] = &[
    StockParam {
        id: "drive",
        name: "Drive",
        min: 0.0,
        max: 36.0,
        default: 12.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "bias",
        name: "Bias",
        min: 0.0,
        max: 100.0,
        default: 50.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "warmth",
        name: "Warmth",
        min: 0.0,
        max: 100.0,
        default: 45.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "presence",
        name: "Presence",
        min: 0.0,
        max: 100.0,
        default: 35.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "output",
        name: "Output",
        min: -18.0,
        max: 6.0,
        default: -3.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "mix",
        name: "Mix",
        min: 0.0,
        max: 100.0,
        default: 100.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "oversample",
        name: "Oversampling",
        min: 0.0,
        max: 2.0,
        default: 0.0,
        unit: "",
        options: &["Off", "2x", "4x"],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const VALVE_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Clean Valve",
        values: &[6.0, 45.0, 35.0, 25.0, -1.0, 100.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Warm Console",
        values: &[12.0, 55.0, 55.0, 30.0, -3.0, 100.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Driven Tube",
        values: &[24.0, 70.0, 50.0, 45.0, -8.0, 100.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Smooth Bass",
        values: &[8.0, 50.0, 65.0, 15.0, -2.0, 100.0, 0.0, 1.0],
    },
];

const OPTO_PARAMS: &[StockParam] = &[
    StockParam {
        id: "peak_reduction",
        name: "Peak Reduction",
        min: 0.0,
        max: 100.0,
        default: 50.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "gain",
        name: "Gain",
        min: 0.0,
        max: 24.0,
        default: 6.0,
        unit: "dB",
        options: &[],
    },
    // Kept at fixed internal values for preset/settings compatibility; the
    // hardware-style faceplate hides these (the real unit has a fixed,
    // program-dependent optical time constant and no sidechain HPF).
    StockParam {
        id: "attack",
        name: "Attack",
        min: 1.0,
        max: 50.0,
        default: 10.0,
        unit: "ms",
        options: &[],
    },
    StockParam {
        id: "release",
        name: "Release",
        min: 50.0,
        max: 2000.0,
        default: 300.0,
        unit: "ms",
        options: &[],
    },
    StockParam {
        id: "sidechain_hpf",
        name: "Sidechain HPF",
        min: 20.0,
        max: 300.0,
        default: 80.0,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "mix",
        name: "Mix",
        min: 0.0,
        max: 100.0,
        default: 100.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "mode",
        name: "Mode",
        min: 0.0,
        max: 1.0,
        default: 0.0,
        unit: "",
        options: &["Compress", "Limit"],
    },
    StockParam {
        id: "emphasis",
        name: "Emphasis",
        min: 0.0,
        max: 1.0,
        default: 0.0,
        unit: "",
        options: &["Flat", "Emphasis"],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const OPTO_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Vocal Leveler",
        values: &[45.0, 8.0, 15.0, 400.0, 90.0, 100.0, 0.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Bass Opto",
        values: &[55.0, 6.0, 20.0, 500.0, 40.0, 100.0, 0.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Gentle Glue",
        values: &[35.0, 4.0, 25.0, 600.0, 120.0, 100.0, 0.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Heavy Squash",
        values: &[80.0, 12.0, 8.0, 250.0, 80.0, 100.0, 1.0, 0.0, 1.0],
    },
];

const FET_PARAMS: &[StockParam] = &[
    StockParam {
        id: "input",
        name: "Input",
        min: 0.0,
        max: 30.0,
        default: 6.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "output",
        name: "Output",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "attack",
        name: "Attack",
        min: 0.1,
        max: 20.0,
        default: 1.5,
        unit: "ms",
        options: &[],
    },
    StockParam {
        id: "release",
        name: "Release",
        min: 20.0,
        max: 1000.0,
        default: 150.0,
        unit: "ms",
        options: &[],
    },
    StockParam {
        id: "ratio",
        name: "Ratio",
        min: 0.0,
        max: 3.0,
        default: 1.0,
        unit: "",
        options: &["4:1", "8:1", "12:1", "20:1"],
    },
    // Hidden legacy parameter: the hardware faceplate has no Mix control.
    StockParam {
        id: "mix",
        name: "Mix",
        min: 0.0,
        max: 100.0,
        default: 100.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "meter",
        name: "Meter",
        min: 0.0,
        max: 3.0,
        default: 0.0,
        unit: "",
        options: &["GR", "+8", "+4", "OFF"],
    },
];
const FET_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Drum Smash",
        values: &[12.0, 0.0, 0.5, 100.0, 3.0, 100.0, 0.0],
    },
    StockPresetDef {
        name: "Vocal Control",
        values: &[6.0, 0.0, 2.0, 120.0, 1.0, 100.0, 0.0],
    },
    StockPresetDef {
        name: "Bass Punch",
        values: &[8.0, 0.0, 3.0, 200.0, 2.0, 100.0, 0.0],
    },
    StockPresetDef {
        name: "Parallel Crush",
        values: &[18.0, 2.0, 0.2, 80.0, 3.0, 50.0, 0.0],
    },
];

const BUS_COMP_PARAMS: &[StockParam] = &[
    StockParam {
        id: "threshold",
        name: "Threshold",
        min: -40.0,
        max: 0.0,
        default: -15.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "ratio",
        name: "Ratio",
        min: 0.0,
        max: 2.0,
        default: 1.0,
        unit: "",
        options: &["2:1", "4:1", "10:1"],
    },
    StockParam {
        id: "attack",
        name: "Attack",
        min: 0.0,
        max: 5.0,
        default: 2.0,
        unit: "",
        options: &["0.1 ms", "0.3 ms", "1 ms", "3 ms", "10 ms", "30 ms"],
    },
    StockParam {
        id: "release",
        name: "Release",
        min: 0.0,
        max: 5.0,
        default: 2.0,
        unit: "",
        options: &["0.1 s", "0.3 s", "0.6 s", "1.2 s", "2.4 s", "Auto"],
    },
    StockParam {
        id: "makeup",
        name: "Makeup",
        min: 0.0,
        max: 18.0,
        default: 3.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "sidechain_hpf",
        name: "Sidechain HPF",
        min: 20.0,
        max: 300.0,
        default: 80.0,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "mix",
        name: "Mix",
        min: 0.0,
        max: 100.0,
        default: 100.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "rate",
        name: "Rate",
        min: 0.0,
        max: 6.0,
        default: 2.0,
        unit: "",
        options: &["1 s", "3 s", "5 s", "10 s", "20 s", "40 s", "60 s"],
    },
    StockParam {
        id: "auto_fade",
        name: "Auto Fade",
        min: 0.0,
        max: 1.0,
        default: 0.0,
        unit: "",
        options: &["Off", "On"],
    },
    StockParam {
        id: "headroom",
        name: "Headroom",
        min: 0.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "in",
        name: "IN",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["OUT", "IN"],
    },
];
const BUS_COMP_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Bus Glue",
        values: &[-15.0, 1.0, 2.0, 2.0, 3.0, 80.0, 100.0, 2.0, 0.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Mix Bus",
        values: &[-12.0, 0.0, 3.0, 5.0, 2.0, 100.0, 100.0, 2.0, 0.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Master Punch",
        values: &[-18.0, 1.0, 1.0, 1.0, 4.0, 60.0, 100.0, 2.0, 0.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Parallel Bus",
        values: &[-20.0, 2.0, 1.0, 2.0, 6.0, 80.0, 50.0, 2.0, 0.0, 0.0, 1.0],
    },
];

const SPRING_PARAMS: &[StockParam] = &[
    StockParam {
        id: "dwell",
        name: "Dwell",
        min: 0.0,
        max: 100.0,
        default: 45.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "decay",
        name: "Decay",
        min: 0.2,
        max: 6.0,
        default: 1.8,
        unit: "s",
        options: &[],
    },
    StockParam {
        id: "tone",
        name: "Tone",
        min: 0.0,
        max: 100.0,
        default: 50.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "mix",
        name: "Mix",
        min: 0.0,
        max: 100.0,
        default: 30.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "output",
        name: "Output",
        min: -18.0,
        max: 6.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "width",
        name: "Width",
        min: 0.0,
        max: 100.0,
        default: 80.0,
        unit: "%",
        options: &[],
    },
];
const SPRING_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Classic Spring",
        values: &[45.0, 1.8, 50.0, 30.0, 0.0, 80.0],
    },
    StockPresetDef {
        name: "Long Tank",
        values: &[55.0, 3.2, 45.0, 35.0, -2.0, 90.0],
    },
    StockPresetDef {
        name: "Bright Spring",
        values: &[40.0, 1.2, 75.0, 25.0, 0.0, 70.0],
    },
    StockPresetDef {
        name: "Dub Spring",
        values: &[70.0, 4.5, 35.0, 45.0, -3.0, 100.0],
    },
];

// ---------------------------------------------------------------------------
// Vintage Pack 2
// ---------------------------------------------------------------------------

const SPACE_ECHO_PARAMS: &[StockParam] = &[
    StockParam {
        id: "input",
        name: "Input",
        min: 0.0,
        max: 100.0,
        default: 50.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "echo_volume",
        name: "Echo Volume",
        min: 0.0,
        max: 100.0,
        default: 60.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "reverb_volume",
        name: "Reverb Volume",
        min: 0.0,
        max: 100.0,
        default: 25.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "repeat_rate",
        name: "Repeat Rate",
        min: 40.0,
        max: 1000.0,
        default: 240.0,
        unit: "ms",
        options: &[],
    },
    StockParam {
        id: "intensity",
        name: "Intensity",
        min: 0.0,
        max: 95.0,
        default: 35.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "bass",
        name: "Bass",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "treble",
        name: "Treble",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "wow",
        name: "Wow & Flutter",
        min: 0.0,
        max: 100.0,
        default: 15.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "age",
        name: "Tape Age",
        min: 0.0,
        max: 100.0,
        default: 20.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "mode",
        name: "Mode",
        min: 0.0,
        max: 7.0,
        default: 6.0,
        unit: "",
        options: &[
            "Head 1",
            "Head 2",
            "Head 3",
            "1+2",
            "1+3",
            "2+3",
            "1+2+3",
            "Reverb Only",
        ],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const SPACE_ECHO_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Classic Echo",
        values: &[
            50.0, 60.0, 25.0, 240.0, 35.0, 0.0, 0.0, 15.0, 20.0, 6.0, 1.0,
        ],
    },
    StockPresetDef {
        name: "Dub Tape",
        values: &[
            65.0, 75.0, 35.0, 420.0, 65.0, -3.0, -2.0, 35.0, 45.0, 5.0, 1.0,
        ],
    },
    StockPresetDef {
        name: "Slapback",
        values: &[45.0, 55.0, 10.0, 110.0, 15.0, 2.0, 3.0, 5.0, 10.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Cosmic Space",
        values: &[
            55.0, 70.0, 50.0, 650.0, 75.0, 4.0, -3.0, 45.0, 35.0, 6.0, 1.0,
        ],
    },
];

const ROTARY_PARAMS: &[StockParam] = &[
    StockParam {
        id: "speed",
        name: "Speed",
        min: 0.0,
        max: 2.0,
        default: 0.0,
        unit: "",
        options: &["Slow", "Fast", "Brake"],
    },
    StockParam {
        id: "ramp",
        name: "Ramp",
        min: 0.2,
        max: 5.0,
        default: 1.0,
        unit: "s",
        options: &[],
    },
    StockParam {
        id: "balance",
        name: "Horn / Drum",
        min: -50.0,
        max: 50.0,
        default: 0.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "drive",
        name: "Drive",
        min: 0.0,
        max: 24.0,
        default: 4.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "distance",
        name: "Mic Distance",
        min: 0.0,
        max: 100.0,
        default: 50.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "mix",
        name: "Mix",
        min: 0.0,
        max: 100.0,
        default: 100.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "output",
        name: "Output",
        min: -18.0,
        max: 6.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const ROTARY_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Slow Gospel",
        values: &[0.0, 1.2, 0.0, 3.0, 50.0, 100.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Fast Rock",
        values: &[1.0, 0.7, 0.0, 10.0, 40.0, 100.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Brake Ballad",
        values: &[2.0, 2.0, -10.0, 2.0, 60.0, 100.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Overdriven Cab",
        values: &[1.0, 0.5, 10.0, 18.0, 35.0, 100.0, -2.0, 1.0],
    },
];

const PLATE_PARAMS: &[StockParam] = &[
    StockParam {
        id: "decay",
        name: "Decay",
        min: 0.5,
        max: 8.0,
        default: 2.8,
        unit: "s",
        options: &[],
    },
    StockParam {
        id: "damping",
        name: "Damping",
        min: 0.0,
        max: 100.0,
        default: 40.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "predelay",
        name: "Pre-Delay",
        min: 0.0,
        max: 150.0,
        default: 20.0,
        unit: "ms",
        options: &[],
    },
    StockParam {
        id: "low_cut",
        name: "Low Cut",
        min: 20.0,
        max: 500.0,
        default: 80.0,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "high_cut",
        name: "High Cut",
        min: 2000.0,
        max: 12000.0,
        default: 8000.0,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "width",
        name: "Width",
        min: 0.0,
        max: 100.0,
        default: 80.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "mix",
        name: "Mix",
        min: 0.0,
        max: 100.0,
        default: 30.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "output",
        name: "Output",
        min: -18.0,
        max: 6.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const PLATE_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Classic Plate",
        values: &[2.8, 40.0, 20.0, 80.0, 8000.0, 80.0, 30.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Vocal Plate",
        values: &[1.8, 55.0, 15.0, 120.0, 6500.0, 70.0, 35.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Drum Plate",
        values: &[1.2, 30.0, 5.0, 60.0, 10000.0, 90.0, 25.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Dark Steel",
        values: &[4.5, 70.0, 35.0, 100.0, 5000.0, 60.0, 35.0, -1.0, 1.0],
    },
];

const VARI_MU_PARAMS: &[StockParam] = &[
    StockParam {
        id: "threshold",
        name: "Threshold",
        min: -40.0,
        max: 0.0,
        default: -18.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "time_constant",
        name: "Time Constant",
        min: 0.0,
        max: 5.0,
        default: 2.0,
        unit: "",
        options: &["TC 1", "TC 2", "TC 3", "TC 4", "TC 5", "TC 6"],
    },
    StockParam {
        id: "link",
        name: "Stereo Link",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Independent", "Linked"],
    },
    StockParam {
        id: "balance",
        name: "Balance",
        min: -100.0,
        max: 100.0,
        default: 0.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "drive",
        name: "Drive",
        min: 0.0,
        max: 24.0,
        default: 4.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "sidechain_hpf",
        name: "Sidechain HPF",
        min: 20.0,
        max: 300.0,
        default: 80.0,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "mix",
        name: "Mix",
        min: 0.0,
        max: 100.0,
        default: 100.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "output",
        name: "Output",
        min: -18.0,
        max: 6.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const VARI_MU_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Glow Glue",
        values: &[-18.0, 2.0, 1.0, 0.0, 4.0, 80.0, 100.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Vocal Level",
        values: &[-22.0, 1.0, 1.0, 0.0, 6.0, 100.0, 100.0, -1.0, 1.0],
    },
    StockPresetDef {
        name: "Drum Room",
        values: &[-14.0, 0.0, 1.0, 0.0, 10.0, 60.0, 100.0, -2.0, 1.0],
    },
    StockPresetDef {
        name: "Dual Mono",
        values: &[-20.0, 3.0, 0.0, -20.0, 3.0, 80.0, 100.0, 0.0, 1.0],
    },
];

const TUBE_EQ_PARAMS: &[StockParam] = &[
    StockParam {
        id: "low_boost",
        name: "Low Boost",
        min: 0.0,
        max: 10.0,
        default: 4.0,
        unit: "",
        options: &[],
    },
    StockParam {
        id: "low_atten",
        name: "Low Atten",
        min: 0.0,
        max: 10.0,
        default: 0.0,
        unit: "",
        options: &[],
    },
    StockParam {
        id: "low_freq",
        name: "Low Frequency",
        min: 0.0,
        max: 3.0,
        default: 2.0,
        unit: "",
        options: &["20 Hz", "30 Hz", "60 Hz", "100 Hz"],
    },
    StockParam {
        id: "high_boost",
        name: "High Boost",
        min: 0.0,
        max: 10.0,
        default: 3.0,
        unit: "",
        options: &[],
    },
    StockParam {
        id: "high_atten",
        name: "High Atten",
        min: 0.0,
        max: 10.0,
        default: 0.0,
        unit: "",
        options: &[],
    },
    StockParam {
        id: "high_freq",
        name: "High Frequency",
        min: 0.0,
        max: 6.0,
        default: 3.0,
        unit: "",
        options: &[
            "3 kHz", "4 kHz", "5 kHz", "8 kHz", "10 kHz", "12 kHz", "16 kHz",
        ],
    },
    StockParam {
        id: "bandwidth",
        name: "Bandwidth",
        min: 0.0,
        max: 10.0,
        default: 5.0,
        unit: "",
        options: &[],
    },
    StockParam {
        id: "atten_sel",
        name: "Atten Select",
        min: 0.0,
        max: 2.0,
        default: 1.0,
        unit: "",
        options: &["5 dB", "10 dB", "20 dB"],
    },
    StockParam {
        id: "in",
        name: "IN",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["OUT", "IN"],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const TUBE_EQ_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Vocal Air",
        values: &[3.0, 0.0, 2.0, 5.0, 0.0, 4.0, 5.0, 1.0, 1.0, 1.0],
    },
    StockPresetDef {
        name: "Bass Warmth",
        values: &[6.0, 0.0, 2.0, 0.0, 2.0, 3.0, 5.0, 1.0, 1.0, 1.0],
    },
    StockPresetDef {
        name: "Kick Punch",
        values: &[7.0, 1.0, 2.0, 4.0, 1.0, 1.0, 4.0, 1.0, 1.0, 1.0],
    },
    StockPresetDef {
        name: "Flat Tube",
        values: &[0.0, 0.0, 2.0, 0.0, 0.0, 3.0, 5.0, 1.0, 1.0, 1.0],
    },
];

const DIMENSION_PARAMS: &[StockParam] = &[
    StockParam {
        id: "mode",
        name: "Dimension Mode",
        min: 0.0,
        max: 4.0,
        default: 1.0,
        unit: "",
        options: &["Off", "1", "2", "3", "4"],
    },
    StockParam {
        id: "bypass",
        name: "Bypass",
        min: 0.0,
        max: 1.0,
        default: 0.0,
        unit: "",
        options: &["Off", "On"],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DIMENSION_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Mode 1 Subtle",
        values: &[1.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Mode 2 Wide",
        values: &[2.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Mode 3 Chorus",
        values: &[3.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Mode 4 Lush",
        values: &[4.0, 0.0, 1.0],
    },
];

// ---------------------------------------------------------------------------
// Vintage Pack 3
// ---------------------------------------------------------------------------

const MASTER_EQ_PARAMS: &[StockParam] = &[
    StockParam {
        id: "low_boost_cut",
        name: "Low Boost / Cut",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "low_freq",
        name: "Low Frequency",
        min: 0.0,
        max: 3.0,
        default: 2.0,
        unit: "",
        options: &["40 Hz", "70 Hz", "100 Hz", "150 Hz"],
    },
    StockParam {
        id: "mid_boost_cut",
        name: "Mid Boost / Cut",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "mid_freq",
        name: "Mid Frequency",
        min: 0.0,
        max: 4.0,
        default: 2.0,
        unit: "",
        options: &["250 Hz", "500 Hz", "1 kHz", "2 kHz", "4 kHz"],
    },
    StockParam {
        id: "mid_q",
        name: "Mid Q",
        min: 0.3,
        max: 2.5,
        default: 0.8,
        unit: "",
        options: &[],
    },
    StockParam {
        id: "high_boost_cut",
        name: "High Boost / Cut",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "high_freq",
        name: "High Frequency",
        min: 0.0,
        max: 4.0,
        default: 2.0,
        unit: "",
        options: &["6 kHz", "8 kHz", "10 kHz", "12 kHz", "16 kHz"],
    },
    StockParam {
        id: "output",
        name: "Output",
        min: -12.0,
        max: 6.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "in",
        name: "IN",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["OUT", "IN"],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const MASTER_EQ_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Master Flat",
        values: &[0.0, 2.0, 0.0, 2.0, 0.8, 0.0, 2.0, 0.0, 1.0, 1.0],
    },
    StockPresetDef {
        name: "Vocal Air",
        values: &[0.0, 2.0, 2.0, 3.0, 0.8, 3.0, 3.0, 0.0, 1.0, 1.0],
    },
    StockPresetDef {
        name: "Low Warmth",
        values: &[3.0, 2.0, 0.0, 2.0, 0.8, -1.0, 2.0, 0.0, 1.0, 1.0],
    },
    StockPresetDef {
        name: "Master Polish",
        values: &[1.5, 1.0, 1.5, 2.0, 0.7, 2.0, 2.0, 0.5, 1.0, 1.0],
    },
];

const DIGITAL_REVERB_PARAMS: &[StockParam] = &[
    StockParam {
        id: "program",
        name: "Program",
        min: 0.0,
        max: 7.0,
        default: 0.0,
        unit: "",
        options: &[
            "Small Hall",
            "Vocal Plate",
            "Large Hall",
            "Chamber",
            "Perc Plate",
            "Rich Hall",
            "Room",
            "Bright Plate",
        ],
    },
    StockParam {
        id: "decay",
        name: "Decay",
        min: 0.3,
        max: 8.0,
        default: 2.2,
        unit: "s",
        options: &[],
    },
    StockParam {
        id: "predelay",
        name: "Pre-Delay",
        min: 0.0,
        max: 150.0,
        default: 20.0,
        unit: "ms",
        options: &[],
    },
    StockParam {
        id: "bass",
        name: "Bass",
        min: 0.0,
        max: 100.0,
        default: 50.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "mid",
        name: "Mid",
        min: 0.0,
        max: 100.0,
        default: 50.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "crossover",
        name: "Cross Over",
        min: 200.0,
        max: 3200.0,
        default: 800.0,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "treble_decay",
        name: "Treble Decay",
        min: 0.0,
        max: 100.0,
        default: 50.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "depth",
        name: "Depth",
        min: 0.0,
        max: 100.0,
        default: 50.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "mix",
        name: "Mix",
        min: 0.0,
        max: 100.0,
        default: 30.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "diffusion",
        name: "Reverb Diffusion",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
    StockParam {
        id: "enhancement",
        name: "Mode Enhancement",
        min: 0.0,
        max: 1.0,
        default: 0.0,
        unit: "",
        options: &["Off", "On"],
    },
    StockParam {
        id: "optimization",
        name: "Decay Optimization",
        min: 0.0,
        max: 1.0,
        default: 0.0,
        unit: "",
        options: &["Off", "On"],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
    StockParam {
        id: "input_trim",
        name: "Input Trim",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "output_trim",
        name: "Output Trim",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
];
const DIGITAL_REVERB_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Hall A",
        values: &[
            0.0, 2.2, 20.0, 50.0, 50.0, 800.0, 50.0, 50.0, 30.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0,
        ],
    },
    StockPresetDef {
        name: "Vocal Plate",
        values: &[
            1.0, 1.6, 15.0, 40.0, 60.0, 500.0, 65.0, 40.0, 35.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0,
        ],
    },
    StockPresetDef {
        name: "Drum Room",
        values: &[
            6.0, 1.2, 5.0, 55.0, 45.0, 400.0, 35.0, 30.0, 25.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0,
        ],
    },
    StockPresetDef {
        name: "Chorus Space",
        values: &[
            7.0, 2.8, 25.0, 50.0, 50.0, 1600.0, 55.0, 70.0, 35.0, 1.0, 1.0, 0.0, 1.0, 0.0, 0.0,
        ],
    },
];

const HARMONIZER_PARAMS: &[StockParam] = &[
    StockParam {
        id: "pitch",
        name: "Pitch",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "",
        options: &[],
    },
    StockParam {
        id: "delay",
        name: "Delay",
        min: 0.0,
        max: 500.0,
        default: 20.0,
        unit: "ms",
        options: &[],
    },
    StockParam {
        id: "feedback",
        name: "Feedback",
        min: 0.0,
        max: 90.0,
        default: 20.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "anti_feedback",
        name: "Anti-Feedback",
        min: 0.0,
        max: 100.0,
        default: 30.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "input",
        name: "Input Level",
        min: 0.0,
        max: 100.0,
        default: 60.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "mix",
        name: "Mix",
        min: 0.0,
        max: 100.0,
        default: 50.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "delay_only",
        name: "Delay Only",
        min: 0.0,
        max: 1.0,
        default: 0.0,
        unit: "",
        options: &["Off", "On"],
    },
    StockParam {
        id: "extra_delay",
        name: "Additional Delay",
        min: 0.0,
        max: 3.0,
        default: 1.0,
        unit: "",
        options: &["7.5 ms", "15 ms", "30 ms", "60 ms"],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const HARMONIZER_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Octave Up",
        values: &[12.0, 15.0, 15.0, 20.0, 60.0, 50.0, 0.0, 1.0, 1.0],
    },
    StockPresetDef {
        name: "Fifth Up",
        values: &[7.0, 20.0, 20.0, 25.0, 60.0, 50.0, 0.0, 1.0, 1.0],
    },
    StockPresetDef {
        name: "Octave Down",
        values: &[-12.0, 10.0, 10.0, 30.0, 60.0, 60.0, 0.0, 1.0, 1.0],
    },
    StockPresetDef {
        name: "Delay Only",
        values: &[0.0, 80.0, 35.0, 30.0, 60.0, 60.0, 1.0, 2.0, 1.0],
    },
];

const DIGITAL_DELAY_PARAMS: &[StockParam] = &[
    StockParam {
        id: "delay",
        name: "Delay Time",
        min: 10.0,
        max: 2000.0,
        default: 320.0,
        unit: "ms",
        options: &[],
    },
    StockParam {
        id: "feedback",
        name: "Feedback",
        min: 0.0,
        max: 95.0,
        default: 35.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "modulation",
        name: "Modulation",
        min: 0.0,
        max: 100.0,
        default: 10.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "mode",
        name: "Mode",
        min: 0.0,
        max: 2.0,
        default: 0.0,
        unit: "",
        options: &["Stereo", "Ping-Pong", "Wide"],
    },
    StockParam {
        id: "high_cut",
        name: "High Cut",
        min: 1000.0,
        max: 12000.0,
        default: 8000.0,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "low_cut",
        name: "Low Cut",
        min: 20.0,
        max: 500.0,
        default: 60.0,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "mix",
        name: "Mix",
        min: 0.0,
        max: 100.0,
        default: 30.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DIGITAL_DELAY_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Clean Digital",
        values: &[320.0, 35.0, 10.0, 0.0, 8000.0, 60.0, 30.0, 1.0],
    },
    StockPresetDef {
        name: "Ping Pong",
        values: &[375.0, 45.0, 15.0, 1.0, 7000.0, 80.0, 35.0, 1.0],
    },
    StockPresetDef {
        name: "Short Slap",
        values: &[120.0, 20.0, 0.0, 0.0, 10000.0, 80.0, 25.0, 1.0],
    },
    StockPresetDef {
        name: "Long Mod",
        values: &[700.0, 60.0, 45.0, 2.0, 6000.0, 100.0, 40.0, 1.0],
    },
];

const CONSOLE_PRE_PARAMS: &[StockParam] = &[
    StockParam {
        id: "input_gain",
        name: "Input Gain",
        min: 0.0,
        max: 60.0,
        default: 30.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "high_gain",
        name: "High Gain",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "mid_gain",
        name: "Mid Gain",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "mid_freq",
        name: "Mid Frequency",
        min: 0.0,
        max: 5.0,
        default: 2.0,
        unit: "",
        options: &[
            "360 Hz", "700 Hz", "1.6 kHz", "3.2 kHz", "4.8 kHz", "7.2 kHz",
        ],
    },
    StockParam {
        id: "low_gain",
        name: "Low Gain",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "low_freq",
        name: "Low Frequency",
        min: 0.0,
        max: 3.0,
        default: 2.0,
        unit: "",
        options: &["35 Hz", "60 Hz", "110 Hz", "220 Hz"],
    },
    StockParam {
        id: "hpf",
        name: "High Pass",
        min: 0.0,
        max: 3.0,
        default: 0.0,
        unit: "",
        options: &["Off", "80 Hz", "160 Hz", "300 Hz"],
    },
    StockParam {
        id: "output",
        name: "Output",
        min: -20.0,
        max: 10.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "eq_in",
        name: "EQ",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Out", "In"],
    },
    StockParam {
        id: "phase",
        name: "Phase",
        min: 0.0,
        max: 1.0,
        default: 0.0,
        unit: "",
        options: &["Normal", "Invert"],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const CONSOLE_PRE_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Console Flat",
        values: &[30.0, 0.0, 0.0, 2.0, 0.0, 2.0, 0.0, 0.0, 1.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Vocal Presence",
        values: &[35.0, 2.0, 3.0, 3.0, 0.0, 2.0, 1.0, -2.0, 1.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Bass DI",
        values: &[28.0, -1.0, 1.0, 1.0, 3.0, 1.0, 0.0, 0.0, 1.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Driven Pre",
        values: &[48.0, 1.0, 2.0, 2.0, 1.0, 2.0, 0.0, -5.0, 1.0, 0.0, 1.0],
    },
];

const VCA_COMP_PARAMS: &[StockParam] = &[
    StockParam {
        id: "threshold",
        name: "Threshold",
        min: -40.0,
        max: 0.0,
        default: -20.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "compression",
        name: "Compression",
        min: 0.0,
        max: 100.0,
        default: 50.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "output",
        name: "Output Gain",
        min: -20.0,
        max: 20.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "meter",
        name: "Meter",
        min: 0.0,
        max: 2.0,
        default: 1.0,
        unit: "",
        options: &["Input", "Output", "Gain Change"],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const VCA_COMP_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Drum Smash",
        values: &[-25.0, 80.0, 4.0, 1.0, 1.0],
    },
    StockPresetDef {
        name: "Vocal Control",
        values: &[-18.0, 50.0, 2.0, 1.0, 1.0],
    },
    StockPresetDef {
        name: "Bass Level",
        values: &[-22.0, 65.0, 3.0, 1.0, 1.0],
    },
    StockPresetDef {
        name: "Gentle Glue",
        values: &[-12.0, 30.0, 1.0, 1.0, 1.0],
    },
];

const BBD_FLANGER_PARAMS: &[StockParam] = &[
    StockParam {
        id: "manual",
        name: "Manual",
        min: 0.0,
        max: 100.0,
        default: 40.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "sweep",
        name: "Sweep",
        min: 0.0,
        max: 100.0,
        default: 50.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "speed",
        name: "Speed",
        min: 0.05,
        max: 5.0,
        default: 0.5,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "mix",
        name: "Mix",
        min: 0.0,
        max: 100.0,
        default: 50.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "regen",
        name: "Regen",
        min: 0.0,
        max: 95.0,
        default: 35.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "mode",
        name: "Mode",
        min: 0.0,
        max: 1.0,
        default: 0.0,
        unit: "",
        options: &["Flanger", "Doubler"],
    },
    StockParam {
        id: "invert",
        name: "Invert",
        min: 0.0,
        max: 1.0,
        default: 0.0,
        unit: "",
        options: &["Off", "On"],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const BBD_FLANGER_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Classic Flange",
        values: &[40.0, 50.0, 0.5, 50.0, 35.0, 0.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Jet Sweep",
        values: &[60.0, 80.0, 0.25, 60.0, 65.0, 0.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Subtle Doubler",
        values: &[30.0, 40.0, 0.2, 45.0, 10.0, 1.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Metallic",
        values: &[50.0, 70.0, 1.2, 55.0, 55.0, 0.0, 1.0, 1.0],
    },
];

const DRAW_MER_GATE_PARAMS: &[StockParam] = &[
    StockParam {
        id: "threshold",
        name: "Threshold",
        min: -60.0,
        max: 0.0,
        default: -30.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "range",
        name: "Range",
        min: -60.0,
        max: 0.0,
        default: -40.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "attack",
        name: "Attack",
        min: 0.1,
        max: 50.0,
        default: 1.0,
        unit: "ms",
        options: &[],
    },
    StockParam {
        id: "hold",
        name: "Hold",
        min: 0.0,
        max: 500.0,
        default: 50.0,
        unit: "ms",
        options: &[],
    },
    StockParam {
        id: "release",
        name: "Decay",
        min: 10.0,
        max: 2000.0,
        default: 200.0,
        unit: "ms",
        options: &[],
    },
    StockParam {
        id: "key_low",
        name: "Key Low",
        min: 20.0,
        max: 500.0,
        default: 80.0,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "key_high",
        name: "Key High",
        min: 500.0,
        max: 12000.0,
        default: 8000.0,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "mode",
        name: "Mode",
        min: 0.0,
        max: 1.0,
        default: 0.0,
        unit: "",
        options: &["Gate", "Duck"],
    },
    StockParam {
        id: "key_listen",
        name: "Key Listen",
        min: 0.0,
        max: 1.0,
        default: 0.0,
        unit: "",
        options: &["Off", "On"],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DRAW_MER_GATE_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Drum Gate",
        values: &[-25.0, -50.0, 0.5, 40.0, 150.0, 60.0, 10000.0, 0.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Vocal Clean",
        values: &[-35.0, -60.0, 2.0, 80.0, 250.0, 100.0, 8000.0, 0.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Duck Music",
        values: &[-20.0, -40.0, 5.0, 100.0, 400.0, 80.0, 6000.0, 1.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Tight Snare",
        values: &[
            -18.0, -60.0, 0.2, 20.0, 100.0, 100.0, 12000.0, 0.0, 0.0, 1.0,
        ],
    },
];

// ---------------------------------------------------------------------------
// Vintage Pack 4
// ---------------------------------------------------------------------------

const DRUM_ECHO_PARAMS: &[StockParam] = &[
    StockParam {
        id: "input",
        name: "Input",
        min: 0.0,
        max: 100.0,
        default: 50.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "swell",
        name: "Length of Swell",
        min: 0.0,
        max: 100.0,
        default: 40.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "volume",
        name: "Volume",
        min: 0.0,
        max: 100.0,
        default: 60.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "bass",
        name: "Bass",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "treble",
        name: "Treble",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "speed",
        name: "Drum Speed",
        min: 40.0,
        max: 200.0,
        default: 100.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "selector",
        name: "Head Selector",
        min: 0.0,
        max: 7.0,
        default: 7.0,
        unit: "",
        options: &[
            "Head 1",
            "Head 2",
            "Head 3",
            "Head 4",
            "1+2",
            "2+3",
            "3+4",
            "All Heads",
        ],
    },
    StockParam {
        id: "reverb",
        name: "Reverb",
        min: 0.0,
        max: 100.0,
        default: 15.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DRUM_ECHO_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Classic Drum Echo",
        values: &[50.0, 40.0, 60.0, 0.0, 0.0, 100.0, 7.0, 15.0, 1.0],
    },
    StockPresetDef {
        name: "Long Swell",
        values: &[55.0, 70.0, 65.0, -2.0, -1.0, 80.0, 6.0, 10.0, 1.0],
    },
    StockPresetDef {
        name: "Short Heads",
        values: &[45.0, 20.0, 55.0, 1.0, 2.0, 140.0, 3.0, 5.0, 1.0],
    },
    StockPresetDef {
        name: "Space Reverb",
        values: &[50.0, 55.0, 60.0, 0.0, 0.0, 100.0, 7.0, 45.0, 1.0],
    },
];

const CASSETTE_PARAMS: &[StockParam] = &[
    StockParam {
        id: "tape_type",
        name: "Tape Type",
        min: 0.0,
        max: 2.0,
        default: 1.0,
        unit: "",
        options: &["Type I", "Type II", "Type IV"],
    },
    StockParam {
        id: "noise_reduction",
        name: "Noise Reduction",
        min: 0.0,
        max: 2.0,
        default: 1.0,
        unit: "",
        options: &["Off", "B", "C"],
    },
    StockParam {
        id: "bias",
        name: "Bias",
        min: 0.0,
        max: 100.0,
        default: 50.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "wow",
        name: "Wow & Flutter",
        min: 0.0,
        max: 100.0,
        default: 15.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "head_bump",
        name: "Head Bump",
        min: 0.0,
        max: 100.0,
        default: 30.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "hiss",
        name: "Hiss",
        min: 0.0,
        max: 100.0,
        default: 10.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "input",
        name: "Input Level",
        min: 0.0,
        max: 100.0,
        default: 60.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "output",
        name: "Output Level",
        min: -18.0,
        max: 6.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "pitch",
        name: "Pitch Control",
        min: -5.0,
        max: 5.0,
        default: 0.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const CASSETTE_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Type II Clean",
        values: &[1.0, 1.0, 50.0, 10.0, 25.0, 5.0, 60.0, 0.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Warm Cassette",
        values: &[0.0, 0.0, 65.0, 35.0, 45.0, 15.0, 65.0, -2.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Metal Studio",
        values: &[2.0, 1.0, 40.0, 5.0, 20.0, 0.0, 60.0, 0.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Lo-fi Wobble",
        values: &[0.0, 0.0, 50.0, 80.0, 20.0, 30.0, 60.0, -3.0, 2.0, 1.0],
    },
];

const GRAPHIC_EQ_FREQS: [f32; 10] = [
    31.0, 63.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
];
const GRAPHIC_EQ_PARAMS: &[StockParam] = &[
    StockParam {
        id: "b31",
        name: "31 Hz",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "b63",
        name: "63 Hz",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "b125",
        name: "125 Hz",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "b250",
        name: "250 Hz",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "b500",
        name: "500 Hz",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "b1k",
        name: "1 kHz",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "b2k",
        name: "2 kHz",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "b4k",
        name: "4 kHz",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "b8k",
        name: "8 kHz",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "b16k",
        name: "16 kHz",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "output",
        name: "Output",
        min: -12.0,
        max: 6.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "in",
        name: "IN",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["OUT", "IN"],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const GRAPHIC_EQ_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Flat",
        values: &[
            0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0,
        ],
    },
    StockPresetDef {
        name: "Vocal Presence",
        values: &[
            -1.0, -1.0, 0.0, 1.0, 2.0, 4.0, 3.0, 2.0, 1.0, 0.0, 0.0, 1.0, 1.0,
        ],
    },
    StockPresetDef {
        name: "Bass Boost",
        values: &[
            5.0, 4.0, 3.0, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, -1.0, 1.0, 1.0,
        ],
    },
    StockPresetDef {
        name: "Smile Curve",
        values: &[
            4.0, 3.0, 2.0, 0.0, -2.0, -2.0, 0.0, 2.0, 3.0, 4.0, 0.0, 1.0, 1.0,
        ],
    },
];

const DIODE_COMP_PARAMS: &[StockParam] = &[
    StockParam {
        id: "threshold",
        name: "Threshold",
        min: -20.0,
        max: 0.0,
        default: -10.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "ratio",
        name: "Compress Ratio",
        min: 0.0,
        max: 4.0,
        default: 2.0,
        unit: "",
        options: &["1.5:1", "2:1", "3:1", "4:1", "6:1"],
    },
    StockParam {
        id: "limit_level",
        name: "Limit Level",
        min: 0.0,
        max: 12.0,
        default: 6.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "limit_recovery",
        name: "Limit Recovery",
        min: 0.0,
        max: 4.0,
        default: 2.0,
        unit: "",
        options: &["100 ms", "200 ms", "400 ms", "800 ms", "Auto"],
    },
    StockParam {
        id: "compress_recovery",
        name: "Compress Recovery",
        min: 0.0,
        max: 5.0,
        default: 2.0,
        unit: "",
        options: &["100 ms", "200 ms", "400 ms", "800 ms", "1.5 s", "Auto"],
    },
    StockParam {
        id: "makeup",
        name: "Gain Make Up",
        min: 0.0,
        max: 20.0,
        default: 6.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "limit_on",
        name: "Limit",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
    StockParam {
        id: "compress_on",
        name: "Compress",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
    StockParam {
        id: "meter",
        name: "Meter",
        min: 0.0,
        max: 1.0,
        default: 0.0,
        unit: "",
        options: &["VU", "GR"],
    },
    StockParam {
        id: "input",
        name: "IN",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["OUT", "IN"],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DIODE_COMP_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Bus Compress",
        values: &[-10.0, 2.0, 6.0, 2.0, 2.0, 6.0, 0.0, 1.0, 0.0, 1.0, 1.0],
    },
    StockPresetDef {
        name: "Limit Peaks",
        values: &[-6.0, 1.0, 3.0, 1.0, 1.0, 4.0, 1.0, 0.0, 0.0, 1.0, 1.0],
    },
    StockPresetDef {
        name: "Both Gentle",
        values: &[-14.0, 1.0, 8.0, 3.0, 3.0, 4.0, 1.0, 1.0, 0.0, 1.0, 1.0],
    },
    StockPresetDef {
        name: "Makeup Push",
        values: &[-12.0, 3.0, 6.0, 2.0, 2.0, 12.0, 1.0, 1.0, 0.0, 1.0, 1.0],
    },
];

const EXCITER_PARAMS: &[StockParam] = &[
    StockParam {
        id: "mode",
        name: "Mode",
        min: 0.0,
        max: 3.0,
        default: 3.0,
        unit: "",
        options: &["BP", "MIX1", "MIX2", "AX"],
    },
    StockParam {
        id: "meter",
        name: "Meter",
        min: 0.0,
        max: 2.0,
        default: 1.0,
        unit: "",
        options: &["IN", "OUT", "AX"],
    },
    StockParam {
        id: "input",
        name: "Input",
        min: -18.0,
        max: 18.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "ax_mix",
        name: "AX Mix",
        min: 0.0,
        max: 10.0,
        default: 5.0,
        unit: "",
        options: &[],
    },
    StockParam {
        id: "output",
        name: "Output",
        min: -18.0,
        max: 18.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "tune",
        name: "Tune",
        min: 1.0,
        max: 8.0,
        default: 3.5,
        unit: "kHz",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const EXCITER_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Vocal Air",
        values: &[3.0, 1.0, 0.0, 5.0, 0.0, 3.5, 1.0],
    },
    StockPresetDef {
        name: "Bright Master",
        values: &[3.0, 1.0, 0.0, 6.0, 0.0, 5.0, 1.0],
    },
    StockPresetDef {
        name: "Subtle Exciter",
        values: &[2.0, 1.0, 0.0, 3.0, 0.0, 3.0, 1.0],
    },
    StockPresetDef {
        name: "Aggressive",
        values: &[3.0, 1.0, 2.0, 8.0, -2.0, 4.0, 1.0],
    },
];

const SUBHARMONIC_PARAMS: &[StockParam] = &[
    StockParam {
        id: "subwoofer",
        name: "Subwoofer",
        min: 0.0,
        max: 100.0,
        default: 50.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "lf_boost",
        name: "LF Boost",
        min: 0.0,
        max: 100.0,
        default: 40.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "subharmonics",
        name: "Subharmonics",
        min: 0.0,
        max: 100.0,
        default: 50.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "freq_low",
        name: "Low Frequency",
        min: 24.0,
        max: 36.0,
        default: 30.0,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "freq_high",
        name: "High Frequency",
        min: 36.0,
        max: 56.0,
        default: 46.0,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "crossover",
        name: "Crossover",
        min: 50.0,
        max: 120.0,
        default: 80.0,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "bypass",
        name: "Bypass",
        min: 0.0,
        max: 1.0,
        default: 0.0,
        unit: "",
        options: &["Off", "On"],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const SUBHARMONIC_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Deep Sub",
        values: &[55.0, 40.0, 55.0, 30.0, 46.0, 80.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Tight Bass",
        values: &[40.0, 25.0, 35.0, 32.0, 48.0, 100.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Heavy Woofer",
        values: &[70.0, 60.0, 75.0, 28.0, 44.0, 70.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Subtle",
        values: &[30.0, 20.0, 25.0, 30.0, 46.0, 90.0, 0.0, 1.0],
    },
];

const TRANSIENT_DESIGNER_PARAMS: &[StockParam] = &[
    StockParam {
        id: "attack",
        name: "Attack",
        min: -15.0,
        max: 15.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "sustain",
        name: "Sustain",
        min: -24.0,
        max: 24.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "output",
        name: "Output",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "link",
        name: "Link",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const TRANSIENT_DESIGNER_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Punch Drums",
        values: &[6.0, 4.0, 0.0, 1.0, 1.0],
    },
    StockPresetDef {
        name: "Tight Snare",
        values: &[4.0, -3.0, 0.0, 1.0, 1.0],
    },
    StockPresetDef {
        name: "Soft Keys",
        values: &[-3.0, 5.0, 0.0, 1.0, 1.0],
    },
    StockPresetDef {
        name: "Room Control",
        values: &[2.0, -6.0, 0.0, 1.0, 1.0],
    },
];

const OMNIPRESSOR_PARAMS: &[StockParam] = &[
    StockParam {
        id: "threshold",
        name: "Threshold",
        min: -40.0,
        max: 0.0,
        default: -18.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "attack",
        name: "Attack Time",
        min: 0.1,
        max: 100.0,
        default: 5.0,
        unit: "ms",
        options: &[],
    },
    StockParam {
        id: "release",
        name: "Release Time",
        min: 1.0,
        max: 1000.0,
        default: 100.0,
        unit: "ms",
        options: &[],
    },
    StockParam {
        id: "function",
        name: "Function",
        min: -100.0,
        max: 100.0,
        default: 50.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "atten_limit",
        name: "Atten Limit",
        min: 0.0,
        max: 30.0,
        default: 20.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "gain_limit",
        name: "Gain Limit",
        min: 0.0,
        max: 30.0,
        default: 10.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "input",
        name: "Input",
        min: -24.0,
        max: 24.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "output",
        name: "Output",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "bass_cut",
        name: "Bass Cut",
        min: 0.0,
        max: 100.0,
        default: 20.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "mix",
        name: "Mix",
        min: 0.0,
        max: 100.0,
        default: 100.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "link",
        name: "Link",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
    StockParam {
        id: "in",
        name: "Line",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Out", "In"],
    },
];
const OMNIPRESSOR_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Glue Comp",
        values: &[
            -18.0, 5.0, 100.0, 60.0, 20.0, 10.0, 0.0, 0.0, 20.0, 100.0, 1.0, 1.0, 1.0,
        ],
    },
    StockPresetDef {
        name: "Expand Drums",
        values: &[
            -15.0, 2.0, 80.0, -40.0, 20.0, 15.0, 0.0, 0.0, 10.0, 100.0, 1.0, 1.0, 1.0,
        ],
    },
    StockPresetDef {
        name: "Limit Peaks",
        values: &[
            -10.0, 0.5, 50.0, 100.0, 30.0, 0.0, 0.0, 0.0, 0.0, 100.0, 1.0, 1.0, 1.0,
        ],
    },
    StockPresetDef {
        name: "Gate Chop",
        values: &[
            -25.0, 1.0, 60.0, 100.0, 30.0, 0.0, 0.0, 0.0, 0.0, 100.0, 1.0, 1.0, 1.0,
        ],
    },
];

// ---------------------------------------------------------------------------
// DCS Studio Pack 1
// ---------------------------------------------------------------------------

const DCS_MULTIBAND_COMP_PARAMS: &[StockParam] = &[
    StockParam {
        id: "xover1",
        name: "X-Over 1",
        min: 40.0,
        max: 400.0,
        default: 150.0,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "xover2",
        name: "X-Over 2",
        min: 200.0,
        max: 2000.0,
        default: 600.0,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "xover3",
        name: "X-Over 3",
        min: 1000.0,
        max: 8000.0,
        default: 3000.0,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "attack",
        name: "Attack",
        min: 0.1,
        max: 100.0,
        default: 10.0,
        unit: "ms",
        options: &[],
    },
    StockParam {
        id: "release",
        name: "Release",
        min: 20.0,
        max: 1000.0,
        default: 150.0,
        unit: "ms",
        options: &[],
    },
    StockParam {
        id: "output",
        name: "Output",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
    StockParam {
        id: "b0_threshold",
        name: "Low Threshold",
        min: -48.0,
        max: 0.0,
        default: -18.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "b0_ratio",
        name: "Low Ratio",
        min: 1.0,
        max: 10.0,
        default: 3.0,
        unit: ":1",
        options: &[],
    },
    StockParam {
        id: "b0_makeup",
        name: "Low Makeup",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "b0_solo",
        name: "Low Solo",
        min: 0.0,
        max: 1.0,
        default: 0.0,
        unit: "",
        options: &["Off", "On"],
    },
    StockParam {
        id: "b0_bypass",
        name: "Low Bypass",
        min: 0.0,
        max: 1.0,
        default: 0.0,
        unit: "",
        options: &["Off", "On"],
    },
    StockParam {
        id: "b1_threshold",
        name: "Low-Mid Threshold",
        min: -48.0,
        max: 0.0,
        default: -18.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "b1_ratio",
        name: "Low-Mid Ratio",
        min: 1.0,
        max: 10.0,
        default: 3.0,
        unit: ":1",
        options: &[],
    },
    StockParam {
        id: "b1_makeup",
        name: "Low-Mid Makeup",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "b1_solo",
        name: "Low-Mid Solo",
        min: 0.0,
        max: 1.0,
        default: 0.0,
        unit: "",
        options: &["Off", "On"],
    },
    StockParam {
        id: "b1_bypass",
        name: "Low-Mid Bypass",
        min: 0.0,
        max: 1.0,
        default: 0.0,
        unit: "",
        options: &["Off", "On"],
    },
    StockParam {
        id: "b2_threshold",
        name: "High-Mid Threshold",
        min: -48.0,
        max: 0.0,
        default: -18.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "b2_ratio",
        name: "High-Mid Ratio",
        min: 1.0,
        max: 10.0,
        default: 3.0,
        unit: ":1",
        options: &[],
    },
    StockParam {
        id: "b2_makeup",
        name: "High-Mid Makeup",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "b2_solo",
        name: "High-Mid Solo",
        min: 0.0,
        max: 1.0,
        default: 0.0,
        unit: "",
        options: &["Off", "On"],
    },
    StockParam {
        id: "b2_bypass",
        name: "High-Mid Bypass",
        min: 0.0,
        max: 1.0,
        default: 0.0,
        unit: "",
        options: &["Off", "On"],
    },
    StockParam {
        id: "b3_threshold",
        name: "High Threshold",
        min: -48.0,
        max: 0.0,
        default: -18.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "b3_ratio",
        name: "High Ratio",
        min: 1.0,
        max: 10.0,
        default: 3.0,
        unit: ":1",
        options: &[],
    },
    StockParam {
        id: "b3_makeup",
        name: "High Makeup",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "b3_solo",
        name: "High Solo",
        min: 0.0,
        max: 1.0,
        default: 0.0,
        unit: "",
        options: &["Off", "On"],
    },
    StockParam {
        id: "b3_bypass",
        name: "High Bypass",
        min: 0.0,
        max: 1.0,
        default: 0.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DCS_MULTIBAND_COMP_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Bus Glue",
        values: &[
            150.0, 600.0, 3000.0, 20.0, 180.0, 0.0, 1.0, -22.0, 2.5, 1.0, 0.0, 0.0, -20.0, 2.5,
            0.0, 0.0, 0.0, -18.0, 2.5, 0.0, 0.0, 0.0, -16.0, 2.0, 0.0, 0.0, 0.0,
        ],
    },
    StockPresetDef {
        name: "Master Punch",
        values: &[
            120.0, 500.0, 2500.0, 10.0, 120.0, 1.0, 1.0, -20.0, 3.0, 1.0, 0.0, 0.0, -18.0, 3.0,
            1.0, 0.0, 0.0, -16.0, 3.0, 0.0, 0.0, 0.0, -14.0, 2.5, 1.0, 0.0, 0.0,
        ],
    },
    StockPresetDef {
        name: "Gentle Glue",
        values: &[
            160.0, 700.0, 3200.0, 30.0, 250.0, 0.0, 1.0, -26.0, 2.0, 0.0, 0.0, 0.0, -24.0, 2.0,
            0.0, 0.0, 0.0, -22.0, 2.0, 0.0, 0.0, 0.0, -20.0, 2.0, 0.0, 0.0, 0.0,
        ],
    },
    StockPresetDef {
        name: "Solo Low",
        values: &[
            150.0, 600.0, 3000.0, 10.0, 150.0, 0.0, 1.0, -18.0, 3.0, 0.0, 1.0, 0.0, -18.0, 3.0,
            0.0, 0.0, 1.0, -18.0, 3.0, 0.0, 0.0, 1.0, -18.0, 3.0, 0.0, 0.0, 1.0,
        ],
    },
];

const DCS_DYNAMIC_EQ_PARAMS: &[StockParam] = &[
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
    StockParam {
        id: "output",
        name: "Output",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "b0_freq",
        name: "Low Freq",
        min: 20.0,
        max: 20000.0,
        default: 80.0,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "b0_gain",
        name: "Low Gain",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "b0_threshold",
        name: "Low Threshold",
        min: -48.0,
        max: 0.0,
        default: -24.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "b0_ratio",
        name: "Low Ratio",
        min: 1.0,
        max: 10.0,
        default: 3.0,
        unit: ":1",
        options: &[],
    },
    StockParam {
        id: "b0_q",
        name: "Low Q",
        min: 0.3,
        max: 8.0,
        default: 1.2,
        unit: "",
        options: &[],
    },
    StockParam {
        id: "b0_bypass",
        name: "Low Bypass",
        min: 0.0,
        max: 1.0,
        default: 0.0,
        unit: "",
        options: &["Off", "On"],
    },
    StockParam {
        id: "b1_freq",
        name: "Low-Mid Freq",
        min: 20.0,
        max: 20000.0,
        default: 250.0,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "b1_gain",
        name: "Low-Mid Gain",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "b1_threshold",
        name: "Low-Mid Threshold",
        min: -48.0,
        max: 0.0,
        default: -24.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "b1_ratio",
        name: "Low-Mid Ratio",
        min: 1.0,
        max: 10.0,
        default: 3.0,
        unit: ":1",
        options: &[],
    },
    StockParam {
        id: "b1_q",
        name: "Low-Mid Q",
        min: 0.3,
        max: 8.0,
        default: 1.2,
        unit: "",
        options: &[],
    },
    StockParam {
        id: "b1_bypass",
        name: "Low-Mid Bypass",
        min: 0.0,
        max: 1.0,
        default: 0.0,
        unit: "",
        options: &["Off", "On"],
    },
    StockParam {
        id: "b2_freq",
        name: "High-Mid Freq",
        min: 20.0,
        max: 20000.0,
        default: 2000.0,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "b2_gain",
        name: "High-Mid Gain",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "b2_threshold",
        name: "High-Mid Threshold",
        min: -48.0,
        max: 0.0,
        default: -24.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "b2_ratio",
        name: "High-Mid Ratio",
        min: 1.0,
        max: 10.0,
        default: 3.0,
        unit: ":1",
        options: &[],
    },
    StockParam {
        id: "b2_q",
        name: "High-Mid Q",
        min: 0.3,
        max: 8.0,
        default: 1.2,
        unit: "",
        options: &[],
    },
    StockParam {
        id: "b2_bypass",
        name: "High-Mid Bypass",
        min: 0.0,
        max: 1.0,
        default: 0.0,
        unit: "",
        options: &["Off", "On"],
    },
    StockParam {
        id: "b3_freq",
        name: "High Freq",
        min: 20.0,
        max: 20000.0,
        default: 8000.0,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "b3_gain",
        name: "High Gain",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "b3_threshold",
        name: "High Threshold",
        min: -48.0,
        max: 0.0,
        default: -24.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "b3_ratio",
        name: "High Ratio",
        min: 1.0,
        max: 10.0,
        default: 3.0,
        unit: ":1",
        options: &[],
    },
    StockParam {
        id: "b3_q",
        name: "High Q",
        min: 0.3,
        max: 8.0,
        default: 1.2,
        unit: "",
        options: &[],
    },
    StockParam {
        id: "b3_bypass",
        name: "High Bypass",
        min: 0.0,
        max: 1.0,
        default: 0.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DCS_DYNAMIC_EQ_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Vocal De-Mud",
        values: &[
            1.0, 0.0, 250.0, 4.0, -28.0, 4.0, 1.4, 0.0, 500.0, -3.0, -26.0, 4.0, 1.2, 0.0, 2500.0,
            2.0, -24.0, 3.0, 1.0, 0.0, 8000.0, 0.0, -24.0, 3.0, 1.2, 0.0,
        ],
    },
    StockPresetDef {
        name: "Bass Control",
        values: &[
            1.0, 0.0, 80.0, 4.0, -24.0, 4.0, 1.2, 0.0, 180.0, -3.0, -22.0, 4.0, 1.2, 0.0, 1000.0,
            0.0, -24.0, 3.0, 1.2, 0.0, 8000.0, 0.0, -24.0, 3.0, 1.2, 0.0,
        ],
    },
    StockPresetDef {
        name: "Air Lift",
        values: &[
            1.0, 0.0, 80.0, 0.0, -24.0, 3.0, 1.2, 0.0, 250.0, 0.0, -24.0, 3.0, 1.2, 0.0, 3000.0,
            0.0, -24.0, 3.0, 1.2, 0.0, 10000.0, 4.0, -30.0, 3.0, 0.9, 0.0,
        ],
    },
    StockPresetDef {
        name: "Gentle Tame",
        values: &[
            1.0, 0.0, 120.0, -2.0, -20.0, 2.5, 1.2, 0.0, 400.0, -2.0, -20.0, 2.5, 1.2, 0.0, 2000.0,
            -3.0, -20.0, 2.5, 1.2, 0.0, 8000.0, -3.0, -20.0, 2.5, 1.2, 0.0,
        ],
    },
];

const DCS_TRUEPEAK_PARAMS: &[StockParam] = &[
    StockParam {
        id: "input",
        name: "Input Gain",
        min: -6.0,
        max: 24.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "ceiling",
        name: "Ceiling",
        min: -6.0,
        max: 0.0,
        default: -0.1,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "release",
        name: "Release",
        min: 10.0,
        max: 500.0,
        default: 80.0,
        unit: "ms",
        options: &[],
    },
    StockParam {
        id: "lookahead",
        name: "Lookahead",
        min: 0.1,
        max: 10.0,
        default: 2.0,
        unit: "ms",
        options: &[],
    },
    StockParam {
        id: "output",
        name: "Output",
        min: -6.0,
        max: 6.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DCS_TRUEPEAK_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Streaming Safe",
        values: &[0.0, -1.0, 120.0, 3.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Loud Master",
        values: &[6.0, -0.1, 60.0, 1.5, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Gentle Peak",
        values: &[0.0, -0.3, 250.0, 5.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Hot Push",
        values: &[12.0, -0.1, 40.0, 1.0, 0.0, 1.0],
    },
];

const DCS_DEESSER_PRO_PARAMS: &[StockParam] = &[
    StockParam {
        id: "freq",
        name: "Frequency",
        min: 3000.0,
        max: 12000.0,
        default: 7000.0,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "q",
        name: "Q",
        min: 0.5,
        max: 6.0,
        default: 1.5,
        unit: "",
        options: &[],
    },
    StockParam {
        id: "threshold",
        name: "Threshold",
        min: -48.0,
        max: 0.0,
        default: -24.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "ratio",
        name: "Ratio",
        min: 1.0,
        max: 12.0,
        default: 4.0,
        unit: ":1",
        options: &[],
    },
    StockParam {
        id: "range",
        name: "Range",
        min: 0.0,
        max: 18.0,
        default: 12.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "attack",
        name: "Attack",
        min: 0.1,
        max: 10.0,
        default: 0.5,
        unit: "ms",
        options: &[],
    },
    StockParam {
        id: "release",
        name: "Release",
        min: 10.0,
        max: 300.0,
        default: 60.0,
        unit: "ms",
        options: &[],
    },
    StockParam {
        id: "output",
        name: "Output",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DCS_DEESSER_PRO_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Vocal Sibilance",
        values: &[7000.0, 1.5, -26.0, 5.0, 12.0, 0.5, 60.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Harsh 5k",
        values: &[5000.0, 2.0, -24.0, 4.0, 10.0, 0.3, 50.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Cymbal Tame",
        values: &[9000.0, 1.2, -20.0, 3.0, 8.0, 0.8, 80.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Heavy De-Ess",
        values: &[6500.0, 1.8, -30.0, 8.0, 18.0, 0.3, 40.0, 0.0, 1.0],
    },
];

const DCS_CHANNEL_STRIP_PARAMS: &[StockParam] = &[
    StockParam {
        id: "preamp",
        name: "Preamp",
        min: 0.0,
        max: 36.0,
        default: 12.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "hpf",
        name: "HPF",
        min: 20.0,
        max: 300.0,
        default: 80.0,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "low_freq",
        name: "Low Freq",
        min: 40.0,
        max: 300.0,
        default: 100.0,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "low_gain",
        name: "Low Gain",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "mid_freq",
        name: "Mid Freq",
        min: 200.0,
        max: 5000.0,
        default: 1000.0,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "mid_gain",
        name: "Mid Gain",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "mid_q",
        name: "Mid Q",
        min: 0.3,
        max: 4.0,
        default: 1.0,
        unit: "",
        options: &[],
    },
    StockParam {
        id: "high_freq",
        name: "High Freq",
        min: 2000.0,
        max: 12000.0,
        default: 8000.0,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "high_gain",
        name: "High Gain",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "comp_threshold",
        name: "Comp Threshold",
        min: -48.0,
        max: 0.0,
        default: -18.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "comp_ratio",
        name: "Comp Ratio",
        min: 1.0,
        max: 12.0,
        default: 4.0,
        unit: ":1",
        options: &[],
    },
    StockParam {
        id: "comp_attack",
        name: "Comp Attack",
        min: 0.1,
        max: 100.0,
        default: 10.0,
        unit: "ms",
        options: &[],
    },
    StockParam {
        id: "comp_release",
        name: "Comp Release",
        min: 20.0,
        max: 1000.0,
        default: 120.0,
        unit: "ms",
        options: &[],
    },
    StockParam {
        id: "comp_makeup",
        name: "Comp Makeup",
        min: 0.0,
        max: 24.0,
        default: 6.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "gate_threshold",
        name: "Gate Threshold",
        min: -80.0,
        max: -10.0,
        default: -45.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "gate_range",
        name: "Gate Range",
        min: 0.0,
        max: 80.0,
        default: 40.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "gate_attack",
        name: "Gate Attack",
        min: 0.1,
        max: 50.0,
        default: 1.0,
        unit: "ms",
        options: &[],
    },
    StockParam {
        id: "gate_release",
        name: "Gate Release",
        min: 20.0,
        max: 1000.0,
        default: 150.0,
        unit: "ms",
        options: &[],
    },
    StockParam {
        id: "eq_on",
        name: "EQ",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
    StockParam {
        id: "comp_on",
        name: "Compressor",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
    StockParam {
        id: "gate_on",
        name: "Gate",
        min: 0.0,
        max: 1.0,
        default: 0.0,
        unit: "",
        options: &["Off", "On"],
    },
    StockParam {
        id: "output",
        name: "Output",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DCS_CHANNEL_STRIP_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Vocal Channel",
        values: &[
            18.0, 90.0, 120.0, -1.0, 1200.0, 2.0, 1.2, 9000.0, 1.0, -22.0, 3.5, 8.0, 120.0, 6.0,
            -45.0, 40.0, 1.0, 150.0, 1.0, 1.0, 0.0, 0.0, 1.0,
        ],
    },
    StockPresetDef {
        name: "Kick Channel",
        values: &[
            12.0, 40.0, 80.0, 3.0, 400.0, -2.0, 1.0, 6000.0, 0.0, -18.0, 4.0, 15.0, 100.0, 5.0,
            -40.0, 50.0, 0.5, 120.0, 1.0, 1.0, 1.0, 0.0, 1.0,
        ],
    },
    StockPresetDef {
        name: "Snare Channel",
        values: &[
            15.0, 80.0, 200.0, 2.0, 1800.0, 3.0, 1.0, 8000.0, 2.0, -20.0, 4.0, 5.0, 100.0, 6.0,
            -42.0, 45.0, 0.5, 120.0, 1.0, 1.0, 1.0, 0.0, 1.0,
        ],
    },
    StockPresetDef {
        name: "Gentle Bus",
        values: &[
            6.0, 30.0, 100.0, 0.0, 1000.0, 0.0, 1.0, 8000.0, 0.0, -14.0, 2.0, 30.0, 250.0, 3.0,
            -60.0, 20.0, 2.0, 200.0, 1.0, 1.0, 0.0, 0.0, 1.0,
        ],
    },
];

const DCS_MULTIBAND_DRIVE_PARAMS: &[StockParam] = &[
    StockParam {
        id: "xover_low",
        name: "X-Over Low",
        min: 60.0,
        max: 400.0,
        default: 150.0,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "xover_high",
        name: "X-Over High",
        min: 800.0,
        max: 6000.0,
        default: 2500.0,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "mode",
        name: "Mode",
        min: 0.0,
        max: 2.0,
        default: 0.0,
        unit: "",
        options: &["Tape", "Tube", "Exciter"],
    },
    StockParam {
        id: "low_drive",
        name: "Low Drive",
        min: 0.0,
        max: 24.0,
        default: 6.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "low_mix",
        name: "Low Mix",
        min: 0.0,
        max: 100.0,
        default: 50.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "mid_drive",
        name: "Mid Drive",
        min: 0.0,
        max: 24.0,
        default: 6.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "mid_mix",
        name: "Mid Mix",
        min: 0.0,
        max: 100.0,
        default: 50.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "high_drive",
        name: "High Drive",
        min: 0.0,
        max: 24.0,
        default: 6.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "high_mix",
        name: "High Mix",
        min: 0.0,
        max: 100.0,
        default: 50.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "output",
        name: "Output",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DCS_MULTIBAND_DRIVE_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Tape Warmth",
        values: &[
            150.0, 2500.0, 0.0, 8.0, 60.0, 5.0, 40.0, 4.0, 30.0, 0.0, 1.0,
        ],
    },
    StockPresetDef {
        name: "Tube Drive",
        values: &[
            120.0, 2200.0, 1.0, 10.0, 65.0, 7.0, 50.0, 5.0, 35.0, -1.0, 1.0,
        ],
    },
    StockPresetDef {
        name: "Exciter Air",
        values: &[
            180.0, 3000.0, 2.0, 4.0, 20.0, 5.0, 35.0, 9.0, 60.0, 0.0, 1.0,
        ],
    },
    StockPresetDef {
        name: "Full Spectrum",
        values: &[
            140.0, 2600.0, 0.0, 9.0, 55.0, 6.0, 45.0, 5.0, 40.0, 0.0, 1.0,
        ],
    },
];

// ---------------------------------------------------------------------------
// DCS Studio Pack 2
// ---------------------------------------------------------------------------

const DCS_DENOISE_PARAMS: &[StockParam] = &[
    StockParam {
        id: "learn",
        name: "Learn Noise",
        min: 0.0,
        max: 1.0,
        default: 0.0,
        unit: "",
        options: &["Off", "On"],
    },
    StockParam {
        id: "reduction",
        name: "Reduction",
        min: 0.0,
        max: 30.0,
        default: 12.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "sensitivity",
        name: "Sensitivity",
        min: 0.0,
        max: 100.0,
        default: 50.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "smoothing",
        name: "Smoothing",
        min: 0.0,
        max: 100.0,
        default: 50.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "output",
        name: "Output",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DCS_DENOISE_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Light Cleanup",
        values: &[0.0, 6.0, 40.0, 50.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Medium Denoise",
        values: &[0.0, 12.0, 55.0, 60.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Heavy Denoise",
        values: &[0.0, 22.0, 65.0, 70.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Learn Noise",
        values: &[1.0, 12.0, 50.0, 50.0, 0.0, 1.0],
    },
];

const DCS_DEHUM_PARAMS: &[StockParam] = &[
    StockParam {
        id: "frequency",
        name: "Hum Frequency",
        min: 0.0,
        max: 1.0,
        default: 0.0,
        unit: "",
        options: &["50 Hz", "60 Hz"],
    },
    StockParam {
        id: "harmonics",
        name: "Harmonics",
        min: 1.0,
        max: 8.0,
        default: 4.0,
        unit: "",
        options: &[],
    },
    StockParam {
        id: "depth",
        name: "Depth",
        min: 0.0,
        max: 100.0,
        default: 80.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "output",
        name: "Output",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DCS_DEHUM_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "50 Hz Hum",
        values: &[0.0, 4.0, 80.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "60 Hz Hum",
        values: &[1.0, 4.0, 80.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Light Hum",
        values: &[0.0, 2.0, 50.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Deep Hum",
        values: &[0.0, 8.0, 100.0, 0.0, 1.0],
    },
];

const DCS_DECLICK_PARAMS: &[StockParam] = &[
    StockParam {
        id: "threshold",
        name: "Threshold",
        min: -48.0,
        max: 0.0,
        default: -24.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "mode",
        name: "Mode",
        min: 0.0,
        max: 1.0,
        default: 0.0,
        unit: "",
        options: &["Clicks", "Crackle"],
    },
    StockParam {
        id: "output",
        name: "Output",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DCS_DECLICK_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Light Clicks",
        values: &[-18.0, 0.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Vinyl Crackle",
        values: &[-30.0, 1.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Heavy Restoration",
        values: &[-38.0, 1.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Tape Drops",
        values: &[-14.0, 0.0, 0.0, 1.0],
    },
];

const DCS_DEREVERB_PARAMS: &[StockParam] = &[
    StockParam {
        id: "amount",
        name: "Amount",
        min: 0.0,
        max: 100.0,
        default: 50.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "decay",
        name: "Decay",
        min: 50.0,
        max: 1000.0,
        default: 250.0,
        unit: "ms",
        options: &[],
    },
    StockParam {
        id: "threshold",
        name: "Threshold",
        min: -48.0,
        max: 0.0,
        default: -30.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "low_cut",
        name: "Low Cut",
        min: 80.0,
        max: 500.0,
        default: 150.0,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "output",
        name: "Output",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DCS_DEREVERB_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Gentle De-Reverb",
        values: &[35.0, 220.0, -32.0, 150.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Vocal Dry",
        values: &[55.0, 180.0, -28.0, 180.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Karaoke Room",
        values: &[45.0, 300.0, -30.0, 120.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Heavy Dry",
        values: &[80.0, 400.0, -24.0, 150.0, 0.0, 1.0],
    },
];

const DCS_PHASESCOPE_PARAMS: &[StockParam] = &[
    StockParam {
        id: "decay",
        name: "Decay",
        min: 0.0,
        max: 100.0,
        default: 50.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "zoom",
        name: "Zoom",
        min: -6.0,
        max: 6.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DCS_PHASESCOPE_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Normal Stereo",
        values: &[50.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Mono Check",
        values: &[50.0, -6.0, 1.0],
    },
    StockPresetDef {
        name: "Wide",
        values: &[70.0, 3.0, 1.0],
    },
    StockPresetDef {
        name: "Zoom",
        values: &[40.0, 6.0, 1.0],
    },
];

const DCS_SPECTRUM_PARAMS: &[StockParam] = &[
    StockParam {
        id: "decay",
        name: "Decay",
        min: 0.0,
        max: 100.0,
        default: 50.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "gain",
        name: "Gain",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DCS_SPECTRUM_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Full Range",
        values: &[50.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Low Focus",
        values: &[65.0, 6.0, 1.0],
    },
    StockPresetDef {
        name: "High Focus",
        values: &[35.0, -3.0, 1.0],
    },
    StockPresetDef {
        name: "Slow Decay",
        values: &[85.0, 0.0, 1.0],
    },
];

// ---------------------------------------------------------------------------
// DCS Studio Pack 3
// ---------------------------------------------------------------------------

const DCS_CONVOLUTION_PARAMS: &[StockParam] = &[
    StockParam {
        id: "space",
        name: "Space",
        min: 0.0,
        max: 5.0,
        default: 2.0,
        unit: "",
        options: &["Room", "Plate", "Hall", "Cathedral", "Chamber", "Spring"],
    },
    StockParam {
        id: "decay",
        name: "Decay",
        min: 0.3,
        max: 4.0,
        default: 1.8,
        unit: "s",
        options: &[],
    },
    StockParam {
        id: "predelay",
        name: "Pre-Delay",
        min: 0.0,
        max: 150.0,
        default: 20.0,
        unit: "ms",
        options: &[],
    },
    StockParam {
        id: "tone",
        name: "Tone",
        min: 0.0,
        max: 100.0,
        default: 50.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "mix",
        name: "Mix",
        min: 0.0,
        max: 100.0,
        default: 30.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "output",
        name: "Output",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
    StockParam {
        id: "ir_mode",
        name: "IR Mode",
        min: 0.0,
        max: 1.0,
        default: 0.0,
        unit: "",
        options: &["Built-in", "External IR"],
    },
];
const DCS_CONVOLUTION_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Vocal Plate",
        values: &[1.0, 1.5, 15.0, 60.0, 35.0, 0.0, 1.0, 0.0],
    },
    StockPresetDef {
        name: "Concert Hall",
        values: &[2.0, 2.8, 25.0, 50.0, 30.0, 0.0, 1.0, 0.0],
    },
    StockPresetDef {
        name: "Cathedral",
        values: &[3.0, 3.8, 35.0, 40.0, 35.0, 0.0, 1.0, 0.0],
    },
    StockPresetDef {
        name: "Small Room",
        values: &[0.0, 0.7, 5.0, 45.0, 25.0, 0.0, 1.0, 0.0],
    },
];

const DCS_PITCHFIX_PARAMS: &[StockParam] = &[
    StockParam {
        id: "key",
        name: "Key",
        min: 0.0,
        max: 11.0,
        default: 0.0,
        unit: "",
        options: &[
            "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
        ],
    },
    StockParam {
        id: "scale",
        name: "Scale",
        min: 0.0,
        max: 2.0,
        default: 0.0,
        unit: "",
        options: &["Major", "Minor", "Chromatic"],
    },
    StockParam {
        id: "retune",
        name: "Retune Speed",
        min: 0.0,
        max: 100.0,
        default: 60.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "formant",
        name: "Formant",
        min: 0.0,
        max: 100.0,
        default: 50.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "output",
        name: "Output",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DCS_PITCHFIX_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Natural Vocal",
        values: &[0.0, 0.0, 45.0, 50.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Pop Tune",
        values: &[0.0, 0.0, 70.0, 60.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Hard Tune",
        values: &[0.0, 0.0, 95.0, 30.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Minor Ballad",
        values: &[9.0, 1.0, 65.0, 55.0, 0.0, 1.0],
    },
];

const DCS_SHIMMER_PARAMS: &[StockParam] = &[
    StockParam {
        id: "interval",
        name: "Interval",
        min: 0.0,
        max: 3.0,
        default: 0.0,
        unit: "",
        options: &["Octave", "Fifth", "Octave+5th", "Two Octaves"],
    },
    StockParam {
        id: "shimmer",
        name: "Shimmer",
        min: 0.0,
        max: 100.0,
        default: 40.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "freeze",
        name: "Freeze",
        min: 0.0,
        max: 1.0,
        default: 0.0,
        unit: "",
        options: &["Off", "On"],
    },
    StockParam {
        id: "size",
        name: "Size",
        min: 0.3,
        max: 6.0,
        default: 2.5,
        unit: "s",
        options: &[],
    },
    StockParam {
        id: "tone",
        name: "Tone",
        min: 0.0,
        max: 100.0,
        default: 50.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "mix",
        name: "Mix",
        min: 0.0,
        max: 100.0,
        default: 35.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "output",
        name: "Output",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DCS_SHIMMER_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Shimmer Hall",
        values: &[0.0, 45.0, 0.0, 3.0, 50.0, 35.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Freeze Pad",
        values: &[1.0, 60.0, 1.0, 4.0, 45.0, 50.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Angel Choir",
        values: &[2.0, 55.0, 0.0, 3.5, 60.0, 40.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Subtle Shimmer",
        values: &[0.0, 25.0, 0.0, 2.0, 45.0, 25.0, 0.0, 1.0],
    },
];

const DCS_VOCODER_PARAMS: &[StockParam] = &[
    StockParam {
        id: "carrier",
        name: "Carrier",
        min: 0.0,
        max: 3.0,
        default: 0.0,
        unit: "",
        options: &["Internal Saw", "Internal Noise", "Stereo R", "Sidechain"],
    },
    StockParam {
        id: "bands",
        name: "Bands",
        min: 0.0,
        max: 2.0,
        default: 1.0,
        unit: "",
        options: &["8", "16", "24"],
    },
    StockParam {
        id: "attack",
        name: "Attack",
        min: 1.0,
        max: 50.0,
        default: 5.0,
        unit: "ms",
        options: &[],
    },
    StockParam {
        id: "release",
        name: "Release",
        min: 20.0,
        max: 500.0,
        default: 80.0,
        unit: "ms",
        options: &[],
    },
    StockParam {
        id: "mix",
        name: "Mix",
        min: 0.0,
        max: 100.0,
        default: 100.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "output",
        name: "Output",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DCS_VOCODER_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Classic Vocoder",
        values: &[0.0, 1.0, 5.0, 80.0, 100.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Robot Voice",
        values: &[0.0, 0.0, 2.0, 50.0, 100.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Whisper Noise",
        values: &[1.0, 2.0, 8.0, 120.0, 100.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Stereo Carrier",
        values: &[2.0, 1.0, 5.0, 80.0, 100.0, 0.0, 1.0],
    },
];

const DCS_RINGMOD_PARAMS: &[StockParam] = &[
    StockParam {
        id: "frequency",
        name: "Frequency",
        min: 20.0,
        max: 4000.0,
        default: 220.0,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "mix",
        name: "Mix",
        min: 0.0,
        max: 100.0,
        default: 50.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "waveform",
        name: "Waveform",
        min: 0.0,
        max: 2.0,
        default: 0.0,
        unit: "",
        options: &["Sine", "Square", "Triangle"],
    },
    StockParam {
        id: "output",
        name: "Output",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DCS_RINGMOD_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Vintage Ring",
        values: &[220.0, 50.0, 0.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Robot",
        values: &[120.0, 100.0, 1.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Bell Tone",
        values: &[660.0, 35.0, 2.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Subtle Mod",
        values: &[80.0, 20.0, 0.0, 0.0, 1.0],
    },
];

const DCS_LOUDNESS_PARAMS: &[StockParam] = &[
    StockParam {
        id: "target",
        name: "Target",
        min: -30.0,
        max: -6.0,
        default: -14.0,
        unit: "LUFS",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DCS_LOUDNESS_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Streaming -14",
        values: &[-14.0, 1.0],
    },
    StockPresetDef {
        name: "Broadcast -23",
        values: &[-23.0, 1.0],
    },
    StockPresetDef {
        name: "Club -9",
        values: &[-9.0, 1.0],
    },
    StockPresetDef {
        name: "Cinema -27",
        values: &[-27.0, 1.0],
    },
];

// ---------------------------------------------------------------------------
// DCS Studio Pack 4
// ---------------------------------------------------------------------------

const DCS_HARMONIZER_PARAMS: &[StockParam] = &[
    StockParam {
        id: "key",
        name: "Key",
        min: 0.0,
        max: 11.0,
        default: 0.0,
        unit: "",
        options: &[
            "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
        ],
    },
    StockParam {
        id: "scale",
        name: "Scale",
        min: 0.0,
        max: 2.0,
        default: 0.0,
        unit: "",
        options: &["Major", "Minor", "Chromatic"],
    },
    StockParam {
        id: "voice1",
        name: "Voice 1",
        min: 0.0,
        max: 5.0,
        default: 2.0,
        unit: "",
        options: &[
            "Off",
            "3rd Below",
            "3rd Above",
            "5th Below",
            "5th Above",
            "Octave Above",
        ],
    },
    StockParam {
        id: "voice2",
        name: "Voice 2",
        min: 0.0,
        max: 5.0,
        default: 4.0,
        unit: "",
        options: &[
            "Off",
            "3rd Below",
            "3rd Above",
            "5th Below",
            "5th Above",
            "Octave Above",
        ],
    },
    StockParam {
        id: "formant",
        name: "Formant",
        min: 0.0,
        max: 100.0,
        default: 50.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "spread",
        name: "Spread",
        min: 0.0,
        max: 100.0,
        default: 60.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "mix",
        name: "Mix",
        min: 0.0,
        max: 100.0,
        default: 50.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "output",
        name: "Output",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DCS_HARMONIZER_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Vocal Thirds",
        values: &[0.0, 0.0, 2.0, 0.0, 50.0, 60.0, 45.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Country Fifth",
        values: &[0.0, 0.0, 4.0, 0.0, 45.0, 55.0, 40.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Choir Stack",
        values: &[0.0, 0.0, 2.0, 4.0, 55.0, 75.0, 55.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Minor Harmony",
        values: &[9.0, 1.0, 1.0, 2.0, 50.0, 65.0, 50.0, 0.0, 1.0],
    },
];

const DCS_VOCAL_RIDER_PARAMS: &[StockParam] = &[
    StockParam {
        id: "target",
        name: "Target",
        min: -30.0,
        max: 0.0,
        default: -16.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "speed",
        name: "Speed",
        min: 0.0,
        max: 100.0,
        default: 50.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "max_gain",
        name: "Max Gain",
        min: 0.0,
        max: 24.0,
        default: 12.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "gate",
        name: "Gate",
        min: -80.0,
        max: -20.0,
        default: -50.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "output",
        name: "Output",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DCS_VOCAL_RIDER_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Vocal Smooth",
        values: &[-16.0, 45.0, 12.0, -50.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Podcast Level",
        values: &[-18.0, 60.0, 15.0, -55.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Loud Lead",
        values: &[-12.0, 35.0, 9.0, -45.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Gentle Ride",
        values: &[-20.0, 25.0, 6.0, -55.0, 0.0, 1.0],
    },
];

const DCS_DEPLOSIVE_PARAMS: &[StockParam] = &[
    StockParam {
        id: "frequency",
        name: "Frequency",
        min: 40.0,
        max: 250.0,
        default: 100.0,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "threshold",
        name: "Threshold",
        min: -60.0,
        max: -6.0,
        default: -28.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "depth",
        name: "Depth",
        min: 0.0,
        max: 100.0,
        default: 70.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "q",
        name: "Q",
        min: 0.3,
        max: 3.0,
        default: 0.9,
        unit: "",
        options: &[],
    },
    StockParam {
        id: "output",
        name: "Output",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DCS_DEPLOSIVE_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Vocal Plosive",
        values: &[100.0, -28.0, 70.0, 0.9, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Heavy Pop",
        values: &[90.0, -36.0, 85.0, 0.7, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Breath Control",
        values: &[160.0, -30.0, 50.0, 1.2, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Subtle Clean",
        values: &[120.0, -20.0, 35.0, 0.8, 0.0, 1.0],
    },
];

const DCS_ENSEMBLE_PARAMS: &[StockParam] = &[
    StockParam {
        id: "rate",
        name: "Rate",
        min: 0.05,
        max: 5.0,
        default: 0.4,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "depth",
        name: "Depth",
        min: 0.0,
        max: 100.0,
        default: 35.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "voices",
        name: "Voices",
        min: 0.0,
        max: 3.0,
        default: 3.0,
        unit: "",
        options: &["2 Voices", "4 Voices", "6 Voices", "8 Voices"],
    },
    StockParam {
        id: "width",
        name: "Width",
        min: 0.0,
        max: 100.0,
        default: 70.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "tone",
        name: "Tone",
        min: 0.0,
        max: 100.0,
        default: 50.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "mix",
        name: "Mix",
        min: 0.0,
        max: 100.0,
        default: 40.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "output",
        name: "Output",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DCS_ENSEMBLE_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Lush Ensemble",
        values: &[0.35, 35.0, 3.0, 75.0, 50.0, 40.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Subtle Chorus",
        values: &[0.25, 20.0, 1.0, 55.0, 45.0, 25.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Wide Strings",
        values: &[0.6, 55.0, 3.0, 90.0, 60.0, 50.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Vintage 4-Voice",
        values: &[1.2, 45.0, 1.0, 65.0, 35.0, 45.0, 0.0, 1.0],
    },
];

const DCS_STEREO_DELAY_PARAMS: &[StockParam] = &[
    StockParam {
        id: "time_l",
        name: "Time L",
        min: 20.0,
        max: 1000.0,
        default: 250.0,
        unit: "ms",
        options: &[],
    },
    StockParam {
        id: "time_r",
        name: "Time R",
        min: 20.0,
        max: 1000.0,
        default: 375.0,
        unit: "ms",
        options: &[],
    },
    StockParam {
        id: "feedback",
        name: "Feedback",
        min: 0.0,
        max: 95.0,
        default: 35.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "cross",
        name: "Cross",
        min: 0.0,
        max: 100.0,
        default: 30.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "low_cut",
        name: "Low Cut",
        min: 20.0,
        max: 1000.0,
        default: 120.0,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "high_cut",
        name: "High Cut",
        min: 1000.0,
        max: 16000.0,
        default: 6000.0,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "mod",
        name: "Mod",
        min: 0.0,
        max: 100.0,
        default: 20.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "mix",
        name: "Mix",
        min: 0.0,
        max: 100.0,
        default: 30.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "output",
        name: "Output",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DCS_STEREO_DELAY_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Stereo Echo",
        values: &[
            250.0, 375.0, 35.0, 30.0, 120.0, 6000.0, 20.0, 30.0, 0.0, 1.0,
        ],
    },
    StockPresetDef {
        name: "Ping Pong",
        values: &[
            300.0, 300.0, 55.0, 100.0, 150.0, 5000.0, 15.0, 35.0, 0.0, 1.0,
        ],
    },
    StockPresetDef {
        name: "Slapback",
        values: &[90.0, 130.0, 18.0, 0.0, 200.0, 7000.0, 0.0, 25.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Wide Dream",
        values: &[420.0, 560.0, 50.0, 40.0, 80.0, 3500.0, 45.0, 40.0, 0.0, 1.0],
    },
];

const DCS_IMAGER_PARAMS: &[StockParam] = &[
    StockParam {
        id: "low_width",
        name: "Low Width",
        min: 0.0,
        max: 200.0,
        default: 100.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "mid_width",
        name: "Mid Width",
        min: 0.0,
        max: 200.0,
        default: 100.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "high_width",
        name: "High Width",
        min: 0.0,
        max: 200.0,
        default: 120.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "bass_mono",
        name: "Mono Bass",
        min: 20.0,
        max: 500.0,
        default: 120.0,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "output",
        name: "Output",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DCS_IMAGER_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Master Wide",
        values: &[100.0, 110.0, 130.0, 120.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Mono Bass",
        values: &[90.0, 100.0, 115.0, 150.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Natural Stereo",
        values: &[100.0, 100.0, 105.0, 100.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Extra Wide",
        values: &[120.0, 130.0, 150.0, 140.0, 0.0, 1.0],
    },
];

// ---------------------------------------------------------------------------
// DCGP Guitar Pedal Pack 1 (Drive & Dynamics)
// ---------------------------------------------------------------------------

const DCGP_OVERDRIVE_PARAMS: &[StockParam] = &[
    StockParam {
        id: "input",
        name: "Input",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "drive",
        name: "Drive",
        min: 0.0,
        max: 100.0,
        default: 45.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "tone",
        name: "Tone",
        min: 0.0,
        max: 100.0,
        default: 55.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "level",
        name: "Level",
        min: 0.0,
        max: 100.0,
        default: 55.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "oversample",
        name: "Oversampling",
        min: 0.0,
        max: 2.0,
        default: 2.0,
        unit: "",
        options: &["Off", "2x", "4x"],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DCGP_OVERDRIVE_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Blues Drive",
        values: &[0.0, 35.0, 55.0, 55.0, 2.0, 1.0],
    },
    StockPresetDef {
        name: "Classic Rock",
        values: &[0.0, 65.0, 50.0, 60.0, 2.0, 1.0],
    },
    StockPresetDef {
        name: "Warm Boost",
        values: &[0.0, 20.0, 65.0, 70.0, 2.0, 1.0],
    },
    StockPresetDef {
        name: "Lead Scream",
        values: &[0.0, 85.0, 45.0, 50.0, 2.0, 1.0],
    },
];

const DCGP_DISTORTION_PARAMS: &[StockParam] = &[
    StockParam {
        id: "input",
        name: "Input",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "distortion",
        name: "Distortion",
        min: 0.0,
        max: 100.0,
        default: 55.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "filter",
        name: "Filter",
        min: 0.0,
        max: 100.0,
        default: 55.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "level",
        name: "Level",
        min: 0.0,
        max: 100.0,
        default: 50.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "oversample",
        name: "Oversampling",
        min: 0.0,
        max: 2.0,
        default: 2.0,
        unit: "",
        options: &["Off", "2x", "4x"],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DCGP_DISTORTION_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Classic Dist",
        values: &[0.0, 55.0, 55.0, 50.0, 2.0, 1.0],
    },
    StockPresetDef {
        name: "Punk Crunch",
        values: &[0.0, 75.0, 65.0, 55.0, 2.0, 1.0],
    },
    StockPresetDef {
        name: "Fuzz-ish",
        values: &[0.0, 95.0, 35.0, 45.0, 2.0, 1.0],
    },
    StockPresetDef {
        name: "Boost Dist",
        values: &[0.0, 30.0, 70.0, 60.0, 2.0, 1.0],
    },
];

const DCGP_FUZZ_PARAMS: &[StockParam] = &[
    StockParam {
        id: "input",
        name: "Input",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "sustain",
        name: "Sustain",
        min: 0.0,
        max: 100.0,
        default: 60.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "tone",
        name: "Tone",
        min: 0.0,
        max: 100.0,
        default: 50.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "level",
        name: "Level",
        min: 0.0,
        max: 100.0,
        default: 50.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "oversample",
        name: "Oversampling",
        min: 0.0,
        max: 2.0,
        default: 2.0,
        unit: "",
        options: &["Off", "2x", "4x"],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DCGP_FUZZ_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Muff Wall",
        values: &[0.0, 65.0, 50.0, 50.0, 2.0, 1.0],
    },
    StockPresetDef {
        name: "Fuzz Face",
        values: &[0.0, 85.0, 35.0, 45.0, 2.0, 1.0],
    },
    StockPresetDef {
        name: "Velcro",
        values: &[0.0, 45.0, 70.0, 55.0, 2.0, 1.0],
    },
    StockPresetDef {
        name: "Doom",
        values: &[0.0, 100.0, 20.0, 40.0, 2.0, 1.0],
    },
];

const DCGP_BOOST_PARAMS: &[StockParam] = &[
    StockParam {
        id: "input",
        name: "Input",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "boost",
        name: "Boost",
        min: 0.0,
        max: 24.0,
        default: 8.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "tone",
        name: "Tone",
        min: 0.0,
        max: 100.0,
        default: 60.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "mode",
        name: "Mode",
        min: 0.0,
        max: 1.0,
        default: 0.0,
        unit: "",
        options: &["Clean", "Treble"],
    },
    StockParam {
        id: "output",
        name: "Output",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DCGP_BOOST_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Clean Lift",
        values: &[0.0, 8.0, 55.0, 0.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Treble Booster",
        values: &[0.0, 14.0, 80.0, 1.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Solo Boost",
        values: &[0.0, 12.0, 65.0, 0.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Warm Push",
        values: &[0.0, 6.0, 30.0, 0.0, 0.0, 1.0],
    },
];

const DCGP_COMPRESSOR_PARAMS: &[StockParam] = &[
    StockParam {
        id: "input",
        name: "Input",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "sustain",
        name: "Sustain",
        min: 0.0,
        max: 100.0,
        default: 50.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "attack",
        name: "Attack",
        min: 1.0,
        max: 50.0,
        default: 10.0,
        unit: "ms",
        options: &[],
    },
    StockParam {
        id: "level",
        name: "Level",
        min: 0.0,
        max: 100.0,
        default: 55.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "tone",
        name: "Tone",
        min: 0.0,
        max: 100.0,
        default: 50.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DCGP_COMPRESSOR_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Squash Country",
        values: &[0.0, 70.0, 5.0, 55.0, 55.0, 1.0],
    },
    StockPresetDef {
        name: "Chicken Pickin",
        values: &[0.0, 55.0, 3.0, 60.0, 65.0, 1.0],
    },
    StockPresetDef {
        name: "Sustain Lead",
        values: &[0.0, 80.0, 20.0, 55.0, 45.0, 1.0],
    },
    StockPresetDef {
        name: "Pedal Glue",
        values: &[0.0, 35.0, 15.0, 55.0, 50.0, 1.0],
    },
];

const DCGP_GATE_PARAMS: &[StockParam] = &[
    StockParam {
        id: "threshold",
        name: "Threshold",
        min: -70.0,
        max: -10.0,
        default: -45.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "decay",
        name: "Decay",
        min: 10.0,
        max: 500.0,
        default: 80.0,
        unit: "ms",
        options: &[],
    },
    StockParam {
        id: "range",
        name: "Range",
        min: -80.0,
        max: 0.0,
        default: -60.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "output",
        name: "Output",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DCGP_GATE_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Tight Gate",
        values: &[-45.0, 80.0, -60.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Ambient Cut",
        values: &[-55.0, 250.0, -70.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Subtle Hiss",
        values: &[-60.0, 50.0, -25.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Hard Mute",
        values: &[-35.0, 30.0, -80.0, 0.0, 1.0],
    },
];

// ---------------------------------------------------------------------------
// DCGP Guitar Pedal Pack 2 (Modulation & Filter)
// ---------------------------------------------------------------------------

const DCGP_CHORUS_PARAMS: &[StockParam] = &[
    StockParam {
        id: "rate",
        name: "Rate",
        min: 0.1,
        max: 5.0,
        default: 0.6,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "depth",
        name: "Depth",
        min: 0.0,
        max: 100.0,
        default: 45.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "mix",
        name: "Mix",
        min: 0.0,
        max: 100.0,
        default: 50.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "level",
        name: "Level",
        min: 0.0,
        max: 100.0,
        default: 60.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DCGP_CHORUS_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Vintage Chorus",
        values: &[0.6, 45.0, 50.0, 60.0, 1.0],
    },
    StockPresetDef {
        name: "Lush Wide",
        values: &[0.35, 70.0, 55.0, 60.0, 1.0],
    },
    StockPresetDef {
        name: "Fast Shimmer",
        values: &[1.8, 55.0, 50.0, 60.0, 1.0],
    },
    StockPresetDef {
        name: "Subtle",
        values: &[0.4, 25.0, 35.0, 65.0, 1.0],
    },
];

const DCGP_FLANGER_PARAMS: &[StockParam] = &[
    StockParam {
        id: "rate",
        name: "Rate",
        min: 0.05,
        max: 5.0,
        default: 0.3,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "depth",
        name: "Depth",
        min: 0.0,
        max: 100.0,
        default: 60.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "feedback",
        name: "Feedback",
        min: -95.0,
        max: 95.0,
        default: 45.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "mix",
        name: "Mix",
        min: 0.0,
        max: 100.0,
        default: 50.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "level",
        name: "Level",
        min: 0.0,
        max: 100.0,
        default: 60.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DCGP_FLANGER_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Classic Flange",
        values: &[0.3, 60.0, 45.0, 50.0, 60.0, 1.0],
    },
    StockPresetDef {
        name: "Jet Plane",
        values: &[0.15, 85.0, 80.0, 50.0, 55.0, 1.0],
    },
    StockPresetDef {
        name: "Negative Sweep",
        values: &[0.4, 70.0, -70.0, 50.0, 55.0, 1.0],
    },
    StockPresetDef {
        name: "Subtle",
        values: &[0.2, 35.0, 25.0, 40.0, 65.0, 1.0],
    },
];

const DCGP_PHASER_PARAMS: &[StockParam] = &[
    StockParam {
        id: "rate",
        name: "Rate",
        min: 0.05,
        max: 5.0,
        default: 0.5,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "depth",
        name: "Depth",
        min: 0.0,
        max: 100.0,
        default: 65.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "feedback",
        name: "Feedback",
        min: 0.0,
        max: 90.0,
        default: 30.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "mix",
        name: "Mix",
        min: 0.0,
        max: 100.0,
        default: 50.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "level",
        name: "Level",
        min: 0.0,
        max: 100.0,
        default: 60.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DCGP_PHASER_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Phase 90",
        values: &[0.5, 65.0, 30.0, 50.0, 60.0, 1.0],
    },
    StockPresetDef {
        name: "Slow Sweep",
        values: &[0.15, 80.0, 45.0, 50.0, 60.0, 1.0],
    },
    StockPresetDef {
        name: "Fast",
        values: &[2.2, 55.0, 25.0, 50.0, 60.0, 1.0],
    },
    StockPresetDef {
        name: "Deep",
        values: &[0.3, 95.0, 70.0, 50.0, 60.0, 1.0],
    },
];

const DCGP_TREMOLO_PARAMS: &[StockParam] = &[
    StockParam {
        id: "rate",
        name: "Rate",
        min: 0.5,
        max: 12.0,
        default: 4.5,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "depth",
        name: "Depth",
        min: 0.0,
        max: 100.0,
        default: 50.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "waveform",
        name: "Waveform",
        min: 0.0,
        max: 2.0,
        default: 0.0,
        unit: "",
        options: &["Sine", "Square", "Triangle"],
    },
    StockParam {
        id: "level",
        name: "Level",
        min: 0.0,
        max: 100.0,
        default: 70.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DCGP_TREMOLO_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Vintage Trem",
        values: &[4.5, 50.0, 0.0, 70.0, 1.0],
    },
    StockPresetDef {
        name: "Hard Chop",
        values: &[6.0, 85.0, 1.0, 65.0, 1.0],
    },
    StockPresetDef {
        name: "Slow Surf",
        values: &[2.0, 45.0, 2.0, 70.0, 1.0],
    },
    StockPresetDef {
        name: "Deep Pulse",
        values: &[5.5, 100.0, 0.0, 60.0, 1.0],
    },
];

const DCGP_UNIVIBE_PARAMS: &[StockParam] = &[
    StockParam {
        id: "rate",
        name: "Rate",
        min: 0.1,
        max: 8.0,
        default: 1.2,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "depth",
        name: "Depth",
        min: 0.0,
        max: 100.0,
        default: 65.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "tone",
        name: "Tone",
        min: 0.0,
        max: 100.0,
        default: 55.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "mode",
        name: "Mode",
        min: 0.0,
        max: 1.0,
        default: 0.0,
        unit: "",
        options: &["Chorus", "Vibrato"],
    },
    StockParam {
        id: "level",
        name: "Level",
        min: 0.0,
        max: 100.0,
        default: 65.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DCGP_UNIVIBE_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Classic Vibe",
        values: &[1.2, 65.0, 55.0, 0.0, 65.0, 1.0],
    },
    StockPresetDef {
        name: "Chorus Vibe",
        values: &[0.8, 55.0, 60.0, 0.0, 65.0, 1.0],
    },
    StockPresetDef {
        name: "Vibrato",
        values: &[4.5, 70.0, 55.0, 1.0, 65.0, 1.0],
    },
    StockPresetDef {
        name: "Slow Swirl",
        values: &[0.4, 85.0, 45.0, 0.0, 60.0, 1.0],
    },
];

const DCGP_AUTOWAH_PARAMS: &[StockParam] = &[
    StockParam {
        id: "sensitivity",
        name: "Sensitivity",
        min: -40.0,
        max: 0.0,
        default: -20.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "resonance",
        name: "Resonance",
        min: 0.5,
        max: 12.0,
        default: 4.5,
        unit: "",
        options: &[],
    },
    StockParam {
        id: "mode",
        name: "Mode",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Low Pass", "Band Pass"],
    },
    StockParam {
        id: "mix",
        name: "Mix",
        min: 0.0,
        max: 100.0,
        default: 100.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "level",
        name: "Level",
        min: 0.0,
        max: 100.0,
        default: 65.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DCGP_AUTOWAH_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Funk Wah",
        values: &[-20.0, 4.5, 1.0, 100.0, 65.0, 1.0],
    },
    StockPresetDef {
        name: "Deep Low",
        values: &[-24.0, 6.0, 0.0, 100.0, 65.0, 1.0],
    },
    StockPresetDef {
        name: "Touch Wah",
        values: &[-14.0, 3.0, 1.0, 80.0, 65.0, 1.0],
    },
    StockPresetDef {
        name: "Synth Sweep",
        values: &[-28.0, 9.0, 1.0, 100.0, 60.0, 1.0],
    },
];

// ---------------------------------------------------------------------------
// DCGP Guitar Pedal Pack 3 (Time, Pitch & Utility)
// ---------------------------------------------------------------------------

const DCGP_ANALOG_DELAY_PARAMS: &[StockParam] = &[
    StockParam {
        id: "time",
        name: "Time",
        min: 40.0,
        max: 600.0,
        default: 300.0,
        unit: "ms",
        options: &[],
    },
    StockParam {
        id: "feedback",
        name: "Feedback",
        min: 0.0,
        max: 90.0,
        default: 35.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "mod",
        name: "Mod",
        min: 0.0,
        max: 100.0,
        default: 20.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "mix",
        name: "Mix",
        min: 0.0,
        max: 100.0,
        default: 35.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "level",
        name: "Level",
        min: 0.0,
        max: 100.0,
        default: 65.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DCGP_ANALOG_DELAY_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Warm Slap",
        values: &[120.0, 25.0, 10.0, 25.0, 65.0, 1.0],
    },
    StockPresetDef {
        name: "Analog Echo",
        values: &[300.0, 40.0, 20.0, 35.0, 65.0, 1.0],
    },
    StockPresetDef {
        name: "Long Trail",
        values: &[520.0, 65.0, 35.0, 40.0, 60.0, 1.0],
    },
    StockPresetDef {
        name: "Dub Delay",
        values: &[420.0, 75.0, 55.0, 45.0, 60.0, 1.0],
    },
];

const DCGP_DIGITAL_DELAY_PARAMS: &[StockParam] = &[
    StockParam {
        id: "time",
        name: "Time",
        min: 20.0,
        max: 1200.0,
        default: 350.0,
        unit: "ms",
        options: &[],
    },
    StockParam {
        id: "feedback",
        name: "Feedback",
        min: 0.0,
        max: 95.0,
        default: 35.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "tone",
        name: "Tone",
        min: 0.0,
        max: 100.0,
        default: 70.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "mix",
        name: "Mix",
        min: 0.0,
        max: 100.0,
        default: 35.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "level",
        name: "Level",
        min: 0.0,
        max: 100.0,
        default: 65.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "sync",
        name: "Sync",
        min: 0.0,
        max: 3.0,
        default: 0.0,
        unit: "",
        options: &["Off", "1/4", "1/8", "1/16"],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DCGP_DIGITAL_DELAY_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Clean Delay",
        values: &[350.0, 35.0, 70.0, 35.0, 65.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Tempo 1/8",
        values: &[350.0, 45.0, 70.0, 35.0, 65.0, 2.0, 1.0],
    },
    StockPresetDef {
        name: "Long Digital",
        values: &[750.0, 55.0, 60.0, 40.0, 60.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Bright Echo",
        values: &[250.0, 30.0, 90.0, 30.0, 65.0, 0.0, 1.0],
    },
];

const DCGP_SPRING_REVERB_PARAMS: &[StockParam] = &[
    StockParam {
        id: "dwell",
        name: "Dwell",
        min: 0.0,
        max: 100.0,
        default: 50.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "decay",
        name: "Decay",
        min: 0.4,
        max: 4.0,
        default: 1.8,
        unit: "s",
        options: &[],
    },
    StockParam {
        id: "tone",
        name: "Tone",
        min: 0.0,
        max: 100.0,
        default: 50.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "mix",
        name: "Mix",
        min: 0.0,
        max: 100.0,
        default: 35.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "level",
        name: "Level",
        min: 0.0,
        max: 100.0,
        default: 65.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DCGP_SPRING_REVERB_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Classic Spring",
        values: &[50.0, 1.8, 50.0, 35.0, 65.0, 1.0],
    },
    StockPresetDef {
        name: "Surf Tank",
        values: &[65.0, 2.6, 65.0, 45.0, 60.0, 1.0],
    },
    StockPresetDef {
        name: "Short Spring",
        values: &[45.0, 0.9, 45.0, 30.0, 65.0, 1.0],
    },
    StockPresetDef {
        name: "Drip",
        values: &[80.0, 3.2, 70.0, 50.0, 60.0, 1.0],
    },
];

const DCGP_PLATE_REVERB_PARAMS: &[StockParam] = &[
    StockParam {
        id: "decay",
        name: "Decay",
        min: 0.5,
        max: 6.0,
        default: 2.2,
        unit: "s",
        options: &[],
    },
    StockParam {
        id: "tone",
        name: "Tone",
        min: 0.0,
        max: 100.0,
        default: 50.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "predelay",
        name: "Pre-Delay",
        min: 0.0,
        max: 100.0,
        default: 20.0,
        unit: "ms",
        options: &[],
    },
    StockParam {
        id: "mix",
        name: "Mix",
        min: 0.0,
        max: 100.0,
        default: 35.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "level",
        name: "Level",
        min: 0.0,
        max: 100.0,
        default: 65.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DCGP_PLATE_REVERB_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Studio Plate",
        values: &[2.2, 50.0, 20.0, 35.0, 65.0, 1.0],
    },
    StockPresetDef {
        name: "Bright Plate",
        values: &[1.6, 75.0, 10.0, 30.0, 65.0, 1.0],
    },
    StockPresetDef {
        name: "Long Plate",
        values: &[4.5, 45.0, 30.0, 40.0, 60.0, 1.0],
    },
    StockPresetDef {
        name: "Vocal Plate",
        values: &[2.8, 55.0, 25.0, 35.0, 65.0, 1.0],
    },
];

const DCGP_OCTAVE_PARAMS: &[StockParam] = &[
    StockParam {
        id: "dry",
        name: "Dry",
        min: 0.0,
        max: 100.0,
        default: 60.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "sub",
        name: "Sub",
        min: 0.0,
        max: 100.0,
        default: 35.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "up",
        name: "Up",
        min: 0.0,
        max: 100.0,
        default: 35.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "up2",
        name: "Up 2",
        min: 0.0,
        max: 100.0,
        default: 0.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "tone",
        name: "Tone",
        min: 0.0,
        max: 100.0,
        default: 60.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DCGP_OCTAVE_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Classic POG",
        values: &[60.0, 35.0, 35.0, 0.0, 60.0, 1.0],
    },
    StockPresetDef {
        name: "Sub Bass",
        values: &[40.0, 70.0, 15.0, 0.0, 50.0, 1.0],
    },
    StockPresetDef {
        name: "12 String",
        values: &[55.0, 0.0, 45.0, 20.0, 70.0, 1.0],
    },
    StockPresetDef {
        name: "Synth Octave",
        values: &[30.0, 45.0, 45.0, 35.0, 65.0, 1.0],
    },
];

const DCGP_GRAPHIC_EQ_PARAMS: &[StockParam] = &[
    StockParam {
        id: "band_100",
        name: "100",
        min: -15.0,
        max: 15.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "band_200",
        name: "200",
        min: -15.0,
        max: 15.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "band_400",
        name: "400",
        min: -15.0,
        max: 15.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "band_800",
        name: "800",
        min: -15.0,
        max: 15.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "band_1600",
        name: "1.6k",
        min: -15.0,
        max: 15.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "band_3200",
        name: "3.2k",
        min: -15.0,
        max: 15.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "band_6400",
        name: "6.4k",
        min: -15.0,
        max: 15.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "output",
        name: "Output",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DCGP_GRAPHIC_EQ_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Flat",
        values: &[0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "V Shape",
        values: &[4.0, 2.0, -1.0, -2.0, -1.0, 2.0, 4.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Mid Boost",
        values: &[-2.0, -1.0, 2.0, 4.0, 2.0, -1.0, -2.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Loudness",
        values: &[4.0, 3.0, 1.0, 0.0, 0.0, 2.0, 3.0, 0.0, 1.0],
    },
];

// ---------------------------------------------------------------------------
// DCGP Guitar Pedal Pack 4 (Creative & Synth)
// ---------------------------------------------------------------------------

const DCGP_SYNTH_PARAMS: &[StockParam] = &[
    StockParam {
        id: "wave",
        name: "Wave",
        min: 0.0,
        max: 2.0,
        default: 0.0,
        unit: "",
        options: &["Saw", "Square", "Saw+Square"],
    },
    StockParam {
        id: "filter",
        name: "Filter",
        min: 0.0,
        max: 100.0,
        default: 55.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "resonance",
        name: "Resonance",
        min: 0.5,
        max: 12.0,
        default: 4.0,
        unit: "",
        options: &[],
    },
    StockParam {
        id: "mix",
        name: "Mix",
        min: 0.0,
        max: 100.0,
        default: 70.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "level",
        name: "Level",
        min: 0.0,
        max: 100.0,
        default: 65.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DCGP_SYNTH_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Synth Lead",
        values: &[0.0, 55.0, 4.0, 70.0, 65.0, 1.0],
    },
    StockPresetDef {
        name: "Square Bass",
        values: &[1.0, 35.0, 5.5, 80.0, 65.0, 1.0],
    },
    StockPresetDef {
        name: "Saw Stack",
        values: &[2.0, 65.0, 3.0, 70.0, 65.0, 1.0],
    },
    StockPresetDef {
        name: "Acid Sweep",
        values: &[0.0, 25.0, 9.0, 85.0, 60.0, 1.0],
    },
];

const DCGP_HARMONIZER_PARAMS: &[StockParam] = &[
    StockParam {
        id: "key",
        name: "Key",
        min: 0.0,
        max: 11.0,
        default: 0.0,
        unit: "",
        options: &[
            "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
        ],
    },
    StockParam {
        id: "scale",
        name: "Scale",
        min: 0.0,
        max: 2.0,
        default: 0.0,
        unit: "",
        options: &["Major", "Minor", "Chromatic"],
    },
    StockParam {
        id: "voice",
        name: "Voice",
        min: 0.0,
        max: 5.0,
        default: 2.0,
        unit: "",
        options: &[
            "Off",
            "3rd Below",
            "3rd Above",
            "5th Below",
            "5th Above",
            "Octave Above",
        ],
    },
    StockParam {
        id: "mix",
        name: "Mix",
        min: 0.0,
        max: 100.0,
        default: 45.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "level",
        name: "Level",
        min: 0.0,
        max: 100.0,
        default: 65.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DCGP_HARMONIZER_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Thirds",
        values: &[0.0, 0.0, 2.0, 45.0, 65.0, 1.0],
    },
    StockPresetDef {
        name: "Fifths",
        values: &[0.0, 0.0, 4.0, 40.0, 65.0, 1.0],
    },
    StockPresetDef {
        name: "Octave Up",
        values: &[0.0, 0.0, 5.0, 45.0, 65.0, 1.0],
    },
    StockPresetDef {
        name: "Minor Thirds",
        values: &[9.0, 1.0, 1.0, 45.0, 65.0, 1.0],
    },
];

const DCGP_RINGMOD_PARAMS: &[StockParam] = &[
    StockParam {
        id: "frequency",
        name: "Frequency",
        min: 20.0,
        max: 4000.0,
        default: 220.0,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "waveform",
        name: "Waveform",
        min: 0.0,
        max: 2.0,
        default: 0.0,
        unit: "",
        options: &["Sine", "Square", "Triangle"],
    },
    StockParam {
        id: "mix",
        name: "Mix",
        min: 0.0,
        max: 100.0,
        default: 50.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "level",
        name: "Level",
        min: 0.0,
        max: 100.0,
        default: 65.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DCGP_RINGMOD_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Vintage Ring",
        values: &[220.0, 0.0, 50.0, 65.0, 1.0],
    },
    StockPresetDef {
        name: "Robot",
        values: &[120.0, 1.0, 100.0, 60.0, 1.0],
    },
    StockPresetDef {
        name: "Bell Tone",
        values: &[660.0, 2.0, 35.0, 65.0, 1.0],
    },
    StockPresetDef {
        name: "Subtle Mod",
        values: &[80.0, 0.0, 20.0, 65.0, 1.0],
    },
];

const DCGP_BITCRUSHER_PARAMS: &[StockParam] = &[
    StockParam {
        id: "bits",
        name: "Bits",
        min: 2.0,
        max: 16.0,
        default: 8.0,
        unit: "bit",
        options: &[],
    },
    StockParam {
        id: "downsample",
        name: "Downsample",
        min: 1.0,
        max: 64.0,
        default: 4.0,
        unit: "x",
        options: &[],
    },
    StockParam {
        id: "tone",
        name: "Tone",
        min: 0.0,
        max: 100.0,
        default: 55.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "mix",
        name: "Mix",
        min: 0.0,
        max: 100.0,
        default: 100.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "level",
        name: "Level",
        min: 0.0,
        max: 100.0,
        default: 65.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DCGP_BITCRUSHER_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Lo-Fi Crush",
        values: &[8.0, 4.0, 55.0, 100.0, 65.0, 1.0],
    },
    StockPresetDef {
        name: "Radio Static",
        values: &[5.0, 12.0, 40.0, 80.0, 65.0, 1.0],
    },
    StockPresetDef {
        name: "Synth Fizz",
        values: &[6.0, 2.0, 70.0, 70.0, 65.0, 1.0],
    },
    StockPresetDef {
        name: "Bit Solo",
        values: &[4.0, 8.0, 60.0, 100.0, 60.0, 1.0],
    },
];

const DCGP_FORMANT_PARAMS: &[StockParam] = &[
    StockParam {
        id: "vowel",
        name: "Vowel",
        min: 0.0,
        max: 4.0,
        default: 0.0,
        unit: "",
        options: &["A", "E", "I", "O", "U"],
    },
    StockParam {
        id: "sweep",
        name: "Sweep",
        min: 0.0,
        max: 100.0,
        default: 0.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "rate",
        name: "Rate",
        min: 0.1,
        max: 5.0,
        default: 1.0,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "resonance",
        name: "Resonance",
        min: 0.5,
        max: 10.0,
        default: 4.0,
        unit: "",
        options: &[],
    },
    StockParam {
        id: "mix",
        name: "Mix",
        min: 0.0,
        max: 100.0,
        default: 80.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "level",
        name: "Level",
        min: 0.0,
        max: 100.0,
        default: 65.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DCGP_FORMANT_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Talkbox A",
        values: &[0.0, 0.0, 1.0, 4.0, 80.0, 65.0, 1.0],
    },
    StockPresetDef {
        name: "Vowel Wah",
        values: &[0.0, 80.0, 1.2, 4.5, 85.0, 65.0, 1.0],
    },
    StockPresetDef {
        name: "Robot E",
        values: &[1.0, 0.0, 1.0, 6.0, 90.0, 65.0, 1.0],
    },
    StockPresetDef {
        name: "Deep O",
        values: &[3.0, 40.0, 0.6, 3.5, 80.0, 65.0, 1.0],
    },
];

const DCGP_FREEZE_PARAMS: &[StockParam] = &[
    StockParam {
        id: "freeze",
        name: "Freeze",
        min: 0.0,
        max: 1.0,
        default: 0.0,
        unit: "",
        options: &["Off", "On"],
    },
    StockParam {
        id: "size",
        name: "Size",
        min: 0.5,
        max: 8.0,
        default: 3.0,
        unit: "s",
        options: &[],
    },
    StockParam {
        id: "tone",
        name: "Tone",
        min: 0.0,
        max: 100.0,
        default: 50.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "mix",
        name: "Mix",
        min: 0.0,
        max: 100.0,
        default: 40.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "level",
        name: "Level",
        min: 0.0,
        max: 100.0,
        default: 65.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DCGP_FREEZE_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Freeze Pad",
        values: &[1.0, 4.0, 50.0, 45.0, 65.0, 1.0],
    },
    StockPresetDef {
        name: "Drone Cloud",
        values: &[1.0, 7.0, 40.0, 50.0, 60.0, 1.0],
    },
    StockPresetDef {
        name: "Glass Halo",
        values: &[0.0, 5.0, 70.0, 40.0, 65.0, 1.0],
    },
    StockPresetDef {
        name: "Short Freeze",
        values: &[1.0, 1.5, 55.0, 35.0, 65.0, 1.0],
    },
];

// ---------------------------------------------------------------------------
// DCGP Guitar Pedal Pack 5 (Utility & Bass)
// ---------------------------------------------------------------------------

const DCGP_TUNER_PARAMS: &[StockParam] = &[
    StockParam {
        id: "mute",
        name: "Mute",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
    StockParam {
        id: "reference",
        name: "Reference",
        min: 430.0,
        max: 450.0,
        default: 440.0,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DCGP_TUNER_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Standard 440",
        values: &[1.0, 440.0, 1.0],
    },
    StockPresetDef {
        name: "Mute Off",
        values: &[0.0, 440.0, 1.0],
    },
    StockPresetDef {
        name: "Flat 432",
        values: &[1.0, 432.0, 1.0],
    },
    StockPresetDef {
        name: "Stage Tuner",
        values: &[1.0, 445.0, 1.0],
    },
];

const DCGP_BUFFER_PARAMS: &[StockParam] = &[
    StockParam {
        id: "level",
        name: "Level",
        min: 0.0,
        max: 100.0,
        default: 60.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "tone",
        name: "Tone",
        min: 0.0,
        max: 100.0,
        default: 80.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "low_cut",
        name: "Low Cut",
        min: 20.0,
        max: 500.0,
        default: 40.0,
        unit: "Hz",
        options: &[],
    },
    StockParam {
        id: "presence",
        name: "Presence",
        min: 0.0,
        max: 100.0,
        default: 50.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DCGP_BUFFER_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Clean Buffer",
        values: &[60.0, 80.0, 40.0, 50.0, 1.0],
    },
    StockPresetDef {
        name: "Line Driver",
        values: &[80.0, 70.0, 60.0, 65.0, 1.0],
    },
    StockPresetDef {
        name: "Bright Boost",
        values: &[65.0, 90.0, 80.0, 75.0, 1.0],
    },
    StockPresetDef {
        name: "Warm Cable",
        values: &[55.0, 50.0, 25.0, 35.0, 1.0],
    },
];

const DCGP_VOLUME_PARAMS: &[StockParam] = &[
    StockParam {
        id: "volume",
        name: "Volume",
        min: 0.0,
        max: 100.0,
        default: 70.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "minimum",
        name: "Minimum",
        min: 0.0,
        max: 100.0,
        default: 0.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "tone",
        name: "Tone",
        min: 0.0,
        max: 100.0,
        default: 60.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "curve",
        name: "Curve",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Linear", "Log"],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DCGP_VOLUME_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Full On",
        values: &[100.0, 0.0, 80.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Stage Level",
        values: &[65.0, 0.0, 75.0, 1.0, 1.0],
    },
    StockPresetDef {
        name: "Swell",
        values: &[40.0, 0.0, 60.0, 1.0, 1.0],
    },
    StockPresetDef {
        name: "Cut Off",
        values: &[0.0, 0.0, 70.0, 0.0, 1.0],
    },
];

const DCGP_ACOUSTIC_PARAMS: &[StockParam] = &[
    StockParam {
        id: "body",
        name: "Body",
        min: 0.0,
        max: 100.0,
        default: 55.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "air",
        name: "Air",
        min: 0.0,
        max: 100.0,
        default: 55.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "tone",
        name: "Tone",
        min: 0.0,
        max: 100.0,
        default: 65.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "level",
        name: "Level",
        min: 0.0,
        max: 100.0,
        default: 65.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DCGP_ACOUSTIC_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Steel String",
        values: &[55.0, 55.0, 65.0, 65.0, 1.0],
    },
    StockPresetDef {
        name: "Nylon",
        values: &[40.0, 35.0, 45.0, 65.0, 1.0],
    },
    StockPresetDef {
        name: "Bright Acoustic",
        values: &[45.0, 80.0, 80.0, 65.0, 1.0],
    },
    StockPresetDef {
        name: "Warm Acoustic",
        values: &[70.0, 40.0, 45.0, 65.0, 1.0],
    },
];

const DCGP_BASS_DRIVER_PARAMS: &[StockParam] = &[
    StockParam {
        id: "drive",
        name: "Drive",
        min: 0.0,
        max: 100.0,
        default: 40.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "blend",
        name: "Blend",
        min: 0.0,
        max: 100.0,
        default: 60.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "low_boost",
        name: "Low Boost",
        min: 0.0,
        max: 100.0,
        default: 40.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "tone",
        name: "Tone",
        min: 0.0,
        max: 100.0,
        default: 55.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "level",
        name: "Level",
        min: 0.0,
        max: 100.0,
        default: 65.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DCGP_BASS_DRIVER_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Warm Bass Drive",
        values: &[40.0, 60.0, 40.0, 55.0, 65.0, 1.0],
    },
    StockPresetDef {
        name: "Growl",
        values: &[70.0, 45.0, 30.0, 65.0, 60.0, 1.0],
    },
    StockPresetDef {
        name: "Fuzz Bass",
        values: &[90.0, 70.0, 25.0, 45.0, 55.0, 1.0],
    },
    StockPresetDef {
        name: "Clean Low Boost",
        values: &[20.0, 30.0, 70.0, 60.0, 65.0, 1.0],
    },
];

const DCGP_BASS_PREAMP_PARAMS: &[StockParam] = &[
    StockParam {
        id: "drive",
        name: "Drive",
        min: 0.0,
        max: 100.0,
        default: 25.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "bass",
        name: "Bass",
        min: -15.0,
        max: 15.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "mid",
        name: "Mid",
        min: -15.0,
        max: 15.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "treble",
        name: "Treble",
        min: -15.0,
        max: 15.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "level",
        name: "Level",
        min: 0.0,
        max: 100.0,
        default: 65.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DCGP_BASS_PREAMP_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Clean DI",
        values: &[0.0, 0.0, 0.0, 0.0, 65.0, 1.0],
    },
    StockPresetDef {
        name: "Warm Tube",
        values: &[35.0, 3.0, 1.0, -1.0, 65.0, 1.0],
    },
    StockPresetDef {
        name: "Rock Bass",
        values: &[55.0, 5.0, 3.0, 2.0, 60.0, 1.0],
    },
    StockPresetDef {
        name: "Scoop",
        values: &[40.0, 6.0, -3.0, 4.0, 60.0, 1.0],
    },
];

// ---------------------------------------------------------------------------
// DCGP Guitar Pedal Pack 6 (Amp-in-a-Box & Cab)
// ---------------------------------------------------------------------------

const DCGP_AMPBOX_PARAMS: &[StockParam] = &[
    StockParam {
        id: "drive",
        name: "Drive",
        min: 0.0,
        max: 100.0,
        default: 50.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "bass",
        name: "Bass",
        min: -15.0,
        max: 15.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "mid",
        name: "Mid",
        min: -15.0,
        max: 15.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "treble",
        name: "Treble",
        min: -15.0,
        max: 15.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "level",
        name: "Level",
        min: 0.0,
        max: 100.0,
        default: 65.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DCGP_TWEED_BOX_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Tweed Clean",
        values: &[20.0, 1.0, 2.0, -1.0, 65.0, 1.0],
    },
    StockPresetDef {
        name: "Tweed Blues",
        values: &[45.0, 0.0, 3.0, 0.0, 65.0, 1.0],
    },
    StockPresetDef {
        name: "Tweed Breakup",
        values: &[70.0, 0.0, 2.0, 1.0, 60.0, 1.0],
    },
    StockPresetDef {
        name: "Tweed Lead",
        values: &[90.0, -1.0, 3.0, 2.0, 60.0, 1.0],
    },
];
const DCGP_BRITISH_BOX_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Plexi Crunch",
        values: &[50.0, 1.0, 2.0, 1.0, 65.0, 1.0],
    },
    StockPresetDef {
        name: "Classic Rock",
        values: &[65.0, 0.0, 2.0, 2.0, 65.0, 1.0],
    },
    StockPresetDef {
        name: "Heavy Crunch",
        values: &[80.0, 1.0, 1.0, 2.0, 60.0, 1.0],
    },
    StockPresetDef {
        name: "Scooped Rock",
        values: &[70.0, 2.0, -2.0, 3.0, 60.0, 1.0],
    },
];
const DCGP_CLEAN_BOX_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Clean Headroom",
        values: &[10.0, 0.0, 1.0, 1.0, 65.0, 1.0],
    },
    StockPresetDef {
        name: "Chime",
        values: &[25.0, 0.0, 1.0, 3.0, 65.0, 1.0],
    },
    StockPresetDef {
        name: "Edge Of Breakup",
        values: &[50.0, 0.0, 2.0, 1.0, 65.0, 1.0],
    },
    StockPresetDef {
        name: "Jangly Clean",
        values: &[15.0, -1.0, 2.0, 3.0, 65.0, 1.0],
    },
];
const DCGP_LEAD_BOX_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Lead Crunch",
        values: &[55.0, 1.0, 2.0, 1.0, 60.0, 1.0],
    },
    StockPresetDef {
        name: "Lead Sustain",
        values: &[75.0, 2.0, 1.0, 2.0, 60.0, 1.0],
    },
    StockPresetDef {
        name: "Lead Scoop",
        values: &[85.0, 3.0, -2.0, 3.0, 55.0, 1.0],
    },
    StockPresetDef {
        name: "Lead Metal",
        values: &[95.0, 4.0, -1.0, 3.0, 55.0, 1.0],
    },
];
const DCGP_MODERN_BOX_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Modern High Gain",
        values: &[80.0, 4.0, -2.0, 3.0, 55.0, 1.0],
    },
    StockPresetDef {
        name: "Djent Tight",
        values: &[70.0, 3.0, -1.0, 4.0, 55.0, 1.0],
    },
    StockPresetDef {
        name: "Metal Rhythm",
        values: &[90.0, 5.0, -2.0, 3.0, 50.0, 1.0],
    },
    StockPresetDef {
        name: "Modern Lead",
        values: &[100.0, 3.0, 0.0, 4.0, 50.0, 1.0],
    },
];
const DCGP_CABSIM_PARAMS: &[StockParam] = &[
    StockParam {
        id: "cab",
        name: "Cab",
        min: 0.0,
        max: 4.0,
        default: 2.0,
        unit: "",
        options: &[
            "1x12 Open",
            "1x12 Closed",
            "2x12",
            "4x12 British",
            "4x10 Bass",
        ],
    },
    StockParam {
        id: "mic",
        name: "Mic",
        min: 0.0,
        max: 5.0,
        default: 0.0,
        unit: "",
        options: &[
            "Dynamic",
            "Ribbon",
            "Condenser",
            "Dynamic 421",
            "Ribbon 121",
            "Room",
        ],
    },
    StockParam {
        id: "tone",
        name: "Tone",
        min: 0.0,
        max: 100.0,
        default: 55.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "mix",
        name: "Mix",
        min: 0.0,
        max: 100.0,
        default: 100.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "level",
        name: "Level",
        min: 0.0,
        max: 100.0,
        default: 65.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
    StockParam {
        id: "ir_mode",
        name: "IR Mode",
        min: 0.0,
        max: 1.0,
        default: 0.0,
        unit: "",
        options: &["Built-in", "External IR"],
    },
];
const DCGP_CABSIM_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "4x12 Rock",
        values: &[3.0, 0.0, 55.0, 100.0, 65.0, 1.0, 0.0],
    },
    StockPresetDef {
        name: "1x12 Clean",
        values: &[0.0, 0.0, 60.0, 100.0, 65.0, 1.0, 0.0],
    },
    StockPresetDef {
        name: "Bass 4x10",
        values: &[4.0, 0.0, 55.0, 100.0, 65.0, 1.0, 0.0],
    },
    StockPresetDef {
        name: "Ribbon Warm",
        values: &[2.0, 1.0, 50.0, 100.0, 65.0, 1.0, 0.0],
    },
];

// ---------------------------------------------------------------------------
// DCAMP Guitar Amp Heads & Cabinets
// ---------------------------------------------------------------------------

const DCAMP_AMP_PARAMS: &[StockParam] = &[
    StockParam {
        id: "gain",
        name: "Gain",
        min: 0.0,
        max: 100.0,
        default: 50.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "bass",
        name: "Bass",
        min: -15.0,
        max: 15.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "mid",
        name: "Mid",
        min: -15.0,
        max: 15.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "treble",
        name: "Treble",
        min: -15.0,
        max: 15.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "presence",
        name: "Presence",
        min: -15.0,
        max: 15.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "master",
        name: "Master",
        min: 0.0,
        max: 100.0,
        default: 65.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "bright",
        name: "Bright",
        min: 0.0,
        max: 1.0,
        default: 0.0,
        unit: "",
        options: &["Off", "On"],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DCAMP_TWEED_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Tweed Clean",
        values: &[15.0, 1.0, 2.0, -1.0, 0.0, 65.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Tweed Blues",
        values: &[40.0, 0.0, 3.0, 0.0, 1.0, 65.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Tweed Breakup",
        values: &[65.0, 0.0, 2.0, 1.0, 2.0, 60.0, 1.0, 1.0],
    },
    StockPresetDef {
        name: "Tweed Lead",
        values: &[85.0, -1.0, 3.0, 2.0, 3.0, 60.0, 0.0, 1.0],
    },
];
const DCAMP_BLACKFACE_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Clean Headroom",
        values: &[10.0, 0.0, 1.0, 1.0, 1.0, 65.0, 1.0, 1.0],
    },
    StockPresetDef {
        name: "Bright Clean",
        values: &[25.0, 0.0, 1.0, 3.0, 2.0, 65.0, 1.0, 1.0],
    },
    StockPresetDef {
        name: "Edge Of Breakup",
        values: &[50.0, 0.0, 2.0, 1.0, 2.0, 65.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Pedal Platform",
        values: &[5.0, -1.0, 1.0, 2.0, 1.0, 65.0, 0.0, 1.0],
    },
];
const DCAMP_CHIME_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Chime Clean",
        values: &[20.0, 0.0, 2.0, 3.0, 1.0, 65.0, 1.0, 1.0],
    },
    StockPresetDef {
        name: "British Invasion",
        values: &[45.0, 0.0, 3.0, 2.0, 2.0, 65.0, 1.0, 1.0],
    },
    StockPresetDef {
        name: "Top Boost",
        values: &[65.0, -1.0, 3.0, 3.0, 3.0, 60.0, 1.0, 1.0],
    },
    StockPresetDef {
        name: "Jangly Lead",
        values: &[80.0, 0.0, 2.0, 3.0, 3.0, 60.0, 0.0, 1.0],
    },
];
const DCAMP_PLEXI_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Plexi Clean",
        values: &[25.0, 1.0, 1.0, 1.0, 1.0, 65.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Plexi Crunch",
        values: &[55.0, 1.0, 2.0, 1.0, 2.0, 65.0, 1.0, 1.0],
    },
    StockPresetDef {
        name: "Classic Rock",
        values: &[70.0, 0.0, 2.0, 2.0, 3.0, 65.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Plexi Lead",
        values: &[85.0, 0.0, 2.0, 2.0, 3.0, 60.0, 1.0, 1.0],
    },
];
const DCAMP_JCM_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "JCM Crunch",
        values: &[55.0, 1.0, 2.0, 2.0, 2.0, 60.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Hard Rock",
        values: &[70.0, 1.0, 2.0, 3.0, 3.0, 60.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "JCM Lead",
        values: &[85.0, 2.0, 1.0, 3.0, 3.0, 55.0, 1.0, 1.0],
    },
    StockPresetDef {
        name: "Thrash Rhythm",
        values: &[80.0, 2.0, -1.0, 3.0, 4.0, 55.0, 0.0, 1.0],
    },
];
const DCAMP_MODERN_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Modern Clean",
        values: &[20.0, 2.0, 0.0, 2.0, 2.0, 60.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Modern Rhythm",
        values: &[65.0, 4.0, -2.0, 3.0, 3.0, 55.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Modern Lead",
        values: &[85.0, 3.0, 0.0, 4.0, 4.0, 55.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Djent Tight",
        values: &[75.0, 3.0, -1.0, 4.0, 4.0, 55.0, 1.0, 1.0],
    },
];
const DCAMP_BASS_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Bass Clean",
        values: &[10.0, 2.0, 0.0, 0.0, 0.0, 65.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Bass Warm",
        values: &[35.0, 3.0, 1.0, -1.0, 0.0, 65.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Bass Rock",
        values: &[55.0, 4.0, 2.0, 1.0, 1.0, 60.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Bass Growl",
        values: &[75.0, 5.0, 2.0, 2.0, 2.0, 55.0, 0.0, 1.0],
    },
];

const DCAMP_DUMBLE_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Dumble Clean",
        values: &[15.0, 1.0, 1.0, 1.0, 1.0, 65.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Dumble Lead",
        values: &[70.0, 0.0, 3.0, 2.0, 2.0, 60.0, 0.0, 1.0],
    },
];
const DCAMP_ORANGE_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Orange Crunch",
        values: &[60.0, 2.0, 1.0, 2.0, 2.0, 65.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Orange Fuzz",
        values: &[85.0, 3.0, -1.0, 2.0, 3.0, 60.0, 0.0, 1.0],
    },
];
const DCAMP_MARK_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Mark Clean",
        values: &[20.0, 1.0, 1.0, 2.0, 2.0, 65.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Mark Lead",
        values: &[85.0, 3.0, -2.0, 3.0, 3.0, 55.0, 0.0, 1.0],
    },
];
const DCAMP_HIWATT_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "HiWatt Clean",
        values: &[15.0, 1.0, 1.0, 1.0, 1.0, 65.0, 1.0, 1.0],
    },
    StockPresetDef {
        name: "HiWatt Punch",
        values: &[55.0, 1.0, 2.0, 2.0, 2.0, 65.0, 0.0, 1.0],
    },
];
const DCAMP_SUPRO_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Supro Clean",
        values: &[20.0, 1.0, 2.0, 1.0, 1.0, 65.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Supro Drive",
        values: &[75.0, 0.0, 3.0, 2.0, 2.0, 60.0, 0.0, 1.0],
    },
];
const DCAMP_BASSMAN_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Bassman Clean",
        values: &[15.0, 2.0, 1.0, 0.0, 0.0, 65.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Bassman Drive",
        values: &[55.0, 3.0, 2.0, 1.0, 1.0, 60.0, 0.0, 1.0],
    },
];
const DCAMP_CAB_PARAMS: &[StockParam] = &[
    StockParam {
        id: "mic",
        name: "Mic",
        min: 0.0,
        max: 5.0,
        default: 0.0,
        unit: "",
        options: &[
            "Dynamic",
            "Ribbon",
            "Condenser",
            "Dynamic 421",
            "Ribbon 121",
            "Room",
        ],
    },
    StockParam {
        id: "position",
        name: "Position",
        min: 0.0,
        max: 100.0,
        default: 25.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "distance",
        name: "Distance",
        min: 0.0,
        max: 100.0,
        default: 20.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "room",
        name: "Room",
        min: 0.0,
        max: 100.0,
        default: 15.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "level",
        name: "Level",
        min: 0.0,
        max: 100.0,
        default: 65.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
    StockParam {
        id: "ir_mode",
        name: "IR Mode",
        min: 0.0,
        max: 1.0,
        default: 0.0,
        unit: "",
        options: &["Built-in", "External IR"],
    },
];
const DCAMP_CAB_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Dynamic Center",
        values: &[0.0, 25.0, 20.0, 15.0, 65.0, 1.0, 0.0],
    },
    StockPresetDef {
        name: "Ribbon Warm",
        values: &[1.0, 40.0, 35.0, 25.0, 65.0, 1.0, 0.0],
    },
    StockPresetDef {
        name: "Room Blend",
        values: &[0.0, 50.0, 50.0, 50.0, 65.0, 1.0, 0.0],
    },
    StockPresetDef {
        name: "Close Edge",
        values: &[2.0, 75.0, 10.0, 10.0, 65.0, 1.0, 0.0],
    },
];

fn plugins() -> &'static [StockPluginInfo] {
    static PLUGINS: OnceLock<Vec<StockPluginInfo>> = OnceLock::new();
    PLUGINS.get_or_init(|| {
        vec![
            StockPluginInfo {
                id: "dc-limiter",
                name: "DC Limiter",
                category: "Dynamics",
                description: "Transparent peak limiter with input drive and gain-reduction metering.",
                params: LIMITER_PARAMS,
                presets: LIMITER_PRESETS,
            },
            StockPluginInfo {
                id: "dc-reverb",
                name: "DC Reverb",
                category: "Time",
                description: "Stereo algorithmic reverb with Hall, Room and Plate modes.",
                params: REVERB_PARAMS,
                presets: REVERB_PRESETS,
            },
            StockPluginInfo {
                id: "dc-delay",
                name: "DC Delay",
                category: "Time",
                description: "Stereo and ping-pong delay with feedback tone and song-tempo sync.",
                params: DELAY_PARAMS,
                presets: DELAY_PRESETS,
            },
            StockPluginInfo {
                id: "dc-chorus",
                name: "DC Chorus",
                category: "Modulation",
                description: "Stereo chorus and ensemble for vocals, guitars and pads.",
                params: CHORUS_PARAMS,
                presets: CHORUS_PRESETS,
            },
            StockPluginInfo {
                id: "dc-saturation",
                name: "DC Saturation",
                category: "Color",
                description: "Warm, tape, tube and exciter saturation modes.",
                params: SATURATION_PARAMS,
                presets: SATURATION_PRESETS,
            },
            StockPluginInfo {
                id: "dc-width",
                name: "DC Stereo Width",
                category: "Stereo",
                description: "Mid/side stereo width, mono bass control and balance.",
                params: WIDTH_PARAMS,
                presets: WIDTH_PRESETS,
            },
            StockPluginInfo {
                id: "dc-compressor",
                name: "DC Compressor",
                category: "Dynamics",
                description: "Feed-forward compressor with makeup gain and mix control.",
                params: COMPRESSOR_PARAMS,
                presets: COMPRESSOR_PRESETS,
            },
            StockPluginInfo {
                id: "dc-gate",
                name: "DC Gate",
                category: "Dynamics",
                description: "Noise gate with hold, attack and range control.",
                params: GATE_PARAMS,
                presets: GATE_PRESETS,
            },
            StockPluginInfo {
                id: "dc-expander",
                name: "DC Expander",
                category: "Dynamics",
                description: "Downward expander for tightening quiet passages.",
                params: EXPANDER_PARAMS,
                presets: EXPANDER_PRESETS,
            },
            StockPluginInfo {
                id: "dc-deesser",
                name: "DC De-esser",
                category: "Dynamics",
                description: "Frequency-selective sibilance reducer for vocals.",
                params: DEESSER_PARAMS,
                presets: DEESSER_PRESETS,
            },
            StockPluginInfo {
                id: "dc-transient",
                name: "DC Transient Shaper",
                category: "Dynamics",
                description: "Shapes the attack and sustain of drums and plucks.",
                params: TRANSIENT_DESIGNER_PARAMS,
                presets: TRANSIENT_DESIGNER_PRESETS,
            },
            StockPluginInfo {
                id: "dc-parametric-eq",
                name: "DC Parametric EQ",
                category: "EQ",
                description: "Three-band parametric EQ with low shelf, mid peak and high shelf.",
                params: PARAMETRIC_EQ_PARAMS,
                presets: PARAMETRIC_EQ_PRESETS,
            },
            StockPluginInfo {
                id: "dc-filter",
                name: "DC Filter",
                category: "EQ",
                description: "Resonant low-pass, high-pass and band-pass filter.",
                params: FILTER_PARAMS,
                presets: FILTER_PRESETS,
            },
            StockPluginInfo {
                id: "dc-tilt-eq",
                name: "DC Tilt EQ",
                category: "EQ",
                description: "Tilt tone control around a pivot frequency.",
                params: TILT_EQ_PARAMS,
                presets: TILT_EQ_PRESETS,
            },
            StockPluginInfo {
                id: "dc-flanger",
                name: "DC Flanger",
                category: "Modulation",
                description: "Modulated-delay flanger with stereo LFO and feedback.",
                params: FLANGER_PARAMS,
                presets: FLANGER_PRESETS,
            },
            StockPluginInfo {
                id: "dc-phaser",
                name: "DC Phaser",
                category: "Modulation",
                description: "Multi-stage all-pass phaser with feedback.",
                params: PHASER_PARAMS,
                presets: PHASER_PRESETS,
            },
            StockPluginInfo {
                id: "dc-tremolo",
                name: "DC Tremolo",
                category: "Modulation",
                description: "Amplitude tremolo with sine, triangle and square shapes.",
                params: TREMOLO_PARAMS,
                presets: TREMOLO_PRESETS,
            },
            StockPluginInfo {
                id: "dc-autopan",
                name: "DC Auto-Pan",
                category: "Modulation",
                description: "Automatic stereo panning with sine and triangle LFOs.",
                params: AUTOPAN_PARAMS,
                presets: AUTOPAN_PRESETS,
            },
            StockPluginInfo {
                id: "dc-distortion",
                name: "DC Distortion",
                category: "Color",
                description: "Overdrive, hard clip and foldback distortion with tone control.",
                params: DISTORTION_PARAMS,
                presets: DISTORTION_PRESETS,
            },
            StockPluginInfo {
                id: "dc-bitcrusher",
                name: "DC Bitcrusher",
                category: "Color",
                description: "Bit-depth and sample-rate reduction for lo-fi textures.",
                params: BITCRUSHER_PARAMS,
                presets: BITCRUSHER_PRESETS,
            },
            StockPluginInfo {
                id: "dc-bass-enhancer",
                name: "DC Bass Enhancer",
                category: "Color",
                description: "Adds low-end harmonics with a saturating low band.",
                params: BASS_ENHANCER_PARAMS,
                presets: BASS_ENHANCER_PRESETS,
            },
            StockPluginInfo {
                id: "dc-gain-phase",
                name: "DC Gain / Phase",
                category: "Utility",
                description: "Gain, phase invert, channel swap and mono/stereo routing.",
                params: GAIN_PHASE_PARAMS,
                presets: GAIN_PHASE_PRESETS,
            },
            StockPluginInfo {
                id: "dc-mono-maker",
                name: "DC Mono Maker",
                category: "Utility",
                description: "Collapses low frequencies to mono below a cutoff.",
                params: MONO_MAKER_PARAMS,
                presets: MONO_MAKER_PRESETS,
            },
            StockPluginInfo {
                id: "dc-mid-side",
                name: "DC Mid/Side",
                category: "Utility",
                description: "Mid/side gain and solo controls.",
                params: MID_SIDE_PARAMS,
                presets: MID_SIDE_PRESETS,
            },
            StockPluginInfo {
                id: "dc-vocal-strip",
                name: "DC Vocal Strip",
                category: "Special",
                description: "Vocal chain: high-pass filter, presence EQ and compressor.",
                params: VOCAL_STRIP_PARAMS,
                presets: VOCAL_STRIP_PRESETS,
            },
            StockPluginInfo {
                id: "dc-maximizer",
                name: "DC Maximizer",
                category: "Special",
                description: "Loudness maximizer with soft clipping and a brickwall ceiling.",
                params: MAXIMIZER_PARAMS,
                presets: MAXIMIZER_PRESETS,
            },
            StockPluginInfo {
                id: "dc-tape",
                name: "DCVA WobbleReel 707",
                category: "Vintage",
                description: "Vintage tape saturation with bias, head bump, wow and flutter.",
                params: TAPE_PARAMS,
                presets: TAPE_PRESETS,
            },
            StockPluginInfo {
                id: "dc-valve",
                name: "DCVA GlassBottle 6L6",
                category: "Vintage",
                description: "Tube preamp with bias, warmth and presence controls.",
                params: VALVE_PARAMS,
                presets: VALVE_PRESETS,
            },
            StockPluginInfo {
                id: "dc-opto",
                name: "DCVA LazyLamp 2",
                category: "Vintage",
                description: "Optical compressor with program-dependent release and sidechain high-pass.",
                params: OPTO_PARAMS,
                presets: OPTO_PRESETS,
            },
            StockPluginInfo {
                id: "dc-fet",
                name: "DCVA FETSnap 420",
                category: "Vintage",
                description: "Fast FET peak limiter with selectable ratios and GR/+8/+4/OFF meter switch.",
                params: FET_PARAMS,
                presets: FET_PRESETS,
            },
            StockPluginInfo {
                id: "dc-bus-comp",
                name: "DCVA GlueBus 400",
                category: "Vintage",
                description: "VCA bus compressor with selectable attack, release and auto release.",
                params: BUS_COMP_PARAMS,
                presets: BUS_COMP_PRESETS,
            },
            StockPluginInfo {
                id: "dc-spring",
                name: "DCVA BoingTank Reverb",
                category: "Vintage",
                description: "Dispersive spring reverb tank with dwell, decay and tone.",
                params: SPRING_PARAMS,
                presets: SPRING_PRESETS,
            },
            StockPluginInfo {
                id: "dc-space-echo",
                name: "DCVA Echo 301",
                category: "Vintage",
                description: "Vintage tape echo with multi-head delay, spring reverb, wow, flutter and tone shaping.",
                params: SPACE_ECHO_PARAMS,
                presets: SPACE_ECHO_PRESETS,
            },
            StockPluginInfo {
                id: "dc-rotary",
                name: "DCVA WhirlCab 47",
                category: "Vintage",
                description: "Rotary speaker cabinet with slow, fast and brake speeds, horn and drum rotors.",
                params: ROTARY_PARAMS,
                presets: ROTARY_PRESETS,
            },
            StockPluginInfo {
                id: "dc-plate",
                name: "DCVA SteelPlate 14",
                category: "Vintage",
                description: "Vintage steel plate reverb with damping, pre-delay, tone controls and stereo width.",
                params: PLATE_PARAMS,
                presets: PLATE_PRESETS,
            },
            StockPluginInfo {
                id: "dc-vari-mu",
                name: "DCVA VariGlow 67",
                category: "Vintage",
                description: "Vari-mu tube compressor with selectable time constants, stereo link and tube drive.",
                params: VARI_MU_PARAMS,
                presets: VARI_MU_PRESETS,
            },
            StockPluginInfo {
                id: "dc-tube-eq",
                name: "DCVA Tone EQ-1",
                category: "Vintage",
                description: "Passive tube program EQ with low/high boost and cut, bandwidth and attenuator select.",
                params: TUBE_EQ_PARAMS,
                presets: TUBE_EQ_PRESETS,
            },
            StockPluginInfo {
                id: "dc-dimension",
                name: "DCVA Wide D",
                category: "Vintage",
                description: "Dimension D style stereo chorus and spatial widener with four modes.",
                params: DIMENSION_PARAMS,
                presets: DIMENSION_PRESETS,
            },
            StockPluginInfo {
                id: "dc-master-eq",
                name: "DCVA Master EQ-M",
                category: "Vintage",
                description: "Mastering EQ with low, mid and high bands, mid Q and output trim.",
                params: MASTER_EQ_PARAMS,
                presets: MASTER_EQ_PRESETS,
            },
            StockPluginInfo {
                id: "dc-digital-reverb",
                name: "DCVA Reverb 24",
                category: "Vintage",
                description: "1980s digital reverb with eight programs, decay, pre-delay and tone shaping.",
                params: DIGITAL_REVERB_PARAMS,
                presets: DIGITAL_REVERB_PRESETS,
            },
            StockPluginInfo {
                id: "dc-harmonizer",
                name: "DCVA Harmo 91",
                category: "Vintage",
                description: "Vintage pitch shifter and harmonizer with delay, feedback and anti-feedback.",
                params: HARMONIZER_PARAMS,
                presets: HARMONIZER_PRESETS,
            },
            StockPluginInfo {
                id: "dc-digital-delay",
                name: "DCVA Delay 290",
                category: "Vintage",
                description: "Dynamic digital delay with modulation, stereo modes and tone controls.",
                params: DIGITAL_DELAY_PARAMS,
                presets: DIGITAL_DELAY_PRESETS,
            },
            StockPluginInfo {
                id: "dc-console-pre",
                name: "DCVA Desk 73",
                category: "Vintage",
                description: "Console preamp with high-pass filter, three-band EQ and output fader.",
                params: CONSOLE_PRE_PARAMS,
                presets: CONSOLE_PRE_PRESETS,
            },
            StockPluginInfo {
                id: "dc-vca-comp",
                name: "DCVA Squash 160",
                category: "Vintage",
                description: "VCA compressor with threshold, compression, output gain and selectable meter.",
                params: VCA_COMP_PARAMS,
                presets: VCA_COMP_PRESETS,
            },
            StockPluginInfo {
                id: "dc-bbd-flanger",
                name: "DCVA Flange",
                category: "Vintage",
                description: "BBD flanger and doubler with manual sweep, speed, mix and regeneration.",
                params: BBD_FLANGER_PARAMS,
                presets: BBD_FLANGER_PRESETS,
            },
            StockPluginInfo {
                id: "dc-drawmer-gate",
                name: "DCVA Gate 201",
                category: "Vintage",
                description: "Gate and ducker with key filter, attack, hold, decay and range controls.",
                params: DRAW_MER_GATE_PARAMS,
                presets: DRAW_MER_GATE_PRESETS,
            },
            StockPluginInfo {
                id: "dc-drum-echo",
                name: "DCVA Drum Echo",
                category: "Vintage",
                description: "Magnetic drum echo with four heads, swell, tone and reverb controls.",
                params: DRUM_ECHO_PARAMS,
                presets: DRUM_ECHO_PRESETS,
            },
            StockPluginInfo {
                id: "dc-cassette",
                name: "DCVA Cassette",
                category: "Vintage",
                description: "Vintage cassette deck with tape types, noise reduction, bias and dual VU meters.",
                params: CASSETTE_PARAMS,
                presets: CASSETTE_PRESETS,
            },
            StockPluginInfo {
                id: "dc-graphic-eq",
                name: "DCVA Graphic 560",
                category: "Vintage",
                description: "Ten-band graphic equalizer with output trim and IN/Power switches.",
                params: GRAPHIC_EQ_PARAMS,
                presets: GRAPHIC_EQ_PRESETS,
            },
            StockPluginInfo {
                id: "dc-diode-comp",
                name: "DCVA Diode 2254",
                category: "Vintage",
                description: "Diode-bridge compressor and limiter with threshold, ratio and recovery controls.",
                params: DIODE_COMP_PARAMS,
                presets: DIODE_COMP_PRESETS,
            },
            StockPluginInfo {
                id: "dc-exciter",
                name: "DCVA Exciter",
                category: "Vintage",
                description: "Vintage aural exciter with mode, drive, tune and mix controls.",
                params: EXCITER_PARAMS,
                presets: EXCITER_PRESETS,
            },
            StockPluginInfo {
                id: "dc-subharmonic",
                name: "DCVA Sub 120",
                category: "Vintage",
                description: "Subharmonic synthesizer with two bands, drive and low-pass controls.",
                params: SUBHARMONIC_PARAMS,
                presets: SUBHARMONIC_PRESETS,
            },
            StockPluginInfo {
                id: "dc-transient-designer",
                name: "DCVA Transient TD",
                category: "Vintage",
                description: "Transient designer with attack, sustain, output and link controls.",
                params: TRANSIENT_PARAMS,
                presets: TRANSIENT_PRESETS,
            },
            StockPluginInfo {
                id: "dc-omnipressor",
                name: "DCVA Omni 74",
                category: "Vintage",
                description: "Dynamic effects processor with compression, expansion and limiting.",
                params: OMNIPRESSOR_PARAMS,
                presets: OMNIPRESSOR_PRESETS,
            },
            StockPluginInfo {
                id: "dcs-multiband-comp",
                name: "DCS MultiBand Comp",
                category: "Studio",
                description: "Four-band compressor with adjustable crossovers, per-band solo and bypass.",
                params: DCS_MULTIBAND_COMP_PARAMS,
                presets: DCS_MULTIBAND_COMP_PRESETS,
            },
            StockPluginInfo {
                id: "dcs-dynamic-eq",
                name: "DCS Dynamic EQ",
                category: "Studio",
                description: "Four-band dynamic equalizer whose gain follows the signal level above threshold.",
                params: DCS_DYNAMIC_EQ_PARAMS,
                presets: DCS_DYNAMIC_EQ_PRESETS,
            },
            StockPluginInfo {
                id: "dcs-truepeak",
                name: "DCS TruePeak Limiter",
                category: "Studio",
                description: "Lookahead true-peak limiter with inter-sample peak detection and release control.",
                params: DCS_TRUEPEAK_PARAMS,
                presets: DCS_TRUEPEAK_PRESETS,
            },
            StockPluginInfo {
                id: "dcs-deesser-pro",
                name: "DCS DeEsser Pro",
                category: "Studio",
                description: "Split-band de-esser with selectable frequency, Q, range and timing.",
                params: DCS_DEESSER_PRO_PARAMS,
                presets: DCS_DEESSER_PRO_PRESETS,
            },
            StockPluginInfo {
                id: "dcs-channel-strip",
                name: "DCS Channel Strip",
                category: "Studio",
                description: "Preamp, three-band EQ, compressor and gate in one channel strip.",
                params: DCS_CHANNEL_STRIP_PARAMS,
                presets: DCS_CHANNEL_STRIP_PRESETS,
            },
            StockPluginInfo {
                id: "dcs-multiband-drive",
                name: "DCS MultiBand Drive",
                category: "Studio",
                description: "Three-band tape, tube and exciter saturation with per-band drive and mix.",
                params: DCS_MULTIBAND_DRIVE_PARAMS,
                presets: DCS_MULTIBAND_DRIVE_PRESETS,
            },
            StockPluginInfo {
                id: "dcs-denoise",
                name: "DCS DeNoise",
                category: "Studio",
                description: "Spectral noise reduction with a learnable noise profile and adjustable smoothing.",
                params: DCS_DENOISE_PARAMS,
                presets: DCS_DENOISE_PRESETS,
            },
            StockPluginInfo {
                id: "dcs-dehum",
                name: "DCS DeHum",
                category: "Studio",
                description: "Removes 50 Hz or 60 Hz mains hum and selectable harmonics with a depth control.",
                params: DCS_DEHUM_PARAMS,
                presets: DCS_DEHUM_PRESETS,
            },
            StockPluginInfo {
                id: "dcs-declick",
                name: "DCS DeClick",
                category: "Studio",
                description: "Click and crackle removal using median filtering with Clicks and Crackle modes.",
                params: DCS_DECLICK_PARAMS,
                presets: DCS_DECLICK_PRESETS,
            },
            StockPluginInfo {
                id: "dcs-dereverb",
                name: "DCS DeReverb",
                category: "Studio",
                description: "Reduces reverb tails and room ambience in recorded and karaoke audio.",
                params: DCS_DEREVERB_PARAMS,
                presets: DCS_DEREVERB_PRESETS,
            },
            StockPluginInfo {
                id: "dcs-phasescope",
                name: "DCS PhaseScope",
                category: "Studio",
                description: "Pass-through stereo goniometer with phase correlation and scope zoom.",
                params: DCS_PHASESCOPE_PARAMS,
                presets: DCS_PHASESCOPE_PRESETS,
            },
            StockPluginInfo {
                id: "dcs-spectrum",
                name: "DCS Spectrum",
                category: "Studio",
                description: "Pass-through 48-band logarithmic spectrum analyser with decay and gain.",
                params: DCS_SPECTRUM_PARAMS,
                presets: DCS_SPECTRUM_PRESETS,
            },
            StockPluginInfo {
                id: "dcs-convolution",
                name: "DCS Convolution",
                category: "Studio",
                description: "Convolution reverb with built-in room, plate, hall, cathedral, chamber and spring responses.",
                params: DCS_CONVOLUTION_PARAMS,
                presets: DCS_CONVOLUTION_PRESETS,
            },
            StockPluginInfo {
                id: "dcs-pitchfix",
                name: "DCS PitchFix",
                category: "Studio",
                description: "Monophonic vocal pitch correction with selectable key, scale, retune speed and formant.",
                params: DCS_PITCHFIX_PARAMS,
                presets: DCS_PITCHFIX_PRESETS,
            },
            StockPluginInfo {
                id: "dcs-shimmer",
                name: "DCS Shimmer",
                category: "Studio",
                description: "Shimmer and freeze reverb with octave, fifth and stacked pitch feedback.",
                params: DCS_SHIMMER_PARAMS,
                presets: DCS_SHIMMER_PRESETS,
            },
            StockPluginInfo {
                id: "dcs-vocoder",
                name: "DCS Vocoder",
                category: "Studio",
                description: "Multi-band vocoder with internal saw, noise, stereo-right and sidechain carriers.",
                params: DCS_VOCODER_PARAMS,
                presets: DCS_VOCODER_PRESETS,
            },
            StockPluginInfo {
                id: "dcs-ringmod",
                name: "DCS RingMod",
                category: "Studio",
                description: "Ring modulator with sine, square and triangle carriers plus dry/wet mix.",
                params: DCS_RINGMOD_PARAMS,
                presets: DCS_RINGMOD_PRESETS,
            },
            StockPluginInfo {
                id: "dcs-loudness",
                name: "DCS Loudness",
                category: "Studio",
                description: "Pass-through loudness and true-peak meter with short-term and integrated LUFS.",
                params: DCS_LOUDNESS_PARAMS,
                presets: DCS_LOUDNESS_PRESETS,
            },
            StockPluginInfo {
                id: "dcs-harmonizer",
                name: "DCS Harmonizer",
                category: "Studio",
                description: "Key and scale aware diatonic vocal harmonizer with two harmony voices, formant and stereo spread.",
                params: DCS_HARMONIZER_PARAMS,
                presets: DCS_HARMONIZER_PRESETS,
            },
            StockPluginInfo {
                id: "dcs-vocal-rider",
                name: "DCS Vocal Rider",
                category: "Studio",
                description: "Automatic vocal level rider with target level, speed, maximum gain and gate threshold.",
                params: DCS_VOCAL_RIDER_PARAMS,
                presets: DCS_VOCAL_RIDER_PRESETS,
            },
            StockPluginInfo {
                id: "dcs-deplosive",
                name: "DCS DePlosive",
                category: "Studio",
                description: "Dynamic low-frequency plosive and breath remover for vocals.",
                params: DCS_DEPLOSIVE_PARAMS,
                presets: DCS_DEPLOSIVE_PRESETS,
            },
            StockPluginInfo {
                id: "dcs-ensemble",
                name: "DCS Ensemble",
                category: "Studio",
                description: "Multi-voice stereo chorus ensemble with 2 to 8 voices, width, tone and mix.",
                params: DCS_ENSEMBLE_PARAMS,
                presets: DCS_ENSEMBLE_PRESETS,
            },
            StockPluginInfo {
                id: "dcs-stereo-delay",
                name: "DCS Stereo Delay",
                category: "Studio",
                description: "Dual-channel stereo delay with cross feedback, filtering and modulation.",
                params: DCS_STEREO_DELAY_PARAMS,
                presets: DCS_STEREO_DELAY_PRESETS,
            },
            StockPluginInfo {
                id: "dcs-imager",
                name: "DCS Stereo Imager",
                category: "Studio",
                description: "Three-band stereo width and mono bass imager with output gain.",
                params: DCS_IMAGER_PARAMS,
                presets: DCS_IMAGER_PRESETS,
            },
            StockPluginInfo {
                id: "dcgp-overdrive",
                name: "DCGP Overdrive",
                category: "Pedal",
                description: "Tube-screamer style overdrive pedal with mid-focused clipping, tone and level.",
                params: DCGP_OVERDRIVE_PARAMS,
                presets: DCGP_OVERDRIVE_PRESETS,
            },
            StockPluginInfo {
                id: "dcgp-distortion",
                name: "DCGP Distortion",
                category: "Pedal",
                description: "Rat-style distortion pedal with hard clipping, filter tone and level.",
                params: DCGP_DISTORTION_PARAMS,
                presets: DCGP_DISTORTION_PRESETS,
            },
            StockPluginInfo {
                id: "dcgp-fuzz",
                name: "DCGP Fuzz",
                category: "Pedal",
                description: "Two-stage fuzz pedal with sustain, scooped tone stack and level.",
                params: DCGP_FUZZ_PARAMS,
                presets: DCGP_FUZZ_PRESETS,
            },
            StockPluginInfo {
                id: "dcgp-boost",
                name: "DCGP Boost",
                category: "Pedal",
                description: "Clean and treble boost pedal with boost amount, tone and output level.",
                params: DCGP_BOOST_PARAMS,
                presets: DCGP_BOOST_PRESETS,
            },
            StockPluginInfo {
                id: "dcgp-compressor",
                name: "DCGP Compressor",
                category: "Pedal",
                description: "Guitar compressor pedal with sustain, attack, tone and level.",
                params: DCGP_COMPRESSOR_PARAMS,
                presets: DCGP_COMPRESSOR_PRESETS,
            },
            StockPluginInfo {
                id: "dcgp-gate",
                name: "DCGP Noise Gate",
                category: "Pedal",
                description: "Guitar noise gate pedal with threshold, decay and range controls.",
                params: DCGP_GATE_PARAMS,
                presets: DCGP_GATE_PRESETS,
            },
            StockPluginInfo {
                id: "dcgp-chorus",
                name: "DCGP Chorus",
                category: "Pedal",
                description: "Analog-style stereo chorus pedal with rate, depth, mix and level.",
                params: DCGP_CHORUS_PARAMS,
                presets: DCGP_CHORUS_PRESETS,
            },
            StockPluginInfo {
                id: "dcgp-flanger",
                name: "DCGP Flanger",
                category: "Pedal",
                description: "Classic flanger pedal with rate, depth, signed feedback, mix and level.",
                params: DCGP_FLANGER_PARAMS,
                presets: DCGP_FLANGER_PRESETS,
            },
            StockPluginInfo {
                id: "dcgp-phaser",
                name: "DCGP Phaser",
                category: "Pedal",
                description: "Four-stage analog-style phaser pedal with rate, depth, feedback, mix and level.",
                params: DCGP_PHASER_PARAMS,
                presets: DCGP_PHASER_PRESETS,
            },
            StockPluginInfo {
                id: "dcgp-tremolo",
                name: "DCGP Tremolo",
                category: "Pedal",
                description: "Bias-style tremolo pedal with rate, depth, waveform and level.",
                params: DCGP_TREMOLO_PARAMS,
                presets: DCGP_TREMOLO_PRESETS,
            },
            StockPluginInfo {
                id: "dcgp-univibe",
                name: "DCGP Uni-Vibe",
                category: "Pedal",
                description: "Uni-vibe style chorus/vibrato pedal with rate, depth, tone, mode and level.",
                params: DCGP_UNIVIBE_PARAMS,
                presets: DCGP_UNIVIBE_PRESETS,
            },
            StockPluginInfo {
                id: "dcgp-autowah",
                name: "DCGP Auto-Wah",
                category: "Pedal",
                description: "Envelope-controlled auto-wah filter pedal with sensitivity, resonance, mode, mix and level.",
                params: DCGP_AUTOWAH_PARAMS,
                presets: DCGP_AUTOWAH_PRESETS,
            },
            StockPluginInfo {
                id: "dcgp-analog-delay",
                name: "DCGP Analog Delay",
                category: "Pedal",
                description: "Warm analog-style delay pedal with time, feedback, modulation, mix and level.",
                params: DCGP_ANALOG_DELAY_PARAMS,
                presets: DCGP_ANALOG_DELAY_PRESETS,
            },
            StockPluginInfo {
                id: "dcgp-digital-delay",
                name: "DCGP Digital Delay",
                category: "Pedal",
                description: "Clean digital delay pedal with time, feedback, tone, mix, level and host tempo sync.",
                params: DCGP_DIGITAL_DELAY_PARAMS,
                presets: DCGP_DIGITAL_DELAY_PRESETS,
            },
            StockPluginInfo {
                id: "dcgp-spring-reverb",
                name: "DCGP Spring Reverb",
                category: "Pedal",
                description: "Spring tank reverb pedal with dwell, decay, tone, mix and level.",
                params: DCGP_SPRING_REVERB_PARAMS,
                presets: DCGP_SPRING_REVERB_PRESETS,
            },
            StockPluginInfo {
                id: "dcgp-plate-reverb",
                name: "DCGP Plate Reverb",
                category: "Pedal",
                description: "Plate reverb pedal with decay, tone, pre-delay, mix and level.",
                params: DCGP_PLATE_REVERB_PARAMS,
                presets: DCGP_PLATE_REVERB_PRESETS,
            },
            StockPluginInfo {
                id: "dcgp-octave",
                name: "DCGP Octave",
                category: "Pedal",
                description: "Polyphonic-style octave pedal with dry, sub octave, octave up, two octaves up and tone.",
                params: DCGP_OCTAVE_PARAMS,
                presets: DCGP_OCTAVE_PRESETS,
            },
            StockPluginInfo {
                id: "dcgp-graphic-eq",
                name: "DCGP Graphic EQ",
                category: "Pedal",
                description: "Seven-band guitar graphic EQ pedal with output level.",
                params: DCGP_GRAPHIC_EQ_PARAMS,
                presets: DCGP_GRAPHIC_EQ_PRESETS,
            },
            StockPluginInfo {
                id: "dcgp-synth",
                name: "DCGP Synth",
                category: "Pedal",
                description: "Monophonic guitar synth pedal with saw/square oscillator tracking, filter, resonance, mix and level.",
                params: DCGP_SYNTH_PARAMS,
                presets: DCGP_SYNTH_PRESETS,
            },
            StockPluginInfo {
                id: "dcgp-harmonizer",
                name: "DCGP Harmonizer",
                category: "Pedal",
                description: "Key and scale aware harmony pedal with one diatonic voice, mix and level.",
                params: DCGP_HARMONIZER_PARAMS,
                presets: DCGP_HARMONIZER_PRESETS,
            },
            StockPluginInfo {
                id: "dcgp-ringmod",
                name: "DCGP RingMod",
                category: "Pedal",
                description: "Ring modulator pedal with frequency, sine/square/triangle carrier, mix and level.",
                params: DCGP_RINGMOD_PARAMS,
                presets: DCGP_RINGMOD_PRESETS,
            },
            StockPluginInfo {
                id: "dcgp-bitcrusher",
                name: "DCGP Bitcrusher",
                category: "Pedal",
                description: "Lo-fi bitcrusher pedal with bits, downsampling, tone, mix and level.",
                params: DCGP_BITCRUSHER_PARAMS,
                presets: DCGP_BITCRUSHER_PRESETS,
            },
            StockPluginInfo {
                id: "dcgp-formant",
                name: "DCGP Formant",
                category: "Pedal",
                description: "Talkbox-style vowel formant filter pedal with A/E/I/O/U vowels, sweep, rate, resonance, mix and level.",
                params: DCGP_FORMANT_PARAMS,
                presets: DCGP_FORMANT_PRESETS,
            },
            StockPluginInfo {
                id: "dcgp-freeze",
                name: "DCGP Freeze",
                category: "Pedal",
                description: "Freeze and drone reverb pedal with freeze switch, size, tone, mix and level.",
                params: DCGP_FREEZE_PARAMS,
                presets: DCGP_FREEZE_PRESETS,
            },
            StockPluginInfo {
                id: "dcgp-tuner",
                name: "DCGP Tuner",
                category: "Pedal",
                description: "Chromatic tuner pedal with mute and adjustable A4 reference.",
                params: DCGP_TUNER_PARAMS,
                presets: DCGP_TUNER_PRESETS,
            },
            StockPluginInfo {
                id: "dcgp-buffer",
                name: "DCGP Buffer",
                category: "Pedal",
                description: "Clean buffer and line driver pedal with level, tone, low cut and presence.",
                params: DCGP_BUFFER_PARAMS,
                presets: DCGP_BUFFER_PRESETS,
            },
            StockPluginInfo {
                id: "dcgp-volume",
                name: "DCGP Volume",
                category: "Pedal",
                description: "Volume pedal with volume, minimum, tone and linear/log curve.",
                params: DCGP_VOLUME_PARAMS,
                presets: DCGP_VOLUME_PRESETS,
            },
            StockPluginInfo {
                id: "dcgp-acoustic",
                name: "DCGP Acoustic Sim",
                category: "Pedal",
                description: "Acoustic guitar simulator pedal with body resonance, air, tone and level.",
                params: DCGP_ACOUSTIC_PARAMS,
                presets: DCGP_ACOUSTIC_PRESETS,
            },
            StockPluginInfo {
                id: "dcgp-bass-driver",
                name: "DCGP Bass Driver",
                category: "Pedal",
                description: "Bass overdrive pedal with clean blend, low boost, tone and level.",
                params: DCGP_BASS_DRIVER_PARAMS,
                presets: DCGP_BASS_DRIVER_PRESETS,
            },
            StockPluginInfo {
                id: "dcgp-bass-preamp",
                name: "DCGP Bass Preamp",
                category: "Pedal",
                description: "Bass preamp and DI pedal with drive, three-band EQ and level.",
                params: DCGP_BASS_PREAMP_PARAMS,
                presets: DCGP_BASS_PREAMP_PRESETS,
            },
            StockPluginInfo {
                id: "dcgp-tweed-box",
                name: "DCGP Tweed Box",
                category: "Pedal",
                description: "Tweed-style amp-in-a-box pedal with drive, bass, mid, treble and level.",
                params: DCGP_AMPBOX_PARAMS,
                presets: DCGP_TWEED_BOX_PRESETS,
            },
            StockPluginInfo {
                id: "dcgp-british-box",
                name: "DCGP British Box",
                category: "Pedal",
                description: "British crunch amp-in-a-box pedal with drive, bass, mid, treble and level.",
                params: DCGP_AMPBOX_PARAMS,
                presets: DCGP_BRITISH_BOX_PRESETS,
            },
            StockPluginInfo {
                id: "dcgp-clean-box",
                name: "DCGP Clean Box",
                category: "Pedal",
                description: "Clean and edge-of-breakup amp-in-a-box pedal with drive, bass, mid, treble and level.",
                params: DCGP_AMPBOX_PARAMS,
                presets: DCGP_CLEAN_BOX_PRESETS,
            },
            StockPluginInfo {
                id: "dcgp-lead-box",
                name: "DCGP Lead Box",
                category: "Pedal",
                description: "High-gain lead amp-in-a-box pedal with drive, bass, mid, treble and level.",
                params: DCGP_AMPBOX_PARAMS,
                presets: DCGP_LEAD_BOX_PRESETS,
            },
            StockPluginInfo {
                id: "dcgp-modern-box",
                name: "DCGP Modern Box",
                category: "Pedal",
                description: "Modern high-gain amp-in-a-box pedal with drive, bass, mid, treble and level.",
                params: DCGP_AMPBOX_PARAMS,
                presets: DCGP_MODERN_BOX_PRESETS,
            },
            StockPluginInfo {
                id: "dcgp-cab-sim",
                name: "DCGP Cab Sim",
                category: "Pedal",
                description: "Built-in cabinet simulator pedal with five cab voicings, three mic voicings, tone, mix and level.",
                params: DCGP_CABSIM_PARAMS,
                presets: DCGP_CABSIM_PRESETS,
            },
            StockPluginInfo {
                id: "dcamp-tweed",
                name: "DCAMP Tweed",
                category: "Amp",
                description: "Tweed-style guitar amp head with early breakup, warm cleans and blues drive.",
                params: DCAMP_AMP_PARAMS,
                presets: DCAMP_TWEED_PRESETS,
            },
            StockPluginInfo {
                id: "dcamp-blackface",
                name: "DCAMP Blackface",
                category: "Amp",
                description: "Blackface-style clean guitar amp head with high headroom and bright sparkle.",
                params: DCAMP_AMP_PARAMS,
                presets: DCAMP_BLACKFACE_PRESETS,
            },
            StockPluginInfo {
                id: "dcamp-chime",
                name: "DCAMP Chime",
                category: "Amp",
                description: "British chime guitar amp head with glassy cleans and light crunch.",
                params: DCAMP_AMP_PARAMS,
                presets: DCAMP_CHIME_PRESETS,
            },
            StockPluginInfo {
                id: "dcamp-plexi",
                name: "DCAMP Plexi",
                category: "Amp",
                description: "British Plexi-style guitar amp head with classic rock crunch.",
                params: DCAMP_AMP_PARAMS,
                presets: DCAMP_PLEXI_PRESETS,
            },
            StockPluginInfo {
                id: "dcamp-jcm",
                name: "DCAMP JCM Lead",
                category: "Amp",
                description: "British JCM-style guitar amp head with rock and lead tones.",
                params: DCAMP_AMP_PARAMS,
                presets: DCAMP_JCM_PRESETS,
            },
            StockPluginInfo {
                id: "dcamp-modern",
                name: "DCAMP Modern",
                category: "Amp",
                description: "Modern high-gain guitar amp head with tight lows and aggressive lead voicing.",
                params: DCAMP_AMP_PARAMS,
                presets: DCAMP_MODERN_PRESETS,
            },
            StockPluginInfo {
                id: "dcamp-bass",
                name: "DCAMP Bass",
                category: "Amp",
                description: "Bass guitar amp head with clean, warm and growl voicings.",
                params: DCAMP_AMP_PARAMS,
                presets: DCAMP_BASS_PRESETS,
            },
            StockPluginInfo {
                id: "dcamp-cab-tweed-112",
                name: "DCAMP 1x12 Tweed Open",
                category: "Cab",
                description: "Open-back 1x12 tweed-style guitar cabinet with speaker resonance and room.",
                params: DCAMP_CAB_PARAMS,
                presets: DCAMP_CAB_PRESETS,
            },
            StockPluginInfo {
                id: "dcamp-cab-blackface-112",
                name: "DCAMP 1x12 Blackface Open",
                category: "Cab",
                description: "Open-back 1x12 blackface-style guitar cabinet with bright clean response.",
                params: DCAMP_CAB_PARAMS,
                presets: DCAMP_CAB_PRESETS,
            },
            StockPluginInfo {
                id: "dcamp-cab-british-212",
                name: "DCAMP 2x12 British Closed",
                category: "Cab",
                description: "Closed-back 2x12 British guitar cabinet with tight low end and crunch.",
                params: DCAMP_CAB_PARAMS,
                presets: DCAMP_CAB_PRESETS,
            },
            StockPluginInfo {
                id: "dcamp-cab-greenback-412",
                name: "DCAMP 4x12 Greenback",
                category: "Cab",
                description: "4x12 guitar cabinet with vintage British Greenback-style speakers.",
                params: DCAMP_CAB_PARAMS,
                presets: DCAMP_CAB_PRESETS,
            },
            StockPluginInfo {
                id: "dcamp-cab-v30-412",
                name: "DCAMP 4x12 V30",
                category: "Cab",
                description: "4x12 modern guitar cabinet with V30-style speakers and strong presence.",
                params: DCAMP_CAB_PARAMS,
                presets: DCAMP_CAB_PRESETS,
            },
            StockPluginInfo {
                id: "dcamp-cab-bass-410",
                name: "DCAMP 4x10 Bass",
                category: "Cab",
                description: "4x10 bass cabinet with deep low end and controlled highs.",
                params: DCAMP_CAB_PARAMS,
                presets: DCAMP_CAB_PRESETS,
            },
            StockPluginInfo { id: "dcamp-dumble", name: "DCAMP Dumble", category: "Amp", description: "Boutique smooth guitar amp head with singing sustain.", params: DCAMP_AMP_PARAMS, presets: DCAMP_DUMBLE_PRESETS },
            StockPluginInfo { id: "dcamp-orange", name: "DCAMP Orange", category: "Amp", description: "British fuzzy crunch guitar amp head.", params: DCAMP_AMP_PARAMS, presets: DCAMP_ORANGE_PRESETS },
            StockPluginInfo { id: "dcamp-mark", name: "DCAMP Mark", category: "Amp", description: "Mesa Mark style lead guitar amp head.", params: DCAMP_AMP_PARAMS, presets: DCAMP_MARK_PRESETS },
            StockPluginInfo { id: "dcamp-hiwatt", name: "DCAMP HiWatt", category: "Amp", description: "Big clean and punchy British guitar amp head.", params: DCAMP_AMP_PARAMS, presets: DCAMP_HIWATT_PRESETS },
            StockPluginInfo { id: "dcamp-supro", name: "DCAMP Supro", category: "Amp", description: "Small vintage American guitar amp head.", params: DCAMP_AMP_PARAMS, presets: DCAMP_SUPRO_PRESETS },
            StockPluginInfo { id: "dcamp-bassman", name: "DCAMP Bassman", category: "Amp", description: "Tweed Bassman style guitar and bass amp head.", params: DCAMP_AMP_PARAMS, presets: DCAMP_BASSMAN_PRESETS },
            StockPluginInfo { id: "dcamp-cab-1x8", name: "DCAMP 1x8 Small", category: "Cab", description: "Small 1x8 open guitar cabinet.", params: DCAMP_CAB_PARAMS, presets: DCAMP_CAB_PRESETS },
            StockPluginInfo { id: "dcamp-cab-1x10", name: "DCAMP 1x10 Open", category: "Cab", description: "Open 1x10 guitar cabinet.", params: DCAMP_CAB_PARAMS, presets: DCAMP_CAB_PRESETS },
            StockPluginInfo { id: "dcamp-cab-1x15-bass", name: "DCAMP 1x15 Bass", category: "Cab", description: "Deep 1x15 bass cabinet.", params: DCAMP_CAB_PARAMS, presets: DCAMP_CAB_PRESETS },
            StockPluginInfo { id: "dcamp-cab-2x10-bass", name: "DCAMP 2x10 Bass", category: "Cab", description: "Punchy 2x10 bass cabinet.", params: DCAMP_CAB_PARAMS, presets: DCAMP_CAB_PRESETS },
            StockPluginInfo { id: "dcamp-cab-2x12-open", name: "DCAMP 2x12 Open British", category: "Cab", description: "Open-back 2x12 British guitar cabinet.", params: DCAMP_CAB_PARAMS, presets: DCAMP_CAB_PRESETS },
            StockPluginInfo { id: "dcamp-cab-4x12-alnico", name: "DCAMP 4x12 Alnico", category: "Cab", description: "4x12 alnico speaker guitar cabinet.", params: DCAMP_CAB_PARAMS, presets: DCAMP_CAB_PRESETS },
            StockPluginInfo { id: "dcgp-looper", name: "DCGP Looper", category: "Pedal", description: "25 second stereo looper pedal with record, play, overdub and clear.", params: DCGP_LOOPER_PARAMS, presets: DCGP_LOOPER_PRESETS },
            StockPluginInfo { id: "dcs-spectrogram", name: "DCS Spectrogram", category: "Studio", description: "Pass-through 48-band scrolling spectrogram analyser.", params: DCS_SPECTROGRAM_PARAMS, presets: DCS_SPECTROGRAM_PRESETS },
            StockPluginInfo { id: "dcs-oscilloscope", name: "DCS Oscilloscope", category: "Studio", description: "Pass-through oscilloscope waveform analyser.", params: DCS_OSCILLOSCOPE_PARAMS, presets: DCS_OSCILLOSCOPE_PRESETS },
        ]
    })
}

/// Every built-in stock plug-in, in browser order.
pub fn stock_plugins() -> &'static [StockPluginInfo] {
    plugins()
}

/// Looks up a stock plug-in by its stable id.
pub fn stock_plugin_info(id: &str) -> Option<&'static StockPluginInfo> {
    plugins().iter().find(|plugin| plugin.id == id)
}

/// Clamps a parameter list to the plug-in's ranges, filling missing values
/// with defaults.
pub fn normalise_values(info: &StockPluginInfo, values: &[f32]) -> Vec<f32> {
    info.params
        .iter()
        .enumerate()
        .map(|(index, param)| {
            values
                .get(index)
                .copied()
                .map_or(param.default, |value| param.clamp(value))
        })
        .collect()
}

/// Default parameter values for a stock plug-in.
pub fn default_values(info: &StockPluginInfo) -> Vec<f32> {
    info.params.iter().map(|param| param.default).collect()
}

// ---------------------------------------------------------------------------
// Host tempo (used by tempo-synced stock effects such as DC Delay)

static HOST_TEMPO: AtomicU32 = AtomicU32::new(0x42F0_0000); // 120.0 bpm

/// Updates the tempo shared with tempo-synced stock effects.
pub fn set_host_tempo(bpm: f32) {
    if bpm.is_finite() && (20.0..=400.0).contains(&bpm) {
        HOST_TEMPO.store(bpm.to_bits(), Ordering::Relaxed);
    }
}

/// Current host tempo in BPM (defaults to 120 when no song is playing).
pub fn host_tempo() -> f32 {
    let bpm = f32::from_bits(HOST_TEMPO.load(Ordering::Relaxed));
    if bpm.is_finite() && bpm > 0.0 {
        bpm
    } else {
        120.0
    }
}

// ---------------------------------------------------------------------------
// .dcfx files

/// Folder holding the `.dcfx` files for built-in and user stock presets.
pub fn stock_plugins_dir() -> Option<PathBuf> {
    crate::settings::Settings::config_dir().map(|dir| dir.join("stock-plugins"))
}

/// Builds the serializable `.dcfx` document for one stock plug-in.
pub fn stock_file(info: &StockPluginInfo) -> StockFile {
    StockFile {
        format: STOCK_FILE_FORMAT.to_owned(),
        version: STOCK_FILE_VERSION,
        id: info.id.to_owned(),
        name: info.name.to_owned(),
        category: info.category.to_owned(),
        description: info.description.to_owned(),
        parameters: info
            .params
            .iter()
            .map(|param| StockParamFile {
                id: param.id.to_owned(),
                name: param.name.to_owned(),
                min: param.min,
                max: param.max,
                default: param.default,
                unit: param.unit.to_owned(),
                options: param
                    .options
                    .iter()
                    .map(|option| (*option).to_owned())
                    .collect(),
            })
            .collect(),
        presets: info
            .presets
            .iter()
            .map(|preset| StockPresetData {
                name: preset.name.to_owned(),
                values: preset.values.to_vec(),
            })
            .collect(),
    }
}

/// Writes one `.dcfx` JSON file.
pub fn write_stock_file(path: &Path, file: &StockFile) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let text = serde_json::to_string_pretty(file)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
    std::fs::write(path, text)
}

/// Creates the `stock-plugins` folder and writes a `.dcfx` file for every
/// built-in stock plug-in that does not have one yet.
pub fn ensure_builtin_files() {
    let Some(dir) = stock_plugins_dir() else {
        return;
    };
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    for info in stock_plugins() {
        let path = dir.join(format!("{}.dcfx", info.id));
        if !path.exists() {
            let _ = write_stock_file(&path, &stock_file(info));
        }
    }
}

/// Presets for one stock plug-in, preferring a valid `.dcfx` file from the
/// config folder and falling back to the compiled-in presets.
pub fn presets_for(id: &str) -> Vec<StockPresetData> {
    let Some(info) = stock_plugin_info(id) else {
        return Vec::new();
    };
    ensure_builtin_files();
    let path = stock_plugins_dir().map(|dir| dir.join(format!("{id}.dcfx")));
    let (modified, len) = path
        .as_ref()
        .and_then(|path| std::fs::metadata(path).ok())
        .map(|meta| (meta.modified().ok(), meta.len()))
        .unwrap_or((None, 0));
    type CacheEntry = (Option<std::time::SystemTime>, u64, Vec<StockPresetData>);
    static CACHE: OnceLock<Mutex<HashMap<String, CacheEntry>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(cache) = cache.lock()
        && let Some((cached_modified, cached_len, presets)) = cache.get(id)
        && *cached_modified == modified
        && *cached_len == len
    {
        return presets.clone();
    }
    let presets = path
        .as_ref()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|text| serde_json::from_str::<StockFile>(&text).ok())
        .filter(|file| {
            file.format == STOCK_FILE_FORMAT && file.id == id && !file.presets.is_empty()
        })
        .map(|file| {
            file.presets
                .into_iter()
                .map(|preset| StockPresetData {
                    name: preset.name,
                    values: normalise_values(info, &preset.values),
                })
                .collect::<Vec<_>>()
        })
        .filter(|presets| !presets.is_empty())
        .unwrap_or_else(|| {
            info.presets
                .iter()
                .map(|preset| StockPresetData {
                    name: preset.name.to_owned(),
                    values: normalise_values(info, &preset.values),
                })
                .collect()
        });
    if let Ok(mut cache) = cache.lock() {
        cache.insert(id.to_owned(), (modified, len, presets.clone()));
    }
    presets
}

fn save_preset_in(
    dir: &Path,
    id: &str,
    name: &str,
    values: &[f32],
) -> Result<Vec<StockPresetData>, String> {
    let Some(info) = stock_plugin_info(id) else {
        return Err(format!("unknown stock plug-in: {id}"));
    };
    let name = name.trim();
    if name.is_empty() {
        return Err("preset name is empty".to_owned());
    }
    let name: String = name.chars().take(60).collect();
    let path = dir.join(format!("{id}.dcfx"));
    let mut file = std::fs::read_to_string(&path)
        .ok()
        .and_then(|text| serde_json::from_str::<StockFile>(&text).ok())
        .filter(|file| file.format == STOCK_FILE_FORMAT && file.id == id)
        .unwrap_or_else(|| stock_file(info));
    let fresh = stock_file(info);
    file.name = fresh.name;
    file.category = fresh.category;
    file.description = fresh.description;
    file.parameters = fresh.parameters;
    let values = normalise_values(info, values);
    if let Some(existing) = file
        .presets
        .iter_mut()
        .find(|preset| preset.name.eq_ignore_ascii_case(&name))
    {
        existing.name = name;
        existing.values = values;
    } else {
        file.presets.push(StockPresetData { name, values });
    }
    write_stock_file(&path, &file).map_err(|error| error.to_string())?;
    Ok(file
        .presets
        .into_iter()
        .map(|preset| StockPresetData {
            name: preset.name,
            values: normalise_values(info, &preset.values),
        })
        .collect())
}

/// Saves the current parameter values as a named user preset in the
/// plug-in's `.dcfx` file. An existing preset with the same name (ignoring
/// case) is updated in place. Returns the refreshed preset list.
pub fn save_preset(id: &str, name: &str, values: &[f32]) -> Result<Vec<StockPresetData>, String> {
    if stock_plugin_info(id).is_none() {
        return Err(format!("unknown stock plug-in: {id}"));
    }
    ensure_builtin_files();
    let dir = stock_plugins_dir().ok_or_else(|| "no config folder".to_owned())?;
    save_preset_in(&dir, id, name, values)
}

// ---------------------------------------------------------------------------
// Parameter storage shared by all stock processors

#[derive(Debug)]
struct ParamBank {
    info: &'static StockPluginInfo,
    values: Vec<AtomicU32>,
}

impl ParamBank {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            values: info
                .params
                .iter()
                .map(|param| AtomicU32::new(param.default.to_bits()))
                .collect(),
        }
    }

    fn get(&self, index: usize) -> f32 {
        self.info
            .params
            .get(index)
            .map(|param| {
                let value = f32::from_bits(self.values[index].load(Ordering::Relaxed));
                param.clamp(value)
            })
            .unwrap_or(0.0)
    }

    fn set(&self, values: &[f32]) {
        for (index, slot) in self.values.iter().enumerate() {
            let value = self
                .info
                .params
                .get(index)
                .map(|param| {
                    values
                        .get(index)
                        .copied()
                        .map_or(param.default, |value| param.clamp(value))
                })
                .unwrap_or(0.0);
            slot.store(value.to_bits(), Ordering::Relaxed);
        }
    }

    fn all(&self) -> Vec<f32> {
        (0..self.values.len())
            .map(|index| self.get(index))
            .collect()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|error| error.into_inner())
}

// ---------------------------------------------------------------------------
// DC Limiter

#[derive(Debug)]
struct LimiterState {
    sample_rate: f32,
    gain: f32,
}

impl LimiterState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            gain: 1.0,
        }
    }

    fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate.max(1.0);
        self.gain = 1.0;
    }
}

#[derive(Debug)]
struct LimiterPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<LimiterState>,
    meter: AtomicU32,
}

impl LimiterPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(LimiterState::new()),
            meter: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}

impl InsertPlugin for LimiterPlugin {
    fn name(&self) -> &str {
        self.info.name
    }

    fn vendor(&self) -> &str {
        STOCK_VENDOR
    }

    fn prepare(&self, sample_rate: f32, _block_size: usize) {
        lock(&self.state).prepare(sample_rate);
    }

    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        let drive = 10.0f32.powf(self.params.get(0) / 20.0);
        let ceiling = 10.0f32.powf(self.params.get(1) / 20.0);
        let release_ms = self.params.get(2).max(0.1);
        let attack_ms = self.params.get(3).max(0.01);
        let attack = (-1.0 / (attack_ms * 0.001 * sr)).exp();
        let release = (-1.0 / (release_ms * 0.001 * sr)).exp();
        let mut reduction = 0.0f32;
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let l = left[index] * drive;
            let r = right[index] * drive;
            let peak = l.abs().max(r.abs()).max(1e-9);
            let target = if peak > ceiling { ceiling / peak } else { 1.0 };
            let coeff = if target < state.gain { attack } else { release };
            state.gain = target + coeff * (state.gain - target);
            state.gain = state.gain.clamp(0.0, 1.0);
            reduction =
                reduction.max((-20.0 * state.gain.max(1e-6).log10()).clamp(0.0, 60.0) / 60.0);
            left[index] = (l * state.gain).clamp(-ceiling, ceiling);
            right[index] = (r * state.gain).clamp(-ceiling, ceiling);
        }
        let previous = f32::from_bits(self.meter.load(Ordering::Relaxed));
        let shown = reduction.max(previous * 0.92);
        self.meter.store(shown.to_bits(), Ordering::Relaxed);
    }

    fn parameter_count(&self) -> usize {
        self.params.values.len()
    }

    fn parameters(&self) -> Vec<f32> {
        self.params.all()
    }

    fn set_parameters(&self, values: &[f32]) {
        self.params.set(values);
    }

    fn meter(&self) -> f32 {
        f32::from_bits(self.meter.load(Ordering::Relaxed))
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

// ---------------------------------------------------------------------------
// DC Reverb

#[derive(Debug)]
struct CombLine {
    buffer: Vec<f32>,
    write: usize,
    filter: f32,
}

impl CombLine {
    fn new(max_len: usize) -> Self {
        Self {
            buffer: vec![0.0; max_len.max(4)],
            write: 0,
            filter: 0.0,
        }
    }

    #[inline]
    fn process(&mut self, input: f32, delay: usize, feedback: f32, damp: f32) -> f32 {
        let len = self.buffer.len();
        let delay = delay.clamp(1, len.saturating_sub(1));
        let read = (self.write + len - delay) % len;
        let output = self.buffer[read];
        self.filter = output * (1.0 - damp) + self.filter * damp;
        self.buffer[self.write] = input + self.filter * feedback;
        self.write += 1;
        if self.write == len {
            self.write = 0;
        }
        output
    }
}

#[derive(Debug)]
struct AllpassLine {
    buffer: Vec<f32>,
    write: usize,
}

impl AllpassLine {
    fn new(max_len: usize) -> Self {
        Self {
            buffer: vec![0.0; max_len.max(4)],
            write: 0,
        }
    }

    #[inline]
    fn process(&mut self, input: f32, delay: usize) -> f32 {
        let len = self.buffer.len();
        let delay = delay.clamp(1, len.saturating_sub(1));
        let read = (self.write + len - delay) % len;
        let buffered = self.buffer[read];
        let output = buffered - input;
        self.buffer[self.write] = input + buffered * 0.5;
        self.write += 1;
        if self.write == len {
            self.write = 0;
        }
        output
    }
}

const REVERB_COMB_BASE: [usize; 8] = [1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617];
const REVERB_ALLPASS_BASE: [usize; 4] = [556, 441, 341, 225];
const REVERB_SPREAD: usize = 23;

#[derive(Debug)]
struct ReverbState {
    sample_rate: f32,
    combs_l: Vec<CombLine>,
    combs_r: Vec<CombLine>,
    allpass_l: Vec<AllpassLine>,
    allpass_r: Vec<AllpassLine>,
    pre_l: Vec<f32>,
    pre_r: Vec<f32>,
    pre_write: usize,
}

impl ReverbState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            combs_l: Vec::new(),
            combs_r: Vec::new(),
            allpass_l: Vec::new(),
            allpass_r: Vec::new(),
            pre_l: Vec::new(),
            pre_r: Vec::new(),
            pre_write: 0,
        }
    }

    fn prepare(&mut self, sample_rate: f32) {
        let sr = sample_rate.max(8000.0);
        self.sample_rate = sr;
        let scale = sr / 44_100.0;
        let comb_max = ((1617.0 * scale * 1.15) as usize + 64).max(128);
        let allpass_max = ((556.0 * scale * 1.15) as usize + 64).max(64);
        self.combs_l = (0..8).map(|_| CombLine::new(comb_max)).collect();
        self.combs_r = (0..8).map(|_| CombLine::new(comb_max)).collect();
        self.allpass_l = (0..4).map(|_| AllpassLine::new(allpass_max)).collect();
        self.allpass_r = (0..4).map(|_| AllpassLine::new(allpass_max)).collect();
        let pre_max = ((0.2 * sr) as usize + 8).max(8);
        self.pre_l = vec![0.0; pre_max];
        self.pre_r = vec![0.0; pre_max];
        self.pre_write = 0;
    }
}

#[derive(Debug)]
struct ReverbPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<ReverbState>,
}

impl ReverbPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        let mut state = ReverbState::new();
        state.prepare(44_100.0);
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(state),
        }
    }
}

impl InsertPlugin for ReverbPlugin {
    fn name(&self) -> &str {
        self.info.name
    }

    fn vendor(&self) -> &str {
        STOCK_VENDOR
    }

    fn prepare(&self, sample_rate: f32, _block_size: usize) {
        lock(&self.state).prepare(sample_rate);
    }

    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        let mode = self.params.get(0).round().clamp(0.0, 2.0) as usize;
        let mix = (self.params.get(1) / 100.0).clamp(0.0, 1.0);
        let decay = self.params.get(2).max(0.1);
        let predelay_ms = self.params.get(3).max(0.0);
        let damping = (self.params.get(4) / 100.0).clamp(0.0, 1.0) * 0.75;
        let width = (self.params.get(5) / 100.0).clamp(0.0, 1.0);
        let mode_scale = match mode {
            1 => 0.62, // Room
            2 => 0.80, // Plate
            _ => 1.0,  // Hall
        };
        let spread = (REVERB_SPREAD as f32 * sr / 44_100.0 * mode_scale) as usize;
        let sr_scale = sr / 44_100.0 * mode_scale;
        let comb_delays: [usize; 8] = std::array::from_fn(|index| {
            ((REVERB_COMB_BASE[index] as f32 * sr_scale) as usize).max(2)
        });
        let allpass_delays: [usize; 4] = std::array::from_fn(|index| {
            ((REVERB_ALLPASS_BASE[index] as f32 * sr_scale) as usize).max(2)
        });
        let feedbacks: [f32; 8] = std::array::from_fn(|index| {
            let delay = comb_delays[index] as f32;
            (-6.907_755 * delay / (decay * sr)).exp().clamp(0.0, 0.98)
        });
        let pre_delay =
            ((predelay_ms * 0.001 * sr) as usize).min(state.pre_l.len().saturating_sub(1));
        let frames = left.len().min(right.len());
        let pre_len = state.pre_l.len();
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            let (input_l, input_r) = if pre_delay > 0 && pre_len > 0 {
                let read = (state.pre_write + pre_len - pre_delay) % pre_len;
                let delayed_l = state.pre_l[read];
                let delayed_r = state.pre_r[read];
                let pre_write = state.pre_write;
                state.pre_l[pre_write] = dry_l;
                state.pre_r[pre_write] = dry_r;
                state.pre_write = (pre_write + 1) % pre_len;
                (delayed_l, delayed_r)
            } else {
                (dry_l, dry_r)
            };
            let mono = (input_l + input_r) * 0.5 * 0.18;
            let mut wet_l = 0.0;
            let mut wet_r = 0.0;
            for (comb_index, comb) in state.combs_l.iter_mut().enumerate() {
                wet_l += comb.process(
                    mono,
                    comb_delays[comb_index],
                    feedbacks[comb_index],
                    damping,
                );
            }
            for (comb_index, comb) in state.combs_r.iter_mut().enumerate() {
                wet_r += comb.process(
                    mono,
                    comb_delays[comb_index] + spread,
                    feedbacks[comb_index],
                    damping,
                );
            }
            for (allpass_index, allpass) in state.allpass_l.iter_mut().enumerate() {
                wet_l = allpass.process(wet_l, allpass_delays[allpass_index]);
            }
            for (allpass_index, allpass) in state.allpass_r.iter_mut().enumerate() {
                wet_r = allpass.process(wet_r, allpass_delays[allpass_index] + spread / 2);
            }
            let mid = (wet_l + wet_r) * 0.5;
            let side = (wet_l - wet_r) * 0.5 * width;
            wet_l = mid + side;
            wet_r = mid - side;
            left[index] = dry_l * (1.0 - mix) + wet_l * mix;
            right[index] = dry_r * (1.0 - mix) + wet_r * mix;
        }
    }

    fn parameter_count(&self) -> usize {
        self.params.values.len()
    }

    fn parameters(&self) -> Vec<f32> {
        self.params.all()
    }

    fn set_parameters(&self, values: &[f32]) {
        self.params.set(values);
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

// ---------------------------------------------------------------------------
// DC Delay

#[derive(Debug)]
struct DelayState {
    sample_rate: f32,
    left: Vec<f32>,
    right: Vec<f32>,
    write: usize,
    filter_l: f32,
    filter_r: f32,
}

impl DelayState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            left: Vec::new(),
            right: Vec::new(),
            write: 0,
            filter_l: 0.0,
            filter_r: 0.0,
        }
    }

    fn prepare(&mut self, sample_rate: f32) {
        let sr = sample_rate.max(8000.0);
        self.sample_rate = sr;
        let len = ((2.1 * sr) as usize + 16).max(256);
        self.left = vec![0.0; len];
        self.right = vec![0.0; len];
        self.write = 0;
        self.filter_l = 0.0;
        self.filter_r = 0.0;
    }
}

#[derive(Debug)]
struct DelayPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DelayState>,
}

impl DelayPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        let mut state = DelayState::new();
        state.prepare(44_100.0);
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(state),
        }
    }
}

#[inline]
fn read_delay(buffer: &[f32], write: usize, delay: f32) -> f32 {
    let len = buffer.len();
    if len == 0 {
        return 0.0;
    }
    let write = write % len;
    let delay = delay.clamp(0.0, (len - 2) as f32);
    let position = write as f32 - delay;
    let position = if position < 0.0 {
        position + len as f32
    } else {
        position
    };
    let index = position.floor() as usize % len;
    let next = (index + 1) % len;
    let frac = position - position.floor();
    buffer[index] * (1.0 - frac) + buffer[next] * frac
}

impl InsertPlugin for DelayPlugin {
    fn name(&self) -> &str {
        self.info.name
    }

    fn vendor(&self) -> &str {
        STOCK_VENDOR
    }

    fn prepare(&self, sample_rate: f32, _block_size: usize) {
        lock(&self.state).prepare(sample_rate);
    }

    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        let sync = self.params.get(0).round().clamp(0.0, 5.0) as usize;
        let time_l = self.params.get(1).max(1.0);
        let time_r = self.params.get(2).max(1.0);
        let feedback = (self.params.get(3) / 100.0).clamp(0.0, 0.95);
        let tone = (self.params.get(4) / 100.0).clamp(0.0, 1.0);
        let mix = (self.params.get(5) / 100.0).clamp(0.0, 1.0);
        let pingpong = self.params.get(6).round() >= 0.5;
        let (delay_l_ms, delay_r_ms) = if sync > 0 {
            let beat_ms = 60_000.0 / host_tempo().max(1.0);
            let division = match sync {
                1 => 1.0,  // 1/4
                2 => 0.5,  // 1/8
                3 => 0.25, // 1/16
                4 => 1.5,  // 1/4 dotted
                _ => 0.75, // 1/8 dotted
            };
            let left_ms = (beat_ms * division).clamp(1.0, 2000.0);
            let ratio = (time_r / time_l).clamp(0.25, 4.0);
            let right_ms = if pingpong {
                left_ms
            } else {
                (left_ms * ratio).clamp(1.0, 2000.0)
            };
            (left_ms, right_ms)
        } else {
            (time_l, time_r)
        };
        let delay_l = (delay_l_ms * 0.001 * sr).clamp(1.0, 2_000_000.0);
        let delay_r = (delay_r_ms * 0.001 * sr).clamp(1.0, 2_000_000.0);
        let damp = (1.0 - tone) * 0.85;
        let frames = left.len().min(right.len());
        let len = state.left.len().min(state.right.len());
        if len < 8 {
            return;
        }
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            let delayed_l = read_delay(&state.left, state.write, delay_l);
            let delayed_r = read_delay(&state.right, state.write, delay_r);
            state.filter_l = delayed_l * (1.0 - damp) + state.filter_l * damp;
            state.filter_r = delayed_r * (1.0 - damp) + state.filter_r * damp;
            let (write_l, write_r) = if pingpong {
                let mono = (dry_l + dry_r) * 0.5;
                (mono + state.filter_r * feedback, state.filter_l * feedback)
            } else {
                (
                    dry_l + state.filter_l * feedback,
                    dry_r + state.filter_r * feedback,
                )
            };
            let write_index = state.write;
            state.left[write_index] = write_l;
            state.right[write_index] = write_r;
            state.write += 1;
            if state.write >= len {
                state.write = 0;
            }
            left[index] = dry_l * (1.0 - mix) + delayed_l * mix;
            right[index] = dry_r * (1.0 - mix) + delayed_r * mix;
        }
    }

    fn parameter_count(&self) -> usize {
        self.params.values.len()
    }

    fn parameters(&self) -> Vec<f32> {
        self.params.all()
    }

    fn set_parameters(&self, values: &[f32]) {
        self.params.set(values);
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

// ---------------------------------------------------------------------------
// DC Chorus

#[derive(Debug)]
struct ChorusState {
    sample_rate: f32,
    left: Vec<f32>,
    right: Vec<f32>,
    write: usize,
    phase: f32,
}

impl ChorusState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            left: Vec::new(),
            right: Vec::new(),
            write: 0,
            phase: 0.0,
        }
    }

    fn prepare(&mut self, sample_rate: f32) {
        let sr = sample_rate.max(8000.0);
        self.sample_rate = sr;
        let len = ((0.06 * sr) as usize + 16).max(256);
        self.left = vec![0.0; len];
        self.right = vec![0.0; len];
        self.write = 0;
        self.phase = 0.0;
    }
}

#[derive(Debug)]
struct ChorusPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<ChorusState>,
}

impl ChorusPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        let mut state = ChorusState::new();
        state.prepare(44_100.0);
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(state),
        }
    }
}

impl InsertPlugin for ChorusPlugin {
    fn name(&self) -> &str {
        self.info.name
    }

    fn vendor(&self) -> &str {
        STOCK_VENDOR
    }

    fn prepare(&self, sample_rate: f32, _block_size: usize) {
        lock(&self.state).prepare(sample_rate);
    }

    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        let rate = self.params.get(0).max(0.01);
        let depth = (self.params.get(1) / 100.0).clamp(0.0, 1.0);
        let delay_ms = self.params.get(2).max(0.1);
        let feedback = (self.params.get(3) / 100.0).clamp(0.0, 0.8);
        let width = (self.params.get(4) / 100.0).clamp(0.0, 1.0);
        let mix = (self.params.get(5) / 100.0).clamp(0.0, 1.0);
        let base_delay = (delay_ms * 0.001 * sr).clamp(1.0, 10_000.0);
        let depth_samples = depth * 0.008 * sr;
        let phase_step = std::f32::consts::TAU * rate / sr;
        let frames = left.len().min(right.len());
        let len = state.left.len().min(state.right.len());
        if len < 16 {
            return;
        }
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            let lfo_l = (state.phase).sin();
            let lfo_r = (state.phase + std::f32::consts::FRAC_PI_2).sin();
            let delay_l =
                (base_delay + depth_samples * 0.5 * (1.0 + lfo_l)).clamp(1.0, (len - 2) as f32);
            let delay_r =
                (base_delay + depth_samples * 0.5 * (1.0 + lfo_r)).clamp(1.0, (len - 2) as f32);
            let wet_l = read_delay(&state.left, state.write, delay_l);
            let wet_r = read_delay(&state.right, state.write, delay_r);
            let write_index = state.write;
            state.left[write_index] = dry_l + wet_l * feedback;
            state.right[write_index] = dry_r + wet_r * feedback;
            state.write += 1;
            if state.write >= len {
                state.write = 0;
            }
            let mid = (wet_l + wet_r) * 0.5;
            let side = (wet_l - wet_r) * 0.5 * width;
            let wet_l = mid + side;
            let wet_r = mid - side;
            left[index] = dry_l * (1.0 - mix) + wet_l * mix;
            right[index] = dry_r * (1.0 - mix) + wet_r * mix;
            state.phase += phase_step;
            if state.phase >= std::f32::consts::TAU {
                state.phase -= std::f32::consts::TAU;
            }
        }
    }

    fn parameter_count(&self) -> usize {
        self.params.values.len()
    }

    fn parameters(&self) -> Vec<f32> {
        self.params.all()
    }

    fn set_parameters(&self, values: &[f32]) {
        self.params.set(values);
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

// ---------------------------------------------------------------------------
// DC Saturation / Exciter

#[derive(Debug)]
struct SaturationState {
    sample_rate: f32,
    lp_l: f32,
    lp_r: f32,
    prev_l: f32,
    prev_r: f32,
}

impl SaturationState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            lp_l: 0.0,
            lp_r: 0.0,
            prev_l: 0.0,
            prev_r: 0.0,
        }
    }

    fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate.max(8000.0);
        self.lp_l = 0.0;
        self.lp_r = 0.0;
        self.prev_l = 0.0;
        self.prev_r = 0.0;
    }
}

#[derive(Debug)]
struct SaturationPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<SaturationState>,
}

impl SaturationPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(SaturationState::new()),
        }
    }
}

impl InsertPlugin for SaturationPlugin {
    fn name(&self) -> &str {
        self.info.name
    }

    fn vendor(&self) -> &str {
        STOCK_VENDOR
    }

    fn prepare(&self, sample_rate: f32, _block_size: usize) {
        lock(&self.state).prepare(sample_rate);
    }

    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        let mode = self.params.get(0).round().clamp(0.0, 3.0) as usize;
        let drive = 10.0f32.powf(self.params.get(1) / 20.0);
        let mix = (self.params.get(2) / 100.0).clamp(0.0, 1.0);
        let output = 10.0f32.powf(self.params.get(3) / 20.0);
        let factor = match self.params.get(4).round() as i32 {
            1 => 2,
            2 => 4,
            _ => 1,
        };
        let lp_coeff = 1.0 - (-std::f32::consts::TAU * 2500.0 / (sr * factor as f32)).exp();
        let bias = 0.18;
        let shape = |x: f32, lp: &mut f32| -> f32 {
            match mode {
                0 => (x * drive).tanh(),
                1 => {
                    let v = (x * drive).tanh();
                    v - 0.12 * v * v
                }
                2 => (x * drive + bias).tanh() - bias.tanh(),
                _ => {
                    *lp += lp_coeff * (x - *lp);
                    let high = x - *lp;
                    x + (high * drive * 2.0).tanh() * 0.8
                }
            }
        };
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            let (wet_l, wet_r) = if factor == 1 {
                (shape(dry_l, &mut state.lp_l), shape(dry_r, &mut state.lp_r))
            } else {
                let prev_l = state.prev_l;
                let prev_r = state.prev_r;
                let mut acc_l = 0.0f32;
                let mut acc_r = 0.0f32;
                for sub in 1..=factor {
                    let t = sub as f32 / factor as f32;
                    let in_l = prev_l + (dry_l - prev_l) * t;
                    let in_r = prev_r + (dry_r - prev_r) * t;
                    acc_l += shape(in_l, &mut state.lp_l);
                    acc_r += shape(in_r, &mut state.lp_r);
                }
                (acc_l / factor as f32, acc_r / factor as f32)
            };
            state.prev_l = dry_l;
            state.prev_r = dry_r;
            left[index] = (dry_l * (1.0 - mix) + wet_l * mix) * output;
            right[index] = (dry_r * (1.0 - mix) + wet_r * mix) * output;
        }
    }

    fn parameter_count(&self) -> usize {
        self.params.values.len()
    }

    fn parameters(&self) -> Vec<f32> {
        self.params.all()
    }

    fn set_parameters(&self, values: &[f32]) {
        self.params.set(values);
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

// ---------------------------------------------------------------------------
// DC Stereo Width

#[derive(Debug)]
struct WidthState {
    sample_rate: f32,
    lp_l: f32,
    lp_r: f32,
}

impl WidthState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            lp_l: 0.0,
            lp_r: 0.0,
        }
    }

    fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate.max(8000.0);
        self.lp_l = 0.0;
        self.lp_r = 0.0;
    }
}

#[derive(Debug)]
struct WidthPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<WidthState>,
}

impl WidthPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(WidthState::new()),
        }
    }
}

impl InsertPlugin for WidthPlugin {
    fn name(&self) -> &str {
        self.info.name
    }

    fn vendor(&self) -> &str {
        STOCK_VENDOR
    }

    fn prepare(&self, sample_rate: f32, _block_size: usize) {
        lock(&self.state).prepare(sample_rate);
    }

    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        let width = (self.params.get(0) / 100.0).max(0.0);
        let bass_mono = self.params.get(1).max(0.0);
        let pan = (self.params.get(2) / 100.0).clamp(-1.0, 1.0);
        let output = 10.0f32.powf(self.params.get(3) / 20.0);
        let lp_coeff = if bass_mono > 0.0 {
            1.0 - (-std::f32::consts::TAU * bass_mono.min(sr * 0.45) / sr).exp()
        } else {
            0.0
        };
        let left_gain = if pan > 0.0 { 1.0 - pan } else { 1.0 };
        let right_gain = if pan < 0.0 { 1.0 + pan } else { 1.0 };
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let l = left[index];
            let r = right[index];
            let mid = (l + r) * 0.5;
            let mut side = (l - r) * 0.5 * width;
            if lp_coeff > 0.0 {
                state.lp_l += lp_coeff * (side - state.lp_l);
                side -= state.lp_l;
            }
            let mut out_l = (mid + side) * left_gain * output;
            let mut out_r = (mid - side) * right_gain * output;
            if !out_l.is_finite() {
                out_l = 0.0;
            }
            if !out_r.is_finite() {
                out_r = 0.0;
            }
            left[index] = out_l;
            right[index] = out_r;
        }
    }

    fn parameter_count(&self) -> usize {
        self.params.values.len()
    }

    fn parameters(&self) -> Vec<f32> {
        self.params.all()
    }

    fn set_parameters(&self, values: &[f32]) {
        self.params.set(values);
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

// ---------------------------------------------------------------------------
// Shared helpers for the extended stock packs

#[derive(Clone, Copy, Debug, Default)]
struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

#[derive(Clone, Copy, Debug, Default)]
struct Coeffs {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
}

impl Biquad {
    fn reset(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }

    fn set_coeffs(&mut self, c: Coeffs) {
        self.b0 = c.b0;
        self.b1 = c.b1;
        self.b2 = c.b2;
        self.a1 = c.a1;
        self.a2 = c.a2;
    }

    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}

fn normalise_coeffs(b0: f32, b1: f32, b2: f32, a0: f32, a1: f32, a2: f32) -> Coeffs {
    let inv = if a0.abs() > 1e-12 { 1.0 / a0 } else { 1.0 };
    Coeffs {
        b0: b0 * inv,
        b1: b1 * inv,
        b2: b2 * inv,
        a1: a1 * inv,
        a2: a2 * inv,
    }
}

fn omega(sr: f32, freq: f32) -> f32 {
    std::f32::consts::TAU * freq.clamp(10.0, sr * 0.45) / sr.max(1.0)
}

fn peaking_coeffs(sr: f32, freq: f32, gain_db: f32, q: f32) -> Coeffs {
    let w0 = omega(sr, freq);
    let cos = w0.cos();
    let sin = w0.sin();
    let alpha = sin / (2.0 * q.max(0.05));
    let a = 10.0f32.powf(gain_db / 40.0);
    normalise_coeffs(
        1.0 + alpha * a,
        -2.0 * cos,
        1.0 - alpha * a,
        1.0 + alpha / a,
        -2.0 * cos,
        1.0 - alpha / a,
    )
}

fn low_shelf_coeffs(sr: f32, freq: f32, gain_db: f32) -> Coeffs {
    let w0 = omega(sr, freq);
    let cos = w0.cos();
    let sin = w0.sin();
    let a = 10.0f32.powf(gain_db / 40.0);
    let alpha = sin / (2.0 * std::f32::consts::FRAC_1_SQRT_2);
    let two_sqrt_a_alpha = 2.0 * a.sqrt() * alpha;
    normalise_coeffs(
        a * ((a + 1.0) - (a - 1.0) * cos + two_sqrt_a_alpha),
        2.0 * a * ((a - 1.0) - (a + 1.0) * cos),
        a * ((a + 1.0) - (a - 1.0) * cos - two_sqrt_a_alpha),
        (a + 1.0) + (a - 1.0) * cos + two_sqrt_a_alpha,
        -2.0 * ((a - 1.0) + (a + 1.0) * cos),
        (a + 1.0) + (a - 1.0) * cos - two_sqrt_a_alpha,
    )
}

fn high_shelf_coeffs(sr: f32, freq: f32, gain_db: f32) -> Coeffs {
    let w0 = omega(sr, freq);
    let cos = w0.cos();
    let sin = w0.sin();
    let a = 10.0f32.powf(gain_db / 40.0);
    let alpha = sin / (2.0 * std::f32::consts::FRAC_1_SQRT_2);
    let two_sqrt_a_alpha = 2.0 * a.sqrt() * alpha;
    normalise_coeffs(
        a * ((a + 1.0) + (a - 1.0) * cos + two_sqrt_a_alpha),
        -2.0 * a * ((a - 1.0) + (a + 1.0) * cos),
        a * ((a + 1.0) + (a - 1.0) * cos - two_sqrt_a_alpha),
        (a + 1.0) - (a - 1.0) * cos + two_sqrt_a_alpha,
        2.0 * ((a - 1.0) - (a + 1.0) * cos),
        (a + 1.0) - (a - 1.0) * cos - two_sqrt_a_alpha,
    )
}

fn lowpass_coeffs(sr: f32, freq: f32, q: f32) -> Coeffs {
    let w0 = omega(sr, freq);
    let cos = w0.cos();
    let sin = w0.sin();
    let alpha = sin / (2.0 * q.max(0.05));
    normalise_coeffs(
        (1.0 - cos) * 0.5,
        1.0 - cos,
        (1.0 - cos) * 0.5,
        1.0 + alpha,
        -2.0 * cos,
        1.0 - alpha,
    )
}

fn highpass_coeffs(sr: f32, freq: f32, q: f32) -> Coeffs {
    let w0 = omega(sr, freq);
    let cos = w0.cos();
    let sin = w0.sin();
    let alpha = sin / (2.0 * q.max(0.05));
    normalise_coeffs(
        (1.0 + cos) * 0.5,
        -(1.0 + cos),
        (1.0 + cos) * 0.5,
        1.0 + alpha,
        -2.0 * cos,
        1.0 - alpha,
    )
}

fn bandpass_coeffs(sr: f32, freq: f32, q: f32) -> Coeffs {
    let w0 = omega(sr, freq);
    let cos = w0.cos();
    let sin = w0.sin();
    let alpha = sin / (2.0 * q.max(0.05));
    normalise_coeffs(alpha, 0.0, -alpha, 1.0 + alpha, -2.0 * cos, 1.0 - alpha)
}

fn time_coeff(ms: f32, sr: f32) -> f32 {
    (-1.0 / (ms.max(0.01) * 0.001 * sr.max(1.0))).exp()
}

#[inline]
fn foldback(x: f32) -> f32 {
    let v = x.clamp(-20.0, 20.0);
    let t = (v + 1.0).rem_euclid(4.0);
    if t <= 2.0 { t - 1.0 } else { 3.0 - t }
}

fn response_db(coeffs: Coeffs, freq: f32, sr: f32) -> f32 {
    let w = std::f32::consts::TAU * freq.clamp(1.0, sr * 0.499) / sr.max(1.0);
    let c1 = w.cos();
    let s1 = -w.sin();
    let c2 = (2.0 * w).cos();
    let s2 = -(2.0 * w).sin();
    let num_re = coeffs.b0 + coeffs.b1 * c1 + coeffs.b2 * c2;
    let num_im = coeffs.b1 * s1 + coeffs.b2 * s2;
    let den_re = 1.0 + coeffs.a1 * c1 + coeffs.a2 * c2;
    let den_im = coeffs.a1 * s1 + coeffs.a2 * s2;
    let mag2 = (num_re * num_re + num_im * num_im) / (den_re * den_re + den_im * den_im).max(1e-12);
    10.0 * mag2.max(1e-12).log10()
}

/// Magnitude response in dB of an EQ/filter stock plug-in at one frequency.
/// Returns `None` for plug-ins without a frequency-response graph.
pub fn frequency_response_db(id: &str, values: &[f32], freq: f32, sample_rate: f32) -> Option<f32> {
    let info = stock_plugin_info(id)?;
    let values = normalise_values(info, values);
    let sr = sample_rate.max(8000.0);
    match id {
        "dc-parametric-eq" => {
            let low = low_shelf_coeffs(sr, values[0], values[1]);
            let mid = peaking_coeffs(sr, values[2], values[3], values[4]);
            let high = high_shelf_coeffs(sr, values[5], values[6]);
            Some(
                response_db(low, freq, sr)
                    + response_db(mid, freq, sr)
                    + response_db(high, freq, sr)
                    + values[7],
            )
        }
        "dc-tilt-eq" => {
            let tilt = (values[0] / 100.0).clamp(-1.0, 1.0);
            let pivot = values[1];
            let low = low_shelf_coeffs(sr, pivot, -tilt * 12.0);
            let high = high_shelf_coeffs(sr, pivot, tilt * 12.0);
            Some(response_db(low, freq, sr) + response_db(high, freq, sr) + values[2])
        }
        "dc-filter" => {
            let mode = values[0].round().clamp(0.0, 2.0) as usize;
            let cutoff = values[1];
            let q = values[2];
            let coeffs = match mode {
                1 => highpass_coeffs(sr, cutoff, q),
                2 => bandpass_coeffs(sr, cutoff, q),
                _ => lowpass_coeffs(sr, cutoff, q),
            };
            Some(response_db(coeffs, freq, sr))
        }
        _ => None,
    }
}

macro_rules! stock_common {
    () => {
        fn name(&self) -> &str {
            self.info.name
        }
        fn vendor(&self) -> &str {
            STOCK_VENDOR
        }
        fn prepare(&self, sample_rate: f32, _block_size: usize) {
            lock(&self.state).prepare(sample_rate);
            self.after_prepare(sample_rate);
        }
        fn parameter_count(&self) -> usize {
            self.params.values.len()
        }
        fn parameters(&self) -> Vec<f32> {
            self.params.all()
        }
        fn set_parameters(&self, values: &[f32]) {
            self.params.set(values);
            self.parameters_changed();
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
    };
}

// ---------------------------------------------------------------------------
// DC Compressor

#[derive(Debug)]
struct CompressorState {
    sample_rate: f32,
    env_db: f32,
}

impl CompressorState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            env_db: 0.0,
        }
    }

    fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate.max(8000.0);
        self.env_db = 0.0;
    }
}

#[derive(Debug)]
struct CompressorPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<CompressorState>,
    meter: AtomicU32,
}

impl CompressorPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(CompressorState::new()),
            meter: AtomicU32::new(0.0f32.to_bits()),
        }
    }

    fn process_impl(&self, left: &mut [f32], right: &mut [f32], sidechain: Option<&[f32]>) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        let threshold = self.params.get(0);
        let ratio = self.params.get(1).max(1.0);
        let attack = time_coeff(self.params.get(2), sr);
        let release = time_coeff(self.params.get(3), sr);
        let makeup = self.params.get(4);
        let mix = (self.params.get(5) / 100.0).clamp(0.0, 1.0);
        let sidechain_on = self.params.get(6).round() >= 0.5;
        let sidechain_mix = (self.params.get(7) / 100.0).clamp(0.0, 1.0);
        let frames = left.len().min(right.len());
        let mut reduction = 0.0f32;
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            let own = dry_l.abs().max(dry_r.abs());
            let peak = if sidechain_on {
                match sidechain {
                    Some(sidechain) if sidechain_mix > 0.0 => {
                        let external = sidechain.get(index).copied().unwrap_or(0.0).abs();
                        (own * (1.0 - sidechain_mix) + external * sidechain_mix).max(1e-9)
                    }
                    _ => own.max(1e-9),
                }
            } else {
                own.max(1e-9)
            };
            let level_db = 20.0 * peak.log10();
            let over = level_db - threshold;
            let target = if over > 0.0 {
                -over * (1.0 - 1.0 / ratio)
            } else {
                0.0
            };
            let coeff = if target < state.env_db {
                attack
            } else {
                release
            };
            state.env_db = target + coeff * (state.env_db - target);
            reduction = reduction.max((-state.env_db).max(0.0) / 60.0);
            let gain = 10.0f32.powf((state.env_db + makeup) / 20.0);
            left[index] = dry_l * (1.0 - mix) + dry_l * gain * mix;
            right[index] = dry_r * (1.0 - mix) + dry_r * gain * mix;
        }
        let previous = f32::from_bits(self.meter.load(Ordering::Relaxed));
        self.meter
            .store(reduction.max(previous * 0.92).to_bits(), Ordering::Relaxed);
    }
}

impl InsertPlugin for CompressorPlugin {
    stock_common!();

    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        self.process_impl(left, right, None);
    }

    fn process_with_sidechain(
        &self,
        left: &mut [f32],
        right: &mut [f32],
        sidechain: Option<&[f32]>,
    ) {
        self.process_impl(left, right, sidechain);
    }

    fn meter(&self) -> f32 {
        f32::from_bits(self.meter.load(Ordering::Relaxed))
    }
}

// ---------------------------------------------------------------------------
// DC Gate

#[derive(Debug)]
struct GateState {
    sample_rate: f32,
    env: f32,
    hold: f32,
}

impl GateState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            env: 0.0,
            hold: 0.0,
        }
    }

    fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate.max(8000.0);
        self.env = 0.0;
        self.hold = 0.0;
    }
}

#[derive(Debug)]
struct GatePlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<GateState>,
    meter: AtomicU32,
}

impl GatePlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(GateState::new()),
            meter: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}

impl InsertPlugin for GatePlugin {
    stock_common!();

    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        let threshold = self.params.get(0);
        let range_lin = 10.0f32.powf(self.params.get(1) / 20.0);
        let attack = time_coeff(self.params.get(2), sr);
        let hold_s = self.params.get(3).max(0.0) * 0.001;
        let release = time_coeff(self.params.get(4), sr);
        let dt = 1.0 / sr;
        let frames = left.len().min(right.len());
        let mut reduction = 0.0f32;
        for index in 0..frames {
            let peak = left[index].abs().max(right[index].abs()).max(1e-9);
            let level_db = 20.0 * peak.log10();
            let target = if level_db > threshold {
                state.hold = hold_s;
                1.0
            } else if state.hold > 0.0 {
                state.hold = (state.hold - dt).max(0.0);
                1.0
            } else {
                0.0
            };
            let coeff = if target > state.env { attack } else { release };
            state.env = target + coeff * (state.env - target);
            let gain = range_lin + (1.0 - range_lin) * state.env;
            left[index] *= gain;
            right[index] *= gain;
            reduction = reduction.max((-20.0 * gain.max(1e-6).log10()).clamp(0.0, 60.0) / 60.0);
        }
        let previous = f32::from_bits(self.meter.load(Ordering::Relaxed));
        self.meter
            .store(reduction.max(previous * 0.92).to_bits(), Ordering::Relaxed);
    }

    fn meter(&self) -> f32 {
        f32::from_bits(self.meter.load(Ordering::Relaxed))
    }
}

// ---------------------------------------------------------------------------
// DC Expander

#[derive(Debug)]
struct ExpanderState {
    sample_rate: f32,
    env_db: f32,
}

impl ExpanderState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            env_db: 0.0,
        }
    }

    fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate.max(8000.0);
        self.env_db = 0.0;
    }
}

#[derive(Debug)]
struct ExpanderPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<ExpanderState>,
    meter: AtomicU32,
}

impl ExpanderPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(ExpanderState::new()),
            meter: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}

impl InsertPlugin for ExpanderPlugin {
    stock_common!();

    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        let threshold = self.params.get(0);
        let ratio = self.params.get(1).max(1.0);
        let attack = time_coeff(self.params.get(2), sr);
        let release = time_coeff(self.params.get(3), sr);
        let range_db = self.params.get(4).min(0.0);
        let frames = left.len().min(right.len());
        let mut reduction = 0.0f32;
        for index in 0..frames {
            let peak = left[index].abs().max(right[index].abs()).max(1e-9);
            let level_db = 20.0 * peak.log10();
            let target = if level_db < threshold {
                (-(threshold - level_db) * (ratio - 1.0)).max(range_db)
            } else {
                0.0
            };
            let coeff = if target < state.env_db {
                attack
            } else {
                release
            };
            state.env_db = target + coeff * (state.env_db - target);
            let gain = 10.0f32.powf(state.env_db / 20.0);
            left[index] *= gain;
            right[index] *= gain;
            reduction = reduction.max((-state.env_db).max(0.0) / 60.0);
        }
        let previous = f32::from_bits(self.meter.load(Ordering::Relaxed));
        self.meter
            .store(reduction.max(previous * 0.92).to_bits(), Ordering::Relaxed);
    }

    fn meter(&self) -> f32 {
        f32::from_bits(self.meter.load(Ordering::Relaxed))
    }
}

// ---------------------------------------------------------------------------
// DC De-esser

#[derive(Debug)]
struct DeesserState {
    sample_rate: f32,
    lp_l: f32,
    lp_r: f32,
    env_db: f32,
}

impl DeesserState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            lp_l: 0.0,
            lp_r: 0.0,
            env_db: 0.0,
        }
    }

    fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate.max(8000.0);
        self.lp_l = 0.0;
        self.lp_r = 0.0;
        self.env_db = 0.0;
    }
}

#[derive(Debug)]
struct DeesserPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DeesserState>,
    meter: AtomicU32,
}

impl DeesserPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DeesserState::new()),
            meter: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}

impl InsertPlugin for DeesserPlugin {
    stock_common!();

    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        let freq = self.params.get(0).clamp(100.0, sr * 0.45);
        let threshold = self.params.get(1);
        let ratio = self.params.get(2).max(1.0);
        let attack = time_coeff(self.params.get(3), sr);
        let release = time_coeff(self.params.get(4), sr);
        let split = 1.0 - (-std::f32::consts::TAU * freq / sr).exp();
        let frames = left.len().min(right.len());
        let mut reduction = 0.0f32;
        for index in 0..frames {
            let l = left[index];
            let r = right[index];
            state.lp_l += split * (l - state.lp_l);
            state.lp_r += split * (r - state.lp_r);
            let high_l = l - state.lp_l;
            let high_r = r - state.lp_r;
            let high_peak = high_l.abs().max(high_r.abs()).max(1e-9);
            let level_db = 20.0 * high_peak.log10();
            let over = level_db - threshold;
            let target = if over > 0.0 {
                -over * (1.0 - 1.0 / ratio)
            } else {
                0.0
            };
            let coeff = if target < state.env_db {
                attack
            } else {
                release
            };
            state.env_db = target + coeff * (state.env_db - target);
            let gain = 10.0f32.powf(state.env_db / 20.0);
            left[index] = state.lp_l + high_l * gain;
            right[index] = state.lp_r + high_r * gain;
            reduction = reduction.max((-state.env_db).max(0.0) / 60.0);
        }
        let previous = f32::from_bits(self.meter.load(Ordering::Relaxed));
        self.meter
            .store(reduction.max(previous * 0.92).to_bits(), Ordering::Relaxed);
    }

    fn meter(&self) -> f32 {
        f32::from_bits(self.meter.load(Ordering::Relaxed))
    }
}

// ---------------------------------------------------------------------------
// DC Transient Shaper

#[derive(Debug)]
struct TransientState {
    sample_rate: f32,
    fast: f32,
    slow: f32,
}

impl TransientState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            fast: 0.0,
            slow: 0.0,
        }
    }

    fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate.max(8000.0);
        self.fast = 0.0;
        self.slow = 0.0;
    }
}

#[derive(Debug)]
struct TransientPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<TransientState>,
}

impl TransientPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(TransientState::new()),
        }
    }
}

impl InsertPlugin for TransientPlugin {
    stock_common!();

    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        let attack = (self.params.get(0) / 100.0).clamp(-1.0, 1.0);
        let sustain = (self.params.get(1) / 100.0).clamp(-1.0, 1.0);
        let speed = self.params.get(2).max(0.05);
        let output = 10.0f32.powf(self.params.get(3) / 20.0);
        let mix = (self.params.get(4) / 100.0).clamp(0.0, 1.0);
        let fast_attack = time_coeff(speed * 0.5, sr);
        let fast_release = time_coeff(speed * 3.0, sr);
        let slow_attack = time_coeff(speed * 4.0, sr);
        let slow_release = time_coeff(speed * 10.0, sr);
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            let peak = dry_l.abs().max(dry_r.abs());
            let fast_coeff = if peak > state.fast {
                fast_attack
            } else {
                fast_release
            };
            let slow_coeff = if peak > state.slow {
                slow_attack
            } else {
                slow_release
            };
            state.fast = peak + fast_coeff * (state.fast - peak);
            state.slow = peak + slow_coeff * (state.slow - peak);
            let transient = (state.fast - state.slow).max(0.0);
            let sustain_part = (state.slow - state.fast).max(0.0);
            let gain =
                (1.0 + attack * transient * 2.0 + sustain * sustain_part * 2.0).clamp(0.0, 4.0);
            left[index] = dry_l * (1.0 - mix) + dry_l * gain * output * mix;
            right[index] = dry_r * (1.0 - mix) + dry_r * gain * output * mix;
        }
    }
}

// ---------------------------------------------------------------------------
// DC Parametric EQ

#[derive(Debug)]
struct ParametricEqState {
    sample_rate: f32,
    low_l: Biquad,
    low_r: Biquad,
    mid_l: Biquad,
    mid_r: Biquad,
    high_l: Biquad,
    high_r: Biquad,
}

impl ParametricEqState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            low_l: Biquad::default(),
            low_r: Biquad::default(),
            mid_l: Biquad::default(),
            mid_r: Biquad::default(),
            high_l: Biquad::default(),
            high_r: Biquad::default(),
        }
    }

    fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate.max(8000.0);
        for filter in [
            &mut self.low_l,
            &mut self.low_r,
            &mut self.mid_l,
            &mut self.mid_r,
            &mut self.high_l,
            &mut self.high_r,
        ] {
            filter.reset();
        }
    }
}

#[derive(Debug)]
struct ParametricEqPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<ParametricEqState>,
}

impl ParametricEqPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(ParametricEqState::new()),
        }
    }
}

impl InsertPlugin for ParametricEqPlugin {
    stock_common!();

    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        let low = low_shelf_coeffs(sr, self.params.get(0), self.params.get(1));
        let mid = peaking_coeffs(
            sr,
            self.params.get(2),
            self.params.get(3),
            self.params.get(4),
        );
        let high = high_shelf_coeffs(sr, self.params.get(5), self.params.get(6));
        state.low_l.set_coeffs(low);
        state.low_r.set_coeffs(low);
        state.mid_l.set_coeffs(mid);
        state.mid_r.set_coeffs(mid);
        state.high_l.set_coeffs(high);
        state.high_r.set_coeffs(high);
        let output = 10.0f32.powf(self.params.get(7) / 20.0);
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let mut l = state.low_l.process(left[index]);
            l = state.mid_l.process(l);
            l = state.high_l.process(l);
            let mut r = state.low_r.process(right[index]);
            r = state.mid_r.process(r);
            r = state.high_r.process(r);
            left[index] = l * output;
            right[index] = r * output;
        }
    }
}

// ---------------------------------------------------------------------------
// DC Filter

#[derive(Debug)]
struct FilterState {
    sample_rate: f32,
    left: Biquad,
    right: Biquad,
}

impl FilterState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            left: Biquad::default(),
            right: Biquad::default(),
        }
    }

    fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate.max(8000.0);
        self.left.reset();
        self.right.reset();
    }
}

#[derive(Debug)]
struct FilterPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<FilterState>,
}

impl FilterPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(FilterState::new()),
        }
    }
}

impl InsertPlugin for FilterPlugin {
    stock_common!();

    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        let mode = self.params.get(0).round().clamp(0.0, 2.0) as usize;
        let cutoff = self.params.get(1);
        let resonance = self.params.get(2);
        let coeffs = match mode {
            1 => highpass_coeffs(sr, cutoff, resonance),
            2 => bandpass_coeffs(sr, cutoff, resonance),
            _ => lowpass_coeffs(sr, cutoff, resonance),
        };
        state.left.set_coeffs(coeffs);
        state.right.set_coeffs(coeffs);
        let frames = left.len().min(right.len());
        for index in 0..frames {
            left[index] = state.left.process(left[index]);
            right[index] = state.right.process(right[index]);
        }
    }
}

// ---------------------------------------------------------------------------
// DC Tilt EQ

#[derive(Debug)]
struct TiltEqState {
    sample_rate: f32,
    low_l: Biquad,
    low_r: Biquad,
    high_l: Biquad,
    high_r: Biquad,
}

impl TiltEqState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            low_l: Biquad::default(),
            low_r: Biquad::default(),
            high_l: Biquad::default(),
            high_r: Biquad::default(),
        }
    }

    fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate.max(8000.0);
        self.low_l.reset();
        self.low_r.reset();
        self.high_l.reset();
        self.high_r.reset();
    }
}

#[derive(Debug)]
struct TiltEqPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<TiltEqState>,
}

impl TiltEqPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(TiltEqState::new()),
        }
    }
}

impl InsertPlugin for TiltEqPlugin {
    stock_common!();

    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        let tilt = (self.params.get(0) / 100.0).clamp(-1.0, 1.0);
        let pivot = self.params.get(1);
        let output = 10.0f32.powf(self.params.get(2) / 20.0);
        let low = low_shelf_coeffs(sr, pivot, -tilt * 12.0);
        let high = high_shelf_coeffs(sr, pivot, tilt * 12.0);
        state.low_l.set_coeffs(low);
        state.low_r.set_coeffs(low);
        state.high_l.set_coeffs(high);
        state.high_r.set_coeffs(high);
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let l = state.low_l.process(left[index]);
            let l = state.high_l.process(l);
            let r = state.low_r.process(right[index]);
            let r = state.high_r.process(r);
            left[index] = l * output;
            right[index] = r * output;
        }
    }
}

// ---------------------------------------------------------------------------
// DC Flanger

#[derive(Debug)]
struct FlangerState {
    sample_rate: f32,
    left: Vec<f32>,
    right: Vec<f32>,
    write: usize,
    phase: f32,
}

impl FlangerState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            left: Vec::new(),
            right: Vec::new(),
            write: 0,
            phase: 0.0,
        }
    }

    fn prepare(&mut self, sample_rate: f32) {
        let sr = sample_rate.max(8000.0);
        self.sample_rate = sr;
        let len = ((0.06 * sr) as usize + 16).max(256);
        self.left = vec![0.0; len];
        self.right = vec![0.0; len];
        self.write = 0;
        self.phase = 0.0;
    }
}

#[derive(Debug)]
struct FlangerPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<FlangerState>,
}

impl FlangerPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        let mut state = FlangerState::new();
        state.prepare(44_100.0);
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(state),
        }
    }
}

impl InsertPlugin for FlangerPlugin {
    stock_common!();

    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        let rate = self.params.get(0).max(0.01);
        let depth = (self.params.get(1) / 100.0).clamp(0.0, 1.0);
        let delay_ms = self.params.get(2).max(0.1);
        let feedback = (self.params.get(3) / 100.0).clamp(-0.95, 0.95);
        let mix = (self.params.get(4) / 100.0).clamp(0.0, 1.0);
        let base = delay_ms * 0.001 * sr;
        let depth_samples = depth * 0.01 * sr;
        let phase_step = std::f32::consts::TAU * rate / sr;
        let frames = left.len().min(right.len());
        let len = state.left.len().min(state.right.len());
        if len < 32 {
            return;
        }
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            let mod_l = (state.phase).sin();
            let mod_r = (state.phase + std::f32::consts::FRAC_PI_2).sin();
            let delay_l = (base + depth_samples * (0.5 + 0.5 * mod_l)).clamp(1.0, (len - 2) as f32);
            let delay_r = (base + depth_samples * (0.5 + 0.5 * mod_r)).clamp(1.0, (len - 2) as f32);
            let wet_l = read_delay(&state.left, state.write, delay_l);
            let wet_r = read_delay(&state.right, state.write, delay_r);
            let write_index = state.write;
            state.left[write_index] = dry_l + wet_l * feedback;
            state.right[write_index] = dry_r + wet_r * feedback;
            state.write += 1;
            if state.write >= len {
                state.write = 0;
            }
            left[index] = dry_l * (1.0 - mix) + wet_l * mix;
            right[index] = dry_r * (1.0 - mix) + wet_r * mix;
            state.phase += phase_step;
            if state.phase >= std::f32::consts::TAU {
                state.phase -= std::f32::consts::TAU;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// DC Phaser

#[derive(Clone, Copy, Debug, Default)]
struct AllpassStage {
    x1: f32,
    y1: f32,
}

impl AllpassStage {
    #[inline]
    fn process(&mut self, x: f32, a: f32) -> f32 {
        let y = a * x + self.x1 - a * self.y1;
        self.x1 = x;
        self.y1 = y;
        y
    }
}

#[derive(Debug)]
struct PhaserState {
    sample_rate: f32,
    phase: f32,
    left: [AllpassStage; 6],
    right: [AllpassStage; 6],
    feedback_l: f32,
    feedback_r: f32,
}

impl PhaserState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            phase: 0.0,
            left: [AllpassStage::default(); 6],
            right: [AllpassStage::default(); 6],
            feedback_l: 0.0,
            feedback_r: 0.0,
        }
    }

    fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate.max(8000.0);
        self.phase = 0.0;
        self.left = [AllpassStage::default(); 6];
        self.right = [AllpassStage::default(); 6];
        self.feedback_l = 0.0;
        self.feedback_r = 0.0;
    }
}

#[derive(Debug)]
struct PhaserPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<PhaserState>,
}

impl PhaserPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(PhaserState::new()),
        }
    }
}

impl InsertPlugin for PhaserPlugin {
    stock_common!();

    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        let rate = self.params.get(0).max(0.01);
        let depth = (self.params.get(1) / 100.0).clamp(0.0, 1.0);
        let center = self.params.get(2).clamp(50.0, sr * 0.4);
        let feedback = (self.params.get(3) / 100.0).clamp(-0.9, 0.9);
        let mix = (self.params.get(4) / 100.0).clamp(0.0, 1.0);
        let phase_step = std::f32::consts::TAU * rate / sr;
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            let lfo_l = (state.phase).sin();
            let lfo_r = (state.phase + std::f32::consts::FRAC_PI_2).sin();
            let freq_l = (center * 2.0f32.powf(lfo_l * depth * 1.8)).clamp(30.0, sr * 0.45);
            let freq_r = (center * 2.0f32.powf(lfo_r * depth * 1.8)).clamp(30.0, sr * 0.45);
            let tan_l = (std::f32::consts::PI * freq_l / sr).tan();
            let tan_r = (std::f32::consts::PI * freq_r / sr).tan();
            let a_l = ((tan_l - 1.0) / (tan_l + 1.0)).clamp(-0.999, 0.999);
            let a_r = ((tan_r - 1.0) / (tan_r + 1.0)).clamp(-0.999, 0.999);
            let mut wet_l = dry_l + state.feedback_l * feedback;
            let mut wet_r = dry_r + state.feedback_r * feedback;
            for stage in state.left.iter_mut() {
                wet_l = stage.process(wet_l, a_l);
            }
            for stage in state.right.iter_mut() {
                wet_r = stage.process(wet_r, a_r);
            }
            state.feedback_l = wet_l;
            state.feedback_r = wet_r;
            left[index] = dry_l * (1.0 - mix) + wet_l * mix;
            right[index] = dry_r * (1.0 - mix) + wet_r * mix;
            state.phase += phase_step;
            if state.phase >= std::f32::consts::TAU {
                state.phase -= std::f32::consts::TAU;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// DC Tremolo

#[derive(Debug)]
struct TremoloState {
    sample_rate: f32,
    phase: f32,
}

impl TremoloState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            phase: 0.0,
        }
    }

    fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate.max(8000.0);
        self.phase = 0.0;
    }
}

fn lfo_shape(phase: f32, shape: usize) -> f32 {
    match shape {
        1 => {
            let t = (phase / std::f32::consts::TAU).rem_euclid(1.0);
            4.0 * (t - 0.5).abs() - 1.0
        }
        2 => {
            if phase.sin() >= 0.0 {
                1.0
            } else {
                -1.0
            }
        }
        _ => phase.sin(),
    }
}

#[derive(Debug)]
struct TremoloPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<TremoloState>,
}

impl TremoloPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(TremoloState::new()),
        }
    }
}

impl InsertPlugin for TremoloPlugin {
    stock_common!();

    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        let rate = self.params.get(0).max(0.01);
        let depth = (self.params.get(1) / 100.0).clamp(0.0, 1.0);
        let shape = self.params.get(2).round().clamp(0.0, 2.0) as usize;
        let phase_offset = self.params.get(3) / 180.0 * std::f32::consts::PI;
        let mix = (self.params.get(4) / 100.0).clamp(0.0, 1.0);
        let phase_step = std::f32::consts::TAU * rate / sr;
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let lfo_l = lfo_shape(state.phase, shape);
            let lfo_r = lfo_shape(state.phase + phase_offset, shape);
            let gain_l = 1.0 - depth * (0.5 - 0.5 * lfo_l);
            let gain_r = 1.0 - depth * (0.5 - 0.5 * lfo_r);
            left[index] *= 1.0 - mix + gain_l * mix;
            right[index] *= 1.0 - mix + gain_r * mix;
            state.phase += phase_step;
            if state.phase >= std::f32::consts::TAU {
                state.phase -= std::f32::consts::TAU;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// DC Auto-Pan

#[derive(Debug)]
struct AutoPanState {
    sample_rate: f32,
    phase: f32,
}

impl AutoPanState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            phase: 0.0,
        }
    }

    fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate.max(8000.0);
        self.phase = 0.0;
    }
}

#[derive(Debug)]
struct AutoPanPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<AutoPanState>,
}

impl AutoPanPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(AutoPanState::new()),
        }
    }
}

impl InsertPlugin for AutoPanPlugin {
    stock_common!();

    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        let rate = self.params.get(0).max(0.01);
        let depth = (self.params.get(1) / 100.0).clamp(0.0, 1.0);
        let shape = self.params.get(2).round().clamp(0.0, 1.0) as usize;
        let mix = (self.params.get(3) / 100.0).clamp(0.0, 1.0);
        let phase_step = std::f32::consts::TAU * rate / sr;
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let lfo = lfo_shape(state.phase, shape);
            let pan = lfo * depth;
            let gain_l = if pan > 0.0 { 1.0 - pan } else { 1.0 };
            let gain_r = if pan < 0.0 { 1.0 + pan } else { 1.0 };
            left[index] *= 1.0 - mix + gain_l * mix;
            right[index] *= 1.0 - mix + gain_r * mix;
            state.phase += phase_step;
            if state.phase >= std::f32::consts::TAU {
                state.phase -= std::f32::consts::TAU;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// DC Distortion

#[derive(Debug)]
struct DistortionState {
    sample_rate: f32,
    lp_l: f32,
    lp_r: f32,
    prev_l: f32,
    prev_r: f32,
}

impl DistortionState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            lp_l: 0.0,
            lp_r: 0.0,
            prev_l: 0.0,
            prev_r: 0.0,
        }
    }

    fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate.max(8000.0);
        self.lp_l = 0.0;
        self.lp_r = 0.0;
        self.prev_l = 0.0;
        self.prev_r = 0.0;
    }
}

#[derive(Debug)]
struct DistortionPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DistortionState>,
}

impl DistortionPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DistortionState::new()),
        }
    }
}

impl InsertPlugin for DistortionPlugin {
    stock_common!();

    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        let mode = self.params.get(0).round().clamp(0.0, 2.0) as usize;
        let drive = 10.0f32.powf(self.params.get(1) / 20.0);
        let tone = (self.params.get(2) / 100.0).clamp(0.0, 1.0);
        let mix = (self.params.get(3) / 100.0).clamp(0.0, 1.0);
        let output = 10.0f32.powf(self.params.get(4) / 20.0);
        let cutoff = (800.0 * 22.5f32.powf(tone)).clamp(200.0, sr * 0.45);
        let lp_coeff = 1.0 - (-std::f32::consts::TAU * cutoff / sr).exp();
        let factor = match self.params.get(5).round() as i32 {
            1 => 2,
            2 => 4,
            _ => 1,
        };
        let shape = |x: f32| match mode {
            1 => (x * drive).clamp(-1.0, 1.0),
            2 => foldback(x * drive),
            _ => (x * drive).tanh(),
        };
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            let (wet_l, wet_r) = if factor == 1 {
                (shape(dry_l), shape(dry_r))
            } else {
                let prev_l = state.prev_l;
                let prev_r = state.prev_r;
                let mut acc_l = 0.0f32;
                let mut acc_r = 0.0f32;
                for sub in 1..=factor {
                    let t = sub as f32 / factor as f32;
                    acc_l += shape(prev_l + (dry_l - prev_l) * t);
                    acc_r += shape(prev_r + (dry_r - prev_r) * t);
                }
                (acc_l / factor as f32, acc_r / factor as f32)
            };
            state.prev_l = dry_l;
            state.prev_r = dry_r;
            state.lp_l += lp_coeff * (wet_l - state.lp_l);
            state.lp_r += lp_coeff * (wet_r - state.lp_r);
            left[index] = (dry_l * (1.0 - mix) + state.lp_l * mix) * output;
            right[index] = (dry_r * (1.0 - mix) + state.lp_r * mix) * output;
        }
    }
}

// ---------------------------------------------------------------------------
// DC Bitcrusher

#[derive(Debug)]
struct BitcrusherState {
    sample_rate: f32,
    hold_l: f32,
    hold_r: f32,
    counter: usize,
}

impl BitcrusherState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            hold_l: 0.0,
            hold_r: 0.0,
            counter: 0,
        }
    }

    fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate.max(8000.0);
        self.hold_l = 0.0;
        self.hold_r = 0.0;
        self.counter = 0;
    }
}

#[derive(Debug)]
struct BitcrusherPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<BitcrusherState>,
}

impl BitcrusherPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(BitcrusherState::new()),
        }
    }
}

impl InsertPlugin for BitcrusherPlugin {
    stock_common!();

    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let bits = self.params.get(0).round().clamp(2.0, 16.0);
        let downsample = self.params.get(1).round().clamp(1.0, 64.0) as usize;
        let mix = (self.params.get(2) / 100.0).clamp(0.0, 1.0);
        let output = 10.0f32.powf(self.params.get(3) / 20.0);
        let levels = 2.0f32.powf(bits - 1.0);
        let quantize = |x: f32| (x * levels).round() / levels;
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            if state.counter == 0 {
                state.hold_l = quantize(dry_l);
                state.hold_r = quantize(dry_r);
                state.counter = downsample;
            }
            state.counter = state.counter.saturating_sub(1);
            left[index] = (dry_l * (1.0 - mix) + state.hold_l * mix) * output;
            right[index] = (dry_r * (1.0 - mix) + state.hold_r * mix) * output;
        }
    }
}

// ---------------------------------------------------------------------------
// DC Bass Enhancer

#[derive(Debug)]
struct BassEnhancerState {
    sample_rate: f32,
    lp_l: f32,
    lp_r: f32,
}

impl BassEnhancerState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            lp_l: 0.0,
            lp_r: 0.0,
        }
    }

    fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate.max(8000.0);
        self.lp_l = 0.0;
        self.lp_r = 0.0;
    }
}

#[derive(Debug)]
struct BassEnhancerPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<BassEnhancerState>,
}

impl BassEnhancerPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(BassEnhancerState::new()),
        }
    }
}

impl InsertPlugin for BassEnhancerPlugin {
    stock_common!();

    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        let freq = self.params.get(0).clamp(20.0, sr * 0.45);
        let amount = (self.params.get(1) / 100.0).clamp(0.0, 1.0);
        let drive = 10.0f32.powf(self.params.get(2) / 20.0);
        let mix = (self.params.get(3) / 100.0).clamp(0.0, 1.0);
        let output = 10.0f32.powf(self.params.get(4) / 20.0);
        let lp_coeff = 1.0 - (-std::f32::consts::TAU * freq / sr).exp();
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            state.lp_l += lp_coeff * (dry_l - state.lp_l);
            state.lp_r += lp_coeff * (dry_r - state.lp_r);
            let high_l = dry_l - state.lp_l;
            let high_r = dry_r - state.lp_r;
            let low_l = state.lp_l * (1.0 - amount) + (state.lp_l * drive).tanh() * amount;
            let low_r = state.lp_r * (1.0 - amount) + (state.lp_r * drive).tanh() * amount;
            left[index] = (dry_l * (1.0 - mix) + (high_l + low_l) * mix) * output;
            right[index] = (dry_r * (1.0 - mix) + (high_r + low_r) * mix) * output;
        }
    }
}

// ---------------------------------------------------------------------------
// DC Gain / Phase

#[derive(Debug)]
struct GainPhaseState {
    sample_rate: f32,
}

impl GainPhaseState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
        }
    }

    fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate.max(8000.0);
    }
}

#[derive(Debug)]
struct GainPhasePlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<GainPhaseState>,
}

impl GainPhasePlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(GainPhaseState::new()),
        }
    }
}

impl InsertPlugin for GainPhasePlugin {
    stock_common!();

    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let _state = lock(&self.state);
        let gain = 10.0f32.powf(self.params.get(0) / 20.0);
        let invert = self.params.get(1).round() >= 0.5;
        let channel = self.params.get(2).round().clamp(0.0, 3.0) as usize;
        let swap = self.params.get(3).round() >= 0.5;
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let (mut l, mut r) = if swap {
                (right[index], left[index])
            } else {
                (left[index], right[index])
            };
            match channel {
                1 => {
                    let mono = (l + r) * 0.5;
                    l = mono;
                    r = mono;
                }
                2 => r = l,
                3 => l = r,
                _ => {}
            }
            if invert {
                l = -l;
                r = -r;
            }
            left[index] = l * gain;
            right[index] = r * gain;
        }
    }
}

// ---------------------------------------------------------------------------
// DC Mono Maker

#[derive(Debug)]
struct MonoMakerState {
    sample_rate: f32,
    lp_side: f32,
}

impl MonoMakerState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            lp_side: 0.0,
        }
    }

    fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate.max(8000.0);
        self.lp_side = 0.0;
    }
}

#[derive(Debug)]
struct MonoMakerPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<MonoMakerState>,
}

impl MonoMakerPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(MonoMakerState::new()),
        }
    }
}

impl InsertPlugin for MonoMakerPlugin {
    stock_common!();

    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        let freq = self.params.get(0).clamp(10.0, sr * 0.45);
        let amount = (self.params.get(1) / 100.0).clamp(0.0, 1.0);
        let output = 10.0f32.powf(self.params.get(2) / 20.0);
        let coeff = 1.0 - (-std::f32::consts::TAU * freq / sr).exp();
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let l = left[index];
            let r = right[index];
            let mid = (l + r) * 0.5;
            let side = (l - r) * 0.5;
            state.lp_side += coeff * (side - state.lp_side);
            let side_out = side - state.lp_side * amount;
            left[index] = (mid + side_out) * output;
            right[index] = (mid - side_out) * output;
        }
    }
}

// ---------------------------------------------------------------------------
// DC Mid/Side

#[derive(Debug)]
struct MidSideState {
    sample_rate: f32,
}

impl MidSideState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
        }
    }

    fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate.max(8000.0);
    }
}

#[derive(Debug)]
struct MidSidePlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<MidSideState>,
}

impl MidSidePlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(MidSideState::new()),
        }
    }
}

impl InsertPlugin for MidSidePlugin {
    stock_common!();

    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let _state = lock(&self.state);
        let mid_gain = 10.0f32.powf(self.params.get(0) / 20.0);
        let side_gain = 10.0f32.powf(self.params.get(1) / 20.0);
        let mode = self.params.get(2).round().clamp(0.0, 2.0) as usize;
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let l = left[index];
            let r = right[index];
            let mid = (l + r) * 0.5 * mid_gain;
            let side = (l - r) * 0.5 * side_gain;
            match mode {
                1 => {
                    left[index] = mid;
                    right[index] = mid;
                }
                2 => {
                    left[index] = side;
                    right[index] = -side;
                }
                _ => {
                    left[index] = mid + side;
                    right[index] = mid - side;
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// DC Vocal Strip

#[derive(Debug)]
struct VocalStripState {
    sample_rate: f32,
    hpf_l: Biquad,
    hpf_r: Biquad,
    presence_l: Biquad,
    presence_r: Biquad,
    env_db: f32,
}

impl VocalStripState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            hpf_l: Biquad::default(),
            hpf_r: Biquad::default(),
            presence_l: Biquad::default(),
            presence_r: Biquad::default(),
            env_db: 0.0,
        }
    }

    fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate.max(8000.0);
        self.hpf_l.reset();
        self.hpf_r.reset();
        self.presence_l.reset();
        self.presence_r.reset();
        self.env_db = 0.0;
    }
}

#[derive(Debug)]
struct VocalStripPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<VocalStripState>,
    meter: AtomicU32,
}

impl VocalStripPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(VocalStripState::new()),
            meter: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}

impl InsertPlugin for VocalStripPlugin {
    stock_common!();

    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        let hpf = highpass_coeffs(sr, self.params.get(0), 0.707);
        let presence = peaking_coeffs(sr, self.params.get(1), self.params.get(2), 1.0);
        state.hpf_l.set_coeffs(hpf);
        state.hpf_r.set_coeffs(hpf);
        state.presence_l.set_coeffs(presence);
        state.presence_r.set_coeffs(presence);
        let threshold = self.params.get(3);
        let ratio = self.params.get(4).max(1.0);
        let attack = time_coeff(self.params.get(5), sr);
        let release = time_coeff(self.params.get(6), sr);
        let makeup = self.params.get(7);
        let frames = left.len().min(right.len());
        let mut reduction = 0.0f32;
        for index in 0..frames {
            let mut l = state.hpf_l.process(left[index]);
            l = state.presence_l.process(l);
            let mut r = state.hpf_r.process(right[index]);
            r = state.presence_r.process(r);
            let peak = l.abs().max(r.abs()).max(1e-9);
            let level_db = 20.0 * peak.log10();
            let over = level_db - threshold;
            let target = if over > 0.0 {
                -over * (1.0 - 1.0 / ratio)
            } else {
                0.0
            };
            let coeff = if target < state.env_db {
                attack
            } else {
                release
            };
            state.env_db = target + coeff * (state.env_db - target);
            let gain = 10.0f32.powf((state.env_db + makeup) / 20.0);
            left[index] = l * gain;
            right[index] = r * gain;
            reduction = reduction.max((-state.env_db).max(0.0) / 60.0);
        }
        let previous = f32::from_bits(self.meter.load(Ordering::Relaxed));
        self.meter
            .store(reduction.max(previous * 0.92).to_bits(), Ordering::Relaxed);
    }

    fn meter(&self) -> f32 {
        f32::from_bits(self.meter.load(Ordering::Relaxed))
    }
}

// ---------------------------------------------------------------------------
// DC Maximizer

#[derive(Debug)]
struct MaximizerState {
    sample_rate: f32,
    gain: f32,
}

impl MaximizerState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            gain: 1.0,
        }
    }

    fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate.max(8000.0);
        self.gain = 1.0;
    }
}

#[derive(Debug)]
struct MaximizerPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<MaximizerState>,
    meter: AtomicU32,
}

impl MaximizerPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(MaximizerState::new()),
            meter: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}

impl InsertPlugin for MaximizerPlugin {
    stock_common!();

    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        let input_gain = 10.0f32.powf(self.params.get(0) / 20.0);
        let ceiling = 10.0f32.powf(self.params.get(1) / 20.0);
        let release = time_coeff(self.params.get(2), sr);
        let attack = time_coeff(1.0, sr);
        let soft_clip = self.params.get(3).round() >= 0.5;
        let clip_norm = 1.5f32.tanh();
        let frames = left.len().min(right.len());
        let mut reduction = 0.0f32;
        for index in 0..frames {
            let mut l = left[index] * input_gain;
            let mut r = right[index] * input_gain;
            if soft_clip {
                l = (l * 1.5).tanh() / clip_norm;
                r = (r * 1.5).tanh() / clip_norm;
            }
            let peak = l.abs().max(r.abs()).max(1e-9);
            let target = if peak > ceiling { ceiling / peak } else { 1.0 };
            let coeff = if target < state.gain { attack } else { release };
            state.gain = target + coeff * (state.gain - target);
            state.gain = state.gain.clamp(0.0, 1.0);
            reduction =
                reduction.max((-20.0 * state.gain.max(1e-6).log10()).clamp(0.0, 60.0) / 60.0);
            left[index] = (l * state.gain).clamp(-ceiling, ceiling);
            right[index] = (r * state.gain).clamp(-ceiling, ceiling);
        }
        let previous = f32::from_bits(self.meter.load(Ordering::Relaxed));
        self.meter
            .store(reduction.max(previous * 0.92).to_bits(), Ordering::Relaxed);
    }

    fn meter(&self) -> f32 {
        f32::from_bits(self.meter.load(Ordering::Relaxed))
    }
}

// ---------------------------------------------------------------------------
// Vintage Pack 1

fn next_noise(rng: &mut u32) -> f32 {
    let mut x = *rng;
    if x == 0 {
        x = 0x1234_5678;
    }
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    *rng = x;
    (x as f32 / u32::MAX as f32) * 2.0 - 1.0
}

#[derive(Debug)]
struct TapeState {
    sample_rate: f32,
    delay_l: Vec<f32>,
    delay_r: Vec<f32>,
    write: usize,
    wow_phase: f32,
    flutter_phase: f32,
    bump_l: Biquad,
    bump_r: Biquad,
    tone_l: f32,
    tone_r: f32,
    prev_l: f32,
    prev_r: f32,
    rng: u32,
    meter_l: f32,
    meter_r: f32,
}

impl TapeState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            delay_l: Vec::new(),
            delay_r: Vec::new(),
            write: 0,
            wow_phase: 0.0,
            flutter_phase: 0.0,
            bump_l: Biquad::default(),
            bump_r: Biquad::default(),
            tone_l: 0.0,
            tone_r: 0.0,
            prev_l: 0.0,
            prev_r: 0.0,
            rng: 0x1234_5678,
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }

    fn prepare(&mut self, sample_rate: f32) {
        let sr = sample_rate.max(8000.0);
        self.sample_rate = sr;
        let len = ((0.02 * sr) as usize + 16).max(256);
        self.delay_l = vec![0.0; len];
        self.delay_r = vec![0.0; len];
        self.write = 0;
        self.wow_phase = 0.0;
        self.flutter_phase = 0.0;
        self.bump_l = Biquad::default();
        self.bump_r = Biquad::default();
        self.tone_l = 0.0;
        self.tone_r = 0.0;
        self.prev_l = 0.0;
        self.prev_r = 0.0;
        self.rng = 0x1234_5678;
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}

#[derive(Debug)]
struct TapePlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<TapeState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}

impl TapePlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        let mut state = TapeState::new();
        state.prepare(44_100.0);
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(state),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}

impl InsertPlugin for TapePlugin {
    stock_common!();

    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        let drive = 10.0f32.powf(self.params.get(0) / 20.0);
        let bias = (self.params.get(1) / 100.0 - 0.5) * 0.4;
        let bias_tanh = bias.tanh();
        let wow = (self.params.get(2) / 100.0).clamp(0.0, 1.0);
        let wow_depth = 0.002 * sr * wow;
        let flutter_depth = 0.00025 * sr * wow;
        let wow_step = std::f32::consts::TAU * 0.7 / sr;
        let flutter_step = std::f32::consts::TAU * 6.3 / sr;
        let bump = low_shelf_coeffs(sr, 80.0, self.params.get(3) / 100.0 * 6.0);
        state.bump_l.set_coeffs(bump);
        state.bump_r.set_coeffs(bump);
        let tone = (self.params.get(4) / 100.0).clamp(0.0, 1.0);
        let cutoff = (1200.0 * 15.0f32.powf(tone)).clamp(400.0, sr * 0.45);
        let tone_coeff = 1.0 - (-std::f32::consts::TAU * cutoff / sr).exp();
        let hiss = (self.params.get(5) / 100.0).clamp(0.0, 1.0) * 0.02;
        let mix = (self.params.get(6) / 100.0).clamp(0.0, 1.0);
        let output = 10.0f32.powf(self.params.get(7) / 20.0);
        let factor = match self.params.get(8).round() as i32 {
            1 => 2,
            2 => 4,
            _ => 1,
        };
        let shape = |x: f32| (x * drive + bias).tanh() - bias_tanh;
        let frames = left.len().min(right.len());
        let len = state.delay_l.len().min(state.delay_r.len());
        if len < 8 {
            return;
        }
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            let delay = (0.001 * sr
                + state.wow_phase.sin() * wow_depth
                + state.flutter_phase.sin() * flutter_depth)
                .clamp(1.0, (len - 2) as f32);
            let delayed_l = read_delay(&state.delay_l, state.write, delay);
            let delayed_r = read_delay(&state.delay_r, state.write, delay);
            let write_index = state.write;
            state.delay_l[write_index] = dry_l;
            state.delay_r[write_index] = dry_r;
            state.write += 1;
            if state.write >= len {
                state.write = 0;
            }
            let input_l = state.bump_l.process(delayed_l);
            let input_r = state.bump_r.process(delayed_r);
            let (wet_l, wet_r) = if factor == 1 {
                (shape(input_l), shape(input_r))
            } else {
                let prev_l = state.prev_l;
                let prev_r = state.prev_r;
                let mut acc_l = 0.0f32;
                let mut acc_r = 0.0f32;
                for sub in 1..=factor {
                    let t = sub as f32 / factor as f32;
                    acc_l += shape(prev_l + (input_l - prev_l) * t);
                    acc_r += shape(prev_r + (input_r - prev_r) * t);
                }
                (acc_l / factor as f32, acc_r / factor as f32)
            };
            state.prev_l = input_l;
            state.prev_r = input_r;
            state.tone_l += tone_coeff * (wet_l - state.tone_l);
            state.tone_r += tone_coeff * (wet_r - state.tone_r);
            let mut wet_l = state.tone_l;
            let mut wet_r = state.tone_r;
            if hiss > 0.0 {
                wet_l += next_noise(&mut state.rng) * hiss;
                wet_r += next_noise(&mut state.rng) * hiss;
            }
            wet_l *= output;
            wet_r *= output;
            let out_l = dry_l * (1.0 - mix) + wet_l * mix;
            let out_r = dry_r * (1.0 - mix) + wet_r * mix;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
            state.wow_phase += wow_step;
            if state.wow_phase >= std::f32::consts::TAU {
                state.wow_phase -= std::f32::consts::TAU;
            }
            state.flutter_phase += flutter_step;
            if state.flutter_phase >= std::f32::consts::TAU {
                state.flutter_phase -= std::f32::consts::TAU;
            }
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }

    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

#[derive(Debug)]
struct ValveState {
    sample_rate: f32,
    hp_l: Biquad,
    hp_r: Biquad,
    low_l: Biquad,
    low_r: Biquad,
    high_l: Biquad,
    high_r: Biquad,
    presence_l: Biquad,
    presence_r: Biquad,
    prev_l: f32,
    prev_r: f32,
    meter_l: f32,
    meter_r: f32,
}

impl ValveState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            hp_l: Biquad::default(),
            hp_r: Biquad::default(),
            low_l: Biquad::default(),
            low_r: Biquad::default(),
            high_l: Biquad::default(),
            high_r: Biquad::default(),
            presence_l: Biquad::default(),
            presence_r: Biquad::default(),
            prev_l: 0.0,
            prev_r: 0.0,
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }

    fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate.max(8000.0);
        for filter in [
            &mut self.hp_l,
            &mut self.hp_r,
            &mut self.low_l,
            &mut self.low_r,
            &mut self.high_l,
            &mut self.high_r,
            &mut self.presence_l,
            &mut self.presence_r,
        ] {
            *filter = Biquad::default();
        }
        self.prev_l = 0.0;
        self.prev_r = 0.0;
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}

#[derive(Debug)]
struct ValvePlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<ValveState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}

impl ValvePlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(ValveState::new()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}

impl InsertPlugin for ValvePlugin {
    stock_common!();

    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let state = &mut *state;
        // Power switch off bypasses the valve stage (dry passthrough) and
        // drops the output meters.
        if self.params.get(7).round() < 0.5 {
            for filter in [
                &mut state.hp_l,
                &mut state.hp_r,
                &mut state.low_l,
                &mut state.low_r,
                &mut state.high_l,
                &mut state.high_r,
                &mut state.presence_l,
                &mut state.presence_r,
            ] {
                *filter = Biquad::default();
            }
            state.prev_l = 0.0;
            state.prev_r = 0.0;
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let sr = state.sample_rate.max(1.0);
        let hp = highpass_coeffs(sr, 30.0, 0.707);
        let warmth = self.params.get(2) / 100.0;
        let low = low_shelf_coeffs(sr, 250.0, warmth * 4.0);
        let high = high_shelf_coeffs(sr, 6000.0, -warmth * 4.0);
        let presence = peaking_coeffs(sr, 3000.0, self.params.get(3) / 100.0 * 8.0, 1.0);
        state.hp_l.set_coeffs(hp);
        state.hp_r.set_coeffs(hp);
        state.low_l.set_coeffs(low);
        state.low_r.set_coeffs(low);
        state.high_l.set_coeffs(high);
        state.high_r.set_coeffs(high);
        state.presence_l.set_coeffs(presence);
        state.presence_r.set_coeffs(presence);
        let drive = 10.0f32.powf(self.params.get(0) / 20.0);
        let bias = self.params.get(1) / 100.0 * 0.5;
        let bias_tanh = bias.tanh();
        let output = 10.0f32.powf(self.params.get(4) / 20.0);
        let mix = (self.params.get(5) / 100.0).clamp(0.0, 1.0);
        let factor = match self.params.get(6).round() as i32 {
            1 => 2,
            2 => 4,
            _ => 1,
        };
        let shape = |x: f32| (x * drive + bias).tanh() - bias_tanh;
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            let mut l = state.hp_l.process(dry_l);
            l = state.low_l.process(l);
            l = state.high_l.process(l);
            l = state.presence_l.process(l);
            let mut r = state.hp_r.process(dry_r);
            r = state.low_r.process(r);
            r = state.high_r.process(r);
            r = state.presence_r.process(r);
            let (wet_l, wet_r) = if factor == 1 {
                (shape(l), shape(r))
            } else {
                let prev_l = state.prev_l;
                let prev_r = state.prev_r;
                let mut acc_l = 0.0f32;
                let mut acc_r = 0.0f32;
                for sub in 1..=factor {
                    let t = sub as f32 / factor as f32;
                    acc_l += shape(prev_l + (l - prev_l) * t);
                    acc_r += shape(prev_r + (r - prev_r) * t);
                }
                (acc_l / factor as f32, acc_r / factor as f32)
            };
            state.prev_l = l;
            state.prev_r = r;
            let wet_l = wet_l * output;
            let wet_r = wet_r * output;
            let out_l = dry_l * (1.0 - mix) + wet_l * mix;
            let out_r = dry_r * (1.0 - mix) + wet_r * mix;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }

    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

#[derive(Debug)]
struct OptoState {
    sample_rate: f32,
    env_db: f32,
    hpf: Biquad,
    meter_l: f32,
    meter_r: f32,
}

impl OptoState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            env_db: 0.0,
            hpf: Biquad::default(),
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }

    fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate.max(8000.0);
        self.env_db = 0.0;
        self.hpf = Biquad::default();
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}

#[derive(Debug)]
struct OptoPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<OptoState>,
    meter: AtomicU32,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}

impl OptoPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(OptoState::new()),
            meter: AtomicU32::new(0.0f32.to_bits()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}

impl InsertPlugin for OptoPlugin {
    stock_common!();

    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        // Power switch: off bypasses the processor (dry passthrough) and
        // drops the meters, like switching the unit off in a rack.
        if self.params.get(8).round() < 0.5 {
            state.env_db = 0.0;
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let peak_reduction = self.params.get(0).clamp(0.0, 100.0);
        let threshold = -6.0 - peak_reduction * 0.42;
        let limit = self.params.get(6).round() >= 0.5;
        let ratio = if limit { 100.0f32 } else { 3.0f32 };
        let emphasis = self.params.get(7).round() >= 0.5;
        // Fixed, program-dependent optical timing: no exposed attack/release
        // or sidechain HPF controls, matching the hardware's simple panel.
        let attack = time_coeff(10.0, sr);
        let release_ms = 300.0 * (1.0 + (-state.env_db / 12.0).clamp(0.0, 2.0) * 0.8);
        let release = time_coeff(release_ms, sr);
        let gain_db = self.params.get(1);
        let mix = (self.params.get(5) / 100.0).clamp(0.0, 1.0);
        if emphasis {
            state.hpf.set_coeffs(highpass_coeffs(sr, 1500.0, 0.707));
        }
        let frames = left.len().min(right.len());
        let mut reduction = 0.0f32;
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            let mono = (dry_l + dry_r) * 0.5;
            let detector = if emphasis {
                (mono + state.hpf.process(mono) * 0.7).abs().max(1e-9)
            } else {
                mono.abs().max(1e-9)
            };
            let level_db = 20.0 * detector.log10();
            let over = level_db - threshold;
            let target = if over > 0.0 {
                -over * (1.0 - 1.0 / ratio)
            } else {
                0.0
            };
            let coeff = if target < state.env_db {
                attack
            } else {
                release
            };
            state.env_db = target + coeff * (state.env_db - target);
            reduction = reduction.max((-state.env_db).max(0.0) / 60.0);
            let gain = 10.0f32.powf((state.env_db + gain_db) / 20.0);
            let wet_l = dry_l * gain;
            let wet_r = dry_r * gain;
            let out_l = dry_l * (1.0 - mix) + wet_l * mix;
            let out_r = dry_r * (1.0 - mix) + wet_r * mix;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        let previous = f32::from_bits(self.meter.load(Ordering::Relaxed));
        self.meter
            .store(reduction.max(previous * 0.92).to_bits(), Ordering::Relaxed);
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }

    fn meter(&self) -> f32 {
        f32::from_bits(self.meter.load(Ordering::Relaxed))
    }

    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

#[derive(Debug)]
struct FetState {
    sample_rate: f32,
    env_db: f32,
    meter_l: f32,
    meter_r: f32,
}

impl FetState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            env_db: 0.0,
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }

    fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate.max(8000.0);
        self.env_db = 0.0;
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}

#[derive(Debug)]
struct FetPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<FetState>,
    meter: AtomicU32,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}

impl FetPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(FetState::new()),
            meter: AtomicU32::new(0.0f32.to_bits()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}

impl InsertPlugin for FetPlugin {
    stock_common!();

    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        let input = 10.0f32.powf(self.params.get(0) / 20.0);
        let output = 10.0f32.powf(self.params.get(1) / 20.0);
        let attack = time_coeff(self.params.get(2), sr);
        let release = time_coeff(self.params.get(3), sr);
        let ratio = [4.0f32, 8.0, 12.0, 20.0][self.params.get(4).round().clamp(0.0, 3.0) as usize];
        let mix = (self.params.get(5) / 100.0).clamp(0.0, 1.0);
        let threshold = -20.0f32;
        let frames = left.len().min(right.len());
        let mut reduction = 0.0f32;
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            let driven_l = dry_l * input;
            let driven_r = dry_r * input;
            let peak = driven_l.abs().max(driven_r.abs()).max(1e-9);
            let level_db = 20.0 * peak.log10();
            let over = level_db - threshold;
            let target = if over > 0.0 {
                -over * (1.0 - 1.0 / ratio)
            } else {
                0.0
            };
            let coeff = if target < state.env_db {
                attack
            } else {
                release
            };
            state.env_db = target + coeff * (state.env_db - target);
            reduction = reduction.max((-state.env_db).max(0.0) / 60.0);
            let gain = 10.0f32.powf(state.env_db / 20.0) * output;
            let wet_l = driven_l * gain;
            let wet_r = driven_r * gain;
            let out_l = dry_l * (1.0 - mix) + wet_l * mix;
            let out_r = dry_r * (1.0 - mix) + wet_r * mix;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        let previous = f32::from_bits(self.meter.load(Ordering::Relaxed));
        self.meter
            .store(reduction.max(previous * 0.92).to_bits(), Ordering::Relaxed);
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }

    fn meter(&self) -> f32 {
        f32::from_bits(self.meter.load(Ordering::Relaxed))
    }

    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

#[derive(Debug)]
struct BusCompState {
    sample_rate: f32,
    env_db: f32,
    hpf: Biquad,
    fade_gain: f32,
    meter_l: f32,
    meter_r: f32,
}

impl BusCompState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            env_db: 0.0,
            hpf: Biquad::default(),
            fade_gain: 1.0,
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }

    fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate.max(8000.0);
        self.env_db = 0.0;
        self.hpf = Biquad::default();
        self.fade_gain = 1.0;
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}

#[derive(Debug)]
struct BusCompPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<BusCompState>,
    meter: AtomicU32,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}

impl BusCompPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(BusCompState::new()),
            meter: AtomicU32::new(0.0f32.to_bits()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}

impl InsertPlugin for BusCompPlugin {
    stock_common!();

    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        // IN pushbutton: when disengaged the compressor is bypassed and the
        // gain-reduction meter drops to zero.
        if self.params.get(10).round() < 0.5 {
            state.env_db = 0.0;
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let sr = state.sample_rate.max(1.0);
        let threshold = self.params.get(0);
        let ratio = [2.0f32, 4.0, 10.0][self.params.get(1).round().clamp(0.0, 2.0) as usize];
        let attack_ms = [0.1f32, 0.3, 1.0, 3.0, 10.0, 30.0]
            [self.params.get(2).round().clamp(0.0, 5.0) as usize];
        let attack = time_coeff(attack_ms, sr);
        let release_index = self.params.get(3).round().clamp(0.0, 5.0) as usize;
        let release_ms = if release_index >= 5 {
            (150.0 + (-state.env_db).max(0.0) * 35.0).clamp(100.0, 3000.0)
        } else {
            [100.0f32, 300.0, 600.0, 1200.0, 2400.0][release_index]
        };
        let release = time_coeff(release_ms, sr);
        let makeup = self.params.get(4);
        let mix = (self.params.get(6) / 100.0).clamp(0.0, 1.0);
        let hpf = highpass_coeffs(sr, self.params.get(5), 0.707);
        state.hpf.set_coeffs(hpf);
        let rate_seconds = [1.0f32, 3.0, 5.0, 10.0, 20.0, 40.0, 60.0]
            [self.params.get(7).round().clamp(0.0, 6.0) as usize];
        let auto_fade = self.params.get(8).round() >= 0.5;
        let fade_target = if auto_fade { 0.0 } else { 1.0 };
        let fade_step = 1.0 / (rate_seconds * sr);
        let headroom = 10.0f32.powf(-self.params.get(9).clamp(0.0, 12.0) / 20.0);
        let frames = left.len().min(right.len());
        let mut reduction = 0.0f32;
        for index in 0..frames {
            let dry_l = left[index] * headroom;
            let dry_r = right[index] * headroom;
            let mono = (dry_l + dry_r) * 0.5;
            let detector = state.hpf.process(mono).abs().max(1e-9);
            let level_db = 20.0 * detector.log10();
            let over = level_db - threshold;
            let target = if over > 0.0 {
                -over * (1.0 - 1.0 / ratio)
            } else {
                0.0
            };
            let coeff = if target < state.env_db {
                attack
            } else {
                release
            };
            state.env_db = target + coeff * (state.env_db - target);
            reduction = reduction.max((-state.env_db).max(0.0) / 60.0);
            let gain = 10.0f32.powf((state.env_db + makeup) / 20.0);
            let wet_l = dry_l * gain;
            let wet_r = dry_r * gain;
            if state.fade_gain < fade_target {
                state.fade_gain = (state.fade_gain + fade_step).min(fade_target);
            } else if state.fade_gain > fade_target {
                state.fade_gain = (state.fade_gain - fade_step).max(fade_target);
            }
            let out_l = (dry_l * (1.0 - mix) + wet_l * mix) * state.fade_gain;
            let out_r = (dry_r * (1.0 - mix) + wet_r * mix) * state.fade_gain;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        let previous = f32::from_bits(self.meter.load(Ordering::Relaxed));
        self.meter
            .store(reduction.max(previous * 0.92).to_bits(), Ordering::Relaxed);
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }

    fn meter(&self) -> f32 {
        f32::from_bits(self.meter.load(Ordering::Relaxed))
    }

    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

#[derive(Debug)]
struct SpringState {
    sample_rate: f32,
    ap_l: Vec<AllpassLine>,
    ap_r: Vec<AllpassLine>,
    combs_l: Vec<CombLine>,
    combs_r: Vec<CombLine>,
    lp_l: f32,
    lp_r: f32,
    meter_l: f32,
    meter_r: f32,
}

impl SpringState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            ap_l: Vec::new(),
            ap_r: Vec::new(),
            combs_l: Vec::new(),
            combs_r: Vec::new(),
            lp_l: 0.0,
            lp_r: 0.0,
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }

    fn prepare(&mut self, sample_rate: f32) {
        let sr = sample_rate.max(8000.0);
        self.sample_rate = sr;
        let scale = sr / 44_100.0;
        let max_ap = ((89.0 * scale * 1.2) as usize + 16).max(32);
        self.ap_l = (0..4).map(|_| AllpassLine::new(max_ap)).collect();
        self.ap_r = (0..4).map(|_| AllpassLine::new(max_ap + 4)).collect();
        let max_comb = ((0.09 * sr) as usize + 64).max(128);
        self.combs_l = (0..2).map(|_| CombLine::new(max_comb)).collect();
        self.combs_r = (0..2).map(|_| CombLine::new(max_comb + 32)).collect();
        self.lp_l = 0.0;
        self.lp_r = 0.0;
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}

#[derive(Debug)]
struct SpringPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<SpringState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}

impl SpringPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        let mut state = SpringState::new();
        state.prepare(44_100.0);
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(state),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}

impl InsertPlugin for SpringPlugin {
    stock_common!();

    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        let scale = sr / 44_100.0;
        let dwell = (self.params.get(0) / 100.0).clamp(0.0, 1.0);
        let drive = 1.0 + dwell * 5.0;
        let norm = 1.0 / (1.0 + dwell * 2.0);
        let decay = self.params.get(1).max(0.1);
        let tone = (self.params.get(2) / 100.0).clamp(0.0, 1.0);
        let mix = (self.params.get(3) / 100.0).clamp(0.0, 1.0);
        let output = 10.0f32.powf(self.params.get(4) / 20.0);
        let width = (self.params.get(5) / 100.0).clamp(0.0, 1.0);
        let cutoff = (800.0 * 20.0f32.powf(tone)).clamp(400.0, sr * 0.45);
        let lp_coeff = 1.0 - (-std::f32::consts::TAU * cutoff / sr).exp();
        let damp = (1.0 - tone) * 0.5;
        let ap_delays = [
            ((37.0 * scale) as usize).max(2),
            ((53.0 * scale) as usize).max(2),
            ((71.0 * scale) as usize).max(2),
            ((89.0 * scale) as usize).max(2),
        ];
        let comb_delays_l = [
            ((0.047 * sr) as usize).max(2),
            ((0.071 * sr) as usize).max(2),
        ];
        let comb_delays_r = [
            ((0.053 * sr) as usize).max(2),
            ((0.079 * sr) as usize).max(2),
        ];
        let feedbacks_l = [
            (-6.907_755 * comb_delays_l[0] as f32 / (decay * sr))
                .exp()
                .clamp(0.0, 0.98),
            (-6.907_755 * comb_delays_l[1] as f32 / (decay * sr))
                .exp()
                .clamp(0.0, 0.98),
        ];
        let feedbacks_r = [
            (-6.907_755 * comb_delays_r[0] as f32 / (decay * sr))
                .exp()
                .clamp(0.0, 0.98),
            (-6.907_755 * comb_delays_r[1] as f32 / (decay * sr))
                .exp()
                .clamp(0.0, 0.98),
        ];
        let frames = left.len().min(right.len());
        if state.ap_l.len() < 4 || state.combs_l.len() < 2 {
            return;
        }
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            let mono = (dry_l + dry_r) * 0.5;
            let driven = (mono * drive).tanh() * norm;
            let mut l = driven;
            let mut r = driven;
            for (stage, delay) in state.ap_l.iter_mut().zip(ap_delays) {
                l = stage.process(l, delay);
            }
            for (stage, delay) in state.ap_r.iter_mut().zip(ap_delays) {
                r = stage.process(r, delay + 2);
            }
            let mut wet_l = 0.0f32;
            let mut wet_r = 0.0f32;
            for (comb_index, comb) in state.combs_l.iter_mut().enumerate() {
                wet_l += comb.process(l, comb_delays_l[comb_index], feedbacks_l[comb_index], damp);
            }
            for (comb_index, comb) in state.combs_r.iter_mut().enumerate() {
                wet_r += comb.process(r, comb_delays_r[comb_index], feedbacks_r[comb_index], damp);
            }
            state.lp_l += lp_coeff * (wet_l - state.lp_l);
            state.lp_r += lp_coeff * (wet_r - state.lp_r);
            wet_l = state.lp_l;
            wet_r = state.lp_r;
            let mid = (wet_l + wet_r) * 0.5;
            let side = (wet_l - wet_r) * 0.5 * width;
            wet_l = (mid + side) * output;
            wet_r = (mid - side) * output;
            let out_l = dry_l * (1.0 - mix) + wet_l * mix;
            let out_r = dry_r * (1.0 - mix) + wet_r * mix;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }

    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---------------------------------------------------------------------------
// Factory

/// Creates a stock plug-in instance, prepared for the given audio format.
// ---------------------------------------------------------------------------
// Vintage Pack 2 processors
// ---------------------------------------------------------------------------

#[inline]
fn hw_delay_read(buffer: &[f32], write: usize, delay: f32) -> f32 {
    let len = buffer.len();
    if len < 2 {
        return 0.0;
    }
    let delay = delay.clamp(1.0, (len - 2) as f32);
    let pos = (write as f32 - delay).rem_euclid(len as f32);
    let i0 = pos.floor() as usize % len;
    let i1 = (i0 + 1) % len;
    let frac = pos - pos.floor();
    buffer[i0] * (1.0 - frac) + buffer[i1] * frac
}

// ---- DCVA Echo 301 (tape echo) ----

#[derive(Debug)]
struct EchoState {
    sample_rate: f32,
    buf_l: Vec<f32>,
    buf_r: Vec<f32>,
    write: usize,
    lfo_phase: f32,
    bass_l: Biquad,
    bass_r: Biquad,
    treble_l: Biquad,
    treble_r: Biquad,
    age_lp: f32,
    combs_l: Vec<CombLine>,
    combs_r: Vec<CombLine>,
    ap_l: Vec<AllpassLine>,
    ap_r: Vec<AllpassLine>,
    meter_l: f32,
    meter_r: f32,
}

impl EchoState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            buf_l: Vec::new(),
            buf_r: Vec::new(),
            write: 0,
            lfo_phase: 0.0,
            bass_l: Biquad::default(),
            bass_r: Biquad::default(),
            treble_l: Biquad::default(),
            treble_r: Biquad::default(),
            age_lp: 0.0,
            combs_l: Vec::new(),
            combs_r: Vec::new(),
            ap_l: Vec::new(),
            ap_r: Vec::new(),
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }

    fn prepare(&mut self, sample_rate: f32) {
        let sr = sample_rate.max(8000.0);
        self.sample_rate = sr;
        let delay_max = (2.6 * sr) as usize + 64;
        self.buf_l = vec![0.0; delay_max];
        self.buf_r = vec![0.0; delay_max];
        self.write = 0;
        self.lfo_phase = 0.0;
        self.bass_l = Biquad::default();
        self.bass_r = Biquad::default();
        self.treble_l = Biquad::default();
        self.treble_r = Biquad::default();
        self.age_lp = 0.0;
        let scale = sr / 44_100.0;
        let comb_max = ((1557.0 * scale * 1.2) as usize + 64).max(128);
        let ap_max = ((556.0 * scale * 1.2) as usize + 64).max(64);
        self.combs_l = (0..4).map(|_| CombLine::new(comb_max)).collect();
        self.combs_r = (0..4).map(|_| CombLine::new(comb_max)).collect();
        self.ap_l = (0..2).map(|_| AllpassLine::new(ap_max)).collect();
        self.ap_r = (0..2).map(|_| AllpassLine::new(ap_max)).collect();
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}

#[derive(Debug)]
struct EchoPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<EchoState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}

impl EchoPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        let mut state = EchoState::new();
        state.prepare(44_100.0);
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(state),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}

impl InsertPlugin for EchoPlugin {
    stock_common!();

    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(10).round() < 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let input_level = 0.35 + (self.params.get(0) / 100.0).clamp(0.0, 1.0) * 1.45;
        let echo_volume = (self.params.get(1) / 100.0).clamp(0.0, 1.0);
        let reverb_volume = (self.params.get(2) / 100.0).clamp(0.0, 1.0);
        let base_ms = self.params.get(3).clamp(40.0, 1000.0);
        let intensity = (self.params.get(4) / 100.0).clamp(0.0, 0.95);
        let bass_db = self.params.get(5);
        let treble_db = self.params.get(6);
        let wow = (self.params.get(7) / 100.0).clamp(0.0, 1.0);
        let age = (self.params.get(8) / 100.0).clamp(0.0, 1.0);
        let mode = self.params.get(9).round().clamp(0.0, 7.0) as usize;
        let reverb_only = mode == 7;
        let taps: &[f32] = match mode {
            0 => &[1.0],
            1 => &[1.5],
            2 => &[2.0],
            3 => &[1.0, 1.5],
            4 => &[1.0, 2.0],
            5 => &[1.5, 2.0],
            6 => &[1.0, 1.5, 2.0],
            _ => &[],
        };
        state
            .bass_l
            .set_coeffs(low_shelf_coeffs(sr, 220.0, bass_db));
        state
            .bass_r
            .set_coeffs(low_shelf_coeffs(sr, 220.0, bass_db));
        state
            .treble_l
            .set_coeffs(high_shelf_coeffs(sr, 3200.0, treble_db));
        state
            .treble_r
            .set_coeffs(high_shelf_coeffs(sr, 3200.0, treble_db));
        let age_coeff = 1.0 - age * 0.65;
        let scale = sr / 44_100.0;
        let comb_bases = [1116.0f32, 1277.0, 1422.0, 1557.0];
        let comb_delays: [usize; 4] =
            std::array::from_fn(|i| ((comb_bases[i] * scale) as usize).max(2));
        let ap_delays = [
            ((556.0 * scale) as usize).max(2),
            ((341.0 * scale) as usize).max(2),
        ];
        let comb_feedback = (-6.907_755 * (1116.0 * scale) / (1.4 * sr))
            .exp()
            .clamp(0.0, 0.9);
        let lfo_step = std::f32::consts::TAU * 0.55 / sr;
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            let mono = (dry_l + dry_r) * 0.5 * input_level;
            state.lfo_phase += lfo_step;
            if state.lfo_phase > std::f32::consts::TAU {
                state.lfo_phase -= std::f32::consts::TAU;
            }
            let mod_ms =
                wow * 2.8 * state.lfo_phase.sin() + wow * 0.7 * (state.lfo_phase * 6.1).sin();
            let mod_samples = mod_ms * 0.001 * sr;
            let mut echo_l = 0.0f32;
            let mut echo_r = 0.0f32;
            for &mult in taps {
                let delay = (base_ms * mult * 0.001 * sr + mod_samples).max(1.0);
                echo_l += hw_delay_read(&state.buf_l, state.write, delay);
                echo_r += hw_delay_read(&state.buf_r, state.write, delay + 0.7);
            }
            if taps.len() > 1 {
                echo_l /= (taps.len() as f32).sqrt();
                echo_r /= (taps.len() as f32).sqrt();
            }
            echo_l = state.bass_l.process(echo_l);
            echo_l = state.treble_l.process(echo_l);
            echo_r = state.bass_r.process(echo_r);
            echo_r = state.treble_r.process(echo_r);
            let feedback = (echo_l + echo_r) * 0.5 * intensity * 0.92;
            let feedback = (feedback * (1.0 + age * 1.6)).tanh() / (1.0 + age * 0.55);
            state.age_lp = state.age_lp * (1.0 - age_coeff) + feedback * age_coeff;
            let written = mono * 0.8 + state.age_lp;
            let write = state.write;
            state.buf_l[write] = written;
            state.buf_r[write] = written * 0.985 + state.age_lp * 0.015;
            state.write = (write + 1) % state.buf_l.len();

            let rev_in = mono * 0.35 + (echo_l + echo_r) * 0.5 * 0.25;
            let mut rev_l = 0.0f32;
            let mut rev_r = 0.0f32;
            for (comb_index, comb) in state.combs_l.iter_mut().enumerate() {
                rev_l += comb.process(
                    rev_in,
                    comb_delays[comb_index],
                    comb_feedback,
                    0.25 + age * 0.35,
                );
            }
            for (comb_index, comb) in state.combs_r.iter_mut().enumerate() {
                rev_r += comb.process(
                    rev_in,
                    comb_delays[comb_index] + 29,
                    comb_feedback,
                    0.25 + age * 0.35,
                );
            }
            for (ap_index, ap) in state.ap_l.iter_mut().enumerate() {
                rev_l = ap.process(rev_l, ap_delays[ap_index]);
            }
            for (ap_index, ap) in state.ap_r.iter_mut().enumerate() {
                rev_r = ap.process(rev_r, ap_delays[ap_index] + 13);
            }
            rev_l *= 0.22;
            rev_r *= 0.22;
            let (out_l, out_r) = if reverb_only {
                (rev_l * reverb_volume * 1.4, rev_r * reverb_volume * 1.4)
            } else {
                (
                    dry_l + echo_l * echo_volume * 0.75 + rev_l * reverb_volume,
                    dry_r + echo_r * echo_volume * 0.75 + rev_r * reverb_volume,
                )
            };
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }

    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCVA WhirlCab 47 (rotary speaker) ----

#[derive(Debug)]
struct RotaryState {
    sample_rate: f32,
    phase_horn: f32,
    phase_drum: f32,
    speed_horn: f32,
    speed_drum: f32,
    buf_horn: Vec<f32>,
    buf_drum: Vec<f32>,
    write: usize,
    lowpass: Biquad,
    highpass: Biquad,
    meter_l: f32,
    meter_r: f32,
}

impl RotaryState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            phase_horn: 0.0,
            phase_drum: 0.0,
            speed_horn: 0.0,
            speed_drum: 0.0,
            buf_horn: Vec::new(),
            buf_drum: Vec::new(),
            write: 0,
            lowpass: Biquad::default(),
            highpass: Biquad::default(),
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }

    fn prepare(&mut self, sample_rate: f32) {
        let sr = sample_rate.max(8000.0);
        self.sample_rate = sr;
        let max_len = (0.03 * sr) as usize + 64;
        self.buf_horn = vec![0.0; max_len];
        self.buf_drum = vec![0.0; max_len];
        self.write = 0;
        self.phase_horn = 0.0;
        self.phase_drum = 0.0;
        self.speed_horn = 0.0;
        self.speed_drum = 0.0;
        self.lowpass = Biquad::default();
        self.highpass = Biquad::default();
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}

#[derive(Debug)]
struct RotaryPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<RotaryState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}

impl RotaryPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        let mut state = RotaryState::new();
        state.prepare(44_100.0);
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(state),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}

impl InsertPlugin for RotaryPlugin {
    stock_common!();

    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(7).round() < 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let speed_mode = self.params.get(0).round().clamp(0.0, 2.0) as usize;
        let (target_horn, target_drum) = match speed_mode {
            1 => (6.7, 5.8),
            2 => (0.0, 0.0),
            _ => (0.8, 0.65),
        };
        let ramp = self.params.get(1).clamp(0.2, 5.0);
        let coeff = time_coeff(ramp * 1000.0 * 0.35, sr);
        let balance = (self.params.get(2) / 100.0).clamp(-0.5, 0.5);
        let drive_db = self.params.get(3);
        let drive = 10.0f32.powf(drive_db / 20.0);
        let distance = (self.params.get(4) / 100.0).clamp(0.0, 1.0);
        let mix = (self.params.get(5) / 100.0).clamp(0.0, 1.0);
        let output = 10.0f32.powf(self.params.get(6) / 20.0);
        state.lowpass.set_coeffs(lowpass_coeffs(sr, 800.0, 0.707));
        state.highpass.set_coeffs(highpass_coeffs(sr, 800.0, 0.707));
        let horn_gain = (1.0 + balance).clamp(0.25, 1.75);
        let drum_gain = (1.0 - balance).clamp(0.25, 1.75);
        let depth_ms = 0.2 + distance * 1.2;
        let am_depth = 0.1 + distance * 0.3;
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            state.speed_horn += (target_horn - state.speed_horn) * (1.0 - coeff);
            state.speed_drum += (target_drum - state.speed_drum) * (1.0 - coeff);
            state.phase_horn += std::f32::consts::TAU * state.speed_horn / sr;
            state.phase_drum += std::f32::consts::TAU * state.speed_drum / sr;
            if state.phase_horn > std::f32::consts::TAU {
                state.phase_horn -= std::f32::consts::TAU;
            }
            if state.phase_drum > std::f32::consts::TAU {
                state.phase_drum -= std::f32::consts::TAU;
            }
            let mono = (dry_l + dry_r) * 0.5 * drive;
            let driven = (mono * 1.15).tanh() / 1.15;
            let low = state.lowpass.process(driven);
            let high = state.highpass.process(driven);
            let write = state.write;
            state.buf_horn[write] = high;
            state.buf_drum[write] = low;
            let mut wet_l = 0.0f32;
            let mut wet_r = 0.0f32;
            for (channel, offset) in [(0usize, 0.0f32), (1usize, 1.45f32)] {
                let horn_phase = state.phase_horn + offset;
                let drum_phase = state.phase_drum + offset * 0.9;
                let horn_delay = (4.0 + depth_ms * horn_phase.sin()) * 0.001 * sr;
                let drum_delay = (5.0 + depth_ms * 0.55 * drum_phase.sin()) * 0.001 * sr;
                let horn = hw_delay_read(&state.buf_horn, write, horn_delay.max(1.0))
                    * (1.0 + am_depth * (horn_phase + 0.8).sin());
                let drum = hw_delay_read(&state.buf_drum, write, drum_delay.max(1.0))
                    * (1.0 + am_depth * 0.6 * (drum_phase + 0.8).sin());
                let value = horn * horn_gain + drum * drum_gain;
                if channel == 0 {
                    wet_l = value;
                } else {
                    wet_r = value;
                }
            }
            state.write = (write + 1) % state.buf_horn.len();
            let out_l = (dry_l * (1.0 - mix) + wet_l * mix) * output;
            let out_r = (dry_r * (1.0 - mix) + wet_r * mix) * output;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }

    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCVA SteelPlate 14 (plate reverb) ----

const PLATE_COMB_BASE: [usize; 8] = [1031, 1139, 1237, 1327, 1429, 1511, 1601, 1699];
const PLATE_ALLPASS_BASE: [usize; 4] = [347, 277, 211, 157];
const PLATE_SPREAD: usize = 29;

#[derive(Debug)]
struct PlateState {
    sample_rate: f32,
    combs_l: Vec<CombLine>,
    combs_r: Vec<CombLine>,
    allpass_l: Vec<AllpassLine>,
    allpass_r: Vec<AllpassLine>,
    pre_l: Vec<f32>,
    pre_r: Vec<f32>,
    pre_write: usize,
    low_l: Biquad,
    low_r: Biquad,
    high_l: Biquad,
    high_r: Biquad,
    meter_l: f32,
    meter_r: f32,
}

impl PlateState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            combs_l: Vec::new(),
            combs_r: Vec::new(),
            allpass_l: Vec::new(),
            allpass_r: Vec::new(),
            pre_l: Vec::new(),
            pre_r: Vec::new(),
            pre_write: 0,
            low_l: Biquad::default(),
            low_r: Biquad::default(),
            high_l: Biquad::default(),
            high_r: Biquad::default(),
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }

    fn prepare(&mut self, sample_rate: f32) {
        let sr = sample_rate.max(8000.0);
        self.sample_rate = sr;
        let scale = sr / 44_100.0;
        let comb_max = ((1699.0 * scale * 1.2) as usize + 64).max(128);
        let ap_max = ((347.0 * scale * 1.2) as usize + 64).max(64);
        self.combs_l = (0..8).map(|_| CombLine::new(comb_max)).collect();
        self.combs_r = (0..8).map(|_| CombLine::new(comb_max)).collect();
        self.allpass_l = (0..4).map(|_| AllpassLine::new(ap_max)).collect();
        self.allpass_r = (0..4).map(|_| AllpassLine::new(ap_max)).collect();
        let pre_max = ((0.2 * sr) as usize + 8).max(8);
        self.pre_l = vec![0.0; pre_max];
        self.pre_r = vec![0.0; pre_max];
        self.pre_write = 0;
        self.low_l = Biquad::default();
        self.low_r = Biquad::default();
        self.high_l = Biquad::default();
        self.high_r = Biquad::default();
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}

#[derive(Debug)]
struct PlatePlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<PlateState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}

impl PlatePlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        let mut state = PlateState::new();
        state.prepare(44_100.0);
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(state),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}

impl InsertPlugin for PlatePlugin {
    stock_common!();

    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(8).round() < 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let decay = self.params.get(0).clamp(0.5, 8.0);
        let damping = (self.params.get(1) / 100.0).clamp(0.0, 1.0) * 0.8;
        let predelay_ms = self.params.get(2).clamp(0.0, 150.0);
        let low_cut = self.params.get(3).clamp(20.0, 500.0);
        let high_cut = self.params.get(4).clamp(2000.0, 12000.0);
        let width = (self.params.get(5) / 100.0).clamp(0.0, 1.0);
        let mix = (self.params.get(6) / 100.0).clamp(0.0, 1.0);
        let output = 10.0f32.powf(self.params.get(7) / 20.0);
        state.low_l.set_coeffs(highpass_coeffs(sr, low_cut, 0.707));
        state.low_r.set_coeffs(highpass_coeffs(sr, low_cut, 0.707));
        state.high_l.set_coeffs(lowpass_coeffs(sr, high_cut, 0.707));
        state.high_r.set_coeffs(lowpass_coeffs(sr, high_cut, 0.707));
        let scale = sr / 44_100.0;
        let comb_delays: [usize; 8] =
            std::array::from_fn(|i| ((PLATE_COMB_BASE[i] as f32 * scale) as usize).max(2));
        let ap_delays: [usize; 4] =
            std::array::from_fn(|i| ((PLATE_ALLPASS_BASE[i] as f32 * scale) as usize).max(2));
        let spread = (PLATE_SPREAD as f32 * scale) as usize;
        let feedbacks: [f32; 8] = std::array::from_fn(|i| {
            let delay = comb_delays[i] as f32;
            (-6.907_755 * delay / (decay * sr)).exp().clamp(0.0, 0.985)
        });
        let pre_delay =
            ((predelay_ms * 0.001 * sr) as usize).min(state.pre_l.len().saturating_sub(1));
        let pre_len = state.pre_l.len();
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            let filtered_l = state.low_l.process(dry_l);
            let filtered_l = state.high_l.process(filtered_l);
            let filtered_r = state.low_r.process(dry_r);
            let filtered_r = state.high_r.process(filtered_r);
            let (in_l, in_r) = if pre_delay > 0 {
                let read = (state.pre_write + pre_len - pre_delay) % pre_len;
                let delayed_l = state.pre_l[read];
                let delayed_r = state.pre_r[read];
                let write = state.pre_write;
                state.pre_l[write] = filtered_l;
                state.pre_r[write] = filtered_r;
                state.pre_write = (write + 1) % pre_len;
                (delayed_l, delayed_r)
            } else {
                (filtered_l, filtered_r)
            };
            let mono = (in_l + in_r) * 0.5 * 0.17;
            let mut wet_l = 0.0f32;
            let mut wet_r = 0.0f32;
            for (i, comb) in state.combs_l.iter_mut().enumerate() {
                wet_l += comb.process(mono, comb_delays[i], feedbacks[i], damping);
            }
            for (i, comb) in state.combs_r.iter_mut().enumerate() {
                wet_r += comb.process(mono, comb_delays[i] + spread, feedbacks[i], damping);
            }
            for (i, ap) in state.allpass_l.iter_mut().enumerate() {
                wet_l = ap.process(wet_l, ap_delays[i]);
            }
            for (i, ap) in state.allpass_r.iter_mut().enumerate() {
                wet_r = ap.process(wet_r, ap_delays[i] + spread / 2);
            }
            let mid = (wet_l + wet_r) * 0.5;
            let side = (wet_l - wet_r) * 0.5 * width;
            wet_l = mid + side;
            wet_r = mid - side;
            let out_l = (dry_l * (1.0 - mix) + wet_l * mix * 0.9) * output;
            let out_r = (dry_r * (1.0 - mix) + wet_r * mix * 0.9) * output;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }

    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCVA VariGlow 67 (vari-mu tube compressor) ----

#[derive(Debug)]
struct VariMuState {
    sample_rate: f32,
    env_l: f32,
    env_r: f32,
    hpf_l: Biquad,
    hpf_r: Biquad,
    meter_l: f32,
    meter_r: f32,
}

impl VariMuState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            env_l: 0.0,
            env_r: 0.0,
            hpf_l: Biquad::default(),
            hpf_r: Biquad::default(),
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }

    fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate.max(8000.0);
        self.env_l = 0.0;
        self.env_r = 0.0;
        self.hpf_l = Biquad::default();
        self.hpf_r = Biquad::default();
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}

#[derive(Debug)]
struct VariMuPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<VariMuState>,
    meter: AtomicU32,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}

impl VariMuPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(VariMuState::new()),
            meter: AtomicU32::new(0.0f32.to_bits()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}

impl InsertPlugin for VariMuPlugin {
    stock_common!();

    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(8).round() < 0.5 {
            state.env_l = 0.0;
            state.env_r = 0.0;
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let threshold = self.params.get(0).clamp(-40.0, 0.0);
        let tc = self.params.get(1).round().clamp(0.0, 5.0) as usize;
        let attack_ms = [0.2f32, 0.5, 1.0, 2.0, 5.0, 10.0][tc];
        let release_ms = [50.0f32, 100.0, 200.0, 400.0, 800.0, 1500.0][tc];
        let attack = time_coeff(attack_ms, sr);
        let release = time_coeff(release_ms, sr);
        let linked = self.params.get(2).round() >= 0.5;
        let balance = (self.params.get(3) / 100.0).clamp(-1.0, 1.0);
        let drive = 10.0f32.powf(self.params.get(4) / 20.0);
        let hpf = highpass_coeffs(sr, self.params.get(5).clamp(20.0, 300.0), 0.707);
        state.hpf_l.set_coeffs(hpf);
        state.hpf_r.set_coeffs(hpf);
        let mix = (self.params.get(6) / 100.0).clamp(0.0, 1.0);
        let output = 10.0f32.powf(self.params.get(7) / 20.0);
        let left_trim = if balance < 0.0 { 1.0 + balance } else { 1.0 };
        let right_trim = if balance > 0.0 { 1.0 - balance } else { 1.0 };
        let ratio = 4.0f32;
        let frames = left.len().min(right.len());
        let mut reduction = 0.0f32;
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            let driven_l = (dry_l * drive * 1.05).tanh() / 1.05;
            let driven_r = (dry_r * drive * 1.05).tanh() / 1.05;
            let det_l = state.hpf_l.process(driven_l).abs().max(1e-9);
            let det_r = state.hpf_r.process(driven_r).abs().max(1e-9);
            if linked {
                let det = det_l.max(det_r);
                let over = 20.0 * det.log10() - threshold;
                let target = if over > 0.0 {
                    -over * (1.0 - 1.0 / ratio)
                } else {
                    0.0
                };
                let coeff = if target < state.env_l {
                    attack
                } else {
                    release
                };
                state.env_l = target + coeff * (state.env_l - target);
                state.env_r = state.env_l;
            } else {
                let over_l = 20.0 * det_l.log10() - threshold;
                let target_l = if over_l > 0.0 {
                    -over_l * (1.0 - 1.0 / ratio)
                } else {
                    0.0
                };
                let coeff_l = if target_l < state.env_l {
                    attack
                } else {
                    release
                };
                state.env_l = target_l + coeff_l * (state.env_l - target_l);
                let over_r = 20.0 * det_r.log10() - threshold;
                let target_r = if over_r > 0.0 {
                    -over_r * (1.0 - 1.0 / ratio)
                } else {
                    0.0
                };
                let coeff_r = if target_r < state.env_r {
                    attack
                } else {
                    release
                };
                state.env_r = target_r + coeff_r * (state.env_r - target_r);
            }
            reduction = reduction.max((-state.env_l).max(-state.env_r).max(0.0) / 60.0);
            let gain_l = 10.0f32.powf(state.env_l / 20.0) * output * left_trim;
            let gain_r = 10.0f32.powf(state.env_r / 20.0) * output * right_trim;
            let out_l = dry_l * (1.0 - mix) + driven_l * gain_l * mix;
            let out_r = dry_r * (1.0 - mix) + driven_r * gain_r * mix;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        let previous = f32::from_bits(self.meter.load(Ordering::Relaxed));
        self.meter
            .store(reduction.max(previous * 0.92).to_bits(), Ordering::Relaxed);
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }

    fn meter(&self) -> f32 {
        f32::from_bits(self.meter.load(Ordering::Relaxed))
    }

    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCVA Tone EQ-1 (passive tube program EQ) ----

#[derive(Debug)]
struct TubeEqState {
    sample_rate: f32,
    low_boost_l: Biquad,
    low_boost_r: Biquad,
    low_atten_l: Biquad,
    low_atten_r: Biquad,
    high_boost_l: Biquad,
    high_boost_r: Biquad,
    high_atten_l: Biquad,
    high_atten_r: Biquad,
    meter_l: f32,
    meter_r: f32,
}

impl TubeEqState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            low_boost_l: Biquad::default(),
            low_boost_r: Biquad::default(),
            low_atten_l: Biquad::default(),
            low_atten_r: Biquad::default(),
            high_boost_l: Biquad::default(),
            high_boost_r: Biquad::default(),
            high_atten_l: Biquad::default(),
            high_atten_r: Biquad::default(),
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }

    fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate.max(8000.0);
        for filter in [
            &mut self.low_boost_l,
            &mut self.low_boost_r,
            &mut self.low_atten_l,
            &mut self.low_atten_r,
            &mut self.high_boost_l,
            &mut self.high_boost_r,
            &mut self.high_atten_l,
            &mut self.high_atten_r,
        ] {
            *filter = Biquad::default();
        }
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}

#[derive(Debug)]
struct TubeEqPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<TubeEqState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}

impl TubeEqPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(TubeEqState::new()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}

impl InsertPlugin for TubeEqPlugin {
    stock_common!();

    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(9).round() < 0.5 || self.params.get(8).round() < 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let low_boost = self.params.get(0).clamp(0.0, 10.0) * 1.4;
        let low_freq =
            [20.0f32, 30.0, 60.0, 100.0][self.params.get(2).round().clamp(0.0, 3.0) as usize];
        let high_boost = self.params.get(3).clamp(0.0, 10.0) * 1.4;
        let high_freq = [3000.0f32, 4000.0, 5000.0, 8000.0, 10000.0, 12000.0, 16000.0]
            [self.params.get(5).round().clamp(0.0, 6.0) as usize];
        let bandwidth = self.params.get(6).clamp(0.0, 10.0);
        let q = 0.6 + (10.0 - bandwidth) * 0.16;
        let atten_range = [5.0f32, 10.0, 20.0][self.params.get(7).round().clamp(0.0, 2.0) as usize];
        let low_atten = self.params.get(1).clamp(0.0, 10.0) * atten_range / 10.0;
        let high_atten = self.params.get(4).clamp(0.0, 10.0) * atten_range / 10.0;
        let lb = low_shelf_coeffs(sr, low_freq, low_boost);
        let la = low_shelf_coeffs(sr, low_freq, -low_atten);
        let hb = peaking_coeffs(sr, high_freq, high_boost, q);
        let ha = peaking_coeffs(sr, high_freq, -high_atten, q);
        state.low_boost_l.set_coeffs(lb);
        state.low_boost_r.set_coeffs(lb);
        state.low_atten_l.set_coeffs(la);
        state.low_atten_r.set_coeffs(la);
        state.high_boost_l.set_coeffs(hb);
        state.high_boost_r.set_coeffs(hb);
        state.high_atten_l.set_coeffs(ha);
        state.high_atten_r.set_coeffs(ha);
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let mut l = state.low_boost_l.process(left[index]);
            l = state.low_atten_l.process(l);
            l = state.high_boost_l.process(l);
            l = state.high_atten_l.process(l);
            let mut r = state.low_boost_r.process(right[index]);
            r = state.low_atten_r.process(r);
            r = state.high_boost_r.process(r);
            r = state.high_atten_r.process(r);
            let out_l = (l * 0.72).tanh() / 0.72;
            let out_r = (r * 0.72).tanh() / 0.72;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }

    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCVA Wide D (Dimension D style stereo chorus/widener) ----

#[derive(Debug)]
struct DimensionState {
    sample_rate: f32,
    buf_l: Vec<f32>,
    buf_r: Vec<f32>,
    write: usize,
    phase_l: f32,
    phase_r: f32,
    meter_l: f32,
    meter_r: f32,
}

impl DimensionState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            buf_l: Vec::new(),
            buf_r: Vec::new(),
            write: 0,
            phase_l: 0.0,
            phase_r: 0.0,
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }

    fn prepare(&mut self, sample_rate: f32) {
        let sr = sample_rate.max(8000.0);
        self.sample_rate = sr;
        let max_len = (0.06 * sr) as usize + 64;
        self.buf_l = vec![0.0; max_len];
        self.buf_r = vec![0.0; max_len];
        self.write = 0;
        self.phase_l = 0.0;
        self.phase_r = 0.0;
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}

#[derive(Debug)]
struct DimensionPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DimensionState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}

impl DimensionPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        let mut state = DimensionState::new();
        state.prepare(44_100.0);
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(state),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}

impl InsertPlugin for DimensionPlugin {
    stock_common!();

    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        let mode = self.params.get(0).round().clamp(0.0, 4.0) as usize;
        let bypass = self.params.get(1).round() >= 0.5;
        let power = self.params.get(2).round() >= 0.5;
        let frames = left.len().min(right.len());
        if !power {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        if bypass || mode == 0 {
            for index in 0..frames {
                state.meter_l = (state.meter_l * 0.9995).max(left[index].abs());
                state.meter_r = (state.meter_r * 0.9995).max(right[index].abs());
            }
            self.meter_l
                .store(state.meter_l.to_bits(), Ordering::Relaxed);
            self.meter_r
                .store(state.meter_r.to_bits(), Ordering::Relaxed);
            return;
        }
        let delay_ms = [0.0f32, 4.0, 6.5, 9.0, 12.5][mode];
        let depth_ms = [0.0f32, 0.5, 0.9, 1.4, 2.0][mode];
        let rate = [0.0f32, 0.35, 0.5, 0.7, 0.9][mode];
        let wet = [0.0f32, 0.32, 0.42, 0.52, 0.62][mode];
        let cross = [0.0f32, 0.35, 0.5, 0.65, 0.8][mode];
        let phase_step = std::f32::consts::TAU * rate / sr;
        let base_samples = delay_ms * 0.001 * sr;
        let depth_samples = depth_ms * 0.001 * sr;
        let norm = 1.0 / (1.0 + cross * 0.4);
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            state.phase_l += phase_step;
            state.phase_r += phase_step;
            if state.phase_l > std::f32::consts::TAU {
                state.phase_l -= std::f32::consts::TAU;
            }
            if state.phase_r > std::f32::consts::TAU {
                state.phase_r -= std::f32::consts::TAU;
            }
            let delay_l = base_samples + depth_samples * state.phase_l.sin();
            let delay_r =
                base_samples + depth_samples * (state.phase_r + std::f32::consts::FRAC_PI_2).sin();
            let delayed_l = hw_delay_read(&state.buf_l, state.write, delay_l.max(1.0));
            let delayed_r = hw_delay_read(&state.buf_r, state.write, delay_r.max(1.0));
            let write = state.write;
            state.buf_l[write] = dry_l;
            state.buf_r[write] = dry_r;
            state.write = (write + 1) % state.buf_l.len();
            let wet_l = (delayed_l + cross * delayed_r * 0.4) * norm;
            let wet_r = (delayed_r - cross * delayed_l * 0.4) * norm;
            let out_l = dry_l + wet_l * wet;
            let out_r = dry_r + wet_r * wet;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }

    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---------------------------------------------------------------------------
// Vintage Pack 3 processors
// ---------------------------------------------------------------------------

// ---- DCVA Master EQ-M (mastering EQ) ----

#[derive(Debug)]
struct MasterEqState {
    sample_rate: f32,
    low_l: Biquad,
    low_r: Biquad,
    mid_l: Biquad,
    mid_r: Biquad,
    high_l: Biquad,
    high_r: Biquad,
    meter_l: f32,
    meter_r: f32,
}

impl MasterEqState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            low_l: Biquad::default(),
            low_r: Biquad::default(),
            mid_l: Biquad::default(),
            mid_r: Biquad::default(),
            high_l: Biquad::default(),
            high_r: Biquad::default(),
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        for f in [
            &mut self.low_l,
            &mut self.low_r,
            &mut self.mid_l,
            &mut self.mid_r,
            &mut self.high_l,
            &mut self.high_r,
        ] {
            *f = Biquad::default();
        }
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}

#[derive(Debug)]
struct MasterEqPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<MasterEqState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}

impl MasterEqPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(MasterEqState::new()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}

impl InsertPlugin for MasterEqPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(9).round() < 0.5 || self.params.get(8).round() < 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let low_db = self.params.get(0).clamp(-12.0, 12.0);
        let low_f =
            [40.0f32, 70.0, 100.0, 150.0][self.params.get(1).round().clamp(0.0, 3.0) as usize];
        let mid_db = self.params.get(2).clamp(-12.0, 12.0);
        let mid_f = [250.0f32, 500.0, 1000.0, 2000.0, 4000.0]
            [self.params.get(3).round().clamp(0.0, 4.0) as usize];
        let mid_q = self.params.get(4).clamp(0.3, 2.5);
        let high_db = self.params.get(5).clamp(-12.0, 12.0);
        let high_f = [6000.0f32, 8000.0, 10000.0, 12000.0, 16000.0]
            [self.params.get(6).round().clamp(0.0, 4.0) as usize];
        let output = 10.0f32.powf(self.params.get(7) / 20.0);
        let lc = low_shelf_coeffs(sr, low_f, low_db);
        let mc = peaking_coeffs(sr, mid_f, mid_db, mid_q);
        let hc = high_shelf_coeffs(sr, high_f, high_db);
        state.low_l.set_coeffs(lc);
        state.low_r.set_coeffs(lc);
        state.mid_l.set_coeffs(mc);
        state.mid_r.set_coeffs(mc);
        state.high_l.set_coeffs(hc);
        state.high_r.set_coeffs(hc);
        let frames = left.len().min(right.len());
        for i in 0..frames {
            let mut l = state.low_l.process(left[i]);
            l = state.mid_l.process(l);
            l = state.high_l.process(l);
            let mut r = state.low_r.process(right[i]);
            r = state.mid_r.process(r);
            r = state.high_r.process(r);
            let out_l = ((l * 0.8).tanh() / 0.8) * output;
            let out_r = ((r * 0.8).tanh() / 0.8) * output;
            left[i] = out_l;
            right[i] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCVA Reverb 24 (digital reverb) ----

#[derive(Debug)]
struct DigitalReverbState {
    sample_rate: f32,
    combs_l: Vec<CombLine>,
    combs_r: Vec<CombLine>,
    ap_l: Vec<AllpassLine>,
    ap_r: Vec<AllpassLine>,
    pre_l: Vec<f32>,
    pre_r: Vec<f32>,
    pre_write: usize,
    low_l: Biquad,
    low_r: Biquad,
    high_l: Biquad,
    high_r: Biquad,
    meter_l: f32,
    meter_r: f32,
}

impl DigitalReverbState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            combs_l: Vec::new(),
            combs_r: Vec::new(),
            ap_l: Vec::new(),
            ap_r: Vec::new(),
            pre_l: Vec::new(),
            pre_r: Vec::new(),
            pre_write: 0,
            low_l: Biquad::default(),
            low_r: Biquad::default(),
            high_l: Biquad::default(),
            high_r: Biquad::default(),
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        let sr = sr.max(8000.0);
        self.sample_rate = sr;
        let scale = sr / 44_100.0;
        let comb_max = ((1699.0 * scale * 1.2) as usize + 64).max(128);
        let ap_max = ((347.0 * scale * 1.2) as usize + 64).max(64);
        self.combs_l = (0..8).map(|_| CombLine::new(comb_max)).collect();
        self.combs_r = (0..8).map(|_| CombLine::new(comb_max)).collect();
        self.ap_l = (0..4).map(|_| AllpassLine::new(ap_max)).collect();
        self.ap_r = (0..4).map(|_| AllpassLine::new(ap_max)).collect();
        let pre_max = ((0.2 * sr) as usize + 8).max(8);
        self.pre_l = vec![0.0; pre_max];
        self.pre_r = vec![0.0; pre_max];
        self.pre_write = 0;
        self.low_l = Biquad::default();
        self.low_r = Biquad::default();
        self.high_l = Biquad::default();
        self.high_r = Biquad::default();
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}

#[derive(Debug)]
struct DigitalReverbPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DigitalReverbState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}

impl DigitalReverbPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        let mut state = DigitalReverbState::new();
        state.prepare(44_100.0);
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(state),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}

impl InsertPlugin for DigitalReverbPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(12).round() < 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let program = self.params.get(0).round().clamp(0.0, 7.0) as usize;
        let (decay_scale, base_damp, bright) = match program {
            0 => (0.7, 0.45, 0.0),
            1 => (0.8, 0.35, 0.1),
            2 => (1.2, 0.5, -0.05),
            3 => (0.6, 0.4, 0.0),
            4 => (0.45, 0.25, 0.2),
            5 => (1.35, 0.55, -0.1),
            6 => (0.5, 0.5, 0.0),
            _ => (0.75, 0.2, 0.3),
        };
        let optimization = self.params.get(11).round() >= 0.5;
        let decay = self.params.get(1).clamp(0.3, 8.0)
            * decay_scale
            * if optimization { 1.15 } else { 1.0 };
        let predelay_ms = self.params.get(2).clamp(0.0, 150.0);
        let bass = (self.params.get(3) - 50.0) / 50.0 * 6.0;
        let mid = (self.params.get(4) - 50.0) / 50.0 * 6.0;
        let crossover = self.params.get(5).clamp(200.0, 3200.0);
        let treble_decay = self.params.get(6).clamp(0.0, 100.0) / 100.0;
        let depth = self.params.get(7).clamp(0.0, 100.0) / 100.0;
        let mix = self.params.get(8).clamp(0.0, 100.0) / 100.0;
        let diffusion = self.params.get(9).round() >= 0.5;
        let enhancement = self.params.get(10).round() >= 0.5;
        let input_trim = 10.0f32.powf(self.params.get(13).clamp(-12.0, 12.0) / 20.0);
        let output_trim = 10.0f32.powf(self.params.get(14).clamp(-12.0, 12.0) / 20.0);
        let damping = (base_damp + (1.0 - treble_decay) * 0.45
            - if optimization { 0.08 } else { 0.0 })
        .clamp(0.05, 0.92);
        let low_gain = bass + bright * 2.0;
        let high_gain = mid + if enhancement { 3.0 } else { 0.0 } + bright * 4.0;
        state
            .low_l
            .set_coeffs(low_shelf_coeffs(sr, crossover * 0.5, low_gain));
        state
            .low_r
            .set_coeffs(low_shelf_coeffs(sr, crossover * 0.5, low_gain));
        state
            .high_l
            .set_coeffs(high_shelf_coeffs(sr, crossover, high_gain));
        state
            .high_r
            .set_coeffs(high_shelf_coeffs(sr, crossover, high_gain));
        let scale = sr / 44_100.0;
        let comb_delays: [usize; 8] =
            std::array::from_fn(|i| ((PLATE_COMB_BASE[i] as f32 * scale) as usize).max(2));
        let ap_delays: [usize; 4] =
            std::array::from_fn(|i| ((PLATE_ALLPASS_BASE[i] as f32 * scale) as usize).max(2));
        let spread = ((PLATE_SPREAD as f32 * scale) as usize).max(1);
        let feedbacks: [f32; 8] = std::array::from_fn(|i| {
            let delay = comb_delays[i] as f32;
            (-6.907_755 * delay / (decay * sr)).exp().clamp(0.0, 0.985)
        });
        let pre_delay =
            ((predelay_ms * 0.001 * sr) as usize).min(state.pre_l.len().saturating_sub(1));
        let pre_len = state.pre_l.len();
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let dry_l = left[index] * input_trim;
            let dry_r = right[index] * input_trim;
            let in_l = state.low_l.process(dry_l);
            let in_l = state.high_l.process(in_l);
            let in_r = state.low_r.process(dry_r);
            let in_r = state.high_r.process(in_r);
            let (filt_l, filt_r) = if pre_delay > 0 {
                let read = (state.pre_write + pre_len - pre_delay) % pre_len;
                let dl = state.pre_l[read];
                let dr = state.pre_r[read];
                let w = state.pre_write;
                state.pre_l[w] = in_l;
                state.pre_r[w] = in_r;
                state.pre_write = (w + 1) % pre_len;
                (dl, dr)
            } else {
                (in_l, in_r)
            };
            let mono = (filt_l + filt_r) * 0.5 * 0.17;
            let mut wet_l = 0.0f32;
            let mut wet_r = 0.0f32;
            for (i, comb) in state.combs_l.iter_mut().enumerate() {
                wet_l += comb.process(mono, comb_delays[i], feedbacks[i], damping);
            }
            for (i, comb) in state.combs_r.iter_mut().enumerate() {
                let extra = ((1.0 - depth) * 12.0) as usize;
                wet_r += comb.process(mono, comb_delays[i] + spread + extra, feedbacks[i], damping);
            }
            if diffusion {
                for (i, ap) in state.ap_l.iter_mut().enumerate() {
                    wet_l = ap.process(wet_l, ap_delays[i]);
                }
                for (i, ap) in state.ap_r.iter_mut().enumerate() {
                    wet_r = ap.process(wet_r, ap_delays[i] + spread / 2);
                }
            }
            let mid_w = (wet_l + wet_r) * 0.5;
            let side_w = (wet_l - wet_r) * 0.5 * (0.5 + depth * 0.5);
            wet_l = mid_w + side_w;
            wet_r = mid_w - side_w;
            let out_l = (dry_l * (1.0 - mix) + wet_l * mix * 0.9) * output_trim;
            let out_r = (dry_r * (1.0 - mix) + wet_r * mix * 0.9) * output_trim;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCVA Harmo 91 (pitch shifter / harmonizer) ----

#[derive(Debug)]
struct HarmonizerState {
    sample_rate: f32,
    shift_buf: Vec<f32>,
    shift_write: usize,
    shift_pos: f32,
    delay_l: Vec<f32>,
    delay_r: Vec<f32>,
    delay_write: usize,
    fb_lp_l: f32,
    fb_lp_r: f32,
    meter_l: f32,
    meter_r: f32,
}

impl HarmonizerState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            shift_buf: Vec::new(),
            shift_write: 0,
            shift_pos: 0.0,
            delay_l: Vec::new(),
            delay_r: Vec::new(),
            delay_write: 0,
            fb_lp_l: 0.0,
            fb_lp_r: 0.0,
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        let sr = sr.max(8000.0);
        self.sample_rate = sr;
        let shift_len = ((0.06 * sr) as usize).max(256);
        self.shift_buf = vec![0.0; shift_len];
        self.shift_write = 0;
        self.shift_pos = 0.0;
        let delay_len = ((0.65 * sr) as usize).max(512);
        self.delay_l = vec![0.0; delay_len];
        self.delay_r = vec![0.0; delay_len];
        self.delay_write = 0;
        self.fb_lp_l = 0.0;
        self.fb_lp_r = 0.0;
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}

#[derive(Debug)]
struct HarmonizerPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<HarmonizerState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}

impl HarmonizerPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        let mut state = HarmonizerState::new();
        state.prepare(44_100.0);
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(state),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}

impl InsertPlugin for HarmonizerPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(8).round() < 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let semitones = self.params.get(0).clamp(-12.0, 12.0);
        let ratio = 2.0f32.powf(semitones / 12.0);
        let extra_ms =
            [7.5f32, 15.0, 30.0, 60.0][self.params.get(7).round().clamp(0.0, 3.0) as usize];
        let delay_ms = (self.params.get(1).clamp(0.0, 500.0) + extra_ms).min(640.0);
        let feedback = self.params.get(2).clamp(0.0, 90.0) / 100.0;
        let anti = self.params.get(3).clamp(0.0, 100.0) / 100.0;
        let input_gain = self.params.get(4).clamp(0.0, 100.0) / 50.0;
        let mix = self.params.get(5).clamp(0.0, 100.0) / 100.0;
        let delay_only = self.params.get(6).round() >= 0.5;
        let lp_coeff =
            1.0 - (-std::f32::consts::TAU * (8000.0 * (1.0 - anti * 0.85)).max(200.0) / sr).exp();
        let delay_samples = (delay_ms * 0.001 * sr).max(1.0);
        let shift_len = state.shift_buf.len();
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            let mono = (dry_l + dry_r) * 0.5 * input_gain;
            let write = state.shift_write;
            state.shift_buf[write] = mono;
            state.shift_write = (write + 1) % shift_len;
            let shifted = if delay_only {
                mono
            } else {
                let pos_a = state.shift_pos.rem_euclid(shift_len as f32);
                let pos_b = (pos_a + shift_len as f32 * 0.5).rem_euclid(shift_len as f32);
                let gain_a = 0.5 - 0.5 * (std::f32::consts::TAU * pos_a / shift_len as f32).cos();
                let gain_b = 1.0 - gain_a;
                let read = |pos: f32| -> f32 {
                    let i0 = pos.floor() as usize % shift_len;
                    let i1 = (i0 + 1) % shift_len;
                    let frac = pos - pos.floor();
                    state.shift_buf[i0] * (1.0 - frac) + state.shift_buf[i1] * frac
                };
                read(pos_a) * gain_a + read(pos_b) * gain_b
            };
            state.shift_pos += ratio;
            if state.shift_pos >= shift_len as f32 {
                state.shift_pos -= shift_len as f32;
            }
            let d_write = state.delay_write;
            let delayed_l = hw_delay_read(&state.delay_l, d_write, delay_samples);
            let delayed_r = hw_delay_read(&state.delay_r, d_write, delay_samples + 1.0);
            state.fb_lp_l += (delayed_l - state.fb_lp_l) * lp_coeff;
            state.fb_lp_r += (delayed_r - state.fb_lp_r) * lp_coeff;
            state.delay_l[d_write] = shifted + state.fb_lp_l * feedback;
            state.delay_r[d_write] = shifted + state.fb_lp_r * feedback;
            state.delay_write = (d_write + 1) % state.delay_l.len();
            let out_l = dry_l * (1.0 - mix) + delayed_l * mix;
            let out_r = dry_r * (1.0 - mix) + delayed_r * mix;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCVA Delay 290 (dynamic digital delay) ----

#[derive(Debug)]
struct DigitalDelayState {
    sample_rate: f32,
    buf_l: Vec<f32>,
    buf_r: Vec<f32>,
    write: usize,
    lfo_phase: f32,
    high_l: Biquad,
    high_r: Biquad,
    low_l: Biquad,
    low_r: Biquad,
    meter_l: f32,
    meter_r: f32,
}

impl DigitalDelayState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            buf_l: Vec::new(),
            buf_r: Vec::new(),
            write: 0,
            lfo_phase: 0.0,
            high_l: Biquad::default(),
            high_r: Biquad::default(),
            low_l: Biquad::default(),
            low_r: Biquad::default(),
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        let sr = sr.max(8000.0);
        self.sample_rate = sr;
        let max_len = ((2.2 * sr) as usize).max(1024);
        self.buf_l = vec![0.0; max_len];
        self.buf_r = vec![0.0; max_len];
        self.write = 0;
        self.lfo_phase = 0.0;
        self.high_l = Biquad::default();
        self.high_r = Biquad::default();
        self.low_l = Biquad::default();
        self.low_r = Biquad::default();
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}

#[derive(Debug)]
struct DigitalDelayPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DigitalDelayState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}

impl DigitalDelayPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        let mut state = DigitalDelayState::new();
        state.prepare(44_100.0);
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(state),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}

impl InsertPlugin for DigitalDelayPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(7).round() < 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let delay_ms = self.params.get(0).clamp(10.0, 2000.0);
        let feedback = self.params.get(1).clamp(0.0, 95.0) / 100.0;
        let modulation = self.params.get(2).clamp(0.0, 100.0) / 100.0;
        let mode = self.params.get(3).round().clamp(0.0, 2.0) as usize;
        let high_cut = self.params.get(4).clamp(1000.0, 12000.0);
        let low_cut = self.params.get(5).clamp(20.0, 500.0);
        let mix = self.params.get(6).clamp(0.0, 100.0) / 100.0;
        let hc = lowpass_coeffs(sr, high_cut, 0.707);
        let lc = highpass_coeffs(sr, low_cut, 0.707);
        state.high_l.set_coeffs(hc);
        state.high_r.set_coeffs(hc);
        state.low_l.set_coeffs(lc);
        state.low_r.set_coeffs(lc);
        let lfo_step = std::f32::consts::TAU * 0.45 / sr;
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            state.lfo_phase += lfo_step;
            if state.lfo_phase > std::f32::consts::TAU {
                state.lfo_phase -= std::f32::consts::TAU;
            }
            let mod_samples = modulation * 2.5 * state.lfo_phase.sin() * 0.001 * sr;
            let delay_l = (delay_ms * 0.001 * sr + mod_samples).max(1.0);
            let delay_r = (delay_ms * 0.001 * sr
                + mod_samples * 0.7
                + if mode == 2 { 0.007 * sr } else { 0.0 })
            .max(1.0);
            let mut wet_l = hw_delay_read(&state.buf_l, state.write, delay_l);
            let mut wet_r = hw_delay_read(&state.buf_r, state.write, delay_r);
            wet_l = state.low_l.process(wet_l);
            wet_l = state.high_l.process(wet_l);
            wet_r = state.low_r.process(wet_r);
            wet_r = state.high_r.process(wet_r);
            let write = state.write;
            match mode {
                1 => {
                    state.buf_l[write] = dry_l + wet_r * feedback;
                    state.buf_r[write] = dry_r + wet_l * feedback;
                }
                _ => {
                    state.buf_l[write] = dry_l + wet_l * feedback;
                    state.buf_r[write] = dry_r + wet_r * feedback;
                }
            }
            state.write = (write + 1) % state.buf_l.len();
            let out_l = dry_l * (1.0 - mix) + wet_l * mix;
            let out_r = dry_r * (1.0 - mix) + wet_r * mix;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCVA Desk 73 (console preamp + EQ) ----

#[derive(Debug)]
struct ConsolePreState {
    sample_rate: f32,
    hpf_l: Biquad,
    hpf_r: Biquad,
    high_l: Biquad,
    high_r: Biquad,
    mid_l: Biquad,
    mid_r: Biquad,
    low_l: Biquad,
    low_r: Biquad,
    meter_l: f32,
    meter_r: f32,
}

impl ConsolePreState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            hpf_l: Biquad::default(),
            hpf_r: Biquad::default(),
            high_l: Biquad::default(),
            high_r: Biquad::default(),
            mid_l: Biquad::default(),
            mid_r: Biquad::default(),
            low_l: Biquad::default(),
            low_r: Biquad::default(),
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        for f in [
            &mut self.hpf_l,
            &mut self.hpf_r,
            &mut self.high_l,
            &mut self.high_r,
            &mut self.mid_l,
            &mut self.mid_r,
            &mut self.low_l,
            &mut self.low_r,
        ] {
            *f = Biquad::default();
        }
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}

#[derive(Debug)]
struct ConsolePrePlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<ConsolePreState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}

impl ConsolePrePlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(ConsolePreState::new()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}

impl InsertPlugin for ConsolePrePlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(10).round() < 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let input = 10.0f32.powf(self.params.get(0) / 20.0);
        let high_gain = self.params.get(1).clamp(-12.0, 12.0);
        let mid_gain = self.params.get(2).clamp(-12.0, 12.0);
        let mid_f = [360.0f32, 700.0, 1600.0, 3200.0, 4800.0, 7200.0]
            [self.params.get(3).round().clamp(0.0, 5.0) as usize];
        let low_gain = self.params.get(4).clamp(-12.0, 12.0);
        let low_f =
            [35.0f32, 60.0, 110.0, 220.0][self.params.get(5).round().clamp(0.0, 3.0) as usize];
        let hpf_idx = self.params.get(6).round().clamp(0.0, 3.0) as usize;
        let output = 10.0f32.powf(self.params.get(7) / 20.0);
        let eq_in = self.params.get(8).round() >= 0.5;
        let phase = if self.params.get(9).round() >= 0.5 {
            -1.0
        } else {
            1.0
        };
        let hpf = if hpf_idx == 0 {
            Coeffs {
                b0: 1.0,
                b1: 0.0,
                b2: 0.0,
                a1: 0.0,
                a2: 0.0,
            }
        } else {
            let f = [80.0f32, 160.0, 300.0][hpf_idx - 1];
            highpass_coeffs(sr, f, 0.707)
        };
        state.hpf_l.set_coeffs(hpf);
        state.hpf_r.set_coeffs(hpf);
        let hc = high_shelf_coeffs(sr, 12000.0, high_gain);
        let mc = peaking_coeffs(sr, mid_f, mid_gain, 1.0);
        let lc = low_shelf_coeffs(sr, low_f, low_gain);
        state.high_l.set_coeffs(hc);
        state.high_r.set_coeffs(hc);
        state.mid_l.set_coeffs(mc);
        state.mid_r.set_coeffs(mc);
        state.low_l.set_coeffs(lc);
        state.low_r.set_coeffs(lc);
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            let mut l = (dry_l * input * 0.8).tanh() / 0.8;
            let mut r = (dry_r * input * 0.8).tanh() / 0.8;
            l = state.hpf_l.process(l);
            r = state.hpf_r.process(r);
            if eq_in {
                l = state.high_l.process(l);
                l = state.mid_l.process(l);
                l = state.low_l.process(l);
                r = state.high_r.process(r);
                r = state.mid_r.process(r);
                r = state.low_r.process(r);
            }
            let out_l = l * output * phase;
            let out_r = r * output * phase;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCVA Squash 160 (VCA compressor) ----

#[derive(Debug)]
struct VcaCompState {
    sample_rate: f32,
    env_db: f32,
    meter_l: f32,
    meter_r: f32,
}

impl VcaCompState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            env_db: 0.0,
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        self.env_db = 0.0;
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}

#[derive(Debug)]
struct VcaCompPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<VcaCompState>,
    meter: AtomicU32,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}

impl VcaCompPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(VcaCompState::new()),
            meter: AtomicU32::new(0.0f32.to_bits()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}

impl InsertPlugin for VcaCompPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(4).round() < 0.5 {
            state.env_db = 0.0;
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let threshold = self.params.get(0).clamp(-40.0, 0.0);
        let ratio = 1.0 + self.params.get(1).clamp(0.0, 100.0) / 100.0 * 19.0;
        let output = 10.0f32.powf(self.params.get(2) / 20.0);
        let meter_mode = self.params.get(3).round().clamp(0.0, 2.0) as usize;
        let attack = time_coeff(1.0, sr);
        let release = time_coeff(120.0, sr);
        let frames = left.len().min(right.len());
        let mut reduction = 0.0f32;
        let mut input_peak = 0.0f32;
        let mut output_peak = 0.0f32;
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            input_peak = input_peak.max(dry_l.abs()).max(dry_r.abs());
            let peak = dry_l.abs().max(dry_r.abs()).max(1e-9);
            let over = 20.0 * peak.log10() - threshold;
            let target = if over > 0.0 {
                -over * (1.0 - 1.0 / ratio)
            } else {
                0.0
            };
            let coeff = if target < state.env_db {
                attack
            } else {
                release
            };
            state.env_db = target + coeff * (state.env_db - target);
            reduction = reduction.max((-state.env_db).max(0.0) / 60.0);
            let gain = 10.0f32.powf(state.env_db / 20.0) * output;
            let out_l = dry_l * gain;
            let out_r = dry_r * gain;
            left[index] = out_l;
            right[index] = out_r;
            output_peak = output_peak.max(out_l.abs()).max(out_r.abs());
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        let selected = match meter_mode {
            0 => input_peak,
            2 => (-state.env_db).clamp(0.0, 60.0) / 60.0,
            _ => output_peak,
        };
        self.meter_l.store(selected.to_bits(), Ordering::Relaxed);
        self.meter_r.store(selected.to_bits(), Ordering::Relaxed);
        let previous = f32::from_bits(self.meter.load(Ordering::Relaxed));
        self.meter
            .store(reduction.max(previous * 0.92).to_bits(), Ordering::Relaxed);
    }
    fn meter(&self) -> f32 {
        f32::from_bits(self.meter.load(Ordering::Relaxed))
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCVA Flange (BBD flanger/doubler) ----

#[derive(Debug)]
struct BbdFlangerState {
    sample_rate: f32,
    buf_l: Vec<f32>,
    buf_r: Vec<f32>,
    write: usize,
    lfo_phase: f32,
    meter_l: f32,
    meter_r: f32,
}

impl BbdFlangerState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            buf_l: Vec::new(),
            buf_r: Vec::new(),
            write: 0,
            lfo_phase: 0.0,
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        let sr = sr.max(8000.0);
        self.sample_rate = sr;
        let max_len = ((0.05 * sr) as usize).max(256);
        self.buf_l = vec![0.0; max_len];
        self.buf_r = vec![0.0; max_len];
        self.write = 0;
        self.lfo_phase = 0.0;
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}

#[derive(Debug)]
struct BbdFlangerPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<BbdFlangerState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}

impl BbdFlangerPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        let mut state = BbdFlangerState::new();
        state.prepare(44_100.0);
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(state),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}

impl InsertPlugin for BbdFlangerPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(7).round() < 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let manual = self.params.get(0).clamp(0.0, 100.0) / 100.0;
        let sweep = self.params.get(1).clamp(0.0, 100.0) / 100.0;
        let speed = self.params.get(2).clamp(0.05, 5.0);
        let mix = self.params.get(3).clamp(0.0, 100.0) / 100.0;
        let regen = self.params.get(4).clamp(0.0, 95.0) / 100.0;
        let mode = self.params.get(5).round().clamp(0.0, 1.0) as usize;
        let invert = if self.params.get(6).round() >= 0.5 {
            -1.0
        } else {
            1.0
        };
        let (base_ms, depth_ms, fb) = if mode == 1 {
            (12.0 + manual * 8.0, sweep * 2.0, regen * 0.2)
        } else {
            (0.5 + manual * 5.5, sweep * 4.0, regen)
        };
        let phase_step = std::f32::consts::TAU * speed / sr;
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            state.lfo_phase += phase_step;
            if state.lfo_phase > std::f32::consts::TAU {
                state.lfo_phase -= std::f32::consts::TAU;
            }
            let mod_l = depth_ms * state.lfo_phase.sin();
            let mod_r = depth_ms * (state.lfo_phase + std::f32::consts::FRAC_PI_2).sin();
            let dl = ((base_ms + mod_l).max(0.05) * 0.001 * sr).max(1.0);
            let dr = ((base_ms + mod_r).max(0.05) * 0.001 * sr).max(1.0);
            let delayed_l = hw_delay_read(&state.buf_l, state.write, dl);
            let delayed_r = hw_delay_read(&state.buf_r, state.write, dr);
            let write = state.write;
            state.buf_l[write] = dry_l + delayed_l * fb * invert;
            state.buf_r[write] = dry_r + delayed_r * fb * invert;
            state.write = (write + 1) % state.buf_l.len();
            let out_l = dry_l * (1.0 - mix) + delayed_l * mix;
            let out_r = dry_r * (1.0 - mix) + delayed_r * mix;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCVA Gate 201 (gate / ducker) ----

#[derive(Debug)]
struct DrawmerGateState {
    sample_rate: f32,
    gain: f32,
    hold: usize,
    key_lp: Biquad,
    key_hp: Biquad,
    meter_l: f32,
    meter_r: f32,
}

impl DrawmerGateState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            gain: 1.0,
            hold: 0,
            key_lp: Biquad::default(),
            key_hp: Biquad::default(),
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        self.gain = 1.0;
        self.hold = 0;
        self.key_lp = Biquad::default();
        self.key_hp = Biquad::default();
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}

#[derive(Debug)]
struct DrawmerGatePlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DrawmerGateState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}

impl DrawmerGatePlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DrawmerGateState::new()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}

impl InsertPlugin for DrawmerGatePlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(9).round() < 0.5 {
            state.gain = 1.0;
            state.hold = 0;
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let threshold = self.params.get(0).clamp(-60.0, 0.0);
        let range_lin = 10.0f32.powf(self.params.get(1).clamp(-60.0, 0.0) / 20.0);
        let attack = time_coeff(self.params.get(2).clamp(0.1, 50.0), sr);
        let hold_samples = (self.params.get(3).clamp(0.0, 500.0) * 0.001 * sr) as usize;
        let release = time_coeff(self.params.get(4).clamp(10.0, 2000.0), sr);
        let key_low = self.params.get(5).clamp(20.0, 500.0);
        let key_high = self.params.get(6).clamp(500.0, 12000.0);
        let duck = self.params.get(7).round() >= 0.5;
        let key_listen = self.params.get(8).round() >= 0.5;
        state.key_hp.set_coeffs(highpass_coeffs(sr, key_low, 0.707));
        state.key_lp.set_coeffs(lowpass_coeffs(sr, key_high, 0.707));
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            let mono = (dry_l + dry_r) * 0.5;
            let key = state.key_hp.process(mono);
            let key = state.key_lp.process(key);
            let det = key.abs().max(1e-9);
            let level_db = 20.0 * det.log10();
            let target = if duck {
                if level_db > threshold { range_lin } else { 1.0 }
            } else if level_db > threshold {
                1.0
            } else {
                range_lin
            };
            let closing = target < state.gain;
            if closing {
                if state.hold > 0 {
                    state.hold -= 1;
                } else {
                    state.gain = target + release * (state.gain - target);
                }
            } else {
                state.gain = target + attack * (state.gain - target);
                state.hold = hold_samples;
            }
            let (out_l, out_r) = if key_listen {
                (key * 0.7, key * 0.7)
            } else {
                (dry_l * state.gain, dry_r * state.gain)
            };
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---------------------------------------------------------------------------
// Vintage Pack 4 processors
// ---------------------------------------------------------------------------

// ---- DCVA Drum Echo (magnetic drum echo) ----

#[derive(Debug)]
struct DrumEchoState {
    sample_rate: f32,
    buf_l: Vec<f32>,
    buf_r: Vec<f32>,
    write: usize,
    lfo_phase: f32,
    bass_l: Biquad,
    bass_r: Biquad,
    treble_l: Biquad,
    treble_r: Biquad,
    combs_l: Vec<CombLine>,
    combs_r: Vec<CombLine>,
    ap_l: Vec<AllpassLine>,
    ap_r: Vec<AllpassLine>,
    meter_l: f32,
    meter_r: f32,
}
impl DrumEchoState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            buf_l: Vec::new(),
            buf_r: Vec::new(),
            write: 0,
            lfo_phase: 0.0,
            bass_l: Biquad::default(),
            bass_r: Biquad::default(),
            treble_l: Biquad::default(),
            treble_r: Biquad::default(),
            combs_l: Vec::new(),
            combs_r: Vec::new(),
            ap_l: Vec::new(),
            ap_r: Vec::new(),
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        let sr = sr.max(8000.0);
        self.sample_rate = sr;
        let max_len = ((1.2 * sr) as usize).max(1024);
        self.buf_l = vec![0.0; max_len];
        self.buf_r = vec![0.0; max_len];
        self.write = 0;
        self.lfo_phase = 0.0;
        self.bass_l = Biquad::default();
        self.bass_r = Biquad::default();
        self.treble_l = Biquad::default();
        self.treble_r = Biquad::default();
        let scale = sr / 44_100.0;
        let comb_max = ((1557.0 * scale * 1.2) as usize + 64).max(128);
        let ap_max = ((556.0 * scale * 1.2) as usize + 64).max(64);
        self.combs_l = (0..4).map(|_| CombLine::new(comb_max)).collect();
        self.combs_r = (0..4).map(|_| CombLine::new(comb_max)).collect();
        self.ap_l = (0..2).map(|_| AllpassLine::new(ap_max)).collect();
        self.ap_r = (0..2).map(|_| AllpassLine::new(ap_max)).collect();
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct DrumEchoPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DrumEchoState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DrumEchoPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        let mut state = DrumEchoState::new();
        state.prepare(44_100.0);
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(state),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DrumEchoPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(8).round() < 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let input_level = 0.35 + self.params.get(0).clamp(0.0, 100.0) / 100.0 * 1.45;
        let swell = self.params.get(1).clamp(0.0, 100.0) / 100.0 * 0.92;
        let volume = self.params.get(2).clamp(0.0, 100.0) / 100.0;
        let bass_db = self.params.get(3).clamp(-12.0, 12.0);
        let treble_db = self.params.get(4).clamp(-12.0, 12.0);
        let speed = self.params.get(5).clamp(40.0, 200.0);
        let selector = self.params.get(6).round().clamp(0.0, 7.0) as usize;
        let reverb_mix = self.params.get(7).clamp(0.0, 100.0) / 100.0;
        let taps: &[f32] = match selector {
            0 => &[1.0],
            1 => &[1.5],
            2 => &[2.0],
            3 => &[2.5],
            4 => &[1.0, 1.5],
            5 => &[1.5, 2.0],
            6 => &[2.0, 2.5],
            _ => &[1.0, 1.5, 2.0, 2.5],
        };
        let base_ms = 90.0 * 100.0 / speed;
        state
            .bass_l
            .set_coeffs(low_shelf_coeffs(sr, 220.0, bass_db));
        state
            .bass_r
            .set_coeffs(low_shelf_coeffs(sr, 220.0, bass_db));
        state
            .treble_l
            .set_coeffs(high_shelf_coeffs(sr, 3200.0, treble_db));
        state
            .treble_r
            .set_coeffs(high_shelf_coeffs(sr, 3200.0, treble_db));
        let scale = sr / 44_100.0;
        let comb_bases = [1116.0f32, 1277.0, 1422.0, 1557.0];
        let comb_delays: [usize; 4] =
            std::array::from_fn(|i| ((comb_bases[i] * scale) as usize).max(2));
        let ap_delays = [
            ((556.0 * scale) as usize).max(2),
            ((341.0 * scale) as usize).max(2),
        ];
        let comb_feedback = (-6.907_755 * (1116.0 * scale) / (1.4 * sr))
            .exp()
            .clamp(0.0, 0.9);
        let lfo_step = std::f32::consts::TAU * 0.7 / sr;
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            let mono = (dry_l + dry_r) * 0.5 * input_level;
            state.lfo_phase += lfo_step;
            if state.lfo_phase > std::f32::consts::TAU {
                state.lfo_phase -= std::f32::consts::TAU;
            }
            let mod_samples = state.lfo_phase.sin() * 0.6 * 0.001 * sr;
            let mut echo_l = 0.0f32;
            let mut echo_r = 0.0f32;
            for &mult in taps {
                let delay = (base_ms * mult * 0.001 * sr + mod_samples).max(1.0);
                echo_l += hw_delay_read(&state.buf_l, state.write, delay);
                echo_r += hw_delay_read(&state.buf_r, state.write, delay + 0.8);
            }
            if taps.len() > 1 {
                let n = (taps.len() as f32).sqrt();
                echo_l /= n;
                echo_r /= n;
            }
            echo_l = state.bass_l.process(echo_l);
            echo_l = state.treble_l.process(echo_l);
            echo_r = state.bass_r.process(echo_r);
            echo_r = state.treble_r.process(echo_r);
            let fb = ((echo_l + echo_r) * 0.5 * swell).tanh();
            let written = mono * 0.8 + fb;
            let w = state.write;
            state.buf_l[w] = written;
            state.buf_r[w] = written * 0.985 + fb * 0.015;
            state.write = (w + 1) % state.buf_l.len();
            let rev_in = mono * 0.3 + (echo_l + echo_r) * 0.5 * 0.25;
            let mut rev_l = 0.0f32;
            let mut rev_r = 0.0f32;
            for (i, comb) in state.combs_l.iter_mut().enumerate() {
                rev_l += comb.process(rev_in, comb_delays[i], comb_feedback, 0.35);
            }
            for (i, comb) in state.combs_r.iter_mut().enumerate() {
                rev_r += comb.process(rev_in, comb_delays[i] + 29, comb_feedback, 0.35);
            }
            for (i, ap) in state.ap_l.iter_mut().enumerate() {
                rev_l = ap.process(rev_l, ap_delays[i]);
            }
            for (i, ap) in state.ap_r.iter_mut().enumerate() {
                rev_r = ap.process(rev_r, ap_delays[i] + 13);
            }
            rev_l *= 0.22;
            rev_r *= 0.22;
            let out_l = dry_l + echo_l * volume * 0.75 + rev_l * reverb_mix;
            let out_r = dry_r + echo_r * volume * 0.75 + rev_r * reverb_mix;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCVA Cassette (cassette deck) ----

#[derive(Debug)]
struct CassetteState {
    sample_rate: f32,
    buf_l: Vec<f32>,
    buf_r: Vec<f32>,
    write: usize,
    pos: f32,
    lfo_phase: f32,
    noise: u32,
    bump_l: Biquad,
    bump_r: Biquad,
    high_l: Biquad,
    high_r: Biquad,
    meter_l: f32,
    meter_r: f32,
}
impl CassetteState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            buf_l: Vec::new(),
            buf_r: Vec::new(),
            write: 0,
            pos: 0.0,
            lfo_phase: 0.0,
            noise: 0x1234_5678,
            bump_l: Biquad::default(),
            bump_r: Biquad::default(),
            high_l: Biquad::default(),
            high_r: Biquad::default(),
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        let sr = sr.max(8000.0);
        self.sample_rate = sr;
        let len = ((0.05 * sr) as usize).max(512);
        self.buf_l = vec![0.0; len];
        self.buf_r = vec![0.0; len];
        self.write = 0;
        self.pos = 0.0;
        self.lfo_phase = 0.0;
        self.noise = 0x1234_5678;
        self.bump_l = Biquad::default();
        self.bump_r = Biquad::default();
        self.high_l = Biquad::default();
        self.high_r = Biquad::default();
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct CassettePlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<CassetteState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl CassettePlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        let mut state = CassetteState::new();
        state.prepare(44_100.0);
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(state),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for CassettePlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(9).round() < 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let tape_type = self.params.get(0).round().clamp(0.0, 2.0) as usize;
        let nr = self.params.get(1).round().clamp(0.0, 2.0) as usize;
        let bias = self.params.get(2).clamp(0.0, 100.0) / 100.0;
        let wow = self.params.get(3).clamp(0.0, 100.0) / 100.0;
        let head_bump = self.params.get(4).clamp(0.0, 100.0) / 100.0;
        let hiss = self.params.get(5).clamp(0.0, 100.0) / 100.0;
        let input = 0.35 + self.params.get(6).clamp(0.0, 100.0) / 100.0 * 1.3;
        let output = 10.0f32.powf(self.params.get(7) / 20.0);
        let pitch = self.params.get(8).clamp(-5.0, 5.0) / 100.0;
        let bump_gain = head_bump * 7.0;
        let high_gain = match tape_type {
            2 => 2.0,
            1 => 0.5,
            _ => -2.5,
        } - match nr {
            2 => 2.5,
            1 => 1.5,
            _ => 0.0,
        };
        state
            .bump_l
            .set_coeffs(low_shelf_coeffs(sr, 95.0, bump_gain));
        state
            .bump_r
            .set_coeffs(low_shelf_coeffs(sr, 95.0, bump_gain));
        state
            .high_l
            .set_coeffs(high_shelf_coeffs(sr, 6500.0, high_gain));
        state
            .high_r
            .set_coeffs(high_shelf_coeffs(sr, 6500.0, high_gain));
        let drive = 0.7 + tape_type as f32 * 0.2 + bias * 0.6;
        let noise_gain = hiss
            * 0.02
            * match nr {
                2 => 0.35,
                1 => 0.6,
                _ => 1.0,
            };
        let lfo_step = std::f32::consts::TAU * 1.1 / sr;
        let len = state.buf_l.len();
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            let w = state.write;
            state.buf_l[w] = dry_l;
            state.buf_r[w] = dry_r;
            state.write = (w + 1) % len;
            state.lfo_phase += lfo_step;
            if state.lfo_phase > std::f32::consts::TAU {
                state.lfo_phase -= std::f32::consts::TAU;
            }
            let ratio = (1.0 + pitch + wow * 0.012 * state.lfo_phase.sin()).max(0.5);
            let pos_a = state.pos.rem_euclid(len as f32);
            let pos_b = (pos_a + len as f32 * 0.5).rem_euclid(len as f32);
            let gain_a = 0.5 - 0.5 * (std::f32::consts::TAU * pos_a / len as f32).cos();
            let gain_b = 1.0 - gain_a;
            let read = |buf: &[f32], pos: f32| -> f32 {
                let i0 = pos.floor() as usize % len;
                let i1 = (i0 + 1) % len;
                let frac = pos - pos.floor();
                buf[i0] * (1.0 - frac) + buf[i1] * frac
            };
            let mut l = read(&state.buf_l, pos_a) * gain_a + read(&state.buf_l, pos_b) * gain_b;
            let mut r = read(&state.buf_r, pos_a) * gain_a + read(&state.buf_r, pos_b) * gain_b;
            state.pos += ratio;
            if state.pos >= len as f32 {
                state.pos -= len as f32;
            }
            l = (l * input * drive).tanh() / drive;
            r = (r * input * drive).tanh() / drive;
            l = state.bump_l.process(l);
            l = state.high_l.process(l);
            r = state.bump_r.process(r);
            r = state.high_r.process(r);
            state.noise = state.noise.wrapping_mul(1664525).wrapping_add(1013904223);
            let n = ((state.noise >> 8) as f32 / 16_777_215.0 - 0.5) * noise_gain;
            let out_l = (l + n) * output;
            let out_r = (r + n * 0.8) * output;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCVA Graphic 560 (10-band graphic EQ) ----

#[derive(Debug)]
struct GraphicEqState {
    sample_rate: f32,
    filters_l: Vec<Biquad>,
    filters_r: Vec<Biquad>,
    meter_l: f32,
    meter_r: f32,
}
impl GraphicEqState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            filters_l: (0..10).map(|_| Biquad::default()).collect(),
            filters_r: (0..10).map(|_| Biquad::default()).collect(),
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        for f in self.filters_l.iter_mut().chain(self.filters_r.iter_mut()) {
            *f = Biquad::default();
        }
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct GraphicEqPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<GraphicEqState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl GraphicEqPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(GraphicEqState::new()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for GraphicEqPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(12).round() < 0.5 || self.params.get(11).round() < 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        for (i, freq) in GRAPHIC_EQ_FREQS.iter().enumerate() {
            let gain = self.params.get(i).clamp(-12.0, 12.0);
            let c = peaking_coeffs(sr, *freq, gain, 1.3);
            state.filters_l[i].set_coeffs(c);
            state.filters_r[i].set_coeffs(c);
        }
        let output = 10.0f32.powf(self.params.get(10) / 20.0);
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let mut l = left[index];
            let mut r = right[index];
            for i in 0..10 {
                l = state.filters_l[i].process(l);
                r = state.filters_r[i].process(r);
            }
            let out_l = ((l * 0.8).tanh() / 0.8) * output;
            let out_r = ((r * 0.8).tanh() / 0.8) * output;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCVA Diode 2254 (diode bridge compressor/limiter) ----

#[derive(Debug)]
struct DiodeCompState {
    sample_rate: f32,
    env_comp: f32,
    env_limit: f32,
    meter_l: f32,
    meter_r: f32,
}
impl DiodeCompState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            env_comp: 0.0,
            env_limit: 0.0,
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        self.env_comp = 0.0;
        self.env_limit = 0.0;
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct DiodeCompPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DiodeCompState>,
    meter: AtomicU32,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DiodeCompPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DiodeCompState::new()),
            meter: AtomicU32::new(0.0f32.to_bits()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DiodeCompPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(10).round() < 0.5 || self.params.get(9).round() < 0.5 {
            state.env_comp = 0.0;
            state.env_limit = 0.0;
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let threshold = self.params.get(0).clamp(-20.0, 0.0);
        let ratio =
            [1.5f32, 2.0, 3.0, 4.0, 6.0][self.params.get(1).round().clamp(0.0, 4.0) as usize];
        let limit_level = self.params.get(2).clamp(0.0, 12.0);
        let limit_rec_idx = self.params.get(3).round().clamp(0.0, 4.0) as usize;
        let comp_rec_idx = self.params.get(4).round().clamp(0.0, 5.0) as usize;
        let makeup = self.params.get(5).clamp(0.0, 20.0);
        let limit_on = self.params.get(6).round() >= 0.5;
        let compress_on = self.params.get(7).round() >= 0.5;
        let meter_gr = self.params.get(8).round() >= 0.5;
        let limit_release_ms = if limit_rec_idx >= 4 {
            (100.0 + (-state.env_limit).max(0.0) * 15.0).clamp(100.0, 2000.0)
        } else {
            [100.0f32, 200.0, 400.0, 800.0][limit_rec_idx]
        };
        let comp_release_ms = if comp_rec_idx >= 5 {
            (200.0 + (-state.env_comp).max(0.0) * 20.0).clamp(200.0, 2500.0)
        } else {
            [100.0f32, 200.0, 400.0, 800.0, 1500.0][comp_rec_idx]
        };
        let attack_comp = time_coeff(3.0, sr);
        let release_comp = time_coeff(comp_release_ms, sr);
        let attack_limit = time_coeff(0.2, sr);
        let release_limit = time_coeff(limit_release_ms, sr);
        let frames = left.len().min(right.len());
        let mut reduction = 0.0f32;
        let mut out_peak = 0.0f32;
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            let peak = dry_l.abs().max(dry_r.abs()).max(1e-9);
            let level_db = 20.0 * peak.log10();
            let comp_target = if compress_on && level_db > threshold {
                -(level_db - threshold) * (1.0 - 1.0 / ratio)
            } else {
                0.0
            };
            let c_coeff = if comp_target < state.env_comp {
                attack_comp
            } else {
                release_comp
            };
            state.env_comp = comp_target + c_coeff * (state.env_comp - comp_target);
            let limit_target = if limit_on && level_db > limit_level {
                limit_level - level_db
            } else {
                0.0
            };
            let l_coeff = if limit_target < state.env_limit {
                attack_limit
            } else {
                release_limit
            };
            state.env_limit = limit_target + l_coeff * (state.env_limit - limit_target);
            let total_db = state.env_comp + state.env_limit + makeup;
            reduction = reduction.max((-state.env_comp - state.env_limit).max(0.0) / 60.0);
            let gain = 10.0f32.powf(total_db / 20.0);
            let out_l = (dry_l * gain * 0.8).tanh() / 0.8;
            let out_r = (dry_r * gain * 0.8).tanh() / 0.8;
            left[index] = out_l;
            right[index] = out_r;
            out_peak = out_peak.max(out_l.abs()).max(out_r.abs());
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        let selected = if meter_gr { reduction } else { out_peak };
        self.meter_l.store(selected.to_bits(), Ordering::Relaxed);
        self.meter_r.store(selected.to_bits(), Ordering::Relaxed);
        let previous = f32::from_bits(self.meter.load(Ordering::Relaxed));
        self.meter
            .store(reduction.max(previous * 0.92).to_bits(), Ordering::Relaxed);
    }
    fn meter(&self) -> f32 {
        f32::from_bits(self.meter.load(Ordering::Relaxed))
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCVA Exciter (aural exciter) ----

#[derive(Debug)]
struct ExciterState {
    sample_rate: f32,
    hp_l: Biquad,
    hp_r: Biquad,
    out_hp_l: Biquad,
    out_hp_r: Biquad,
    meter_l: f32,
    meter_r: f32,
}
impl ExciterState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            hp_l: Biquad::default(),
            hp_r: Biquad::default(),
            out_hp_l: Biquad::default(),
            out_hp_r: Biquad::default(),
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        self.hp_l = Biquad::default();
        self.hp_r = Biquad::default();
        self.out_hp_l = Biquad::default();
        self.out_hp_r = Biquad::default();
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct ExciterPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<ExciterState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl ExciterPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(ExciterState::new()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for ExciterPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(6).round() < 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let mode = self.params.get(0).round().clamp(0.0, 3.0) as usize;
        let meter_mode = self.params.get(1).round().clamp(0.0, 2.0) as usize;
        let input = 10.0f32.powf(self.params.get(2) / 20.0);
        let mix = self.params.get(3).clamp(0.0, 10.0) / 10.0;
        let output = 10.0f32.powf(self.params.get(4) / 20.0);
        let tune = self.params.get(5).clamp(1.0, 8.0) * 1000.0;
        let mode_gain = match mode {
            0 => 0.0,
            1 => 0.45,
            2 => 0.7,
            _ => 1.0,
        };
        let hp = highpass_coeffs(sr, tune, 0.707);
        let out_hp = highpass_coeffs(sr, (tune * 1.25).min(sr * 0.4), 0.707);
        state.hp_l.set_coeffs(hp);
        state.hp_r.set_coeffs(hp);
        state.out_hp_l.set_coeffs(out_hp);
        state.out_hp_r.set_coeffs(out_hp);
        let frames = left.len().min(right.len());
        let mut input_peak = 0.0f32;
        let mut output_peak = 0.0f32;
        let mut ax_peak = 0.0f32;
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            input_peak = input_peak.max(dry_l.abs()).max(dry_r.abs());
            let in_l = dry_l * input;
            let in_r = dry_r * input;
            let mut out_l = in_l;
            let mut out_r = in_r;
            if mode != 0 {
                let band_l = state.hp_l.process(in_l);
                let band_r = state.hp_r.process(in_r);
                let shaped_l = (band_l * 3.0).tanh() - band_l * 0.55;
                let shaped_r = (band_r * 3.0).tanh() - band_r * 0.55;
                let ax_l = state.out_hp_l.process(shaped_l) * mode_gain * mix;
                let ax_r = state.out_hp_r.process(shaped_r) * mode_gain * mix;
                out_l += ax_l;
                out_r += ax_r;
                ax_peak = ax_peak.max(ax_l.abs()).max(ax_r.abs());
            }
            out_l *= output;
            out_r *= output;
            left[index] = out_l;
            right[index] = out_r;
            output_peak = output_peak.max(out_l.abs()).max(out_r.abs());
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        let selected = match meter_mode {
            0 => input_peak,
            2 => ax_peak,
            _ => output_peak,
        };
        self.meter_l.store(selected.to_bits(), Ordering::Relaxed);
        self.meter_r.store(selected.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCVA Sub 120 (subharmonic synthesizer) ----

#[derive(Debug)]
struct SubharmonicState {
    sample_rate: f32,
    lp1: Biquad,
    lp2: Biquad,
    sub_lp1: Biquad,
    sub_lp2: Biquad,
    shelf_l: Biquad,
    shelf_r: Biquad,
    last_sign1: f32,
    last_sign2: f32,
    flip1: f32,
    flip2: f32,
    meter_l: f32,
    meter_r: f32,
}
impl SubharmonicState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            lp1: Biquad::default(),
            lp2: Biquad::default(),
            sub_lp1: Biquad::default(),
            sub_lp2: Biquad::default(),
            shelf_l: Biquad::default(),
            shelf_r: Biquad::default(),
            last_sign1: 1.0,
            last_sign2: 1.0,
            flip1: 1.0,
            flip2: 1.0,
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        self.lp1 = Biquad::default();
        self.lp2 = Biquad::default();
        self.sub_lp1 = Biquad::default();
        self.sub_lp2 = Biquad::default();
        self.shelf_l = Biquad::default();
        self.shelf_r = Biquad::default();
        self.last_sign1 = 1.0;
        self.last_sign2 = 1.0;
        self.flip1 = 1.0;
        self.flip2 = 1.0;
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct SubharmonicPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<SubharmonicState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl SubharmonicPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(SubharmonicState::new()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for SubharmonicPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(7).round() < 0.5 || self.params.get(6).round() >= 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let subwoofer = self.params.get(0).clamp(0.0, 100.0) / 100.0;
        let lf_boost = self.params.get(1).clamp(0.0, 100.0) / 100.0;
        let amount = self.params.get(2).clamp(0.0, 100.0) / 100.0;
        let f_low = self.params.get(3).clamp(24.0, 36.0);
        let f_high = self.params.get(4).clamp(36.0, 56.0);
        let crossover = self.params.get(5).clamp(50.0, 120.0);
        state.lp1.set_coeffs(lowpass_coeffs(sr, crossover, 0.707));
        state
            .lp2
            .set_coeffs(lowpass_coeffs(sr, crossover * 1.2, 0.707));
        state
            .sub_lp1
            .set_coeffs(lowpass_coeffs(sr, f_low * 2.0, 0.707));
        state
            .sub_lp2
            .set_coeffs(lowpass_coeffs(sr, f_high * 2.0, 0.707));
        let shelf = low_shelf_coeffs(sr, 45.0, lf_boost * 9.0);
        state.shelf_l.set_coeffs(shelf);
        state.shelf_r.set_coeffs(shelf);
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            let mono = (dry_l + dry_r) * 0.5;
            let low1 = state.lp1.process(mono);
            let low2 = state.lp2.process(mono);
            if low1 > 0.0 && state.last_sign1 <= 0.0 {
                state.flip1 = -state.flip1;
            }
            if low2 > 0.0 && state.last_sign2 <= 0.0 {
                state.flip2 = -state.flip2;
            }
            state.last_sign1 = low1;
            state.last_sign2 = low2;
            let flip1 = state.flip1;
            let flip2 = state.flip2;
            let s1 = state.sub_lp1.process(flip1);
            let s2 = state.sub_lp2.process(flip2);
            let sub = (s1 * 0.6 + s2 * 0.4) * amount * subwoofer * 1.4;
            let mut out_l = dry_l + sub;
            let mut out_r = dry_r + sub;
            out_l = state.shelf_l.process(out_l);
            out_r = state.shelf_r.process(out_r);
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCVA Transient TD (transient designer) ----

#[derive(Debug)]
struct TransientDesignerState {
    sample_rate: f32,
    fast_l: f32,
    fast_r: f32,
    slow_l: f32,
    slow_r: f32,
    meter_l: f32,
    meter_r: f32,
}
impl TransientDesignerState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            fast_l: 0.0,
            fast_r: 0.0,
            slow_l: 0.0,
            slow_r: 0.0,
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        self.fast_l = 0.0;
        self.fast_r = 0.0;
        self.slow_l = 0.0;
        self.slow_r = 0.0;
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct TransientDesignerPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<TransientDesignerState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl TransientDesignerPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(TransientDesignerState::new()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for TransientDesignerPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(4).round() < 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let attack_db = self.params.get(0).clamp(-15.0, 15.0);
        let sustain_db = self.params.get(1).clamp(-24.0, 24.0);
        let output = 10.0f32.powf(self.params.get(2) / 20.0);
        let link = self.params.get(3).round() >= 0.5;
        let fast_att = time_coeff(0.1, sr);
        let fast_rel = time_coeff(15.0, sr);
        let slow_att = time_coeff(8.0, sr);
        let slow_rel = time_coeff(180.0, sr);
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            let abs_l = dry_l.abs();
            let abs_r = dry_r.abs();
            let (fl, sl, fr, sr_) = if link {
                let peak = abs_l.max(abs_r);
                let f = if peak > state.fast_l {
                    fast_att * state.fast_l + (1.0 - fast_att) * peak
                } else {
                    fast_rel * state.fast_l + (1.0 - fast_rel) * peak
                };
                let s = if peak > state.slow_l {
                    slow_att * state.slow_l + (1.0 - slow_att) * peak
                } else {
                    slow_rel * state.slow_l + (1.0 - slow_rel) * peak
                };
                state.fast_l = f;
                state.fast_r = f;
                state.slow_l = s;
                state.slow_r = s;
                (f, s, f, s)
            } else {
                let f_l = if abs_l > state.fast_l {
                    fast_att * state.fast_l + (1.0 - fast_att) * abs_l
                } else {
                    fast_rel * state.fast_l + (1.0 - fast_rel) * abs_l
                };
                let s_l = if abs_l > state.slow_l {
                    slow_att * state.slow_l + (1.0 - slow_att) * abs_l
                } else {
                    slow_rel * state.slow_l + (1.0 - slow_rel) * abs_l
                };
                let f_r = if abs_r > state.fast_r {
                    fast_att * state.fast_r + (1.0 - fast_att) * abs_r
                } else {
                    fast_rel * state.fast_r + (1.0 - fast_rel) * abs_r
                };
                let s_r = if abs_r > state.slow_r {
                    slow_att * state.slow_r + (1.0 - slow_att) * abs_r
                } else {
                    slow_rel * state.slow_r + (1.0 - slow_rel) * abs_r
                };
                state.fast_l = f_l;
                state.slow_l = s_l;
                state.fast_r = f_r;
                state.slow_r = s_r;
                (f_l, s_l, f_r, s_r)
            };
            let gain_db = |f: f32, s: f32| -> f32 {
                let transient = ((f - s) / (f + s + 1e-5)).clamp(0.0, 1.0);
                let sustain = (s / (s + 0.04)).clamp(0.0, 1.0);
                attack_db * transient * 1.2 + sustain_db * sustain * 0.65
            };
            let gl = 10.0f32.powf(gain_db(fl, sl) / 20.0) * output;
            let gr = 10.0f32.powf(gain_db(fr, sr_) / 20.0) * output;
            let out_l = dry_l * gl;
            let out_r = dry_r * gr;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCVA Omni 74 (dynamic effects processor) ----

#[derive(Debug)]
struct OmniState {
    sample_rate: f32,
    env_l: f32,
    env_r: f32,
    hpf_l: Biquad,
    hpf_r: Biquad,
    meter: f32,
    meter_l: f32,
    meter_r: f32,
}
impl OmniState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            env_l: 0.0,
            env_r: 0.0,
            hpf_l: Biquad::default(),
            hpf_r: Biquad::default(),
            meter: 0.0,
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        self.env_l = 0.0;
        self.env_r = 0.0;
        self.hpf_l = Biquad::default();
        self.hpf_r = Biquad::default();
        self.meter = 0.0;
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct OmniPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<OmniState>,
    meter: AtomicU32,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl OmniPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(OmniState::new()),
            meter: AtomicU32::new(0.0f32.to_bits()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for OmniPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(11).round() < 0.5 || self.params.get(12).round() < 0.5 {
            state.env_l = 0.0;
            state.env_r = 0.0;
            state.meter = 0.0;
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let threshold = self.params.get(0).clamp(-40.0, 0.0);
        let attack = time_coeff(self.params.get(1).clamp(0.1, 100.0), sr);
        let release = time_coeff(self.params.get(2).clamp(1.0, 1000.0), sr);
        let function = self.params.get(3).clamp(-100.0, 100.0);
        let atten_limit = self.params.get(4).clamp(0.0, 30.0);
        let gain_limit = self.params.get(5).clamp(0.0, 30.0);
        let input_gain = 10.0f32.powf(self.params.get(6) / 20.0);
        let output_gain = 10.0f32.powf(self.params.get(7) / 20.0);
        let bass_cut = self.params.get(8).clamp(0.0, 100.0) / 100.0;
        let mix = self.params.get(9).clamp(0.0, 100.0) / 100.0;
        let link = self.params.get(10).round() >= 0.5;
        let hpf_cut = 20.0 + bass_cut * 300.0;
        let hp = highpass_coeffs(sr, hpf_cut, 0.707);
        state.hpf_l.set_coeffs(hp);
        state.hpf_r.set_coeffs(hp);
        let compress = function >= 0.0;
        let ratio = 1.0 + function.abs() / 100.0 * 19.0;
        let frames = left.len().min(right.len());
        let mut reduction = 0.0f32;
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            let in_l = dry_l * input_gain;
            let in_r = dry_r * input_gain;
            let det_l = state.hpf_l.process(in_l).abs().max(1e-9);
            let det_r = state.hpf_r.process(in_r).abs().max(1e-9);
            let target_for = |det: f32| -> f32 {
                let level_db = 20.0 * det.log10();
                if compress {
                    let over = level_db - threshold;
                    if over > 0.0 {
                        (-(over * (1.0 - 1.0 / ratio))).max(-atten_limit)
                    } else {
                        0.0
                    }
                } else {
                    let expand = 1.0 + function.abs() / 100.0 * 4.0;
                    if level_db > threshold {
                        ((level_db - threshold) * (expand - 1.0)).min(gain_limit)
                    } else {
                        (-((threshold - level_db) * (expand - 1.0))).max(-atten_limit)
                    }
                }
            };
            if link {
                let target = target_for(det_l.max(det_r));
                let coeff = if target < state.env_l {
                    attack
                } else {
                    release
                };
                state.env_l = target + coeff * (state.env_l - target);
                state.env_r = state.env_l;
            } else {
                let tl = target_for(det_l);
                let cl = if tl < state.env_l { attack } else { release };
                state.env_l = tl + cl * (state.env_l - tl);
                let tr = target_for(det_r);
                let cr = if tr < state.env_r { attack } else { release };
                state.env_r = tr + cr * (state.env_r - tr);
            }
            reduction = reduction.max((-state.env_l.min(state.env_r)).max(0.0) / 60.0);
            let gl = 10.0f32.powf((state.env_l + 0.0) / 20.0) * output_gain;
            let gr = 10.0f32.powf((state.env_r + 0.0) / 20.0) * output_gain;
            let out_l = dry_l * (1.0 - mix) + in_l * gl * mix;
            let out_r = dry_r * (1.0 - mix) + in_r * gr * mix;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        let previous = f32::from_bits(self.meter.load(Ordering::Relaxed));
        self.meter
            .store(reduction.max(previous * 0.92).to_bits(), Ordering::Relaxed);
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn meter(&self) -> f32 {
        f32::from_bits(self.meter.load(Ordering::Relaxed))
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---------------------------------------------------------------------------
// DCS Studio Pack 1 processors
// ---------------------------------------------------------------------------

const DCS_GR_RANGE_DB: f32 = 24.0;

fn reset_biquad_pair(pair: &mut [Biquad; 2]) {
    for filter in pair {
        filter.reset();
    }
}

// ---- DCS MultiBand Comp ----

#[derive(Debug)]
struct DcsMultiBandState {
    sample_rate: f32,
    lp1_l: [Biquad; 2],
    lp1_r: [Biquad; 2],
    hp1_l: [Biquad; 2],
    hp1_r: [Biquad; 2],
    lp2_l: [Biquad; 2],
    lp2_r: [Biquad; 2],
    hp2_l: [Biquad; 2],
    hp2_r: [Biquad; 2],
    lp3_l: [Biquad; 2],
    lp3_r: [Biquad; 2],
    hp3_l: [Biquad; 2],
    hp3_r: [Biquad; 2],
    env: [f32; 4],
    meter_l: f32,
    meter_r: f32,
}
impl DcsMultiBandState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            lp1_l: std::array::from_fn(|_| Biquad::default()),
            lp1_r: std::array::from_fn(|_| Biquad::default()),
            hp1_l: std::array::from_fn(|_| Biquad::default()),
            hp1_r: std::array::from_fn(|_| Biquad::default()),
            lp2_l: std::array::from_fn(|_| Biquad::default()),
            lp2_r: std::array::from_fn(|_| Biquad::default()),
            hp2_l: std::array::from_fn(|_| Biquad::default()),
            hp2_r: std::array::from_fn(|_| Biquad::default()),
            lp3_l: std::array::from_fn(|_| Biquad::default()),
            lp3_r: std::array::from_fn(|_| Biquad::default()),
            hp3_l: std::array::from_fn(|_| Biquad::default()),
            hp3_r: std::array::from_fn(|_| Biquad::default()),
            env: [0.0; 4],
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        for filter in [
            &mut self.lp1_l,
            &mut self.lp1_r,
            &mut self.hp1_l,
            &mut self.hp1_r,
            &mut self.lp2_l,
            &mut self.lp2_r,
            &mut self.hp2_l,
            &mut self.hp2_r,
            &mut self.lp3_l,
            &mut self.lp3_r,
            &mut self.hp3_l,
            &mut self.hp3_r,
        ] {
            reset_biquad_pair(filter);
        }
        self.env = [0.0; 4];
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct DcsMultiBandPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcsMultiBandState>,
    meter: AtomicU32,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcsMultiBandPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DcsMultiBandState::new()),
            meter: AtomicU32::new(0.0f32.to_bits()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DcsMultiBandPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(6).round() < 0.5 {
            state.env = [0.0; 4];
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let x1 = self.params.get(0).clamp(40.0, sr * 0.45);
        let x2 = self.params.get(1).clamp(x1 * 1.05, sr * 0.45);
        let x3 = self.params.get(2).clamp(x2 * 1.05, sr * 0.45);
        let attack = time_coeff(self.params.get(3), sr);
        let release = time_coeff(self.params.get(4), sr);
        let output = 10.0f32.powf(self.params.get(5) / 20.0);
        let lp1 = lowpass_coeffs(sr, x1, std::f32::consts::FRAC_1_SQRT_2);
        let hp1 = highpass_coeffs(sr, x1, std::f32::consts::FRAC_1_SQRT_2);
        let lp2 = lowpass_coeffs(sr, x2, std::f32::consts::FRAC_1_SQRT_2);
        let hp2 = highpass_coeffs(sr, x2, std::f32::consts::FRAC_1_SQRT_2);
        let lp3 = lowpass_coeffs(sr, x3, std::f32::consts::FRAC_1_SQRT_2);
        let hp3 = highpass_coeffs(sr, x3, std::f32::consts::FRAC_1_SQRT_2);
        for i in 0..2 {
            state.lp1_l[i].set_coeffs(lp1);
            state.lp1_r[i].set_coeffs(lp1);
            state.hp1_l[i].set_coeffs(hp1);
            state.hp1_r[i].set_coeffs(hp1);
            state.lp2_l[i].set_coeffs(lp2);
            state.lp2_r[i].set_coeffs(lp2);
            state.hp2_l[i].set_coeffs(hp2);
            state.hp2_r[i].set_coeffs(hp2);
            state.lp3_l[i].set_coeffs(lp3);
            state.lp3_r[i].set_coeffs(lp3);
            state.hp3_l[i].set_coeffs(hp3);
            state.hp3_r[i].set_coeffs(hp3);
        }
        let mut threshold = [0.0f32; 4];
        let mut ratio = [1.0f32; 4];
        let mut makeup = [0.0f32; 4];
        let mut solo = [false; 4];
        let mut bypass = [false; 4];
        for band in 0..4 {
            let base = 7 + band * 5;
            threshold[band] = self.params.get(base).clamp(-48.0, 0.0);
            ratio[band] = self.params.get(base + 1).clamp(1.0, 10.0);
            makeup[band] = self.params.get(base + 2).clamp(-12.0, 12.0);
            solo[band] = self.params.get(base + 3).round() >= 0.5;
            bypass[band] = self.params.get(base + 4).round() >= 0.5;
        }
        let any_solo = solo.iter().any(|s| *s);
        let frames = left.len().min(right.len());
        let mut max_reduction = 0.0f32;
        for index in 0..frames {
            let in_l = left[index];
            let in_r = right[index];
            let mut low_l = in_l;
            let mut low_r = in_r;
            for filter in &mut state.lp1_l {
                low_l = filter.process(low_l);
            }
            for filter in &mut state.lp1_r {
                low_r = filter.process(low_r);
            }
            let mut hp1_l = in_l;
            let mut hp1_r = in_r;
            for filter in &mut state.hp1_l {
                hp1_l = filter.process(hp1_l);
            }
            for filter in &mut state.hp1_r {
                hp1_r = filter.process(hp1_r);
            }
            let mut lm_l = hp1_l;
            let mut lm_r = hp1_r;
            for filter in &mut state.lp2_l {
                lm_l = filter.process(lm_l);
            }
            for filter in &mut state.lp2_r {
                lm_r = filter.process(lm_r);
            }
            let mut hp2_l = in_l;
            let mut hp2_r = in_r;
            for filter in &mut state.hp2_l {
                hp2_l = filter.process(hp2_l);
            }
            for filter in &mut state.hp2_r {
                hp2_r = filter.process(hp2_r);
            }
            let mut hm_l = hp2_l;
            let mut hm_r = hp2_r;
            for filter in &mut state.lp3_l {
                hm_l = filter.process(hm_l);
            }
            for filter in &mut state.lp3_r {
                hm_r = filter.process(hm_r);
            }
            let mut high_l = in_l;
            let mut high_r = in_r;
            for filter in &mut state.hp3_l {
                high_l = filter.process(high_l);
            }
            for filter in &mut state.hp3_r {
                high_r = filter.process(high_r);
            }
            let bands_l = [low_l, lm_l, hm_l, high_l];
            let bands_r = [low_r, lm_r, hm_r, high_r];
            let mut out_l = 0.0f32;
            let mut out_r = 0.0f32;
            for band in 0..4 {
                if any_solo && !solo[band] {
                    continue;
                }
                let mut bl = bands_l[band];
                let mut br = bands_r[band];
                if !bypass[band] {
                    let peak = bl.abs().max(br.abs()).max(1e-9);
                    let level_db = 20.0 * peak.log10();
                    let over = level_db - threshold[band];
                    let target = if over > 0.0 {
                        -(over * (1.0 - 1.0 / ratio[band].max(1.0)))
                    } else {
                        0.0
                    };
                    let coeff = if target < state.env[band] {
                        attack
                    } else {
                        release
                    };
                    state.env[band] = target + coeff * (state.env[band] - target);
                    let gain_db = state.env[band] + makeup[band];
                    max_reduction = max_reduction.max(-state.env[band]);
                    let gain = 10.0f32.powf(gain_db / 20.0);
                    bl *= gain;
                    br *= gain;
                }
                out_l += bl;
                out_r += br;
            }
            out_l *= output;
            out_r *= output;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        let previous = f32::from_bits(self.meter.load(Ordering::Relaxed));
        self.meter.store(
            (max_reduction / DCS_GR_RANGE_DB)
                .clamp(0.0, 1.0)
                .max(previous * 0.9)
                .to_bits(),
            Ordering::Relaxed,
        );
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn meter(&self) -> f32 {
        f32::from_bits(self.meter.load(Ordering::Relaxed))
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCS Dynamic EQ ----

#[derive(Debug)]
struct DcsDynamicEqState {
    sample_rate: f32,
    filters_l: [Biquad; 4],
    filters_r: [Biquad; 4],
    env: [f32; 4],
    meter_l: f32,
    meter_r: f32,
}
impl DcsDynamicEqState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            filters_l: std::array::from_fn(|_| Biquad::default()),
            filters_r: std::array::from_fn(|_| Biquad::default()),
            env: [0.0; 4],
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        for filter in self.filters_l.iter_mut().chain(self.filters_r.iter_mut()) {
            *filter = Biquad::default();
        }
        self.env = [0.0; 4];
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct DcsDynamicEqPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcsDynamicEqState>,
    meter: AtomicU32,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcsDynamicEqPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DcsDynamicEqState::new()),
            meter: AtomicU32::new(0.0f32.to_bits()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DcsDynamicEqPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(0).round() < 0.5 {
            state.env = [0.0; 4];
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let output = 10.0f32.powf(self.params.get(1) / 20.0);
        let mut freq = [0.0f32; 4];
        let mut gain_db = [0.0f32; 4];
        let mut threshold = [0.0f32; 4];
        let mut ratio = [1.0f32; 4];
        let mut q = [1.0f32; 4];
        let mut bypass = [false; 4];
        for band in 0..4 {
            let base = 2 + band * 6;
            freq[band] = self.params.get(base).clamp(20.0, sr * 0.45);
            gain_db[band] = self.params.get(base + 1).clamp(-12.0, 12.0);
            threshold[band] = self.params.get(base + 2).clamp(-48.0, 0.0);
            ratio[band] = self.params.get(base + 3).clamp(1.0, 10.0);
            q[band] = self.params.get(base + 4).clamp(0.3, 8.0);
            bypass[band] = self.params.get(base + 5).round() >= 0.5;
        }
        let attack = time_coeff(10.0, sr);
        let release = time_coeff(150.0, sr);
        let frames = left.len().min(right.len());
        let mut max_dynamic = 0.0f32;
        for index in 0..frames {
            let in_l = left[index];
            let in_r = right[index];
            let mono_peak = in_l.abs().max(in_r.abs());
            for band in 0..4 {
                let coeff = if mono_peak > state.env[band] {
                    attack
                } else {
                    release
                };
                state.env[band] = mono_peak + coeff * (state.env[band] - mono_peak);
            }
            if index % 32 == 0 {
                for band in 0..4 {
                    if bypass[band] {
                        continue;
                    }
                    let level_db = 20.0 * state.env[band].max(1e-9).log10();
                    let over = (level_db - threshold[band]).max(0.0);
                    let amount = (over * (1.0 - 1.0 / ratio[band].max(1.0)) / 6.0).clamp(0.0, 1.0);
                    let dynamic = gain_db[band] * amount;
                    max_dynamic = max_dynamic.max(dynamic.abs());
                    let coeffs = peaking_coeffs(sr, freq[band], dynamic, q[band]);
                    state.filters_l[band].set_coeffs(coeffs);
                    state.filters_r[band].set_coeffs(coeffs);
                }
            }
            let mut out_l = in_l;
            let mut out_r = in_r;
            for band in 0..4 {
                if bypass[band] {
                    continue;
                }
                out_l = state.filters_l[band].process(out_l);
                out_r = state.filters_r[band].process(out_r);
            }
            out_l *= output;
            out_r *= output;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        let previous = f32::from_bits(self.meter.load(Ordering::Relaxed));
        self.meter.store(
            (max_dynamic / 12.0)
                .clamp(0.0, 1.0)
                .max(previous * 0.9)
                .to_bits(),
            Ordering::Relaxed,
        );
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn meter(&self) -> f32 {
        f32::from_bits(self.meter.load(Ordering::Relaxed))
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCS TruePeak Limiter ----

#[derive(Debug)]
struct DcsTruePeakState {
    sample_rate: f32,
    delay_l: Vec<f32>,
    delay_r: Vec<f32>,
    write: usize,
    gain: f32,
    prev_l: f32,
    prev_r: f32,
    meter_l: f32,
    meter_r: f32,
}
impl DcsTruePeakState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            delay_l: Vec::new(),
            delay_r: Vec::new(),
            write: 0,
            gain: 1.0,
            prev_l: 0.0,
            prev_r: 0.0,
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        let len = ((0.012 * self.sample_rate) as usize + 8).max(64);
        self.delay_l = vec![0.0; len];
        self.delay_r = vec![0.0; len];
        self.write = 0;
        self.gain = 1.0;
        self.prev_l = 0.0;
        self.prev_r = 0.0;
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct DcsTruePeakPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcsTruePeakState>,
    meter: AtomicU32,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcsTruePeakPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DcsTruePeakState::new()),
            meter: AtomicU32::new(0.0f32.to_bits()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DcsTruePeakPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(5).round() < 0.5 {
            state.gain = 1.0;
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        if state.delay_l.len() < 64 {
            state.prepare(sr);
        }
        let input = 10.0f32.powf(self.params.get(0) / 20.0);
        let ceiling_lin = 10.0f32.powf(self.params.get(1) / 20.0);
        let release = time_coeff(self.params.get(2), sr);
        let lookahead_ms = self.params.get(3).clamp(0.1, 10.0);
        let attack = time_coeff((lookahead_ms * 0.5).max(0.05), sr);
        let output = 10.0f32.powf(self.params.get(4) / 20.0);
        let len = state.delay_l.len();
        let delay_frames =
            ((lookahead_ms * 0.001 * sr).round() as usize).clamp(1, len.saturating_sub(1).max(1));
        let frames = left.len().min(right.len());
        let mut max_reduction = 0.0f32;
        for index in 0..frames {
            let in_l = left[index] * input;
            let in_r = right[index] * input;
            // 4x linear true-peak estimate between the previous and current sample.
            let mut peak = in_l.abs().max(in_r.abs());
            for phase in 1..=3 {
                let t = phase as f32 / 4.0;
                let l = state.prev_l + (in_l - state.prev_l) * t;
                let r = state.prev_r + (in_r - state.prev_r) * t;
                peak = peak.max(l.abs()).max(r.abs());
            }
            state.prev_l = in_l;
            state.prev_r = in_r;
            let target = if peak > ceiling_lin && peak > 1e-9 {
                (ceiling_lin / peak).min(1.0)
            } else {
                1.0
            };
            let coeff = if target < state.gain { attack } else { release };
            state.gain = target + coeff * (state.gain - target);
            let write = state.write;
            let read = (write + len - delay_frames) % len;
            let delayed_l = state.delay_l[read];
            let delayed_r = state.delay_r[read];
            state.delay_l[write] = in_l;
            state.delay_r[write] = in_r;
            state.write = (write + 1) % len;
            let out_l = (delayed_l * state.gain * output).clamp(-ceiling_lin, ceiling_lin);
            let out_r = (delayed_r * state.gain * output).clamp(-ceiling_lin, ceiling_lin);
            left[index] = out_l;
            right[index] = out_r;
            max_reduction = max_reduction.max(-20.0 * state.gain.max(1e-9).log10());
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        let previous = f32::from_bits(self.meter.load(Ordering::Relaxed));
        self.meter.store(
            (max_reduction / DCS_GR_RANGE_DB)
                .clamp(0.0, 1.0)
                .max(previous * 0.9)
                .to_bits(),
            Ordering::Relaxed,
        );
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn meter(&self) -> f32 {
        f32::from_bits(self.meter.load(Ordering::Relaxed))
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCS DeEsser Pro ----

#[derive(Debug)]
struct DcsDeEsserState {
    sample_rate: f32,
    band_l: Biquad,
    band_r: Biquad,
    env_db: f32,
    meter_l: f32,
    meter_r: f32,
}
impl DcsDeEsserState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            band_l: Biquad::default(),
            band_r: Biquad::default(),
            env_db: 0.0,
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        self.band_l = Biquad::default();
        self.band_r = Biquad::default();
        self.env_db = 0.0;
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct DcsDeEsserPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcsDeEsserState>,
    meter: AtomicU32,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcsDeEsserPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DcsDeEsserState::new()),
            meter: AtomicU32::new(0.0f32.to_bits()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DcsDeEsserPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(8).round() < 0.5 {
            state.env_db = 0.0;
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let freq = self.params.get(0).clamp(1000.0, sr * 0.45);
        let q = self.params.get(1).clamp(0.5, 6.0);
        let threshold = self.params.get(2).clamp(-48.0, 0.0);
        let ratio = self.params.get(3).clamp(1.0, 12.0);
        let range = self.params.get(4).clamp(0.0, 18.0);
        let attack = time_coeff(self.params.get(5), sr);
        let release = time_coeff(self.params.get(6), sr);
        let output = 10.0f32.powf(self.params.get(7) / 20.0);
        let coeffs = bandpass_coeffs(sr, freq, q);
        state.band_l.set_coeffs(coeffs);
        state.band_r.set_coeffs(coeffs);
        let frames = left.len().min(right.len());
        let mut max_reduction = 0.0f32;
        for index in 0..frames {
            let l = left[index];
            let r = right[index];
            let band_l = state.band_l.process(l);
            let band_r = state.band_r.process(r);
            let peak = band_l.abs().max(band_r.abs()).max(1e-9);
            let level_db = 20.0 * peak.log10();
            let over = level_db - threshold;
            let target = if over > 0.0 {
                (-over * (1.0 - 1.0 / ratio.max(1.0))).max(-range)
            } else {
                0.0
            };
            let coeff = if target < state.env_db {
                attack
            } else {
                release
            };
            state.env_db = target + coeff * (state.env_db - target);
            let gain = 10.0f32.powf(state.env_db / 20.0);
            let out_l = (l + (gain - 1.0) * band_l) * output;
            let out_r = (r + (gain - 1.0) * band_r) * output;
            left[index] = out_l;
            right[index] = out_r;
            max_reduction = max_reduction.max(-state.env_db);
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        let previous = f32::from_bits(self.meter.load(Ordering::Relaxed));
        self.meter.store(
            (max_reduction / DCS_GR_RANGE_DB)
                .clamp(0.0, 1.0)
                .max(previous * 0.9)
                .to_bits(),
            Ordering::Relaxed,
        );
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn meter(&self) -> f32 {
        f32::from_bits(self.meter.load(Ordering::Relaxed))
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCS Channel Strip ----

#[derive(Debug)]
struct DcsChannelStripState {
    sample_rate: f32,
    hpf_l: Biquad,
    hpf_r: Biquad,
    low_l: Biquad,
    low_r: Biquad,
    mid_l: Biquad,
    mid_r: Biquad,
    high_l: Biquad,
    high_r: Biquad,
    gate_env: f32,
    comp_env: f32,
    meter_l: f32,
    meter_r: f32,
}
impl DcsChannelStripState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            hpf_l: Biquad::default(),
            hpf_r: Biquad::default(),
            low_l: Biquad::default(),
            low_r: Biquad::default(),
            mid_l: Biquad::default(),
            mid_r: Biquad::default(),
            high_l: Biquad::default(),
            high_r: Biquad::default(),
            gate_env: 0.0,
            comp_env: 0.0,
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        self.hpf_l = Biquad::default();
        self.hpf_r = Biquad::default();
        self.low_l = Biquad::default();
        self.low_r = Biquad::default();
        self.mid_l = Biquad::default();
        self.mid_r = Biquad::default();
        self.high_l = Biquad::default();
        self.high_r = Biquad::default();
        self.gate_env = 0.0;
        self.comp_env = 0.0;
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct DcsChannelStripPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcsChannelStripState>,
    meter: AtomicU32,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcsChannelStripPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DcsChannelStripState::new()),
            meter: AtomicU32::new(0.0f32.to_bits()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DcsChannelStripPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(22).round() < 0.5 {
            state.gate_env = 0.0;
            state.comp_env = 0.0;
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let preamp = 10.0f32.powf(self.params.get(0) / 20.0);
        let hpf = highpass_coeffs(
            sr,
            self.params.get(1).clamp(20.0, sr * 0.4),
            std::f32::consts::FRAC_1_SQRT_2,
        );
        let low = low_shelf_coeffs(
            sr,
            self.params.get(2).clamp(40.0, 300.0),
            self.params.get(3).clamp(-12.0, 12.0),
        );
        let mid = peaking_coeffs(
            sr,
            self.params.get(4).clamp(200.0, sr * 0.45),
            self.params.get(5).clamp(-12.0, 12.0),
            self.params.get(6).clamp(0.3, 4.0),
        );
        let high = high_shelf_coeffs(
            sr,
            self.params.get(7).clamp(2000.0, sr * 0.45),
            self.params.get(8).clamp(-12.0, 12.0),
        );
        state.hpf_l.set_coeffs(hpf);
        state.hpf_r.set_coeffs(hpf);
        state.low_l.set_coeffs(low);
        state.low_r.set_coeffs(low);
        state.mid_l.set_coeffs(mid);
        state.mid_r.set_coeffs(mid);
        state.high_l.set_coeffs(high);
        state.high_r.set_coeffs(high);
        let eq_on = self.params.get(18).round() >= 0.5;
        let comp_on = self.params.get(19).round() >= 0.5;
        let gate_on = self.params.get(20).round() >= 0.5;
        let comp_threshold = self.params.get(9).clamp(-48.0, 0.0);
        let comp_ratio = self.params.get(10).clamp(1.0, 12.0);
        let comp_attack = time_coeff(self.params.get(11), sr);
        let comp_release = time_coeff(self.params.get(12), sr);
        let comp_makeup = self.params.get(13).clamp(0.0, 24.0);
        let gate_threshold = self.params.get(14).clamp(-80.0, -10.0);
        let gate_range = self.params.get(15).clamp(0.0, 80.0);
        let gate_attack = time_coeff(self.params.get(16), sr);
        let gate_release = time_coeff(self.params.get(17), sr);
        let output = 10.0f32.powf(self.params.get(21) / 20.0);
        let frames = left.len().min(right.len());
        let mut max_reduction = 0.0f32;
        for index in 0..frames {
            let mut l = (left[index] * preamp).tanh();
            let mut r = (right[index] * preamp).tanh();
            l = state.hpf_l.process(l);
            r = state.hpf_r.process(r);
            if eq_on {
                l = state.low_l.process(l);
                r = state.low_r.process(r);
                l = state.mid_l.process(l);
                r = state.mid_r.process(r);
                l = state.high_l.process(l);
                r = state.high_r.process(r);
            }
            let mono = l.abs().max(r.abs()).max(1e-9);
            if gate_on {
                let level_db = 20.0 * mono.log10();
                let target = if level_db > gate_threshold { 1.0 } else { 0.0 };
                let coeff = if target > state.gate_env {
                    gate_attack
                } else {
                    gate_release
                };
                state.gate_env = target + coeff * (state.gate_env - target);
                let gate_gain = 10.0f32.powf(-gate_range * (1.0 - state.gate_env) / 20.0);
                l *= gate_gain;
                r *= gate_gain;
            }
            if comp_on {
                let peak = l.abs().max(r.abs()).max(1e-9);
                let level_db = 20.0 * peak.log10();
                let over = level_db - comp_threshold;
                let target = if over > 0.0 {
                    -(over * (1.0 - 1.0 / comp_ratio.max(1.0)))
                } else {
                    0.0
                };
                let coeff = if target < state.comp_env {
                    comp_attack
                } else {
                    comp_release
                };
                state.comp_env = target + coeff * (state.comp_env - target);
                max_reduction = max_reduction.max(-state.comp_env);
                let comp_gain = 10.0f32.powf((state.comp_env + comp_makeup) / 20.0);
                l *= comp_gain;
                r *= comp_gain;
            }
            let out_l = l * output;
            let out_r = r * output;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        let previous = f32::from_bits(self.meter.load(Ordering::Relaxed));
        self.meter.store(
            (max_reduction / DCS_GR_RANGE_DB)
                .clamp(0.0, 1.0)
                .max(previous * 0.9)
                .to_bits(),
            Ordering::Relaxed,
        );
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn meter(&self) -> f32 {
        f32::from_bits(self.meter.load(Ordering::Relaxed))
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCS MultiBand Drive ----

#[derive(Debug)]
struct DcsMultiDriveState {
    sample_rate: f32,
    lp_low_l: [Biquad; 2],
    lp_low_r: [Biquad; 2],
    hp_low_l: [Biquad; 2],
    hp_low_r: [Biquad; 2],
    lp_high_l: [Biquad; 2],
    lp_high_r: [Biquad; 2],
    hp_high_l: [Biquad; 2],
    hp_high_r: [Biquad; 2],
    meter_l: f32,
    meter_r: f32,
}
impl DcsMultiDriveState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            lp_low_l: std::array::from_fn(|_| Biquad::default()),
            lp_low_r: std::array::from_fn(|_| Biquad::default()),
            hp_low_l: std::array::from_fn(|_| Biquad::default()),
            hp_low_r: std::array::from_fn(|_| Biquad::default()),
            lp_high_l: std::array::from_fn(|_| Biquad::default()),
            lp_high_r: std::array::from_fn(|_| Biquad::default()),
            hp_high_l: std::array::from_fn(|_| Biquad::default()),
            hp_high_r: std::array::from_fn(|_| Biquad::default()),
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        for filter in [
            &mut self.lp_low_l,
            &mut self.lp_low_r,
            &mut self.hp_low_l,
            &mut self.hp_low_r,
            &mut self.lp_high_l,
            &mut self.lp_high_r,
            &mut self.hp_high_l,
            &mut self.hp_high_r,
        ] {
            reset_biquad_pair(filter);
        }
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct DcsMultiDrivePlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcsMultiDriveState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcsMultiDrivePlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DcsMultiDriveState::new()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
fn dcs_saturate(x: f32, gain: f32, mode: usize) -> f32 {
    let g = gain.max(1.0);
    match mode {
        1 => ((x * g + 0.15).tanh() - (0.15f32).tanh()) / g,
        2 => ((x * g).tanh() * 0.8 + (x * g * 2.0).tanh() * 0.25) / g,
        _ => (x * g).tanh() / g,
    }
}
impl InsertPlugin for DcsMultiDrivePlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(10).round() < 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let xlow = self.params.get(0).clamp(60.0, 400.0);
        let xhigh = self.params.get(1).clamp(xlow * 1.2, 6000.0).min(sr * 0.45);
        let mode = self.params.get(2).round().clamp(0.0, 2.0) as usize;
        let drive = [
            10.0f32.powf(self.params.get(3) / 20.0),
            10.0f32.powf(self.params.get(5) / 20.0),
            10.0f32.powf(self.params.get(7) / 20.0),
        ];
        let mix = [
            self.params.get(4).clamp(0.0, 100.0) / 100.0,
            self.params.get(6).clamp(0.0, 100.0) / 100.0,
            self.params.get(8).clamp(0.0, 100.0) / 100.0,
        ];
        let output = 10.0f32.powf(self.params.get(9) / 20.0);
        let lp_low = lowpass_coeffs(sr, xlow, std::f32::consts::FRAC_1_SQRT_2);
        let hp_low = highpass_coeffs(sr, xlow, std::f32::consts::FRAC_1_SQRT_2);
        let lp_high = lowpass_coeffs(sr, xhigh, std::f32::consts::FRAC_1_SQRT_2);
        let hp_high = highpass_coeffs(sr, xhigh, std::f32::consts::FRAC_1_SQRT_2);
        for i in 0..2 {
            state.lp_low_l[i].set_coeffs(lp_low);
            state.lp_low_r[i].set_coeffs(lp_low);
            state.hp_low_l[i].set_coeffs(hp_low);
            state.hp_low_r[i].set_coeffs(hp_low);
            state.lp_high_l[i].set_coeffs(lp_high);
            state.lp_high_r[i].set_coeffs(lp_high);
            state.hp_high_l[i].set_coeffs(hp_high);
            state.hp_high_r[i].set_coeffs(hp_high);
        }
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let in_l = left[index];
            let in_r = right[index];
            let mut low_l = in_l;
            let mut low_r = in_r;
            for filter in &mut state.lp_low_l {
                low_l = filter.process(low_l);
            }
            for filter in &mut state.lp_low_r {
                low_r = filter.process(low_r);
            }
            let mut hp_low_l = in_l;
            let mut hp_low_r = in_r;
            for filter in &mut state.hp_low_l {
                hp_low_l = filter.process(hp_low_l);
            }
            for filter in &mut state.hp_low_r {
                hp_low_r = filter.process(hp_low_r);
            }
            let mut mid_l = hp_low_l;
            let mut mid_r = hp_low_r;
            for filter in &mut state.lp_high_l {
                mid_l = filter.process(mid_l);
            }
            for filter in &mut state.lp_high_r {
                mid_r = filter.process(mid_r);
            }
            let mut high_l = in_l;
            let mut high_r = in_r;
            for filter in &mut state.hp_high_l {
                high_l = filter.process(high_l);
            }
            for filter in &mut state.hp_high_r {
                high_r = filter.process(high_r);
            }
            let bands_l = [low_l, mid_l, high_l];
            let bands_r = [low_r, mid_r, high_r];
            let mut out_l = 0.0f32;
            let mut out_r = 0.0f32;
            for band in 0..3 {
                let wet_l = dcs_saturate(bands_l[band], drive[band], mode);
                let wet_r = dcs_saturate(bands_r[band], drive[band], mode);
                out_l += bands_l[band] * (1.0 - mix[band]) + wet_l * mix[band];
                out_r += bands_r[band] * (1.0 - mix[band]) + wet_r * mix[band];
            }
            let out_l = out_l * output;
            let out_r = out_r * output;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---------------------------------------------------------------------------
// DCS Studio Pack 2 processors
// ---------------------------------------------------------------------------

fn dcs_fft(re: &mut [f32], im: &mut [f32], inverse: bool) {
    let n = re.len();
    if n <= 1 {
        return;
    }
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2usize;
    while len <= n {
        let angle = (if inverse { 2.0 } else { -2.0 }) * std::f32::consts::PI / len as f32;
        let wlen = (angle.cos(), angle.sin());
        let half = len / 2;
        let mut i = 0usize;
        while i < n {
            let (mut wr, mut wi) = (1.0f32, 0.0f32);
            for k in 0..half {
                let u_r = re[i + k];
                let u_i = im[i + k];
                let v_r = re[i + k + half] * wr - im[i + k + half] * wi;
                let v_i = re[i + k + half] * wi + im[i + k + half] * wr;
                re[i + k] = u_r + v_r;
                im[i + k] = u_i + v_i;
                re[i + k + half] = u_r - v_r;
                im[i + k + half] = u_i - v_i;
                let next_wr = wr * wlen.0 - wi * wlen.1;
                wi = wr * wlen.1 + wi * wlen.0;
                wr = next_wr;
            }
            i += len;
        }
        len <<= 1;
    }
    if inverse {
        let inv = 1.0 / n as f32;
        for value in re.iter_mut().chain(im.iter_mut()) {
            *value *= inv;
        }
    }
}

fn notch_coeffs(sr: f32, freq: f32, q: f32) -> Coeffs {
    let w0 = omega(sr, freq);
    let cos = w0.cos();
    let sin = w0.sin();
    let alpha = sin / (2.0 * q.max(0.05));
    normalise_coeffs(1.0, -2.0 * cos, 1.0, 1.0 + alpha, -2.0 * cos, 1.0 - alpha)
}

// ---- DCS DeNoise ----

const DCS_DENOISE_N: usize = 1024;
const DCS_DENOISE_HOP: usize = 512;

#[derive(Debug)]
struct DcsDeNoiseState {
    sample_rate: f32,
    in_l: Vec<f32>,
    in_r: Vec<f32>,
    out_l: Vec<f32>,
    out_r: Vec<f32>,
    write_pos: usize,
    since_frame: usize,
    window: Vec<f32>,
    re_l: Vec<f32>,
    im_l: Vec<f32>,
    re_r: Vec<f32>,
    im_r: Vec<f32>,
    noise: Vec<f32>,
    gain_smooth: Vec<f32>,
    learn_frames: u32,
    meter_l: f32,
    meter_r: f32,
}
impl DcsDeNoiseState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            in_l: Vec::new(),
            in_r: Vec::new(),
            out_l: Vec::new(),
            out_r: Vec::new(),
            write_pos: 0,
            since_frame: 0,
            window: Vec::new(),
            re_l: Vec::new(),
            im_l: Vec::new(),
            re_r: Vec::new(),
            im_r: Vec::new(),
            noise: Vec::new(),
            gain_smooth: Vec::new(),
            learn_frames: 0,
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        self.in_l = vec![0.0; DCS_DENOISE_N];
        self.in_r = vec![0.0; DCS_DENOISE_N];
        self.out_l = vec![0.0; DCS_DENOISE_N];
        self.out_r = vec![0.0; DCS_DENOISE_N];
        self.write_pos = 0;
        self.since_frame = 0;
        self.window = (0..DCS_DENOISE_N)
            .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / DCS_DENOISE_N as f32).cos())
            .collect();
        self.re_l = vec![0.0; DCS_DENOISE_N];
        self.im_l = vec![0.0; DCS_DENOISE_N];
        self.re_r = vec![0.0; DCS_DENOISE_N];
        self.im_r = vec![0.0; DCS_DENOISE_N];
        self.noise = vec![0.0; DCS_DENOISE_N / 2 + 1];
        self.gain_smooth = vec![1.0; DCS_DENOISE_N / 2 + 1];
        self.learn_frames = 0;
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
    fn process_frame(&mut self, reduction_db: f32, sensitivity: f32, smoothing: f32, learn: bool) {
        let n = DCS_DENOISE_N;
        let half = n / 2;
        for j in 0..n {
            let idx = (self.write_pos + j) % n;
            let w = self.window[j];
            self.re_l[j] = self.in_l[idx] * w;
            self.im_l[j] = 0.0;
            self.re_r[j] = self.in_r[idx] * w;
            self.im_r[j] = 0.0;
        }
        dcs_fft(&mut self.re_l, &mut self.im_l, false);
        dcs_fft(&mut self.re_r, &mut self.im_r, false);
        let factor = 2.5 - (sensitivity / 100.0) * 1.5;
        let atten = 10.0f32.powf(-reduction_db.clamp(0.0, 30.0) / 20.0);
        let smooth = (smoothing / 100.0 * 0.85).clamp(0.0, 0.95);
        let profile_ready = self.noise.iter().any(|value| *value > 1e-7);
        let mut learned = false;
        for bin in 0..=half {
            let mag_l = (self.re_l[bin] * self.re_l[bin] + self.im_l[bin] * self.im_l[bin]).sqrt();
            let mag_r = (self.re_r[bin] * self.re_r[bin] + self.im_r[bin] * self.im_r[bin]).sqrt();
            let mag = 0.5 * (mag_l + mag_r);
            let mut gain = 1.0f32;
            if learn {
                if self.learn_frames == 0 {
                    self.noise[bin] = mag;
                } else {
                    self.noise[bin] = self.noise[bin] * 0.9 + mag * 0.1;
                }
                learned = true;
                self.gain_smooth[bin] = 1.0;
            } else if profile_ready {
                let noise = self.noise[bin].max(1e-7);
                let snr = mag / (noise * factor + 1e-9);
                let gate = ((snr - 1.0) / 2.0).clamp(0.0, 1.0);
                let target = atten + (1.0 - atten) * gate;
                self.gain_smooth[bin] = self.gain_smooth[bin] * smooth + target * (1.0 - smooth);
                gain = self.gain_smooth[bin];
            }
            self.re_l[bin] *= gain;
            self.im_l[bin] *= gain;
            self.re_r[bin] *= gain;
            self.im_r[bin] *= gain;
            if bin > 0 && bin < half {
                let mirror = n - bin;
                self.re_l[mirror] *= gain;
                self.im_l[mirror] *= gain;
                self.re_r[mirror] *= gain;
                self.im_r[mirror] *= gain;
            }
        }
        if learned {
            self.learn_frames = self.learn_frames.saturating_add(1);
        }
        dcs_fft(&mut self.re_l, &mut self.im_l, true);
        dcs_fft(&mut self.re_r, &mut self.im_r, true);
        for j in 0..n {
            let idx = (self.write_pos + j) % n;
            self.out_l[idx] += self.re_l[j];
            self.out_r[idx] += self.re_r[j];
        }
    }
}
#[derive(Debug)]
struct DcsDeNoisePlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcsDeNoiseState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcsDeNoisePlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        let mut state = DcsDeNoiseState::new();
        state.prepare(44_100.0);
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(state),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DcsDeNoisePlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(5).round() < 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        if state.in_l.len() != DCS_DENOISE_N {
            state.prepare(sr);
        }
        let learn = self.params.get(0).round() >= 0.5;
        let reduction = self.params.get(1).clamp(0.0, 30.0);
        let sensitivity = self.params.get(2).clamp(0.0, 100.0);
        let smoothing = self.params.get(3).clamp(0.0, 100.0);
        let output = 10.0f32.powf(self.params.get(4) / 20.0);
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let in_l = left[index];
            let in_r = right[index];
            let pos = state.write_pos;
            state.in_l[pos] = in_l;
            state.in_r[pos] = in_r;
            state.write_pos = (pos + 1) % DCS_DENOISE_N;
            state.since_frame += 1;
            if state.since_frame >= DCS_DENOISE_HOP {
                state.since_frame -= DCS_DENOISE_HOP;
                state.process_frame(reduction, sensitivity, smoothing, learn);
            }
            let emit = state.write_pos;
            let out_l = state.out_l[emit] * output;
            let out_r = state.out_r[emit] * output;
            state.out_l[emit] = 0.0;
            state.out_r[emit] = 0.0;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCS DeHum ----

#[derive(Debug)]
struct DcsDeHumState {
    sample_rate: f32,
    notch_l: [Biquad; 8],
    notch_r: [Biquad; 8],
    meter_l: f32,
    meter_r: f32,
}
impl DcsDeHumState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            notch_l: std::array::from_fn(|_| Biquad::default()),
            notch_r: std::array::from_fn(|_| Biquad::default()),
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        for filter in self.notch_l.iter_mut().chain(self.notch_r.iter_mut()) {
            *filter = Biquad::default();
        }
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct DcsDeHumPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcsDeHumState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcsDeHumPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DcsDeHumState::new()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DcsDeHumPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(4).round() < 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let base = if self.params.get(0).round() >= 0.5 {
            60.0
        } else {
            50.0
        };
        let harmonics = self.params.get(1).round().clamp(1.0, 8.0) as usize;
        let depth = self.params.get(2).clamp(0.0, 100.0) / 100.0;
        let output = 10.0f32.powf(self.params.get(3) / 20.0);
        for h in 0..8 {
            if h < harmonics {
                let coeffs = notch_coeffs(sr, base * (h + 1) as f32, 25.0);
                state.notch_l[h].set_coeffs(coeffs);
                state.notch_r[h].set_coeffs(coeffs);
            }
        }
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            let mut wet_l = dry_l;
            let mut wet_r = dry_r;
            for h in 0..harmonics {
                wet_l = state.notch_l[h].process(wet_l);
                wet_r = state.notch_r[h].process(wet_r);
            }
            let out_l = (dry_l + (wet_l - dry_l) * depth) * output;
            let out_r = (dry_r + (wet_r - dry_r) * depth) * output;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCS DeClick ----

#[derive(Debug)]
struct DcsDeClickState {
    sample_rate: f32,
    hist_l: [f32; 5],
    hist_r: [f32; 5],
    meter_l: f32,
    meter_r: f32,
}
impl DcsDeClickState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            hist_l: [0.0; 5],
            hist_r: [0.0; 5],
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        self.hist_l = [0.0; 5];
        self.hist_r = [0.0; 5];
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
fn median5(values: &mut [f32; 5]) -> f32 {
    // Small insertion sort avoids allocating in the audio callback.
    for i in 1..5 {
        let key = values[i];
        let mut j = i;
        while j > 0 && values[j - 1] > key {
            values[j] = values[j - 1];
            j -= 1;
        }
        values[j] = key;
    }
    values[2]
}
#[derive(Debug)]
struct DcsDeClickPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcsDeClickState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcsDeClickPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DcsDeClickState::new()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DcsDeClickPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        if self.params.get(3).round() < 0.5 {
            state.hist_l = [0.0; 5];
            state.hist_r = [0.0; 5];
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let threshold_lin = 10.0f32.powf(self.params.get(0).clamp(-48.0, 0.0) / 20.0);
        let crackle = self.params.get(1).round() >= 0.5;
        let output = 10.0f32.powf(self.params.get(2) / 20.0);
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let l = left[index];
            let r = right[index];
            for slot in 0..4 {
                state.hist_l[slot] = state.hist_l[slot + 1];
                state.hist_r[slot] = state.hist_r[slot + 1];
            }
            state.hist_l[4] = l;
            state.hist_r[4] = r;
            let center_l = state.hist_l[2];
            let center_r = state.hist_r[2];
            let mut sorted_l = state.hist_l;
            let mut sorted_r = state.hist_r;
            let med_l = median5(&mut sorted_l);
            let med_r = median5(&mut sorted_r);
            let mut out_l = center_l;
            let mut out_r = center_r;
            if crackle {
                let threshold = threshold_lin * 0.5;
                if (center_l - med_l).abs() > threshold {
                    out_l = center_l + (med_l - center_l) * 0.75;
                }
                if (center_r - med_r).abs() > threshold {
                    out_r = center_r + (med_r - center_r) * 0.75;
                }
            } else {
                if (center_l - med_l).abs() > threshold_lin {
                    out_l = med_l;
                }
                if (center_r - med_r).abs() > threshold_lin {
                    out_r = med_r;
                }
            }
            let out_l = out_l * output;
            let out_r = out_r * output;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCS DeReverb ----

#[derive(Debug)]
struct DcsDeReverbState {
    sample_rate: f32,
    fast_env: f32,
    slow_env: f32,
    detector: Biquad,
    meter_l: f32,
    meter_r: f32,
}
impl DcsDeReverbState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            fast_env: 0.0,
            slow_env: 0.0,
            detector: Biquad::default(),
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        self.fast_env = 0.0;
        self.slow_env = 0.0;
        self.detector = Biquad::default();
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct DcsDeReverbPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcsDeReverbState>,
    meter: AtomicU32,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcsDeReverbPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DcsDeReverbState::new()),
            meter: AtomicU32::new(0.0f32.to_bits()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DcsDeReverbPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(5).round() < 0.5 {
            state.fast_env = 0.0;
            state.slow_env = 0.0;
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let amount = self.params.get(0).clamp(0.0, 100.0) / 100.0;
        let decay_ms = self.params.get(1).clamp(50.0, 1000.0);
        let threshold_lin = 10.0f32.powf(self.params.get(2).clamp(-48.0, 0.0) / 20.0);
        let low_cut = self.params.get(3).clamp(80.0, 500.0);
        let output = 10.0f32.powf(self.params.get(4) / 20.0);
        let fast_att = time_coeff(1.0, sr);
        let fast_rel = time_coeff(40.0, sr);
        let slow_rel = time_coeff(decay_ms, sr);
        let hp = highpass_coeffs(sr, low_cut, std::f32::consts::FRAC_1_SQRT_2);
        state.detector.set_coeffs(hp);
        let frames = left.len().min(right.len());
        let mut max_reduction = 0.0f32;
        for index in 0..frames {
            let l = left[index];
            let r = right[index];
            let mono = state.detector.process((l + r) * 0.5);
            let peak = mono.abs();
            let fast_coeff = if peak > state.fast_env {
                fast_att
            } else {
                fast_rel
            };
            state.fast_env = peak + fast_coeff * (state.fast_env - peak);
            let slow_coeff = if peak > state.slow_env {
                fast_att
            } else {
                slow_rel
            };
            state.slow_env = peak + slow_coeff * (state.slow_env - peak);
            let mut gain = 1.0f32;
            if state.slow_env > threshold_lin && state.slow_env > 1e-6 {
                let tail = ((state.slow_env - state.fast_env) / state.slow_env).clamp(0.0, 1.0);
                gain = 1.0 - amount * tail * 0.85;
                max_reduction = max_reduction.max((1.0 - gain) * 24.0);
            }
            let out_l = l * gain * output;
            let out_r = r * gain * output;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        let previous = f32::from_bits(self.meter.load(Ordering::Relaxed));
        self.meter.store(
            (max_reduction / DCS_GR_RANGE_DB)
                .clamp(0.0, 1.0)
                .max(previous * 0.9)
                .to_bits(),
            Ordering::Relaxed,
        );
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn meter(&self) -> f32 {
        f32::from_bits(self.meter.load(Ordering::Relaxed))
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCS PhaseScope ----

#[derive(Debug)]
struct DcsPhaseScopeState {
    points: Vec<(f32, f32)>,
    write: usize,
    correlation: f32,
    meter_l: f32,
    meter_r: f32,
}
impl DcsPhaseScopeState {
    fn new() -> Self {
        Self {
            points: vec![(0.0, 0.0); 512],
            write: 0,
            correlation: 0.0,
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, _sr: f32) {
        self.points.fill((0.0, 0.0));
        self.write = 0;
        self.correlation = 0.0;
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct DcsPhaseScopePlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcsPhaseScopeState>,
    meter: AtomicU32,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcsPhaseScopePlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DcsPhaseScopeState::new()),
            meter: AtomicU32::new(0.5f32.to_bits()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DcsPhaseScopePlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let frames = left.len().min(right.len());
        if self.params.get(2).round() < 0.5 {
            state.points.fill((0.0, 0.0));
            state.correlation = 0.0;
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter.store(0.5f32.to_bits(), Ordering::Relaxed);
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let mut sum_lr = 0.0f64;
        let mut sum_l2 = 0.0f64;
        let mut sum_r2 = 0.0f64;
        for index in 0..frames {
            let l = left[index];
            let r = right[index];
            let pos = state.write;
            state.points[pos] = (l, r);
            state.write = (pos + 1) % state.points.len();
            sum_lr += (l as f64) * (r as f64);
            sum_l2 += (l as f64) * (l as f64);
            sum_r2 += (r as f64) * (r as f64);
            state.meter_l = (state.meter_l * 0.9995).max(l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(r.abs());
        }
        if sum_l2 > 1e-12 && sum_r2 > 1e-12 {
            let corr = (sum_lr / (sum_l2.sqrt() * sum_r2.sqrt())).clamp(-1.0, 1.0) as f32;
            state.correlation = state.correlation * 0.8 + corr * 0.2;
        }
        self.meter.store(
            (state.correlation * 0.5 + 0.5).clamp(0.0, 1.0).to_bits(),
            Ordering::Relaxed,
        );
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn meter(&self) -> f32 {
        f32::from_bits(self.meter.load(Ordering::Relaxed))
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
    fn phase_scope(&self) -> Vec<(f32, f32)> {
        self.state
            .try_lock()
            .map(|state| state.points.clone())
            .unwrap_or_default()
    }
}

// ---- DCS Spectrum ----

const DCS_SPECTRUM_BANDS: usize = 48;

#[derive(Debug)]
struct DcsSpectrumState {
    sample_rate: f32,
    in_ring: Vec<f32>,
    write_pos: usize,
    since_frame: usize,
    window: Vec<f32>,
    re: Vec<f32>,
    im: Vec<f32>,
    bands: Vec<f32>,
    meter_l: f32,
    meter_r: f32,
}
impl DcsSpectrumState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            in_ring: Vec::new(),
            write_pos: 0,
            since_frame: 0,
            window: Vec::new(),
            re: Vec::new(),
            im: Vec::new(),
            bands: vec![0.0; DCS_SPECTRUM_BANDS],
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        self.in_ring = vec![0.0; DCS_DENOISE_N];
        self.write_pos = 0;
        self.since_frame = 0;
        self.window = (0..DCS_DENOISE_N)
            .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / DCS_DENOISE_N as f32).cos())
            .collect();
        self.re = vec![0.0; DCS_DENOISE_N];
        self.im = vec![0.0; DCS_DENOISE_N];
        self.bands = vec![0.0; DCS_SPECTRUM_BANDS];
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
    fn process_frame(&mut self, decay: f32, gain_db: f32) {
        let n = DCS_DENOISE_N;
        let half = n / 2;
        for j in 0..n {
            let idx = (self.write_pos + j) % n;
            self.re[j] = self.in_ring[idx] * self.window[j];
            self.im[j] = 0.0;
        }
        dcs_fft(&mut self.re, &mut self.im, false);
        let gain = 10.0f32.powf(gain_db / 20.0);
        let sr = self.sample_rate.max(8000.0);
        let min_hz = 20.0f32;
        let max_hz = (sr * 0.45).min(20000.0);
        let bin_hz = sr / n as f32;
        let decay_factor = (0.80 + (1.0 - decay / 100.0) * 0.18).clamp(0.80, 0.985);
        for band in 0..DCS_SPECTRUM_BANDS {
            let t0 = band as f32 / DCS_SPECTRUM_BANDS as f32;
            let t1 = (band + 1) as f32 / DCS_SPECTRUM_BANDS as f32;
            let f0 = min_hz * (max_hz / min_hz).powf(t0);
            let f1 = min_hz * (max_hz / min_hz).powf(t1);
            let b0 = ((f0 / bin_hz).floor() as usize).clamp(1, half - 1);
            let b1 = ((f1 / bin_hz).ceil() as usize).clamp(b0 + 1, half);
            let mut peak = 0.0f32;
            for bin in b0..=b1.min(half) {
                let mag = (self.re[bin] * self.re[bin] + self.im[bin] * self.im[bin]).sqrt();
                peak = peak.max(mag);
            }
            let norm = (20.0 * (peak * gain / (n as f32 * 0.25)).max(1e-9).log10() + 80.0) / 80.0;
            let norm = norm.clamp(0.0, 1.0);
            self.bands[band] = norm.max(self.bands[band] * decay_factor);
        }
    }
}
#[derive(Debug)]
struct DcsSpectrumPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcsSpectrumState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcsSpectrumPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        let mut state = DcsSpectrumState::new();
        state.prepare(44_100.0);
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(state),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DcsSpectrumPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        let frames = left.len().min(right.len());
        if self.params.get(2).round() < 0.5 {
            state.bands.fill(0.0);
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        if state.in_ring.len() != DCS_DENOISE_N {
            state.prepare(sr);
        }
        let decay = self.params.get(0).clamp(0.0, 100.0);
        let gain = self.params.get(1).clamp(-12.0, 12.0);
        for index in 0..frames {
            let l = left[index];
            let r = right[index];
            state.meter_l = (state.meter_l * 0.9995).max(l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(r.abs());
            let pos = state.write_pos;
            state.in_ring[pos] = (l + r) * 0.5;
            state.write_pos = (pos + 1) % DCS_DENOISE_N;
            state.since_frame += 1;
            if state.since_frame >= DCS_DENOISE_HOP {
                state.since_frame -= DCS_DENOISE_HOP;
                state.process_frame(decay, gain);
            }
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
    fn spectrum(&self) -> Vec<f32> {
        self.state
            .try_lock()
            .map(|state| state.bands.clone())
            .unwrap_or_default()
    }
}

// ---------------------------------------------------------------------------
// DCS Studio Pack 3 processors
// ---------------------------------------------------------------------------

#[derive(Debug)]
struct DcsPitchShifter {
    buf_l: Vec<f32>,
    buf_r: Vec<f32>,
    write: usize,
    phase: f32,
}
impl DcsPitchShifter {
    fn new() -> Self {
        let mut shifter = Self {
            buf_l: Vec::new(),
            buf_r: Vec::new(),
            write: 0,
            phase: 0.0,
        };
        shifter.prepare();
        shifter
    }
    fn prepare(&mut self) {
        self.buf_l = vec![0.0; 4096];
        self.buf_r = vec![0.0; 4096];
        self.write = 0;
        self.phase = 0.0;
    }
    fn read(&self, buf: &[f32], delay: f32) -> f32 {
        let len = buf.len() as f32;
        let pos = (self.write as f32 - delay).rem_euclid(len);
        let i0 = pos.floor() as usize % buf.len();
        let i1 = (i0 + 1) % buf.len();
        let frac = pos - pos.floor();
        buf[i0] * (1.0 - frac) + buf[i1] * frac
    }
    fn process(&mut self, l: f32, r: f32, ratio: f32) -> (f32, f32) {
        if self.buf_l.len() < 64 {
            self.prepare();
        }
        let len = self.buf_l.len();
        self.buf_l[self.write] = l;
        self.buf_r[self.write] = r;
        const W: f32 = 1024.0;
        let base = 2048.0f32;
        let d1 = base + self.phase * W;
        let p2 = (self.phase + 0.5).rem_euclid(1.0);
        let d2 = base + p2 * W;
        let w1 = 1.0 - (2.0 * self.phase - 1.0).abs();
        let w2 = 1.0 - (2.0 * p2 - 1.0).abs();
        let out_l = self.read(&self.buf_l, d1) * w1 + self.read(&self.buf_l, d2) * w2;
        let out_r = self.read(&self.buf_r, d1) * w1 + self.read(&self.buf_r, d2) * w2;
        self.write = (self.write + 1) % len;
        self.phase = (self.phase + (1.0 - ratio) / W).rem_euclid(1.0);
        (out_l, out_r)
    }
}

// ---- DCS Convolution ----

const DCS_CONV_HOP: usize = 1024;
const DCS_CONV_N: usize = 2048;
const DCS_CONV_BINS: usize = DCS_CONV_N / 2 + 1;

fn dcs_rand(state: &mut u32) -> f32 {
    *state ^= *state << 13;
    *state ^= *state >> 17;
    *state ^= *state << 5;
    ((*state & 0xFFFF) as f32 / 32768.0) - 1.0
}

fn dcs_conv_max_partitions(sr: f32) -> usize {
    (((0.15 + 4.0) * sr.max(8000.0) / DCS_CONV_HOP as f32).ceil() as usize + 2).max(4)
}

fn dcs_conv_key(params: &ParamBank) -> (usize, u32, u32, u32) {
    let space = params.get(0).round().clamp(0.0, 5.0) as usize;
    let decay = params.get(1).clamp(0.3, 4.0);
    let predelay = params.get(2).clamp(0.0, 150.0);
    let tone = params.get(3).clamp(0.0, 100.0);
    (
        space,
        (decay * 100.0).round() as u32,
        (predelay * 10.0).round() as u32,
        (tone * 10.0).round() as u32,
    )
}

#[derive(Debug)]
struct DcsConvIr {
    key: (usize, u32, u32, u32),
    partitions: usize,
    ir_l_re: Vec<f32>,
    ir_l_im: Vec<f32>,
    ir_r_re: Vec<f32>,
    ir_r_im: Vec<f32>,
    fdl_l_re: Vec<f32>,
    fdl_l_im: Vec<f32>,
    fdl_r_re: Vec<f32>,
    fdl_r_im: Vec<f32>,
}

/// Builds the impulse-response spectra outside the audio callback so dragging
/// the Space/Decay/Pre-Delay/Tone knobs never blocks the mixer.
fn build_dcs_conv_ir(sr: f32, key: (usize, u32, u32, u32)) -> DcsConvIr {
    let sr = sr.max(8000.0);
    let space = key.0;
    let decay = key.1 as f32 / 100.0;
    let predelay_ms = key.2 as f32 / 10.0;
    let tone = key.3 as f32 / 10.0;
    let predelay = (predelay_ms * 0.001 * sr) as usize;
    let tail = (decay.clamp(0.3, 4.0) * sr) as usize;
    let total = (predelay + tail).max(1);
    let partitions = ((total + DCS_CONV_HOP - 1) / DCS_CONV_HOP)
        .max(1)
        .min(dcs_conv_max_partitions(sr));
    let total_len = partitions * DCS_CONV_HOP;
    let mut ir_time_l = vec![0.0f32; total_len];
    let mut ir_time_r = vec![0.0f32; total_len];
    let (base_bright, early_gain) = match space {
        0 => (0.32, 1.0),
        1 => (0.9, 0.25),
        2 => (0.55, 0.5),
        3 => (0.42, 0.45),
        4 => (0.6, 0.7),
        _ => (0.5, 0.8),
    };
    let bright = (base_bright * (0.5 + tone.clamp(0.0, 100.0) / 100.0)).clamp(0.05, 0.98);
    let decay_s = decay.clamp(0.3, 4.0);
    let mut seed_l = 0x1234_5678u32 ^ (space as u32).wrapping_mul(2654435761);
    let mut seed_r = 0x9E37_79B9u32 ^ (space as u32).wrapping_mul(2246822519);
    let mut lp_l = 0.0f32;
    let mut lp_r = 0.0f32;
    let mut energy_l = 0.0f32;
    let mut energy_r = 0.0f32;
    let env_step = (-6.907_755 / (decay_s * sr)).exp();
    let mut env = 1.0f32;
    let flutter_step = std::f32::consts::TAU * 11.0 / sr;
    let mut flutter_sin = 0.0f32;
    let mut flutter_cos = 1.0f32;
    let (flutter_ds, flutter_dc) = flutter_step.sin_cos();
    for i in 0..tail {
        let nl = dcs_rand(&mut seed_l);
        let nr = dcs_rand(&mut seed_r);
        lp_l += bright * (nl - lp_l);
        lp_r += bright * (nr - lp_r);
        let idx = predelay + i;
        if idx < total_len {
            let mut l = lp_l * env;
            let mut r = lp_r * env;
            if space == 5 {
                let flutter = flutter_sin * 0.25;
                l *= 1.0 + flutter;
                r *= 1.0 - flutter;
            }
            ir_time_l[idx] += l;
            ir_time_r[idx] += r;
            energy_l += l * l;
            energy_r += r * r;
        }
        env *= env_step;
        if space == 5 {
            let next_sin = flutter_sin * flutter_dc + flutter_cos * flutter_ds;
            let next_cos = flutter_cos * flutter_dc - flutter_sin * flutter_ds;
            flutter_sin = next_sin;
            flutter_cos = next_cos;
        }
    }
    if early_gain > 0.0 {
        for (tap, delay_ms, gain) in [
            (0usize, 9.0f32, 0.55f32),
            (1, 17.0, -0.42),
            (2, 29.0, 0.3),
            (3, 43.0, -0.22),
        ] {
            let pos = predelay + (delay_ms * 0.001 * sr) as usize;
            if pos < total_len {
                let sign = if tap % 2 == 0 { 1.0 } else { -1.0 };
                ir_time_l[pos] += gain * early_gain * sign;
                ir_time_r[pos] += gain * early_gain * sign * 0.85;
                energy_l += gain * gain * early_gain;
                energy_r += gain * gain * early_gain;
            }
        }
    }
    let norm_l = 1.0 / (energy_l.max(1e-6)).sqrt();
    let norm_r = 1.0 / (energy_r.max(1e-6)).sqrt();
    for i in 0..total_len {
        ir_time_l[i] *= norm_l;
        ir_time_r[i] *= norm_r;
    }
    let bins_total = partitions * DCS_CONV_BINS;
    let mut ir_l_re = vec![0.0f32; bins_total];
    let mut ir_l_im = vec![0.0f32; bins_total];
    let mut ir_r_re = vec![0.0f32; bins_total];
    let mut ir_r_im = vec![0.0f32; bins_total];
    let mut work_re_l = vec![0.0f32; DCS_CONV_N];
    let mut work_im_l = vec![0.0f32; DCS_CONV_N];
    let mut work_re_r = vec![0.0f32; DCS_CONV_N];
    let mut work_im_r = vec![0.0f32; DCS_CONV_N];
    for p in 0..partitions {
        work_re_l.fill(0.0);
        work_im_l.fill(0.0);
        work_re_r.fill(0.0);
        work_im_r.fill(0.0);
        let start = p * DCS_CONV_HOP;
        work_re_l[..DCS_CONV_HOP].copy_from_slice(&ir_time_l[start..start + DCS_CONV_HOP]);
        work_re_r[..DCS_CONV_HOP].copy_from_slice(&ir_time_r[start..start + DCS_CONV_HOP]);
        dcs_fft(&mut work_re_l, &mut work_im_l, false);
        dcs_fft(&mut work_re_r, &mut work_im_r, false);
        let base = p * DCS_CONV_BINS;
        for bin in 0..DCS_CONV_BINS {
            ir_l_re[base + bin] = work_re_l[bin];
            ir_l_im[base + bin] = work_im_l[bin];
            ir_r_re[base + bin] = work_re_r[bin];
            ir_r_im[base + bin] = work_im_r[bin];
        }
    }
    DcsConvIr {
        key,
        partitions,
        ir_l_re,
        ir_l_im,
        ir_r_re,
        ir_r_im,
        fdl_l_re: vec![0.0; bins_total],
        fdl_l_im: vec![0.0; bins_total],
        fdl_r_re: vec![0.0; bins_total],
        fdl_r_im: vec![0.0; bins_total],
    }
}

#[derive(Debug)]
struct DcsConvolutionState {
    sample_rate: f32,
    ir_key: (usize, u32, u32, u32),
    partitions: usize,
    fdl_write: usize,
    ir_l_re: Vec<f32>,
    ir_l_im: Vec<f32>,
    ir_r_re: Vec<f32>,
    ir_r_im: Vec<f32>,
    fdl_l_re: Vec<f32>,
    fdl_l_im: Vec<f32>,
    fdl_r_re: Vec<f32>,
    fdl_r_im: Vec<f32>,
    work_re_l: Vec<f32>,
    work_im_l: Vec<f32>,
    work_re_r: Vec<f32>,
    work_im_r: Vec<f32>,
    in_spec_l_re: Vec<f32>,
    in_spec_l_im: Vec<f32>,
    in_spec_r_re: Vec<f32>,
    in_spec_r_im: Vec<f32>,
    out_spec_l_re: Vec<f32>,
    out_spec_l_im: Vec<f32>,
    out_spec_r_re: Vec<f32>,
    out_spec_r_im: Vec<f32>,
    in_l: Vec<f32>,
    in_r: Vec<f32>,
    in_count: usize,
    out_block_l: Vec<f32>,
    out_block_r: Vec<f32>,
    out_read: usize,
    overlap_l: Vec<f32>,
    overlap_r: Vec<f32>,
    meter_l: f32,
    meter_r: f32,
}
impl DcsConvolutionState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            ir_key: (usize::MAX, 0, 0, 0),
            partitions: 0,
            fdl_write: 0,
            ir_l_re: Vec::new(),
            ir_l_im: Vec::new(),
            ir_r_re: Vec::new(),
            ir_r_im: Vec::new(),
            fdl_l_re: Vec::new(),
            fdl_l_im: Vec::new(),
            fdl_r_re: Vec::new(),
            fdl_r_im: Vec::new(),
            work_re_l: Vec::new(),
            work_im_l: Vec::new(),
            work_re_r: Vec::new(),
            work_im_r: Vec::new(),
            in_spec_l_re: Vec::new(),
            in_spec_l_im: Vec::new(),
            in_spec_r_re: Vec::new(),
            in_spec_r_im: Vec::new(),
            out_spec_l_re: Vec::new(),
            out_spec_l_im: Vec::new(),
            out_spec_r_re: Vec::new(),
            out_spec_r_im: Vec::new(),
            in_l: Vec::new(),
            in_r: Vec::new(),
            in_count: 0,
            out_block_l: Vec::new(),
            out_block_r: Vec::new(),
            out_read: DCS_CONV_HOP,
            overlap_l: Vec::new(),
            overlap_r: Vec::new(),
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        let sr = sr.max(8000.0);
        self.sample_rate = sr;
        let max_partitions = dcs_conv_max_partitions(sr);
        self.ir_l_re = vec![0.0; max_partitions * DCS_CONV_BINS];
        self.ir_l_im = vec![0.0; max_partitions * DCS_CONV_BINS];
        self.ir_r_re = vec![0.0; max_partitions * DCS_CONV_BINS];
        self.ir_r_im = vec![0.0; max_partitions * DCS_CONV_BINS];
        self.fdl_l_re = vec![0.0; max_partitions * DCS_CONV_BINS];
        self.fdl_l_im = vec![0.0; max_partitions * DCS_CONV_BINS];
        self.fdl_r_re = vec![0.0; max_partitions * DCS_CONV_BINS];
        self.fdl_r_im = vec![0.0; max_partitions * DCS_CONV_BINS];
        self.work_re_l = vec![0.0; DCS_CONV_N];
        self.work_im_l = vec![0.0; DCS_CONV_N];
        self.work_re_r = vec![0.0; DCS_CONV_N];
        self.work_im_r = vec![0.0; DCS_CONV_N];
        self.in_spec_l_re = vec![0.0; DCS_CONV_BINS];
        self.in_spec_l_im = vec![0.0; DCS_CONV_BINS];
        self.in_spec_r_re = vec![0.0; DCS_CONV_BINS];
        self.in_spec_r_im = vec![0.0; DCS_CONV_BINS];
        self.out_spec_l_re = vec![0.0; DCS_CONV_BINS];
        self.out_spec_l_im = vec![0.0; DCS_CONV_BINS];
        self.out_spec_r_re = vec![0.0; DCS_CONV_BINS];
        self.out_spec_r_im = vec![0.0; DCS_CONV_BINS];
        self.in_l = vec![0.0; DCS_CONV_HOP];
        self.in_r = vec![0.0; DCS_CONV_HOP];
        self.in_count = 0;
        self.out_block_l = vec![0.0; DCS_CONV_HOP];
        self.out_block_r = vec![0.0; DCS_CONV_HOP];
        self.out_read = DCS_CONV_HOP;
        self.overlap_l = vec![0.0; DCS_CONV_HOP];
        self.overlap_r = vec![0.0; DCS_CONV_HOP];
        self.partitions = 0;
        self.fdl_write = 0;
        self.ir_key = (usize::MAX, 0, 0, 0);
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
    fn install_ir(&mut self, ir: DcsConvIr) -> DcsConvIr {
        let old = DcsConvIr {
            key: self.ir_key,
            partitions: self.partitions,
            ir_l_re: std::mem::replace(&mut self.ir_l_re, ir.ir_l_re),
            ir_l_im: std::mem::replace(&mut self.ir_l_im, ir.ir_l_im),
            ir_r_re: std::mem::replace(&mut self.ir_r_re, ir.ir_r_re),
            ir_r_im: std::mem::replace(&mut self.ir_r_im, ir.ir_r_im),
            fdl_l_re: std::mem::replace(&mut self.fdl_l_re, ir.fdl_l_re),
            fdl_l_im: std::mem::replace(&mut self.fdl_l_im, ir.fdl_l_im),
            fdl_r_re: std::mem::replace(&mut self.fdl_r_re, ir.fdl_r_re),
            fdl_r_im: std::mem::replace(&mut self.fdl_r_im, ir.fdl_r_im),
        };
        self.ir_key = ir.key;
        self.partitions = ir.partitions;
        self.fdl_write = 0;
        self.in_count = 0;
        self.out_read = DCS_CONV_HOP;
        self.overlap_l.fill(0.0);
        self.overlap_r.fill(0.0);
        old
    }
    fn process_block(&mut self, mix: f32) {
        self.work_re_l.fill(0.0);
        self.work_im_l.fill(0.0);
        self.work_re_r.fill(0.0);
        self.work_im_r.fill(0.0);
        self.work_re_l[..DCS_CONV_HOP].copy_from_slice(&self.in_l);
        self.work_re_r[..DCS_CONV_HOP].copy_from_slice(&self.in_r);
        dcs_fft(&mut self.work_re_l, &mut self.work_im_l, false);
        dcs_fft(&mut self.work_re_r, &mut self.work_im_r, false);
        for bin in 0..DCS_CONV_BINS {
            self.in_spec_l_re[bin] = self.work_re_l[bin];
            self.in_spec_l_im[bin] = self.work_im_l[bin];
            self.in_spec_r_re[bin] = self.work_re_r[bin];
            self.in_spec_r_im[bin] = self.work_im_r[bin];
            self.out_spec_l_re[bin] = 0.0;
            self.out_spec_l_im[bin] = 0.0;
            self.out_spec_r_re[bin] = 0.0;
            self.out_spec_r_im[bin] = 0.0;
        }
        let p_count = self.partitions.max(1);
        for p in 0..p_count {
            let idx = (self.fdl_write + p_count - p) % p_count;
            let fbase = idx * DCS_CONV_BINS;
            let ibase = p * DCS_CONV_BINS;
            for bin in 0..DCS_CONV_BINS {
                let fr = self.fdl_l_re[fbase + bin];
                let fi = self.fdl_l_im[fbase + bin];
                let ir = self.ir_l_re[ibase + bin];
                let ii = self.ir_l_im[ibase + bin];
                self.out_spec_l_re[bin] += fr * ir - fi * ii;
                self.out_spec_l_im[bin] += fr * ii + fi * ir;
                let fr = self.fdl_r_re[fbase + bin];
                let fi = self.fdl_r_im[fbase + bin];
                let ir = self.ir_r_re[ibase + bin];
                let ii = self.ir_r_im[ibase + bin];
                self.out_spec_r_re[bin] += fr * ir - fi * ii;
                self.out_spec_r_im[bin] += fr * ii + fi * ir;
            }
        }
        let wbase = self.fdl_write * DCS_CONV_BINS;
        for bin in 0..DCS_CONV_BINS {
            self.fdl_l_re[wbase + bin] = self.in_spec_l_re[bin];
            self.fdl_l_im[wbase + bin] = self.in_spec_l_im[bin];
            self.fdl_r_re[wbase + bin] = self.in_spec_r_re[bin];
            self.fdl_r_im[wbase + bin] = self.in_spec_r_im[bin];
        }
        self.fdl_write = (self.fdl_write + 1) % p_count;
        for channel in 0..2 {
            let (out_re, out_im) = if channel == 0 {
                (&self.out_spec_l_re, &self.out_spec_l_im)
            } else {
                (&self.out_spec_r_re, &self.out_spec_r_im)
            };
            let (work_re, work_im) = if channel == 0 {
                (&mut self.work_re_l, &mut self.work_im_l)
            } else {
                (&mut self.work_re_r, &mut self.work_im_r)
            };
            for bin in 0..DCS_CONV_BINS {
                work_re[bin] = out_re[bin];
                work_im[bin] = out_im[bin];
            }
            for bin in DCS_CONV_BINS..DCS_CONV_N {
                let mirror = DCS_CONV_N - bin;
                work_re[bin] = work_re[mirror];
                work_im[bin] = -work_im[mirror];
            }
            dcs_fft(work_re, work_im, true);
        }
        for i in 0..DCS_CONV_HOP {
            let wet_l = self.work_re_l[i] + self.overlap_l[i];
            let wet_r = self.work_re_r[i] + self.overlap_r[i];
            self.overlap_l[i] = self.work_re_l[i + DCS_CONV_HOP];
            self.overlap_r[i] = self.work_re_r[i + DCS_CONV_HOP];
            self.out_block_l[i] = wet_l * mix * 0.9;
            self.out_block_r[i] = wet_r * mix * 0.9;
        }
        self.out_read = 0;
        self.in_count = 0;
    }
}
#[derive(Debug)]
struct DcsConvolutionPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcsConvolutionState>,
    ir: Mutex<DcirIrHost>,
    ir_pending: Mutex<Option<DcsConvIr>>,
    ir_retired: Mutex<Option<DcsConvIr>>,
    last_ir_key: Mutex<Option<(u32, usize, u32, u32, u32)>>,
    sample_rate: AtomicU32,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcsConvolutionPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        let params = ParamBank::new(info);
        let key = dcs_conv_key(&params);
        let mut state = DcsConvolutionState::new();
        state.prepare(44_100.0);
        let initial = build_dcs_conv_ir(44_100.0, key);
        let _ = state.install_ir(initial);
        let mut ir = DcirIrHost::new();
        ir.restore(info.id, 44_100.0);
        Self {
            info,
            params,
            state: Mutex::new(state),
            ir: Mutex::new(ir),
            ir_pending: Mutex::new(None),
            ir_retired: Mutex::new(None),
            last_ir_key: Mutex::new(Some((44_100.0f32.to_bits(), key.0, key.1, key.2, key.3))),
            sample_rate: AtomicU32::new(44_100.0f32.to_bits()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DcsConvolutionPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(6).round() < 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let mix = self.params.get(4).clamp(0.0, 100.0) / 100.0;
        let output = 10.0f32.powf(self.params.get(5) / 20.0);
        if self.params.get(7).round() >= 0.5 {
            let mut host = lock(&self.ir);
            if host.ready() {
                let frames = left.len().min(right.len());
                for index in 0..frames {
                    let dry_l = left[index];
                    let dry_r = right[index];
                    let (wet_l, wet_r) = host.process(dry_l, dry_r, sr);
                    let out_l = (dry_l * (1.0 - mix) + wet_l * mix) * output;
                    let out_r = (dry_r * (1.0 - mix) + wet_r * mix) * output;
                    left[index] = out_l;
                    right[index] = out_r;
                    state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
                    state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
                }
                self.meter_l
                    .store(state.meter_l.to_bits(), Ordering::Relaxed);
                self.meter_r
                    .store(state.meter_r.to_bits(), Ordering::Relaxed);
                return;
            }
        }
        let key = dcs_conv_key(&self.params);
        if state.ir_key != key {
            if let Ok(mut pending) = self.ir_pending.try_lock() {
                if let Some(ir) = pending.take() {
                    let old = state.install_ir(ir);
                    if let Ok(mut retired) = self.ir_retired.try_lock() {
                        *retired = Some(old);
                    }
                }
            }
        }
        let frames = left.len().min(right.len());
        if state.partitions == 0 {
            for index in 0..frames {
                let out_l = left[index] * output;
                let out_r = right[index] * output;
                left[index] = out_l;
                right[index] = out_r;
                state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
                state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
            }
            self.meter_l
                .store(state.meter_l.to_bits(), Ordering::Relaxed);
            self.meter_r
                .store(state.meter_r.to_bits(), Ordering::Relaxed);
            return;
        }
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            let (wet_l, wet_r) = if state.out_read < DCS_CONV_HOP {
                let idx = state.out_read;
                state.out_read += 1;
                (state.out_block_l[idx], state.out_block_r[idx])
            } else {
                (0.0, 0.0)
            };
            let pos = state.in_count;
            state.in_l[pos] = dry_l;
            state.in_r[pos] = dry_r;
            state.in_count += 1;
            if state.in_count >= DCS_CONV_HOP {
                state.process_block(mix);
            }
            let out_l = (dry_l * (1.0 - mix) + wet_l) * output;
            let out_r = (dry_r * (1.0 - mix) + wet_r) * output;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
    fn load_ir_file(&self, path: &str) -> Result<String, String> {
        let sr = lock(&self.state).sample_rate.max(8000.0);
        let mut host = lock(&self.ir);
        let name = host.load_wav(path, sr)?;
        save_ir_path(self.info.id, path);
        Ok(name)
    }
    fn ir_name(&self) -> String {
        lock(&self.ir).name.clone()
    }
    fn parameters_changed(&self) {
        let key = dcs_conv_key(&self.params);
        let sr = f32::from_bits(self.sample_rate.load(Ordering::Relaxed)).max(8000.0);
        let stamp = (sr.to_bits(), key.0, key.1, key.2, key.3);
        {
            let mut last = lock(&self.last_ir_key);
            if *last == Some(stamp) {
                return;
            }
            *last = Some(stamp);
        }
        let ir = build_dcs_conv_ir(sr, key);
        *lock(&self.ir_pending) = Some(ir);
        if let Ok(mut retired) = self.ir_retired.lock() {
            *retired = None;
        }
    }
    fn after_prepare(&self, sample_rate: f32) {
        let sr = sample_rate.max(8000.0);
        self.sample_rate.store(sr.to_bits(), Ordering::Relaxed);
        let key = dcs_conv_key(&self.params);
        let ir = build_dcs_conv_ir(sr, key);
        let old = {
            let mut state = lock(&self.state);
            state.install_ir(ir)
        };
        drop(old);
        *lock(&self.ir_pending) = None;
        if let Some(retired) = lock(&self.ir_retired).take() {
            drop(retired);
        }
        *lock(&self.last_ir_key) = Some((sr.to_bits(), key.0, key.1, key.2, key.3));
    }
}

// ---- DCS PitchFix ----

#[derive(Debug)]
struct DcsPitchFixState {
    sample_rate: f32,
    shifter: DcsPitchShifter,
    detect_ring: Vec<f32>,
    detect_write: usize,
    since_detect: usize,
    scratch: Vec<f32>,
    decimated: Vec<f32>,
    target_ratio: f32,
    ratio: f32,
    formant_l: Biquad,
    formant_r: Biquad,
    meter_l: f32,
    meter_r: f32,
}
impl DcsPitchFixState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            shifter: DcsPitchShifter::new(),
            detect_ring: vec![0.0; 2048],
            detect_write: 0,
            since_detect: 0,
            scratch: vec![0.0; 1024],
            decimated: vec![0.0; 512],
            target_ratio: 1.0,
            ratio: 1.0,
            formant_l: Biquad::default(),
            formant_r: Biquad::default(),
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        self.shifter.prepare();
        self.detect_ring.fill(0.0);
        self.detect_write = 0;
        self.since_detect = 0;
        self.target_ratio = 1.0;
        self.ratio = 1.0;
        self.formant_l = Biquad::default();
        self.formant_r = Biquad::default();
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
    fn detect_pitch(&mut self, key: usize, scale: usize) -> f32 {
        let len = self.detect_ring.len();
        for i in 0..1024 {
            let idx = (self.detect_write + len - 1024 + i) % len;
            self.scratch[i] = self.detect_ring[idx];
        }
        let mean = self.scratch.iter().sum::<f32>() / 1024.0;
        let mut rms = 0.0f32;
        for value in self.scratch.iter_mut() {
            *value -= mean;
            rms += *value * *value;
        }
        rms = (rms / 1024.0).sqrt();
        if rms < 0.004 {
            return 1.0;
        }
        for i in 0..512 {
            self.decimated[i] = (self.scratch[i * 2] + self.scratch[i * 2 + 1]) * 0.5;
        }
        let sr_half = self.sample_rate * 0.5;
        let min_lag = (sr_half / 900.0).floor().max(12.0) as usize;
        let max_lag = (sr_half / 70.0).ceil().min(340.0) as usize;
        let mut best_lag = 0usize;
        let mut best_corr = 0.0f32;
        let n = self.decimated.len();
        for lag in min_lag..=max_lag.min(n / 2) {
            let mut sum = 0.0f32;
            let mut energy = 0.0f32;
            for i in 0..n - lag {
                sum += self.decimated[i] * self.decimated[i + lag];
                energy += self.decimated[i + lag] * self.decimated[i + lag];
            }
            if energy <= 1e-9 {
                continue;
            }
            let corr = sum / energy.sqrt();
            if corr > best_corr {
                best_corr = corr;
                best_lag = lag;
            }
        }
        if best_lag == 0 || best_corr < 0.35 {
            return 1.0;
        }
        let f0 = sr_half / best_lag as f32;
        let midi = 69.0 + 12.0 * (f0 / 440.0).log2();
        let rounded = midi.round() as i32;
        let allowed = |note: i32| -> bool {
            if scale == 2 {
                return true;
            }
            let class = note.rem_euclid(12);
            let rel = (class - key as i32).rem_euclid(12);
            if scale == 0 {
                matches!(rel, 0 | 2 | 4 | 5 | 7 | 9 | 11)
            } else {
                matches!(rel, 0 | 2 | 3 | 5 | 7 | 8 | 10)
            }
        };
        let mut target_note = rounded;
        let mut best_offset = 99i32;
        for offset in -6..=6 {
            if allowed(rounded + offset) && offset.abs() < best_offset {
                best_offset = offset.abs();
                target_note = rounded + offset;
            }
        }
        let semitones = (target_note as f32 - midi).clamp(-3.0, 3.0);
        (2.0f32).powf(semitones / 12.0).clamp(0.84, 1.19)
    }
}
#[derive(Debug)]
struct DcsPitchFixPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcsPitchFixState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcsPitchFixPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DcsPitchFixState::new()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DcsPitchFixPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(5).round() < 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let key = self.params.get(0).round().clamp(0.0, 11.0) as usize;
        let scale = self.params.get(1).round().clamp(0.0, 2.0) as usize;
        let retune = self.params.get(2).clamp(0.0, 100.0);
        let formant = self.params.get(3).clamp(0.0, 100.0) / 100.0;
        let output = 10.0f32.powf(self.params.get(4) / 20.0);
        let retune_ms = 200.0 - retune / 100.0 * 185.0;
        let smooth = 1.0 - time_coeff(retune_ms, sr);
        let formant_db = (1.0 - state.ratio) * 12.0 * formant;
        let formant_coeffs = peaking_coeffs(sr, 1200.0, formant_db, 0.7);
        state.formant_l.set_coeffs(formant_coeffs);
        state.formant_r.set_coeffs(formant_coeffs);
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let l = left[index];
            let r = right[index];
            let pos = state.detect_write;
            state.detect_ring[pos] = (l + r) * 0.5;
            state.detect_write = (pos + 1) % state.detect_ring.len();
            state.since_detect += 1;
            if state.since_detect >= 512 {
                state.since_detect -= 512;
                state.target_ratio = state.detect_pitch(key, scale);
            }
            state.ratio += smooth * (state.target_ratio - state.ratio);
            let ratio = state.ratio;
            let (mut out_l, mut out_r) = state.shifter.process(l, r, ratio);
            out_l = state.formant_l.process(out_l) * output;
            out_r = state.formant_r.process(out_r) * output;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCS Shimmer ----

#[derive(Debug)]
struct DcsShimmerState {
    sample_rate: f32,
    combs_l: Vec<CombLine>,
    combs_r: Vec<CombLine>,
    ap_l: Vec<AllpassLine>,
    ap_r: Vec<AllpassLine>,
    shifter: DcsPitchShifter,
    shifted_feedback: f32,
    meter_l: f32,
    meter_r: f32,
}
impl DcsShimmerState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            combs_l: Vec::new(),
            combs_r: Vec::new(),
            ap_l: Vec::new(),
            ap_r: Vec::new(),
            shifter: DcsPitchShifter::new(),
            shifted_feedback: 0.0,
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        let sr = sr.max(8000.0);
        self.sample_rate = sr;
        let scale = sr / 44_100.0;
        let comb_max = ((1699.0 * scale * 1.2) as usize + 64).max(128);
        let ap_max = ((347.0 * scale * 1.2) as usize + 64).max(64);
        self.combs_l = (0..8).map(|_| CombLine::new(comb_max)).collect();
        self.combs_r = (0..8).map(|_| CombLine::new(comb_max)).collect();
        self.ap_l = (0..4).map(|_| AllpassLine::new(ap_max)).collect();
        self.ap_r = (0..4).map(|_| AllpassLine::new(ap_max)).collect();
        self.shifter.prepare();
        self.shifted_feedback = 0.0;
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct DcsShimmerPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcsShimmerState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcsShimmerPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        let mut state = DcsShimmerState::new();
        state.prepare(44_100.0);
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(state),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DcsShimmerPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(7).round() < 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        if state.combs_l.is_empty() {
            state.prepare(sr);
        }
        let interval = self.params.get(0).round().clamp(0.0, 3.0) as usize;
        let pitch_ratio = match interval {
            0 => 2.0,
            1 => 1.5,
            2 => 3.0,
            _ => 4.0,
        };
        let shimmer = self.params.get(1).clamp(0.0, 100.0) / 100.0;
        let freeze = self.params.get(2).round() >= 0.5;
        let size = self.params.get(3).clamp(0.3, 6.0);
        let tone = self.params.get(4).clamp(0.0, 100.0);
        let mix = self.params.get(5).clamp(0.0, 100.0) / 100.0;
        let output = 10.0f32.powf(self.params.get(6) / 20.0);
        let scale = sr / 44_100.0;
        let comb_delays: [usize; 8] =
            std::array::from_fn(|i| ((PLATE_COMB_BASE[i] as f32 * scale) as usize).max(2));
        let ap_delays: [usize; 4] =
            std::array::from_fn(|i| ((PLATE_ALLPASS_BASE[i] as f32 * scale) as usize).max(2));
        let spread = ((PLATE_SPREAD as f32 * scale) as usize).max(1);
        let feedbacks: [f32; 8] = std::array::from_fn(|i| {
            if freeze {
                0.998
            } else {
                let delay = comb_delays[i] as f32;
                (-6.907_755 * delay / (size * sr)).exp().clamp(0.0, 0.985)
            }
        });
        let damping = (1.0 - tone / 100.0).clamp(0.0, 1.0) * 0.8;
        let input_gain = if freeze { 0.0 } else { 1.0 };
        // Soft-limit the comb bank so its resonant peaks cannot grow without
        // bound. The old fixed feedback path multiplied the already-resonant
        // wet signal by 0.6 * shimmer and fed it back through the pitch
        // shifter, so the loop gain exceeded unity and peaked loudly after a
        // few seconds (especially with Freeze). Saturation keeps the loop
        // signal bounded while staying transparent at normal levels.
        const WET_GAIN: f32 = 0.18;
        let shimmer_feedback = shimmer * 0.6;
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            let mono =
                (dry_l + dry_r) * 0.5 * input_gain + state.shifted_feedback * shimmer_feedback;
            let mut wet_l = 0.0f32;
            let mut wet_r = 0.0f32;
            for (i, comb) in state.combs_l.iter_mut().enumerate() {
                wet_l += comb.process(mono, comb_delays[i], feedbacks[i], damping);
            }
            for (i, comb) in state.combs_r.iter_mut().enumerate() {
                wet_r += comb.process(mono, comb_delays[i] + spread, feedbacks[i], damping);
            }
            for (i, ap) in state.ap_l.iter_mut().enumerate() {
                wet_l = ap.process(wet_l, ap_delays[i]);
            }
            for (i, ap) in state.ap_r.iter_mut().enumerate() {
                wet_r = ap.process(wet_r, ap_delays[i] + spread / 2);
            }
            let wet_l = (wet_l * WET_GAIN).tanh();
            let wet_r = (wet_r * WET_GAIN).tanh();
            let (shifted_l, shifted_r) = state.shifter.process(wet_l, wet_r, pitch_ratio);
            state.shifted_feedback = ((shifted_l + shifted_r) * 0.5).clamp(-1.0, 1.0);
            let out_l = (dry_l * (1.0 - mix) + wet_l * mix) * output;
            let out_r = (dry_r * (1.0 - mix) + wet_r * mix) * output;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCS Vocoder ----

const DCS_VOCODER_MAX_BANDS: usize = 24;

#[derive(Debug)]
struct DcsVocoderState {
    sample_rate: f32,
    mod_filters: Vec<Biquad>,
    car_l_filters: Vec<Biquad>,
    car_r_filters: Vec<Biquad>,
    env: Vec<f32>,
    phase_l: f32,
    phase_r: f32,
    noise: u32,
    meter_l: f32,
    meter_r: f32,
}
impl DcsVocoderState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            mod_filters: vec![Biquad::default(); DCS_VOCODER_MAX_BANDS],
            car_l_filters: vec![Biquad::default(); DCS_VOCODER_MAX_BANDS],
            car_r_filters: vec![Biquad::default(); DCS_VOCODER_MAX_BANDS],
            env: vec![0.0; DCS_VOCODER_MAX_BANDS],
            phase_l: 0.0,
            phase_r: 0.0,
            noise: 0x1234_5678,
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        for filter in self
            .mod_filters
            .iter_mut()
            .chain(self.car_l_filters.iter_mut())
            .chain(self.car_r_filters.iter_mut())
        {
            *filter = Biquad::default();
        }
        self.env.fill(0.0);
        self.phase_l = 0.0;
        self.phase_r = 0.0;
        self.noise = 0x1234_5678;
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct DcsVocoderPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcsVocoderState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcsVocoderPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DcsVocoderState::new()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
    fn process_impl(&self, left: &mut [f32], right: &mut [f32], sidechain: Option<&[f32]>) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(6).round() < 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let carrier_mode = self.params.get(0).round().clamp(0.0, 3.0) as usize;
        let bands: usize = match self.params.get(1).round().clamp(0.0, 2.0) as usize {
            0 => 8,
            1 => 16,
            _ => 24,
        };
        let attack = time_coeff(self.params.get(2), sr);
        let release = time_coeff(self.params.get(3), sr);
        let mix = self.params.get(4).clamp(0.0, 100.0) / 100.0;
        let output = 10.0f32.powf(self.params.get(5) / 20.0);
        for band in 0..bands {
            let t = band as f32 / (bands.saturating_sub(1).max(1)) as f32;
            let freq = 100.0f32 * (8000.0f32 / 100.0f32).powf(t);
            let coeffs = bandpass_coeffs(sr, freq, 4.0);
            state.mod_filters[band].set_coeffs(coeffs);
            state.car_l_filters[band].set_coeffs(coeffs);
            state.car_r_filters[band].set_coeffs(coeffs);
        }
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            let (mod_in, car_l_in, car_r_in) = match carrier_mode {
                0 => {
                    state.phase_l += 110.0 / sr;
                    if state.phase_l >= 1.0 {
                        state.phase_l -= 1.0;
                    }
                    state.phase_r += 110.7 / sr;
                    if state.phase_r >= 1.0 {
                        state.phase_r -= 1.0;
                    }
                    (
                        (dry_l + dry_r) * 0.5,
                        (state.phase_l * 2.0 - 1.0) * 0.5,
                        (state.phase_r * 2.0 - 1.0) * 0.5,
                    )
                }
                1 => {
                    let nl = dcs_rand(&mut state.noise) * 0.35;
                    let nr = dcs_rand(&mut state.noise) * 0.35;
                    ((dry_l + dry_r) * 0.5, nl, nr)
                }
                2 => (dry_l, dry_r, dry_r),
                _ => {
                    let sc = sidechain
                        .and_then(|slice| slice.get(index).copied())
                        .unwrap_or(0.0);
                    ((dry_l + dry_r) * 0.5, sc, sc)
                }
            };
            let mut wet_l = 0.0f32;
            let mut wet_r = 0.0f32;
            for band in 0..bands {
                let mod_band = state.mod_filters[band].process(mod_in);
                let peak = mod_band.abs();
                let coeff = if peak > state.env[band] {
                    attack
                } else {
                    release
                };
                state.env[band] = peak + coeff * (state.env[band] - peak);
                let cl = state.car_l_filters[band].process(car_l_in);
                let cr = state.car_r_filters[band].process(car_r_in);
                wet_l += cl * state.env[band];
                wet_r += cr * state.env[band];
            }
            wet_l *= 2.0;
            wet_r *= 2.0;
            let out_l = (dry_l * (1.0 - mix) + wet_l * mix) * output;
            let out_r = (dry_r * (1.0 - mix) + wet_r * mix) * output;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
}
impl InsertPlugin for DcsVocoderPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        self.process_impl(left, right, None);
    }
    fn process_with_sidechain(
        &self,
        left: &mut [f32],
        right: &mut [f32],
        sidechain: Option<&[f32]>,
    ) {
        self.process_impl(left, right, sidechain);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCS RingMod ----

#[derive(Debug)]
struct DcsRingModState {
    sample_rate: f32,
    phase: f32,
    meter_l: f32,
    meter_r: f32,
}
impl DcsRingModState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            phase: 0.0,
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        self.phase = 0.0;
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct DcsRingModPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcsRingModState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcsRingModPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DcsRingModState::new()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DcsRingModPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(4).round() < 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let freq = self.params.get(0).clamp(20.0, 4000.0);
        let mix = self.params.get(1).clamp(0.0, 100.0) / 100.0;
        let waveform = self.params.get(2).round().clamp(0.0, 2.0) as usize;
        let output = 10.0f32.powf(self.params.get(3) / 20.0);
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let phase = state.phase;
            let carrier = match waveform {
                1 => {
                    if phase < 0.5 {
                        1.0
                    } else {
                        -1.0
                    }
                }
                2 => 1.0 - 4.0 * (phase - 0.5).abs(),
                _ => (std::f32::consts::TAU * phase).sin(),
            };
            state.phase += freq / sr;
            if state.phase >= 1.0 {
                state.phase -= state.phase.floor();
            }
            let l = left[index];
            let r = right[index];
            let out_l = (l * (1.0 - mix) + l * carrier * mix) * output;
            let out_r = (r * (1.0 - mix) + r * carrier * mix) * output;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCS Loudness ----

#[derive(Debug)]
struct DcsLoudnessState {
    sample_rate: f32,
    hp_l: Biquad,
    hp_r: Biquad,
    shelf_l: Biquad,
    shelf_r: Biquad,
    prev_l: f32,
    prev_r: f32,
    short_ms: f32,
    integrated_energy: f64,
    integrated_frames: u64,
    true_peak: f32,
    meter_l: f32,
    meter_r: f32,
}
impl DcsLoudnessState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            hp_l: Biquad::default(),
            hp_r: Biquad::default(),
            shelf_l: Biquad::default(),
            shelf_r: Biquad::default(),
            prev_l: 0.0,
            prev_r: 0.0,
            short_ms: 0.0,
            integrated_energy: 0.0,
            integrated_frames: 0,
            true_peak: 0.0,
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        self.hp_l = Biquad::default();
        self.hp_r = Biquad::default();
        self.shelf_l = Biquad::default();
        self.shelf_r = Biquad::default();
        self.prev_l = 0.0;
        self.prev_r = 0.0;
        self.short_ms = 0.0;
        self.integrated_energy = 0.0;
        self.integrated_frames = 0;
        self.true_peak = 0.0;
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct DcsLoudnessPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcsLoudnessState>,
    short_lufs: AtomicU32,
    integrated_lufs: AtomicU32,
    true_peak_db: AtomicU32,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcsLoudnessPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        let neg100 = (-100.0f32).to_bits();
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DcsLoudnessState::new()),
            short_lufs: AtomicU32::new(neg100),
            integrated_lufs: AtomicU32::new(neg100),
            true_peak_db: AtomicU32::new(neg100),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DcsLoudnessPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(1).round() < 0.5 {
            state.short_ms = 0.0;
            state.integrated_energy = 0.0;
            state.integrated_frames = 0;
            state.true_peak = 0.0;
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            let neg100 = (-100.0f32).to_bits();
            self.short_lufs.store(neg100, Ordering::Relaxed);
            self.integrated_lufs.store(neg100, Ordering::Relaxed);
            self.true_peak_db.store(neg100, Ordering::Relaxed);
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let hp = highpass_coeffs(sr, 60.0, 0.5);
        let shelf = high_shelf_coeffs(sr, 1500.0, 4.0);
        state.hp_l.set_coeffs(hp);
        state.hp_r.set_coeffs(hp);
        state.shelf_l.set_coeffs(shelf);
        state.shelf_r.set_coeffs(shelf);
        let frames = left.len().min(right.len());
        let mut energy = 0.0f64;
        let mut block_peak = 0.0f32;
        for index in 0..frames {
            let l = left[index];
            let r = right[index];
            let hp_l = state.hp_l.process(l);
            let kl = state.shelf_l.process(hp_l);
            let hp_r = state.hp_r.process(r);
            let kr = state.shelf_r.process(hp_r);
            energy += (kl as f64) * (kl as f64) + (kr as f64) * (kr as f64);
            let mut peak = l.abs().max(r.abs());
            for phase in 1..=3 {
                let t = phase as f32 / 4.0;
                let il = state.prev_l + (l - state.prev_l) * t;
                let ir = state.prev_r + (r - state.prev_r) * t;
                peak = peak.max(il.abs()).max(ir.abs());
            }
            state.prev_l = l;
            state.prev_r = r;
            block_peak = block_peak.max(peak);
            state.meter_l = (state.meter_l * 0.9995).max(l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(r.abs());
        }
        if frames > 0 {
            let mean_ms = (energy / frames as f64) as f32;
            let coeff = 1.0 - (-(frames as f32) / (sr * 0.4)).exp();
            state.short_ms += coeff * (mean_ms - state.short_ms);
            state.integrated_energy += energy;
            state.integrated_frames += frames as u64;
            state.true_peak = (state.true_peak * 0.9995).max(block_peak);
            let short = if state.short_ms > 1e-12 {
                -0.691 + 10.0 * state.short_ms.log10()
            } else {
                -100.0
            };
            let integrated_ms =
                (state.integrated_energy / state.integrated_frames.max(1) as f64) as f32;
            let integrated = if integrated_ms > 1e-12 {
                -0.691 + 10.0 * integrated_ms.log10()
            } else {
                -100.0
            };
            let peak_db = if state.true_peak > 1e-9 {
                20.0 * state.true_peak.log10()
            } else {
                -100.0
            };
            self.short_lufs.store(short.to_bits(), Ordering::Relaxed);
            self.integrated_lufs
                .store(integrated.to_bits(), Ordering::Relaxed);
            self.true_peak_db
                .store(peak_db.to_bits(), Ordering::Relaxed);
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
    fn loudness(&self) -> (f32, f32, f32) {
        (
            f32::from_bits(self.short_lufs.load(Ordering::Relaxed)),
            f32::from_bits(self.integrated_lufs.load(Ordering::Relaxed)),
            f32::from_bits(self.true_peak_db.load(Ordering::Relaxed)),
        )
    }
}

// ---------------------------------------------------------------------------
// DCS Studio Pack 4 processors
// ---------------------------------------------------------------------------

fn dcs_scale_allowed(note: i32, key: usize, scale: usize) -> bool {
    if scale == 2 {
        return true;
    }
    let class = note.rem_euclid(12);
    let rel = (class - key as i32).rem_euclid(12);
    if scale == 0 {
        matches!(rel, 0 | 2 | 4 | 5 | 7 | 9 | 11)
    } else {
        matches!(rel, 0 | 2 | 3 | 5 | 7 | 8 | 10)
    }
}

fn dcs_quantize_note(midi: f32, key: usize, scale: usize) -> i32 {
    let rounded = midi.round() as i32;
    let mut best = rounded;
    let mut best_offset = 99i32;
    for offset in -6..=6 {
        if dcs_scale_allowed(rounded + offset, key, scale) && offset.abs() < best_offset {
            best_offset = offset.abs();
            best = rounded + offset;
        }
    }
    best
}

fn dcs_harmony_target(midi: f32, key: usize, scale: usize, mode: usize) -> f32 {
    if mode == 0 {
        return midi;
    }
    let base = dcs_quantize_note(midi, key, scale);
    if scale == 2 {
        let semis = match mode {
            1 => -4.0,
            2 => 4.0,
            3 => -7.0,
            4 => 7.0,
            _ => 12.0,
        };
        return base as f32 + semis;
    }
    let steps: i32 = match mode {
        1 => -2,
        2 => 2,
        3 => -4,
        4 => 4,
        _ => 7,
    };
    let dir = if steps > 0 { 1 } else { -1 };
    let mut remaining = steps;
    let mut note = base;
    let mut guard = 0;
    while remaining != 0 && guard < 64 {
        guard += 1;
        note += dir;
        if dcs_scale_allowed(note, key, scale) {
            remaining -= dir;
        }
    }
    note as f32
}

#[derive(Debug)]
struct DcsHarmonizerState {
    sample_rate: f32,
    detect_ring: Vec<f32>,
    detect_write: usize,
    since_detect: usize,
    scratch: Vec<f32>,
    decimated: Vec<f32>,
    voice1: DcsPitchShifter,
    voice2: DcsPitchShifter,
    ratio1: f32,
    ratio2: f32,
    target1: f32,
    target2: f32,
    formant_l: Biquad,
    formant_r: Biquad,
    meter_l: f32,
    meter_r: f32,
}
impl DcsHarmonizerState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            detect_ring: vec![0.0; 2048],
            detect_write: 0,
            since_detect: 0,
            scratch: vec![0.0; 1024],
            decimated: vec![0.0; 512],
            voice1: DcsPitchShifter::new(),
            voice2: DcsPitchShifter::new(),
            ratio1: 1.0,
            ratio2: 1.0,
            target1: 1.0,
            target2: 1.0,
            formant_l: Biquad::default(),
            formant_r: Biquad::default(),
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        self.detect_ring.fill(0.0);
        self.detect_write = 0;
        self.since_detect = 0;
        self.voice1.prepare();
        self.voice2.prepare();
        self.ratio1 = 1.0;
        self.ratio2 = 1.0;
        self.target1 = 1.0;
        self.target2 = 1.0;
        self.formant_l = Biquad::default();
        self.formant_r = Biquad::default();
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
    fn detect_midi(&mut self) -> Option<f32> {
        let len = self.detect_ring.len();
        for i in 0..1024 {
            let idx = (self.detect_write + len - 1024 + i) % len;
            self.scratch[i] = self.detect_ring[idx];
        }
        let mean = self.scratch.iter().sum::<f32>() / 1024.0;
        let mut rms = 0.0f32;
        for value in self.scratch.iter_mut() {
            *value -= mean;
            rms += *value * *value;
        }
        rms = (rms / 1024.0).sqrt();
        if rms < 0.004 {
            return None;
        }
        for i in 0..512 {
            self.decimated[i] = (self.scratch[i * 2] + self.scratch[i * 2 + 1]) * 0.5;
        }
        let sr_half = self.sample_rate * 0.5;
        let min_lag = (sr_half / 900.0).floor().max(12.0) as usize;
        let max_lag = (sr_half / 70.0).ceil().min(340.0) as usize;
        let n = self.decimated.len();
        let mut best_lag = 0usize;
        let mut best_corr = 0.0f32;
        for lag in min_lag..=max_lag.min(n / 2) {
            let mut sum = 0.0f32;
            let mut energy = 0.0f32;
            for i in 0..n - lag {
                sum += self.decimated[i] * self.decimated[i + lag];
                energy += self.decimated[i + lag] * self.decimated[i + lag];
            }
            if energy <= 1e-9 {
                continue;
            }
            let corr = sum / energy.sqrt();
            if corr > best_corr {
                best_corr = corr;
                best_lag = lag;
            }
        }
        if best_lag == 0 || best_corr < 0.35 {
            return None;
        }
        let f0 = sr_half / best_lag as f32;
        Some(69.0 + 12.0 * (f0 / 440.0).log2())
    }
}
#[derive(Debug)]
struct DcsHarmonizerPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcsHarmonizerState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcsHarmonizerPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DcsHarmonizerState::new()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DcsHarmonizerPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(8).round() < 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            state.ratio1 = 1.0;
            state.ratio2 = 1.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let key = self.params.get(0).round().clamp(0.0, 11.0) as usize;
        let scale = self.params.get(1).round().clamp(0.0, 2.0) as usize;
        let voice1 = self.params.get(2).round().clamp(0.0, 5.0) as usize;
        let voice2 = self.params.get(3).round().clamp(0.0, 5.0) as usize;
        let formant = self.params.get(4).clamp(0.0, 100.0) / 100.0;
        let spread = self.params.get(5).clamp(0.0, 100.0) / 100.0;
        let mix = self.params.get(6).clamp(0.0, 100.0) / 100.0;
        let output = 10.0f32.powf(self.params.get(7) / 20.0);
        let smooth = 1.0 - time_coeff(25.0, sr);
        let pan1 = -spread * 0.75;
        let pan2 = spread * 0.75;
        let pan_gains = |pan: f32| -> (f32, f32) {
            let gl = (1.0 - pan * 0.5).clamp(0.0, 1.5);
            let gr = (1.0 + pan * 0.5).clamp(0.0, 1.5);
            (gl, gr)
        };
        let (v1_gl, v1_gr) = pan_gains(pan1);
        let (v2_gl, v2_gr) = pan_gains(pan2);
        let active1 = voice1 > 0;
        let active2 = voice2 > 0;
        let mut ratio_avg = 1.0f32;
        let mut active_count = 0.0f32;
        if active1 {
            ratio_avg += state.ratio1;
            active_count += 1.0;
        }
        if active2 {
            ratio_avg += state.ratio2;
            active_count += 1.0;
        }
        if active_count > 0.0 {
            ratio_avg /= active_count;
        }
        let formant_db = (1.0 - ratio_avg) * 12.0 * formant;
        let formant_coeffs = peaking_coeffs(sr, 1200.0, formant_db, 0.7);
        state.formant_l.set_coeffs(formant_coeffs);
        state.formant_r.set_coeffs(formant_coeffs);
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            let pos = state.detect_write;
            state.detect_ring[pos] = (dry_l + dry_r) * 0.5;
            state.detect_write = (pos + 1) % state.detect_ring.len();
            state.since_detect += 1;
            if state.since_detect >= 512 {
                state.since_detect -= 512;
                if let Some(midi) = state.detect_midi() {
                    if active1 {
                        let target = dcs_harmony_target(midi, key, scale, voice1);
                        state.target1 = 2.0f32.powf((target - midi) / 12.0).clamp(0.5, 2.0);
                    } else {
                        state.target1 = 1.0;
                    }
                    if active2 {
                        let target = dcs_harmony_target(midi, key, scale, voice2);
                        state.target2 = 2.0f32.powf((target - midi) / 12.0).clamp(0.5, 2.0);
                    } else {
                        state.target2 = 1.0;
                    }
                } else {
                    state.target1 = 1.0;
                    state.target2 = 1.0;
                }
            }
            state.ratio1 += smooth * (state.target1 - state.ratio1);
            state.ratio2 += smooth * (state.target2 - state.ratio2);
            let ratio1 = state.ratio1;
            let ratio2 = state.ratio2;
            let (s1l, s1r) = state.voice1.process(dry_l, dry_r, ratio1);
            let (s2l, s2r) = state.voice2.process(dry_l, dry_r, ratio2);
            let mut wet_l = 0.0f32;
            let mut wet_r = 0.0f32;
            if active1 {
                wet_l += s1l * v1_gl * 0.7;
                wet_r += s1r * v1_gr * 0.7;
            }
            if active2 {
                wet_l += s2l * v2_gl * 0.7;
                wet_r += s2r * v2_gr * 0.7;
            }
            let wet_l = state.formant_l.process(wet_l);
            let wet_r = state.formant_r.process(wet_r);
            let out_l = (dry_l * (1.0 - mix) + wet_l * mix) * output;
            let out_r = (dry_r * (1.0 - mix) + wet_r * mix) * output;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCS Vocal Rider ----

#[derive(Debug)]
struct DcsVocalRiderState {
    sample_rate: f32,
    env: f32,
    gain_db: f32,
    meter_l: f32,
    meter_r: f32,
}
impl DcsVocalRiderState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            env: 0.0,
            gain_db: 0.0,
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        self.env = 0.0;
        self.gain_db = 0.0;
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct DcsVocalRiderPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcsVocalRiderState>,
    gain: AtomicU32,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcsVocalRiderPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DcsVocalRiderState::new()),
            gain: AtomicU32::new(0.0f32.to_bits()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DcsVocalRiderPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(5).round() < 0.5 {
            state.env = 0.0;
            state.gain_db = 0.0;
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.gain.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let target = self.params.get(0).clamp(-30.0, 0.0);
        let speed = self.params.get(1).clamp(0.0, 100.0);
        let max_gain = self.params.get(2).clamp(0.0, 24.0);
        let gate = self.params.get(3).clamp(-80.0, -20.0);
        let output = 10.0f32.powf(self.params.get(4) / 20.0);
        let env_coeff = 1.0 - time_coeff(60.0, sr);
        let tau_ms = 450.0 - speed / 100.0 * 430.0;
        let gain_coeff = 1.0 - time_coeff(tau_ms, sr);
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let l = left[index];
            let r = right[index];
            let detector = (l.abs() + r.abs()) * 0.5;
            state.env += env_coeff * (detector - state.env);
            let env_db = 20.0 * state.env.max(1e-6).log10();
            let desired = if env_db < gate {
                0.0
            } else {
                (target - env_db).clamp(-max_gain, max_gain)
            };
            state.gain_db += gain_coeff * (desired - state.gain_db);
            let gain = 10.0f32.powf(state.gain_db / 20.0);
            let out_l = l * gain * output;
            let out_r = r * gain * output;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.gain.store(state.gain_db.to_bits(), Ordering::Relaxed);
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
    fn rider_gain(&self) -> f32 {
        f32::from_bits(self.gain.load(Ordering::Relaxed))
    }
}

// ---- DCS DePlosive ----

#[derive(Debug)]
struct DcsDePlosiveState {
    sample_rate: f32,
    lp_l: Biquad,
    lp_r: Biquad,
    env: f32,
    gr: f32,
    meter_l: f32,
    meter_r: f32,
}
impl DcsDePlosiveState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            lp_l: Biquad::default(),
            lp_r: Biquad::default(),
            env: 0.0,
            gr: 0.0,
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        self.lp_l = Biquad::default();
        self.lp_r = Biquad::default();
        self.env = 0.0;
        self.gr = 0.0;
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct DcsDePlosivePlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcsDePlosiveState>,
    reduction: AtomicU32,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcsDePlosivePlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DcsDePlosiveState::new()),
            reduction: AtomicU32::new(0.0f32.to_bits()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DcsDePlosivePlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(5).round() < 0.5 {
            state.env = 0.0;
            state.gr = 0.0;
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.reduction.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let freq = self.params.get(0).clamp(40.0, 250.0);
        let threshold = self.params.get(1).clamp(-60.0, -6.0);
        let depth = self.params.get(2).clamp(0.0, 100.0) / 100.0;
        let q = self.params.get(3).clamp(0.3, 3.0);
        let output = 10.0f32.powf(self.params.get(4) / 20.0);
        let coeffs = lowpass_coeffs(sr, freq, q);
        state.lp_l.set_coeffs(coeffs);
        state.lp_r.set_coeffs(coeffs);
        let attack = 1.0 - time_coeff(1.5, sr);
        let release = 1.0 - time_coeff(80.0, sr);
        let mut max_gr = 0.0f32;
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let l = left[index];
            let r = right[index];
            let low_l = state.lp_l.process(l);
            let low_r = state.lp_r.process(r);
            let low_mono = (low_l + low_r) * 0.5;
            let level = low_mono.abs();
            let env_coeff = if level > state.env { attack } else { release };
            state.env += env_coeff * (level - state.env);
            let env_db = 20.0 * state.env.max(1e-6).log10();
            let over = env_db - threshold;
            let target_gr = if over > 0.0 {
                (over / 12.0).clamp(0.0, 1.0) * depth
            } else {
                0.0
            };
            let gr_coeff = if target_gr > state.gr {
                attack
            } else {
                release
            };
            state.gr += gr_coeff * (target_gr - state.gr);
            let low_gain = 1.0 - state.gr;
            let out_l = ((l - low_l) + low_l * low_gain) * output;
            let out_r = ((r - low_r) + low_r * low_gain) * output;
            left[index] = out_l;
            right[index] = out_r;
            max_gr = max_gr.max(state.gr);
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.reduction.store(max_gr.to_bits(), Ordering::Relaxed);
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
    fn meter(&self) -> f32 {
        f32::from_bits(self.reduction.load(Ordering::Relaxed))
    }
}

// ---- DCS Ensemble ----

fn dcs_read_fractional(buf: &[f32], write: usize, delay: f32) -> f32 {
    let len = buf.len() as f32;
    let pos = (write as f32 - delay).rem_euclid(len);
    let i0 = pos.floor() as usize % buf.len();
    let i1 = (i0 + 1) % buf.len();
    let frac = pos - pos.floor();
    buf[i0] * (1.0 - frac) + buf[i1] * frac
}

#[derive(Debug)]
struct DcsEnsembleState {
    sample_rate: f32,
    buf_l: Vec<f32>,
    buf_r: Vec<f32>,
    write: usize,
    phase: f32,
    lp_l: Biquad,
    lp_r: Biquad,
    meter_l: f32,
    meter_r: f32,
}
impl DcsEnsembleState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            buf_l: Vec::new(),
            buf_r: Vec::new(),
            write: 0,
            phase: 0.0,
            lp_l: Biquad::default(),
            lp_r: Biquad::default(),
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        let sr = sr.max(8000.0);
        self.sample_rate = sr;
        let len = ((0.06 * sr) as usize).max(1024);
        self.buf_l = vec![0.0; len];
        self.buf_r = vec![0.0; len];
        self.write = 0;
        self.phase = 0.0;
        self.lp_l = Biquad::default();
        self.lp_r = Biquad::default();
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct DcsEnsemblePlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcsEnsembleState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcsEnsemblePlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DcsEnsembleState::new()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DcsEnsemblePlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(7).round() < 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        if state.buf_l.is_empty() {
            state.prepare(sr);
        }
        let rate = self.params.get(0).clamp(0.05, 5.0);
        let depth = self.params.get(1).clamp(0.0, 100.0) / 100.0;
        let voices = match self.params.get(2).round().clamp(0.0, 3.0) as usize {
            0 => 2,
            1 => 4,
            2 => 6,
            _ => 8,
        };
        let width = self.params.get(3).clamp(0.0, 100.0) / 100.0;
        let tone = self.params.get(4).clamp(0.0, 100.0) / 100.0;
        let mix = self.params.get(5).clamp(0.0, 100.0) / 100.0;
        let output = 10.0f32.powf(self.params.get(6) / 20.0);
        let base = 0.012 * sr;
        let depth_samples = 0.008 * sr * depth;
        let tone_freq = 800.0 * (16_000.0f32 / 800.0).powf(tone);
        let tone_coeffs = lowpass_coeffs(sr, tone_freq.min(sr * 0.45), 0.707);
        state.lp_l.set_coeffs(tone_coeffs);
        state.lp_r.set_coeffs(tone_coeffs);
        let len = state.buf_l.len();
        let phase_step = std::f32::consts::TAU * rate / sr;
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            let write = state.write;
            state.buf_l[write] = dry_l;
            state.buf_r[write] = dry_r;
            let mut wet_l = 0.0f32;
            let mut wet_r = 0.0f32;
            for v in 0..voices {
                let vf = v as f32;
                let offset = vf * std::f32::consts::TAU / voices as f32;
                let p = state.phase * (1.0 + vf * 0.055) + offset;
                let delay_l = base + depth_samples * (0.5 + 0.5 * p.sin());
                let p_r = p + width * std::f32::consts::FRAC_PI_2 + offset * 0.5;
                let delay_r = base + depth_samples * (0.5 + 0.5 * p_r.sin());
                wet_l += dcs_read_fractional(&state.buf_l, write, delay_l);
                wet_r += dcs_read_fractional(&state.buf_r, write, delay_r);
            }
            let inv = 1.0 / voices as f32;
            wet_l *= inv;
            wet_r *= inv;
            let wet_l = state.lp_l.process(wet_l);
            let wet_r = state.lp_r.process(wet_r);
            let out_l = (dry_l * (1.0 - mix) + wet_l * mix) * output;
            let out_r = (dry_r * (1.0 - mix) + wet_r * mix) * output;
            left[index] = out_l;
            right[index] = out_r;
            state.write = (write + 1) % len;
            state.phase += phase_step;
            if state.phase >= std::f32::consts::TAU {
                state.phase -= std::f32::consts::TAU;
            }
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCS Stereo Delay ----

#[derive(Debug)]
struct DcsStereoDelayState {
    sample_rate: f32,
    buf_l: Vec<f32>,
    buf_r: Vec<f32>,
    write: usize,
    phase: f32,
    hp_l: Biquad,
    hp_r: Biquad,
    lp_l: Biquad,
    lp_r: Biquad,
    meter_l: f32,
    meter_r: f32,
}
impl DcsStereoDelayState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            buf_l: Vec::new(),
            buf_r: Vec::new(),
            write: 0,
            phase: 0.0,
            hp_l: Biquad::default(),
            hp_r: Biquad::default(),
            lp_l: Biquad::default(),
            lp_r: Biquad::default(),
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        let sr = sr.max(8000.0);
        self.sample_rate = sr;
        let len = ((1.2 * sr) as usize).max(2048);
        self.buf_l = vec![0.0; len];
        self.buf_r = vec![0.0; len];
        self.write = 0;
        self.phase = 0.0;
        self.hp_l = Biquad::default();
        self.hp_r = Biquad::default();
        self.lp_l = Biquad::default();
        self.lp_r = Biquad::default();
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct DcsStereoDelayPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcsStereoDelayState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcsStereoDelayPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DcsStereoDelayState::new()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DcsStereoDelayPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(9).round() < 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        if state.buf_l.is_empty() {
            state.prepare(sr);
        }
        let time_l = self.params.get(0).clamp(20.0, 1000.0) * 0.001 * sr;
        let time_r = self.params.get(1).clamp(20.0, 1000.0) * 0.001 * sr;
        let feedback = self.params.get(2).clamp(0.0, 95.0) / 100.0;
        let cross = self.params.get(3).clamp(0.0, 100.0) / 100.0;
        let low_cut = self.params.get(4).clamp(20.0, 1000.0);
        let high_cut = self.params.get(5).clamp(1000.0, 16000.0);
        let mod_amount = self.params.get(6).clamp(0.0, 100.0) / 100.0;
        let mix = self.params.get(7).clamp(0.0, 100.0) / 100.0;
        let output = 10.0f32.powf(self.params.get(8) / 20.0);
        let hp = highpass_coeffs(sr, low_cut, 0.707);
        let lp = lowpass_coeffs(sr, high_cut.min(sr * 0.45), 0.707);
        state.hp_l.set_coeffs(hp);
        state.hp_r.set_coeffs(hp);
        state.lp_l.set_coeffs(lp);
        state.lp_r.set_coeffs(lp);
        let mod_depth = 0.004 * sr * mod_amount;
        let len = state.buf_l.len();
        let phase_step = std::f32::consts::TAU * 0.2 / sr;
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            let write = state.write;
            let mod_l = (state.phase.sin() * 0.5 + 0.5) * mod_depth;
            let mod_r = ((state.phase + std::f32::consts::FRAC_PI_2).sin() * 0.5 + 0.5) * mod_depth;
            let d_l = dcs_read_fractional(&state.buf_l, write, time_l + mod_l);
            let d_r = dcs_read_fractional(&state.buf_r, write, time_r + mod_r);
            let fb_in_l = d_l * (1.0 - cross) + d_r * cross;
            let fb_in_r = d_r * (1.0 - cross) + d_l * cross;
            let hp_l = state.hp_l.process(fb_in_l);
            let hp_r = state.hp_r.process(fb_in_r);
            let fb_l = state.lp_l.process(hp_l) * feedback;
            let fb_r = state.lp_r.process(hp_r) * feedback;
            state.buf_l[write] = dry_l + fb_l;
            state.buf_r[write] = dry_r + fb_r;
            let out_l = (dry_l * (1.0 - mix) + d_l * mix) * output;
            let out_r = (dry_r * (1.0 - mix) + d_r * mix) * output;
            left[index] = out_l;
            right[index] = out_r;
            state.write = (write + 1) % len;
            state.phase += phase_step;
            if state.phase >= std::f32::consts::TAU {
                state.phase -= std::f32::consts::TAU;
            }
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCS Stereo Imager ----

#[derive(Debug)]
struct DcsImagerState {
    sample_rate: f32,
    m_low: Biquad,
    m_rest: Biquad,
    s_bass: Biquad,
    s_low: Biquad,
    s_rest: Biquad,
    meter_l: f32,
    meter_r: f32,
}
impl DcsImagerState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            m_low: Biquad::default(),
            m_rest: Biquad::default(),
            s_bass: Biquad::default(),
            s_low: Biquad::default(),
            s_rest: Biquad::default(),
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        self.m_low = Biquad::default();
        self.m_rest = Biquad::default();
        self.s_bass = Biquad::default();
        self.s_low = Biquad::default();
        self.s_rest = Biquad::default();
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct DcsImagerPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcsImagerState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcsImagerPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DcsImagerState::new()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DcsImagerPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(5).round() < 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let low_width = self.params.get(0).clamp(0.0, 200.0) / 100.0;
        let mid_width = self.params.get(1).clamp(0.0, 200.0) / 100.0;
        let high_width = self.params.get(2).clamp(0.0, 200.0) / 100.0;
        let bass_mono = self.params.get(3).clamp(20.0, 500.0);
        let output = 10.0f32.powf(self.params.get(4) / 20.0);
        let low_coeffs = lowpass_coeffs(sr, 250.0, 0.707);
        let high_coeffs = lowpass_coeffs(sr, 3500.0, 0.707);
        let bass_coeffs = highpass_coeffs(sr, bass_mono, 0.707);
        state.m_low.set_coeffs(low_coeffs);
        state.m_rest.set_coeffs(high_coeffs);
        state.s_bass.set_coeffs(bass_coeffs);
        state.s_low.set_coeffs(low_coeffs);
        state.s_rest.set_coeffs(high_coeffs);
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let l = left[index];
            let r = right[index];
            let m = (l + r) * 0.5;
            let s = (l - r) * 0.5;
            let s_hp = state.s_bass.process(s);
            let m_low = state.m_low.process(m);
            let m_rest = m - m_low;
            let m_mid = state.m_rest.process(m_rest);
            let m_high = m_rest - m_mid;
            let s_low = state.s_low.process(s_hp);
            let s_rest = s_hp - s_low;
            let s_mid = state.s_rest.process(s_rest);
            let s_high = s_rest - s_mid;
            let m_out = m_low + m_mid + m_high;
            let s_out = s_low * low_width + s_mid * mid_width + s_high * high_width;
            let out_l = (m_out + s_out) * output;
            let out_r = (m_out - s_out) * output;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---------------------------------------------------------------------------
// DCGP Guitar Pedal Pack 1 processors
// ---------------------------------------------------------------------------

#[inline]
fn dcgp_os_factor(mode: f32) -> usize {
    match mode.round() as i32 {
        1 => 2,
        2 => 4,
        _ => 1,
    }
}

#[inline]
fn dcgp_level_gain(level: f32) -> f32 {
    (level.clamp(0.0, 100.0) / 100.0).powf(1.25) * 2.0
}

// ---- DCGP Overdrive ----

#[derive(Debug)]
struct DcgpOverdriveState {
    sample_rate: f32,
    prev_l: f32,
    prev_r: f32,
    hp_l: Biquad,
    hp_r: Biquad,
    pre_lp_l: Biquad,
    pre_lp_r: Biquad,
    dc_l: Biquad,
    dc_r: Biquad,
    tone_l: Biquad,
    tone_r: Biquad,
    lp_l: f32,
    lp_r: f32,
    meter_l: f32,
    meter_r: f32,
}
impl DcgpOverdriveState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            prev_l: 0.0,
            prev_r: 0.0,
            hp_l: Biquad::default(),
            hp_r: Biquad::default(),
            pre_lp_l: Biquad::default(),
            pre_lp_r: Biquad::default(),
            dc_l: Biquad::default(),
            dc_r: Biquad::default(),
            tone_l: Biquad::default(),
            tone_r: Biquad::default(),
            lp_l: 0.0,
            lp_r: 0.0,
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        self.prev_l = 0.0;
        self.prev_r = 0.0;
        self.hp_l = Biquad::default();
        self.hp_r = Biquad::default();
        self.pre_lp_l = Biquad::default();
        self.pre_lp_r = Biquad::default();
        self.dc_l = Biquad::default();
        self.dc_r = Biquad::default();
        self.tone_l = Biquad::default();
        self.tone_r = Biquad::default();
        self.lp_l = 0.0;
        self.lp_r = 0.0;
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct DcgpOverdrivePlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcgpOverdriveState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcgpOverdrivePlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DcgpOverdriveState::new()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DcgpOverdrivePlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(5).round() < 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            state.lp_l = 0.0;
            state.lp_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let factor = dcgp_os_factor(self.params.get(4));
        let sr_os = sr * factor as f32;
        let input_gain = 10.0f32.powf(self.params.get(0) / 20.0);
        let drive = (self.params.get(1).clamp(0.0, 100.0) / 100.0).powf(1.4);
        let drive_gain = 1.0 + drive * 45.0;
        let tone = self.params.get(2).clamp(0.0, 100.0) / 100.0;
        let level_gain = dcgp_level_gain(self.params.get(3));
        let tone_cut = (600.0f32 * 10.0f32.powf(tone)).min(sr_os * 0.45);
        let hp = highpass_coeffs(sr_os, 720.0, 0.707);
        let pre_lp = lowpass_coeffs(sr_os, 3500.0, 0.707);
        let dc = highpass_coeffs(sr_os, 25.0, 0.707);
        let tone_lp = lowpass_coeffs(sr_os, tone_cut, 0.707);
        state.hp_l.set_coeffs(hp);
        state.hp_r.set_coeffs(hp);
        state.pre_lp_l.set_coeffs(pre_lp);
        state.pre_lp_r.set_coeffs(pre_lp);
        state.dc_l.set_coeffs(dc);
        state.dc_r.set_coeffs(dc);
        state.tone_l.set_coeffs(tone_lp);
        state.tone_r.set_coeffs(tone_lp);
        let lp_coeff = 1.0 - (-std::f32::consts::TAU * (sr * 0.42) / sr).exp();
        let shape = |x: f32| -> f32 {
            let g = x * drive_gain;
            let y = if g >= 0.0 {
                (g * 1.12).tanh() / 1.12
            } else {
                g.tanh()
            };
            y + 0.08 * (g * g) / (1.0 + g.abs())
        };
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            let prev_l = state.prev_l;
            let prev_r = state.prev_r;
            let mut acc_l = 0.0f32;
            let mut acc_r = 0.0f32;
            for sub in 1..=factor {
                let t = sub as f32 / factor as f32;
                let il = if factor == 1 {
                    dry_l
                } else {
                    prev_l + (dry_l - prev_l) * t
                };
                let ir = if factor == 1 {
                    dry_r
                } else {
                    prev_r + (dry_r - prev_r) * t
                };
                let hl = state.hp_l.process(il * input_gain);
                let hr = state.hp_r.process(ir * input_gain);
                let pl = state.pre_lp_l.process(hl);
                let pr = state.pre_lp_r.process(hr);
                let sl = state.dc_l.process(shape(pl));
                let sr_ = state.dc_r.process(shape(pr));
                acc_l += state.tone_l.process(sl);
                acc_r += state.tone_r.process(sr_);
            }
            state.prev_l = dry_l;
            state.prev_r = dry_r;
            let wet_l = acc_l / factor as f32;
            let wet_r = acc_r / factor as f32;
            state.lp_l += lp_coeff * (wet_l - state.lp_l);
            state.lp_r += lp_coeff * (wet_r - state.lp_r);
            let out_l = state.lp_l * level_gain;
            let out_r = state.lp_r * level_gain;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCGP Distortion ----

#[derive(Debug)]
struct DcgpDistortionState {
    sample_rate: f32,
    prev_l: f32,
    prev_r: f32,
    pre_hp_l: Biquad,
    pre_hp_r: Biquad,
    post_hp_l: Biquad,
    post_hp_r: Biquad,
    tone_l: Biquad,
    tone_r: Biquad,
    lp_l: f32,
    lp_r: f32,
    meter_l: f32,
    meter_r: f32,
}
impl DcgpDistortionState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            prev_l: 0.0,
            prev_r: 0.0,
            pre_hp_l: Biquad::default(),
            pre_hp_r: Biquad::default(),
            post_hp_l: Biquad::default(),
            post_hp_r: Biquad::default(),
            tone_l: Biquad::default(),
            tone_r: Biquad::default(),
            lp_l: 0.0,
            lp_r: 0.0,
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        self.prev_l = 0.0;
        self.prev_r = 0.0;
        self.pre_hp_l = Biquad::default();
        self.pre_hp_r = Biquad::default();
        self.post_hp_l = Biquad::default();
        self.post_hp_r = Biquad::default();
        self.tone_l = Biquad::default();
        self.tone_r = Biquad::default();
        self.lp_l = 0.0;
        self.lp_r = 0.0;
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct DcgpDistortionPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcgpDistortionState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcgpDistortionPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DcgpDistortionState::new()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DcgpDistortionPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(5).round() < 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            state.lp_l = 0.0;
            state.lp_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let factor = dcgp_os_factor(self.params.get(4));
        let sr_os = sr * factor as f32;
        let input_gain = 10.0f32.powf(self.params.get(0) / 20.0);
        let drive = (self.params.get(1).clamp(0.0, 100.0) / 100.0).powf(1.5);
        let drive_gain = 1.0 + drive * 160.0;
        let filter = self.params.get(2).clamp(0.0, 100.0) / 100.0;
        let level_gain = dcgp_level_gain(self.params.get(3));
        let filter_cut = (400.0f32 * 30.0f32.powf(filter)).min(sr_os * 0.45);
        let pre_hp = highpass_coeffs(sr_os, 70.0, 0.707);
        let post_hp = highpass_coeffs(sr_os, 28.0, 0.707);
        let tone_lp = lowpass_coeffs(sr_os, filter_cut, 0.707);
        state.pre_hp_l.set_coeffs(pre_hp);
        state.pre_hp_r.set_coeffs(pre_hp);
        state.post_hp_l.set_coeffs(post_hp);
        state.post_hp_r.set_coeffs(post_hp);
        state.tone_l.set_coeffs(tone_lp);
        state.tone_r.set_coeffs(tone_lp);
        let lp_coeff = 1.0 - (-std::f32::consts::TAU * (sr * 0.42) / sr).exp();
        let shape = |x: f32| -> f32 {
            let g = x * drive_gain;
            let soft = g.tanh();
            let hard = if g >= 0.0 {
                (g * 0.9).clamp(-1.0, 1.0)
            } else {
                (g * 0.75).clamp(-1.0, 1.0)
            };
            0.35 * soft + 0.65 * hard
        };
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            let prev_l = state.prev_l;
            let prev_r = state.prev_r;
            let mut acc_l = 0.0f32;
            let mut acc_r = 0.0f32;
            for sub in 1..=factor {
                let t = sub as f32 / factor as f32;
                let il = if factor == 1 {
                    dry_l
                } else {
                    prev_l + (dry_l - prev_l) * t
                };
                let ir = if factor == 1 {
                    dry_r
                } else {
                    prev_r + (dry_r - prev_r) * t
                };
                let hl = state.pre_hp_l.process(il * input_gain);
                let hr = state.pre_hp_r.process(ir * input_gain);
                let dl = state.post_hp_l.process(shape(hl));
                let dr = state.post_hp_r.process(shape(hr));
                acc_l += state.tone_l.process(dl);
                acc_r += state.tone_r.process(dr);
            }
            state.prev_l = dry_l;
            state.prev_r = dry_r;
            let wet_l = acc_l / factor as f32;
            let wet_r = acc_r / factor as f32;
            state.lp_l += lp_coeff * (wet_l - state.lp_l);
            state.lp_r += lp_coeff * (wet_r - state.lp_r);
            let out_l = state.lp_l * level_gain;
            let out_r = state.lp_r * level_gain;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCGP Fuzz ----

#[derive(Debug)]
struct DcgpFuzzState {
    sample_rate: f32,
    prev_l: f32,
    prev_r: f32,
    pre_hp_l: Biquad,
    pre_hp_r: Biquad,
    dc_l: Biquad,
    dc_r: Biquad,
    low_l: Biquad,
    low_r: Biquad,
    high_l: Biquad,
    high_r: Biquad,
    lp_l: f32,
    lp_r: f32,
    meter_l: f32,
    meter_r: f32,
}
impl DcgpFuzzState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            prev_l: 0.0,
            prev_r: 0.0,
            pre_hp_l: Biquad::default(),
            pre_hp_r: Biquad::default(),
            dc_l: Biquad::default(),
            dc_r: Biquad::default(),
            low_l: Biquad::default(),
            low_r: Biquad::default(),
            high_l: Biquad::default(),
            high_r: Biquad::default(),
            lp_l: 0.0,
            lp_r: 0.0,
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        self.prev_l = 0.0;
        self.prev_r = 0.0;
        self.pre_hp_l = Biquad::default();
        self.pre_hp_r = Biquad::default();
        self.dc_l = Biquad::default();
        self.dc_r = Biquad::default();
        self.low_l = Biquad::default();
        self.low_r = Biquad::default();
        self.high_l = Biquad::default();
        self.high_r = Biquad::default();
        self.lp_l = 0.0;
        self.lp_r = 0.0;
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct DcgpFuzzPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcgpFuzzState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcgpFuzzPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DcgpFuzzState::new()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DcgpFuzzPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(5).round() < 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            state.lp_l = 0.0;
            state.lp_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let factor = dcgp_os_factor(self.params.get(4));
        let sr_os = sr * factor as f32;
        let input_gain = 10.0f32.powf(self.params.get(0) / 20.0);
        let sustain = (self.params.get(1).clamp(0.0, 100.0) / 100.0).powf(1.5);
        let fuzz_gain = 1.0 + sustain * 260.0;
        let tone = self.params.get(2).clamp(0.0, 100.0) / 100.0;
        let level_gain = dcgp_level_gain(self.params.get(3));
        let pre_hp = highpass_coeffs(sr_os, 80.0, 0.707);
        let dc = highpass_coeffs(sr_os, 25.0, 0.707);
        let low_c = lowpass_coeffs(sr_os, 500.0, 0.707);
        let high_c = highpass_coeffs(sr_os, 1500.0, 0.707);
        state.pre_hp_l.set_coeffs(pre_hp);
        state.pre_hp_r.set_coeffs(pre_hp);
        state.dc_l.set_coeffs(dc);
        state.dc_r.set_coeffs(dc);
        state.low_l.set_coeffs(low_c);
        state.low_r.set_coeffs(low_c);
        state.high_l.set_coeffs(high_c);
        state.high_r.set_coeffs(high_c);
        let lp_coeff = 1.0 - (-std::f32::consts::TAU * (sr * 0.42) / sr).exp();
        let stage1 = |x: f32| -> f32 {
            let g = x * fuzz_gain;
            if g >= 0.0 {
                (g * 1.2).tanh()
            } else {
                (g * 0.9).tanh()
            }
        };
        let stage2 = |x: f32| -> f32 {
            let g = x * 2.4;
            if g >= 0.0 {
                g.min(1.0)
            } else {
                (g * 0.82).max(-1.0)
            }
        };
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            let prev_l = state.prev_l;
            let prev_r = state.prev_r;
            let mut acc_l = 0.0f32;
            let mut acc_r = 0.0f32;
            for sub in 1..=factor {
                let t = sub as f32 / factor as f32;
                let il = if factor == 1 {
                    dry_l
                } else {
                    prev_l + (dry_l - prev_l) * t
                };
                let ir = if factor == 1 {
                    dry_r
                } else {
                    prev_r + (dry_r - prev_r) * t
                };
                let hl = state.pre_hp_l.process(il * input_gain);
                let hr = state.pre_hp_r.process(ir * input_gain);
                let s1l = stage1(hl);
                let s1r = stage1(hr);
                let s2l = state.dc_l.process(stage2(s1l));
                let s2r = state.dc_r.process(stage2(s1r));
                let low_l = state.low_l.process(s2l);
                let low_r = state.low_r.process(s2r);
                let high_l = state.high_l.process(s2l);
                let high_r = state.high_r.process(s2r);
                let mixed_l = (low_l * (1.0 - tone) + high_l * tone) * 1.35;
                let mixed_r = (low_r * (1.0 - tone) + high_r * tone) * 1.35;
                acc_l += mixed_l;
                acc_r += mixed_r;
            }
            state.prev_l = dry_l;
            state.prev_r = dry_r;
            let wet_l = acc_l / factor as f32;
            let wet_r = acc_r / factor as f32;
            state.lp_l += lp_coeff * (wet_l - state.lp_l);
            state.lp_r += lp_coeff * (wet_r - state.lp_r);
            let out_l = state.lp_l * level_gain;
            let out_r = state.lp_r * level_gain;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCGP Boost ----

#[derive(Debug)]
struct DcgpBoostState {
    sample_rate: f32,
    low_l: Biquad,
    low_r: Biquad,
    high_l: Biquad,
    high_r: Biquad,
    meter_l: f32,
    meter_r: f32,
}
impl DcgpBoostState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            low_l: Biquad::default(),
            low_r: Biquad::default(),
            high_l: Biquad::default(),
            high_r: Biquad::default(),
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        self.low_l = Biquad::default();
        self.low_r = Biquad::default();
        self.high_l = Biquad::default();
        self.high_r = Biquad::default();
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct DcgpBoostPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcgpBoostState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcgpBoostPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DcgpBoostState::new()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DcgpBoostPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(5).round() < 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let input_gain = 10.0f32.powf(self.params.get(0) / 20.0);
        let boost_gain = 10.0f32.powf(self.params.get(1).clamp(0.0, 24.0) / 20.0);
        let tone = self.params.get(2).clamp(0.0, 100.0) / 100.0;
        let treble_mode = self.params.get(3).round() >= 0.5;
        let output_gain = 10.0f32.powf(self.params.get(4) / 20.0);
        let low_c = lowpass_coeffs(sr, 700.0, 0.707);
        let high_c = highpass_coeffs(sr, 700.0, 0.707);
        state.low_l.set_coeffs(low_c);
        state.low_r.set_coeffs(low_c);
        state.high_l.set_coeffs(high_c);
        state.high_r.set_coeffs(high_c);
        let high_tone_gain = 0.4 + tone * 1.6;
        let low_boost = 1.0 + (boost_gain - 1.0) * 0.12;
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let l = left[index] * input_gain;
            let r = right[index] * input_gain;
            let low_l = state.low_l.process(l);
            let low_r = state.low_r.process(r);
            let high_l = state.high_l.process(l);
            let high_r = state.high_r.process(r);
            let (wet_l, wet_r) = if treble_mode {
                (
                    high_l * high_tone_gain * boost_gain + low_l * low_boost,
                    high_r * high_tone_gain * boost_gain + low_r * low_boost,
                )
            } else {
                (
                    (low_l + high_l * high_tone_gain) * boost_gain,
                    (low_r + high_r * high_tone_gain) * boost_gain,
                )
            };
            let out_l = wet_l.tanh() * output_gain;
            let out_r = wet_r.tanh() * output_gain;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCGP Compressor ----

#[derive(Debug)]
struct DcgpCompressorState {
    sample_rate: f32,
    env: f32,
    gain_db: f32,
    tone_l: Biquad,
    tone_r: Biquad,
    meter_l: f32,
    meter_r: f32,
}
impl DcgpCompressorState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            env: 0.0,
            gain_db: 0.0,
            tone_l: Biquad::default(),
            tone_r: Biquad::default(),
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        self.env = 0.0;
        self.gain_db = 0.0;
        self.tone_l = Biquad::default();
        self.tone_r = Biquad::default();
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct DcgpCompressorPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcgpCompressorState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcgpCompressorPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DcgpCompressorState::new()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DcgpCompressorPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(5).round() < 0.5 {
            state.env = 0.0;
            state.gain_db = 0.0;
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let input_gain = 10.0f32.powf(self.params.get(0) / 20.0);
        let sustain = self.params.get(1).clamp(0.0, 100.0) / 100.0;
        let ratio = 2.0 + sustain * 10.0;
        let threshold = -18.0 - sustain * 12.0;
        let auto_makeup_db = sustain * 8.0;
        let attack_ms = self.params.get(2).clamp(1.0, 50.0);
        let release_ms = 120.0f32;
        let level_gain = dcgp_level_gain(self.params.get(3));
        let tone = self.params.get(4).clamp(0.0, 100.0) / 100.0;
        let tone_cut = (1000.0f32 * 12.0f32.powf(tone)).min(sr * 0.45);
        let tone_c = lowpass_coeffs(sr, tone_cut, 0.707);
        state.tone_l.set_coeffs(tone_c);
        state.tone_r.set_coeffs(tone_c);
        let attack_env = 1.0 - time_coeff(attack_ms, sr);
        let release_env = 1.0 - time_coeff(release_ms, sr);
        let attack_gr = 1.0 - time_coeff(attack_ms, sr);
        let release_gr = 1.0 - time_coeff(release_ms, sr);
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let dry_l = left[index] * input_gain;
            let dry_r = right[index] * input_gain;
            let detector = dry_l.abs().max(dry_r.abs());
            let env_coeff = if detector > state.env {
                attack_env
            } else {
                release_env
            };
            state.env += env_coeff * (detector - state.env);
            let env_db = 20.0 * state.env.max(1e-6).log10();
            let over = env_db - threshold;
            let target_gr = if over > 0.0 {
                -over * (1.0 - 1.0 / ratio)
            } else {
                0.0
            };
            let gr_coeff = if target_gr < state.gain_db {
                attack_gr
            } else {
                release_gr
            };
            state.gain_db += gr_coeff * (target_gr - state.gain_db);
            let gain = 10.0f32.powf((state.gain_db + auto_makeup_db) / 20.0) * level_gain;
            let out_l = state.tone_l.process(dry_l) * gain;
            let out_r = state.tone_r.process(dry_r) * gain;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCGP Noise Gate ----

#[derive(Debug)]
struct DcgpGateState {
    sample_rate: f32,
    env: f32,
    gain: f32,
    open: bool,
    meter_l: f32,
    meter_r: f32,
}
impl DcgpGateState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            env: 0.0,
            gain: 1.0,
            open: true,
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        self.env = 0.0;
        self.gain = 1.0;
        self.open = true;
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct DcgpGatePlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcgpGateState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcgpGatePlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DcgpGateState::new()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DcgpGatePlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(4).round() < 0.5 {
            state.env = 0.0;
            state.gain = 1.0;
            state.open = true;
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let threshold = self.params.get(0).clamp(-70.0, -10.0);
        let decay_ms = self.params.get(1).clamp(10.0, 500.0);
        let range_db = self.params.get(2).clamp(-80.0, 0.0);
        let output_gain = 10.0f32.powf(self.params.get(3) / 20.0);
        let closed_gain = 10.0f32.powf(range_db / 20.0);
        let env_attack = 1.0 - time_coeff(1.0, sr);
        let env_release = 1.0 - time_coeff(50.0, sr);
        let open_coeff = 1.0 - time_coeff(2.0, sr);
        let close_coeff = 1.0 - time_coeff(decay_ms, sr);
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            let detector = dry_l.abs().max(dry_r.abs());
            let env_coeff = if detector > state.env {
                env_attack
            } else {
                env_release
            };
            state.env += env_coeff * (detector - state.env);
            let env_db = 20.0 * state.env.max(1e-6).log10();
            if env_db > threshold + 2.0 {
                state.open = true;
            } else if env_db < threshold - 2.0 {
                state.open = false;
            }
            let target = if state.open { 1.0 } else { closed_gain };
            let gain_coeff = if target > state.gain {
                open_coeff
            } else {
                close_coeff
            };
            state.gain += gain_coeff * (target - state.gain);
            let out_l = dry_l * state.gain * output_gain;
            let out_r = dry_r * state.gain * output_gain;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---------------------------------------------------------------------------
// DCGP Guitar Pedal Pack 2 processors
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default)]
struct DcgpAllpass {
    x1: f32,
    y1: f32,
}
impl DcgpAllpass {
    #[inline]
    fn process(&mut self, x: f32, a: f32) -> f32 {
        let y = -a * x + self.x1 + a * self.y1;
        self.x1 = x;
        self.y1 = y;
        y
    }
    fn reset(&mut self) {
        self.x1 = 0.0;
        self.y1 = 0.0;
    }
}

// ---- DCGP Chorus ----

#[derive(Debug)]
struct DcgpChorusState {
    sample_rate: f32,
    buf_l: Vec<f32>,
    buf_r: Vec<f32>,
    write: usize,
    phase: f32,
    meter_l: f32,
    meter_r: f32,
}
impl DcgpChorusState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            buf_l: Vec::new(),
            buf_r: Vec::new(),
            write: 0,
            phase: 0.0,
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        let sr = sr.max(8000.0);
        self.sample_rate = sr;
        let len = ((0.06 * sr) as usize).max(1024);
        self.buf_l = vec![0.0; len];
        self.buf_r = vec![0.0; len];
        self.write = 0;
        self.phase = 0.0;
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct DcgpChorusPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcgpChorusState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcgpChorusPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DcgpChorusState::new()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DcgpChorusPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(4).round() < 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        if state.buf_l.is_empty() {
            state.prepare(sr);
        }
        let rate = self.params.get(0).clamp(0.1, 5.0);
        let depth = self.params.get(1).clamp(0.0, 100.0) / 100.0;
        let mix = self.params.get(2).clamp(0.0, 100.0) / 100.0;
        let level_gain = dcgp_level_gain(self.params.get(3));
        let base = 0.012 * sr;
        let depth_samples = 0.008 * sr * depth;
        let phase_step = std::f32::consts::TAU * rate / sr;
        let len = state.buf_l.len();
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            let write = state.write;
            state.buf_l[write] = dry_l;
            state.buf_r[write] = dry_r;
            let phase_l = state.phase;
            let phase_r = state.phase + std::f32::consts::FRAC_PI_2;
            let delay_l = base + depth_samples * (0.5 + 0.5 * phase_l.sin());
            let delay_r = base + depth_samples * (0.5 + 0.5 * phase_r.sin());
            let wet_l = dcs_read_fractional(&state.buf_l, write, delay_l);
            let wet_r = dcs_read_fractional(&state.buf_r, write, delay_r);
            let out_l = (dry_l * (1.0 - mix) + wet_l * mix) * level_gain;
            let out_r = (dry_r * (1.0 - mix) + wet_r * mix) * level_gain;
            left[index] = out_l;
            right[index] = out_r;
            state.write = (write + 1) % len;
            state.phase += phase_step;
            if state.phase >= std::f32::consts::TAU {
                state.phase -= std::f32::consts::TAU;
            }
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCGP Flanger ----

#[derive(Debug)]
struct DcgpFlangerState {
    sample_rate: f32,
    buf_l: Vec<f32>,
    buf_r: Vec<f32>,
    write: usize,
    phase: f32,
    meter_l: f32,
    meter_r: f32,
}
impl DcgpFlangerState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            buf_l: Vec::new(),
            buf_r: Vec::new(),
            write: 0,
            phase: 0.0,
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        let sr = sr.max(8000.0);
        self.sample_rate = sr;
        let len = ((0.02 * sr) as usize).max(1024);
        self.buf_l = vec![0.0; len];
        self.buf_r = vec![0.0; len];
        self.write = 0;
        self.phase = 0.0;
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct DcgpFlangerPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcgpFlangerState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcgpFlangerPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DcgpFlangerState::new()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DcgpFlangerPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(5).round() < 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        if state.buf_l.is_empty() {
            state.prepare(sr);
        }
        let rate = self.params.get(0).clamp(0.05, 5.0);
        let depth = self.params.get(1).clamp(0.0, 100.0) / 100.0;
        let feedback = self.params.get(2).clamp(-95.0, 95.0) / 100.0;
        let mix = self.params.get(3).clamp(0.0, 100.0) / 100.0;
        let level_gain = dcgp_level_gain(self.params.get(4));
        let base = 0.0008 * sr;
        let depth_samples = 0.007 * sr * depth;
        let phase_step = std::f32::consts::TAU * rate / sr;
        let len = state.buf_l.len();
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            let write = state.write;
            let phase_l = state.phase;
            let phase_r = state.phase + 0.35;
            let delay_l = base + depth_samples * (0.5 + 0.5 * phase_l.sin());
            let delay_r = base + depth_samples * (0.5 + 0.5 * phase_r.sin());
            let wet_l = dcs_read_fractional(&state.buf_l, write, delay_l);
            let wet_r = dcs_read_fractional(&state.buf_r, write, delay_r);
            state.buf_l[write] = dry_l + (wet_l * feedback).tanh();
            state.buf_r[write] = dry_r + (wet_r * feedback).tanh();
            let out_l = (dry_l * (1.0 - mix) + wet_l * mix) * level_gain;
            let out_r = (dry_r * (1.0 - mix) + wet_r * mix) * level_gain;
            left[index] = out_l;
            right[index] = out_r;
            state.write = (write + 1) % len;
            state.phase += phase_step;
            if state.phase >= std::f32::consts::TAU {
                state.phase -= std::f32::consts::TAU;
            }
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCGP Phaser ----

#[derive(Debug)]
struct DcgpPhaserState {
    sample_rate: f32,
    phase: f32,
    ap_l: [DcgpAllpass; 4],
    ap_r: [DcgpAllpass; 4],
    fb_l: f32,
    fb_r: f32,
    meter_l: f32,
    meter_r: f32,
}
impl DcgpPhaserState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            phase: 0.0,
            ap_l: [DcgpAllpass::default(); 4],
            ap_r: [DcgpAllpass::default(); 4],
            fb_l: 0.0,
            fb_r: 0.0,
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        self.phase = 0.0;
        for stage in &mut self.ap_l {
            stage.reset();
        }
        for stage in &mut self.ap_r {
            stage.reset();
        }
        self.fb_l = 0.0;
        self.fb_r = 0.0;
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct DcgpPhaserPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcgpPhaserState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcgpPhaserPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DcgpPhaserState::new()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DcgpPhaserPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(5).round() < 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let rate = self.params.get(0).clamp(0.05, 5.0);
        let depth = self.params.get(1).clamp(0.0, 100.0) / 100.0;
        let feedback = self.params.get(2).clamp(0.0, 90.0) / 100.0;
        let mix = self.params.get(3).clamp(0.0, 100.0) / 100.0;
        let level_gain = dcgp_level_gain(self.params.get(4));
        let phase_step = std::f32::consts::TAU * rate / sr;
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            let lfo_l = state.phase.sin();
            let lfo_r = (state.phase + 0.7).sin();
            let sweep_l = (0.5 + 0.5 * lfo_l * depth).clamp(0.0, 1.0);
            let sweep_r = (0.5 + 0.5 * lfo_r * depth).clamp(0.0, 1.0);
            let freq_l = 200.0f32 * 20.0f32.powf(sweep_l);
            let freq_r = 200.0f32 * 20.0f32.powf(sweep_r);
            let t_l = (std::f32::consts::PI * freq_l / sr).tan();
            let t_r = (std::f32::consts::PI * freq_r / sr).tan();
            let a_l = ((1.0 - t_l) / (1.0 + t_l)).clamp(-0.999, 0.999);
            let a_r = ((1.0 - t_r) / (1.0 + t_r)).clamp(-0.999, 0.999);
            let mut wl = dry_l + state.fb_l * feedback;
            let mut wr = dry_r + state.fb_r * feedback;
            for stage in 0..4 {
                wl = state.ap_l[stage].process(wl, a_l);
                wr = state.ap_r[stage].process(wr, a_r);
            }
            state.fb_l = wl.clamp(-4.0, 4.0);
            state.fb_r = wr.clamp(-4.0, 4.0);
            let out_l = (dry_l * (1.0 - mix) + wl * mix) * level_gain;
            let out_r = (dry_r * (1.0 - mix) + wr * mix) * level_gain;
            left[index] = out_l;
            right[index] = out_r;
            state.phase += phase_step;
            if state.phase >= std::f32::consts::TAU {
                state.phase -= std::f32::consts::TAU;
            }
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCGP Tremolo ----

#[derive(Debug)]
struct DcgpTremoloState {
    sample_rate: f32,
    phase: f32,
    meter_l: f32,
    meter_r: f32,
}
impl DcgpTremoloState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            phase: 0.0,
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        self.phase = 0.0;
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct DcgpTremoloPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcgpTremoloState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcgpTremoloPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DcgpTremoloState::new()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DcgpTremoloPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(4).round() < 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let rate = self.params.get(0).clamp(0.5, 12.0);
        let depth = self.params.get(1).clamp(0.0, 100.0) / 100.0;
        let waveform = self.params.get(2).round().clamp(0.0, 2.0) as usize;
        let level_gain = dcgp_level_gain(self.params.get(3));
        let phase_step = std::f32::consts::TAU * rate / sr;
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let phase = state.phase;
            let bipolar = match waveform {
                1 => {
                    if phase < std::f32::consts::PI {
                        1.0
                    } else {
                        -1.0
                    }
                }
                2 => 1.0 - 4.0 * (phase / std::f32::consts::TAU - 0.5).abs(),
                _ => phase.sin(),
            };
            let uni = (0.5 + 0.5 * bipolar).clamp(0.0, 1.0);
            let gain = (1.0 - depth * uni) * level_gain;
            let out_l = left[index] * gain;
            let out_r = right[index] * gain;
            left[index] = out_l;
            right[index] = out_r;
            state.phase += phase_step;
            if state.phase >= std::f32::consts::TAU {
                state.phase -= std::f32::consts::TAU;
            }
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCGP Uni-Vibe ----

#[derive(Debug)]
struct DcgpUniVibeState {
    sample_rate: f32,
    phase: f32,
    ap_l: [DcgpAllpass; 4],
    ap_r: [DcgpAllpass; 4],
    tone_l: Biquad,
    tone_r: Biquad,
    meter_l: f32,
    meter_r: f32,
}
impl DcgpUniVibeState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            phase: 0.0,
            ap_l: [DcgpAllpass::default(); 4],
            ap_r: [DcgpAllpass::default(); 4],
            tone_l: Biquad::default(),
            tone_r: Biquad::default(),
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        self.phase = 0.0;
        for stage in &mut self.ap_l {
            stage.reset();
        }
        for stage in &mut self.ap_r {
            stage.reset();
        }
        self.tone_l = Biquad::default();
        self.tone_r = Biquad::default();
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct DcgpUniVibePlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcgpUniVibeState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcgpUniVibePlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DcgpUniVibeState::new()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DcgpUniVibePlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(5).round() < 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let rate = self.params.get(0).clamp(0.1, 8.0);
        let depth = self.params.get(1).clamp(0.0, 100.0) / 100.0;
        let tone = self.params.get(2).clamp(0.0, 100.0) / 100.0;
        let vibrato = self.params.get(3).round() >= 0.5;
        let level_gain = dcgp_level_gain(self.params.get(4));
        let tone_cut = (800.0f32 * 10.0f32.powf(tone)).min(sr * 0.45);
        let tone_c = lowpass_coeffs(sr, tone_cut, 0.707);
        state.tone_l.set_coeffs(tone_c);
        state.tone_r.set_coeffs(tone_c);
        let phase_step = std::f32::consts::TAU * rate / sr;
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            let lfo_l = state.phase.sin();
            let lfo_r = (state.phase + 0.6).sin();
            let sweep_l = (0.5 + 0.5 * lfo_l * depth).clamp(0.0, 1.0);
            let sweep_r = (0.5 + 0.5 * lfo_r * depth).clamp(0.0, 1.0);
            let freq_l = 180.0f32 * 12.0f32.powf(sweep_l);
            let freq_r = 180.0f32 * 12.0f32.powf(sweep_r);
            let t_l = (std::f32::consts::PI * freq_l / sr).tan();
            let t_r = (std::f32::consts::PI * freq_r / sr).tan();
            let a_l = ((1.0 - t_l) / (1.0 + t_l)).clamp(-0.999, 0.999);
            let a_r = ((1.0 - t_r) / (1.0 + t_r)).clamp(-0.999, 0.999);
            let mut wl = dry_l;
            let mut wr = dry_r;
            for stage in 0..4 {
                wl = state.ap_l[stage].process(wl, a_l);
                wr = state.ap_r[stage].process(wr, a_r);
            }
            let mixed_l = if vibrato { wl } else { 0.5 * dry_l + 0.5 * wl };
            let mixed_r = if vibrato { wr } else { 0.5 * dry_r + 0.5 * wr };
            let out_l = state.tone_l.process(mixed_l) * level_gain;
            let out_r = state.tone_r.process(mixed_r) * level_gain;
            left[index] = out_l;
            right[index] = out_r;
            state.phase += phase_step;
            if state.phase >= std::f32::consts::TAU {
                state.phase -= std::f32::consts::TAU;
            }
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCGP Auto-Wah ----

#[derive(Debug)]
struct DcgpAutoWahState {
    sample_rate: f32,
    env: f32,
    low_l: f32,
    band_l: f32,
    low_r: f32,
    band_r: f32,
    meter_l: f32,
    meter_r: f32,
}
impl DcgpAutoWahState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            env: 0.0,
            low_l: 0.0,
            band_l: 0.0,
            low_r: 0.0,
            band_r: 0.0,
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        self.env = 0.0;
        self.low_l = 0.0;
        self.band_l = 0.0;
        self.low_r = 0.0;
        self.band_r = 0.0;
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct DcgpAutoWahPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcgpAutoWahState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcgpAutoWahPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DcgpAutoWahState::new()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DcgpAutoWahPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(5).round() < 0.5 {
            state.env = 0.0;
            state.low_l = 0.0;
            state.band_l = 0.0;
            state.low_r = 0.0;
            state.band_r = 0.0;
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let sensitivity = 10.0f32.powf(self.params.get(0).clamp(-40.0, 0.0) / 20.0);
        let resonance = self.params.get(1).clamp(0.5, 12.0);
        let bandpass = self.params.get(2).round() >= 0.5;
        let mix = self.params.get(3).clamp(0.0, 100.0) / 100.0;
        let level_gain = dcgp_level_gain(self.params.get(4));
        let q = 1.0 / resonance;
        let band_scale = 1.0 / resonance.sqrt();
        let env_attack = 1.0 - time_coeff(2.0, sr);
        let env_release = 1.0 - time_coeff(120.0, sr);
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            let detector = dry_l.abs().max(dry_r.abs()) * sensitivity;
            let env_coeff = if detector > state.env {
                env_attack
            } else {
                env_release
            };
            state.env += env_coeff * (detector - state.env);
            let level_db = 20.0 * state.env.max(1e-6).log10();
            let norm = ((level_db + 48.0) / 42.0).clamp(0.0, 1.0);
            let cutoff = 200.0f32 * 15.0f32.powf(norm);
            let f = (2.0 * (std::f32::consts::PI * cutoff / sr).sin()).clamp(0.001, 0.9);
            state.low_l += f * state.band_l;
            let high_l = dry_l - state.low_l - q * state.band_l;
            state.band_l += f * high_l;
            state.low_r += f * state.band_r;
            let high_r = dry_r - state.low_r - q * state.band_r;
            state.band_r += f * high_r;
            let wet_l = if bandpass {
                state.band_l * band_scale
            } else {
                state.low_l
            };
            let wet_r = if bandpass {
                state.band_r * band_scale
            } else {
                state.low_r
            };
            let wet_l = wet_l.tanh();
            let wet_r = wet_r.tanh();
            let out_l = (dry_l * (1.0 - mix) + wet_l * mix) * level_gain;
            let out_r = (dry_r * (1.0 - mix) + wet_r * mix) * level_gain;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---------------------------------------------------------------------------
// DCGP Guitar Pedal Pack 3 processors
// ---------------------------------------------------------------------------

// ---- DCGP Analog Delay ----

#[derive(Debug)]
struct DcgpAnalogDelayState {
    sample_rate: f32,
    buf_l: Vec<f32>,
    buf_r: Vec<f32>,
    write: usize,
    phase: f32,
    hp_l: Biquad,
    hp_r: Biquad,
    lp_l: Biquad,
    lp_r: Biquad,
    meter_l: f32,
    meter_r: f32,
}
impl DcgpAnalogDelayState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            buf_l: Vec::new(),
            buf_r: Vec::new(),
            write: 0,
            phase: 0.0,
            hp_l: Biquad::default(),
            hp_r: Biquad::default(),
            lp_l: Biquad::default(),
            lp_r: Biquad::default(),
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        let sr = sr.max(8000.0);
        self.sample_rate = sr;
        let len = ((0.9 * sr) as usize).max(2048);
        self.buf_l = vec![0.0; len];
        self.buf_r = vec![0.0; len];
        self.write = 0;
        self.phase = 0.0;
        self.hp_l = Biquad::default();
        self.hp_r = Biquad::default();
        self.lp_l = Biquad::default();
        self.lp_r = Biquad::default();
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct DcgpAnalogDelayPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcgpAnalogDelayState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcgpAnalogDelayPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DcgpAnalogDelayState::new()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DcgpAnalogDelayPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(5).round() < 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        if state.buf_l.is_empty() {
            state.prepare(sr);
        }
        let time_ms = self.params.get(0).clamp(40.0, 600.0);
        let feedback = self.params.get(1).clamp(0.0, 90.0) / 100.0;
        let mod_amount = self.params.get(2).clamp(0.0, 100.0) / 100.0;
        let mix = self.params.get(3).clamp(0.0, 100.0) / 100.0;
        let level_gain = dcgp_level_gain(self.params.get(4));
        let delay_base = time_ms * 0.001 * sr;
        let mod_depth = 0.0025 * sr * mod_amount;
        let hp_c = highpass_coeffs(sr, 80.0, 0.707);
        let lp_c = lowpass_coeffs(sr, 3200.0, 0.707);
        state.hp_l.set_coeffs(hp_c);
        state.hp_r.set_coeffs(hp_c);
        state.lp_l.set_coeffs(lp_c);
        state.lp_r.set_coeffs(lp_c);
        let phase_step = std::f32::consts::TAU * 0.5 / sr;
        let len = state.buf_l.len();
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            let write = state.write;
            let wobble = state.phase.sin() * mod_depth;
            let delay_l = (delay_base + wobble).max(1.0);
            let delay_r = (delay_base + wobble * 0.9).max(1.0);
            let wet_l = dcs_read_fractional(&state.buf_l, write, delay_l);
            let wet_r = dcs_read_fractional(&state.buf_r, write, delay_r);
            let hp_l = state.hp_l.process(wet_l);
            let hp_r = state.hp_r.process(wet_r);
            let fb_l = state.lp_l.process(hp_l).tanh() * feedback;
            let fb_r = state.lp_r.process(hp_r).tanh() * feedback;
            state.buf_l[write] = dry_l + fb_l;
            state.buf_r[write] = dry_r + fb_r;
            let out_l = (dry_l * (1.0 - mix) + wet_l * mix) * level_gain;
            let out_r = (dry_r * (1.0 - mix) + wet_r * mix) * level_gain;
            left[index] = out_l;
            right[index] = out_r;
            state.write = (write + 1) % len;
            state.phase += phase_step;
            if state.phase >= std::f32::consts::TAU {
                state.phase -= std::f32::consts::TAU;
            }
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCGP Digital Delay ----

#[derive(Debug)]
struct DcgpDigitalDelayState {
    sample_rate: f32,
    buf_l: Vec<f32>,
    buf_r: Vec<f32>,
    write: usize,
    hp_l: Biquad,
    hp_r: Biquad,
    lp_l: Biquad,
    lp_r: Biquad,
    meter_l: f32,
    meter_r: f32,
}
impl DcgpDigitalDelayState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            buf_l: Vec::new(),
            buf_r: Vec::new(),
            write: 0,
            hp_l: Biquad::default(),
            hp_r: Biquad::default(),
            lp_l: Biquad::default(),
            lp_r: Biquad::default(),
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        let sr = sr.max(8000.0);
        self.sample_rate = sr;
        let len = ((1.6 * sr) as usize).max(2048);
        self.buf_l = vec![0.0; len];
        self.buf_r = vec![0.0; len];
        self.write = 0;
        self.hp_l = Biquad::default();
        self.hp_r = Biquad::default();
        self.lp_l = Biquad::default();
        self.lp_r = Biquad::default();
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct DcgpDigitalDelayPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcgpDigitalDelayState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcgpDigitalDelayPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DcgpDigitalDelayState::new()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DcgpDigitalDelayPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(6).round() < 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        if state.buf_l.is_empty() {
            state.prepare(sr);
        }
        let sync = self.params.get(5).round() as i32;
        let delay_ms = if sync > 0 {
            let beat_ms = 60_000.0 / host_tempo().max(1.0);
            let division = match sync {
                1 => 1.0,
                2 => 0.5,
                3 => 0.25,
                _ => 1.0,
            };
            (beat_ms * division).clamp(20.0, 1400.0)
        } else {
            self.params.get(0).clamp(20.0, 1200.0)
        };
        let feedback = self.params.get(1).clamp(0.0, 95.0) / 100.0;
        let tone = self.params.get(2).clamp(0.0, 100.0) / 100.0;
        let mix = self.params.get(3).clamp(0.0, 100.0) / 100.0;
        let level_gain = dcgp_level_gain(self.params.get(4));
        let delay_samples = delay_ms * 0.001 * sr;
        let tone_cut = (2000.0f32 * 8.0f32.powf(tone)).min(sr * 0.45);
        let hp_c = highpass_coeffs(sr, 40.0, 0.707);
        let lp_c = lowpass_coeffs(sr, tone_cut, 0.707);
        state.hp_l.set_coeffs(hp_c);
        state.hp_r.set_coeffs(hp_c);
        state.lp_l.set_coeffs(lp_c);
        state.lp_r.set_coeffs(lp_c);
        let len = state.buf_l.len();
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            let write = state.write;
            let wet_l = dcs_read_fractional(&state.buf_l, write, delay_samples);
            let wet_r = dcs_read_fractional(&state.buf_r, write, delay_samples);
            let hp_l = state.hp_l.process(wet_l);
            let hp_r = state.hp_r.process(wet_r);
            let fb_l = (state.lp_l.process(hp_l) * feedback).clamp(-4.0, 4.0);
            let fb_r = (state.lp_r.process(hp_r) * feedback).clamp(-4.0, 4.0);
            state.buf_l[write] = dry_l + fb_l;
            state.buf_r[write] = dry_r + fb_r;
            let out_l = (dry_l * (1.0 - mix) + wet_l * mix) * level_gain;
            let out_r = (dry_r * (1.0 - mix) + wet_r * mix) * level_gain;
            left[index] = out_l;
            right[index] = out_r;
            state.write = (write + 1) % len;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCGP Spring Reverb ----

#[derive(Debug)]
struct DcgpSpringReverbState {
    sample_rate: f32,
    combs_l: Vec<CombLine>,
    combs_r: Vec<CombLine>,
    ap_l: Vec<AllpassLine>,
    ap_r: Vec<AllpassLine>,
    pre_l: Biquad,
    pre_r: Biquad,
    tone_l: Biquad,
    tone_r: Biquad,
    meter_l: f32,
    meter_r: f32,
}
impl DcgpSpringReverbState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            combs_l: Vec::new(),
            combs_r: Vec::new(),
            ap_l: Vec::new(),
            ap_r: Vec::new(),
            pre_l: Biquad::default(),
            pre_r: Biquad::default(),
            tone_l: Biquad::default(),
            tone_r: Biquad::default(),
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        let sr = sr.max(8000.0);
        self.sample_rate = sr;
        let scale = sr / 44_100.0;
        let comb_max = ((0.06 * sr) as usize).max(2048);
        let ap_max = ((0.015 * sr) as usize).max(512);
        let _ = scale;
        self.combs_l = (0..4).map(|_| CombLine::new(comb_max)).collect();
        self.combs_r = (0..4).map(|_| CombLine::new(comb_max)).collect();
        self.ap_l = (0..3).map(|_| AllpassLine::new(ap_max)).collect();
        self.ap_r = (0..3).map(|_| AllpassLine::new(ap_max)).collect();
        self.pre_l = Biquad::default();
        self.pre_r = Biquad::default();
        self.tone_l = Biquad::default();
        self.tone_r = Biquad::default();
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct DcgpSpringReverbPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcgpSpringReverbState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcgpSpringReverbPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DcgpSpringReverbState::new()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DcgpSpringReverbPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(5).round() < 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        if state.combs_l.is_empty() {
            state.prepare(sr);
        }
        let dwell = self.params.get(0).clamp(0.0, 100.0) / 100.0;
        let decay = self.params.get(1).clamp(0.4, 4.0);
        let tone = self.params.get(2).clamp(0.0, 100.0) / 100.0;
        let mix = self.params.get(3).clamp(0.0, 100.0) / 100.0;
        let level_gain = dcgp_level_gain(self.params.get(4));
        let scale = sr / 44_100.0;
        let comb_delays: [usize; 4] = std::array::from_fn(|i| {
            let base = [1260.0f32, 1520.0, 1710.0, 1960.0][i];
            ((base * scale) as usize).max(2)
        });
        let ap_delays: [usize; 3] = std::array::from_fn(|i| {
            let base = [210.0f32, 320.0, 470.0][i];
            ((base * scale) as usize).max(2)
        });
        let spread = ((37.0 * scale) as usize).max(1);
        let damp = (1.0 - tone).clamp(0.0, 1.0) * 0.75;
        let feedbacks: [f32; 4] = std::array::from_fn(|i| {
            let delay_s = comb_delays[i] as f32 / sr;
            (-6.907_755 * delay_s / decay).exp().clamp(0.0, 0.985)
        });
        let pre_c = highpass_coeffs(sr, 160.0, 0.707);
        let tone_cut = (1800.0f32 * (7000.0f32 / 1800.0f32).powf(tone)).min(sr * 0.45);
        let tone_c = lowpass_coeffs(sr, tone_cut, 0.707);
        state.pre_l.set_coeffs(pre_c);
        state.pre_r.set_coeffs(pre_c);
        state.tone_l.set_coeffs(tone_c);
        state.tone_r.set_coeffs(tone_c);
        let drive = 0.35 + dwell * 1.2;
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            let in_l = state.pre_l.process(dry_l * drive);
            let in_r = state.pre_r.process(dry_r * drive);
            let mut wet_l = 0.0f32;
            let mut wet_r = 0.0f32;
            for comb in 0..4 {
                wet_l +=
                    state.combs_l[comb].process(in_l, comb_delays[comb], feedbacks[comb], damp);
                wet_r += state.combs_r[comb].process(
                    in_r,
                    comb_delays[comb] + spread,
                    feedbacks[comb],
                    damp,
                );
            }
            for ap in 0..3 {
                wet_l = state.ap_l[ap].process(wet_l, ap_delays[ap]);
                wet_r = state.ap_r[ap].process(wet_r, ap_delays[ap] + spread / 2);
            }
            wet_l *= 0.25;
            wet_r *= 0.25;
            let wet_l = state.tone_l.process(wet_l);
            let wet_r = state.tone_r.process(wet_r);
            let out_l = (dry_l * (1.0 - mix) + wet_l * mix) * level_gain;
            let out_r = (dry_r * (1.0 - mix) + wet_r * mix) * level_gain;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCGP Plate Reverb ----

#[derive(Debug)]
struct DcgpPlateReverbState {
    sample_rate: f32,
    combs_l: Vec<CombLine>,
    combs_r: Vec<CombLine>,
    ap_l: Vec<AllpassLine>,
    ap_r: Vec<AllpassLine>,
    pre_l: Vec<f32>,
    pre_r: Vec<f32>,
    pre_write: usize,
    hp_l: Biquad,
    hp_r: Biquad,
    tone_l: Biquad,
    tone_r: Biquad,
    meter_l: f32,
    meter_r: f32,
}
impl DcgpPlateReverbState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            combs_l: Vec::new(),
            combs_r: Vec::new(),
            ap_l: Vec::new(),
            ap_r: Vec::new(),
            pre_l: Vec::new(),
            pre_r: Vec::new(),
            pre_write: 0,
            hp_l: Biquad::default(),
            hp_r: Biquad::default(),
            tone_l: Biquad::default(),
            tone_r: Biquad::default(),
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        let sr = sr.max(8000.0);
        self.sample_rate = sr;
        let scale = sr / 44_100.0;
        let comb_max = ((1700.0 * scale * 1.2) as usize + 64).max(2048);
        let ap_max = ((350.0 * scale * 1.2) as usize + 64).max(512);
        self.combs_l = (0..8).map(|_| CombLine::new(comb_max)).collect();
        self.combs_r = (0..8).map(|_| CombLine::new(comb_max)).collect();
        self.ap_l = (0..4).map(|_| AllpassLine::new(ap_max)).collect();
        self.ap_r = (0..4).map(|_| AllpassLine::new(ap_max)).collect();
        let pre_len = ((0.12 * sr) as usize).max(64);
        self.pre_l = vec![0.0; pre_len];
        self.pre_r = vec![0.0; pre_len];
        self.pre_write = 0;
        self.hp_l = Biquad::default();
        self.hp_r = Biquad::default();
        self.tone_l = Biquad::default();
        self.tone_r = Biquad::default();
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct DcgpPlateReverbPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcgpPlateReverbState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcgpPlateReverbPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DcgpPlateReverbState::new()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DcgpPlateReverbPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(5).round() < 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        if state.combs_l.is_empty() {
            state.prepare(sr);
        }
        let decay = self.params.get(0).clamp(0.5, 6.0);
        let tone = self.params.get(1).clamp(0.0, 100.0) / 100.0;
        let predelay_ms = self.params.get(2).clamp(0.0, 100.0);
        let mix = self.params.get(3).clamp(0.0, 100.0) / 100.0;
        let level_gain = dcgp_level_gain(self.params.get(4));
        let scale = sr / 44_100.0;
        let comb_delays: [usize; 8] =
            std::array::from_fn(|i| ((PLATE_COMB_BASE[i] as f32 * scale) as usize).max(2));
        let ap_delays: [usize; 4] =
            std::array::from_fn(|i| ((PLATE_ALLPASS_BASE[i] as f32 * scale) as usize).max(2));
        let spread = ((PLATE_SPREAD as f32 * scale) as usize).max(1);
        let feedbacks: [f32; 8] = std::array::from_fn(|i| {
            let delay_s = comb_delays[i] as f32 / sr;
            (-6.907_755 * delay_s / decay).exp().clamp(0.0, 0.985)
        });
        let damp = (1.0 - tone).clamp(0.0, 1.0) * 0.75;
        let pre_len = state.pre_l.len();
        let pre_samples = ((predelay_ms * 0.001 * sr) as usize).min(pre_len.saturating_sub(2));
        let hp_c = highpass_coeffs(sr, 90.0, 0.707);
        let tone_cut = (1500.0f32 * (8000.0f32 / 1500.0f32).powf(tone)).min(sr * 0.45);
        let tone_c = lowpass_coeffs(sr, tone_cut, 0.707);
        state.hp_l.set_coeffs(hp_c);
        state.hp_r.set_coeffs(hp_c);
        state.tone_l.set_coeffs(tone_c);
        state.tone_r.set_coeffs(tone_c);
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            let pre_write = state.pre_write;
            let (pd_l, pd_r) = if pre_samples == 0 {
                (dry_l, dry_r)
            } else {
                let read = (pre_write + pre_len - pre_samples) % pre_len;
                (state.pre_l[read], state.pre_r[read])
            };
            state.pre_l[pre_write] = dry_l;
            state.pre_r[pre_write] = dry_r;
            state.pre_write = (pre_write + 1) % pre_len;
            let in_l = state.hp_l.process(pd_l);
            let in_r = state.hp_r.process(pd_r);
            let mut wet_l = 0.0f32;
            let mut wet_r = 0.0f32;
            for comb in 0..8 {
                wet_l +=
                    state.combs_l[comb].process(in_l, comb_delays[comb], feedbacks[comb], damp);
                wet_r += state.combs_r[comb].process(
                    in_r,
                    comb_delays[comb] + spread,
                    feedbacks[comb],
                    damp,
                );
            }
            for ap in 0..4 {
                wet_l = state.ap_l[ap].process(wet_l, ap_delays[ap]);
                wet_r = state.ap_r[ap].process(wet_r, ap_delays[ap] + spread / 2);
            }
            wet_l *= 0.14;
            wet_r *= 0.14;
            let wet_l = state.tone_l.process(wet_l);
            let wet_r = state.tone_r.process(wet_r);
            let out_l = (dry_l * (1.0 - mix) + wet_l * mix) * level_gain;
            let out_r = (dry_r * (1.0 - mix) + wet_r * mix) * level_gain;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCGP Octave ----

#[derive(Debug)]
struct DcgpPitchShifter {
    buf_l: Vec<f32>,
    buf_r: Vec<f32>,
    write: usize,
    phase: f32,
}
impl DcgpPitchShifter {
    fn new() -> Self {
        let mut shifter = Self {
            buf_l: Vec::new(),
            buf_r: Vec::new(),
            write: 0,
            phase: 0.0,
        };
        shifter.prepare();
        shifter
    }
    fn prepare(&mut self) {
        self.buf_l = vec![0.0; 2048];
        self.buf_r = vec![0.0; 2048];
        self.write = 0;
        self.phase = 0.0;
    }
    fn read(buf: &[f32], write: usize, delay: f32) -> f32 {
        let len = buf.len() as f32;
        let pos = (write as f32 - delay).rem_euclid(len);
        let i0 = pos.floor() as usize % buf.len();
        let i1 = (i0 + 1) % buf.len();
        let frac = pos - pos.floor();
        buf[i0] * (1.0 - frac) + buf[i1] * frac
    }
    fn process(&mut self, l: f32, r: f32, ratio: f32) -> (f32, f32) {
        if self.buf_l.len() < 64 {
            self.prepare();
        }
        let len = self.buf_l.len();
        self.buf_l[self.write] = l;
        self.buf_r[self.write] = r;
        const W: f32 = 512.0;
        const BASE: f32 = 768.0;
        let d1 = BASE + self.phase * W;
        let p2 = (self.phase + 0.5).rem_euclid(1.0);
        let d2 = BASE + p2 * W;
        let w1 = 1.0 - (2.0 * self.phase - 1.0).abs();
        let w2 = 1.0 - (2.0 * p2 - 1.0).abs();
        let out_l = Self::read(&self.buf_l, self.write, d1) * w1
            + Self::read(&self.buf_l, self.write, d2) * w2;
        let out_r = Self::read(&self.buf_r, self.write, d1) * w1
            + Self::read(&self.buf_r, self.write, d2) * w2;
        self.write = (self.write + 1) % len;
        self.phase = (self.phase + (1.0 - ratio) / W).rem_euclid(1.0);
        (out_l, out_r)
    }
}
#[derive(Debug)]
struct DcgpOctaveState {
    sample_rate: f32,
    sub: DcgpPitchShifter,
    up: DcgpPitchShifter,
    up2: DcgpPitchShifter,
    tone_l: Biquad,
    tone_r: Biquad,
    meter_l: f32,
    meter_r: f32,
}
impl DcgpOctaveState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            sub: DcgpPitchShifter::new(),
            up: DcgpPitchShifter::new(),
            up2: DcgpPitchShifter::new(),
            tone_l: Biquad::default(),
            tone_r: Biquad::default(),
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        self.sub.prepare();
        self.up.prepare();
        self.up2.prepare();
        self.tone_l = Biquad::default();
        self.tone_r = Biquad::default();
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct DcgpOctavePlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcgpOctaveState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcgpOctavePlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DcgpOctaveState::new()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DcgpOctavePlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(5).round() < 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let dry_gain = self.params.get(0).clamp(0.0, 100.0) / 100.0;
        let sub_gain = self.params.get(1).clamp(0.0, 100.0) / 100.0 * 0.8;
        let up_gain = self.params.get(2).clamp(0.0, 100.0) / 100.0 * 0.75;
        let up2_gain = self.params.get(3).clamp(0.0, 100.0) / 100.0 * 0.65;
        let tone = self.params.get(4).clamp(0.0, 100.0) / 100.0;
        let tone_cut = (1000.0f32 * 8.0f32.powf(tone)).min(sr * 0.45);
        let tone_c = lowpass_coeffs(sr, tone_cut, 0.707);
        state.tone_l.set_coeffs(tone_c);
        state.tone_r.set_coeffs(tone_c);
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            let (sub_l, sub_r) = state.sub.process(dry_l, dry_r, 0.5);
            let (up_l, up_r) = state.up.process(dry_l, dry_r, 2.0);
            let (up2_l, up2_r) = state.up2.process(dry_l, dry_r, 4.0);
            let mut wet_l = dry_l * dry_gain + sub_l * sub_gain + up_l * up_gain + up2_l * up2_gain;
            let mut wet_r = dry_r * dry_gain + sub_r * sub_gain + up_r * up_gain + up2_r * up2_gain;
            wet_l = state.tone_l.process(wet_l).tanh();
            wet_r = state.tone_r.process(wet_r).tanh();
            left[index] = wet_l;
            right[index] = wet_r;
            state.meter_l = (state.meter_l * 0.9995).max(wet_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(wet_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCGP Graphic EQ ----

const DCGP_EQ_FREQS: [f32; 7] = [100.0, 200.0, 400.0, 800.0, 1600.0, 3200.0, 6400.0];

#[derive(Debug)]
struct DcgpGraphicEqState {
    sample_rate: f32,
    bands_l: Vec<Biquad>,
    bands_r: Vec<Biquad>,
    meter_l: f32,
    meter_r: f32,
}
impl DcgpGraphicEqState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            bands_l: vec![Biquad::default(); 7],
            bands_r: vec![Biquad::default(); 7],
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        self.bands_l = vec![Biquad::default(); 7];
        self.bands_r = vec![Biquad::default(); 7];
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct DcgpGraphicEqPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcgpGraphicEqState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcgpGraphicEqPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DcgpGraphicEqState::new()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DcgpGraphicEqPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(8).round() < 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        for band in 0..7 {
            let gain_db = self.params.get(band).clamp(-15.0, 15.0);
            let coeffs = peaking_coeffs(sr, DCGP_EQ_FREQS[band], gain_db, 1.4);
            state.bands_l[band].set_coeffs(coeffs);
            state.bands_r[band].set_coeffs(coeffs);
        }
        let output_gain = 10.0f32.powf(self.params.get(7) / 20.0);
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let mut l = left[index];
            let mut r = right[index];
            for band in 0..7 {
                l = state.bands_l[band].process(l);
                r = state.bands_r[band].process(r);
            }
            let out_l = l * output_gain;
            let out_r = r * output_gain;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---------------------------------------------------------------------------
// DCGP Guitar Pedal Pack 4/5/6 processors
// ---------------------------------------------------------------------------

fn dcgp_detect_frequency(
    sr: f32,
    ring: &[f32],
    write: usize,
    scratch: &mut [f32],
    decimated: &mut [f32],
) -> Option<f32> {
    let len = ring.len();
    for i in 0..1024 {
        let idx = (write + len - 1024 + i) % len;
        scratch[i] = ring[idx];
    }
    let mean = scratch.iter().sum::<f32>() / 1024.0;
    let mut rms = 0.0f32;
    for value in scratch.iter_mut() {
        *value -= mean;
        rms += *value * *value;
    }
    rms = (rms / 1024.0).sqrt();
    if rms < 0.004 {
        return None;
    }
    for i in 0..512 {
        decimated[i] = (scratch[i * 2] + scratch[i * 2 + 1]) * 0.5;
    }
    let sr_half = sr * 0.5;
    let min_lag = (sr_half / 900.0).floor().max(12.0) as usize;
    let max_lag = (sr_half / 70.0).ceil().min(340.0) as usize;
    let n = decimated.len();
    let mut best_lag = 0usize;
    let mut best_corr = 0.0f32;
    for lag in min_lag..=max_lag.min(n / 2) {
        let mut sum = 0.0f32;
        let mut energy = 0.0f32;
        for i in 0..n - lag {
            sum += decimated[i] * decimated[i + lag];
            energy += decimated[i + lag] * decimated[i + lag];
        }
        if energy <= 1e-9 {
            continue;
        }
        let corr = sum / energy.sqrt();
        if corr > best_corr {
            best_corr = corr;
            best_lag = lag;
        }
    }
    if best_lag == 0 || best_corr < 0.35 {
        return None;
    }
    Some(sr_half / best_lag as f32)
}

// ---- DCGP Synth ----

#[derive(Debug)]
struct DcgpSynthState {
    sample_rate: f32,
    ring: Vec<f32>,
    write: usize,
    since_detect: usize,
    scratch: Vec<f32>,
    decimated: Vec<f32>,
    target_freq: f32,
    freq: f32,
    phase: f32,
    env: f32,
    low_l: f32,
    band_l: f32,
    low_r: f32,
    band_r: f32,
    meter_l: f32,
    meter_r: f32,
}
impl DcgpSynthState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            ring: vec![0.0; 2048],
            write: 0,
            since_detect: 0,
            scratch: vec![0.0; 1024],
            decimated: vec![0.0; 512],
            target_freq: 0.0,
            freq: 0.0,
            phase: 0.0,
            env: 0.0,
            low_l: 0.0,
            band_l: 0.0,
            low_r: 0.0,
            band_r: 0.0,
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        self.ring.fill(0.0);
        self.write = 0;
        self.since_detect = 0;
        self.target_freq = 0.0;
        self.freq = 0.0;
        self.phase = 0.0;
        self.env = 0.0;
        self.low_l = 0.0;
        self.band_l = 0.0;
        self.low_r = 0.0;
        self.band_r = 0.0;
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct DcgpSynthPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcgpSynthState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcgpSynthPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DcgpSynthState::new()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DcgpSynthPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state_guard = lock(&self.state);
        let state = &mut *state_guard;
        let sr = state.sample_rate.max(1.0);
        if self.params.get(5).round() < 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let wave = self.params.get(0).round().clamp(0.0, 2.0) as usize;
        let filter = self.params.get(1).clamp(0.0, 100.0) / 100.0;
        let resonance = self.params.get(2).clamp(0.5, 12.0);
        let mix = self.params.get(3).clamp(0.0, 100.0) / 100.0;
        let level_gain = dcgp_level_gain(self.params.get(4));
        let cutoff = 200.0f32 * 30.0f32.powf(filter);
        let f = (2.0 * (std::f32::consts::PI * cutoff / sr).sin()).clamp(0.001, 0.9);
        let q = 1.0 / resonance;
        let freq_smooth = 1.0 - time_coeff(25.0, sr);
        let env_attack = 1.0 - time_coeff(3.0, sr);
        let env_release = 1.0 - time_coeff(80.0, sr);
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            let mono = (dry_l + dry_r) * 0.5;
            let write = state.write;
            state.ring[write] = mono;
            state.write = (write + 1) % state.ring.len();
            state.since_detect += 1;
            if state.since_detect >= 512 {
                state.since_detect -= 512;
                state.target_freq = dcgp_detect_frequency(
                    sr,
                    &state.ring,
                    state.write,
                    &mut state.scratch,
                    &mut state.decimated,
                )
                .unwrap_or(0.0);
            }
            state.freq += freq_smooth * (state.target_freq - state.freq);
            let detector = mono.abs();
            let ec = if detector > state.env {
                env_attack
            } else {
                env_release
            };
            state.env += ec * (detector - state.env);
            let gate = (state.env * 5.0).clamp(0.0, 1.0);
            state.phase += state.freq / sr;
            if state.phase >= 1.0 {
                state.phase -= state.phase.floor();
            }
            let saw = 2.0 * state.phase - 1.0;
            let square = if state.phase < 0.5 { 1.0 } else { -1.0 };
            let osc = match wave {
                1 => square,
                2 => (saw + square) * 0.5,
                _ => saw,
            } * 0.5
                * gate;
            state.low_l += f * state.band_l;
            let high_l = osc - state.low_l - q * state.band_l;
            state.band_l += f * high_l;
            state.low_r += f * state.band_r;
            let high_r = osc - state.low_r - q * state.band_r;
            state.band_r += f * high_r;
            let wet_l = state.low_l;
            let wet_r = state.low_r;
            let out_l = (dry_l * (1.0 - mix) + wet_l * mix) * level_gain;
            let out_r = (dry_r * (1.0 - mix) + wet_r * mix) * level_gain;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCGP Harmonizer ----

#[derive(Debug)]
struct DcgpHarmonizerState {
    sample_rate: f32,
    ring: Vec<f32>,
    write: usize,
    since_detect: usize,
    scratch: Vec<f32>,
    decimated: Vec<f32>,
    shifter: DcgpPitchShifter,
    ratio: f32,
    target: f32,
    meter_l: f32,
    meter_r: f32,
}
impl DcgpHarmonizerState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            ring: vec![0.0; 2048],
            write: 0,
            since_detect: 0,
            scratch: vec![0.0; 1024],
            decimated: vec![0.0; 512],
            shifter: DcgpPitchShifter::new(),
            ratio: 1.0,
            target: 1.0,
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        self.ring.fill(0.0);
        self.write = 0;
        self.since_detect = 0;
        self.shifter.prepare();
        self.ratio = 1.0;
        self.target = 1.0;
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct DcgpHarmonizerPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcgpHarmonizerState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcgpHarmonizerPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DcgpHarmonizerState::new()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DcgpHarmonizerPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state_guard = lock(&self.state);
        let state = &mut *state_guard;
        let sr = state.sample_rate.max(1.0);
        if self.params.get(5).round() < 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let key = self.params.get(0).round().clamp(0.0, 11.0) as usize;
        let scale = self.params.get(1).round().clamp(0.0, 2.0) as usize;
        let voice = self.params.get(2).round().clamp(0.0, 5.0) as usize;
        let mix = self.params.get(3).clamp(0.0, 100.0) / 100.0;
        let level_gain = dcgp_level_gain(self.params.get(4));
        let smooth = 1.0 - time_coeff(25.0, sr);
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            let mono = (dry_l + dry_r) * 0.5;
            let write = state.write;
            state.ring[write] = mono;
            state.write = (write + 1) % state.ring.len();
            state.since_detect += 1;
            if state.since_detect >= 512 {
                state.since_detect -= 512;
                if voice == 0 {
                    state.target = 1.0;
                } else if let Some(freq) = dcgp_detect_frequency(
                    sr,
                    &state.ring,
                    state.write,
                    &mut state.scratch,
                    &mut state.decimated,
                ) {
                    let midi = 69.0 + 12.0 * (freq / 440.0).log2();
                    let target = dcs_harmony_target(midi, key, scale, voice);
                    state.target = 2.0f32.powf((target - midi) / 12.0).clamp(0.5, 2.0);
                } else {
                    state.target = 1.0;
                }
            }
            state.ratio += smooth * (state.target - state.ratio);
            let ratio = state.ratio;
            let (shift_l, shift_r) = state.shifter.process(dry_l, dry_r, ratio);
            let wet_gain = if voice == 0 { 0.0 } else { 0.8 };
            let out_l = (dry_l * (1.0 - mix) + shift_l * wet_gain * mix) * level_gain;
            let out_r = (dry_r * (1.0 - mix) + shift_r * wet_gain * mix) * level_gain;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCGP RingMod ----

#[derive(Debug)]
struct DcgpRingModState {
    sample_rate: f32,
    phase: f32,
    meter_l: f32,
    meter_r: f32,
}
impl DcgpRingModState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            phase: 0.0,
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        self.phase = 0.0;
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct DcgpRingModPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcgpRingModState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcgpRingModPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DcgpRingModState::new()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DcgpRingModPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(4).round() < 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let freq = self.params.get(0).clamp(20.0, 4000.0);
        let waveform = self.params.get(1).round().clamp(0.0, 2.0) as usize;
        let mix = self.params.get(2).clamp(0.0, 100.0) / 100.0;
        let level_gain = dcgp_level_gain(self.params.get(3));
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let phase = state.phase;
            let carrier = match waveform {
                1 => {
                    if phase < 0.5 {
                        1.0
                    } else {
                        -1.0
                    }
                }
                2 => 1.0 - 4.0 * (phase - 0.5).abs(),
                _ => (std::f32::consts::TAU * phase).sin(),
            };
            state.phase += freq / sr;
            if state.phase >= 1.0 {
                state.phase -= state.phase.floor();
            }
            let l = left[index];
            let r = right[index];
            let out_l = (l * (1.0 - mix) + l * carrier * mix) * level_gain;
            let out_r = (r * (1.0 - mix) + r * carrier * mix) * level_gain;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCGP Bitcrusher ----

#[derive(Debug)]
struct DcgpBitcrusherState {
    sample_rate: f32,
    hold_l: f32,
    hold_r: f32,
    counter: usize,
    lp_l: Biquad,
    lp_r: Biquad,
    meter_l: f32,
    meter_r: f32,
}
impl DcgpBitcrusherState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            hold_l: 0.0,
            hold_r: 0.0,
            counter: 0,
            lp_l: Biquad::default(),
            lp_r: Biquad::default(),
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        self.hold_l = 0.0;
        self.hold_r = 0.0;
        self.counter = 0;
        self.lp_l = Biquad::default();
        self.lp_r = Biquad::default();
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct DcgpBitcrusherPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcgpBitcrusherState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcgpBitcrusherPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DcgpBitcrusherState::new()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DcgpBitcrusherPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(5).round() < 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let bits = self.params.get(0).clamp(2.0, 16.0);
        let downsample = self.params.get(1).clamp(1.0, 64.0).round() as usize;
        let tone = self.params.get(2).clamp(0.0, 100.0) / 100.0;
        let mix = self.params.get(3).clamp(0.0, 100.0) / 100.0;
        let level_gain = dcgp_level_gain(self.params.get(4));
        let levels = 2.0f32.powf(bits - 1.0);
        let quantize = |x: f32| (x * levels).round() / levels;
        let tone_cut = (1000.0f32 * 12.0f32.powf(tone)).min(sr * 0.45);
        let tone_c = lowpass_coeffs(sr, tone_cut, 0.707);
        state.lp_l.set_coeffs(tone_c);
        state.lp_r.set_coeffs(tone_c);
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            if state.counter == 0 {
                state.hold_l = quantize(dry_l);
                state.hold_r = quantize(dry_r);
            }
            state.counter += 1;
            if state.counter >= downsample {
                state.counter = 0;
            }
            let hold_l = state.hold_l;
            let hold_r = state.hold_r;
            let wet_l = state.lp_l.process(hold_l);
            let wet_r = state.lp_r.process(hold_r);
            let out_l = (dry_l * (1.0 - mix) + wet_l * mix) * level_gain;
            let out_r = (dry_r * (1.0 - mix) + wet_r * mix) * level_gain;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCGP Formant / Talkbox ----

const DCGP_VOWEL_FORMANTS: [[f32; 3]; 5] = [
    [730.0, 1090.0, 2440.0],
    [530.0, 1840.0, 2480.0],
    [270.0, 2290.0, 3010.0],
    [570.0, 840.0, 2410.0],
    [300.0, 870.0, 2240.0],
];

#[derive(Debug)]
struct DcgpFormantState {
    sample_rate: f32,
    phase: f32,
    filters_l: Vec<Biquad>,
    filters_r: Vec<Biquad>,
    meter_l: f32,
    meter_r: f32,
}
impl DcgpFormantState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            phase: 0.0,
            filters_l: vec![Biquad::default(); 3],
            filters_r: vec![Biquad::default(); 3],
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        self.phase = 0.0;
        self.filters_l = vec![Biquad::default(); 3];
        self.filters_r = vec![Biquad::default(); 3];
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct DcgpFormantPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcgpFormantState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcgpFormantPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DcgpFormantState::new()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DcgpFormantPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(6).round() < 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let vowel = self.params.get(0).round().clamp(0.0, 4.0);
        let sweep = self.params.get(1).clamp(0.0, 100.0) / 100.0;
        let rate = self.params.get(2).clamp(0.1, 5.0);
        let resonance = self.params.get(3).clamp(0.5, 10.0);
        let mix = self.params.get(4).clamp(0.0, 100.0) / 100.0;
        let level_gain = dcgp_level_gain(self.params.get(5));
        let phase_step = std::f32::consts::TAU * rate / sr;
        let frames = left.len().min(right.len());
        for index in 0..frames {
            if index % 64 == 0 {
                let pos = (vowel + sweep * 2.0 * (1.0 + state.phase.sin())).clamp(0.0, 4.0);
                let i0 = pos.floor() as usize;
                let i1 = (i0 + 1).min(4);
                let frac = pos - i0 as f32;
                let q = 1.5 + resonance * 0.6;
                for formant in 0..3 {
                    let freq = DCGP_VOWEL_FORMANTS[i0][formant] * (1.0 - frac)
                        + DCGP_VOWEL_FORMANTS[i1][formant] * frac;
                    let c = bandpass_coeffs(sr, freq.min(sr * 0.45), q);
                    state.filters_l[formant].set_coeffs(c);
                    state.filters_r[formant].set_coeffs(c);
                }
            }
            let dry_l = left[index];
            let dry_r = right[index];
            let mut wet_l = 0.0f32;
            let mut wet_r = 0.0f32;
            for formant in 0..3 {
                wet_l += state.filters_l[formant].process(dry_l);
                wet_r += state.filters_r[formant].process(dry_r);
            }
            let out_l = (dry_l * (1.0 - mix) + wet_l * 0.9 * mix) * level_gain;
            let out_r = (dry_r * (1.0 - mix) + wet_r * 0.9 * mix) * level_gain;
            left[index] = out_l;
            right[index] = out_r;
            state.phase += phase_step;
            if state.phase >= std::f32::consts::TAU {
                state.phase -= std::f32::consts::TAU;
            }
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCGP Freeze / Drone ----

#[derive(Debug)]
struct DcgpFreezeState {
    sample_rate: f32,
    combs_l: Vec<CombLine>,
    combs_r: Vec<CombLine>,
    ap_l: Vec<AllpassLine>,
    ap_r: Vec<AllpassLine>,
    tone_l: Biquad,
    tone_r: Biquad,
    meter_l: f32,
    meter_r: f32,
}
impl DcgpFreezeState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            combs_l: Vec::new(),
            combs_r: Vec::new(),
            ap_l: Vec::new(),
            ap_r: Vec::new(),
            tone_l: Biquad::default(),
            tone_r: Biquad::default(),
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        let sr = sr.max(8000.0);
        self.sample_rate = sr;
        let scale = sr / 44_100.0;
        let comb_max = ((1700.0 * scale * 1.2) as usize + 64).max(2048);
        let ap_max = ((350.0 * scale * 1.2) as usize + 64).max(512);
        self.combs_l = (0..4).map(|_| CombLine::new(comb_max)).collect();
        self.combs_r = (0..4).map(|_| CombLine::new(comb_max)).collect();
        self.ap_l = (0..2).map(|_| AllpassLine::new(ap_max)).collect();
        self.ap_r = (0..2).map(|_| AllpassLine::new(ap_max)).collect();
        self.tone_l = Biquad::default();
        self.tone_r = Biquad::default();
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct DcgpFreezePlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcgpFreezeState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcgpFreezePlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DcgpFreezeState::new()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DcgpFreezePlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(5).round() < 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        if state.combs_l.is_empty() {
            state.prepare(sr);
        }
        let freeze = self.params.get(0).round() >= 0.5;
        let size = self.params.get(1).clamp(0.5, 8.0);
        let tone = self.params.get(2).clamp(0.0, 100.0) / 100.0;
        let mix = self.params.get(3).clamp(0.0, 100.0) / 100.0;
        let level_gain = dcgp_level_gain(self.params.get(4));
        let scale = sr / 44_100.0;
        let comb_delays: [usize; 4] = std::array::from_fn(|i| {
            let base = [1116.0f32, 1277.0, 1422.0, 1557.0][i];
            ((base * scale) as usize).max(2)
        });
        let ap_delays: [usize; 2] = std::array::from_fn(|i| {
            let base = [556.0f32, 341.0][i];
            ((base * scale) as usize).max(2)
        });
        let spread = ((PLATE_SPREAD as f32 * scale) as usize).max(1);
        let feedbacks: [f32; 4] = std::array::from_fn(|i| {
            if freeze {
                0.998
            } else {
                let delay_s = comb_delays[i] as f32 / sr;
                (-6.907_755 * delay_s / size).exp().clamp(0.0, 0.985)
            }
        });
        let damp = (1.0 - tone).clamp(0.0, 1.0) * 0.75;
        let tone_cut = (1200.0f32 * (7000.0f32 / 1200.0f32).powf(tone)).min(sr * 0.45);
        let tone_c = lowpass_coeffs(sr, tone_cut, 0.707);
        state.tone_l.set_coeffs(tone_c);
        state.tone_r.set_coeffs(tone_c);
        let input_gain = if freeze { 0.04 } else { 1.0 };
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            let mut wet_l = 0.0f32;
            let mut wet_r = 0.0f32;
            for comb in 0..4 {
                wet_l += state.combs_l[comb].process(
                    dry_l * input_gain,
                    comb_delays[comb],
                    feedbacks[comb],
                    damp,
                );
                wet_r += state.combs_r[comb].process(
                    dry_r * input_gain,
                    comb_delays[comb] + spread,
                    feedbacks[comb],
                    damp,
                );
            }
            for ap in 0..2 {
                wet_l = state.ap_l[ap].process(wet_l, ap_delays[ap]);
                wet_r = state.ap_r[ap].process(wet_r, ap_delays[ap] + spread / 2);
            }
            wet_l *= 0.25;
            wet_r *= 0.25;
            let wet_l = state.tone_l.process(wet_l);
            let wet_r = state.tone_r.process(wet_r);
            let dry_mix = if freeze { 0.0 } else { 1.0 - mix };
            let out_l = (dry_l * dry_mix + wet_l * mix) * level_gain;
            let out_r = (dry_r * dry_mix + wet_r * mix) * level_gain;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCGP Tuner ----

#[derive(Debug)]
struct DcgpTunerState {
    sample_rate: f32,
    ring: Vec<f32>,
    write: usize,
    since_detect: usize,
    scratch: Vec<f32>,
    decimated: Vec<f32>,
    meter_l: f32,
    meter_r: f32,
}
impl DcgpTunerState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            ring: vec![0.0; 2048],
            write: 0,
            since_detect: 0,
            scratch: vec![0.0; 1024],
            decimated: vec![0.0; 512],
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        self.ring.fill(0.0);
        self.write = 0;
        self.since_detect = 0;
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct DcgpTunerPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcgpTunerState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
    tuner_freq: AtomicU32,
    tuner_midi: AtomicU32,
    tuner_cents: AtomicU32,
}
impl DcgpTunerPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DcgpTunerState::new()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
            tuner_freq: AtomicU32::new(0.0f32.to_bits()),
            tuner_midi: AtomicU32::new(0.0f32.to_bits()),
            tuner_cents: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DcgpTunerPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state_guard = lock(&self.state);
        let state = &mut *state_guard;
        let sr = state.sample_rate.max(1.0);
        if self.params.get(2).round() < 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.tuner_freq.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.tuner_midi.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.tuner_cents.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let mute = self.params.get(0).round() >= 0.5;
        let reference = self.params.get(1).clamp(430.0, 450.0);
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            let write = state.write;
            state.ring[write] = (dry_l + dry_r) * 0.5;
            state.write = (write + 1) % state.ring.len();
            state.since_detect += 1;
            if state.since_detect >= 512 {
                state.since_detect -= 512;
                if let Some(freq) = dcgp_detect_frequency(
                    sr,
                    &state.ring,
                    state.write,
                    &mut state.scratch,
                    &mut state.decimated,
                ) {
                    let midi = 69.0 + 12.0 * (freq / reference).log2();
                    let nearest = midi.round();
                    let cents = (midi - nearest) * 100.0;
                    self.tuner_freq.store(freq.to_bits(), Ordering::Relaxed);
                    self.tuner_midi.store(nearest.to_bits(), Ordering::Relaxed);
                    self.tuner_cents.store(cents.to_bits(), Ordering::Relaxed);
                } else {
                    self.tuner_freq.store(0.0f32.to_bits(), Ordering::Relaxed);
                    self.tuner_midi.store(0.0f32.to_bits(), Ordering::Relaxed);
                    self.tuner_cents.store(0.0f32.to_bits(), Ordering::Relaxed);
                }
            }
            let (out_l, out_r) = if mute { (0.0, 0.0) } else { (dry_l, dry_r) };
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
    fn tuner(&self) -> (f32, f32, f32) {
        (
            f32::from_bits(self.tuner_freq.load(Ordering::Relaxed)),
            f32::from_bits(self.tuner_midi.load(Ordering::Relaxed)),
            f32::from_bits(self.tuner_cents.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCGP Buffer ----

#[derive(Debug)]
struct DcgpBufferState {
    sample_rate: f32,
    hp_l: Biquad,
    hp_r: Biquad,
    lp_l: Biquad,
    lp_r: Biquad,
    shelf_l: Biquad,
    shelf_r: Biquad,
    meter_l: f32,
    meter_r: f32,
}
impl DcgpBufferState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            hp_l: Biquad::default(),
            hp_r: Biquad::default(),
            lp_l: Biquad::default(),
            lp_r: Biquad::default(),
            shelf_l: Biquad::default(),
            shelf_r: Biquad::default(),
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        self.hp_l = Biquad::default();
        self.hp_r = Biquad::default();
        self.lp_l = Biquad::default();
        self.lp_r = Biquad::default();
        self.shelf_l = Biquad::default();
        self.shelf_r = Biquad::default();
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct DcgpBufferPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcgpBufferState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcgpBufferPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DcgpBufferState::new()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DcgpBufferPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(4).round() < 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let level_gain = dcgp_level_gain(self.params.get(0));
        let tone = self.params.get(1).clamp(0.0, 100.0) / 100.0;
        let low_cut = self.params.get(2).clamp(20.0, 500.0);
        let presence = self.params.get(3).clamp(0.0, 100.0) / 100.0;
        let hp_c = highpass_coeffs(sr, low_cut, 0.707);
        let lp_cut = (1000.0f32 * 16.0f32.powf(tone)).min(sr * 0.45);
        let lp_c = lowpass_coeffs(sr, lp_cut, 0.707);
        let shelf_c = high_shelf_coeffs(sr, 3000.0, presence * 6.0);
        state.hp_l.set_coeffs(hp_c);
        state.hp_r.set_coeffs(hp_c);
        state.lp_l.set_coeffs(lp_c);
        state.lp_r.set_coeffs(lp_c);
        state.shelf_l.set_coeffs(shelf_c);
        state.shelf_r.set_coeffs(shelf_c);
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let l = state.hp_l.process(left[index]);
            let r = state.hp_r.process(right[index]);
            let l = state.lp_l.process(l);
            let r = state.lp_r.process(r);
            let out_l = state.shelf_l.process(l) * level_gain;
            let out_r = state.shelf_r.process(r) * level_gain;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCGP Volume ----

#[derive(Debug)]
struct DcgpVolumeState {
    sample_rate: f32,
    tone_l: Biquad,
    tone_r: Biquad,
    meter_l: f32,
    meter_r: f32,
}
impl DcgpVolumeState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            tone_l: Biquad::default(),
            tone_r: Biquad::default(),
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        self.tone_l = Biquad::default();
        self.tone_r = Biquad::default();
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct DcgpVolumePlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcgpVolumeState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcgpVolumePlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DcgpVolumeState::new()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DcgpVolumePlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(4).round() < 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let volume = self.params.get(0).clamp(0.0, 100.0) / 100.0;
        let minimum = self.params.get(1).clamp(0.0, 100.0) / 100.0;
        let tone = self.params.get(2).clamp(0.0, 100.0) / 100.0;
        let log_curve = self.params.get(3).round() >= 0.5;
        let shaped = if log_curve { volume.powf(1.8) } else { volume };
        let gain = minimum + (1.0 - minimum) * shaped;
        let tone_cut = (2000.0f32 * 8.0f32.powf(tone)).min(sr * 0.45);
        let tone_c = lowpass_coeffs(sr, tone_cut, 0.707);
        state.tone_l.set_coeffs(tone_c);
        state.tone_r.set_coeffs(tone_c);
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let out_l = state.tone_l.process(left[index] * gain);
            let out_r = state.tone_r.process(right[index] * gain);
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCGP Acoustic Sim ----

#[derive(Debug)]
struct DcgpAcousticState {
    sample_rate: f32,
    hp_l: Biquad,
    hp_r: Biquad,
    body_l: Biquad,
    body_r: Biquad,
    air_l: Biquad,
    air_r: Biquad,
    lp_l: Biquad,
    lp_r: Biquad,
    meter_l: f32,
    meter_r: f32,
}
impl DcgpAcousticState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            hp_l: Biquad::default(),
            hp_r: Biquad::default(),
            body_l: Biquad::default(),
            body_r: Biquad::default(),
            air_l: Biquad::default(),
            air_r: Biquad::default(),
            lp_l: Biquad::default(),
            lp_r: Biquad::default(),
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        self.hp_l = Biquad::default();
        self.hp_r = Biquad::default();
        self.body_l = Biquad::default();
        self.body_r = Biquad::default();
        self.air_l = Biquad::default();
        self.air_r = Biquad::default();
        self.lp_l = Biquad::default();
        self.lp_r = Biquad::default();
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct DcgpAcousticPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcgpAcousticState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcgpAcousticPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DcgpAcousticState::new()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DcgpAcousticPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(4).round() < 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let body = self.params.get(0).clamp(0.0, 100.0) / 100.0;
        let air = self.params.get(1).clamp(0.0, 100.0) / 100.0;
        let tone = self.params.get(2).clamp(0.0, 100.0) / 100.0;
        let level_gain = dcgp_level_gain(self.params.get(3));
        let hp_c = highpass_coeffs(sr, 70.0, 0.707);
        let body_c = peaking_coeffs(sr, 180.0, body * 8.0, 1.2);
        let air_c = high_shelf_coeffs(sr, 4500.0, air * 6.0);
        let tone_cut = (2500.0f32 * 4.0f32.powf(tone)).min(sr * 0.45);
        let lp_c = lowpass_coeffs(sr, tone_cut, 0.707);
        state.hp_l.set_coeffs(hp_c);
        state.hp_r.set_coeffs(hp_c);
        state.body_l.set_coeffs(body_c);
        state.body_r.set_coeffs(body_c);
        state.air_l.set_coeffs(air_c);
        state.air_r.set_coeffs(air_c);
        state.lp_l.set_coeffs(lp_c);
        state.lp_r.set_coeffs(lp_c);
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let l = state.hp_l.process(left[index]);
            let r = state.hp_r.process(right[index]);
            let l = state.body_l.process(l);
            let r = state.body_r.process(r);
            let l = state.air_l.process(l);
            let r = state.air_r.process(r);
            let out_l = state.lp_l.process(l) * level_gain;
            let out_r = state.lp_r.process(r) * level_gain;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCGP Bass Driver ----

#[derive(Debug)]
struct DcgpBassDriverState {
    sample_rate: f32,
    split_l: Biquad,
    split_r: Biquad,
    shelf_l: Biquad,
    shelf_r: Biquad,
    tone_l: Biquad,
    tone_r: Biquad,
    meter_l: f32,
    meter_r: f32,
}
impl DcgpBassDriverState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            split_l: Biquad::default(),
            split_r: Biquad::default(),
            shelf_l: Biquad::default(),
            shelf_r: Biquad::default(),
            tone_l: Biquad::default(),
            tone_r: Biquad::default(),
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        self.split_l = Biquad::default();
        self.split_r = Biquad::default();
        self.shelf_l = Biquad::default();
        self.shelf_r = Biquad::default();
        self.tone_l = Biquad::default();
        self.tone_r = Biquad::default();
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct DcgpBassDriverPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcgpBassDriverState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcgpBassDriverPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DcgpBassDriverState::new()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DcgpBassDriverPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(5).round() < 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let drive = self.params.get(0).clamp(0.0, 100.0) / 100.0;
        let drive_gain = 1.0 + drive.powf(1.4) * 22.0;
        let blend = self.params.get(1).clamp(0.0, 100.0) / 100.0;
        let low_boost = self.params.get(2).clamp(0.0, 100.0) / 100.0;
        let tone = self.params.get(3).clamp(0.0, 100.0) / 100.0;
        let level_gain = dcgp_level_gain(self.params.get(4));
        let split_c = lowpass_coeffs(sr, 150.0, 0.707);
        let shelf_c = low_shelf_coeffs(sr, 100.0, low_boost * 10.0);
        let tone_cut = (1000.0f32 * 8.0f32.powf(tone)).min(sr * 0.45);
        let tone_c = lowpass_coeffs(sr, tone_cut, 0.707);
        state.split_l.set_coeffs(split_c);
        state.split_r.set_coeffs(split_c);
        state.shelf_l.set_coeffs(shelf_c);
        state.shelf_r.set_coeffs(shelf_c);
        state.tone_l.set_coeffs(tone_c);
        state.tone_r.set_coeffs(tone_c);
        let shape = |x: f32| -> f32 {
            let g = x * drive_gain;
            if g >= 0.0 {
                (g * 1.1).tanh() / 1.1
            } else {
                g.tanh()
            }
        };
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            let low_l = state.split_l.process(dry_l);
            let low_r = state.split_r.process(dry_r);
            let wet_l = low_l + shape(dry_l - low_l) * 0.9;
            let wet_r = low_r + shape(dry_r - low_r) * 0.9;
            let mixed_l = dry_l * (1.0 - blend) + wet_l * blend;
            let mixed_r = dry_r * (1.0 - blend) + wet_r * blend;
            let l = state.shelf_l.process(mixed_l);
            let r = state.shelf_r.process(mixed_r);
            let out_l = state.tone_l.process(l) * level_gain;
            let out_r = state.tone_r.process(r) * level_gain;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCGP Bass Preamp ----

#[derive(Debug)]
struct DcgpBassPreampState {
    sample_rate: f32,
    hp_l: Biquad,
    hp_r: Biquad,
    bass_l: Biquad,
    bass_r: Biquad,
    mid_l: Biquad,
    mid_r: Biquad,
    treble_l: Biquad,
    treble_r: Biquad,
    meter_l: f32,
    meter_r: f32,
}
impl DcgpBassPreampState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            hp_l: Biquad::default(),
            hp_r: Biquad::default(),
            bass_l: Biquad::default(),
            bass_r: Biquad::default(),
            mid_l: Biquad::default(),
            mid_r: Biquad::default(),
            treble_l: Biquad::default(),
            treble_r: Biquad::default(),
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        self.hp_l = Biquad::default();
        self.hp_r = Biquad::default();
        self.bass_l = Biquad::default();
        self.bass_r = Biquad::default();
        self.mid_l = Biquad::default();
        self.mid_r = Biquad::default();
        self.treble_l = Biquad::default();
        self.treble_r = Biquad::default();
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct DcgpBassPreampPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcgpBassPreampState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcgpBassPreampPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DcgpBassPreampState::new()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DcgpBassPreampPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(5).round() < 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let drive = self.params.get(0).clamp(0.0, 100.0) / 100.0;
        let bass = self.params.get(1).clamp(-15.0, 15.0);
        let mid = self.params.get(2).clamp(-15.0, 15.0);
        let treble = self.params.get(3).clamp(-15.0, 15.0);
        let level_gain = dcgp_level_gain(self.params.get(4));
        let drive_gain = 1.0 + drive * 9.0;
        let hp_c = highpass_coeffs(sr, 40.0, 0.707);
        let bass_c = low_shelf_coeffs(sr, 100.0, bass);
        let mid_c = peaking_coeffs(sr, 700.0, mid, 0.8);
        let treble_c = high_shelf_coeffs(sr, 3500.0, treble);
        state.hp_l.set_coeffs(hp_c);
        state.hp_r.set_coeffs(hp_c);
        state.bass_l.set_coeffs(bass_c);
        state.bass_r.set_coeffs(bass_c);
        state.mid_l.set_coeffs(mid_c);
        state.mid_r.set_coeffs(mid_c);
        state.treble_l.set_coeffs(treble_c);
        state.treble_r.set_coeffs(treble_c);
        let drive_mix = drive * 0.6;
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let l = state.hp_l.process(left[index]);
            let r = state.hp_r.process(right[index]);
            let dl = (l * drive_gain).tanh();
            let dr = (r * drive_gain).tanh();
            let l = l * (1.0 - drive_mix) + dl * drive_mix;
            let r = r * (1.0 - drive_mix) + dr * drive_mix;
            let l = state.bass_l.process(l);
            let r = state.bass_r.process(r);
            let l = state.mid_l.process(l);
            let r = state.mid_r.process(r);
            let out_l = state.treble_l.process(l) * level_gain;
            let out_r = state.treble_r.process(r) * level_gain;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCGP Amp-in-a-Box (generic plugin for five voicings) ----

#[derive(Debug)]
struct DcgpAmpBoxState {
    sample_rate: f32,
    prev_l: f32,
    prev_r: f32,
    hp_l: Biquad,
    hp_r: Biquad,
    bass_l: Biquad,
    bass_r: Biquad,
    mid_l: Biquad,
    mid_r: Biquad,
    treble_l: Biquad,
    treble_r: Biquad,
    cab_l: Biquad,
    cab_r: Biquad,
    lp_l: f32,
    lp_r: f32,
    meter_l: f32,
    meter_r: f32,
}
impl DcgpAmpBoxState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            prev_l: 0.0,
            prev_r: 0.0,
            hp_l: Biquad::default(),
            hp_r: Biquad::default(),
            bass_l: Biquad::default(),
            bass_r: Biquad::default(),
            mid_l: Biquad::default(),
            mid_r: Biquad::default(),
            treble_l: Biquad::default(),
            treble_r: Biquad::default(),
            cab_l: Biquad::default(),
            cab_r: Biquad::default(),
            lp_l: 0.0,
            lp_r: 0.0,
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        self.prev_l = 0.0;
        self.prev_r = 0.0;
        self.hp_l = Biquad::default();
        self.hp_r = Biquad::default();
        self.bass_l = Biquad::default();
        self.bass_r = Biquad::default();
        self.mid_l = Biquad::default();
        self.mid_r = Biquad::default();
        self.treble_l = Biquad::default();
        self.treble_r = Biquad::default();
        self.cab_l = Biquad::default();
        self.cab_r = Biquad::default();
        self.lp_l = 0.0;
        self.lp_r = 0.0;
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct DcgpAmpBoxPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcgpAmpBoxState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcgpAmpBoxPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DcgpAmpBoxState::new()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DcgpAmpBoxPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(5).round() < 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            state.lp_l = 0.0;
            state.lp_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let (gain_mult, hp_hz, bass_shift, mid_shift, treble_shift, cab_cut, asym) =
            match self.info.id {
                "dcgp-tweed-box" => (
                    3.5f32, 85.0f32, 1.15f32, 1.10f32, 0.85f32, 4300.0f32, 1.12f32,
                ),
                "dcgp-british-box" => (7.0, 90.0, 1.0, 1.2, 1.05, 4000.0, 1.0),
                "dcgp-clean-box" => (2.2, 70.0, 1.0, 0.95, 1.15, 5200.0, 1.05),
                "dcgp-lead-box" => (12.0, 120.0, 1.05, 1.15, 1.0, 3800.0, 1.2),
                _ => (18.0, 140.0, 1.15, 0.9, 1.1, 3600.0, 1.25),
            };
        let drive = self.params.get(0).clamp(0.0, 100.0) / 100.0;
        let bass = self.params.get(1).clamp(-15.0, 15.0) * bass_shift;
        let mid = self.params.get(2).clamp(-15.0, 15.0) * mid_shift;
        let treble = self.params.get(3).clamp(-15.0, 15.0) * treble_shift;
        let level_gain = dcgp_level_gain(self.params.get(4));
        let drive_gain = 1.0 + drive.powf(1.4) * 28.0 * gain_mult;
        let factor = 4usize;
        let sr_os = sr * factor as f32;
        let hp_c = highpass_coeffs(sr_os, hp_hz, 0.707);
        let bass_c = low_shelf_coeffs(sr_os, 120.0, bass);
        let mid_c = peaking_coeffs(sr_os, 750.0, mid, 0.9);
        let treble_c = high_shelf_coeffs(sr_os, 3000.0, treble);
        let cab_c = lowpass_coeffs(sr_os, cab_cut, 0.707);
        state.hp_l.set_coeffs(hp_c);
        state.hp_r.set_coeffs(hp_c);
        state.bass_l.set_coeffs(bass_c);
        state.bass_r.set_coeffs(bass_c);
        state.mid_l.set_coeffs(mid_c);
        state.mid_r.set_coeffs(mid_c);
        state.treble_l.set_coeffs(treble_c);
        state.treble_r.set_coeffs(treble_c);
        state.cab_l.set_coeffs(cab_c);
        state.cab_r.set_coeffs(cab_c);
        let lp_coeff = 1.0 - (-std::f32::consts::TAU * (sr * 0.42) / sr).exp();
        let shape = |x: f32| -> f32 {
            let g = x * drive_gain;
            let y = if g >= 0.0 {
                (g * asym).tanh() / asym
            } else {
                g.tanh()
            };
            (y * 1.15).tanh()
        };
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            let prev_l = state.prev_l;
            let prev_r = state.prev_r;
            let mut acc_l = 0.0f32;
            let mut acc_r = 0.0f32;
            for sub in 1..=factor {
                let t = sub as f32 / factor as f32;
                let il = prev_l + (dry_l - prev_l) * t;
                let ir = prev_r + (dry_r - prev_r) * t;
                let hl = state.hp_l.process(il);
                let hr = state.hp_r.process(ir);
                let sl = shape(hl);
                let sr_ = shape(hr);
                let bl = state.bass_l.process(sl);
                let br = state.bass_r.process(sr_);
                let ml = state.mid_l.process(bl);
                let mr = state.mid_r.process(br);
                let tl = state.treble_l.process(ml);
                let tr = state.treble_r.process(mr);
                acc_l += state.cab_l.process(tl);
                acc_r += state.cab_r.process(tr);
            }
            state.prev_l = dry_l;
            state.prev_r = dry_r;
            let wet_l = acc_l / factor as f32;
            let wet_r = acc_r / factor as f32;
            state.lp_l += lp_coeff * (wet_l - state.lp_l);
            state.lp_r += lp_coeff * (wet_r - state.lp_r);
            let out_l = state.lp_l * level_gain;
            let out_r = state.lp_r * level_gain;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCGP Cab Sim ----

#[derive(Debug)]
struct DcgpCabSimState {
    sample_rate: f32,
    hp_l: Biquad,
    hp_r: Biquad,
    res_l: Biquad,
    res_r: Biquad,
    pres_l: Biquad,
    pres_r: Biquad,
    lp_l: Biquad,
    lp_r: Biquad,
    tone_l: Biquad,
    tone_r: Biquad,
    ref_l: Vec<f32>,
    ref_r: Vec<f32>,
    ref_write: usize,
    meter_l: f32,
    meter_r: f32,
}
impl DcgpCabSimState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            hp_l: Biquad::default(),
            hp_r: Biquad::default(),
            res_l: Biquad::default(),
            res_r: Biquad::default(),
            pres_l: Biquad::default(),
            pres_r: Biquad::default(),
            lp_l: Biquad::default(),
            lp_r: Biquad::default(),
            tone_l: Biquad::default(),
            tone_r: Biquad::default(),
            ref_l: Vec::new(),
            ref_r: Vec::new(),
            ref_write: 0,
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        let sr = sr.max(8000.0);
        self.sample_rate = sr;
        self.hp_l = Biquad::default();
        self.hp_r = Biquad::default();
        self.res_l = Biquad::default();
        self.res_r = Biquad::default();
        self.pres_l = Biquad::default();
        self.pres_r = Biquad::default();
        self.lp_l = Biquad::default();
        self.lp_r = Biquad::default();
        self.tone_l = Biquad::default();
        self.tone_r = Biquad::default();
        let len = ((0.02 * sr) as usize).max(512);
        self.ref_l = vec![0.0; len];
        self.ref_r = vec![0.0; len];
        self.ref_write = 0;
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct DcgpCabSimPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcgpCabSimState>,
    ir: Mutex<DcirIrHost>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcgpCabSimPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        let mut ir = DcirIrHost::new();
        ir.restore(info.id, 44_100.0);
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DcgpCabSimState::new()),
            ir: Mutex::new(ir),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DcgpCabSimPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(5).round() < 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        if state.ref_l.is_empty() {
            state.prepare(sr);
        }
        let mix = self.params.get(3).clamp(0.0, 100.0) / 100.0;
        let level_gain = dcgp_level_gain(self.params.get(4));
        if self.params.get(6).round() >= 0.5 {
            let mut host = lock(&self.ir);
            if host.ready() {
                let frames = left.len().min(right.len());
                for index in 0..frames {
                    let dry_l = left[index];
                    let dry_r = right[index];
                    let (wet_l, wet_r) = host.process(dry_l, dry_r, sr);
                    let out_l = (dry_l * (1.0 - mix) + wet_l * mix) * level_gain;
                    let out_r = (dry_r * (1.0 - mix) + wet_r * mix) * level_gain;
                    left[index] = out_l;
                    right[index] = out_r;
                    state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
                    state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
                }
                self.meter_l
                    .store(state.meter_l.to_bits(), Ordering::Relaxed);
                self.meter_r
                    .store(state.meter_r.to_bits(), Ordering::Relaxed);
                return;
            }
        }
        let cab = self.params.get(0).round().clamp(0.0, 4.0) as usize;
        let mic = self.params.get(1).round().clamp(0.0, 5.0) as usize;
        let tone = self.params.get(2).clamp(0.0, 100.0) / 100.0;
        let (cutoff, res_freq, res_gain, low_cut, tap_ms) = match cab {
            0 => (5200.0f32, 120.0f32, 3.0f32, 70.0f32, 3.0f32),
            1 => (4200.0, 110.0, 5.0, 60.0, 2.0),
            2 => (4600.0, 130.0, 4.0, 65.0, 2.6),
            3 => (3800.0, 100.0, 6.0, 55.0, 1.6),
            _ => (3400.0, 85.0, 6.0, 40.0, 2.4),
        };
        let (mic_cut, pres_gain) = match mic {
            1 => (cutoff * 0.78, -1.0f32),
            2 => (cutoff * 1.15, 4.0f32),
            3 => (cutoff * 0.95, -0.5f32),
            4 => (cutoff * 0.72, -1.0f32),
            5 => (cutoff * 0.85, 1.0f32),
            _ => (cutoff, 2.0f32),
        };
        let tone_cut = (mic_cut * (0.75 + tone * 0.65)).min(sr * 0.45);
        let hp_c = highpass_coeffs(sr, low_cut, 0.707);
        let res_c = peaking_coeffs(sr, res_freq, res_gain, 1.3);
        let pres_c = peaking_coeffs(sr, 3000.0, pres_gain, 1.2);
        let lp_c = lowpass_coeffs(sr, mic_cut.min(sr * 0.45), 0.707);
        let tone_c = lowpass_coeffs(sr, tone_cut, 0.707);
        state.hp_l.set_coeffs(hp_c);
        state.hp_r.set_coeffs(hp_c);
        state.res_l.set_coeffs(res_c);
        state.res_r.set_coeffs(res_c);
        state.pres_l.set_coeffs(pres_c);
        state.pres_r.set_coeffs(pres_c);
        state.lp_l.set_coeffs(lp_c);
        state.lp_r.set_coeffs(lp_c);
        state.tone_l.set_coeffs(tone_c);
        state.tone_r.set_coeffs(tone_c);
        let tap = ((tap_ms * 0.001 * sr) as usize).max(2);
        let len = state.ref_l.len();
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            let write = state.ref_write;
            state.ref_l[write] = dry_l;
            state.ref_r[write] = dry_r;
            let tap1 = (write + len - tap) % len;
            let tap2 = (write + len - (tap * 2).min(len - 2).max(2)) % len;
            let refl_l = state.ref_l[tap1] * 0.22 + state.ref_l[tap2] * 0.12;
            let refl_r = state.ref_r[tap1] * 0.22 + state.ref_r[tap2] * 0.12;
            state.ref_write = (write + 1) % len;
            let l = state.hp_l.process(dry_l);
            let r = state.hp_r.process(dry_r);
            let l = state.res_l.process(l);
            let r = state.res_r.process(r);
            let l = state.pres_l.process(l);
            let r = state.pres_r.process(r);
            let l = state.lp_l.process(l);
            let r = state.lp_r.process(r);
            let wet_l = state.tone_l.process(l + refl_l);
            let wet_r = state.tone_r.process(r + refl_r);
            let out_l = (dry_l * (1.0 - mix) + wet_l * mix) * level_gain;
            let out_r = (dry_r * (1.0 - mix) + wet_r * mix) * level_gain;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
    fn load_ir_file(&self, path: &str) -> Result<String, String> {
        let sr = lock(&self.state).sample_rate.max(8000.0);
        let mut host = lock(&self.ir);
        let name = host.load_wav(path, sr)?;
        save_ir_path(self.info.id, path);
        Ok(name)
    }
    fn ir_name(&self) -> String {
        lock(&self.ir).name.clone()
    }
}

// ---------------------------------------------------------------------------
// DCAMP Guitar Amp Heads & Cabinets processors
// ---------------------------------------------------------------------------

#[derive(Debug)]
struct DcampAmpState {
    sample_rate: f32,
    prev_l: f32,
    prev_r: f32,
    hp_l: Biquad,
    hp_r: Biquad,
    bright_l: Biquad,
    bright_r: Biquad,
    bass_l: Biquad,
    bass_r: Biquad,
    mid_l: Biquad,
    mid_r: Biquad,
    treble_l: Biquad,
    treble_r: Biquad,
    presence_l: Biquad,
    presence_r: Biquad,
    lp_l: f32,
    lp_r: f32,
    meter_l: f32,
    meter_r: f32,
}
impl DcampAmpState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            prev_l: 0.0,
            prev_r: 0.0,
            hp_l: Biquad::default(),
            hp_r: Biquad::default(),
            bright_l: Biquad::default(),
            bright_r: Biquad::default(),
            bass_l: Biquad::default(),
            bass_r: Biquad::default(),
            mid_l: Biquad::default(),
            mid_r: Biquad::default(),
            treble_l: Biquad::default(),
            treble_r: Biquad::default(),
            presence_l: Biquad::default(),
            presence_r: Biquad::default(),
            lp_l: 0.0,
            lp_r: 0.0,
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        self.prev_l = 0.0;
        self.prev_r = 0.0;
        self.hp_l = Biquad::default();
        self.hp_r = Biquad::default();
        self.bright_l = Biquad::default();
        self.bright_r = Biquad::default();
        self.bass_l = Biquad::default();
        self.bass_r = Biquad::default();
        self.mid_l = Biquad::default();
        self.mid_r = Biquad::default();
        self.treble_l = Biquad::default();
        self.treble_r = Biquad::default();
        self.presence_l = Biquad::default();
        self.presence_r = Biquad::default();
        self.lp_l = 0.0;
        self.lp_r = 0.0;
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct DcampAmpPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcampAmpState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcampAmpPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DcampAmpState::new()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DcampAmpPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(7).round() < 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            state.lp_l = 0.0;
            state.lp_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        let (
            gain_mult,
            mid_freq,
            bass_shift,
            mid_shift,
            treble_shift,
            pres_shift,
            asym,
            hp_hz,
            out_trim,
        ) = match self.info.id {
            "dcamp-tweed" => (
                1.6f32, 600.0f32, 1.1f32, 1.15f32, 0.85f32, 0.6f32, 1.12f32, 80.0f32, 0.9f32,
            ),
            "dcamp-blackface" => (1.2, 650.0, 1.0, 1.0, 1.1, 0.8, 1.05, 70.0, 0.95),
            "dcamp-chime" => (1.4, 800.0, 0.9, 1.25, 1.15, 0.7, 1.0, 90.0, 0.9),
            "dcamp-plexi" => (2.4, 750.0, 1.0, 1.2, 1.05, 0.9, 1.0, 85.0, 0.8),
            "dcamp-jcm" => (3.2, 800.0, 1.05, 1.15, 1.05, 1.0, 1.15, 95.0, 0.75),
            "dcamp-modern" => (4.5, 700.0, 1.15, 0.95, 1.1, 1.1, 1.25, 110.0, 0.7),
            "dcamp-dumble" => (1.5, 650.0, 1.05, 1.05, 0.95, 0.75, 1.0, 75.0, 0.95),
            "dcamp-orange" => (2.8, 700.0, 1.15, 1.05, 1.0, 0.9, 1.12, 95.0, 0.8),
            "dcamp-mark" => (4.0, 650.0, 1.1, 0.9, 1.05, 1.05, 1.2, 105.0, 0.7),
            "dcamp-hiwatt" => (1.7, 700.0, 1.0, 1.1, 1.05, 0.85, 1.0, 75.0, 0.95),
            "dcamp-supro" => (2.0, 600.0, 1.0, 1.2, 0.9, 0.65, 1.1, 85.0, 0.9),
            "dcamp-bassman" => (1.8, 550.0, 1.15, 1.0, 0.95, 0.65, 1.08, 55.0, 0.92),
            _ => (1.8, 500.0, 1.2, 0.9, 0.9, 0.5, 1.1, 35.0, 0.95),
        };
        let gain = self.params.get(0).clamp(0.0, 100.0) / 100.0;
        let drive_gain = 1.0 + gain.powf(1.6) * 24.0 * gain_mult;
        let bass = self.params.get(1).clamp(-15.0, 15.0) * bass_shift;
        let mid = self.params.get(2).clamp(-15.0, 15.0) * mid_shift;
        let treble = self.params.get(3).clamp(-15.0, 15.0) * treble_shift;
        let presence = self.params.get(4).clamp(-15.0, 15.0) * pres_shift;
        let master = (self.params.get(5).clamp(0.0, 100.0) / 100.0).powf(1.2) * 1.2;
        let bright = self.params.get(6).round() >= 0.5;
        let factor = 4usize;
        let sr_os = sr * factor as f32;
        let hp_c = highpass_coeffs(sr_os, hp_hz, 0.707);
        let bright_c = high_shelf_coeffs(sr_os, 3500.0, if bright { 3.5 } else { 0.0 });
        let bass_c = low_shelf_coeffs(sr_os, 100.0, bass);
        let mid_c = peaking_coeffs(sr_os, mid_freq, mid, 0.9);
        let treble_c = high_shelf_coeffs(sr_os, 3000.0, treble);
        let pres_c = high_shelf_coeffs(sr_os, 5000.0, presence);
        state.hp_l.set_coeffs(hp_c);
        state.hp_r.set_coeffs(hp_c);
        state.bright_l.set_coeffs(bright_c);
        state.bright_r.set_coeffs(bright_c);
        state.bass_l.set_coeffs(bass_c);
        state.bass_r.set_coeffs(bass_c);
        state.mid_l.set_coeffs(mid_c);
        state.mid_r.set_coeffs(mid_c);
        state.treble_l.set_coeffs(treble_c);
        state.treble_r.set_coeffs(treble_c);
        state.presence_l.set_coeffs(pres_c);
        state.presence_r.set_coeffs(pres_c);
        let lp_coeff = 1.0 - (-std::f32::consts::TAU * (sr * 0.42) / sr).exp();
        let shape = |x: f32| -> f32 {
            let g = x * drive_gain;
            let y = if g >= 0.0 {
                (g * asym).tanh() / asym
            } else {
                g.tanh()
            };
            (y * 1.15).tanh()
        };
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            let prev_l = state.prev_l;
            let prev_r = state.prev_r;
            let mut acc_l = 0.0f32;
            let mut acc_r = 0.0f32;
            for sub in 1..=factor {
                let t = sub as f32 / factor as f32;
                let il = prev_l + (dry_l - prev_l) * t;
                let ir = prev_r + (dry_r - prev_r) * t;
                let hl = state.hp_l.process(il);
                let hr = state.hp_r.process(ir);
                let sl = shape(hl);
                let sr_ = shape(hr);
                let bl = state.bright_l.process(sl);
                let br = state.bright_r.process(sr_);
                let bl = state.bass_l.process(bl);
                let br = state.bass_r.process(br);
                let ml = state.mid_l.process(bl);
                let mr = state.mid_r.process(br);
                let tl = state.treble_l.process(ml);
                let tr = state.treble_r.process(mr);
                acc_l += state.presence_l.process(tl);
                acc_r += state.presence_r.process(tr);
            }
            state.prev_l = dry_l;
            state.prev_r = dry_r;
            let wet_l = acc_l / factor as f32;
            let wet_r = acc_r / factor as f32;
            state.lp_l += lp_coeff * (wet_l - state.lp_l);
            state.lp_r += lp_coeff * (wet_r - state.lp_r);
            let out_l = (state.lp_l * master * out_trim).tanh();
            let out_r = (state.lp_r * master * out_trim).tanh();
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
}

// ---- DCAMP Cabinets ----

#[derive(Debug)]
struct DcampCabState {
    sample_rate: f32,
    hp_l: Biquad,
    hp_r: Biquad,
    res_l: Biquad,
    res_r: Biquad,
    cab_l: Biquad,
    cab_r: Biquad,
    prox_l: Biquad,
    prox_r: Biquad,
    pres_l: Biquad,
    pres_r: Biquad,
    lp_l: Biquad,
    lp_r: Biquad,
    room_l: Vec<f32>,
    room_r: Vec<f32>,
    room_write: usize,
    meter_l: f32,
    meter_r: f32,
}
impl DcampCabState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            hp_l: Biquad::default(),
            hp_r: Biquad::default(),
            res_l: Biquad::default(),
            res_r: Biquad::default(),
            cab_l: Biquad::default(),
            cab_r: Biquad::default(),
            prox_l: Biquad::default(),
            prox_r: Biquad::default(),
            pres_l: Biquad::default(),
            pres_r: Biquad::default(),
            lp_l: Biquad::default(),
            lp_r: Biquad::default(),
            room_l: Vec::new(),
            room_r: Vec::new(),
            room_write: 0,
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        let sr = sr.max(8000.0);
        self.sample_rate = sr;
        self.hp_l = Biquad::default();
        self.hp_r = Biquad::default();
        self.res_l = Biquad::default();
        self.res_r = Biquad::default();
        self.cab_l = Biquad::default();
        self.cab_r = Biquad::default();
        self.prox_l = Biquad::default();
        self.prox_r = Biquad::default();
        self.pres_l = Biquad::default();
        self.pres_r = Biquad::default();
        self.lp_l = Biquad::default();
        self.lp_r = Biquad::default();
        let len = ((0.09 * sr) as usize).max(1024);
        self.room_l = vec![0.0; len];
        self.room_r = vec![0.0; len];
        self.room_write = 0;
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct DcampCabPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcampCabState>,
    ir: Mutex<DcirIrHost>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcampCabPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        let mut ir = DcirIrHost::new();
        ir.restore(info.id, 44_100.0);
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DcampCabState::new()),
            ir: Mutex::new(ir),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DcampCabPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(5).round() < 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        if state.room_l.is_empty() {
            state.prepare(sr);
        }
        let level_gain = dcgp_level_gain(self.params.get(4));
        if self.params.get(6).round() >= 0.5 {
            let mut host = lock(&self.ir);
            if host.ready() {
                let frames = left.len().min(right.len());
                for index in 0..frames {
                    let dry_l = left[index];
                    let dry_r = right[index];
                    let (wet_l, wet_r) = host.process(dry_l, dry_r, sr);
                    let out_l = wet_l * level_gain;
                    let out_r = wet_r * level_gain;
                    left[index] = out_l;
                    right[index] = out_r;
                    state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
                    state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
                }
                self.meter_l
                    .store(state.meter_l.to_bits(), Ordering::Relaxed);
                self.meter_r
                    .store(state.meter_r.to_bits(), Ordering::Relaxed);
                return;
            }
        }
        let (
            low_cut,
            res_freq,
            res_gain,
            cab_freq,
            cab_gain,
            pres_freq,
            pres_gain,
            hf_cut,
            room1_ms,
            room2_ms,
        ) = match self.info.id {
            "dcamp-cab-tweed-112" => (
                65.0f32, 115.0f32, 4.0f32, 220.0f32, 2.0f32, 2800.0f32, 2.0f32, 4800.0f32, 28.0f32,
                43.0f32,
            ),
            "dcamp-cab-blackface-112" => (
                70.0, 125.0, 3.0, 250.0, 1.5, 3200.0, 2.5, 5400.0, 26.0, 40.0,
            ),
            "dcamp-cab-british-212" => (
                60.0, 105.0, 5.0, 190.0, 3.0, 2500.0, 2.0, 4300.0, 18.0, 29.0,
            ),
            "dcamp-cab-greenback-412" => (
                55.0, 100.0, 6.0, 180.0, 3.0, 2400.0, 2.0, 3900.0, 14.0, 23.0,
            ),
            "dcamp-cab-v30-412" => (55.0, 95.0, 5.0, 170.0, 3.0, 3000.0, 3.0, 4100.0, 13.0, 21.0),
            "dcamp-cab-1x8" => (
                90.0, 150.0, 3.0, 280.0, 2.0, 3000.0, 2.0, 5000.0, 20.0, 32.0,
            ),
            "dcamp-cab-1x10" => (
                80.0, 135.0, 3.5, 260.0, 2.0, 2900.0, 2.0, 4900.0, 22.0, 35.0,
            ),
            "dcamp-cab-1x15-bass" => (35.0, 70.0, 6.0, 140.0, 3.0, 2000.0, 1.5, 3200.0, 24.0, 38.0),
            "dcamp-cab-2x10-bass" => (45.0, 95.0, 5.0, 170.0, 2.5, 2300.0, 2.0, 3500.0, 18.0, 29.0),
            "dcamp-cab-2x12-open" => (
                60.0, 110.0, 4.0, 200.0, 2.0, 2700.0, 2.0, 4500.0, 24.0, 38.0,
            ),
            "dcamp-cab-4x12-alnico" => (
                55.0, 100.0, 5.0, 180.0, 2.5, 2600.0, 2.5, 4000.0, 15.0, 25.0,
            ),
            _ => (40.0, 85.0, 6.0, 150.0, 3.0, 2200.0, 1.5, 3400.0, 20.0, 32.0),
        };
        let mic = self.params.get(0).round().clamp(0.0, 5.0) as usize;
        let (mic_hf, mic_pres) = match mic {
            1 => (0.78f32, -2.0f32),
            2 => (1.12, 3.0),
            3 => (0.95, -0.5),
            4 => (0.72, -1.0),
            5 => (0.85, 1.0),
            _ => (1.0, 1.5),
        };
        let position = self.params.get(1).clamp(0.0, 100.0) / 100.0;
        let distance = self.params.get(2).clamp(0.0, 100.0) / 100.0;
        let room_amt = self.params.get(3).clamp(0.0, 100.0) / 100.0;
        let pres_db = (pres_gain + mic_pres) - position * 4.0 - distance * 1.5;
        let res_db = res_gain + position * 1.0;
        let prox_db = 3.0 * (1.0 - distance) - distance;
        let hf = (hf_cut * mic_hf * (1.0 - position * 0.12) * (1.0 - distance * 0.08))
            .clamp(1500.0, sr * 0.45);
        let hp_c = highpass_coeffs(sr, low_cut, 0.707);
        let res_c = peaking_coeffs(sr, res_freq, res_db, 1.3);
        let cab_c = peaking_coeffs(sr, cab_freq, cab_gain, 1.5);
        let prox_c = low_shelf_coeffs(sr, 140.0, prox_db);
        let pres_c = peaking_coeffs(sr, pres_freq, pres_db, 1.2);
        let lp_c = lowpass_coeffs(sr, hf, 0.707);
        state.hp_l.set_coeffs(hp_c);
        state.hp_r.set_coeffs(hp_c);
        state.res_l.set_coeffs(res_c);
        state.res_r.set_coeffs(res_c);
        state.cab_l.set_coeffs(cab_c);
        state.cab_r.set_coeffs(cab_c);
        state.prox_l.set_coeffs(prox_c);
        state.prox_r.set_coeffs(prox_c);
        state.pres_l.set_coeffs(pres_c);
        state.pres_r.set_coeffs(pres_c);
        state.lp_l.set_coeffs(lp_c);
        state.lp_r.set_coeffs(lp_c);
        let room_len = state.room_l.len();
        let tap1 = ((room1_ms * 0.001 * sr) as usize).max(2).min(room_len - 2);
        let tap2 = ((room2_ms * 0.001 * sr) as usize).max(3).min(room_len - 2);
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            let write = state.room_write;
            state.room_l[write] = dry_l;
            state.room_r[write] = dry_r;
            let read1 = (write + room_len - tap1) % room_len;
            let read2 = (write + room_len - tap2) % room_len;
            let room_l = state.room_l[read1] * 0.55 + state.room_l[read2] * 0.35;
            let room_r = state.room_r[read1] * 0.55 + state.room_r[read2] * 0.35;
            state.room_write = (write + 1) % room_len;
            let l = state.hp_l.process(dry_l);
            let r = state.hp_r.process(dry_r);
            let l = state.res_l.process(l);
            let r = state.res_r.process(r);
            let l = state.cab_l.process(l);
            let r = state.cab_r.process(r);
            let l = state.prox_l.process(l);
            let r = state.prox_r.process(r);
            let l = state.pres_l.process(l);
            let r = state.pres_r.process(r);
            let l = state.lp_l.process(l + room_l * room_amt * 0.5);
            let r = state.lp_r.process(r + room_r * room_amt * 0.5);
            let out_l = l * level_gain;
            let out_r = r * level_gain;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
    fn load_ir_file(&self, path: &str) -> Result<String, String> {
        let sr = lock(&self.state).sample_rate.max(8000.0);
        let mut host = lock(&self.ir);
        let name = host.load_wav(path, sr)?;
        save_ir_path(self.info.id, path);
        Ok(name)
    }
    fn ir_name(&self) -> String {
        lock(&self.ir).name.clone()
    }
}

// ---------------------------------------------------------------------------
// External IR loader helpers + DCGP Looper + DCS Spectrogram/Oscilloscope
// ---------------------------------------------------------------------------

const DCIR_HOP: usize = 256;
const DCIR_N: usize = 512;
const DCIR_BINS: usize = 257;

#[derive(Debug)]
struct DcirConvolver {
    partitions: usize,
    fdl_write: usize,
    ir_l_re: Vec<f32>,
    ir_l_im: Vec<f32>,
    ir_r_re: Vec<f32>,
    ir_r_im: Vec<f32>,
    fdl_l_re: Vec<f32>,
    fdl_l_im: Vec<f32>,
    fdl_r_re: Vec<f32>,
    fdl_r_im: Vec<f32>,
    in_l: Vec<f32>,
    in_r: Vec<f32>,
    in_count: usize,
    out_l: Vec<f32>,
    out_r: Vec<f32>,
    out_read: usize,
    overlap_l: Vec<f32>,
    overlap_r: Vec<f32>,
    work_re: Vec<f32>,
    work_im: Vec<f32>,
    scratch_out_l_re: Vec<f32>,
    scratch_out_l_im: Vec<f32>,
    scratch_out_r_re: Vec<f32>,
    scratch_out_r_im: Vec<f32>,
    scratch_in_l_re: Vec<f32>,
    scratch_in_l_im: Vec<f32>,
    scratch_in_r_re: Vec<f32>,
    scratch_in_r_im: Vec<f32>,
    active: bool,
}
impl DcirConvolver {
    fn new() -> Self {
        Self {
            partitions: 0,
            fdl_write: 0,
            ir_l_re: Vec::new(),
            ir_l_im: Vec::new(),
            ir_r_re: Vec::new(),
            ir_r_im: Vec::new(),
            fdl_l_re: Vec::new(),
            fdl_l_im: Vec::new(),
            fdl_r_re: Vec::new(),
            fdl_r_im: Vec::new(),
            in_l: vec![0.0; DCIR_HOP],
            in_r: vec![0.0; DCIR_HOP],
            in_count: 0,
            out_l: vec![0.0; DCIR_HOP],
            out_r: vec![0.0; DCIR_HOP],
            out_read: DCIR_HOP,
            overlap_l: vec![0.0; DCIR_HOP],
            overlap_r: vec![0.0; DCIR_HOP],
            work_re: vec![0.0; DCIR_N],
            work_im: vec![0.0; DCIR_N],
            scratch_out_l_re: vec![0.0; DCIR_BINS],
            scratch_out_l_im: vec![0.0; DCIR_BINS],
            scratch_out_r_re: vec![0.0; DCIR_BINS],
            scratch_out_r_im: vec![0.0; DCIR_BINS],
            scratch_in_l_re: vec![0.0; DCIR_BINS],
            scratch_in_l_im: vec![0.0; DCIR_BINS],
            scratch_in_r_re: vec![0.0; DCIR_BINS],
            scratch_in_r_im: vec![0.0; DCIR_BINS],
            active: false,
        }
    }
    fn load(&mut self, src_l: &[f32], src_r: &[f32], src_sr: f32, dst_sr: f32) {
        let max_len = (dst_sr as usize).max(64);
        let ratio = dst_sr / src_sr.max(1.0);
        let len = (((src_l.len() as f32) * ratio) as usize).clamp(1, max_len);
        let mut l = vec![0.0; len];
        let mut r = vec![0.0; len];
        for i in 0..len {
            let pos = i as f32 / ratio;
            let i0 = (pos.floor() as usize).min(src_l.len() - 1);
            let i1 = (i0 + 1).min(src_l.len() - 1);
            let frac = pos - pos.floor();
            l[i] = src_l[i0] * (1.0 - frac) + src_l[i1] * frac;
            r[i] = src_r[i0] * (1.0 - frac) + src_r[i1] * frac;
        }
        let mut energy = 0.0f32;
        for i in 0..len {
            energy += l[i] * l[i] + r[i] * r[i];
        }
        let norm = 1.0 / (energy.max(1e-9)).sqrt();
        for i in 0..len {
            l[i] *= norm;
            r[i] *= norm;
        }
        self.partitions = ((len + DCIR_HOP - 1) / DCIR_HOP).max(1);
        let total = self.partitions * DCIR_BINS;
        self.ir_l_re = vec![0.0; total];
        self.ir_l_im = vec![0.0; total];
        self.ir_r_re = vec![0.0; total];
        self.ir_r_im = vec![0.0; total];
        self.fdl_l_re = vec![0.0; total];
        self.fdl_l_im = vec![0.0; total];
        self.fdl_r_re = vec![0.0; total];
        self.fdl_r_im = vec![0.0; total];
        for p in 0..self.partitions {
            self.work_re.fill(0.0);
            self.work_im.fill(0.0);
            let start = p * DCIR_HOP;
            for i in 0..DCIR_HOP {
                let idx = start + i;
                if idx < len {
                    self.work_re[i] = l[idx];
                }
            }
            dcs_fft(&mut self.work_re, &mut self.work_im, false);
            let base = p * DCIR_BINS;
            for b in 0..DCIR_BINS {
                self.ir_l_re[base + b] = self.work_re[b];
                self.ir_l_im[base + b] = self.work_im[b];
            }
            self.work_re.fill(0.0);
            self.work_im.fill(0.0);
            for i in 0..DCIR_HOP {
                let idx = start + i;
                if idx < len {
                    self.work_re[i] = r[idx];
                }
            }
            dcs_fft(&mut self.work_re, &mut self.work_im, false);
            for b in 0..DCIR_BINS {
                self.ir_r_re[base + b] = self.work_re[b];
                self.ir_r_im[base + b] = self.work_im[b];
            }
        }
        self.fdl_write = 0;
        self.in_count = 0;
        self.out_read = DCIR_HOP;
        self.overlap_l.fill(0.0);
        self.overlap_r.fill(0.0);
        self.active = true;
    }
    fn process_block(&mut self) {
        let total = self.partitions * DCIR_BINS;
        let mut out_l_re = std::mem::take(&mut self.scratch_out_l_re);
        let mut out_l_im = std::mem::take(&mut self.scratch_out_l_im);
        let mut out_r_re = std::mem::take(&mut self.scratch_out_r_re);
        let mut out_r_im = std::mem::take(&mut self.scratch_out_r_im);
        let mut in_l_re = std::mem::take(&mut self.scratch_in_l_re);
        let mut in_l_im = std::mem::take(&mut self.scratch_in_l_im);
        let mut in_r_re = std::mem::take(&mut self.scratch_in_r_re);
        let mut in_r_im = std::mem::take(&mut self.scratch_in_r_im);
        out_l_re.fill(0.0);
        out_l_im.fill(0.0);
        out_r_re.fill(0.0);
        out_r_im.fill(0.0);
        in_l_re.fill(0.0);
        in_l_im.fill(0.0);
        in_r_re.fill(0.0);
        in_r_im.fill(0.0);
        self.work_re.fill(0.0);
        self.work_im.fill(0.0);
        self.work_re[..DCIR_HOP].copy_from_slice(&self.in_l);
        dcs_fft(&mut self.work_re, &mut self.work_im, false);
        for b in 0..DCIR_BINS {
            in_l_re[b] = self.work_re[b];
            in_l_im[b] = self.work_im[b];
        }
        self.work_re.fill(0.0);
        self.work_im.fill(0.0);
        self.work_re[..DCIR_HOP].copy_from_slice(&self.in_r);
        dcs_fft(&mut self.work_re, &mut self.work_im, false);
        for b in 0..DCIR_BINS {
            in_r_re[b] = self.work_re[b];
            in_r_im[b] = self.work_im[b];
        }
        for p in 0..self.partitions {
            let idx = (self.fdl_write + self.partitions - p) % self.partitions;
            let fb = idx * DCIR_BINS;
            let ib = p * DCIR_BINS;
            for b in 0..DCIR_BINS {
                let fr = self.fdl_l_re[fb + b];
                let fi = self.fdl_l_im[fb + b];
                let ir = self.ir_l_re[ib + b];
                let ii = self.ir_l_im[ib + b];
                out_l_re[b] += fr * ir - fi * ii;
                out_l_im[b] += fr * ii + fi * ir;
                let fr = self.fdl_r_re[fb + b];
                let fi = self.fdl_r_im[fb + b];
                let ir = self.ir_r_re[ib + b];
                let ii = self.ir_r_im[ib + b];
                out_r_re[b] += fr * ir - fi * ii;
                out_r_im[b] += fr * ii + fi * ir;
            }
        }
        let wb = self.fdl_write * DCIR_BINS;
        for b in 0..DCIR_BINS {
            self.fdl_l_re[wb + b] = in_l_re[b];
            self.fdl_l_im[wb + b] = in_l_im[b];
            self.fdl_r_re[wb + b] = in_r_re[b];
            self.fdl_r_im[wb + b] = in_r_im[b];
        }
        self.fdl_write = (self.fdl_write + 1) % self.partitions;
        for ch in 0..2 {
            self.work_re.fill(0.0);
            self.work_im.fill(0.0);
            for b in 0..DCIR_BINS {
                if ch == 0 {
                    self.work_re[b] = out_l_re[b];
                    self.work_im[b] = out_l_im[b];
                } else {
                    self.work_re[b] = out_r_re[b];
                    self.work_im[b] = out_r_im[b];
                }
            }
            for b in DCIR_BINS..DCIR_N {
                let m = DCIR_N - b;
                self.work_re[b] = self.work_re[m];
                self.work_im[b] = -self.work_im[m];
            }
            dcs_fft(&mut self.work_re, &mut self.work_im, true);
            for i in 0..DCIR_HOP {
                let wet = self.work_re[i]
                    + if ch == 0 {
                        self.overlap_l[i]
                    } else {
                        self.overlap_r[i]
                    };
                if ch == 0 {
                    self.overlap_l[i] = self.work_re[i + DCIR_HOP];
                    self.out_l[i] = wet;
                } else {
                    self.overlap_r[i] = self.work_re[i + DCIR_HOP];
                    self.out_r[i] = wet;
                }
            }
        }
        self.out_read = 0;
        self.in_count = 0;
        self.scratch_out_l_re = out_l_re;
        self.scratch_out_l_im = out_l_im;
        self.scratch_out_r_re = out_r_re;
        self.scratch_out_r_im = out_r_im;
        self.scratch_in_l_re = in_l_re;
        self.scratch_in_l_im = in_l_im;
        self.scratch_in_r_re = in_r_re;
        self.scratch_in_r_im = in_r_im;
        let _ = total;
    }
    fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        if !self.active {
            return (0.0, 0.0);
        }
        let (wl, wr) = if self.out_read < DCIR_HOP {
            let i = self.out_read;
            self.out_read += 1;
            (self.out_l[i], self.out_r[i])
        } else {
            (0.0, 0.0)
        };
        self.in_l[self.in_count] = l;
        self.in_r[self.in_count] = r;
        self.in_count += 1;
        if self.in_count >= DCIR_HOP {
            self.process_block();
        }
        (wl, wr)
    }
}

fn load_wav_ir(path: &str) -> Result<(Vec<f32>, Vec<f32>, f32, String), String> {
    let mut reader = hound::WavReader::open(path).map_err(|e| e.to_string())?;
    let spec = reader.spec();
    let channels = spec.channels.max(1) as usize;
    let mut l = Vec::new();
    let mut r = Vec::new();
    match spec.sample_format {
        hound::SampleFormat::Float => {
            for (i, sample) in reader.samples::<f32>().enumerate() {
                let s = sample.map_err(|e| e.to_string())?;
                if i % channels == 0 {
                    l.push(s);
                } else if i % channels == 1 {
                    r.push(s);
                }
            }
        }
        hound::SampleFormat::Int => {
            let scale = 1.0f32 / (1u64 << (spec.bits_per_sample.saturating_sub(1).min(31))) as f32;
            match spec.bits_per_sample {
                8 => {
                    for (i, sample) in reader.samples::<i8>().enumerate() {
                        let s = sample.map_err(|e| e.to_string())? as f32 * scale;
                        if i % channels == 0 {
                            l.push(s);
                        } else if i % channels == 1 {
                            r.push(s);
                        }
                    }
                }
                16 => {
                    for (i, sample) in reader.samples::<i16>().enumerate() {
                        let s = sample.map_err(|e| e.to_string())? as f32 * scale;
                        if i % channels == 0 {
                            l.push(s);
                        } else if i % channels == 1 {
                            r.push(s);
                        }
                    }
                }
                _ => {
                    for (i, sample) in reader.samples::<i32>().enumerate() {
                        let s = sample.map_err(|e| e.to_string())? as f32 * scale;
                        if i % channels == 0 {
                            l.push(s);
                        } else if i % channels == 1 {
                            r.push(s);
                        }
                    }
                }
            }
        }
    }
    if l.is_empty() {
        return Err("IR file is empty".to_owned());
    }
    if r.is_empty() {
        r = l.clone();
    }
    if r.len() < l.len() {
        r.resize(l.len(), 0.0);
    }
    let name = Path::new(path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("IR.wav")
        .to_owned();
    Ok((l, r, spec.sample_rate as f32, name))
}

fn ir_saved_path(id: &str) -> Option<PathBuf> {
    crate::settings::Settings::config_dir().map(|dir| dir.join("irs").join(format!("{id}.txt")))
}

fn save_ir_path(id: &str, path: &str) {
    if let Some(file) = ir_saved_path(id) {
        if let Some(parent) = file.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(file, path);
    }
}

fn load_saved_ir(id: &str) -> Option<(Vec<f32>, Vec<f32>, f32, String)> {
    let file = ir_saved_path(id)?;
    let path = std::fs::read_to_string(file).ok()?;
    let path = path.trim();
    if path.is_empty() {
        return None;
    }
    load_wav_ir(path).ok()
}

#[derive(Debug)]
struct DcirIrHost {
    conv: DcirConvolver,
    name: String,
    src_l: Vec<f32>,
    src_r: Vec<f32>,
    src_sr: f32,
    dst_sr: f32,
}
impl DcirIrHost {
    fn new() -> Self {
        Self {
            conv: DcirConvolver::new(),
            name: String::new(),
            src_l: Vec::new(),
            src_r: Vec::new(),
            src_sr: 44_100.0,
            dst_sr: 44_100.0,
        }
    }
    fn load_samples(&mut self, l: Vec<f32>, r: Vec<f32>, sr: f32, dst_sr: f32, name: String) {
        self.conv.load(&l, &r, sr, dst_sr);
        self.src_l = l;
        self.src_r = r;
        self.src_sr = sr;
        self.dst_sr = dst_sr;
        self.name = name;
    }
    fn load_wav(&mut self, path: &str, dst_sr: f32) -> Result<String, String> {
        let (l, r, sr, name) = load_wav_ir(path)?;
        self.load_samples(l, r, sr, dst_sr, name.clone());
        Ok(name)
    }
    fn restore(&mut self, id: &str, dst_sr: f32) {
        if let Some((l, r, sr, name)) = load_saved_ir(id) {
            self.load_samples(l, r, sr, dst_sr, name);
        }
    }
    fn ready(&self) -> bool {
        self.conv.active
    }
    fn ensure_sr(&mut self, sr: f32) {
        if (self.dst_sr - sr).abs() > 1.0 && !self.src_l.is_empty() {
            self.conv.load(&self.src_l, &self.src_r, self.src_sr, sr);
            self.dst_sr = sr;
        }
    }
    fn process(&mut self, l: f32, r: f32, sr: f32) -> (f32, f32) {
        self.ensure_sr(sr);
        self.conv.process(l, r)
    }
}

// ---- DCGP Looper ----

const DCGP_LOOPER_MAX_SECONDS: f32 = 25.0;

const DCGP_LOOPER_PARAMS: &[StockParam] = &[
    StockParam {
        id: "record",
        name: "Record",
        min: 0.0,
        max: 1.0,
        default: 0.0,
        unit: "",
        options: &["Off", "On"],
    },
    StockParam {
        id: "play",
        name: "Play",
        min: 0.0,
        max: 1.0,
        default: 0.0,
        unit: "",
        options: &["Off", "On"],
    },
    StockParam {
        id: "clear",
        name: "Clear",
        min: 0.0,
        max: 1.0,
        default: 0.0,
        unit: "",
        options: &["Off", "On"],
    },
    StockParam {
        id: "loop_level",
        name: "Loop Level",
        min: 0.0,
        max: 100.0,
        default: 80.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "dry_level",
        name: "Dry Level",
        min: 0.0,
        max: 100.0,
        default: 100.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DCGP_LOOPER_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Loop Ready",
        values: &[0.0, 0.0, 0.0, 80.0, 100.0, 1.0],
    },
    StockPresetDef {
        name: "Loop Play",
        values: &[0.0, 1.0, 0.0, 80.0, 100.0, 1.0],
    },
    StockPresetDef {
        name: "Overdub",
        values: &[1.0, 1.0, 0.0, 80.0, 100.0, 1.0],
    },
    StockPresetDef {
        name: "Loop Only",
        values: &[0.0, 1.0, 0.0, 100.0, 0.0, 1.0],
    },
];

#[derive(Debug)]
struct DcgpLooperState {
    sample_rate: f32,
    buf_l: Vec<f32>,
    buf_r: Vec<f32>,
    write: usize,
    loop_len: usize,
    prev_record: bool,
    prev_play: bool,
    prev_clear: bool,
    meter_l: f32,
    meter_r: f32,
}
impl DcgpLooperState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            buf_l: Vec::new(),
            buf_r: Vec::new(),
            write: 0,
            loop_len: 0,
            prev_record: false,
            prev_play: false,
            prev_clear: false,
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        let sr = sr.max(8000.0);
        self.sample_rate = sr;
        let len = ((DCGP_LOOPER_MAX_SECONDS * sr) as usize).max(1024);
        self.buf_l = vec![0.0; len];
        self.buf_r = vec![0.0; len];
        self.write = 0;
        self.loop_len = 0;
        self.prev_record = false;
        self.prev_play = false;
        self.prev_clear = false;
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct DcgpLooperPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcgpLooperState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcgpLooperPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DcgpLooperState::new()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DcgpLooperPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        if self.params.get(5).round() < 0.5 {
            state.meter_l = 0.0;
            state.meter_r = 0.0;
            self.meter_l.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.meter_r.store(0.0f32.to_bits(), Ordering::Relaxed);
            return;
        }
        if state.buf_l.is_empty() {
            state.prepare(sr);
        }
        let record = self.params.get(0).round() >= 0.5;
        let play = self.params.get(1).round() >= 0.5;
        let clear = self.params.get(2).round() >= 0.5;
        let loop_gain = self.params.get(3).clamp(0.0, 100.0) / 100.0;
        let dry_gain = self.params.get(4).clamp(0.0, 100.0) / 100.0;
        let max_len = state.buf_l.len();
        if clear && !state.prev_clear {
            state.loop_len = 0;
            state.write = 0;
        }
        state.prev_clear = clear;
        let recording = record && !play;
        let overdubbing = record && play;
        if recording && !state.prev_record {
            state.write = 0;
            state.loop_len = 0;
        }
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let dry_l = left[index];
            let dry_r = right[index];
            let mut wet_l = 0.0f32;
            let mut wet_r = 0.0f32;
            if clear {
                // cleared above
            } else if recording {
                let write = state.write;
                if write < max_len {
                    state.buf_l[write] = dry_l;
                    state.buf_r[write] = dry_r;
                    state.write = write + 1;
                    state.loop_len = state.write;
                }
            } else if overdubbing && state.loop_len > 0 {
                let pos = state.write % state.loop_len;
                state.buf_l[pos] = (state.buf_l[pos] + dry_l * 0.8).clamp(-2.0, 2.0);
                state.buf_r[pos] = (state.buf_r[pos] + dry_r * 0.8).clamp(-2.0, 2.0);
                state.write = (pos + 1) % state.loop_len;
            } else if play && state.loop_len > 0 {
                let pos = state.write % state.loop_len;
                wet_l = state.buf_l[pos];
                wet_r = state.buf_r[pos];
                state.write = (pos + 1) % state.loop_len;
            }
            let out_l = dry_l * dry_gain + wet_l * loop_gain;
            let out_r = dry_r * dry_gain + wet_r * loop_gain;
            left[index] = out_l;
            right[index] = out_r;
            state.meter_l = (state.meter_l * 0.9995).max(out_l.abs());
            state.meter_r = (state.meter_r * 0.9995).max(out_r.abs());
        }
        state.prev_record = record;
        state.prev_play = play;
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
    fn looper_clear(&self) {
        let mut state = lock(&self.state);
        state.loop_len = 0;
        state.write = 0;
    }
    fn looper_progress(&self) -> (f32, f32) {
        let state = lock(&self.state);
        let sr = state.sample_rate.max(1.0);
        (state.loop_len as f32 / sr, state.write as f32 / sr)
    }
}

// ---- DCS Spectrogram ----

const DCS_SPECTROGRAM_PARAMS: &[StockParam] = &[
    StockParam {
        id: "decay",
        name: "Decay",
        min: 0.0,
        max: 100.0,
        default: 70.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "gain",
        name: "Gain",
        min: -24.0,
        max: 24.0,
        default: 0.0,
        unit: "dB",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DCS_SPECTROGRAM_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Music",
        values: &[70.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Slow",
        values: &[90.0, 0.0, 1.0],
    },
    StockPresetDef {
        name: "Fast",
        values: &[35.0, 3.0, 1.0],
    },
    StockPresetDef {
        name: "Vocal",
        values: &[60.0, 0.0, 1.0],
    },
];
#[derive(Debug)]
struct DcsSpectrogramState {
    sample_rate: f32,
    ring_l: Vec<f32>,
    ring_r: Vec<f32>,
    write: usize,
    since_fft: usize,
    window: Vec<f32>,
    fft_re: Vec<f32>,
    fft_im: Vec<f32>,
    bands: Vec<f32>,
    history: Vec<f32>,
    meter_l: f32,
    meter_r: f32,
}
const DCS_SPECTROGRAM_HISTORY: usize = 64;
impl DcsSpectrogramState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            ring_l: vec![0.0; 1024],
            ring_r: vec![0.0; 1024],
            write: 0,
            since_fft: 0,
            window: vec![0.0; 1024],
            fft_re: vec![0.0; 1024],
            fft_im: vec![0.0; 1024],
            bands: vec![0.0; 48],
            history: vec![0.0; 48 * DCS_SPECTROGRAM_HISTORY],
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        self.ring_l.fill(0.0);
        self.ring_r.fill(0.0);
        self.write = 0;
        self.since_fft = 0;
        for i in 0..1024 {
            self.window[i] = 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / 1023.0).cos();
        }
        self.bands.fill(0.0);
        self.history.fill(0.0);
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
    fn analyse(&mut self, gain_db: f32, decay: f32) {
        let len = 1024;
        self.fft_re.fill(0.0);
        self.fft_im.fill(0.0);
        for i in 0..len {
            let idx = (self.write + len - len + i) % len;
            let s = (self.ring_l[idx] + self.ring_r[idx]) * 0.5 * self.window[i];
            self.fft_re[i] = s;
        }
        dcs_fft(&mut self.fft_re, &mut self.fft_im, false);
        let gain = 10.0f32.powf(gain_db / 20.0);
        let smooth = (0.25 + (decay.clamp(0.0, 100.0) / 100.0) * 0.65).clamp(0.25, 0.9);
        for band in 0..48 {
            let t0 = band as f32 / 48.0;
            let t1 = (band + 1) as f32 / 48.0;
            let f0 = 30.0f32 * (16000.0f32 / 30.0f32).powf(t0);
            let f1 = 30.0f32 * (16000.0f32 / 30.0f32).powf(t1);
            let b0 = ((f0 / self.sample_rate * len as f32) as usize).clamp(1, len / 2 - 1);
            let b1 = ((f1 / self.sample_rate * len as f32) as usize).clamp(b0 + 1, len / 2);
            let mut peak = 0.0f32;
            for b in b0..=b1.min(len / 2) {
                let mag = (self.fft_re[b] * self.fft_re[b] + self.fft_im[b] * self.fft_im[b])
                    .sqrt()
                    / (len as f32 * 0.25);
                peak = peak.max(mag);
            }
            let level = (peak * gain).clamp(0.0, 1.0);
            self.bands[band] = self.bands[band] * smooth + level * (1.0 - smooth);
        }
        self.history.copy_within(48.., 0);
        let tail = self.history.len() - 48;
        self.history[tail..].copy_from_slice(&self.bands);
    }
}
#[derive(Debug)]
struct DcsSpectrogramPlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcsSpectrogramState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcsSpectrogramPlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DcsSpectrogramState::new()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DcsSpectrogramPlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let _sr = state.sample_rate.max(1.0);
        let on = self.params.get(2).round() >= 0.5;
        let gain_db = self.params.get(1).clamp(-24.0, 24.0);
        let decay = self.params.get(0).clamp(0.0, 100.0);
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let l = left[index];
            let r = right[index];
            if on {
                let pos = state.write;
                state.ring_l[pos] = l;
                state.ring_r[pos] = r;
                state.write = (pos + 1) % 1024;
                state.since_fft += 1;
                if state.since_fft >= 512 {
                    state.since_fft = 0;
                    state.analyse(gain_db, decay);
                }
                state.meter_l = (state.meter_l * 0.9995).max(l.abs());
                state.meter_r = (state.meter_r * 0.9995).max(r.abs());
            } else {
                state.meter_l = 0.0;
                state.meter_r = 0.0;
            }
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
    fn spectrum(&self) -> Vec<f32> {
        lock(&self.state).bands.clone()
    }
    fn spectrogram(&self) -> Vec<f32> {
        lock(&self.state).history.clone()
    }
}

// ---- DCS Oscilloscope ----

const DCS_OSCILLOSCOPE_PARAMS: &[StockParam] = &[
    StockParam {
        id: "time",
        name: "Time",
        min: 1.0,
        max: 20.0,
        default: 5.0,
        unit: "ms",
        options: &[],
    },
    StockParam {
        id: "gain",
        name: "Gain",
        min: 0.0,
        max: 100.0,
        default: 50.0,
        unit: "%",
        options: &[],
    },
    StockParam {
        id: "power",
        name: "Power",
        min: 0.0,
        max: 1.0,
        default: 1.0,
        unit: "",
        options: &["Off", "On"],
    },
];
const DCS_OSCILLOSCOPE_PRESETS: &[StockPresetDef] = &[
    StockPresetDef {
        name: "Wave",
        values: &[5.0, 50.0, 1.0],
    },
    StockPresetDef {
        name: "Fast",
        values: &[1.0, 50.0, 1.0],
    },
    StockPresetDef {
        name: "Slow",
        values: &[20.0, 50.0, 1.0],
    },
    StockPresetDef {
        name: "Zoom",
        values: &[5.0, 80.0, 1.0],
    },
];
#[derive(Debug)]
struct DcsOscilloscopeState {
    sample_rate: f32,
    ring: Vec<f32>,
    write: usize,
    meter_l: f32,
    meter_r: f32,
}
impl DcsOscilloscopeState {
    fn new() -> Self {
        Self {
            sample_rate: 44_100.0,
            ring: vec![0.0; 1024],
            write: 0,
            meter_l: 0.0,
            meter_r: 0.0,
        }
    }
    fn prepare(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        self.ring.fill(0.0);
        self.write = 0;
        self.meter_l = 0.0;
        self.meter_r = 0.0;
    }
}
#[derive(Debug)]
struct DcsOscilloscopePlugin {
    info: &'static StockPluginInfo,
    params: ParamBank,
    state: Mutex<DcsOscilloscopeState>,
    meter_l: AtomicU32,
    meter_r: AtomicU32,
}
impl DcsOscilloscopePlugin {
    fn new(info: &'static StockPluginInfo) -> Self {
        Self {
            info,
            params: ParamBank::new(info),
            state: Mutex::new(DcsOscilloscopeState::new()),
            meter_l: AtomicU32::new(0.0f32.to_bits()),
            meter_r: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}
impl InsertPlugin for DcsOscilloscopePlugin {
    stock_common!();
    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let mut state = lock(&self.state);
        let on = self.params.get(2).round() >= 0.5;
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let l = left[index];
            let r = right[index];
            if on {
                let pos = state.write;
                state.ring[pos] = (l + r) * 0.5;
                state.write = (pos + 1) % 1024;
                state.meter_l = (state.meter_l * 0.9995).max(l.abs());
                state.meter_r = (state.meter_r * 0.9995).max(r.abs());
            } else {
                state.meter_l = 0.0;
                state.meter_r = 0.0;
            }
        }
        self.meter_l
            .store(state.meter_l.to_bits(), Ordering::Relaxed);
        self.meter_r
            .store(state.meter_r.to_bits(), Ordering::Relaxed);
    }
    fn output_meter(&self) -> (f32, f32) {
        (
            f32::from_bits(self.meter_l.load(Ordering::Relaxed)),
            f32::from_bits(self.meter_r.load(Ordering::Relaxed)),
        )
    }
    fn waveform(&self) -> Vec<f32> {
        let state = lock(&self.state);
        let len = state.ring.len();
        let mut out = Vec::with_capacity(len);
        for i in 0..len {
            out.push(state.ring[(state.write + i) % len]);
        }
        out
    }
}

pub fn create_stock_plugin(
    id: &str,
    sample_rate: f32,
    block_size: usize,
) -> Result<Arc<dyn InsertPlugin>, String> {
    let info = stock_plugin_info(id).ok_or_else(|| format!("unknown stock plug-in: {id}"))?;
    let plugin: Arc<dyn InsertPlugin> = match id {
        "dc-limiter" => Arc::new(LimiterPlugin::new(info)),
        "dc-reverb" => Arc::new(ReverbPlugin::new(info)),
        "dc-delay" => Arc::new(DelayPlugin::new(info)),
        "dc-chorus" => Arc::new(ChorusPlugin::new(info)),
        "dc-saturation" => Arc::new(SaturationPlugin::new(info)),
        "dc-width" => Arc::new(WidthPlugin::new(info)),
        "dc-compressor" => Arc::new(CompressorPlugin::new(info)),
        "dc-gate" => Arc::new(GatePlugin::new(info)),
        "dc-expander" => Arc::new(ExpanderPlugin::new(info)),
        "dc-deesser" => Arc::new(DeesserPlugin::new(info)),
        "dc-transient" => Arc::new(TransientPlugin::new(info)),
        "dc-parametric-eq" => Arc::new(ParametricEqPlugin::new(info)),
        "dc-filter" => Arc::new(FilterPlugin::new(info)),
        "dc-tilt-eq" => Arc::new(TiltEqPlugin::new(info)),
        "dc-flanger" => Arc::new(FlangerPlugin::new(info)),
        "dc-phaser" => Arc::new(PhaserPlugin::new(info)),
        "dc-tremolo" => Arc::new(TremoloPlugin::new(info)),
        "dc-autopan" => Arc::new(AutoPanPlugin::new(info)),
        "dc-distortion" => Arc::new(DistortionPlugin::new(info)),
        "dc-bitcrusher" => Arc::new(BitcrusherPlugin::new(info)),
        "dc-bass-enhancer" => Arc::new(BassEnhancerPlugin::new(info)),
        "dc-gain-phase" => Arc::new(GainPhasePlugin::new(info)),
        "dc-mono-maker" => Arc::new(MonoMakerPlugin::new(info)),
        "dc-mid-side" => Arc::new(MidSidePlugin::new(info)),
        "dc-vocal-strip" => Arc::new(VocalStripPlugin::new(info)),
        "dc-maximizer" => Arc::new(MaximizerPlugin::new(info)),
        "dc-tape" => Arc::new(TapePlugin::new(info)),
        "dc-valve" => Arc::new(ValvePlugin::new(info)),
        "dc-opto" => Arc::new(OptoPlugin::new(info)),
        "dc-fet" => Arc::new(FetPlugin::new(info)),
        "dc-bus-comp" => Arc::new(BusCompPlugin::new(info)),
        "dc-spring" => Arc::new(SpringPlugin::new(info)),
        "dc-space-echo" => Arc::new(EchoPlugin::new(info)),
        "dc-rotary" => Arc::new(RotaryPlugin::new(info)),
        "dc-plate" => Arc::new(PlatePlugin::new(info)),
        "dc-vari-mu" => Arc::new(VariMuPlugin::new(info)),
        "dc-tube-eq" => Arc::new(TubeEqPlugin::new(info)),
        "dc-dimension" => Arc::new(DimensionPlugin::new(info)),
        "dc-master-eq" => Arc::new(MasterEqPlugin::new(info)),
        "dc-digital-reverb" => Arc::new(DigitalReverbPlugin::new(info)),
        "dc-harmonizer" => Arc::new(HarmonizerPlugin::new(info)),
        "dc-digital-delay" => Arc::new(DigitalDelayPlugin::new(info)),
        "dc-console-pre" => Arc::new(ConsolePrePlugin::new(info)),
        "dc-vca-comp" => Arc::new(VcaCompPlugin::new(info)),
        "dc-bbd-flanger" => Arc::new(BbdFlangerPlugin::new(info)),
        "dc-drawmer-gate" => Arc::new(DrawmerGatePlugin::new(info)),
        "dc-drum-echo" => Arc::new(DrumEchoPlugin::new(info)),
        "dc-cassette" => Arc::new(CassettePlugin::new(info)),
        "dc-graphic-eq" => Arc::new(GraphicEqPlugin::new(info)),
        "dc-diode-comp" => Arc::new(DiodeCompPlugin::new(info)),
        "dc-exciter" => Arc::new(ExciterPlugin::new(info)),
        "dc-subharmonic" => Arc::new(SubharmonicPlugin::new(info)),
        "dc-transient-designer" => Arc::new(TransientDesignerPlugin::new(info)),
        "dc-omnipressor" => Arc::new(OmniPlugin::new(info)),
        "dcs-multiband-comp" => Arc::new(DcsMultiBandPlugin::new(info)),
        "dcs-dynamic-eq" => Arc::new(DcsDynamicEqPlugin::new(info)),
        "dcs-truepeak" => Arc::new(DcsTruePeakPlugin::new(info)),
        "dcs-deesser-pro" => Arc::new(DcsDeEsserPlugin::new(info)),
        "dcs-channel-strip" => Arc::new(DcsChannelStripPlugin::new(info)),
        "dcs-multiband-drive" => Arc::new(DcsMultiDrivePlugin::new(info)),
        "dcs-denoise" => Arc::new(DcsDeNoisePlugin::new(info)),
        "dcs-dehum" => Arc::new(DcsDeHumPlugin::new(info)),
        "dcs-declick" => Arc::new(DcsDeClickPlugin::new(info)),
        "dcs-dereverb" => Arc::new(DcsDeReverbPlugin::new(info)),
        "dcs-phasescope" => Arc::new(DcsPhaseScopePlugin::new(info)),
        "dcs-spectrum" => Arc::new(DcsSpectrumPlugin::new(info)),
        "dcs-convolution" => Arc::new(DcsConvolutionPlugin::new(info)),
        "dcs-pitchfix" => Arc::new(DcsPitchFixPlugin::new(info)),
        "dcs-shimmer" => Arc::new(DcsShimmerPlugin::new(info)),
        "dcs-vocoder" => Arc::new(DcsVocoderPlugin::new(info)),
        "dcs-ringmod" => Arc::new(DcsRingModPlugin::new(info)),
        "dcs-loudness" => Arc::new(DcsLoudnessPlugin::new(info)),
        "dcs-harmonizer" => Arc::new(DcsHarmonizerPlugin::new(info)),
        "dcs-vocal-rider" => Arc::new(DcsVocalRiderPlugin::new(info)),
        "dcs-deplosive" => Arc::new(DcsDePlosivePlugin::new(info)),
        "dcs-ensemble" => Arc::new(DcsEnsemblePlugin::new(info)),
        "dcs-stereo-delay" => Arc::new(DcsStereoDelayPlugin::new(info)),
        "dcs-imager" => Arc::new(DcsImagerPlugin::new(info)),
        "dcgp-overdrive" => Arc::new(DcgpOverdrivePlugin::new(info)),
        "dcgp-distortion" => Arc::new(DcgpDistortionPlugin::new(info)),
        "dcgp-fuzz" => Arc::new(DcgpFuzzPlugin::new(info)),
        "dcgp-boost" => Arc::new(DcgpBoostPlugin::new(info)),
        "dcgp-compressor" => Arc::new(DcgpCompressorPlugin::new(info)),
        "dcgp-gate" => Arc::new(DcgpGatePlugin::new(info)),
        "dcgp-chorus" => Arc::new(DcgpChorusPlugin::new(info)),
        "dcgp-flanger" => Arc::new(DcgpFlangerPlugin::new(info)),
        "dcgp-phaser" => Arc::new(DcgpPhaserPlugin::new(info)),
        "dcgp-tremolo" => Arc::new(DcgpTremoloPlugin::new(info)),
        "dcgp-univibe" => Arc::new(DcgpUniVibePlugin::new(info)),
        "dcgp-autowah" => Arc::new(DcgpAutoWahPlugin::new(info)),
        "dcgp-analog-delay" => Arc::new(DcgpAnalogDelayPlugin::new(info)),
        "dcgp-digital-delay" => Arc::new(DcgpDigitalDelayPlugin::new(info)),
        "dcgp-spring-reverb" => Arc::new(DcgpSpringReverbPlugin::new(info)),
        "dcgp-plate-reverb" => Arc::new(DcgpPlateReverbPlugin::new(info)),
        "dcgp-octave" => Arc::new(DcgpOctavePlugin::new(info)),
        "dcgp-graphic-eq" => Arc::new(DcgpGraphicEqPlugin::new(info)),
        "dcgp-synth" => Arc::new(DcgpSynthPlugin::new(info)),
        "dcgp-harmonizer" => Arc::new(DcgpHarmonizerPlugin::new(info)),
        "dcgp-ringmod" => Arc::new(DcgpRingModPlugin::new(info)),
        "dcgp-bitcrusher" => Arc::new(DcgpBitcrusherPlugin::new(info)),
        "dcgp-formant" => Arc::new(DcgpFormantPlugin::new(info)),
        "dcgp-freeze" => Arc::new(DcgpFreezePlugin::new(info)),
        "dcgp-tuner" => Arc::new(DcgpTunerPlugin::new(info)),
        "dcgp-buffer" => Arc::new(DcgpBufferPlugin::new(info)),
        "dcgp-volume" => Arc::new(DcgpVolumePlugin::new(info)),
        "dcgp-acoustic" => Arc::new(DcgpAcousticPlugin::new(info)),
        "dcgp-bass-driver" => Arc::new(DcgpBassDriverPlugin::new(info)),
        "dcgp-bass-preamp" => Arc::new(DcgpBassPreampPlugin::new(info)),
        "dcgp-tweed-box" => Arc::new(DcgpAmpBoxPlugin::new(info)),
        "dcgp-british-box" => Arc::new(DcgpAmpBoxPlugin::new(info)),
        "dcgp-clean-box" => Arc::new(DcgpAmpBoxPlugin::new(info)),
        "dcgp-lead-box" => Arc::new(DcgpAmpBoxPlugin::new(info)),
        "dcgp-modern-box" => Arc::new(DcgpAmpBoxPlugin::new(info)),
        "dcgp-cab-sim" => Arc::new(DcgpCabSimPlugin::new(info)),
        "dcamp-tweed" => Arc::new(DcampAmpPlugin::new(info)),
        "dcamp-blackface" => Arc::new(DcampAmpPlugin::new(info)),
        "dcamp-chime" => Arc::new(DcampAmpPlugin::new(info)),
        "dcamp-plexi" => Arc::new(DcampAmpPlugin::new(info)),
        "dcamp-jcm" => Arc::new(DcampAmpPlugin::new(info)),
        "dcamp-modern" => Arc::new(DcampAmpPlugin::new(info)),
        "dcamp-bass" => Arc::new(DcampAmpPlugin::new(info)),
        "dcamp-cab-tweed-112" => Arc::new(DcampCabPlugin::new(info)),
        "dcamp-cab-blackface-112" => Arc::new(DcampCabPlugin::new(info)),
        "dcamp-cab-british-212" => Arc::new(DcampCabPlugin::new(info)),
        "dcamp-cab-greenback-412" => Arc::new(DcampCabPlugin::new(info)),
        "dcamp-cab-v30-412" => Arc::new(DcampCabPlugin::new(info)),
        "dcamp-cab-bass-410" => Arc::new(DcampCabPlugin::new(info)),
        "dcamp-dumble" => Arc::new(DcampAmpPlugin::new(info)),
        "dcamp-orange" => Arc::new(DcampAmpPlugin::new(info)),
        "dcamp-mark" => Arc::new(DcampAmpPlugin::new(info)),
        "dcamp-hiwatt" => Arc::new(DcampAmpPlugin::new(info)),
        "dcamp-supro" => Arc::new(DcampAmpPlugin::new(info)),
        "dcamp-bassman" => Arc::new(DcampAmpPlugin::new(info)),
        "dcamp-cab-1x8" => Arc::new(DcampCabPlugin::new(info)),
        "dcamp-cab-1x10" => Arc::new(DcampCabPlugin::new(info)),
        "dcamp-cab-1x15-bass" => Arc::new(DcampCabPlugin::new(info)),
        "dcamp-cab-2x10-bass" => Arc::new(DcampCabPlugin::new(info)),
        "dcamp-cab-2x12-open" => Arc::new(DcampCabPlugin::new(info)),
        "dcamp-cab-4x12-alnico" => Arc::new(DcampCabPlugin::new(info)),
        "dcgp-looper" => Arc::new(DcgpLooperPlugin::new(info)),
        "dcs-spectrogram" => Arc::new(DcsSpectrogramPlugin::new(info)),
        "dcs-oscilloscope" => Arc::new(DcsOscilloscopePlugin::new(info)),
        _ => return Err(format!("stock plug-in is not implemented: {id}")),
    };
    plugin.prepare(sample_rate, block_size);
    Ok(plugin)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make(id: &str) -> Arc<dyn InsertPlugin> {
        create_stock_plugin(id, 48_000.0, 64).unwrap()
    }

    #[test]
    fn registry_has_pack_one_and_valid_metadata() {
        let plugins = stock_plugins();
        assert_eq!(plugins.len(), 142);
        for info in plugins {
            assert!(!info.params.is_empty(), "{} has no parameters", info.id);
            assert_eq!(
                default_values(info).len(),
                info.params.len(),
                "{} defaults",
                info.id
            );
            for param in info.params {
                assert!(param.min <= param.default && param.default <= param.max);
                assert!(param.min <= param.max);
            }
            for preset in info.presets {
                assert_eq!(
                    preset.values.len(),
                    info.params.len(),
                    "{} preset {}",
                    info.id,
                    preset.name
                );
                for (index, value) in preset.values.iter().enumerate() {
                    assert!(value.is_finite());
                    let param = &info.params[index];
                    assert!(
                        *value >= param.min && *value <= param.max,
                        "{} preset {} param {} out of range",
                        info.id,
                        preset.name,
                        param.id
                    );
                }
            }
            assert!(stock_plugin_info(info.id).is_some());
        }
    }

    #[test]
    fn stock_files_round_trip_as_json() {
        let info = stock_plugin_info("dc-reverb").unwrap();
        let file = stock_file(info);
        let text = serde_json::to_string_pretty(&file).unwrap();
        assert!(text.contains("\"format\": \"dontreecrab-stock-fx\""));
        let back: StockFile = serde_json::from_str(&text).unwrap();
        assert_eq!(back.id, info.id);
        assert_eq!(back.parameters.len(), info.params.len());
        assert_eq!(back.presets.len(), info.presets.len());
        assert_eq!(back.presets[0].values.len(), info.params.len());
    }

    #[test]
    fn every_plugin_processes_and_clamps_parameters() {
        for info in stock_plugins() {
            let plugin = make(info.id);
            assert_eq!(plugin.name(), info.name);
            assert_eq!(plugin.vendor(), STOCK_VENDOR);
            assert_eq!(plugin.parameter_count(), info.params.len());
            let defaults = default_values(info);
            assert_eq!(plugin.parameters(), defaults);
            plugin.set_parameters(&vec![1e9; info.params.len()]);
            let clamped = plugin.parameters();
            for (index, param) in info.params.iter().enumerate() {
                assert!(clamped[index] >= param.min && clamped[index] <= param.max);
            }
            plugin.set_parameters(&defaults);
            let mut left = vec![0.1f32; 512];
            let mut right = vec![-0.1f32; 512];
            plugin.process(&mut left, &mut right);
            assert!(
                left.iter()
                    .chain(right.iter())
                    .all(|value| value.is_finite())
            );
        }
    }

    #[test]
    fn limiter_reduces_signal_above_ceiling() {
        let plugin = make("dc-limiter");
        plugin.set_parameters(&[12.0, -1.0, 50.0, 1.0]);
        let mut left = vec![0.5f32; 2048];
        let mut right = vec![-0.5f32; 2048];
        plugin.process(&mut left, &mut right);
        let ceiling = 10.0f32.powf(-1.0 / 20.0);
        assert!(
            left.iter()
                .chain(right.iter())
                .all(|sample| sample.abs() <= ceiling + 1e-4),
            "limiter output exceeded the ceiling"
        );
        assert!(plugin.meter() > 0.0);
    }

    #[test]
    fn reverb_has_a_tail_after_the_input_stops() {
        let plugin = make("dc-reverb");
        plugin.set_parameters(&[0.0, 100.0, 3.0, 0.0, 30.0, 100.0]);
        let mut left = vec![0.0f32; 4096];
        let mut right = vec![0.0f32; 4096];
        left[0] = 1.0;
        right[0] = 1.0;
        plugin.process(&mut left, &mut right);
        let tail_energy: f32 = left[2000..].iter().map(|value| value.abs()).sum();
        assert!(tail_energy > 1e-5, "reverb produced no tail: {tail_energy}");
    }

    #[test]
    fn delay_echoes_after_the_configured_time() {
        let plugin = make("dc-delay");
        // 10 ms at 48 kHz = 480 samples, no feedback, full wet.
        plugin.set_parameters(&[0.0, 10.0, 10.0, 0.0, 100.0, 100.0, 0.0]);
        let mut left = vec![0.0f32; 1024];
        let mut right = vec![0.0f32; 1024];
        left[0] = 1.0;
        plugin.process(&mut left, &mut right);
        assert!(left[0].abs() < 1e-6);
        assert!((left[480] - 1.0).abs() < 1e-3, "echo at {}", left[480]);
    }

    #[test]
    fn width_mono_sums_both_channels() {
        let plugin = make("dc-width");
        plugin.set_parameters(&[0.0, 0.0, 0.0, 0.0]);
        let mut left = vec![1.0f32; 64];
        let mut right = vec![0.0f32; 64];
        plugin.process(&mut left, &mut right);
        for index in 0..64 {
            assert!((left[index] - 0.5).abs() < 1e-5);
            assert!((right[index] - 0.5).abs() < 1e-5);
        }
    }

    #[test]
    fn stock_files_write_to_disk() {
        let dir =
            std::env::temp_dir().join(format!("dontreecrab-stock-test-{}", std::process::id()));
        let path = dir.join("dc-limiter.dcfx");
        let info = stock_plugin_info("dc-limiter").unwrap();
        write_stock_file(&path, &stock_file(info)).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        let back: StockFile = serde_json::from_str(&text).unwrap();
        assert_eq!(back.id, "dc-limiter");
        assert_eq!(back.presets.len(), info.presets.len());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn dynamics_processors_reduce_gain() {
        let compressor = make("dc-compressor");
        compressor.set_parameters(&[-20.0, 4.0, 1.0, 50.0, 0.0, 100.0]);
        let mut left = vec![0.5f32; 2048];
        let mut right = vec![-0.5f32; 2048];
        compressor.process(&mut left, &mut right);
        let tail = left[1024..].iter().map(|value| value.abs()).sum::<f32>() / 1024.0;
        assert!(tail < 0.5, "compressor did not reduce gain: {tail}");
        assert!(compressor.meter() > 0.0);

        let gate = make("dc-gate");
        gate.set_parameters(&[-30.0, -60.0, 0.5, 0.0, 50.0]);
        let mut left = vec![0.001f32; 2048];
        let mut right = vec![0.001f32; 2048];
        gate.process(&mut left, &mut right);
        assert!(left[1500].abs() < 0.001 * 0.5);
        assert!(gate.meter() > 0.0);

        let expander = make("dc-expander");
        expander.set_parameters(&[-30.0, 2.0, 1.0, 50.0, -40.0]);
        let mut left = vec![0.002f32; 2048];
        let mut right = vec![0.002f32; 2048];
        expander.process(&mut left, &mut right);
        assert!(left[1500].abs() < 0.002 * 0.7);

        let deesser = make("dc-deesser");
        deesser.set_parameters(&[6000.0, -35.0, 6.0, 0.5, 50.0]);
        let mut left = vec![0.0f32; 1024];
        let mut right = vec![0.0f32; 1024];
        for (index, value) in left.iter_mut().enumerate() {
            *value = if index % 2 == 0 { 0.8 } else { -0.8 };
            right[index] = *value;
        }
        deesser.process(&mut left, &mut right);
        let tail = left[700..].iter().map(|value| value.abs()).sum::<f32>() / 324.0;
        assert!(tail < 0.8);
    }

    #[test]
    fn eq_and_filter_change_the_signal() {
        let filter = make("dc-filter");
        filter.set_parameters(&[0.0, 300.0, 0.707]);
        let mut left: Vec<f32> = (0..2048)
            .map(|index| (std::f32::consts::TAU * 8000.0 * index as f32 / 48_000.0).sin())
            .collect();
        let mut right = left.clone();
        filter.process(&mut left, &mut right);
        let rms = (left[1024..].iter().map(|value| value * value).sum::<f32>() / 1024.0).sqrt();
        assert!(rms < 0.3, "low-pass filter did not attenuate: {rms}");

        let eq = make("dc-parametric-eq");
        eq.set_parameters(&[120.0, 0.0, 1000.0, 12.0, 1.0, 8000.0, 0.0, 0.0]);
        let mut left: Vec<f32> = (0..4096)
            .map(|index| (std::f32::consts::TAU * 1000.0 * index as f32 / 48_000.0).sin() * 0.1)
            .collect();
        let mut right = left.clone();
        eq.process(&mut left, &mut right);
        let rms = (left[2048..].iter().map(|value| value * value).sum::<f32>() / 2048.0).sqrt();
        assert!(rms > 0.2, "parametric EQ did not boost the mid band: {rms}");
    }

    #[test]
    fn utility_plugins_route_channels() {
        let gain = make("dc-gain-phase");
        gain.set_parameters(&[0.0, 1.0, 0.0, 1.0]);
        let mut left = vec![0.5f32; 32];
        let mut right = vec![-0.25f32; 32];
        gain.process(&mut left, &mut right);
        // Swap then invert: L = -(-0.25) = 0.25, R = -(0.5) = -0.5.
        assert!((left[0] - 0.25).abs() < 1e-5);
        assert!((right[0] + 0.5).abs() < 1e-5);

        let ms = make("dc-mid-side");
        ms.set_parameters(&[0.0, 0.0, 1.0]);
        let mut left = vec![1.0f32; 16];
        let mut right = vec![0.0f32; 16];
        ms.process(&mut left, &mut right);
        assert!((left[0] - 0.5).abs() < 1e-5);
        assert!((right[0] - 0.5).abs() < 1e-5);

        let maximizer = make("dc-maximizer");
        maximizer.set_parameters(&[18.0, -1.0, 50.0, 1.0]);
        let mut left = vec![0.8f32; 2048];
        let mut right = vec![-0.8f32; 2048];
        maximizer.process(&mut left, &mut right);
        let ceiling = 10.0f32.powf(-1.0 / 20.0);
        assert!(left.iter().all(|value| value.abs() <= ceiling + 1e-4));
        assert!(maximizer.meter() > 0.0);
    }

    #[test]
    fn sidechain_compressor_uses_the_external_detector() {
        let plain = make("dc-compressor");
        plain.set_parameters(&[-20.0, 4.0, 1.0, 50.0, 0.0, 100.0, 0.0, 100.0]);
        let keyed = make("dc-compressor");
        keyed.set_parameters(&[-20.0, 4.0, 1.0, 50.0, 0.0, 100.0, 1.0, 100.0]);
        let mut plain_l = vec![0.02f32; 2048];
        let mut plain_r = vec![-0.02f32; 2048];
        let mut keyed_l = plain_l.clone();
        let mut keyed_r = plain_r.clone();
        let detector = vec![0.8f32; 2048];
        plain.process(&mut plain_l, &mut plain_r);
        keyed.process_with_sidechain(&mut keyed_l, &mut keyed_r, Some(&detector));
        let plain_peak = plain_l[1024..]
            .iter()
            .map(|v| v.abs())
            .fold(0.0f32, f32::max);
        let keyed_peak = keyed_l[1024..]
            .iter()
            .map(|v| v.abs())
            .fold(0.0f32, f32::max);
        assert!(
            keyed_peak < plain_peak * 0.5,
            "sidechain did not duck the signal: plain {plain_peak}, keyed {keyed_peak}"
        );
    }

    #[test]
    fn dcs_shimmer_stays_bounded_on_sustained_input() {
        let info = stock_plugin_info("dcs-shimmer").unwrap();
        let mut settings: Vec<Vec<f32>> = info
            .presets
            .iter()
            .map(|preset| preset.values.to_vec())
            .collect();
        let mut extreme = default_values(info);
        extreme[1] = 100.0; // Shimmer
        extreme[3] = 6.0; // Size
        settings.push(extreme);

        for values in settings {
            let plugin = make("dcs-shimmer");
            plugin.set_parameters(&values);
            let block = 480usize;
            let mut left = vec![0.0f32; block];
            let mut right = vec![0.0f32; block];
            let mut peak = 0.0f32;
            for block_index in 0..500 {
                for i in 0..block {
                    let index = block_index * block + i;
                    let sample =
                        (std::f32::consts::TAU * 440.0 * index as f32 / 48_000.0).sin() * 0.3;
                    left[i] = sample;
                    right[i] = sample;
                }
                plugin.process(&mut left, &mut right);
                for value in left.iter().chain(right.iter()) {
                    assert!(
                        value.is_finite(),
                        "DCS Shimmer produced a non-finite sample"
                    );
                    peak = peak.max(value.abs());
                }
            }
            assert!(
                peak <= 1.05,
                "DCS Shimmer peaked at {peak} with values {values:?}"
            );
        }

        // Freezing must hold a bounded tail instead of letting the pitch
        // feedback loop run away.
        let plugin = make("dcs-shimmer");
        let mut values = default_values(info);
        values[1] = 60.0;
        values[2] = 0.0; // Freeze off while feeding the reverb.
        values[4] = 45.0;
        values[5] = 100.0; // Wet only so the tail is easy to measure.
        plugin.set_parameters(&values);
        let block = 480usize;
        let mut left = vec![0.0f32; block];
        let mut right = vec![0.0f32; block];
        let mut phase = 0.0f32;
        for _ in 0..100 {
            for i in 0..block {
                phase = (phase + 440.0 / 48_000.0).fract();
                let sample = (phase * std::f32::consts::TAU).sin() * 0.3;
                left[i] = sample;
                right[i] = sample;
            }
            plugin.process(&mut left, &mut right);
        }
        values[2] = 1.0; // Freeze on, input stops.
        plugin.set_parameters(&values);
        let mut tail_peak = 0.0f32;
        for _ in 0..200 {
            left.fill(0.0);
            right.fill(0.0);
            plugin.process(&mut left, &mut right);
            for value in left.iter().chain(right.iter()) {
                assert!(
                    value.is_finite(),
                    "DCS Shimmer produced a non-finite sample"
                );
                tail_peak = tail_peak.max(value.abs());
            }
        }
        assert!(
            tail_peak > 0.01,
            "DCS Shimmer freeze produced no audible tail: {tail_peak}"
        );
        assert!(
            tail_peak <= 1.05,
            "DCS Shimmer freeze tail peaked at {tail_peak}"
        );
    }
    #[test]
    fn oversampling_and_response_graph_helpers_work() {
        for id in ["dc-saturation", "dc-distortion"] {
            let plugin = make(id);
            let info = stock_plugin_info(id).unwrap();
            let oversample = info.params.len() - 1;
            let mut values = default_values(info);
            values[oversample] = 2.0;
            plugin.set_parameters(&values);
            let mut left = vec![0.25f32; 512];
            let mut right = vec![-0.25f32; 512];
            plugin.process(&mut left, &mut right);
            assert!(
                left.iter()
                    .chain(right.iter())
                    .all(|value| value.is_finite())
            );
        }
        let boost = frequency_response_db(
            "dc-parametric-eq",
            &[120.0, 0.0, 1000.0, 12.0, 1.0, 8000.0, 0.0, 0.0],
            1000.0,
            48_000.0,
        )
        .unwrap();
        assert!(boost > 10.0, "EQ graph boost was {boost}");
        let cut =
            frequency_response_db("dc-filter", &[0.0, 300.0, 0.707], 8000.0, 48_000.0).unwrap();
        assert!(cut < -10.0, "low-pass graph at 8 kHz was {cut}");
        let bright =
            frequency_response_db("dc-tilt-eq", &[60.0, 1000.0, 0.0], 8000.0, 48_000.0).unwrap();
        assert!(bright > 2.0, "tilt EQ high shelf was {bright}");
        assert!(frequency_response_db("dc-reverb", &[0.0; 6], 1000.0, 48_000.0).is_none());
    }

    #[test]
    fn user_presets_save_and_update_in_dcfx() {
        let dir = std::env::temp_dir().join(format!(
            "dontreecrab-stock-preset-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let info = stock_plugin_info("dc-reverb").unwrap();
        let mut values = default_values(info);
        values[1] = 42.0;
        let presets = save_preset_in(&dir, "dc-reverb", "My Space", &values).unwrap();
        assert!(presets.iter().any(|preset| preset.name == "My Space"));
        let text = std::fs::read_to_string(dir.join("dc-reverb.dcfx")).unwrap();
        let file: StockFile = serde_json::from_str(&text).unwrap();
        let saved = file
            .presets
            .iter()
            .find(|preset| preset.name == "My Space")
            .unwrap();
        assert_eq!(saved.values[1], 42.0);

        values[1] = 18.0;
        let presets = save_preset_in(&dir, "dc-reverb", "my space", &values).unwrap();
        assert_eq!(
            presets
                .iter()
                .filter(|preset| preset.name.eq_ignore_ascii_case("my space"))
                .count(),
            1
        );
        let text = std::fs::read_to_string(dir.join("dc-reverb.dcfx")).unwrap();
        let file: StockFile = serde_json::from_str(&text).unwrap();
        let saved = file
            .presets
            .iter()
            .find(|preset| preset.name.eq_ignore_ascii_case("my space"))
            .unwrap();
        assert_eq!(saved.values[1], 18.0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn vintage_plugins_report_output_levels() {
        for id in [
            "dc-tape",
            "dc-valve",
            "dc-opto",
            "dc-fet",
            "dc-bus-comp",
            "dc-spring",
            "dc-space-echo",
            "dc-rotary",
            "dc-plate",
            "dc-vari-mu",
            "dc-tube-eq",
            "dc-dimension",
            "dc-master-eq",
            "dc-digital-reverb",
            "dc-harmonizer",
            "dc-digital-delay",
            "dc-console-pre",
            "dc-vca-comp",
            "dc-bbd-flanger",
            "dc-drawmer-gate",
            "dc-drum-echo",
            "dc-cassette",
            "dc-graphic-eq",
            "dc-diode-comp",
            "dc-exciter",
            "dc-subharmonic",
            "dc-transient-designer",
            "dc-omnipressor",
        ] {
            let plugin = make(id);
            let info = stock_plugin_info(id).unwrap();
            assert_eq!(info.category, "Vintage");
            let mut left: Vec<f32> = (0..4096)
                .map(|index| (std::f32::consts::TAU * 440.0 * index as f32 / 48_000.0).sin() * 0.3)
                .collect();
            let mut right = left.clone();
            plugin.process(&mut left, &mut right);
            let (meter_l, meter_r) = plugin.output_meter();
            assert!(meter_l.is_finite() && meter_r.is_finite());
            assert!(meter_l > 0.001, "{id} left meter was {meter_l}");
            assert!(meter_r > 0.001, "{id} right meter was {meter_r}");
            assert!(
                left.iter()
                    .chain(right.iter())
                    .all(|value| value.is_finite())
            );
            if id == "dc-tape" || id == "dc-valve" {
                let mut values = default_values(info);
                let last = values.len() - 1;
                values[last] = 2.0; // 4x oversampling
                plugin.set_parameters(&values);
                let mut left = vec![0.2f32; 512];
                let mut right = vec![-0.2f32; 512];
                plugin.process(&mut left, &mut right);
                assert!(
                    left.iter()
                        .chain(right.iter())
                        .all(|value| value.is_finite())
                );
            }
        }
    }

    #[test]
    fn opto_power_limit_emphasis_switches_work() {
        let plugin = make("dc-opto");
        let info = stock_plugin_info("dc-opto").unwrap();
        let mut values = default_values(info);
        assert_eq!(values.len(), 9);
        // Default (Compress, Flat, On) compresses loud input.
        let mut left = vec![0.5f32; 4096];
        let mut right = left.clone();
        plugin.process(&mut left, &mut right);
        assert!(left[3000].abs() < 0.5);
        assert!(plugin.meter() > 0.0);

        // Power off: dry bypass, meters drop to zero.
        values[8] = 0.0;
        plugin.set_parameters(&values);
        let mut left = vec![0.25f32; 1024];
        let mut right = vec![-0.25f32; 1024];
        plugin.process(&mut left, &mut right);
        assert!((left[512] - 0.25).abs() < 1e-6);
        assert!((right[512] + 0.25).abs() < 1e-6);
        assert_eq!(plugin.meter(), 0.0);
        assert_eq!(plugin.output_meter(), (0.0, 0.0));

        // Limit mode reduces more than Compress mode.
        values[8] = 1.0;
        values[0] = 80.0;
        values[6] = 0.0;
        plugin.set_parameters(&values);
        let mut left_c = vec![0.5f32; 4096];
        let mut right_c = left_c.clone();
        plugin.process(&mut left_c, &mut right_c);
        let compress_level = left_c[3000].abs();
        values[6] = 1.0;
        plugin.set_parameters(&values);
        let mut left_l = vec![0.5f32; 4096];
        let mut right_l = left_l.clone();
        plugin.process(&mut left_l, &mut right_l);
        assert!(left_l[3000].abs() < compress_level);

        // Emphasis switch processes cleanly.
        values[7] = 1.0;
        plugin.set_parameters(&values);
        let mut left_e = vec![0.5f32; 1024];
        let mut right_e = left_e.clone();
        plugin.process(&mut left_e, &mut right_e);
        assert!(
            left_e
                .iter()
                .chain(right_e.iter())
                .all(|value| value.is_finite())
        );
    }

    #[test]
    fn valve_power_switch_bypasses() {
        let plugin = make("dc-valve");
        let info = stock_plugin_info("dc-valve").unwrap();
        let mut values = default_values(info);
        assert_eq!(values.len(), 8);
        values[7] = 0.0; // Power Off
        plugin.set_parameters(&values);
        let mut left = vec![0.25f32; 1024];
        let mut right = vec![-0.25f32; 1024];
        plugin.process(&mut left, &mut right);
        assert!((left[512] - 0.25).abs() < 1e-6);
        assert!((right[512] + 0.25).abs() < 1e-6);
        assert_eq!(plugin.output_meter(), (0.0, 0.0));

        values[7] = 1.0; // Power On
        plugin.set_parameters(&values);
        let mut left = vec![0.5f32; 1024];
        let mut right = left.clone();
        plugin.process(&mut left, &mut right);
        assert!(
            left.iter()
                .chain(right.iter())
                .all(|value| value.is_finite())
        );
        let (meter_l, meter_r) = plugin.output_meter();
        assert!(meter_l > 0.0 && meter_r > 0.0);
    }

    #[test]
    fn bus_comp_auto_fade_rate_and_headroom_work() {
        let plugin = make("dc-bus-comp");
        let info = stock_plugin_info("dc-bus-comp").unwrap();
        let mut values = default_values(info);
        assert_eq!(values.len(), 11);

        // Auto Fade On with the 1 s rate fades the output to silence.
        values[7] = 0.0; // 1 s
        values[8] = 1.0; // Auto Fade On
        plugin.set_parameters(&values);
        let mut left = vec![0.1f32; 60_000];
        let mut right = left.clone();
        plugin.process(&mut left, &mut right);
        assert!(
            left[59_000].abs() < 1e-4,
            "auto fade did not reach silence: {}",
            left[59_000]
        );

        // Turning Auto Fade Off fades back in over the same rate.
        values[8] = 0.0;
        plugin.set_parameters(&values);
        let mut left = vec![0.1f32; 60_000];
        let mut right = left.clone();
        plugin.process(&mut left, &mut right);
        assert!(
            left[59_000].abs() > 0.01,
            "auto fade did not fade back in: {}",
            left[59_000]
        );

        // Headroom trim attenuates the signal into the compressor.
        values[9] = 0.0;
        plugin.set_parameters(&values);
        let mut left_0 = vec![0.1f32; 1024];
        let mut right_0 = left_0.clone();
        plugin.process(&mut left_0, &mut right_0);
        values[9] = 12.0;
        plugin.set_parameters(&values);
        let mut left_hr = vec![0.1f32; 1024];
        let mut right_hr = left_hr.clone();
        plugin.process(&mut left_hr, &mut right_hr);
        assert!(
            left_hr[900].abs() < left_0[900].abs(),
            "HR trim did not attenuate: {} vs {}",
            left_hr[900],
            left_0[900]
        );
    }

    #[test]
    fn bus_comp_in_switch_bypasses() {
        let plugin = make("dc-bus-comp");
        let info = stock_plugin_info("dc-bus-comp").unwrap();
        let mut values = default_values(info);
        assert_eq!(values.len(), 11);
        values[10] = 0.0; // OUT / bypass
        plugin.set_parameters(&values);
        let mut left = vec![0.25f32; 1024];
        let mut right = vec![-0.25f32; 1024];
        plugin.process(&mut left, &mut right);
        assert!((left[512] - 0.25).abs() < 1e-6);
        assert!((right[512] + 0.25).abs() < 1e-6);
        assert_eq!(plugin.meter(), 0.0);
        assert_eq!(plugin.output_meter(), (0.0, 0.0));

        values[10] = 1.0; // IN / engaged
        values[0] = -30.0;
        plugin.set_parameters(&values);
        let mut left = vec![0.5f32; 2048];
        let mut right = left.clone();
        plugin.process(&mut left, &mut right);
        assert!(plugin.meter() > 0.0);
        assert!(left[1500].abs() < 0.5);
    }

    #[test]
    fn pack_two_switches_bypass_and_process() {
        for (id, power_index) in [
            ("dc-space-echo", 10usize),
            ("dc-rotary", 7),
            ("dc-plate", 8),
            ("dc-vari-mu", 8),
            ("dc-tube-eq", 9),
            ("dc-dimension", 2),
        ] {
            let plugin = make(id);
            let info = stock_plugin_info(id).unwrap();
            let mut values = default_values(info);
            values[power_index] = 0.0;
            plugin.set_parameters(&values);
            let mut left = vec![0.2f32; 2048];
            let mut right = vec![0.15f32; 2048];
            plugin.process(&mut left, &mut right);
            assert!((left[1024] - 0.2).abs() < 1e-6, "{id} did not bypass");
            assert!((right[1024] - 0.15).abs() < 1e-6, "{id} did not bypass");
            assert_eq!(plugin.output_meter(), (0.0, 0.0), "{id} meter");

            values[power_index] = 1.0;
            plugin.set_parameters(&values);
            let mut left = vec![0.2f32; 2048];
            let mut right = vec![0.15f32; 2048];
            plugin.process(&mut left, &mut right);
            let (meter_l, meter_r) = plugin.output_meter();
            assert!(
                meter_l > 0.0001 && meter_r > 0.0001,
                "{id} processed meter {meter_l}/{meter_r}"
            );
        }

        // DCVA Tone EQ IN switch also bypasses when OUT.
        let plugin = make("dc-tube-eq");
        let info = stock_plugin_info("dc-tube-eq").unwrap();
        let mut values = default_values(info);
        values[8] = 0.0;
        plugin.set_parameters(&values);
        let mut left = vec![0.2f32; 512];
        let mut right = vec![-0.2f32; 512];
        plugin.process(&mut left, &mut right);
        assert!((left[256] - 0.2).abs() < 1e-6);
        assert_eq!(plugin.output_meter(), (0.0, 0.0));
    }

    #[test]
    fn pack_three_switches_bypass_and_process() {
        for (id, power_index) in [
            ("dc-master-eq", 9usize),
            ("dc-digital-reverb", 12),
            ("dc-harmonizer", 8),
            ("dc-digital-delay", 7),
            ("dc-console-pre", 10),
            ("dc-vca-comp", 4),
            ("dc-bbd-flanger", 7),
            ("dc-drawmer-gate", 9),
        ] {
            let plugin = make(id);
            let info = stock_plugin_info(id).unwrap();
            let mut values = default_values(info);
            values[power_index] = 0.0;
            plugin.set_parameters(&values);
            let mut left = vec![0.2f32; 2048];
            let mut right = vec![0.15f32; 2048];
            plugin.process(&mut left, &mut right);
            assert!((left[1024] - 0.2).abs() < 1e-6, "{id} did not bypass");
            assert!((right[1024] - 0.15).abs() < 1e-6, "{id} did not bypass");
            assert_eq!(plugin.output_meter(), (0.0, 0.0), "{id} meter");

            values[power_index] = 1.0;
            plugin.set_parameters(&values);
            let mut left = vec![0.2f32; 4096];
            let mut right = vec![0.15f32; 4096];
            plugin.process(&mut left, &mut right);
            let (meter_l, meter_r) = plugin.output_meter();
            assert!(
                meter_l > 0.0001 && meter_r > 0.0001,
                "{id} processed meter {meter_l}/{meter_r}"
            );
        }
    }

    #[test]
    fn pack_four_switches_bypass_and_process() {
        for (id, power_index) in [
            ("dc-drum-echo", 8usize),
            ("dc-cassette", 9),
            ("dc-graphic-eq", 12),
            ("dc-diode-comp", 10),
            ("dc-exciter", 6),
            ("dc-subharmonic", 7),
            ("dc-transient-designer", 4),
            ("dc-omnipressor", 11),
        ] {
            let plugin = make(id);
            let info = stock_plugin_info(id).unwrap();
            let mut values = default_values(info);
            values[power_index] = 0.0;
            plugin.set_parameters(&values);
            let mut left = vec![0.2f32; 2048];
            let mut right = vec![0.15f32; 2048];
            plugin.process(&mut left, &mut right);
            assert!((left[1024] - 0.2).abs() < 1e-6, "{id} did not bypass");
            assert!((right[1024] - 0.15).abs() < 1e-6, "{id} did not bypass");
            assert_eq!(plugin.output_meter(), (0.0, 0.0), "{id} meter");

            values[power_index] = 1.0;
            plugin.set_parameters(&values);
            let mut left = vec![0.2f32; 8192];
            let mut right = vec![0.15f32; 8192];
            plugin.process(&mut left, &mut right);
            let (meter_l, meter_r) = plugin.output_meter();
            assert!(
                meter_l > 0.0001 && meter_r > 0.0001,
                "{id} processed meter {meter_l}/{meter_r}"
            );
        }
    }

    #[test]
    fn reverb_24_internal_mix_and_trims_work() {
        let info = stock_plugin_info("dc-digital-reverb").unwrap();
        let mut values = default_values(info);
        // Mix 0 passes the dry signal at unity.
        values[8] = 0.0;
        let plugin = make("dc-digital-reverb");
        plugin.set_parameters(&values);
        let mut left = vec![0.2f32; 512];
        let mut right = vec![-0.1f32; 512];
        plugin.process(&mut left, &mut right);
        assert!((left[256] - 0.2).abs() < 1e-5);
        assert!((right[256] + 0.1).abs() < 1e-5);
        // Input and output trims scale the dry signal.
        values[13] = 6.0206;
        values[14] = -6.0206;
        let plugin = make("dc-digital-reverb");
        plugin.set_parameters(&values);
        let mut left = vec![0.2f32; 512];
        let mut right = vec![-0.1f32; 512];
        plugin.process(&mut left, &mut right);
        assert!((left[256] - 0.2).abs() < 1e-3);
        // Mix 100 swaps in the reverb tail.
        values[8] = 100.0;
        values[13] = 0.0;
        values[14] = 0.0;
        let plugin = make("dc-digital-reverb");
        plugin.set_parameters(&values);
        let mut left = vec![0.2f32; 4096];
        let mut right = vec![0.2f32; 4096];
        plugin.process(&mut left, &mut right);
        assert!((left[4000] - 0.2).abs() > 1e-4);
    }

    #[test]
    fn dcs_pack_one_bypass_and_process() {
        for (id, power_index) in [
            ("dcs-multiband-comp", 6usize),
            ("dcs-dynamic-eq", 0),
            ("dcs-truepeak", 5),
            ("dcs-deesser-pro", 8),
            ("dcs-channel-strip", 22),
            ("dcs-multiband-drive", 10),
        ] {
            let plugin = make(id);
            let info = stock_plugin_info(id).unwrap();
            assert_eq!(info.category, "Studio");
            let mut values = default_values(info);
            values[power_index] = 0.0;
            plugin.set_parameters(&values);
            let mut left = vec![0.2f32; 2048];
            let mut right = vec![0.15f32; 2048];
            plugin.process(&mut left, &mut right);
            assert!((left[1024] - 0.2).abs() < 1e-6, "{id} did not bypass");
            assert!((right[1024] - 0.15).abs() < 1e-6, "{id} did not bypass");
            assert_eq!(plugin.output_meter(), (0.0, 0.0), "{id} meter");

            values[power_index] = 1.0;
            plugin.set_parameters(&values);
            let mut left: Vec<f32> = (0..8192)
                .map(|index| (std::f32::consts::TAU * 440.0 * index as f32 / 48_000.0).sin() * 0.3)
                .collect();
            let mut right = left.clone();
            plugin.process(&mut left, &mut right);
            let (meter_l, meter_r) = plugin.output_meter();
            assert!(
                meter_l > 0.0001 && meter_r > 0.0001,
                "{id} processed meter {meter_l}/{meter_r}"
            );
            assert!(
                left.iter()
                    .chain(right.iter())
                    .all(|value| value.is_finite())
            );
        }
    }

    #[test]
    fn dcs_pack_two_bypass_and_process() {
        for (id, power_index) in [
            ("dcs-denoise", 5usize),
            ("dcs-dehum", 4),
            ("dcs-declick", 3),
            ("dcs-dereverb", 5),
            ("dcs-phasescope", 2),
            ("dcs-spectrum", 2),
        ] {
            let plugin = make(id);
            let info = stock_plugin_info(id).unwrap();
            assert_eq!(info.category, "Studio");
            let mut values = default_values(info);
            values[power_index] = 0.0;
            plugin.set_parameters(&values);
            let mut left = vec![0.2f32; 2048];
            let mut right = vec![0.15f32; 2048];
            plugin.process(&mut left, &mut right);
            assert!((left[1024] - 0.2).abs() < 1e-6, "{id} did not bypass");
            assert!((right[1024] - 0.15).abs() < 1e-6, "{id} did not bypass");
            assert_eq!(plugin.output_meter(), (0.0, 0.0), "{id} meter");

            values[power_index] = 1.0;
            plugin.set_parameters(&values);
            let mut left: Vec<f32> = (0..8192)
                .map(|index| (std::f32::consts::TAU * 440.0 * index as f32 / 48_000.0).sin() * 0.3)
                .collect();
            let mut right = left.clone();
            plugin.process(&mut left, &mut right);
            let (meter_l, meter_r) = plugin.output_meter();
            assert!(
                meter_l > 0.0001 && meter_r > 0.0001,
                "{id} processed meter {meter_l}/{meter_r}"
            );
            assert!(
                left.iter()
                    .chain(right.iter())
                    .all(|value| value.is_finite())
            );
            if id == "dcs-phasescope" {
                assert!(!plugin.phase_scope().is_empty());
            }
            if id == "dcs-spectrum" {
                assert_eq!(plugin.spectrum().len(), 48);
            }
        }
    }

    #[test]
    fn dcs_pack_three_bypass_and_process() {
        for (id, power_index) in [
            ("dcs-convolution", 6usize),
            ("dcs-pitchfix", 5),
            ("dcs-shimmer", 7),
            ("dcs-vocoder", 6),
            ("dcs-ringmod", 4),
            ("dcs-loudness", 1),
        ] {
            let plugin = make(id);
            let info = stock_plugin_info(id).unwrap();
            assert_eq!(info.category, "Studio");
            let mut values = default_values(info);
            values[power_index] = 0.0;
            plugin.set_parameters(&values);
            let mut left = vec![0.2f32; 2048];
            let mut right = vec![0.15f32; 2048];
            plugin.process(&mut left, &mut right);
            assert!((left[1024] - 0.2).abs() < 1e-6, "{id} did not bypass");
            assert!((right[1024] - 0.15).abs() < 1e-6, "{id} did not bypass");
            assert_eq!(plugin.output_meter(), (0.0, 0.0), "{id} meter");

            values[power_index] = 1.0;
            plugin.set_parameters(&values);
            let mut left: Vec<f32> = (0..8192)
                .map(|index| (std::f32::consts::TAU * 440.0 * index as f32 / 48_000.0).sin() * 0.3)
                .collect();
            let mut right = left.clone();
            let input = left.clone();
            plugin.process(&mut left, &mut right);
            let (meter_l, meter_r) = plugin.output_meter();
            assert!(
                meter_l > 0.0001 && meter_r > 0.0001,
                "{id} processed meter {meter_l}/{meter_r}"
            );
            assert!(
                left.iter()
                    .chain(right.iter())
                    .all(|value| value.is_finite())
            );
            if id == "dcs-loudness" {
                assert!(
                    left.iter().zip(&input).all(|(a, b)| (a - b).abs() < 1e-6),
                    "loudness must pass audio through unchanged"
                );
                let (short, integrated, peak) = plugin.loudness();
                assert!(short.is_finite() && integrated.is_finite() && peak.is_finite());
                assert!(short > -80.0);
            }
        }
    }

    #[test]
    fn dcs_pack_four_bypass_and_process() {
        for (id, power_index) in [
            ("dcs-harmonizer", 8usize),
            ("dcs-vocal-rider", 5),
            ("dcs-deplosive", 5),
            ("dcs-ensemble", 7),
            ("dcs-stereo-delay", 9),
            ("dcs-imager", 5),
        ] {
            let plugin = make(id);
            let info = stock_plugin_info(id).unwrap();
            assert_eq!(info.category, "Studio");
            let mut values = default_values(info);
            values[power_index] = 0.0;
            plugin.set_parameters(&values);
            let mut left = vec![0.2f32; 2048];
            let mut right = vec![0.15f32; 2048];
            plugin.process(&mut left, &mut right);
            assert!((left[1024] - 0.2).abs() < 1e-6, "{id} did not bypass");
            assert!((right[1024] - 0.15).abs() < 1e-6, "{id} did not bypass");
            assert_eq!(plugin.output_meter(), (0.0, 0.0), "{id} meter");

            values[power_index] = 1.0;
            plugin.set_parameters(&values);
            let mut left: Vec<f32> = (0..8192)
                .map(|index| (std::f32::consts::TAU * 440.0 * index as f32 / 48_000.0).sin() * 0.3)
                .collect();
            let mut right = left.clone();
            plugin.process(&mut left, &mut right);
            let (meter_l, meter_r) = plugin.output_meter();
            assert!(
                meter_l > 0.0001 && meter_r > 0.0001,
                "{id} processed meter {meter_l}/{meter_r}"
            );
            assert!(
                left.iter()
                    .chain(right.iter())
                    .all(|value| value.is_finite())
            );
            if id == "dcs-vocal-rider" {
                assert!(plugin.rider_gain().is_finite());
            }
            if id == "dcs-deplosive" {
                assert!(plugin.meter().is_finite());
            }
        }
    }

    #[test]
    fn dcgp_pack_one_bypass_and_process() {
        for (id, power_index) in [
            ("dcgp-overdrive", 5usize),
            ("dcgp-distortion", 5),
            ("dcgp-fuzz", 5),
            ("dcgp-boost", 5),
            ("dcgp-compressor", 5),
            ("dcgp-gate", 4),
        ] {
            let plugin = make(id);
            let info = stock_plugin_info(id).unwrap();
            assert_eq!(info.category, "Pedal");
            let mut values = default_values(info);
            values[power_index] = 0.0;
            plugin.set_parameters(&values);
            let mut left = vec![0.2f32; 2048];
            let mut right = vec![0.15f32; 2048];
            plugin.process(&mut left, &mut right);
            assert!((left[1024] - 0.2).abs() < 1e-6, "{id} did not bypass");
            assert!((right[1024] - 0.15).abs() < 1e-6, "{id} did not bypass");
            assert_eq!(plugin.output_meter(), (0.0, 0.0), "{id} meter");

            values[power_index] = 1.0;
            plugin.set_parameters(&values);
            let mut left: Vec<f32> = (0..8192)
                .map(|index| (std::f32::consts::TAU * 440.0 * index as f32 / 48_000.0).sin() * 0.3)
                .collect();
            let mut right = left.clone();
            plugin.process(&mut left, &mut right);
            let (meter_l, meter_r) = plugin.output_meter();
            assert!(
                meter_l > 0.0001 && meter_r > 0.0001,
                "{id} processed meter {meter_l}/{meter_r}"
            );
            assert!(
                left.iter()
                    .chain(right.iter())
                    .all(|value| value.is_finite())
            );
        }
    }

    #[test]
    fn dcgp_pack_two_bypass_and_process() {
        for (id, power_index) in [
            ("dcgp-chorus", 4usize),
            ("dcgp-flanger", 5),
            ("dcgp-phaser", 5),
            ("dcgp-tremolo", 4),
            ("dcgp-univibe", 5),
            ("dcgp-autowah", 5),
        ] {
            let plugin = make(id);
            let info = stock_plugin_info(id).unwrap();
            assert_eq!(info.category, "Pedal");
            let mut values = default_values(info);
            values[power_index] = 0.0;
            plugin.set_parameters(&values);
            let mut left = vec![0.2f32; 2048];
            let mut right = vec![0.15f32; 2048];
            plugin.process(&mut left, &mut right);
            assert!((left[1024] - 0.2).abs() < 1e-6, "{id} did not bypass");
            assert!((right[1024] - 0.15).abs() < 1e-6, "{id} did not bypass");
            assert_eq!(plugin.output_meter(), (0.0, 0.0), "{id} meter");

            values[power_index] = 1.0;
            plugin.set_parameters(&values);
            let mut left: Vec<f32> = (0..8192)
                .map(|index| (std::f32::consts::TAU * 440.0 * index as f32 / 48_000.0).sin() * 0.3)
                .collect();
            let mut right = left.clone();
            plugin.process(&mut left, &mut right);
            let (meter_l, meter_r) = plugin.output_meter();
            assert!(
                meter_l > 0.0001 && meter_r > 0.0001,
                "{id} processed meter {meter_l}/{meter_r}"
            );
            assert!(
                left.iter()
                    .chain(right.iter())
                    .all(|value| value.is_finite())
            );
        }
    }

    #[test]
    fn dcgp_pack_three_bypass_and_process() {
        for (id, power_index) in [
            ("dcgp-analog-delay", 5usize),
            ("dcgp-digital-delay", 6),
            ("dcgp-spring-reverb", 5),
            ("dcgp-plate-reverb", 5),
            ("dcgp-octave", 5),
            ("dcgp-graphic-eq", 8),
        ] {
            let plugin = make(id);
            let info = stock_plugin_info(id).unwrap();
            assert_eq!(info.category, "Pedal");
            let mut values = default_values(info);
            values[power_index] = 0.0;
            plugin.set_parameters(&values);
            let mut left = vec![0.2f32; 2048];
            let mut right = vec![0.15f32; 2048];
            plugin.process(&mut left, &mut right);
            assert!((left[1024] - 0.2).abs() < 1e-6, "{id} did not bypass");
            assert!((right[1024] - 0.15).abs() < 1e-6, "{id} did not bypass");
            assert_eq!(plugin.output_meter(), (0.0, 0.0), "{id} meter");

            values[power_index] = 1.0;
            plugin.set_parameters(&values);
            let mut left: Vec<f32> = (0..8192)
                .map(|index| (std::f32::consts::TAU * 440.0 * index as f32 / 48_000.0).sin() * 0.3)
                .collect();
            let mut right = left.clone();
            plugin.process(&mut left, &mut right);
            let (meter_l, meter_r) = plugin.output_meter();
            assert!(
                meter_l > 0.0001 && meter_r > 0.0001,
                "{id} processed meter {meter_l}/{meter_r}"
            );
            assert!(
                left.iter()
                    .chain(right.iter())
                    .all(|value| value.is_finite())
            );
        }
    }

    #[test]
    fn dcgp_pack_four_to_six_bypass_and_process() {
        for (id, power_index) in [
            ("dcgp-synth", 5usize),
            ("dcgp-harmonizer", 5),
            ("dcgp-ringmod", 4),
            ("dcgp-bitcrusher", 5),
            ("dcgp-formant", 6),
            ("dcgp-freeze", 5),
            ("dcgp-tuner", 2),
            ("dcgp-buffer", 4),
            ("dcgp-volume", 4),
            ("dcgp-acoustic", 4),
            ("dcgp-bass-driver", 5),
            ("dcgp-bass-preamp", 5),
            ("dcgp-tweed-box", 5),
            ("dcgp-british-box", 5),
            ("dcgp-clean-box", 5),
            ("dcgp-lead-box", 5),
            ("dcgp-modern-box", 5),
            ("dcgp-cab-sim", 5),
        ] {
            let plugin = make(id);
            let info = stock_plugin_info(id).unwrap();
            assert_eq!(info.category, "Pedal");
            let mut values = default_values(info);
            values[power_index] = 0.0;
            plugin.set_parameters(&values);
            let mut left = vec![0.2f32; 2048];
            let mut right = vec![0.15f32; 2048];
            plugin.process(&mut left, &mut right);
            assert!((left[1024] - 0.2).abs() < 1e-6, "{id} did not bypass");
            assert!((right[1024] - 0.15).abs() < 1e-6, "{id} did not bypass");
            assert_eq!(plugin.output_meter(), (0.0, 0.0), "{id} meter");

            values[power_index] = 1.0;
            if id == "dcgp-tuner" {
                values[0] = 0.0;
            }
            plugin.set_parameters(&values);
            let mut left: Vec<f32> = (0..8192)
                .map(|index| (std::f32::consts::TAU * 440.0 * index as f32 / 48_000.0).sin() * 0.3)
                .collect();
            let mut right = left.clone();
            plugin.process(&mut left, &mut right);
            let (meter_l, meter_r) = plugin.output_meter();
            assert!(
                meter_l > 0.0001 && meter_r > 0.0001,
                "{id} processed meter {meter_l}/{meter_r}"
            );
            assert!(
                left.iter()
                    .chain(right.iter())
                    .all(|value| value.is_finite())
            );
            if id == "dcgp-tuner" {
                let (freq, midi, cents) = plugin.tuner();
                assert!(freq > 400.0 && freq < 480.0, "tuner freq {freq}");
                assert!((midi - 69.0).abs() < 0.5, "tuner midi {midi}");
                assert!(cents.is_finite());
            }
        }
    }

    #[test]
    fn dcamp_pack_one_and_two_bypass_and_process() {
        for (id, category, power_index) in [
            ("dcamp-tweed", "Amp", 7usize),
            ("dcamp-blackface", "Amp", 7),
            ("dcamp-chime", "Amp", 7),
            ("dcamp-plexi", "Amp", 7),
            ("dcamp-jcm", "Amp", 7),
            ("dcamp-modern", "Amp", 7),
            ("dcamp-bass", "Amp", 7),
            ("dcamp-cab-tweed-112", "Cab", 5),
            ("dcamp-cab-blackface-112", "Cab", 5),
            ("dcamp-cab-british-212", "Cab", 5),
            ("dcamp-cab-greenback-412", "Cab", 5),
            ("dcamp-cab-v30-412", "Cab", 5),
            ("dcamp-cab-bass-410", "Cab", 5),
        ] {
            let plugin = make(id);
            let info = stock_plugin_info(id).unwrap();
            assert_eq!(info.category, category);
            let mut values = default_values(info);
            values[power_index] = 0.0;
            plugin.set_parameters(&values);
            let mut left = vec![0.2f32; 2048];
            let mut right = vec![0.15f32; 2048];
            plugin.process(&mut left, &mut right);
            assert!((left[1024] - 0.2).abs() < 1e-6, "{id} did not bypass");
            assert!((right[1024] - 0.15).abs() < 1e-6, "{id} did not bypass");
            assert_eq!(plugin.output_meter(), (0.0, 0.0), "{id} meter");

            values[power_index] = 1.0;
            plugin.set_parameters(&values);
            let mut left: Vec<f32> = (0..8192)
                .map(|index| (std::f32::consts::TAU * 440.0 * index as f32 / 48_000.0).sin() * 0.3)
                .collect();
            let mut right = left.clone();
            plugin.process(&mut left, &mut right);
            let (meter_l, meter_r) = plugin.output_meter();
            assert!(
                meter_l > 0.0001 && meter_r > 0.0001,
                "{id} processed meter {meter_l}/{meter_r}"
            );
            assert!(
                left.iter()
                    .chain(right.iter())
                    .all(|value| value.is_finite())
            );
        }
    }

    #[test]
    fn dcamp_pack_three_analyzers_looper_and_external_ir() {
        for (id, category, power_index) in [
            ("dcamp-dumble", "Amp", 7usize),
            ("dcamp-orange", "Amp", 7),
            ("dcamp-mark", "Amp", 7),
            ("dcamp-hiwatt", "Amp", 7),
            ("dcamp-supro", "Amp", 7),
            ("dcamp-bassman", "Amp", 7),
            ("dcamp-cab-1x8", "Cab", 5),
            ("dcamp-cab-1x10", "Cab", 5),
            ("dcamp-cab-1x15-bass", "Cab", 5),
            ("dcamp-cab-2x10-bass", "Cab", 5),
            ("dcamp-cab-2x12-open", "Cab", 5),
            ("dcamp-cab-4x12-alnico", "Cab", 5),
        ] {
            let plugin = make(id);
            let info = stock_plugin_info(id).unwrap();
            assert_eq!(info.category, category);
            let mut values = default_values(info);
            values[power_index] = 0.0;
            plugin.set_parameters(&values);
            let mut left = vec![0.2f32; 2048];
            let mut right = vec![0.15f32; 2048];
            plugin.process(&mut left, &mut right);
            assert!((left[1024] - 0.2).abs() < 1e-6, "{id} did not bypass");
            values[power_index] = 1.0;
            plugin.set_parameters(&values);
            let mut left: Vec<f32> = (0..8192)
                .map(|index| (std::f32::consts::TAU * 440.0 * index as f32 / 48_000.0).sin() * 0.3)
                .collect();
            let mut right = left.clone();
            plugin.process(&mut left, &mut right);
            let (meter_l, meter_r) = plugin.output_meter();
            assert!(
                meter_l > 0.0001 && meter_r > 0.0001,
                "{id} meter {meter_l}/{meter_r}"
            );
            assert!(
                left.iter()
                    .chain(right.iter())
                    .all(|value| value.is_finite())
            );
        }

        // Looper: record, play, progress and clear.
        let looper = make("dcgp-looper");
        let info = stock_plugin_info("dcgp-looper").unwrap();
        let mut values = default_values(info);
        values[0] = 1.0; // record
        looper.set_parameters(&values);
        let mut left = vec![0.2f32; 4800];
        let mut right = vec![0.2f32; 4800];
        looper.process(&mut left, &mut right);
        let (loop_secs, _) = looper.looper_progress();
        assert!(loop_secs > 0.05, "looper recorded {loop_secs}s");
        values[0] = 0.0;
        values[1] = 1.0; // play
        looper.set_parameters(&values);
        let mut left = vec![0.0f32; 4800];
        let mut right = vec![0.0f32; 4800];
        looper.process(&mut left, &mut right);
        assert!(looper.output_meter().0 > 0.0001);
        assert!(left.iter().any(|v| v.abs() > 0.0001));
        looper.looper_clear();
        assert_eq!(looper.looper_progress().0, 0.0);

        // Spectrogram and oscilloscope analyser hooks.
        let spec = make("dcs-spectrogram");
        let mut left: Vec<f32> = (0..16384)
            .map(|index| (std::f32::consts::TAU * 1000.0 * index as f32 / 48_000.0).sin() * 0.4)
            .collect();
        let mut right = left.clone();
        spec.process(&mut left, &mut right);
        let bands = spec.spectrum();
        assert_eq!(bands.len(), 48);
        let history = spec.spectrogram();
        assert_eq!(history.len(), 48 * 64);
        assert!(history.iter().any(|value| *value > 0.0001));
        assert!(
            (left[100] - (std::f32::consts::TAU * 1000.0 * 100.0 / 48_000.0).sin() * 0.4).abs()
                < 1e-6
        );

        let scope = make("dcs-oscilloscope");
        let mut left: Vec<f32> = (0..4096)
            .map(|index| (std::f32::consts::TAU * 440.0 * index as f32 / 48_000.0).sin() * 0.5)
            .collect();
        let mut right = left.clone();
        scope.process(&mut left, &mut right);
        let wave = scope.waveform();
        assert_eq!(wave.len(), 1024);
        assert!(wave.iter().any(|value| value.abs() > 0.1));

        // External IR loader shared by DCAMP Cab, DCS Convolution and DCGP Cab Sim.
        let path = std::env::temp_dir().join("dontreecrab_test_ir.wav");
        {
            let spec = hound::WavSpec {
                channels: 1,
                sample_rate: 48_000,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            };
            let mut writer = hound::WavWriter::create(&path, spec).unwrap();
            for i in 0..1024 {
                let value = if i == 0 { 1.0 } else { 0.0 };
                writer.write_sample((value * 16000.0) as i16).unwrap();
            }
            writer.finalize().unwrap();
        }
        for (id, ir_mode_index) in [
            ("dcamp-cab-tweed-112", 6usize),
            ("dcs-convolution", 7),
            ("dcgp-cab-sim", 6),
        ] {
            let plugin = make(id);
            let name = plugin.load_ir_file(path.to_str().unwrap()).unwrap();
            assert!(name.ends_with(".wav"));
            assert_eq!(plugin.ir_name(), name);
            let info = stock_plugin_info(id).unwrap();
            let mut values = default_values(info);
            values[ir_mode_index] = 1.0;
            plugin.set_parameters(&values);
            let mut left: Vec<f32> = (0..8192)
                .map(|index| (std::f32::consts::TAU * 440.0 * index as f32 / 48_000.0).sin() * 0.3)
                .collect();
            let mut right = left.clone();
            plugin.process(&mut left, &mut right);
            let (meter_l, meter_r) = plugin.output_meter();
            assert!(
                meter_l > 0.0001 && meter_r > 0.0001,
                "{id} IR meter {meter_l}/{meter_r}"
            );
            assert!(
                left.iter()
                    .chain(right.iter())
                    .all(|value| value.is_finite())
            );
        }
        let _ = std::fs::remove_file(&path);
    }
}
