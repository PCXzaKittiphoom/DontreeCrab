//! Instrument and drum groups used by the audio mixer window.
//!
//! These groups are deliberately independent from the MIDI Settings groups in
//! [`crate::audio::midi_out`]: the MIDI Settings groups describe what is sent
//! to external MIDI outputs, while these groups describe the SoundFont audio
//! mixer. A note can therefore be shaped by both the MIDI Settings velocity
//! controls and the mixer gain of its audio group.
//!
//! The grouping follows the mixer design: 24 instrument families and 13 drum
//! families. Every General MIDI program and percussion note maps to exactly
//! one audio group.

/// Number of instrument families in the audio mixer.
pub const MIXER_GROUPS: usize = 24;
/// Number of drum families in the audio mixer.
pub const MIXER_DRUM_GROUPS: usize = 13;
/// Total number of mixer strips (instruments followed by drums).
pub const MIXER_STRIPS: usize = MIXER_GROUPS + MIXER_DRUM_GROUPS;

/// Number of Insert bus groups.
pub const MIXER_BUSES: usize = 12;

/// Number of VSTi instrument channels shown on the VSTi mixer page.
pub const MIXER_VSTI: usize = 16;
/// First mixer strip used by the VSTi channels (after the utility strips).
pub const MIXER_VSTI_BASE: usize = MIXER_STRIPS + 4;

/// Number of GTMID guitar audio channels (1–3 layers).
pub const MIXER_GTMID_LAYERS: usize = 3;
/// First mixer strip used by the GTMID guitar layers. They follow the VSTi
/// strips so the historical strip indices stay stable for saved settings.
pub const MIXER_GTMID_BASE: usize = MIXER_VSTI_BASE + MIXER_VSTI;

/// One automated mixer parameter over the song timeline.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AutomationCurve {
    /// `(time_us, value)` sorted by time.
    pub points: Vec<(u64, f32)>,
}

impl AutomationCurve {
    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }

    /// Value at `time_us`, linearly interpolated between points.
    pub fn value_at(&self, time_us: u64) -> Option<f32> {
        let first = self.points.first()?;
        let last = self.points.last()?;
        if time_us <= first.0 {
            return Some(first.1);
        }
        if time_us >= last.0 {
            return Some(last.1);
        }
        let index = self.points.partition_point(|(time, _)| *time <= time_us);
        let (left_time, left_value) = self.points[index - 1];
        let (right_time, right_value) = self.points[index];
        let span = right_time.saturating_sub(left_time).max(1) as f32;
        let t = (time_us.saturating_sub(left_time) as f32 / span).clamp(0.0, 1.0);
        Some(left_value + (right_value - left_value) * t)
    }

    /// Records a point, replacing a point within 5 ms so a slow drag does not
    /// create thousands of nearly identical entries.
    pub fn record(&mut self, time_us: u64, value: f32) {
        let value = value.clamp(-100.0, 200.0);
        let index = self.points.partition_point(|(time, _)| *time < time_us);
        if index > 0 && time_us.saturating_sub(self.points[index - 1].0) < 5_000 {
            self.points[index - 1].1 = value;
            return;
        }
        if index < self.points.len() && self.points[index].0 == time_us {
            self.points[index].1 = value;
            return;
        }
        self.points.insert(index, (time_us, value));
    }

    pub fn clear(&mut self) {
        self.points.clear();
    }
}

/// Volume, pan and master automation for one song.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct MixerAutomation {
    pub strip_volume: Vec<AutomationCurve>,
    pub strip_pan: Vec<AutomationCurve>,
    pub bus_volume: Vec<AutomationCurve>,
    pub bus_pan: Vec<AutomationCurve>,
    pub master: AutomationCurve,
}

impl Default for MixerAutomation {
    fn default() -> Self {
        Self {
            strip_volume: vec![AutomationCurve::default(); MIXER_CHANNELS],
            strip_pan: vec![AutomationCurve::default(); MIXER_CHANNELS],
            bus_volume: vec![AutomationCurve::default(); MIXER_BUSES],
            bus_pan: vec![AutomationCurve::default(); MIXER_BUSES],
            master: AutomationCurve::default(),
        }
    }
}

impl MixerAutomation {
    pub fn is_empty(&self) -> bool {
        self.master.is_empty()
            && self
                .strip_volume
                .iter()
                .chain(&self.strip_pan)
                .chain(&self.bus_volume)
                .chain(&self.bus_pan)
                .all(AutomationCurve::is_empty)
    }

    pub fn clear(&mut self) {
        for curve in self
            .strip_volume
            .iter_mut()
            .chain(&mut self.strip_pan)
            .chain(&mut self.bus_volume)
            .chain(&mut self.bus_pan)
        {
            curve.clear();
        }
        self.master.clear();
    }

