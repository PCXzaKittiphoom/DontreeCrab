//! Auto Mix analysis and plan builder.
//!
//! The mixer's Auto Mix window analyzes the active SoundFont on a worker
//! thread, maps the measured presets/drum keys onto the 37 instrument and
//! drum strips, and builds a deterministic plan for volume, strip EQ,
//! compressor and stock insert effects. Applying the plan is done by the GUI
//! so it can be captured by the mixer undo stack.

use karaoke_player::audio::{MIXER_GROUPS, MIXER_STRIPS, mixer_drum_group, mixer_group};
use rustysynth::SoundFontAnalysis;

/// Auto Mix character chosen before analyzing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AutoMixMode {
    #[default]
    Balanced,
    KaraokeVocal,
    AcousticWarm,
    LoudnessMaster,
}

impl AutoMixMode {
    pub const ALL: [AutoMixMode; 4] = [
        AutoMixMode::Balanced,
        AutoMixMode::KaraokeVocal,
        AutoMixMode::AcousticWarm,
        AutoMixMode::LoudnessMaster,
    ];

    /// Source string for the mode button (translated through `tr`).
    pub fn label(self) -> &'static str {
        match self {
            AutoMixMode::Balanced => "Balanced",
            AutoMixMode::KaraokeVocal => "Karaoke / Vocal",
            AutoMixMode::AcousticWarm => "Acoustic / Warm",
            AutoMixMode::LoudnessMaster => "Loudness / Master",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            AutoMixMode::Balanced => "Even balance across all instrument and drum strips.",
            AutoMixMode::KaraokeVocal => {
                "Lifts the melody and vocal groups, controls bass and drums."
            }
            AutoMixMode::AcousticWarm => "Softens harsh highs and adds a warm, roomy tone.",
            AutoMixMode::LoudnessMaster => "Denser mix with master compression and a loud limiter.",
        }
    }
}

/// Measured SoundFont characteristics aggregated onto one mixer strip.
#[derive(Clone, Copy, Debug, Default)]
pub struct StripAnalysis {
    pub present: bool,
    pub peak: f32,
    pub rms: f32,
    pub low: f32,
    pub mid: f32,
    pub high: f32,
}

fn merge_stats(
    target: &mut StripAnalysis,
    weight_acc: &mut f32,
    peak: f32,
    rms: f32,
    low: f32,
    mid: f32,
    high: f32,
) {
    let weight = rms.max(1e-4);
    if !target.present {
        target.present = true;
        target.peak = peak;
        target.rms = rms;
        target.low = low;
        target.mid = mid;
        target.high = high;
        *weight_acc = weight;
        return;
    }
    target.peak = target.peak.max(peak);
    target.rms = target.rms.max(rms);
    let total = *weight_acc + weight;
    if total > 0.0 {
        target.low = (target.low * *weight_acc + low * weight) / total;
        target.mid = (target.mid * *weight_acc + mid * weight) / total;
        target.high = (target.high * *weight_acc + high * weight) / total;
    }
    *weight_acc = total;
}

/// Maps the SoundFont analysis onto the 37 instrument and drum strips.
pub fn analyze_strips(analysis: &SoundFontAnalysis) -> [StripAnalysis; MIXER_STRIPS] {
    let mut strips = [StripAnalysis::default(); MIXER_STRIPS];
    let mut weights = [0.0_f32; MIXER_STRIPS];
    for preset in &analysis.presets {
        if preset.program < 0 || preset.program >= 128 || preset.bank >= 128 {
            continue;
        }
        if preset.peak <= 0.0 {
            continue;
        }
        let strip = mixer_group(preset.program as u8).min(MIXER_GROUPS - 1);
        merge_stats(
            &mut strips[strip],
            &mut weights[strip],
            preset.peak,
            preset.rms,
            preset.low,
            preset.mid,
            preset.high,
        );
    }
    for (key, drum) in analysis.drums.iter().enumerate().take(128) {
        if drum.peak <= 0.0 {
            continue;
        }
        let strip = MIXER_GROUPS + mixer_drum_group(key as u8);
        if let Some(slot) = strips.get_mut(strip) {
            merge_stats(
                slot,
                &mut weights[strip],
                drum.peak,
                drum.rms,
                drum.low,
                drum.mid,
                drum.high,
            );
        }
    }
    strips
}

