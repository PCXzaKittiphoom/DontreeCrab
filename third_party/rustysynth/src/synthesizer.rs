#![allow(dead_code)]

use std::cmp;
use std::collections::HashMap;
use std::sync::Arc;

use crate::array_math::ArrayMath;
use crate::channel::Channel;
use crate::chorus::Chorus;
use crate::error::SynthesizerError;
use crate::region_pair::RegionPair;
use crate::reverb::Reverb;
use crate::soundfont::SoundFont;
use crate::soundfont_math::SoundFontMath;
use crate::strip_fx::StripFx;
use crate::strip_fx::StripFxSettings;
use crate::synthesizer_settings::SynthesizerSettings;
use crate::voice_collection::VoiceCollection;
use crate::vst::InsertPlugin;

/// Maximum number of mixer strips exposed by the optional mixer tap.
pub const MIXER_STRIP_COUNT: usize = 64;

/// Number of Insert bus groups.
pub const MIXER_BUS_COUNT: usize = 8;

/// Number of effect sends.
pub const MIXER_SEND_COUNT: usize = 4;

/// Number of log-spaced bands in the spectrum tap.
pub const SPECTRUM_BANDS: usize = 62;
const SPECTRUM_FFT: usize = 2048;

/// Linear left/right gains for a -1..=1 pan (centre keeps both at 1.0).
fn pan_gains(pan: f32) -> (f32, f32) {
    let pan = pan.clamp(-1.0, 1.0);
    (
        (1.0 - pan.max(0.0)).clamp(0.0, 1.0),
        (1.0 + pan.min(0.0)).clamp(0.0, 1.0),
    )
}

/// Spectral tap for the EQ graph.
fn compute_spectrum(buffer: &[f32], bands: &mut [f32; SPECTRUM_BANDS], sample_rate: i32) {
    let n = SPECTRUM_FFT;
    let mut re = vec![0.0_f32; n];
    let mut im = vec![0.0_f32; n];
    for index in 0..n {
        let window =
            0.5 - 0.5 * (2.0 * core::f32::consts::PI * index as f32 / (n - 1) as f32).cos();
        re[index] = buffer[index] * window;
    }
    fft(&mut re, &mut im);
    let rate = sample_rate as f32;
    for band in 0..SPECTRUM_BANDS {
        let low = 20.0 * 1000.0_f32.powf(band as f32 / SPECTRUM_BANDS as f32);
        let high = 20.0 * 1000.0_f32.powf((band + 1) as f32 / SPECTRUM_BANDS as f32);
        let low_bin = ((low * n as f32 / rate) as usize).max(1);
        let high_bin = (((high * n as f32 / rate).ceil() as usize).max(low_bin)).min(n / 2);
        let mut magnitude = 0.0_f32;
        for bin in low_bin..=high_bin {
            magnitude = magnitude.max((re[bin] * re[bin] + im[bin] * im[bin]).sqrt());
        }
        let db = 20.0 * (magnitude / n as f32).max(1e-9).log10();
        let normalized = ((db + 70.0) / 70.0).clamp(0.0, 1.0).sqrt();
        bands[band] = (bands[band] * 0.82).max(normalized);
    }
}

/// In-place iterative radix-2 FFT.
fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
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
    let mut len = 2;
    while len <= n {
        let angle = -2.0 * core::f32::consts::PI / len as f32;
        let mut offset = 0;
        while offset < n {
            for k in 0..len / 2 {
                let (sin, cos) = (angle * k as f32).sin_cos();
                let ur = re[offset + k];
                let ui = im[offset + k];
                let vr = re[offset + k + len / 2] * cos - im[offset + k + len / 2] * sin;
                let vi = re[offset + k + len / 2] * sin + im[offset + k + len / 2] * cos;
                re[offset + k] = ur + vr;
                im[offset + k] = ui + vi;
                re[offset + k + len / 2] = ur - vr;
                im[offset + k + len / 2] = ui - vi;
            }
            offset += len;
        }
        len <<= 1;
    }
}

/// Peak levels accumulated since the last call to [`Synthesizer::take_mixer_peaks`].
#[derive(Clone, Debug)]
pub struct MixerPeaks {
    pub channels: [f32; Synthesizer::CHANNEL_COUNT],
    pub drum_keys: [f32; 128],
    pub strips: [f32; MIXER_STRIP_COUNT],
    pub strip_left: [f32; MIXER_STRIP_COUNT],
    pub strip_right: [f32; MIXER_STRIP_COUNT],
    pub buses: [f32; MIXER_BUS_COUNT],
    pub bus_left: [f32; MIXER_BUS_COUNT],
    pub bus_right: [f32; MIXER_BUS_COUNT],
    pub sends: [f32; MIXER_SEND_COUNT],
    pub spectrum: [f32; SPECTRUM_BANDS],
}

impl Default for MixerPeaks {
    fn default() -> Self {
        Self {
            channels: [0.0; Synthesizer::CHANNEL_COUNT],
            drum_keys: [0.0; 128],
            strips: [0.0; MIXER_STRIP_COUNT],
            strip_left: [0.0; MIXER_STRIP_COUNT],
            strip_right: [0.0; MIXER_STRIP_COUNT],
            buses: [0.0; MIXER_BUS_COUNT],
            bus_left: [0.0; MIXER_BUS_COUNT],
            bus_right: [0.0; MIXER_BUS_COUNT],
            sends: [0.0; MIXER_SEND_COUNT],
            spectrum: [0.0; SPECTRUM_BANDS],
        }
    }
}

