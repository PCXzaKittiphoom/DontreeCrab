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
pub const MIXER_BUSES: usize = 8;

/// Default names for the Insert buses.
pub const MIXER_DEFAULT_BUS_NAMES: [&str; MIXER_BUSES] = [
    "Bus 1", "Bus 2", "Bus 3", "Bus 4", "Bus 5", "Bus 6", "Bus 7", "Bus 8",
];

/// Number of effect sends shown on the Insert page.
pub const MIXER_SENDS: usize = 4;

/// Number of log-spaced bands in the EQ spectrum display.
pub const MIXER_SPECTRUM_BANDS: usize = 62;

/// Default names for the effect sends.
pub const MIXER_DEFAULT_SEND_NAMES: [&str; MIXER_SENDS] = ["Send A", "Send B", "Send C", "Send D"];

/// Display names of the mixer's instrument strips.
pub const MIXER_GROUP_NAMES: [&str; MIXER_GROUPS] = [
    "Piano", "E.Piano", "Chro", "Organ", "Accord", "Synth", "S.Bass", "Bass", "A.Guitar",
    "C.Guitar", "G.Jazz", "G.Over", "G.Dist", "Violin", "Strings", "Choir", "Trumpet", "Brass",
    "Sax", "Reed", "Pipe", "Ethnic", "Perc", "FX",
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
    pub strips: [f32; MIXER_STRIPS],
    /// Post-pan peak of each strip, split into left and right.
    pub strip_left: [f32; MIXER_STRIPS],
    pub strip_right: [f32; MIXER_STRIPS],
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
}

impl Default for MixerMeters {
    fn default() -> Self {
        Self {
            strips: [0.0; MIXER_STRIPS],
            strip_left: [0.0; MIXER_STRIPS],
            strip_right: [0.0; MIXER_STRIPS],
            buses: [0.0; MIXER_BUSES],
            bus_left: [0.0; MIXER_BUSES],
            bus_right: [0.0; MIXER_BUSES],
            sends: [0.0; MIXER_SENDS],
            spectrum: [0.0; MIXER_SPECTRUM_BANDS],
            master_left: 0.0,
            master_right: 0.0,
        }
    }
}

/// Shared peak meter between the audio callback and the mixer window.
///
/// The audio thread accumulates the maximum since the UI last read the
/// meters; the UI takes (and resets) them at its own refresh rate.
#[derive(Debug, Default)]
pub struct MixerMonitor {
    meters: std::sync::Mutex<MixerMeters>,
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
    ) {
        let Ok(mut meters) = self.meters.try_lock() else {
            return;
        };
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
    }

    /// Take the accumulated peaks and start a new measurement window.
    pub fn take(&self) -> MixerMeters {
        let mut meters = self
            .meters
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let snapshot = *meters;
        *meters = MixerMeters::default();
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
        }
    }
}