    /// Keeps the vectors at the mixer's current size after a schema change.
    pub fn sanitise(&mut self) {
        self.strip_volume
            .resize_with(MIXER_CHANNELS, AutomationCurve::default);
        self.strip_pan
            .resize_with(MIXER_CHANNELS, AutomationCurve::default);
        self.bus_volume
            .resize_with(MIXER_BUSES, AutomationCurve::default);
        self.bus_pan
            .resize_with(MIXER_BUSES, AutomationCurve::default);
        for curve in self
            .strip_volume
            .iter_mut()
            .chain(&mut self.strip_pan)
            .chain(&mut self.bus_volume)
            .chain(&mut self.bus_pan)
            .chain(std::iter::once(&mut self.master))
        {
            curve.points.retain(|(_, value)| value.is_finite());
            curve.points.sort_by_key(|(time, _)| *time);
            curve.points.dedup_by_key(|(time, _)| *time);
        }
    }
}

/// Clamps bus routes to `0..=MIXER_BUSES` and breaks routing cycles.
///
/// A route of `0` goes to the master. A cycle would have no input, so the
/// offending bus falls back to the master instead.
pub fn sanitize_bus_routes(routes: &mut [u8; MIXER_BUSES]) {
    for route in routes.iter_mut() {
        if *route as usize > MIXER_BUSES {
            *route = 0;
        }
    }
    for start in 0..MIXER_BUSES {
        let mut current = start;
        for _ in 0..=MIXER_BUSES {
            let route = routes[current] as usize;
            if route == 0 {
                break;
            }
            let next = route - 1;
            if next == start {
                routes[start] = 0;
                break;
            }
            current = next;
        }
    }
}

/// Default names for the Insert buses.
pub const MIXER_DEFAULT_BUS_NAMES: [&str; MIXER_BUSES] = [
    "Bus 1", "Bus 2", "Bus 3", "Bus 4", "Bus 5", "Bus 6", "Bus 7", "Bus 8", "Bus 9", "Bus 10",
    "Bus 11", "Bus 12",
];

/// Number of effect sends shown on the Insert page.
pub const MIXER_SENDS: usize = 4;

/// Channel strip that receives the metronome click notes. It sits right
/// after the song strips.
pub const MIXER_METRONOME: usize = MIXER_STRIPS;

/// Channel strip that receives the MKG full-mix Ogg audio. It sits right
/// after the metronome strip and is treated like an instrument by Solo.
pub const MIXER_MKG: usize = MIXER_STRIPS + 1;

/// Channel strip that receives decoded MP3 audio.
pub const MIXER_MP3: usize = MIXER_STRIPS + 2;

/// Channel strip that receives one-shot sound effects.
pub const MIXER_SFX: usize = MIXER_STRIPS + 3;

/// Channel strip that receives decoded MP4 audio.
///
/// It is appended after the GTMID guitar layers so all historical channel
/// indices stay stable; the mixer and output-routing tables display it right
/// after the MP3 strip.
pub const MIXER_MP4: usize = MIXER_GTMID_BASE + MIXER_GTMID_LAYERS;

/// Every channel strip: the song strips, the utility strips, the 16 VSTi
/// instrument strips, the three GTMID guitar layers and the appended MP4
/// audio strip.
pub const MIXER_CHANNELS: usize = MIXER_MP4 + 1;

/// Default names for the 16 VSTi strips.
pub const MIXER_DEFAULT_VSTI_NAMES: [&str; MIXER_VSTI] = [
    "VSTi 01", "VSTi 02", "VSTi 03", "VSTi 04", "VSTi 05", "VSTi 06", "VSTi 07", "VSTi 08",
    "VSTi 09", "VSTi 10", "VSTi 11", "VSTi 12", "VSTi 13", "VSTi 14", "VSTi 15", "VSTi 16",
];

/// Display name of the metronome strip.
pub const MIXER_METRONOME_NAME: &str = "Metronome";

/// Display name of the MP3 strip.
pub const MIXER_MP3_NAME: &str = "MP3";

/// Display name of the MP4 audio strip.
pub const MIXER_MP4_NAME: &str = "MP4";

/// Display name of the MKG audio strip.
pub const MIXER_MKG_NAME: &str = "MKG";

/// Display name of the one-shot sound-effect strip.
pub const MIXER_SFX_NAME: &str = "SFX";

/// Display names of the three GTMID guitar audio strips.
pub const MIXER_GTMID_NAMES: [&str; MIXER_GTMID_LAYERS] = ["GTMID 1", "GTMID 2", "GTMID 3"];

/// Number of VST2 insert slots in each plug-in chain.
pub const MIXER_PLUGIN_SLOTS: usize = 8;

/// Largest number of plug-in parameters saved to the settings file.
pub const MIXER_VST_MAX_PARAMETERS: usize = 4096;