/// An instance of the SoundFont synthesizer.
#[derive(Debug)]
#[non_exhaustive]
pub struct Synthesizer {
    pub(crate) sound_font: Arc<SoundFont>,
    pub(crate) sample_rate: i32,
    pub(crate) block_size: usize,
    pub(crate) maximum_polyphony: usize,

    preset_lookup: HashMap<i32, usize>,
    default_preset: usize,

    channels: Vec<Channel>,

    voices: VoiceCollection,

    block_left: Vec<f32>,
    block_right: Vec<f32>,

    inverse_block_size: f32,

    block_read: usize,

    master_volume: f32,

    /// Program number -> mixer strip, or `u8::MAX` when no mapping is set.
    mixer_program_strip: [u8; 128],
    /// Percussion note -> mixer strip, or `u8::MAX` when no mapping is set.
    mixer_drum_strip: [u8; 128],
    /// Linear gain for each mixer strip.
    mixer_gains: [f32; MIXER_STRIP_COUNT],
    /// Per-note drum detune in semitones (indexed by MIDI key).
    drum_tuning: [f32; 128],
    /// Mixer strip -> Insert bus (0 = Master, 1..=8 = bus).
    mixer_buses: [u8; MIXER_STRIP_COUNT],
    /// Linear gain for each Insert bus.
    mixer_bus_gains: [f32; MIXER_BUS_COUNT],
    /// Pan for each mixer strip and bus (-1 = left, 0 = centre, 1 = right).
    mixer_pans: [f32; MIXER_STRIP_COUNT],
    mixer_bus_pans: [f32; MIXER_BUS_COUNT],
    /// Send levels for every strip and bus (0 = off, 1 = full).
    mixer_strip_sends: [[f32; MIXER_SEND_COUNT]; MIXER_STRIP_COUNT],
    mixer_bus_sends: [[f32; MIXER_SEND_COUNT]; MIXER_BUS_COUNT],
    /// Return gain for each effect send.
    mixer_send_volumes: [f32; MIXER_SEND_COUNT],
    send_left: Vec<f32>,
    send_right: Vec<f32>,
    send_peaks: [f32; MIXER_SEND_COUNT],
    strip_left: Vec<f32>,
    strip_right: Vec<f32>,
    strip_active: [bool; MIXER_STRIP_COUNT],
    strip_fx: Vec<StripFx>,
    bus_fx: Vec<StripFx>,
    spectrum_target: Option<(bool, usize)>,
    spectrum_buffer: Vec<f32>,
    spectrum_pos: usize,
    spectrum_bands: [f32; SPECTRUM_BANDS],
    bus_left: Vec<f32>,
    bus_right: Vec<f32>,
    bus_peaks: [f32; MIXER_BUS_COUNT],
    bus_peaks_left: [f32; MIXER_BUS_COUNT],
    bus_peaks_right: [f32; MIXER_BUS_COUNT],
    channel_peaks: [f32; Synthesizer::CHANNEL_COUNT],
    drum_peaks: [f32; 128],
    strip_peaks: [f32; MIXER_STRIP_COUNT],
    strip_peaks_left: [f32; MIXER_STRIP_COUNT],
    strip_peaks_right: [f32; MIXER_STRIP_COUNT],

    effects: Option<Effects>,
}

impl Synthesizer {
    /// The number of channels.
    pub const CHANNEL_COUNT: usize = 16;
    /// The percussion channel.
    pub const PERCUSSION_CHANNEL: usize = 9;

