//! Drum-note humanize settings and helpers.
//!
//! Humanize applies small random velocity and timing offsets to MIDI channel
//! 10 drum notes while a song plays. The note data itself is never modified.

use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

/// Largest velocity offset at 100% weight.
pub const HUMANIZE_MAX_VELOCITY: f32 = 32.0;
/// Largest timing offset at 100% timing.
pub const HUMANIZE_MAX_TIMING_MS: f32 = 50.0;
/// General MIDI cowbell note.
pub const HUMANIZE_COWBELL_NOTE: u8 = 56;
/// General MIDI kick notes (acoustic and electric bass drum).
pub const HUMANIZE_KICK_NOTES: [u8; 2] = [35, 36];

/// Persisted Humanize settings shared by the mixer window and audio player.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HumanizeOptions {
    /// Master on/off switch.
    pub enabled: bool,
    /// Drum-kit weight in percent (0-100 maps to 0-32 velocity).
    pub drums_velocity: f32,
    /// Drum-kit timing jitter in milliseconds (0-50).
    pub drums_timing_ms: f32,
    /// Percussion weight in percent (0-100 maps to 0-32 velocity).
    pub percussion_velocity: f32,
    /// Percussion timing jitter in milliseconds (0-50).
    pub percussion_timing_ms: f32,
    /// Leave Cowbell (note 56) unchanged.
    pub lock_cowbell: bool,
    /// Leave kick notes (35 and 36) in the first bar unchanged.
    pub lock_first_bar_kick: bool,
}

impl Default for HumanizeOptions {
    fn default() -> Self {
        Self {
            enabled: false,
            drums_velocity: 0.0,
            drums_timing_ms: 0.0,
            percussion_velocity: 0.0,
            percussion_timing_ms: 0.0,
            lock_cowbell: false,
            lock_first_bar_kick: false,
        }
    }
}

fn clamp_finite(value: f32, min: f32, max: f32) -> f32 {
    if value.is_finite() {
        value.clamp(min, max)
    } else {
        min
    }
}

impl HumanizeOptions {
    /// Clamp values to their supported ranges.
    pub fn sanitise(&mut self) {
        self.drums_velocity = clamp_finite(self.drums_velocity, 0.0, 100.0);
        self.drums_timing_ms = clamp_finite(self.drums_timing_ms, 0.0, HUMANIZE_MAX_TIMING_MS);
        self.percussion_velocity = clamp_finite(self.percussion_velocity, 0.0, 100.0);
        self.percussion_timing_ms =
            clamp_finite(self.percussion_timing_ms, 0.0, HUMANIZE_MAX_TIMING_MS);
    }

    pub fn sanitised(mut self) -> Self {
        self.sanitise();
        self
    }

    /// Maximum velocity delta for one group at the current weight.
    pub fn velocity_amount(&self, category: HumanizeCategory) -> f32 {
        if !self.enabled {
            return 0.0;
        }
        let percent = match category {
            HumanizeCategory::Drums => self.drums_velocity,
            HumanizeCategory::Percussion => self.percussion_velocity,
        };
        clamp_finite(percent, 0.0, 100.0) / 100.0 * HUMANIZE_MAX_VELOCITY
    }

    /// Maximum timing jitter in milliseconds for one group.
    pub fn timing_ms(&self, category: HumanizeCategory) -> f32 {
        if !self.enabled {
            return 0.0;
        }
        let timing = match category {
            HumanizeCategory::Drums => self.drums_timing_ms,
            HumanizeCategory::Percussion => self.percussion_timing_ms,
        };
        clamp_finite(timing, 0.0, HUMANIZE_MAX_TIMING_MS)
    }
}

/// The two independently adjustable drum-note groups.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HumanizeCategory {
    Drums,
    Percussion,
}

/// Whether a General MIDI drum note belongs to the drum kit or percussion.
///
/// Drum kit covers kick, snare, toms, hi-hats and cymbals; every other channel
/// 10 note is percussion.
pub fn category(note: u8) -> HumanizeCategory {
    match note {
        35 | 36 // kick
        | 31 | 34 | 37 | 38 | 40 // snare group
        | 41 | 43 | 45 | 47 | 48 | 50 // toms
        | 42 | 44 | 46 // hi-hat
        | 49 | 51 | 52 | 53 | 55 | 57 | 59 // cymbals
        => HumanizeCategory::Drums,
        _ => HumanizeCategory::Percussion,
    }
}

/// Whether a note is excluded by one of the two humanize locks.
pub fn is_locked(options: &HumanizeOptions, note: u8, first_bar: bool) -> bool {
    if options.lock_cowbell && note == HUMANIZE_COWBELL_NOTE {
        return true;
    }
    if options.lock_first_bar_kick && first_bar && HUMANIZE_KICK_NOTES.contains(&note) {
        return true;
    }
    false
}