/// Number of strips that carry insert effects: all channel strips, the eight
/// Insert buses, the four send returns and the master strip.
pub const MIXER_FX_TARGETS: usize = MIXER_CHANNELS + MIXER_BUSES + MIXER_SENDS + 1;

/// Number of log-spaced bands in the EQ spectrum display.
pub const MIXER_SPECTRUM_BANDS: usize = 62;

/// Default names for the effect sends.
pub const MIXER_DEFAULT_SEND_NAMES: [&str; MIXER_SENDS] = ["Send A", "Send B", "Send C", "Send D"];

/// Number of per-strip icon slots in the mixer: every channel strip, every
/// Insert bus, the four send returns and the master strip.
pub const MIXER_ICON_SLOTS: usize = MIXER_CHANNELS + MIXER_BUSES + MIXER_SENDS + 1;

/// Display names of the mixer's instrument strips.
pub const MIXER_GROUP_NAMES: [&str; MIXER_GROUPS] = [
    "Piano", "E.Piano", "Chro", "Organ", "Accord", "Synth", "S.Bass", "Bass", "A.Guitar",
    "C.Guitar", "G.Jazz", "G.Over", "G.Dist", "Violin", "Strings", "Choir", "Trumpet", "Brass",
    "Sax", "Reed", "Pipe", "Ethnic", "Perc", "MIDI FX",
];

/// Display names of the mixer's drum strips.
pub const MIXER_DRUM_NAMES: [&str; MIXER_DRUM_GROUPS] = [
    "Kick", "Snare", "Hi-hat", "H.Tom", "M.Tom", "F.Tom", "Cow", "Cymbal", "Conga.B", "Hand.P",
    "Misc.P", "Ching", "Chap",
];

/// Image number (`assets/instruments/<n>.png`) for each instrument strip.
pub const MIXER_GROUP_IMAGES: [u8; MIXER_GROUPS] = [
    1, 17, 2, 3, 21, 16, 15, 9, 4, 5, 6, 7, 8, 10, 22, 23, 24, 12, 13, 25, 14, 18, 19, 20,
];

/// Image number (`assets/drums/<n>.png`) for each drum strip.
pub const MIXER_DRUM_IMAGES: [u8; MIXER_DRUM_GROUPS] = [1, 2, 4, 3, 3, 10, 5, 6, 7, 11, 8, 12, 13];

/// Which strip a General MIDI program belongs to (0-based program).
pub fn mixer_group(program: u8) -> usize {
    match program {
        0..=3 | 6..=7 => 0,    // Piano (1-4, 7-8)
        4..=5 => 1,            // Electric Piano (5-6)
        8..=15 => 2,           // Chromatic percussion (9-16)
        16..=20 => 3,          // Organ (17-21)
        21..=23 => 4,          // Accordion (22-24)
        24 | 25 => 8,          // Acoustic guitar (25-26)
        26 => 10,              // Jazz guitar (27)
        27 | 28 => 9,          // Clean guitar (28-29)
        29 => 11,              // Overdriven guitar (30)
        30 | 31 => 12,         // Distortion guitar (31-32)
        32..=37 => 7,          // Bass (33-38)
        38 | 39 => 6,          // Synth bass (39-40)
        40..=43 => 13,         // Violin family (41-44)
        44..=49 | 55 => 14,    // Strings (45-50, 56)
        50 | 51 => 5,          // Synth strings (51-52)
        52 | 53 => 15,         // Choir (53-54)
        54 => 5,               // Synth voice (55)
        56 | 57 => 16,         // Trumpet / trombone (57-58)
        58 => 17,              // Tuba (59)
        59 => 16,              // Muted trumpet (60)
        60 | 61 => 17,         // French horn / brass section (61-62)
        62 | 63 => 5,          // Synth brass (63-64)
        64..=67 => 18,         // Sax (65-68)
        68..=71 => 19,         // Reed (69-72)
        72..=79 => 20,         // Pipe (73-80)
        80..=103 => 5,         // Synth lead / pad / effects (81-104)
        104..=111 => 21,       // Ethnic (105-112)
        112..=117 | 119 => 22, // Percussive (113-118, 120)
        118 => 5,              // Synth drum (119)
        120..=127 => 23,       // Sound effects (121-128)
        _ => 0,
    }
}

