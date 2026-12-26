//! Per-strip insert effects for the optional mixer: a four-band parametric
//! EQ with low/high cut and a simple stereo-linked compressor.

use std::sync::Arc;

use crate::vst::InsertPlugin;

/// Q at or below this value turns the Low/High band into a shelf.
pub const SHELF_Q: f32 = 0.25;

/// One parametric EQ band.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EqBand {
    /// Centre frequency in Hz.
    pub freq: f32,
    /// Gain in dB.
    pub gain_db: f32,
    /// Quality factor (peaking bands only).
    pub q: f32,
}

impl Default for EqBand {
    fn default() -> Self {
        Self {
            freq: 1000.0,
            gain_db: 0.0,
            q: 0.71,
        }
    }
}

/// Settings for one strip's insert effects.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StripFxSettings {
    pub eq_on: bool,
    /// Low shelf, low-mid peak, high-mid peak, high shelf.
    pub bands: [EqBand; 4],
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

impl Default for StripFxSettings {
    fn default() -> Self {
        Self {
            eq_on: false,
            bands: [
                EqBand {
                    freq: 120.0,
                    gain_db: 0.0,
                    q: 0.71,
                },
                EqBand {
                    freq: 500.0,
                    gain_db: 0.0,
                    q: 1.0,
                },
                EqBand {
                    freq: 2500.0,
                    gain_db: 0.0,
                    q: 1.0,
                },
                EqBand {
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

/// Biquad coefficients (already normalised by `a0`).
#[derive(Clone, Copy, Debug)]
struct Coeffs {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
}

impl Default for Coeffs {
    fn default() -> Self {
        Self {
            b0: 1.0,
            b1: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
        }
    }
}

impl Coeffs {
    fn from_raw(b0: f32, b1: f32, b2: f32, a0: f32, a1: f32, a2: f32) -> Self {
        if !a0.is_finite() || a0.abs() < 1e-12 {
            return Self::default();
        }
        let out = Self {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
            a1: a1 / a0,
            a2: a2 / a0,
        };
        if [out.b0, out.b1, out.b2, out.a1, out.a2]
            .iter()
            .any(|value| !value.is_finite())
        {
            Self::default()
        } else {
            out
        }
    }

    fn magnitude(&self, omega: f32) -> f32 {
        let (s1, c1) = omega.sin_cos();
        let (s2, c2) = (2.0 * omega).sin_cos();
        let num_re = self.b0 + self.b1 * c1 + self.b2 * c2;
        let num_im = -(self.b1 * s1 + self.b2 * s2);
        let den_re = 1.0 + self.a1 * c1 + self.a2 * c2;
        let den_im = -(self.a1 * s1 + self.a2 * s2);
        let num = (num_re * num_re + num_im * num_im).sqrt();
        let den = (den_re * den_re + den_im * den_im).sqrt();
        if den < 1e-12 {
            1.0
        } else {
            num / den
        }
    }
}

fn peaking(fs: f32, freq: f32, gain_db: f32, q: f32) -> Coeffs {
    if gain_db.abs() < 0.01 {
        return Coeffs::default();
    }
    let a = 10.0_f32.powf(gain_db / 40.0);
    let w0 = 2.0 * core::f32::consts::PI * freq.clamp(20.0, fs * 0.45) / fs;
    let alpha = w0.sin() / (2.0 * q.max(0.05));
    let cos = w0.cos();
    Coeffs::from_raw(
        1.0 + alpha * a,
        -2.0 * cos,
        1.0 - alpha * a,
        1.0 + alpha / a,
        -2.0 * cos,
        1.0 - alpha / a,
    )
}

fn low_shelf(fs: f32, freq: f32, gain_db: f32) -> Coeffs {
    if gain_db.abs() < 0.01 {
        return Coeffs::default();
    }
    let a = 10.0_f32.powf(gain_db / 40.0);
    let w0 = 2.0 * core::f32::consts::PI * freq.clamp(20.0, fs * 0.45) / fs;
    let cos = w0.cos();
    let sin = w0.sin();
    let two_sqrt_a_alpha = sin * (2.0 * a).sqrt();
    Coeffs::from_raw(
        a * ((a + 1.0) - (a - 1.0) * cos + two_sqrt_a_alpha),
        2.0 * a * ((a - 1.0) - (a + 1.0) * cos),
        a * ((a + 1.0) - (a - 1.0) * cos - two_sqrt_a_alpha),
        (a + 1.0) + (a - 1.0) * cos + two_sqrt_a_alpha,
        -2.0 * ((a - 1.0) + (a + 1.0) * cos),
        (a + 1.0) + (a - 1.0) * cos - two_sqrt_a_alpha,
    )
}

fn high_shelf(fs: f32, freq: f32, gain_db: f32) -> Coeffs {
    if gain_db.abs() < 0.01 {
        return Coeffs::default();
    }
    let a = 10.0_f32.powf(gain_db / 40.0);
    let w0 = 2.0 * core::f32::consts::PI * freq.clamp(20.0, fs * 0.45) / fs;
    let cos = w0.cos();
    let sin = w0.sin();
    let two_sqrt_a_alpha = sin * (2.0 * a).sqrt();
    Coeffs::from_raw(
        a * ((a + 1.0) + (a - 1.0) * cos + two_sqrt_a_alpha),
        -2.0 * a * ((a - 1.0) + (a + 1.0) * cos),
        a * ((a + 1.0) + (a - 1.0) * cos - two_sqrt_a_alpha),
        (a + 1.0) - (a - 1.0) * cos + two_sqrt_a_alpha,
        2.0 * ((a - 1.0) - (a + 1.0) * cos),
        (a + 1.0) - (a - 1.0) * cos - two_sqrt_a_alpha,
    )
}

fn high_pass(fs: f32, freq: f32, q: f32) -> Coeffs {
    let w0 = 2.0 * core::f32::consts::PI * freq.clamp(20.0, fs * 0.45) / fs;
    let cos = w0.cos();
    let alpha = w0.sin() / (2.0 * q.max(0.05));
    Coeffs::from_raw(
        (1.0 + cos) / 2.0,
        -(1.0 + cos),
        (1.0 + cos) / 2.0,
        1.0 + alpha,
        -2.0 * cos,
        1.0 - alpha,
    )
}

fn low_pass(fs: f32, freq: f32, q: f32) -> Coeffs {
    let w0 = 2.0 * core::f32::consts::PI * freq.clamp(20.0, fs * 0.45) / fs;
    let cos = w0.cos();
    let alpha = w0.sin() / (2.0 * q.max(0.05));
    Coeffs::from_raw(
        (1.0 - cos) / 2.0,
        1.0 - cos,
        (1.0 - cos) / 2.0,
        1.0 + alpha,
        -2.0 * cos,
        1.0 - alpha,
    )
}

/// Combined magnitude response of the EQ chain in dB at `freq`.
pub fn eq_response_db(settings: &StripFxSettings, freq: f32, sample_rate: f32) -> f32 {
    let coeffs = build_coeffs(settings, sample_rate);
    let omega = 2.0 * core::f32::consts::PI * freq.clamp(10.0, sample_rate * 0.49) / sample_rate;
    let mut magnitude = 1.0_f32;
    for coeff in &coeffs {
        magnitude *= coeff.magnitude(omega);
    }
    if magnitude <= 1e-9 || !magnitude.is_finite() {
        -120.0
    } else {
        20.0 * magnitude.log10()
    }
}

fn build_coeffs(settings: &StripFxSettings, sample_rate: f32) -> [Coeffs; 6] {
    let mut coeffs = [Coeffs::default(); 6];
    coeffs[0] = if settings.low_cut {
        high_pass(sample_rate, settings.low_cut_freq, 0.707)
    } else {
        Coeffs::default()
    };
    // Low and High are bells by default; Q at the far left turns them into
    // the matching shelf.
    coeffs[1] = if settings.bands[0].q <= SHELF_Q {
        low_shelf(
            sample_rate,
            settings.bands[0].freq,
            settings.bands[0].gain_db,
        )
    } else {
        peaking(
            sample_rate,
            settings.bands[0].freq,
            settings.bands[0].gain_db,
            settings.bands[0].q,
        )
    };
    coeffs[2] = peaking(
        sample_rate,
        settings.bands[1].freq,
        settings.bands[1].gain_db,
        settings.bands[1].q,
    );
    coeffs[3] = peaking(
        sample_rate,
        settings.bands[2].freq,
        settings.bands[2].gain_db,
        settings.bands[2].q,
    );
    coeffs[4] = if settings.bands[3].q <= SHELF_Q {
        high_shelf(
            sample_rate,
            settings.bands[3].freq,
            settings.bands[3].gain_db,
        )
    } else {
        peaking(
            sample_rate,
            settings.bands[3].freq,
            settings.bands[3].gain_db,
            settings.bands[3].q,
        )
    };
    coeffs[5] = if settings.high_cut {
        low_pass(sample_rate, settings.high_cut_freq, 0.707)
    } else {
        Coeffs::default()
    };
    coeffs
}

#[derive(Clone, Copy, Debug, Default)]
struct State {
    z1: f32,
    z2: f32,
}

impl State {
    fn process(&mut self, coeff: &Coeffs, x: f32) -> f32 {
        let y = coeff.b0 * x + self.z1;
        self.z1 = coeff.b1 * x - coeff.a1 * y + self.z2;
        self.z2 = coeff.b2 * x - coeff.a2 * y;
        if y.is_finite() {
            y
        } else {
            0.0
        }
    }
}

/// One strip's effect processor, with its filter and compressor state.
#[derive(Debug)]
pub(crate) struct StripFx {
    settings: StripFxSettings,
    /// Smoothed values that chase `settings` so knob moves do not step the
    /// filter coefficients or compressor threshold in a single block.
    current: StripFxSettings,
    sample_rate: f32,
    coeffs: [Coeffs; 6],
    left: [State; 6],
    right: [State; 6],
    envelope: f32,
    eq_mix: f32,
    comp_mix: f32,
    /// VST2 inserts, processed after the EQ/compressor.
    pub(crate) plugins: Vec<Arc<dyn InsertPlugin>>,
}

impl StripFx {
    pub(crate) fn new(sample_rate: f32) -> Self {
        let settings = StripFxSettings::default();
        Self {
            settings,
            current: settings,
            sample_rate,
            coeffs: build_coeffs(&settings, sample_rate),
            left: [State::default(); 6],
            right: [State::default(); 6],
            envelope: 1.0,
            eq_mix: 0.0,
            comp_mix: 0.0,
            plugins: Vec::new(),
        }
    }

    pub(crate) fn set_settings(&mut self, settings: StripFxSettings) {
        if settings == self.settings {
            return;
        }
        self.settings = settings;
    }

    /// True when the strip has EQ, a compressor or plug-ins that must keep
    /// running even while the strip has no voices (reverb tails, delay lines).
    pub(crate) fn has_processing(&self) -> bool {
        !self.plugins.is_empty()
            || self.settings.eq_on
            || self.settings.comp_on
            || self.eq_mix > 0.0001
            || self.comp_mix > 0.0001
    }

    /// Sidechain source strip, or `None` when the compressor uses its own signal.
    pub(crate) fn sidechain_source(&self) -> Option<usize> {
        (self.settings.sidechain_source != u8::MAX)
            .then_some(self.settings.sidechain_source as usize)
    }

    /// Total latency of the plug-in chain, in samples.
    pub(crate) fn latency(&self) -> usize {
        self.plugins
            .iter()
            .map(|plugin| plugin.latency())
            .fold(0usize, usize::saturating_add)
    }

    pub(crate) fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        self.process_with_sidechain(left, right, None);
    }

    pub(crate) fn process_with_sidechain(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        sidechain: Option<&[f32]>,
    ) {
        let frames = left.len().min(right.len());
        let target = self.settings;
        let block_dt = frames as f32 / self.sample_rate.max(1.0);
        let alpha = (1.0 - (-block_dt / 0.015).exp()).clamp(0.0, 1.0);
        let mix_coeff = (1.0 - (-1.0 / (0.012 * self.sample_rate.max(1.0))).exp()).clamp(0.0, 1.0);
        {
            let cur = &mut self.current;
            cur.low_cut_freq += (target.low_cut_freq - cur.low_cut_freq) * alpha;
            cur.high_cut_freq += (target.high_cut_freq - cur.high_cut_freq) * alpha;
            for band in 0..4 {
                cur.bands[band].freq += (target.bands[band].freq - cur.bands[band].freq) * alpha;
                cur.bands[band].gain_db +=
                    (target.bands[band].gain_db - cur.bands[band].gain_db) * alpha;
                cur.bands[band].q += (target.bands[band].q - cur.bands[band].q) * alpha;
            }
            cur.threshold_db += (target.threshold_db - cur.threshold_db) * alpha;
            cur.attack_ms += (target.attack_ms - cur.attack_ms) * alpha;
            cur.release_ms += (target.release_ms - cur.release_ms) * alpha;
            cur.ratio += (target.ratio - cur.ratio) * alpha;
            cur.sidechain_mix += (target.sidechain_mix - cur.sidechain_mix) * alpha;
            cur.low_cut = target.low_cut;
            cur.high_cut = target.high_cut;
            cur.sidechain_source = target.sidechain_source;
            cur.eq_on = target.eq_on;
            cur.comp_on = target.comp_on;
        }
        self.coeffs = build_coeffs(&self.current, self.sample_rate);
        let eq_target = if target.eq_on { 1.0 } else { 0.0 };
        let comp_target = if target.comp_on { 1.0 } else { 0.0 };
        // Plug-ins first: guitar amp and instrument plug-ins shape the sound,
        // then the EQ and compressor sit at the end of the insert chain.
        for plugin in &self.plugins {
            plugin.process_with_sidechain(left, right, sidechain);
        }
        if self.eq_mix > 0.0001 || eq_target > 0.0001 {
            let mut eq_mix = self.eq_mix;
            for index in 0..frames {
                eq_mix += (eq_target - eq_mix) * mix_coeff;
                let mix = eq_mix;
                let dry_l = left[index];
                let dry_r = right[index];
                let mut l = dry_l;
                let mut r = dry_r;
                for band in 0..6 {
                    l = self.left[band].process(&self.coeffs[band], l);
                    r = self.right[band].process(&self.coeffs[band], r);
                }
                left[index] = dry_l + (l - dry_l) * mix;
                right[index] = dry_r + (r - dry_r) * mix;
            }
            self.eq_mix = eq_mix;
        }
        if self.comp_mix > 0.0001 || comp_target > 0.0001 {
            let mut comp_mix = self.comp_mix;
            let attack = (-1.0
                / (self.current.attack_ms.clamp(0.1, 500.0) * 0.001 * self.sample_rate))
                .exp();
            let release = (-1.0
                / (self.current.release_ms.clamp(5.0, 5000.0) * 0.001 * self.sample_rate))
                .exp();
            let ratio = self.current.ratio.clamp(1.0, 40.0);
            let sc_mix = self.current.sidechain_mix.clamp(0.0, 1.0);
            let threshold = self.current.threshold_db;
            let detector = sidechain.filter(|_| self.current.sidechain_source != u8::MAX);
            for index in 0..frames {
                comp_mix += (comp_target - comp_mix) * mix_coeff;
                let mix = comp_mix;
                let dry_l = left[index];
                let dry_r = right[index];
                let own = dry_l.abs().max(dry_r.abs()).max(1e-6);
                let peak = match detector {
                    Some(sidechain) if sc_mix > 0.0 => {
                        let external = sidechain.get(index).copied().unwrap_or(0.0).abs();
                        (own * (1.0 - sc_mix) + external * sc_mix).max(1e-6)
                    }
                    _ => own,
                };
                let peak_db = 20.0 * peak.log10();
                let over = peak_db - threshold;
                let target_db = if over > 0.0 {
                    -over * (1.0 - 1.0 / ratio)
                } else {
                    0.0
                };
                let target = 10.0_f32.powf(target_db / 20.0);
                let coeff = if target < self.envelope {
                    attack
                } else {
                    release
                };
                self.envelope = target + (self.envelope - target) * coeff;
                let gain = self.envelope.clamp(0.0, 4.0);
                let blended = 1.0 + (gain - 1.0) * mix;
                left[index] = dry_l * blended;
                right[index] = dry_r * blended;
            }
            self.comp_mix = comp_mix;
        }
        if self.comp_mix <= 0.0001 && !target.comp_on {
            self.envelope = 1.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sidechain_detector_reduces_gain() {
        let mut settings = StripFxSettings {
            comp_on: true,
            threshold_db: -30.0,
            ratio: 20.0,
            attack_ms: 0.1,
            release_ms: 20.0,
            sidechain_source: 0,
            sidechain_mix: 1.0,
            ..StripFxSettings::default()
        };
        let mut fx = StripFx::new(48_000.0);
        fx.set_settings(settings);
        let mut left = vec![0.2f32; 4_800];
        let mut right = left.clone();
        let detector = vec![1.0f32; 4_800];
        fx.process_with_sidechain(&mut left, &mut right, Some(&detector));
        let late_peak = left[2_400..]
            .iter()
            .fold(0.0f32, |peak, sample| peak.max(sample.abs()));
        assert!(
            late_peak < 0.2 * 0.3,
            "the sidechain did not compress the strip ({late_peak})"
        );

        settings.sidechain_source = u8::MAX;
        settings.comp_on = false;
        let mut fx = StripFx::new(48_000.0);
        fx.set_settings(settings);
        let mut left = vec![0.2f32; 4_800];
        let mut right = left.clone();
        fx.process_with_sidechain(&mut left, &mut right, Some(&detector));
        let late_peak = left[2_400..]
            .iter()
            .fold(0.0f32, |peak, sample| peak.max(sample.abs()));
        assert!(
            (late_peak - 0.2).abs() < 0.01,
            "a disabled compressor changed the strip ({late_peak})"
        );
    }

    #[test]
    fn eq_and_compressor_ramp_instead_of_stepping() {
        let mut fx = StripFx::new(48_000.0);
        let mut settings = StripFxSettings {
            eq_on: true,
            ..StripFxSettings::default()
        };
        settings.bands[1] = EqBand {
            freq: 1000.0,
            gain_db: 12.0,
            q: 1.0,
        };
        fx.set_settings(settings);
        let mut left: Vec<f32> = (0..256)
            .map(|i| (std::f32::consts::TAU * 1000.0 * i as f32 / 48_000.0).sin() * 0.5)
            .collect();
        let dry = left.clone();
        let mut right = left.clone();
        fx.process(&mut left, &mut right);
        assert!(
            (left[0] - dry[0]).abs() < 0.02,
            "EQ stepped in at the start of the block ({})",
            left[0]
        );
        let first_block_peak = left[192..]
            .iter()
            .fold(0.0f32, |peak, sample| peak.max(sample.abs()));
        assert!(
            first_block_peak < 0.7,
            "EQ jumped to full boost in the first block ({first_block_peak})"
        );
        let mut late_peak = 0.0f32;
        for _ in 0..24 {
            let mut left: Vec<f32> = (0..256)
                .map(|i| (std::f32::consts::TAU * 1000.0 * i as f32 / 48_000.0).sin() * 0.5)
                .collect();
            let mut right = left.clone();
            fx.process(&mut left, &mut right);
            late_peak = left
                .iter()
                .fold(late_peak, |peak, sample| peak.max(sample.abs()));
        }
        assert!(
            late_peak > 0.85,
            "EQ did not settle at the boosted value ({late_peak})"
        );
    }

    #[test]
    fn low_and_high_are_bells_until_q_reaches_the_left_end() {
        let mut settings = StripFxSettings {
            eq_on: true,
            ..StripFxSettings::default()
        };
        settings.bands[0] = EqBand {
            freq: 200.0,
            gain_db: 12.0,
            q: 0.71,
        };
        let bell = eq_response_db(&settings, 20.0, 48_000.0);
        assert!(bell.abs() < 2.0, "bell should not lift 20 Hz ({bell})");

        settings.bands[0].q = 0.2;
        let shelf = eq_response_db(&settings, 20.0, 48_000.0);
        assert!(shelf > 8.0, "low shelf should lift 20 Hz ({shelf})");

        settings.bands[3] = EqBand {
            freq: 4000.0,
            gain_db: 12.0,
            q: 0.71,
        };
        let bell = eq_response_db(&settings, 20_000.0, 48_000.0);
        assert!(bell.abs() < 2.0, "bell should not lift 20 kHz ({bell})");

        settings.bands[3].q = 0.2;
        let shelf = eq_response_db(&settings, 20_000.0, 48_000.0);
        assert!(shelf > 8.0, "high shelf should lift 20 kHz ({shelf})");
    }
}
