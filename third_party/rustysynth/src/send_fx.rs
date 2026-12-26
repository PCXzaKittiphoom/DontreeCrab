//! Delay and reverb for the four effect-send returns.
//!
//! Each send return runs `delay -> reverb -> plug-ins -> EQ -> compressor`
//! before its fader and the master mix.
use crate::strip_fx::{StripFx, StripFxSettings};

/// Settings for one send return (delay + reverb).
#[derive(Clone, Copy, Debug)]
pub struct SendFxSettings {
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
    /// Room size 0-100 (tone/diffusion).
    pub reverb_room: f32,
    /// Dry/wet mix 0-100.
    pub reverb_mix: f32,
}

impl Default for SendFxSettings {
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

/// A compact Schroeder reverb whose decay time is calculated from the
/// "Reverb time" knob instead of a feedback guess.
#[derive(Debug)]
struct ReverbLine {
    buffer: Vec<f32>,
    position: usize,
    filter: f32,
    feedback: f32,
    damp: f32,
}

impl ReverbLine {
    fn new(length: usize) -> Self {
        Self {
            buffer: vec![0.0; length.max(2)],
            position: 0,
            filter: 0.0,
            feedback: 0.8,
            damp: 0.3,
        }
    }

    fn process(&mut self, input: f32) -> f32 {
        let output = self.buffer[self.position];
        self.filter = output * (1.0 - self.damp) + self.filter * self.damp;
        self.buffer[self.position] = input + self.filter * self.feedback;
        self.position = (self.position + 1) % self.buffer.len();
        output
    }
}

#[derive(Debug)]
struct Allpass {
    buffer: Vec<f32>,
    position: usize,
    feedback: f32,
}

impl Allpass {
    fn new(length: usize) -> Self {
        Self {
            buffer: vec![0.0; length.max(2)],
            position: 0,
            feedback: 0.5,
        }
    }

    fn process(&mut self, input: f32) -> f32 {
        let buffered = self.buffer[self.position];
        let output = -input + buffered;
        self.buffer[self.position] = input + buffered * self.feedback;
        self.position = (self.position + 1) % self.buffer.len();
        output
    }
}

/// 8 combs + 4 allpasses per channel, tuned like a Freeverb.
#[derive(Debug)]
struct SendReverb {
    sample_rate: f32,
    combs_left: Vec<ReverbLine>,
    combs_right: Vec<ReverbLine>,
    allpass_left: Vec<Allpass>,
    allpass_right: Vec<Allpass>,
    time_s: f32,
    damp: f32,
}

impl SendReverb {
    const COMB_LENGTHS: [usize; 8] = [1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617];
    const ALLPASS_LENGTHS: [usize; 4] = [556, 441, 341, 225];
    const SPREAD: usize = 23;

    fn new(sample_rate: f32) -> Self {
        let scale = sample_rate / 44_100.0;
        let mut reverb = Self {
            sample_rate,
            combs_left: Vec::new(),
            combs_right: Vec::new(),
            allpass_left: Vec::new(),
            allpass_right: Vec::new(),
            time_s: 1.8,
            damp: 0.3,
        };
        for length in Self::COMB_LENGTHS {
            let samples = (length as f32 * scale) as usize;
            reverb.combs_left.push(ReverbLine::new(samples));
            reverb
                .combs_right
                .push(ReverbLine::new(samples + Self::SPREAD));
        }
        for length in Self::ALLPASS_LENGTHS {
            let samples = (length as f32 * scale) as usize;
            reverb.allpass_left.push(Allpass::new(samples));
            reverb
                .allpass_right
                .push(Allpass::new(samples + Self::SPREAD));
        }
        reverb.set_time(1.8);
        reverb.set_damp(0.3);
        reverb
    }