/// Which drum strip a General MIDI percussion note belongs to. Notes outside
/// the listed ranges fall back to Misc Percussion so every drum sound still
/// has a working mixer strip.
pub fn mixer_drum_group(note: u8) -> usize {
    match note {
        35 | 36 => 0,                                               // Kick
        31 | 34 | 37 | 38 | 40 => 1,                                // Snare
        42 | 44 | 46 => 2,                                          // Hi-hat
        48 | 50 => 3,                                               // High tom
        45 | 47 => 4,                                               // Mid tom
        41 | 43 => 5,                                               // Floor tom
        56 => 6,                                                    // Cowbell
        49 | 51..=53 | 55 | 57 | 59 => 7,                           // Cymbals
        60..=64 => 8,                                               // Bongos / congas
        65 | 66 | 86 | 87 => 9,                                     // Hand percussion
        27..=30 | 32 | 33 | 39 | 54 | 58 | 67..=79 | 84 | 85 => 10, // Misc
        80 | 81 | 126 | 127 => 11,                                  // Ching
        82 | 83 => 12,                                              // Shaker / jingle
        _ => 10,
    }
}

/// The latest peak levels of the audio mixer, read by the mixer window.
#[derive(Clone, Copy, Debug)]
pub struct MixerMeters {
    pub strips: [f32; MIXER_CHANNELS],
    /// Post-pan peak of each strip, split into left and right.
    pub strip_left: [f32; MIXER_CHANNELS],
    pub strip_right: [f32; MIXER_CHANNELS],
    /// Post-bus-gain peak for each Insert bus.
    pub buses: [f32; MIXER_BUSES],
    pub bus_left: [f32; MIXER_BUSES],
    pub bus_right: [f32; MIXER_BUSES],
    /// Post-fader peak of each effect send return.
    pub sends: [f32; MIXER_SENDS],
    /// Log-spaced spectrum of the strip selected in the effect panel.
    pub spectrum: [f32; MIXER_SPECTRUM_BANDS],
    pub master_left: f32,
    pub master_right: f32,
    /// 4x oversampled true peak of the master, per channel.
    pub true_peak_left: f32,
    pub true_peak_right: f32,
    /// Short-term (3 s) loudness in LUFS.
    pub lufs_short: f32,
    /// Gated integrated loudness in LUFS.
    pub lufs_integrated: f32,
}

impl Default for MixerMeters {
    fn default() -> Self {
        Self {
            strips: [0.0; MIXER_CHANNELS],
            strip_left: [0.0; MIXER_CHANNELS],
            strip_right: [0.0; MIXER_CHANNELS],
            buses: [0.0; MIXER_BUSES],
            bus_left: [0.0; MIXER_BUSES],
            bus_right: [0.0; MIXER_BUSES],
            sends: [0.0; MIXER_SENDS],
            spectrum: [0.0; MIXER_SPECTRUM_BANDS],
            master_left: 0.0,
            master_right: 0.0,
            true_peak_left: 0.0,
            true_peak_right: 0.0,
            lufs_short: -70.0,
            lufs_integrated: -70.0,
        }
    }
}

/// Shared peak meter between the audio callback and the mixer window.
///
/// The audio thread accumulates the maximum since the UI last read the
/// meters; the UI takes (and resets) them at its own refresh rate. Loudness
/// and spectrum are latest-value fields, so they are kept across reads: a UI
/// frame that outruns the audio block must not show a silent snapshot.
#[derive(Debug)]
pub struct MixerMonitor {
    state: std::sync::Mutex<MonitorState>,
}

#[derive(Debug)]
struct MonitorState {
    meters: MixerMeters,
    /// When the audio thread last contributed a block.
    updated: std::time::Instant,
}

impl Default for MixerMonitor {
    fn default() -> Self {
        Self {
            state: std::sync::Mutex::new(MonitorState {
                meters: MixerMeters::default(),
                updated: std::time::Instant::now(),
            }),
        }
    }
}

impl MixerMonitor {
    pub fn new() -> Self {
        Self::default()
    }

    /// Accumulate peaks from one rendered block. Uses `try_lock` so audio
    /// production never waits for the UI.
    #[allow(clippy::too_many_arguments)]
    pub fn accumulate(
        &self,
        strips: &[f32],
        strip_left: &[f32],
        strip_right: &[f32],
        buses: &[f32],
        bus_left: &[f32],
        bus_right: &[f32],
        sends: &[f32],
        spectrum: &[f32],
        master_left: f32,
        master_right: f32,
        lufs_short: f32,
        lufs_integrated: f32,
    ) {
        let Ok(mut state) = self.state.try_lock() else {
            return;
        };
        let meters = &mut state.meters;
        for (index, slot) in meters.strips.iter_mut().enumerate() {
            *slot = slot.max(strips.get(index).copied().unwrap_or(0.0));
        }
        for (index, slot) in meters.strip_left.iter_mut().enumerate() {
            *slot = slot.max(strip_left.get(index).copied().unwrap_or(0.0));
        }
        for (index, slot) in meters.strip_right.iter_mut().enumerate() {
            *slot = slot.max(strip_right.get(index).copied().unwrap_or(0.0));
        }
        for (index, slot) in meters.buses.iter_mut().enumerate() {
            *slot = slot.max(buses.get(index).copied().unwrap_or(0.0));
        }
        for (index, slot) in meters.bus_left.iter_mut().enumerate() {
            *slot = slot.max(bus_left.get(index).copied().unwrap_or(0.0));
        }
        for (index, slot) in meters.bus_right.iter_mut().enumerate() {
            *slot = slot.max(bus_right.get(index).copied().unwrap_or(0.0));
        }
        for (index, slot) in meters.sends.iter_mut().enumerate() {
            *slot = slot.max(sends.get(index).copied().unwrap_or(0.0));
        }
        for (index, slot) in meters.spectrum.iter_mut().enumerate() {
            *slot = spectrum.get(index).copied().unwrap_or(0.0);
        }
        meters.master_left = meters.master_left.max(master_left);
        meters.master_right = meters.master_right.max(master_right);
        meters.lufs_short = lufs_short;
        meters.lufs_integrated = lufs_integrated;
        state.updated = std::time::Instant::now();
    }