/// Four-band strip/master EQ plan. Low and high use shelf Q values.
#[derive(Clone, Debug)]
pub struct EqPlan {
    pub on: bool,
    pub bands: [[f32; 3]; 4],
    pub low_cut: bool,
    pub low_cut_freq: f32,
    pub high_cut: bool,
    pub high_cut_freq: f32,
}

impl Default for EqPlan {
    fn default() -> Self {
        Self {
            on: false,
            bands: [
                [120.0, 0.0, 0.2],
                [500.0, 0.0, 1.0],
                [2500.0, 0.0, 1.0],
                [8000.0, 0.0, 0.2],
            ],
            low_cut: false,
            low_cut_freq: 65.0,
            high_cut: false,
            high_cut_freq: 14000.0,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct CompPlan {
    pub threshold: f32,
    pub attack: f32,
    pub ratio: f32,
    pub release: f32,
}

/// Per-strip plan. `master` plans leave `set_volume` false so the master
/// fader is not changed behind the user's back.
#[derive(Clone, Debug)]
pub struct StripPlan {
    pub active: bool,
    pub set_volume: bool,
    pub volume: f32,
    pub eq: EqPlan,
    pub comp: Option<CompPlan>,
}

impl Default for StripPlan {
    fn default() -> Self {
        Self {
            active: false,
            set_volume: false,
            volume: 100.0,
            eq: EqPlan::default(),
            comp: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InsertTarget {
    Strip(usize),
    Master,
}

#[derive(Clone, Debug)]
pub struct InsertPlan {
    pub target: InsertTarget,
    pub stock_id: &'static str,
    pub preset: &'static str,
}

#[derive(Clone, Debug)]
pub struct AutoMixPlan {
    pub mode: AutoMixMode,
    pub strips: [StripPlan; MIXER_STRIPS],
    pub master: StripPlan,
    pub inserts: Vec<InsertPlan>,
    pub active_strips: usize,
}

fn is_melodic(strip: usize) -> bool {
    matches!(
        strip,
        0 | 1 | 2 | 3 | 5 | 13 | 14 | 15 | 16 | 17 | 18 | 19 | 20
    )
}

fn mode_bias(mode: AutoMixMode, strip: usize) -> f32 {
    let drum = strip >= MIXER_GROUPS;
    let bass = strip == 6 || strip == 7;
    match mode {
        AutoMixMode::Balanced => {
            if drum {
                0.5
            } else if bass {
                0.8
            } else {
                0.0
            }
        }
        AutoMixMode::KaraokeVocal => {
            if bass {
                -2.0
            } else if drum {
                -1.0
            } else if is_melodic(strip) {
                1.5
            } else {
                0.0
            }
        }
        AutoMixMode::AcousticWarm => {
            if drum {
                -1.0
            } else if bass {
                0.5
            } else if is_melodic(strip) || matches!(strip, 8 | 9 | 10) {
                1.0
            } else {
                0.0
            }
        }
        AutoMixMode::LoudnessMaster => 0.0,
    }
}

fn strip_comp(mode: AutoMixMode, strip: usize) -> Option<CompPlan> {
    let drum = strip >= MIXER_GROUPS;
    let bass = strip == 6 || strip == 7;
    let melodic = is_melodic(strip);
    match mode {
        AutoMixMode::Balanced => drum.then_some(CompPlan {
            threshold: -18.0,
            attack: 5.0,
            ratio: 3.0,
            release: 120.0,
        }),
        AutoMixMode::KaraokeVocal => {
            if drum {
                Some(CompPlan {
                    threshold: -18.0,
                    attack: 5.0,
                    ratio: 3.0,
                    release: 120.0,
                })
            } else if melodic {
                Some(CompPlan {
                    threshold: -20.0,
                    attack: 8.0,
                    ratio: 3.0,
                    release: 140.0,
                })
            } else if bass {
                Some(CompPlan {
                    threshold: -16.0,
                    attack: 15.0,
                    ratio: 2.5,
                    release: 160.0,
                })
            } else {
                None
            }
        }
        AutoMixMode::AcousticWarm => {
            if drum {
                Some(CompPlan {
                    threshold: -16.0,
                    attack: 10.0,
                    ratio: 2.5,
                    release: 160.0,
                })
            } else if melodic || matches!(strip, 8 | 9 | 10) {
                Some(CompPlan {
                    threshold: -18.0,
                    attack: 20.0,
                    ratio: 2.2,
                    release: 220.0,
                })
            } else {
                None
            }
        }
        AutoMixMode::LoudnessMaster => {
            if drum {
                Some(CompPlan {
                    threshold: -18.0,
                    attack: 5.0,
                    ratio: 3.5,
                    release: 120.0,
                })
            } else if melodic {
                Some(CompPlan {
                    threshold: -18.0,
                    attack: 15.0,
                    ratio: 2.5,
                    release: 180.0,
                })
            } else {
                None
            }
        }
    }
}

fn master_plan(mode: AutoMixMode) -> StripPlan {
    let mut eq = EqPlan::default();
    let comp = match mode {
        AutoMixMode::Balanced => {
            eq.bands[2][1] = 0.5;
            eq.bands[3][1] = -0.5;
            CompPlan {
                threshold: -15.0,
                attack: 20.0,
                ratio: 2.0,
                release: 250.0,
            }
        }
        AutoMixMode::KaraokeVocal => {
            eq.bands[2][1] = 1.0;
            eq.bands[3][1] = -0.5;
            CompPlan {
                threshold: -16.0,
                attack: 15.0,
                ratio: 2.2,
                release: 220.0,
            }
        }
        AutoMixMode::AcousticWarm => {
            eq.bands[1][1] = 0.8;
            eq.bands[2][1] = -0.5;
            eq.bands[3][1] = -1.5;
            eq.high_cut = true;
            eq.high_cut_freq = 11000.0;
            CompPlan {
                threshold: -14.0,
                attack: 25.0,
                ratio: 2.0,
                release: 260.0,
            }
        }
        AutoMixMode::LoudnessMaster => {
            eq.bands[0][1] = 0.8;
            eq.bands[2][1] = 1.0;
            CompPlan {
                threshold: -20.0,
                attack: 10.0,
                ratio: 3.0,
                release: 150.0,
            }
        }
    };
    eq.on = true;
    StripPlan {
        active: true,
        set_volume: false,
        volume: 100.0,
        eq,
        comp: Some(comp),
    }
}

fn add_insert(
    inserts: &mut Vec<InsertPlan>,
    stats: &[StripAnalysis; MIXER_STRIPS],
    target: InsertTarget,
    stock_id: &'static str,
    preset: &'static str,
) {
    let present = match target {
        InsertTarget::Master => true,
        InsertTarget::Strip(strip) => stats.get(strip).is_some_and(|entry| entry.present),
    };
    if present {
        inserts.push(InsertPlan {
            target,
            stock_id,
            preset,
        });
    }
}

fn plan_inserts(mode: AutoMixMode, stats: &[StripAnalysis; MIXER_STRIPS]) -> Vec<InsertPlan> {
    let mut inserts = Vec::new();
    let mut reverb = |strip: usize, preset: &'static str| {
        add_insert(
            &mut inserts,
            stats,
            InsertTarget::Strip(strip),
            "dc-reverb",
            preset,
        );
    };
    match mode {
        AutoMixMode::Balanced => {
            reverb(0, "Room");
            reverb(5, "Hall");
            reverb(14, "Hall");
            reverb(15, "Vocal Space");
            reverb(20, "Hall");
            add_insert(
                &mut inserts,
                stats,
                InsertTarget::Master,
                "dc-limiter",
                "Gentle",
            );
        }
        AutoMixMode::KaraokeVocal => {
            reverb(5, "Hall");
            reverb(14, "Hall");
            reverb(15, "Vocal Space");
            reverb(20, "Hall");
            add_insert(
                &mut inserts,
                stats,
                InsertTarget::Strip(11),
                "dc-delay",
                "Slapback",
            );
            add_insert(
                &mut inserts,
                stats,
                InsertTarget::Master,
                "dc-limiter",
                "Master Safe",
            );
        }
        AutoMixMode::AcousticWarm => {
            reverb(0, "Room");
            reverb(8, "Room");
            reverb(9, "Room");
            reverb(14, "Hall");
            reverb(15, "Vocal Space");
            reverb(20, "Hall");
            add_insert(
                &mut inserts,
                stats,
                InsertTarget::Master,
                "dc-limiter",
                "Gentle",
            );
        }
        AutoMixMode::LoudnessMaster => {
            reverb(14, "Hall");
            reverb(15, "Vocal Space");
            add_insert(
                &mut inserts,
                stats,
                InsertTarget::Master,
                "dc-limiter",
                "Loud",
            );
        }
    }
    inserts
}

/// Builds the Auto Mix plan for one mode from measured strip statistics.
pub fn build_plan(mode: AutoMixMode, stats: &[StripAnalysis; MIXER_STRIPS]) -> AutoMixPlan {
    let mut levels = Vec::new();
    for strip in 0..MIXER_GROUPS {
        if stats[strip].present && stats[strip].rms > 1e-6 {
            levels.push(stats[strip].rms);
        }
    }
    if levels.is_empty() {
        for strip in 0..MIXER_STRIPS {
            if stats[strip].present && stats[strip].rms > 1e-6 {
                levels.push(stats[strip].rms);
            }
        }
    }
    levels.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let reference = if levels.is_empty() {
        0.1
    } else {
        levels[levels.len() / 2].clamp(0.01, 1.0)
    };

    let mut strips: [StripPlan; MIXER_STRIPS] = std::array::from_fn(|_| StripPlan::default());
    let mut active_strips = 0usize;
    for strip in 0..MIXER_STRIPS {
        let analysis = stats[strip];
        if !analysis.present || analysis.rms <= 1e-6 {
            continue;
        }
        active_strips += 1;
        let drum = strip >= MIXER_GROUPS;
        let bass = strip == 6 || strip == 7;
        let kick = strip == MIXER_GROUPS;
        let melodic = is_melodic(strip);
        let level = if drum {
            analysis.rms.max(0.015)
        } else {
            analysis.rms.max(1e-5)
        };
        let target_level = if drum { reference * 0.75 } else { reference };
        let mut db = 20.0 * (target_level / level).log10() * 0.65 + mode_bias(mode, strip);
        db = if drum {
            db.clamp(-6.0, 4.0)
        } else {
            db.clamp(-8.0, 8.0)
        };
        let volume = ((db + 12.0) / 24.0 * 200.0).clamp(8.0, 192.0);

        let share_sum = (analysis.low + analysis.mid + analysis.high).max(1e-4);
        let low = (analysis.low / share_sum).clamp(0.0, 1.0);
        let mid = (analysis.mid / share_sum).clamp(0.0, 1.0);
        let high = (analysis.high / share_sum).clamp(0.0, 1.0);
        let (target_low, target_mid, target_high) = match mode {
            AutoMixMode::Balanced => (0.34, 0.46, 0.20),
            AutoMixMode::KaraokeVocal => {
                if drum || bass {
                    (0.40, 0.40, 0.20)
                } else {
                    (0.30, 0.52, 0.18)
                }
            }
            AutoMixMode::AcousticWarm => (0.38, 0.48, 0.14),
            AutoMixMode::LoudnessMaster => (0.33, 0.47, 0.20),
        };
        let low_gain = ((low - target_low) * -12.0).clamp(-4.0, 3.0);
        let mid_gain = ((target_mid - mid) * 10.0).clamp(-3.0, 3.0);
        let mut high_gain = ((high - target_high) * -12.0).clamp(-4.0, 3.0);
        let mut presence = match mode {
            AutoMixMode::Balanced => 0.3,
            AutoMixMode::KaraokeVocal => {
                if melodic {
                    2.0
                } else if bass {
                    -0.8
                } else {
                    0.4
                }
            }
            AutoMixMode::AcousticWarm => 0.4,
            AutoMixMode::LoudnessMaster => 0.8,
        };
        if mode == AutoMixMode::AcousticWarm && high > 0.25 {
            high_gain = (high_gain - 1.0).clamp(-4.0, 3.0);
            presence -= 0.4;
        }
        if drum {
            presence *= 0.5;
        }
        let mut eq = EqPlan::default();
        eq.bands[0][1] = low_gain;
        eq.bands[1][1] = mid_gain * 0.7;
        eq.bands[2][1] = presence;
        eq.bands[3][1] = high_gain;
        if !bass && !kick {
            eq.low_cut = true;
            eq.low_cut_freq = if drum { 70.0 } else { 65.0 };
        }
        if mode == AutoMixMode::AcousticWarm && (melodic || !drum) {
            eq.high_cut = true;
            eq.high_cut_freq = 10000.0;
        }
        eq.on = eq.bands.iter().any(|band| band[1].abs() > 0.15) || eq.low_cut || eq.high_cut;

        strips[strip] = StripPlan {
            active: true,
            set_volume: true,
            volume,
            eq,
            comp: strip_comp(mode, strip),
        };
    }

    let inserts = plan_inserts(mode, stats);
    AutoMixPlan {
        mode,
        strips,
        master: master_plan(mode),
        inserts,
        active_strips,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustysynth::{SoundFontDrumStats, SoundFontPresetStats};

    fn sample_analysis() -> SoundFontAnalysis {
        SoundFontAnalysis {
            presets: vec![
                SoundFontPresetStats {
                    bank: 0,
                    program: 0,
                    peak: 0.8,
                    rms: 0.12,
                    low: 0.35,
                    mid: 0.45,
                    high: 0.20,
                },
                SoundFontPresetStats {
                    bank: 0,
                    program: 32,
                    peak: 0.9,
                    rms: 0.30,
                    low: 0.70,
                    mid: 0.25,
                    high: 0.05,
                },
                SoundFontPresetStats {
                    bank: 0,
                    program: 40,
                    peak: 0.7,
                    rms: 0.08,
                    low: 0.15,
                    mid: 0.35,
                    high: 0.50,
                },
            ],
            drums: {
                let mut drums = vec![SoundFontDrumStats::default(); 128];
                drums[36] = SoundFontDrumStats {
                    peak: 0.9,
                    rms: 0.22,
                    low: 0.65,
                    mid: 0.30,
                    high: 0.05,
                };
                drums
            },
        }
    }

    #[test]
    fn analysis_maps_presets_and_drum_keys_to_strips() {
        let strips = analyze_strips(&sample_analysis());
        assert!(strips[0].present, "piano strip missing");
        assert!(strips[7].present, "bass strip missing");
        assert!(strips[13].present, "violin strip missing");
        assert!(strips[MIXER_GROUPS].present, "kick strip missing");
        assert!((strips[7].low - 0.70).abs() < 1e-3);
    }

    #[test]
    fn every_mode_builds_a_clamped_plan() {
        let strips = analyze_strips(&sample_analysis());
        for mode in AutoMixMode::ALL {
            let plan = build_plan(mode, &strips);
            assert_eq!(plan.mode, mode);
            assert!(plan.active_strips >= 4);
            assert!(plan.master.active);
            assert!(!plan.master.set_volume);
            assert!(plan.master.eq.on);
            assert!(plan.master.comp.is_some());
            for strip in &plan.strips {
                if !strip.active {
                    continue;
                }
                assert!((8.0..=192.0).contains(&strip.volume));
                for band in strip.eq.bands {
                    assert!(band[1].abs() <= 4.0);
                    assert!(band[0].is_finite());
                }
            }
            assert!(
                plan.inserts.iter().any(|insert| {
                    insert.target == InsertTarget::Master && insert.stock_id == "dc-limiter"
                }),
                "master limiter missing in {mode:?}"
            );
        }
    }

    #[test]
    fn silent_soundfont_analyzes_without_panicking() {
        let font = karaoke_player::soundfont::silent().unwrap();
        let analysis = font.analyze();
        assert_eq!(analysis.drums.len(), 128);
        let strips = analyze_strips(&analysis);
        assert_eq!(strips.len(), MIXER_STRIPS);
    }

    #[test]
    fn inserts_skip_absent_strips() {
        let analysis = SoundFontAnalysis {
            presets: vec![SoundFontPresetStats {
                bank: 0,
                program: 0,
                peak: 0.8,
                rms: 0.12,
                low: 0.35,
                mid: 0.45,
                high: 0.20,
            }],
            drums: vec![SoundFontDrumStats::default(); 128],
        };
        let strips = analyze_strips(&analysis);
        let plan = build_plan(AutoMixMode::Balanced, &strips);
        assert!(
            plan.inserts
                .iter()
                .all(|insert| insert.target != InsertTarget::Strip(14))
        );
        assert!(
            plan.inserts
                .iter()
                .any(|insert| insert.target == InsertTarget::Strip(0))
        );
    }
}