    /// Initializes a new synthesizer using a specified SoundFont and settings.
    ///
    /// # Arguments
    ///
    /// * `sound_font` - The SoundFont instance.
    /// * `settings` - The settings for synthesis.
    pub fn new(
        sound_font: &Arc<SoundFont>,
        settings: &SynthesizerSettings,
    ) -> Result<Self, SynthesizerError> {
        settings.validate()?;

        let mut preset_lookup: HashMap<i32, usize> = HashMap::new();

        let mut min_preset_id = i32::MAX;
        let mut default_preset: usize = 0;
        for i in 0..sound_font.presets.len() {
            let preset = &sound_font.presets[i];

            // The preset ID is Int32, where the upper 16 bits represent the bank number
            // and the lower 16 bits represent the patch number.
            // This ID is used to search for presets by the combination of bank number
            // and patch number.
            let preset_id = (preset.bank_number << 16) | preset.patch_number;
            preset_lookup.insert(preset_id, i);

            // The preset with the minimum ID number will be default.
            // If the SoundFont is GM compatible, the piano will be chosen.
            if preset_id < min_preset_id {
                default_preset = i;
                min_preset_id = preset_id;
            }
        }

        let mut channels: Vec<Channel> = Vec::new();
        for i in 0..Synthesizer::CHANNEL_COUNT {
            channels.push(Channel::new(i == Synthesizer::PERCUSSION_CHANNEL));
        }

        let voices = VoiceCollection::new(settings);

        let block_left: Vec<f32> = vec![0_f32; settings.block_size];
        let block_right: Vec<f32> = vec![0_f32; settings.block_size];
        let bus_left: Vec<f32> = vec![0_f32; settings.block_size * MIXER_BUS_COUNT];
        let bus_right: Vec<f32> = vec![0_f32; settings.block_size * MIXER_BUS_COUNT];
        let send_left: Vec<f32> = vec![0_f32; settings.block_size * MIXER_SEND_COUNT];
        let send_right: Vec<f32> = vec![0_f32; settings.block_size * MIXER_SEND_COUNT];
        let strip_left: Vec<f32> = vec![0_f32; settings.block_size * MIXER_STRIP_COUNT];
        let strip_right: Vec<f32> = vec![0_f32; settings.block_size * MIXER_STRIP_COUNT];

        let inverse_block_size = 1_f32 / settings.block_size as f32;

        let block_read = settings.block_size;

        let master_volume = 0.5_f32;

        let effects = if settings.enable_reverb_and_chorus {
            Some(Effects::new(settings))
        } else {
            None
        };

        Ok(Self {
            sound_font: Arc::clone(sound_font),
            sample_rate: settings.sample_rate,
            block_size: settings.block_size,
            maximum_polyphony: settings.maximum_polyphony,
            preset_lookup,
            default_preset,
            channels,
            voices,
            block_left,
            block_right,
            inverse_block_size,
            block_read,
            master_volume,
            mixer_program_strip: [u8::MAX; 128],
            mixer_drum_strip: [u8::MAX; 128],
            mixer_gains: [1.0; MIXER_STRIP_COUNT],
            drum_tuning: [0.0; 128],
            mixer_buses: [0; MIXER_STRIP_COUNT],
            mixer_bus_gains: [1.0; MIXER_BUS_COUNT],
            mixer_pans: [0.0; MIXER_STRIP_COUNT],
            mixer_bus_pans: [0.0; MIXER_BUS_COUNT],
            mixer_strip_sends: [[0.0; MIXER_SEND_COUNT]; MIXER_STRIP_COUNT],
            mixer_bus_sends: [[0.0; MIXER_SEND_COUNT]; MIXER_BUS_COUNT],
            mixer_send_volumes: [1.0; MIXER_SEND_COUNT],
            send_left,
            send_right,
            send_peaks: [0.0; MIXER_SEND_COUNT],
            strip_left,
            strip_right,
            strip_active: [false; MIXER_STRIP_COUNT],
            strip_fx: (0..MIXER_STRIP_COUNT)
                .map(|_| StripFx::new(settings.sample_rate as f32))
                .collect(),
            bus_fx: (0..MIXER_BUS_COUNT)
                .map(|_| StripFx::new(settings.sample_rate as f32))
                .collect(),
            spectrum_target: None,
            spectrum_buffer: vec![0.0; SPECTRUM_FFT],
            spectrum_pos: 0,
            spectrum_bands: [0.0; SPECTRUM_BANDS],
            bus_left,
            bus_right,
            bus_peaks: [0.0; MIXER_BUS_COUNT],
            bus_peaks_left: [0.0; MIXER_BUS_COUNT],
            bus_peaks_right: [0.0; MIXER_BUS_COUNT],
            channel_peaks: [0.0; Self::CHANNEL_COUNT],
            drum_peaks: [0.0; 128],
            strip_peaks: [0.0; MIXER_STRIP_COUNT],
            strip_peaks_left: [0.0; MIXER_STRIP_COUNT],
            strip_peaks_right: [0.0; MIXER_STRIP_COUNT],
            effects,
        })
    }

    /// Processes a MIDI message.
    ///
    /// # Arguments
    ///
    /// * `channel` - The channel to which the message will be sent.
    /// * `command` - The type of the message.
    /// * `data1` - The first data part of the message.
    /// * `data2` - The second data part of the message.
    pub fn process_midi_message(&mut self, channel: i32, command: i32, data1: i32, data2: i32) {
        if !(0 <= channel && channel < self.channels.len() as i32) {
            return;
        }

        let channel_info = &mut self.channels[channel as usize];

        match command {
            0x80 => self.note_off(channel, data1),       // Note Off
            0x90 => self.note_on(channel, data1, data2), // Note On
            0xB0 => match data1 // Controller
            {
                0x00 => channel_info.set_bank(data2), // Bank Selection
                0x01 => channel_info.set_modulation_coarse(data2), // Modulation Coarse
                0x21 => channel_info.set_modulation_fine(data2), // Modulation Fine
                0x06 => channel_info.data_entry_coarse(data2), // Data Entry Coarse
                0x26 => channel_info.data_entry_fine(data2), // Data Entry Fine
                0x07 => channel_info.set_volume_coarse(data2), // Channel Volume Coarse
                0x27 => channel_info.set_volume_fine(data2), // Channel Volume Fine
                0x0A => channel_info.set_pan_coarse(data2), // Pan Coarse
                0x2A => channel_info.set_pan_fine(data2), // Pan Fine
                0x0B => channel_info.set_expression_coarse(data2), // Expression Coarse
                0x2B => channel_info.set_expression_fine(data2), // Expression Fine
                0x40 => channel_info.set_hold_pedal(data2), // Hold Pedal
                0x5B => channel_info.set_reverb_send(data2), // Reverb Send
                0x5D => channel_info.set_chorus_send(data2), // Chorus Send
                0x63 => channel_info.set_nrpn_coarse(data2), // NRPN Coarse
                0x62 => channel_info.set_nrpn_fine(data2), // NRPN Fine
                0x65 => channel_info.set_rpn_coarse(data2), // RPN Coarse
                0x64 => channel_info.set_rpn_fine(data2), // RPN Fine
                0x78 => self.note_off_all_channel(channel, true), // All Sound Off
                0x79 => self.reset_all_controllers_channel(channel), // Reset All Controllers
                0x7B => self.note_off_all_channel(channel, false), // All Note Off
                _ => (),
            },
            0xC0 => channel_info.set_patch(data1), // Program Change
            0xE0 => channel_info.set_pitch_bend(data1, data2), // Pitch Bend
            _ => (),
        }
    }

    /// Stops a note.
    ///
    /// # Arguments
    ///
    /// * `channel` - The channel of the note.
    /// * `key` - The key of the note.
    pub fn note_off(&mut self, channel: i32, key: i32) {
        if !(0 <= channel && channel < self.channels.len() as i32) {
            return;
        }

        for voice in self.voices.get_active_voices().iter_mut() {
            if voice.channel() == channel && voice.key() == key {
                voice.end();
            }
        }
    }