    /// Accumulate the 4x oversampled master true peak.
    pub fn accumulate_true_peak(&self, left: f32, right: f32) {
        let Ok(mut state) = self.state.try_lock() else {
            return;
        };
        state.meters.true_peak_left = state.meters.true_peak_left.max(left);
        state.meters.true_peak_right = state.meters.true_peak_right.max(right);
        state.updated = std::time::Instant::now();
    }

    /// Take the accumulated peaks and start a new measurement window.
    pub fn take(&self) -> MixerMeters {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut snapshot = state.meters;
        // The stream may have stopped; then the read-out really is silent. A
        // generous window keeps a briefly descheduled reader (a loaded machine)
        // from blanking live meters.
        let fresh = state.updated.elapsed() < std::time::Duration::from_millis(1_000);
        if !fresh {
            snapshot.lufs_short = -70.0;
            snapshot.lufs_integrated = -70.0;
            snapshot.spectrum = [0.0; MIXER_SPECTRUM_BANDS];
        }
        // Peak meters restart every read, but loudness and the spectrum keep
        // their latest value so fast UI frames cannot blink them to silence.
        state.meters = MixerMeters::default();
        state.meters.lufs_short = snapshot.lufs_short;
        state.meters.lufs_integrated = snapshot.lufs_integrated;
        state.meters.spectrum = snapshot.spectrum;
        snapshot
    }
}

/// Convert a mixer strip index into a flat channel index for gain arrays.
pub fn strip_index(instrument: bool, group: usize) -> usize {
    if instrument {
        group.min(MIXER_GROUPS - 1)
    } else {
        MIXER_GROUPS + group.min(MIXER_DRUM_GROUPS - 1)
    }
}

/// 4x oversampled true-peak of a stereo block, per channel.
///
/// A normal sample peak misses peaks that fall between two samples. The
/// measurement is intended for the master meter, not for resampling audio.
pub fn true_peak_stereo(left: &[f32], right: &[f32]) -> (f32, f32) {
    true_peak_stereo_scaled(left, right, 1.0, 1.0)
}

/// True peak after a per-channel gain, used to read the master bus before
/// the fader (the signal a master strip meter plug-in sees).
pub fn true_peak_stereo_scaled(
    left: &[f32],
    right: &[f32],
    gain_left: f32,
    gain_right: f32,
) -> (f32, f32) {
    (
        true_peak_channel(left, gain_left),
        true_peak_channel(right, gain_right),
    )
}

const TRUE_PEAK_TAPS: usize = 12;
const TRUE_PEAK_HALF: isize = 5;
const TRUE_PEAK_PHASES: usize = 4;

/// Polyphase 4x windowed-sinc interpolation coefficients.
fn true_peak_coeffs() -> &'static [[f32; TRUE_PEAK_TAPS]; TRUE_PEAK_PHASES] {
    static COEFFS: std::sync::OnceLock<[[f32; TRUE_PEAK_TAPS]; TRUE_PEAK_PHASES]> =
        std::sync::OnceLock::new();
    COEFFS.get_or_init(|| {
        let mut table = [[0.0f32; TRUE_PEAK_TAPS]; TRUE_PEAK_PHASES];
        for (phase, row) in table.iter_mut().enumerate() {
            if phase == 0 {
                continue;
            }
            let fraction = phase as f32 / TRUE_PEAK_PHASES as f32;
            let mut sum = 0.0f32;
            for (tap, value) in row.iter_mut().enumerate() {
                let k = tap as f32 - TRUE_PEAK_HALF as f32;
                let t = k - fraction;
                let sinc = if t.abs() < 1e-6 {
                    1.0
                } else {
                    (std::f32::consts::PI * t).sin() / (std::f32::consts::PI * t)
                };
                let window = 0.42
                    + 0.5 * (std::f32::consts::PI * t / 6.0).cos()
                    + 0.08 * (2.0 * std::f32::consts::PI * t / 6.0).cos();
                *value = sinc * window.max(0.0);
                sum += *value;
            }
            if sum.abs() > 1e-9 {
                for value in row.iter_mut() {
                    *value /= sum;
                }
            }
        }
        table
    })
}