    fn set_time(&mut self, seconds: f32) {
        self.time_s = seconds.clamp(0.2, 10.0);
        let target = self.time_s;
        for line in self
            .combs_left
            .iter_mut()
            .chain(self.combs_right.iter_mut())
        {
            let delay = line.buffer.len() as f32 / self.sample_rate;
            // -60 dB after `target` seconds.
            let feedback = 10.0_f32.powf(-3.0 * delay / target);
            line.feedback = feedback.clamp(0.2, 0.985);
        }
    }

    fn set_damp(&mut self, damp: f32) {
        self.damp = damp.clamp(0.0, 0.95);
        for line in self
            .combs_left
            .iter_mut()
            .chain(self.combs_right.iter_mut())
        {
            line.damp = self.damp;
        }
    }

    fn process(&mut self, input: &[f32], left: &mut [f32], right: &mut [f32]) {
        for (index, sample) in input.iter().enumerate() {
            let mut wet_left = 0.0;
            let mut wet_right = 0.0;
            for comb in self.combs_left.iter_mut() {
                wet_left += comb.process(*sample);
            }
            for comb in self.combs_right.iter_mut() {
                wet_right += comb.process(*sample);
            }
            for allpass in self.allpass_left.iter_mut() {
                wet_left = allpass.process(wet_left);
            }
            for allpass in self.allpass_right.iter_mut() {
                wet_right = allpass.process(wet_right);
            }
            // Keep the wet level in a sensible range with eight combs.
            left[index] = wet_left * 0.12;
            right[index] = wet_right * 0.12;
        }
    }
}

#[derive(Debug)]
struct Delay {
    left: Vec<f32>,
    right: Vec<f32>,
    position: usize,
    damp_left: f32,
    damp_right: f32,
    sample_rate: f32,
}

impl Delay {
    fn new(sample_rate: f32) -> Self {
        // Two seconds is more than the 1000 ms the knob allows.
        let length = (sample_rate * 2.0) as usize + 4;
        Self {
            left: vec![0.0; length],
            right: vec![0.0; length],
            position: 0,
            damp_left: 0.0,
            damp_right: 0.0,
            sample_rate,
        }
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], settings: &SendFxSettings) {
        let length = self.left.len();
        let samples = ((settings.delay_time_ms.clamp(1.0, 1000.0) * 0.001 * self.sample_rate)
            as usize)
            .clamp(1, length - 1);
        let feedback = (settings.delay_feedback / 100.0).clamp(0.0, 0.95);
        let damp = (settings.delay_damp / 100.0).clamp(0.0, 0.95);
        let mix = (settings.delay_mix / 100.0).clamp(0.0, 1.0);
        let frames = left.len().min(right.len());
        for index in 0..frames {
            let read = (self.position + length - samples) % length;
            let delayed_left = self.left[read];
            let delayed_right = self.right[read];
            self.damp_left = delayed_left * (1.0 - damp) + self.damp_left * damp;
            self.damp_right = delayed_right * (1.0 - damp) + self.damp_right * damp;
            self.left[self.position] = left[index] + self.damp_left * feedback;
            self.right[self.position] = right[index] + self.damp_right * feedback;
            left[index] = left[index] * (1.0 - mix) + delayed_left * mix;
            right[index] = right[index] * (1.0 - mix) + delayed_right * mix;
            self.position = (self.position + 1) % length;
        }
    }
}

/// One send return: delay, reverb, plug-ins, EQ and compressor.
#[derive(Debug)]
pub(crate) struct SendFx {
    settings: SendFxSettings,
    sample_rate: f32,
    delay: Delay,
    reverb: SendReverb,
    pre_delay: Vec<f32>,
    pre_position: usize,
    pub(crate) strip: StripFx,
    mono: Vec<f32>,
    wet_left: Vec<f32>,
    wet_right: Vec<f32>,
}