    /// Starts a note.
    ///
    /// # Arguments
    ///
    /// * `channel` - The channel of the note.
    /// * `key` - The key of the note.
    /// * `velocity` - The velocity of the note.
    pub fn note_on(&mut self, channel: i32, key: i32, velocity: i32) {
        if velocity == 0 {
            self.note_off(channel, key);
            return;
        }

        if !(0 <= channel && channel < self.channels.len() as i32) {
            return;
        }

        let channel_info = &self.channels[channel as usize];

        let preset_id = (channel_info.get_bank_number() << 16) | channel_info.get_patch_number();

        let mut preset = self.default_preset;
        match self.preset_lookup.get(&preset_id) {
            Some(value) => preset = *value,
            None => {
                // Try fallback to the GM sound set.
                // Normally, the given patch number + the bank number 0 will work.
                // For drums (bank number >= 128), it seems to be better to select the standard set (128:0).
                let gm_preset_id = if channel_info.get_bank_number() < 128 {
                    channel_info.get_patch_number()
                } else {
                    128 << 16
                };

                // If no corresponding preset was found. Use the default one...
                if let Some(value) = self.preset_lookup.get(&gm_preset_id) {
                    preset = *value
                }
            }
        }

        let preset = &self.sound_font.presets[preset];
        for preset_region in preset.regions.iter() {
            if preset_region.contains(key, velocity) {
                let instrument = &self.sound_font.instruments[preset_region.instrument];
                for instrument_region in instrument.regions.iter() {
                    if instrument_region.contains(key, velocity) {
                        let region_pair = RegionPair::new(preset_region, instrument_region);

                        if let Some(value) = self.voices.request_new(instrument_region, channel) {
                            value.start(&region_pair, channel, key, velocity);
                            if channel as usize == Self::PERCUSSION_CHANNEL {
                                value
                                    .set_pitch_offset(self.drum_tuning[key.clamp(0, 127) as usize]);
                            }
                        }
                    }
                }
            }
        }
    }

    /// Stops all the notes in the specified channel.
    ///
    /// # Arguments
    ///
    /// * `immediate` - If `true`, notes will stop immediately without the release sound.
    pub fn note_off_all(&mut self, immediate: bool) {
        if immediate {
            self.voices.clear();
        } else {
            for voice in self.voices.get_active_voices().iter_mut() {
                voice.end();
            }
        }
    }

    /// Stops all the notes in the specified channel.
    ///
    /// # Arguments
    ///
    /// * `channel` - The channel in which the notes will be stopped.
    /// * `immediate` - If `true`, notes will stop immediately without the release sound.
    pub fn note_off_all_channel(&mut self, channel: i32, immediate: bool) {
        if immediate {
            for voice in self.voices.get_active_voices().iter_mut() {
                if voice.channel() == channel {
                    voice.kill();
                }
            }
        } else {
            for voice in self.voices.get_active_voices().iter_mut() {
                if voice.channel() == channel {
                    voice.end();
                }
            }
        }
    }

    /// Resets all the controllers.
    pub fn reset_all_controllers(&mut self) {
        for channel in &mut self.channels {
            channel.reset_all_controllers();
        }
    }

    /// Resets all the controllers of the specified channel.
    ///
    /// # Arguments
    ///
    /// * `channel` - The channel to be reset.
    pub fn reset_all_controllers_channel(&mut self, channel: i32) {
        if !(0 <= channel && channel < self.channels.len() as i32) {
            return;
        }

        self.channels[channel as usize].reset_all_controllers();
    }

    /// Resets the synthesizer.
    pub fn reset(&mut self) {
        self.voices.clear();

        for channel in &mut self.channels {
            channel.reset();
        }

        if let Some(effects) = self.effects.as_mut() {
            effects.reverb.mute();
            effects.chorus.mute();
        }

        self.block_read = self.block_size;
    }

    /// Renders the waveform.
    ///
    /// # Arguments
    ///
    /// * `left` - The buffer of the left channel to store the rendered waveform.
    /// * `right` - The buffer of the right channel to store the rendered waveform.
    ///
    /// # Remarks
    ///
    /// The output buffers for the left and right must be the same length.
    pub fn render(&mut self, left: &mut [f32], right: &mut [f32]) {
        if left.len() != right.len() {
            panic!("The output buffers for the left and right must be the same length.");
        }

        let left_length = left.len();

        let mut wrote = 0;
        while wrote < left_length {
            if self.block_read == self.block_size {
                self.render_block();
                self.block_read = 0;
            }

            let src_rem = self.block_size - self.block_read;
            let dst_rem = left_length - wrote;
            let rem = cmp::min(src_rem, dst_rem);

            for t in 0..rem {
                left[wrote + t] = self.block_left[self.block_read + t];
                right[wrote + t] = self.block_right[self.block_read + t];
            }

            self.block_read += rem;
            wrote += rem;
        }
    }

