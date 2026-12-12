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
    sample_rate: f32,
    coeffs: [Coeffs; 6],
    left: [State; 6],
    right: [State; 6],
    envelope: f32,
    /// VST2 inserts, processed after the EQ/compressor.
    pub(crate) plugins: Vec<Arc<dyn InsertPlugin>>,
}

impl StripFx {
    pub(crate) fn new(sample_rate: f32) -> Self {
        let settings = StripFxSettings::default();
        Self {
            settings,
            sample_rate,
            coeffs: build_coeffs(&settings, sample_rate),
            left: [State::default(); 6],
            right: [State::default(); 6],
            envelope: 1.0,
            plugins: Vec::new(),
        }
    }

    pub(crate) fn set_settings(&mut self, settings: StripFxSettings) {
        if settings == self.settings {
            return;
        }
        self.settings = settings;
        self.coeffs = build_coeffs(&settings, self.sample_rate);
    }

    /// True when the strip has EQ, a compressor or plug-ins that must keep
    /// running even while the strip has no voices (reverb tails, delay lines).
    pub(crate) fn has_processing(&self) -> bool {
        !self.plugins.is_empty() || self.settings.eq_on || self.settings.comp_on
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
        // Plug-ins first: guitar amp and instrument plug-ins shape the sound,
        // then the EQ and compressor sit at the end of the insert chain.
        for plugin in &self.plugins {
            plugin.process(left, right);
        }
        if self.settings.eq_on {
            for index in 0..left.len() {
                let mut l = left[index];
                let mut r = right[index];
                for band in 0..6 {
                    l = self.left[band].process(&self.coeffs[band], l);
                    r = self.right[band].process(&self.coeffs[band], r);
                }
                left[index] = l;
                right[index] = r;
            }
        }
        if self.settings.comp_on {
            let attack = (-1.0
                / (self.settings.attack_ms.clamp(0.1, 500.0) * 0.001 * self.sample_rate))
                .exp();
            let release = (-1.0
                / (self.settings.release_ms.clamp(5.0, 5000.0) * 0.001 * self.sample_rate))
                .exp();
            let ratio = self.settings.ratio.clamp(1.0, 40.0);
            let mix = self.settings.sidechain_mix.clamp(0.0, 1.0);
            let detector = sidechain.filter(|_| self.settings.sidechain_source != u8::MAX);
            for index in 0..left.len() {
                let own = left[index].abs().max(right[index].abs()).max(1e-6);
                let peak = match detector {
                    Some(sidechain) if mix > 0.0 => {
                        let external = sidechain.get(index).copied().unwrap_or(0.0).abs();
                        (own * (1.0 - mix) + external * mix).max(1e-6)
                    }
                    _ => own,
                };
                let peak_db = 20.0 * peak.log10();
                let over = peak_db - self.settings.threshold_db;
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
                left[index] *= gain;
                right[index] *= gain;
            }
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