impl SendFx {
    pub(crate) fn new(sample_rate: f32, block_size: usize) -> Self {
        let pre_delay = vec![0.0; (sample_rate * 0.2) as usize + 4];
        Self {
            settings: SendFxSettings::default(),
            sample_rate,
            delay: Delay::new(sample_rate),
            reverb: SendReverb::new(sample_rate),
            pre_delay,
            pre_position: 0,
            strip: StripFx::new(sample_rate),
            mono: vec![0.0; block_size],
            wet_left: vec![0.0; block_size],
            wet_right: vec![0.0; block_size],
        }
    }

    pub(crate) fn set_settings(&mut self, settings: &SendFxSettings) {
        self.settings = *settings;
        // Reverb time sets the decay; room size brightens or darkens it.
        self.reverb.set_time(settings.reverb_time_s);
        self.reverb
            .set_damp(0.75 - settings.reverb_room / 100.0 * 0.6);
    }

    pub(crate) fn set_strip_settings(&mut self, settings: StripFxSettings) {
        self.strip.set_settings(settings);
    }

    /// Latency of the plug-ins on this send return, in samples.
    ///
    /// The built-in delay and reverb are effect returns, not insert latencies,
    /// so only the plug-in chain is compensated.
    pub(crate) fn latency(&self) -> usize {
        self.strip.latency()
    }