    fn render_block(&mut self) {
        self.voices
            .process(&self.sound_font.wave_data, &self.channels);

        self.block_left.fill(0_f32);
        self.block_right.fill(0_f32);
        self.bus_left.fill(0_f32);
        self.bus_right.fill(0_f32);
        self.send_left.fill(0_f32);
        self.send_right.fill(0_f32);
        self.strip_left.fill(0_f32);
        self.strip_right.fill(0_f32);
        self.strip_active = [false; MIXER_STRIP_COUNT];
        let channels = &self.channels;
        let program_strip = &self.mixer_program_strip;
        let drum_strip = &self.mixer_drum_strip;
        let mixer_gains = &self.mixer_gains;

        for voice in self.voices.get_active_voices().iter_mut() {
            let channel = voice.channel().clamp(0, 15) as usize;
            let key = voice.key().clamp(0, 127) as usize;
            let strip = Self::mixer_strip(
                channels,
                program_strip,
                drum_strip,
                channel as i32,
                key as i32,
            );
            let gain = strip
                .and_then(|strip| mixer_gains.get(strip))
                .copied()
                .unwrap_or(1.0);
            let (pan_left, pan_right) = strip
                .map(|strip| pan_gains(self.mixer_pans[strip]))
                .unwrap_or((1.0, 1.0));
            let previous_gain_left = self.master_volume * voice.previous_mix_gain_left * pan_left;
            let current_gain_left = self.master_volume * voice.current_mix_gain_left * pan_left;
            let previous_gain_right =
                self.master_volume * voice.previous_mix_gain_right * pan_right;
            let current_gain_right = self.master_volume * voice.current_mix_gain_right * pan_right;
            match strip {
                Some(strip) if strip < MIXER_STRIP_COUNT => {
                    let offset = strip * self.block_size;
                    let end = offset + self.block_size;
                    Synthesizer::write_block(
                        previous_gain_left,
                        current_gain_left,
                        voice.block(),
                        &mut self.strip_left[offset..end],
                        self.inverse_block_size,
                    );
                    Synthesizer::write_block(
                        previous_gain_right,
                        current_gain_right,
                        voice.block(),
                        &mut self.strip_right[offset..end],
                        self.inverse_block_size,
                    );
                    self.strip_active[strip] = true;
                }
                _ => {
                    Synthesizer::write_block(
                        previous_gain_left,
                        current_gain_left,
                        voice.block(),
                        &mut self.block_left[..],
                        self.inverse_block_size,
                    );
                    Synthesizer::write_block(
                        previous_gain_right,
                        current_gain_right,
                        voice.block(),
                        &mut self.block_right[..],
                        self.inverse_block_size,
                    );
                }
            }

            if strip.is_some() {
                let block_peak = voice
                    .block()
                    .iter()
                    .fold(0.0_f32, |peak, sample| peak.max(sample.abs()));
                let mix_peak = voice
                    .previous_mix_gain_left
                    .abs()
                    .max(voice.current_mix_gain_left.abs())
                    .max(voice.previous_mix_gain_right.abs())
                    .max(voice.current_mix_gain_right.abs());
                let peak = (block_peak * mix_peak * gain * self.master_volume).clamp(0.0, 8.0);
                self.channel_peaks[channel] = self.channel_peaks[channel].max(peak);
                if channel == Self::PERCUSSION_CHANNEL {
                    self.drum_peaks[key] = self.drum_peaks[key].max(peak);
                }
            }
        }

        // Fader, insert effects, bus routing and effect sends per strip.
        let spectrum_target = self.spectrum_target;
        let mut spectrum_ready = false;
        for strip in 0..MIXER_STRIP_COUNT {
            let is_spectrum_target = spectrum_target == Some((false, strip));
            if !self.strip_active[strip] {
                // Keep feeding silence to the analyser so the bars decay when a
                // short note finishes instead of freezing at its last level.
                if is_spectrum_target {
                    for _ in 0..self.block_size {
                        self.spectrum_buffer[self.spectrum_pos] = 0.0;
                        self.spectrum_pos += 1;
                        if self.spectrum_pos == SPECTRUM_FFT {
                            self.spectrum_pos = 0;
                            spectrum_ready = true;
                        }
                    }
                }
                continue;
            }
            let offset = strip * self.block_size;
            let end = offset + self.block_size;
            let gain = self.mixer_gains[strip];
            let bus = self.mixer_buses[strip];
            let levels = self.mixer_strip_sends[strip];
            let left = &mut self.strip_left[offset..end];
            let right = &mut self.strip_right[offset..end];
            for index in 0..self.block_size {
                left[index] *= gain;
                right[index] *= gain;
            }
            self.strip_fx[strip].process(left, right);
            let mut peak = 0.0_f32;
            let mut peak_left = 0.0_f32;
            let mut peak_right = 0.0_f32;
            for index in 0..self.block_size {
                let l = left[index];
                let r = right[index];
                if spectrum_target == Some((false, strip)) {
                    self.spectrum_buffer[self.spectrum_pos] = (l + r) * 0.5;
                    self.spectrum_pos += 1;
                    if self.spectrum_pos == SPECTRUM_FFT {
                        self.spectrum_pos = 0;
                        spectrum_ready = true;
                    }
                }
                peak = peak.max(l.abs()).max(r.abs());
                peak_left = peak_left.max(l.abs());
                peak_right = peak_right.max(r.abs());
                if (1..=MIXER_BUS_COUNT as u8).contains(&bus) {
                    let bus_offset = (bus as usize - 1) * self.block_size;
                    self.bus_left[bus_offset + index] += l;
                    self.bus_right[bus_offset + index] += r;
                } else {
                    self.block_left[index] += l;
                    self.block_right[index] += r;
                }
                for (send, level) in levels.iter().enumerate() {
                    if *level > 0.0 {
                        let send_offset = send * self.block_size;
                        self.send_left[send_offset + index] += l * *level;
                        self.send_right[send_offset + index] += r * *level;
                    }
                }
            }
            self.strip_peaks[strip] = self.strip_peaks[strip].max(peak);
            self.strip_peaks_left[strip] = self.strip_peaks_left[strip].max(peak_left);
            self.strip_peaks_right[strip] = self.strip_peaks_right[strip].max(peak_right);
        }
        if spectrum_ready {
            compute_spectrum(
                &self.spectrum_buffer,
                &mut self.spectrum_bands,
                self.sample_rate,
            );
        }

        let mut bus_spectrum_ready = false;
        for bus in 0..MIXER_BUS_COUNT {
            let offset = bus * self.block_size;
            let end = offset + self.block_size;
            self.bus_fx[bus].process(
                &mut self.bus_left[offset..end],
                &mut self.bus_right[offset..end],
            );
            let gain = self.mixer_bus_gains[bus];
            let (pan_left, pan_right) = pan_gains(self.mixer_bus_pans[bus]);
            let mut peak = 0.0_f32;
            let mut peak_left = 0.0_f32;
            let mut peak_right = 0.0_f32;
            for index in 0..self.block_size {
                let left = self.bus_left[offset + index] * gain * pan_left;
                let right = self.bus_right[offset + index] * gain * pan_right;
                if spectrum_target == Some((true, bus)) {
                    self.spectrum_buffer[self.spectrum_pos] = (left + right) * 0.5;
                    self.spectrum_pos += 1;
                    if self.spectrum_pos == SPECTRUM_FFT {
                        self.spectrum_pos = 0;
                        bus_spectrum_ready = true;
                    }
                }
                self.bus_left[offset + index] = left;
                self.bus_right[offset + index] = right;
                peak = peak.max(left.abs()).max(right.abs());
                peak_left = peak_left.max(left.abs());
                peak_right = peak_right.max(right.abs());
                self.block_left[index] += left;
                self.block_right[index] += right;
            }
            self.bus_peaks[bus] = self.bus_peaks[bus].max(peak);
            self.bus_peaks_left[bus] = self.bus_peaks_left[bus].max(peak_left);
            self.bus_peaks_right[bus] = self.bus_peaks_right[bus].max(peak_right);

            // Buses feed the effect sends post-fader and post-pan.
            let levels = self.mixer_bus_sends[bus];
            for (send, level) in levels.iter().enumerate() {
                if *level <= 0.0 {
                    continue;
                }
                let send_offset = send * self.block_size;
                for index in 0..self.block_size {
                    self.send_left[send_offset + index] += self.bus_left[offset + index] * *level;
                    self.send_right[send_offset + index] += self.bus_right[offset + index] * *level;
                }
            }
        }

        if bus_spectrum_ready {
            compute_spectrum(
                &self.spectrum_buffer,
                &mut self.spectrum_bands,
                self.sample_rate,
            );
        }

        // Effect return buses: send signals pass through the send fader and
        // are summed into the master mix. The effect processors will sit here.
        for send in 0..MIXER_SEND_COUNT {
            let offset = send * self.block_size;
            let gain = self.mixer_send_volumes[send];
            let mut peak = 0.0_f32;
            for index in 0..self.block_size {
                let left = self.send_left[offset + index] * gain;
                let right = self.send_right[offset + index] * gain;
                peak = peak.max(left.abs()).max(right.abs());
                self.block_left[index] += left;
                self.block_right[index] += right;
            }
            self.send_peaks[send] = self.send_peaks[send].max(peak);
        }

        if let Some(effects) = self.effects.as_mut() {
            let chorus = &mut effects.chorus;
            let chorus_input_left = &mut effects.chorus_input_left[..];
            let chorus_input_right = &mut effects.chorus_input_right[..];
            let chorus_output_left = &mut effects.chorus_output_left[..];
            let chorus_output_right = &mut effects.chorus_output_right[..];
            chorus_input_left.fill(0_f32);
            chorus_input_right.fill(0_f32);
            for voice in self.voices.get_active_voices().iter_mut() {
                let strip = Self::mixer_strip(
                    channels,
                    program_strip,
                    drum_strip,
                    voice.channel(),
                    voice.key(),
                );
                let gain = strip
                    .and_then(|strip| mixer_gains.get(strip))
                    .copied()
                    .unwrap_or(1.0);
                let bus_gain = strip
                    .map(|strip| self.mixer_buses.get(strip).copied().unwrap_or(0))
                    .filter(|bus| *bus >= 1)
                    .and_then(|bus| self.mixer_bus_gains.get(bus as usize - 1).copied())
                    .unwrap_or(1.0);
                let previous_gain_left =
                    voice.previous_chorus_send * voice.previous_mix_gain_left * gain * bus_gain;
                let current_gain_left =
                    voice.current_chorus_send * voice.current_mix_gain_left * gain * bus_gain;
                Synthesizer::write_block(
                    previous_gain_left,
                    current_gain_left,
                    voice.block(),
                    chorus_input_left,
                    self.inverse_block_size,
                );
                let previous_gain_right =
                    voice.previous_chorus_send * voice.previous_mix_gain_right * gain * bus_gain;
                let current_gain_right =
                    voice.current_chorus_send * voice.current_mix_gain_right * gain * bus_gain;
                Synthesizer::write_block(
                    previous_gain_right,
                    current_gain_right,
                    voice.block(),
                    chorus_input_right,
                    self.inverse_block_size,
                );
            }
            chorus.process(
                chorus_input_left,
                chorus_input_right,
                chorus_output_left,
                chorus_output_right,
            );
            ArrayMath::multiply_add(
                self.master_volume,
                chorus_output_left,
                &mut self.block_left[..],
            );
            ArrayMath::multiply_add(
                self.master_volume,
                chorus_output_right,
                &mut self.block_right[..],
            );

            let reverb = &mut effects.reverb;
            let reverb_input = &mut effects.reverb_input[..];
            let reverb_output_left = &mut effects.reverb_output_left[..];
            let reverb_output_right = &mut effects.reverb_output_right[..];
            reverb_input.fill(0_f32);
            for voice in self.voices.get_active_voices().iter_mut() {
                let strip = Self::mixer_strip(
                    channels,
                    program_strip,
                    drum_strip,
                    voice.channel(),
                    voice.key(),
                );
                let gain = strip
                    .and_then(|strip| mixer_gains.get(strip))
                    .copied()
                    .unwrap_or(1.0);
                let bus_gain = strip
                    .map(|strip| self.mixer_buses.get(strip).copied().unwrap_or(0))
                    .filter(|bus| *bus >= 1)
                    .and_then(|bus| self.mixer_bus_gains.get(bus as usize - 1).copied())
                    .unwrap_or(1.0);
                let previous_gain = reverb.get_input_gain()
                    * voice.previous_reverb_send
                    * (voice.previous_mix_gain_left + voice.previous_mix_gain_right)
                    * gain
                    * bus_gain;
                let current_gain = reverb.get_input_gain()
                    * voice.current_reverb_send
                    * (voice.current_mix_gain_left + voice.current_mix_gain_right)
                    * gain
                    * bus_gain;
                Synthesizer::write_block(
                    previous_gain,
                    current_gain,
                    voice.block(),
                    &mut reverb_input[..],
                    self.inverse_block_size,
                );
            }

            reverb.process(reverb_input, reverb_output_left, reverb_output_right);
            ArrayMath::multiply_add(
                self.master_volume,
                reverb_output_left,
                &mut self.block_left[..],
            );
            ArrayMath::multiply_add(
                self.master_volume,
                reverb_output_right,
                &mut self.block_right[..],
            );
        }
    }