fn true_peak_channel(samples: &[f32], gain: f32) -> f32 {
    let Some(&first) = samples.first() else {
        return 0.0;
    };
    let first = first * gain;
    let mut peak = first.abs();
    let n = samples.len();
    for sample in &samples[1..] {
        peak = peak.max((sample * gain).abs());
    }
    if n < 2 {
        return peak;
    }
    let coeffs = true_peak_coeffs();
    for index in 0..n - 1 {
        for phase in 1..TRUE_PEAK_PHASES {
            let row = &coeffs[phase];
            let mut value = 0.0f32;
            for (tap, coefficient) in row.iter().enumerate() {
                let offset = index as isize + tap as isize - TRUE_PEAK_HALF;
                let sample = samples[offset.clamp(0, n as isize - 1) as usize] * gain;
                value += *coefficient * sample;
            }
            peak = peak.max(value.abs());
        }
    }
    peak
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_program_maps_to_a_group() {
        for program in 0..=127u8 {
            let group = mixer_group(program);
            assert!(group < MIXER_GROUPS, "program {program}");
        }
    }

    #[test]
    fn documented_programs_land_in_the_designed_group() {
        assert_eq!(mixer_group(0), 0); // Acoustic Grand Piano
        assert_eq!(mixer_group(4), 1); // Electric Piano 1
        assert_eq!(mixer_group(8), 2); // Celesta
        assert_eq!(mixer_group(21), 4); // Accordion
        assert_eq!(mixer_group(50), 5); // Synth Strings 1
        assert_eq!(mixer_group(38), 6); // Synth Bass 1
        assert_eq!(mixer_group(32), 7); // Acoustic Bass
        assert_eq!(mixer_group(24), 8); // Nylon guitar
        assert_eq!(mixer_group(27), 9); // Clean guitar
        assert_eq!(mixer_group(26), 10); // Jazz guitar
        assert_eq!(mixer_group(29), 11); // Overdriven guitar
        assert_eq!(mixer_group(30), 12); // Distortion guitar
        assert_eq!(mixer_group(40), 13); // Violin
        assert_eq!(mixer_group(55), 14); // Orchestra Hit
        assert_eq!(mixer_group(52), 15); // Choir Aahs
        assert_eq!(mixer_group(56), 16); // Trumpet
        assert_eq!(mixer_group(61), 17); // Brass Section
        assert_eq!(mixer_group(64), 18); // Soprano Sax
        assert_eq!(mixer_group(68), 19); // Oboe
        assert_eq!(mixer_group(72), 20); // Piccolo
        assert_eq!(mixer_group(104), 21); // Sitar
        assert_eq!(mixer_group(119), 22); // Reverse Cymbal
        assert_eq!(mixer_group(118), 5); // Synth Drum
        assert_eq!(mixer_group(127), 23); // Gunshot
    }

    #[test]
    fn drum_notes_map_to_thirteen_groups() {
        assert_eq!(mixer_drum_group(35), 0);
        assert_eq!(mixer_drum_group(38), 1);
        assert_eq!(mixer_drum_group(42), 2);
        assert_eq!(mixer_drum_group(48), 3);
        assert_eq!(mixer_drum_group(45), 4);
        assert_eq!(mixer_drum_group(41), 5);
        assert_eq!(mixer_drum_group(56), 6);
        assert_eq!(mixer_drum_group(51), 7);
        assert_eq!(mixer_drum_group(60), 8);
        assert_eq!(mixer_drum_group(86), 9);
        assert_eq!(mixer_drum_group(54), 10);
        assert_eq!(mixer_drum_group(126), 11);
        assert_eq!(mixer_drum_group(82), 12);
        assert_eq!(mixer_drum_group(100), 10); // fallback
    }

    #[test]
    fn strip_indices_are_unique_and_in_range() {
        assert_eq!(strip_index(true, 0), 0);
        assert_eq!(strip_index(true, MIXER_GROUPS - 1), MIXER_GROUPS - 1);
        assert_eq!(strip_index(false, 0), MIXER_GROUPS);
        assert_eq!(strip_index(false, MIXER_DRUM_GROUPS - 1), MIXER_STRIPS - 1);
        for plan in 0..=127u8 {
            assert!(strip_index(true, mixer_group(plan)) < MIXER_STRIPS);
        }
        for note in 0..=127u8 {
            assert!(strip_index(false, mixer_drum_group(note)) < MIXER_STRIPS);
        }
    }
}