    #[allow(dead_code)]
    pub(crate) fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        self.process_with_sidechain(left, right, None);
    }

    pub(crate) fn sidechain_source(&self) -> Option<usize> {
        self.strip.sidechain_source()
    }

    pub(crate) fn process_with_sidechain(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        sidechain: Option<&[f32]>,
    ) {
        let frames = left.len().min(right.len());
        if frames == 0 {
            return;
        }
        if self.settings.delay_on {
            self.delay.process(left, right, &self.settings);
        }
        if self.settings.reverb_on {
            if self.mono.len() < frames {
                self.mono.resize(frames, 0.0);
                self.wet_left.resize(frames, 0.0);
                self.wet_right.resize(frames, 0.0);
            }
            let pre_samples = ((self.settings.reverb_pre_delay_ms.clamp(0.0, 200.0)
                * 0.001
                * self.sample_rate) as usize)
                .min(self.pre_delay.len() - 1);
            for index in 0..frames {
                let input = (left[index] + right[index]) * 0.5;
                // Write first, then read `pre_samples` back so a pre-delay of
                // zero passes the current sample instead of stale data.
                self.pre_delay[self.pre_position] = input;
                let read =
                    (self.pre_position + self.pre_delay.len() - pre_samples) % self.pre_delay.len();
                let delayed = self.pre_delay[read];
                self.pre_position = (self.pre_position + 1) % self.pre_delay.len();
                self.mono[index] = delayed;
            }
            self.reverb.process(
                &self.mono[..frames],
                &mut self.wet_left[..frames],
                &mut self.wet_right[..frames],
            );
            let mix = (self.settings.reverb_mix / 100.0).clamp(0.0, 1.0);
            for index in 0..frames {
                left[index] = left[index] * (1.0 - mix) + self.wet_left[index] * mix;
                right[index] = right[index] * (1.0 - mix) + self.wet_right[index] * mix;
            }
        }
        self.strip.process_with_sidechain(left, right, sidechain);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::strip_fx::StripFxSettings;

    fn render(fx: &mut SendFx, blocks: usize) -> Vec<f32> {
        let mut output = Vec::new();
        let mut left = vec![0.0_f32; 512];
        let mut right = vec![0.0_f32; 512];
        for block in 0..blocks {
            left.fill(0.0);
            right.fill(0.0);
            if block == 0 {
                left[0] = 1.0;
                right[0] = 1.0;
            }
            fx.process(&mut left, &mut right);
            output.extend_from_slice(&left);
        }
        output
    }

    #[test]
    fn delay_repeats_the_signal_after_the_configured_time() {
        let mut fx = SendFx::new(48_000.0, 512);
        fx.set_strip_settings(StripFxSettings::default());
        fx.set_settings(&SendFxSettings {
            delay_on: true,
            delay_time_ms: 100.0,
            delay_feedback: 0.0,
            delay_damp: 0.0,
            delay_mix: 100.0,
            reverb_on: false,
            ..SendFxSettings::default()
        });
        let output = render(&mut fx, 12);
        // 100 ms at 48 kHz is sample 4800; the dry input is fully replaced.
        assert!(output[0].abs() < 1e-6, "dry signal leaked through");
        assert!(
            (output[4800] - 1.0).abs() < 1e-3,
            "delayed impulse missing at sample 4800 (got {})",
            output[4800]
        );
        assert!(output[4700].abs() < 1e-3, "delay arrived too early");
    }

    #[test]
    fn reverb_keeps_ringing_after_the_input_stops() {
        let mut fx = SendFx::new(48_000.0, 512);
        fx.set_strip_settings(StripFxSettings::default());
        fx.set_settings(&SendFxSettings {
            delay_on: false,
            reverb_on: true,
            reverb_pre_delay_ms: 10.0,
            reverb_time_s: 4.0,
            reverb_room: 80.0,
            reverb_mix: 100.0,
            ..SendFxSettings::default()
        });
        let output = render(&mut fx, 400);
        let early: f32 = output[512 * 20..512 * 60].iter().map(|v| v.abs()).sum();
        let late: f32 = output[512 * 300..512 * 380].iter().map(|v| v.abs()).sum();
        assert!(early > 0.01, "the reverb produced no tail (early={early})");
        assert!(late > 1e-5, "the reverb tail died too early (late={late})");
        assert!(
            late < early * 0.5,
            "the reverb tail is not decaying ({early} vs {late})"
        );
    }

    #[test]
    fn reverb_pre_delay_offsets_the_tail() {
        fn first_sound(pre_delay_ms: f32) -> usize {
            let mut fx = SendFx::new(48_000.0, 512);
            fx.set_strip_settings(StripFxSettings::default());
            fx.set_settings(&SendFxSettings {
                delay_on: false,
                reverb_on: true,
                reverb_pre_delay_ms: pre_delay_ms,
                reverb_time_s: 2.0,
                reverb_room: 50.0,
                reverb_mix: 100.0,
                ..SendFxSettings::default()
            });
            let output = render(&mut fx, 30);
            output
                .iter()
                .position(|value| value.abs() > 1e-5)
                .unwrap_or(usize::MAX)
        }

        let direct = first_sound(0.0);
        let delayed = first_sound(30.0);
        assert!(
            delayed >= direct + 1_300,
            "the pre-delay did not shift the reverb ({direct} -> {delayed})"
        );
    }

    #[test]
    fn the_compressor_runs_after_the_send_plug_ins() {
        use crate::vst::InsertPlugin;
        use std::sync::Arc;

        #[derive(Debug)]
        struct Constant(f32);
        impl InsertPlugin for Constant {
            fn name(&self) -> &str {
                "Constant"
            }
            fn prepare(&self, _sample_rate: f32, _block_size: usize) {}
            fn process(&self, left: &mut [f32], right: &mut [f32]) {
                left.fill(self.0);
                right.fill(self.0);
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

        let mut fx = SendFx::new(48_000.0, 512);
        fx.set_settings(&SendFxSettings::default());
        fx.set_strip_settings(StripFxSettings {
            comp_on: true,
            threshold_db: -40.0,
            ratio: 20.0,
            attack_ms: 1.0,
            release_ms: 50.0,
            ..StripFxSettings::default()
        });
        fx.strip.plugins = vec![Arc::new(Constant(0.5)) as Arc<dyn InsertPlugin>];
        let output = render(&mut fx, 4);
        // Skip the first blocks while the smoothed compressor fade-in settles.
        let level = output[512 * 3..]
            .iter()
            .fold(0.0_f32, |peak, v| peak.max(v.abs()));
        assert!(
            level < 0.2,
            "the compressor must run after the plug-in (peak={level})"
        );
    }
}