    fn write_block(
        previous_gain: f32,
        current_gain: f32,
        source: &[f32],
        destination: &mut [f32],
        inverse_block_size: f32,
    ) {
        if SoundFontMath::max(previous_gain, current_gain) < SoundFontMath::NON_AUDIBLE {
            return;
        }

        if (current_gain - previous_gain).abs() < 1.0E-3_f32 {
            ArrayMath::multiply_add(current_gain, source, destination);
        } else {
            let step = inverse_block_size * (current_gain - previous_gain);
            ArrayMath::multiply_add_slope(previous_gain, step, source, destination);
        }
    }

    /// Gets the SoundFont used as the audio source.
    pub fn get_sound_font(&self) -> &SoundFont {
        &self.sound_font
    }

    /// Gets the sample rate for synthesis.
    pub fn get_sample_rate(&self) -> i32 {
        self.sample_rate
    }

    /// Gets the block size for rendering waveform.
    pub fn get_block_size(&self) -> usize {
        self.block_size
    }

    /// Gets the number of maximum polyphony.
    pub fn get_maximum_polyphony(&self) -> usize {
        self.maximum_polyphony
    }

    /// Gets the value indicating whether reverb and chorus are enabled.
    pub fn get_enable_reverb_and_chorus(&self) -> bool {
        self.effects.is_some()
    }