/// One parametric EQ band of a mixer strip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MixerEqBand {
    pub freq: f32,
    pub gain_db: f32,
    pub q: f32,
}

impl Default for MixerEqBand {
    fn default() -> Self {
        Self {
            freq: 1000.0,
            gain_db: 0.0,
            q: 0.71,
        }
    }
}

/// Delay and reverb settings for one effect send return.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MixerSendFx {
    pub delay_on: bool,
    /// Delay time in milliseconds (1-1000).
    pub delay_time_ms: f32,
    /// Feedback amount 0-100.
    pub delay_feedback: f32,
    /// Feedback damping 0-100.
    pub delay_damp: f32,
    /// Dry/wet mix 0-100.
    pub delay_mix: f32,
    pub reverb_on: bool,
    /// Pre-delay in milliseconds (0-200).
    pub reverb_pre_delay_ms: f32,
    /// Reverb decay time in seconds (0.2-10).
    pub reverb_time_s: f32,
    /// Room size 0-100.
    pub reverb_room: f32,
    /// Dry/wet mix 0-100.
    pub reverb_mix: f32,
}

impl Default for MixerSendFx {
    fn default() -> Self {
        Self {
            delay_on: false,
            delay_time_ms: 250.0,
            delay_feedback: 35.0,
            delay_damp: 30.0,
            delay_mix: 35.0,
            reverb_on: false,
            reverb_pre_delay_ms: 20.0,
            reverb_time_s: 1.8,
            reverb_room: 50.0,
            reverb_mix: 30.0,
        }
    }
}