/// Fresh random seed for one playback session.
pub fn fresh_seed() -> u64 {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos() as u64)
        .unwrap_or(0);
    let sequence = COUNTER.fetch_add(1, Ordering::Relaxed);
    (now ^ sequence.wrapping_mul(0x9E37_79B9_7F4A_7C15)).max(1)
}

fn random_bipolar(seed: u64, hit_id: u32, salt: u64) -> f32 {
    let mut value = seed ^ u64::from(hit_id).wrapping_mul(0xD6E8_FEB8_6659_FD93) ^ salt;
    value = (value ^ (value >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    value ^= value >> 31;
    let unit =
        (value >> 11) as f64 * (1.0 / (u64::from(1u32 << 26) * u64::from(1u32 << 27)) as f64);
    ((unit * 2.0 - 1.0) as f32).clamp(-1.0, 1.0)
}

/// Deterministic timing random in [-1, 1] for one drum hit in a session.
pub fn timing_factor(seed: u64, hit_id: u32) -> f32 {
    random_bipolar(seed, hit_id, 0x9E37_79B9_7F4A_7C15)
}

/// Deterministic velocity random in [-1, 1] for one drum hit in a session.
pub fn velocity_factor(seed: u64, hit_id: u32) -> f32 {
    random_bipolar(seed, hit_id, 0xBF58_476D_1CE4_E5B9)
}

/// Velocity delta for a random factor and maximum delta.
pub fn velocity_offset(amount: f32, factor: f32) -> i32 {
    (clamp_finite(factor, -1.0, 1.0) * clamp_finite(amount, 0.0, HUMANIZE_MAX_VELOCITY)).round()
        as i32
}

/// Timing offset in microseconds for a random factor and maximum ms.
pub fn timing_offset_us(timing_ms: f32, factor: f32) -> i64 {
    (f64::from(clamp_finite(factor, -1.0, 1.0))
        * f64::from(clamp_finite(timing_ms, 0.0, HUMANIZE_MAX_TIMING_MS))
        * 1000.0)
        .round() as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_off_and_sanitise_clamps_ranges() {
        let options = HumanizeOptions::default();
        assert!(!options.enabled);
        assert_eq!(options.velocity_amount(HumanizeCategory::Drums), 0.0);

        let mut dirty = HumanizeOptions {
            enabled: true,
            drums_velocity: 999.0,
            drums_timing_ms: -4.0,
            percussion_velocity: f32::NAN,
            percussion_timing_ms: 500.0,
            ..Default::default()
        };
        dirty.sanitise();
        assert_eq!(dirty.drums_velocity, 100.0);
        assert_eq!(dirty.drums_timing_ms, 0.0);
        assert_eq!(dirty.percussion_velocity, 0.0);
        assert_eq!(dirty.percussion_timing_ms, HUMANIZE_MAX_TIMING_MS);
        assert_eq!(
            dirty.velocity_amount(HumanizeCategory::Drums),
            HUMANIZE_MAX_VELOCITY
        );
    }

    #[test]
    fn drum_and_percussion_notes_split_by_gm_groups() {
        for note in [
            35, 36, 31, 34, 37, 38, 40, 41, 43, 45, 47, 48, 50, 42, 44, 46, 49, 51, 52, 53, 55, 57,
            59,
        ] {
            assert_eq!(category(note), HumanizeCategory::Drums, "note {note}");
        }
        for note in [
            56, 60, 61, 62, 63, 64, 65, 66, 86, 87, 54, 70, 75, 76, 82, 27,
        ] {
            assert_eq!(category(note), HumanizeCategory::Percussion, "note {note}");
        }
    }

    #[test]
    fn locks_exclude_cowbell_and_first_bar_kick_only() {
        let options = HumanizeOptions {
            enabled: true,
            lock_cowbell: true,
            lock_first_bar_kick: true,
            ..Default::default()
        };
        assert!(is_locked(&options, 56, false));
        assert!(is_locked(&options, 35, true));
        assert!(is_locked(&options, 36, true));
        assert!(!is_locked(&options, 36, false));
        assert!(!is_locked(&options, 38, true));
        assert!(!is_locked(&options, 60, true));
    }

    #[test]
    fn random_factors_stay_bounded_and_deterministic() {
        let seed = 0x1234_5678_9ABC_DEF0;
        for hit in 1..64u32 {
            let timing = timing_factor(seed, hit);
            let velocity = velocity_factor(seed, hit);
            assert!((-1.0..=1.0).contains(&timing));
            assert!((-1.0..=1.0).contains(&velocity));
            assert_eq!(timing, timing_factor(seed, hit));
            assert_eq!(velocity, velocity_factor(seed, hit));
        }
        assert_ne!(timing_factor(seed, 1), timing_factor(seed, 2));
        assert_eq!(velocity_offset(32.0, 1.0), 32);
        assert_eq!(velocity_offset(32.0, -1.0), -32);
        assert_eq!(timing_offset_us(50.0, 1.0), 50_000);
        assert_eq!(timing_offset_us(50.0, -1.0), -50_000);
    }
}