    /// Gets the master volume.
    pub fn get_master_volume(&self) -> f32 {
        self.master_volume
    }

    /// Sets the master volume.
    ///
    /// # Arguments
    ///
    /// * `value` - The new value of the master volume.
    pub fn set_master_volume(&mut self, value: f32) {
        self.master_volume = value;
    }

    /// Sets the program/note to mixer-strip mapping used by [`Self::set_mixer_gains`].
    pub fn set_mixer_map(&mut self, program_strip: &[u8; 128], drum_strip: &[u8; 128]) {
        self.mixer_program_strip = *program_strip;
        self.mixer_drum_strip = *drum_strip;
    }

    /// Sets the linear gain for each mixer strip (missing entries default to 1.0).
    pub fn set_mixer_gains(&mut self, gains: &[f32]) {
        for (index, slot) in self.mixer_gains.iter_mut().enumerate() {
            *slot = gains.get(index).copied().unwrap_or(1.0).clamp(0.0, 2.0);
        }
    }

    /// Sets the per-note drum detune in semitones (0 = no change).
    pub fn set_drum_tuning(&mut self, tuning: &[f32; 128]) {
        self.drum_tuning = *tuning;
    }

    /// Sets the Insert bus routing (0 = Master, 1..=8 = bus) and bus gains.
    pub fn set_mixer_buses(&mut self, routes: &[u8], gains: &[f32; MIXER_BUS_COUNT]) {
        self.mixer_buses = [0; MIXER_STRIP_COUNT];
        for (slot, route) in self.mixer_buses.iter_mut().zip(routes.iter()) {
            *slot = (*route).min(MIXER_BUS_COUNT as u8);
        }
        for (slot, gain) in self.mixer_bus_gains.iter_mut().zip(gains.iter()) {
            *slot = gain.clamp(0.0, 4.0);
        }
    }

    /// Sets the pan for every mixer strip and Insert bus
    /// (-1 = left, 0 = centre, 1 = right).
    pub fn set_mixer_pans(&mut self, strips: &[f32], buses: &[f32]) {
        for (index, slot) in self.mixer_pans.iter_mut().enumerate() {
            *slot = strips.get(index).copied().unwrap_or(0.0).clamp(-1.0, 1.0);
        }
        for (index, slot) in self.mixer_bus_pans.iter_mut().enumerate() {
            *slot = buses.get(index).copied().unwrap_or(0.0).clamp(-1.0, 1.0);
        }
    }