impl MixerSendFx {
    /// Converts the mixer-facing settings into the synthesizer's format.
    pub fn to_audio(self) -> rustysynth::SendFxSettings {
        rustysynth::SendFxSettings {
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
}

/// Insert effects (EQ + compressor) for one mixer strip or bus.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MixerFx {
    pub eq_on: bool,
    /// Low shelf, low-mid peak, high-mid peak, high shelf.
    pub bands: [MixerEqBand; 4],
    pub low_cut: bool,
    pub low_cut_freq: f32,
    pub high_cut: bool,
    pub high_cut_freq: f32,
    pub comp_on: bool,
    pub threshold_db: f32,
    pub attack_ms: f32,
    pub ratio: f32,
    pub release_ms: f32,
    /// Source strip for the compressor detector (`u8::MAX` = own signal).
    pub sidechain_source: u8,
    /// Blend between the strip's own signal (0) and the sidechain (1).
    pub sidechain_mix: f32,
}

impl MixerFx {
    /// Converts the mixer-facing settings into the synthesizer's format.
    pub fn to_audio(self) -> rustysynth::StripFxSettings {
        rustysynth::StripFxSettings {
            eq_on: self.eq_on,
            bands: [
                rustysynth::EqBand {
                    freq: self.bands[0].freq,
                    gain_db: self.bands[0].gain_db,
                    q: self.bands[0].q,
                },
                rustysynth::EqBand {
                    freq: self.bands[1].freq,
                    gain_db: self.bands[1].gain_db,
                    q: self.bands[1].q,
                },
                rustysynth::EqBand {
                    freq: self.bands[2].freq,
                    gain_db: self.bands[2].gain_db,
                    q: self.bands[2].q,
                },
                rustysynth::EqBand {
                    freq: self.bands[3].freq,
                    gain_db: self.bands[3].gain_db,
                    q: self.bands[3].q,
                },
            ],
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
}

impl Default for MixerFx {
    fn default() -> Self {
        Self {
            eq_on: false,
            bands: [
                MixerEqBand {
                    freq: 120.0,
                    gain_db: 0.0,
                    q: 0.71,
                },
                MixerEqBand {
                    freq: 500.0,
                    gain_db: 0.0,
                    q: 1.0,
                },
                MixerEqBand {
                    freq: 2500.0,
                    gain_db: 0.0,
                    q: 1.0,
                },
                MixerEqBand {
                    freq: 8000.0,
                    gain_db: 0.0,
                    q: 0.71,
                },
            ],
            low_cut: false,
            low_cut_freq: 80.0,
            high_cut: false,
            high_cut_freq: 12000.0,
            comp_on: false,
            threshold_db: -20.0,
            attack_ms: 5.0,
            ratio: 4.0,
            release_ms: 200.0,
            sidechain_source: u8::MAX,
            sidechain_mix: 1.0,
        }
    }
}

#[cfg(test)]
#[test]
fn gtmid_layers_get_their_own_strips_after_the_vsti_channels() {
    assert_eq!(MIXER_GTMID_LAYERS, 3);
    assert_eq!(MIXER_GTMID_BASE, MIXER_VSTI_BASE + MIXER_VSTI);
    assert_eq!(MIXER_CHANNELS, MIXER_GTMID_BASE + MIXER_GTMID_LAYERS + 1);
    assert_eq!(MIXER_MP4, MIXER_GTMID_BASE + MIXER_GTMID_LAYERS);
    assert_eq!(MIXER_GTMID_NAMES.len(), MIXER_GTMID_LAYERS);
    // The three guitar strips must not overlap the VSTi range or each other.
    for slot in 0..MIXER_GTMID_LAYERS {
        let strip = MIXER_GTMID_BASE + slot;
        assert!(strip >= MIXER_VSTI_BASE + MIXER_VSTI);
        assert!(strip < MIXER_CHANNELS);
        assert_eq!(MIXER_GTMID_NAMES[slot], format!("GTMID {}", slot + 1));
    }
}

#[cfg(test)]
mod monitor_tests {
    use super::*;

    #[test]
    fn monitor_keeps_loudness_between_fast_reads() {
        let monitor = MixerMonitor::new();
        monitor.accumulate(
            &[],
            &[],
            &[],
            &[],
            &[],
            &[],
            &[],
            &[],
            0.0,
            0.0,
            -12.5,
            -14.0,
        );
        let first = monitor.take();
        assert!((first.lufs_short + 12.5).abs() < 1e-6);
        // The UI can read faster than the audio callback; the read-out must
        // not fall back to -70 between two blocks.
        let second = monitor.take();
        assert!((second.lufs_short + 12.5).abs() < 1e-6);
        assert!((second.lufs_integrated + 14.0).abs() < 1e-6);
    }

    #[test]
    fn monitor_reports_silence_after_the_stream_stops() {
        let monitor = MixerMonitor::new();
        monitor.accumulate(
            &[],
            &[],
            &[],
            &[],
            &[],
            &[],
            &[],
            &[],
            0.0,
            0.0,
            -12.5,
            -14.0,
        );
        std::thread::sleep(std::time::Duration::from_millis(1_200));
        let snapshot = monitor.take();
        assert_eq!(snapshot.lufs_short, -70.0);
        assert_eq!(snapshot.lufs_integrated, -70.0);
    }

    #[test]
    fn automation_curves_interpolate_and_sanitise() {
        let mut curve = AutomationCurve::default();
        assert_eq!(curve.value_at(0), None);
        curve.record(1_000_000, 0.0);
        curve.record(2_000_000, 10.0);
        curve.record(3_000_000, 20.0);
        assert!((curve.value_at(1_500_000).unwrap() - 5.0).abs() < 1e-4);
        assert!((curve.value_at(0).unwrap() - 0.0).abs() < 1e-4);
        assert!((curve.value_at(9_000_000).unwrap() - 20.0).abs() < 1e-4);

        curve.points.push((9_000_000, f32::NAN));
        let mut automation = MixerAutomation::default();
        automation.strip_volume[0] = curve;
        automation.sanitise();
        assert!(
            automation.strip_volume[0]
                .points
                .iter()
                .all(|(_, value)| value.is_finite())
        );
        assert!(
            automation.strip_volume[0]
                .points
                .windows(2)
                .all(|pair| pair[0].0 <= pair[1].0)
        );
    }

    #[test]
    fn monitor_reports_the_true_peak() {
        let monitor = MixerMonitor::new();
        monitor.accumulate_true_peak(0.5, 0.7);
        let meters = monitor.take();
        assert!((meters.true_peak_left - 0.5).abs() < 1e-6);
        assert!((meters.true_peak_right - 0.7).abs() < 1e-6);
        assert_eq!(monitor.take().true_peak_left, 0.0);
    }

    #[test]
    fn true_peak_catches_an_intersample_peak() {
        let samples: Vec<f32> = (0..1_024)
            .map(|index| (index as f32 * std::f32::consts::PI / 2.0 + 0.6).sin())
            .collect();
        let sample_peak = samples
            .iter()
            .fold(0.0f32, |peak, sample| peak.max(sample.abs()));
        let (true_peak, _) = true_peak_stereo(&samples, &samples);
        assert!(
            true_peak > 0.95,
            "4x oversampling missed the true peak ({true_peak})"
        );
        assert!(
            true_peak > sample_peak * 1.2,
            "the sample peak already contained the peak ({sample_peak} vs {true_peak})"
        );
    }

    #[test]
    fn monitor_peak_windows_still_restart_between_reads() {
        let monitor = MixerMonitor::new();
        let mut strips = [0.0; MIXER_STRIPS];
        strips[2] = 0.5;
        monitor.accumulate(
            &strips,
            &[],
            &[],
            &[],
            &[],
            &[],
            &[],
            &[],
            0.0,
            0.0,
            -12.0,
            -14.0,
        );
        assert!((monitor.take().strips[2] - 0.5).abs() < 1e-6);
        assert_eq!(monitor.take().strips[2], 0.0);
    }
}