    /// Sets the send levels for every strip/bus and the return gain of each
    /// effect send. Levels are linear (0 = off, 1 = full).
    pub fn set_mixer_sends(
        &mut self,
        strip_levels: &[[f32; MIXER_SEND_COUNT]],
        bus_levels: &[[f32; MIXER_SEND_COUNT]],
        volumes: &[f32; MIXER_SEND_COUNT],
    ) {
        for slot in &mut self.mixer_strip_sends {
            *slot = [0.0; MIXER_SEND_COUNT];
        }
        for (slot, levels) in self.mixer_strip_sends.iter_mut().zip(strip_levels.iter()) {
            for (dst, src) in slot.iter_mut().zip(levels.iter()) {
                *dst = src.clamp(0.0, 2.0);
            }
        }
        for (slot, levels) in self.mixer_bus_sends.iter_mut().zip(bus_levels.iter()) {
            for (dst, src) in slot.iter_mut().zip(levels.iter()) {
                *dst = src.clamp(0.0, 2.0);
            }
        }
        for (slot, volume) in self.mixer_send_volumes.iter_mut().zip(volumes.iter()) {
            *slot = volume.clamp(0.0, 4.0);
        }
    }

    /// Sets the insert effects for one mixer strip.
    pub fn set_strip_fx(&mut self, strip: usize, settings: &StripFxSettings) {
        if let Some(fx) = self.strip_fx.get_mut(strip) {
            fx.set_settings(*settings);
        }
    }

    /// Replaces the VST2 insert chain of one mixer strip.
    pub fn set_strip_plugins(&mut self, strip: usize, plugins: Vec<Arc<dyn InsertPlugin>>) {
        for plugin in &plugins {
            plugin.prepare(self.sample_rate as f32, self.block_size);
        }
        if let Some(fx) = self.strip_fx.get_mut(strip) {
            fx.plugins = plugins;
        }
    }

    /// Replaces the VST2 insert chain of one Insert bus.
    pub fn set_bus_plugins(&mut self, bus: usize, plugins: Vec<Arc<dyn InsertPlugin>>) {
        for plugin in &plugins {
            plugin.prepare(self.sample_rate as f32, self.block_size);
        }
        if let Some(fx) = self.bus_fx.get_mut(bus) {
            fx.plugins = plugins;
        }
    }

    /// Sets the insert effects for one Insert bus.
    pub fn set_bus_fx(&mut self, bus: usize, settings: &StripFxSettings) {
        if let Some(fx) = self.bus_fx.get_mut(bus) {
            fx.set_settings(*settings);
        }
    }

    /// Chooses the strip whose output feeds the spectrum tap.
    pub fn set_spectrum_target(&mut self, target: Option<(bool, usize)>) {
        if self.spectrum_target != target {
            self.spectrum_target = target;
            self.spectrum_pos = 0;
            self.spectrum_bands = [0.0; SPECTRUM_BANDS];
        }
    }

    /// Takes the peak levels accumulated since the previous call and resets them.
    pub fn take_mixer_peaks(&mut self) -> MixerPeaks {
        let peaks = MixerPeaks {
            channels: self.channel_peaks,
            drum_keys: self.drum_peaks,
            strips: self.strip_peaks,
            strip_left: self.strip_peaks_left,
            strip_right: self.strip_peaks_right,
            buses: self.bus_peaks,
            bus_left: self.bus_peaks_left,
            bus_right: self.bus_peaks_right,
            sends: self.send_peaks,
            spectrum: self.spectrum_bands,
        };
        self.channel_peaks = [0.0; Self::CHANNEL_COUNT];
        self.drum_peaks = [0.0; 128];
        self.strip_peaks = [0.0; MIXER_STRIP_COUNT];
        self.strip_peaks_left = [0.0; MIXER_STRIP_COUNT];
        self.strip_peaks_right = [0.0; MIXER_STRIP_COUNT];
        self.bus_peaks = [0.0; MIXER_BUS_COUNT];
        self.bus_peaks_left = [0.0; MIXER_BUS_COUNT];
        self.bus_peaks_right = [0.0; MIXER_BUS_COUNT];
        self.send_peaks = [0.0; MIXER_SEND_COUNT];
        peaks
    }

    fn mixer_strip(
        channels: &[Channel],
        program_strip: &[u8; 128],
        drum_strip: &[u8; 128],
        channel: i32,
        key: i32,
    ) -> Option<usize> {
        if channel as usize == Self::PERCUSSION_CHANNEL {
            let note = key.clamp(0, 127) as usize;
            let strip = drum_strip[note];
            (strip != u8::MAX).then_some(strip as usize)
        } else if let Some(info) = channels.get(channel as usize) {
            let program = info.get_patch_number().clamp(0, 127) as usize;
            let strip = program_strip[program];
            (strip != u8::MAX).then_some(strip as usize)
        } else {
            None
        }
    }
}

#[derive(Debug)]
struct Effects {
    reverb: Reverb,
    reverb_input: Vec<f32>,
    reverb_output_left: Vec<f32>,
    reverb_output_right: Vec<f32>,

    chorus: Chorus,
    chorus_input_left: Vec<f32>,
    chorus_input_right: Vec<f32>,
    chorus_output_left: Vec<f32>,
    chorus_output_right: Vec<f32>,
}

impl Effects {
    fn new(settings: &SynthesizerSettings) -> Effects {
        Self {
            reverb: Reverb::new(settings.sample_rate),
            reverb_input: vec![0_f32; settings.block_size],
            reverb_output_left: vec![0_f32; settings.block_size],
            reverb_output_right: vec![0_f32; settings.block_size],
            chorus: Chorus::new(settings.sample_rate, 0.002, 0.0019, 0.4),
            chorus_input_left: vec![0_f32; settings.block_size],
            chorus_input_right: vec![0_f32; settings.block_size],
            chorus_output_left: vec![0_f32; settings.block_size],
            chorus_output_right: vec![0_f32; settings.block_size],
        }
    }
}
