#![allow(dead_code)]

use std::io::Read;

use crate::binary_reader::BinaryReader;
use crate::error::SoundFontError;
use crate::four_cc::FourCC;
use crate::instrument::Instrument;
use crate::preset::Preset;
use crate::sample_header::SampleHeader;
use crate::soundfont_info::SoundFontInfo;
use crate::soundfont_parameters::SoundFontParameters;
use crate::soundfont_sampledata::SoundFontSampleData;

/// Measured SoundFont preset characteristics used by Auto Mix.
#[derive(Clone, Copy, Debug, Default)]
pub struct SoundFontPresetStats {
    pub bank: i32,
    pub program: i32,
    pub peak: f32,
    pub rms: f32,
    pub low: f32,
    pub mid: f32,
    pub high: f32,
}

/// Measured SoundFont drum-key characteristics used by Auto Mix.
#[derive(Clone, Copy, Debug, Default)]
pub struct SoundFontDrumStats {
    pub peak: f32,
    pub rms: f32,
    pub low: f32,
    pub mid: f32,
    pub high: f32,
}

/// Result of analyzing a SoundFont on demand (outside the audio callback).
#[derive(Clone, Debug, Default)]
pub struct SoundFontAnalysis {
    pub presets: Vec<SoundFontPresetStats>,
    /// One entry per MIDI drum key (0..128).
    pub drums: Vec<SoundFontDrumStats>,
}

/// Reperesents a SoundFont.
#[derive(Debug)]
#[non_exhaustive]
pub struct SoundFont {
    pub(crate) info: SoundFontInfo,
    pub(crate) bits_per_sample: i32,
    pub(crate) wave_data: Vec<i16>,
    pub(crate) sample_headers: Vec<SampleHeader>,
    pub(crate) presets: Vec<Preset>,
    pub(crate) instruments: Vec<Instrument>,
    /// Auto Balance gain for each preset (indexed like `presets`).
    pub(crate) balance_presets: Vec<f32>,
    /// Auto Balance gain for each percussion key.
    pub(crate) balance_drums: [f32; 128],
}

impl SoundFont {
    /// Loads a SoundFont from the stream.
    ///
    /// # Arguments
    ///
    /// * `reader` - The data stream used to load the SoundFont.
    pub fn new<R: Read>(reader: &mut R) -> Result<Self, SoundFontError> {
        let chunk_id = BinaryReader::read_four_cc(reader)?;
        if chunk_id != b"RIFF" {
            return Err(SoundFontError::RiffChunkNotFound);
        }

        let _size = BinaryReader::read_i32(reader)?;

        let form_type = BinaryReader::read_four_cc(reader)?;
        if form_type != b"sfbk" {
            return Err(SoundFontError::InvalidRiffChunkType {
                expected: FourCC::from_bytes(*b"sfbk"),
                actual: form_type,
            });
        }

        let info = SoundFontInfo::new(reader)?;
        let mut sample_data = SoundFontSampleData::new(reader)?;
        let parameters = SoundFontParameters::new(reader, &mut sample_data)?;

        let mut sound_font = Self {
            info,
            bits_per_sample: sample_data.bits_per_sample,
            wave_data: sample_data.wave_data,
            sample_headers: parameters.sample_headers,
            presets: parameters.presets,
            instruments: parameters.instruments,
            balance_presets: Vec::new(),
            balance_drums: [1_f32; 128],
        };

        sound_font.sanity_check()?;
        sound_font.compute_balance();

        Ok(sound_font)
    }

    /// Measure each preset and drum key so Auto Balance can bring them to a
    /// common peak. Runs once, on the loader thread.
    fn compute_balance(&mut self) {
        let mut instrument_peak = vec![0_f32; self.instruments.len()];
        let workers = std::thread::available_parallelism()
            .map(|count| count.get())
            .unwrap_or(1)
            .clamp(1, 8)
            .min(self.instruments.len().max(1));
        let chunk = self.instruments.len().div_ceil(workers).max(1);
        let instruments = &self.instruments;
        let wave_data = &self.wave_data;
        std::thread::scope(|scope| {
            for (instrument_chunk, peak_chunk) in instruments
                .chunks(chunk)
                .zip(instrument_peak.chunks_mut(chunk))
            {
                scope.spawn(move || {
                    for (instrument, slot) in instrument_chunk.iter().zip(peak_chunk.iter_mut()) {
                        let mut peak = 0_f32;
                        for region in &instrument.regions {
                            let start = region.get_sample_start().max(0) as usize;
                            let end =
                                (region.get_sample_end().max(0) as usize).min(wave_data.len());
                            if start >= end {
                                continue;
                            }
                            // Find the integer peak first and convert once.
                            // Dividing per sample made large SoundFonts take
                            // seconds to load for no audible benefit.
                            let mut raw_peak = 0_u16;
                            for sample in &wave_data[start..end] {
                                raw_peak = raw_peak.max(sample.unsigned_abs());
                            }
                            peak = peak.max(f32::from(raw_peak) / 32768.0);
                        }
                        *slot = peak;
                    }
                });
            }
        });

        self.balance_presets = self
            .presets
            .iter()
            .map(|preset| {
                let mut peak = 0_f32;
                for region in &preset.regions {
                    if let Some(value) = instrument_peak.get(region.instrument) {
                        peak = peak.max(*value);
                    }
                }
                balance_gain(peak)
            })
            .collect();

        self.balance_drums = [1_f32; 128];
        for key in 0..128_usize {
            let key_index = key as i32;
            let mut peak = 0_f32;
            for preset in &self.presets {
                if preset.bank_number < 128 {
                    continue;
                }
                for region in &preset.regions {
                    if key_index < region.get_key_range_start()
                        || key_index > region.get_key_range_end()
                    {
                        continue;
                    }
                    if let Some(value) = instrument_peak.get(region.instrument) {
                        peak = peak.max(*value);
                    }
                }
            }
            self.balance_drums[key] = balance_gain(peak);
        }
    }

    fn sanity_check(&self) -> Result<(), SoundFontError> {
        // https://github.com/sinshu/rustysynth/issues/22
        // https://github.com/sinshu/rustysynth/issues/33
        // https://github.com/sinshu/rustysynth/pull/51
        for instrument in &self.instruments {
            for region in &instrument.regions {
                let start = region.get_sample_start();
                let end = region.get_sample_end();
                let start_loop = region.get_sample_start_loop();
                let end_loop = region.get_sample_end_loop();
                // let loop_mode = region.get_sample_modes();

                if start < 0
                    || start_loop < 0
                    || end as usize >= self.wave_data.len()
                    || end_loop as usize >= self.wave_data.len()
                    || end <= start
                // An invalid loop range no longer rejects the whole file.
                // The oscillator plays such a region once without looping.
                // https://github.com/sinshu/rustysynth/issues/55
                // || (loop_mode != LoopMode::NoLoop && start_loop >= end_loop)
                {
                    return Err(SoundFontError::SanityCheckFailed);
                }
            }
        }

        Ok(())
    }

    /// Gets the information of the SoundFont.
    pub fn get_info(&self) -> &SoundFontInfo {
        &self.info
    }

    /// Gets the bits per sample of the sample data.
    pub fn get_bits_per_sample(&self) -> i32 {
        self.bits_per_sample
    }

    /// Gets the sample data.
    pub fn get_wave_data(&self) -> &[i16] {
        &self.wave_data[..]
    }

    /// Gets the samples of the SoundFont.
    pub fn get_sample_headers(&self) -> &[SampleHeader] {
        &self.sample_headers[..]
    }

    /// Gets the presets of the SoundFont.
    pub fn get_presets(&self) -> &[Preset] {
        &self.presets[..]
    }

    /// Gets the instruments of the SoundFont.
    pub fn get_instruments(&self) -> &[Instrument] {
        &self.instruments[..]
    }

    /// Measures every instrument once and aggregates per-preset and per-drum
    /// peak/RMS plus a rough low/mid/high spectral balance. This runs on the
    /// caller's thread (Auto Mix runs it on a worker), never on the audio
    /// callback.
    pub fn analyze(&self) -> SoundFontAnalysis {
        #[derive(Clone, Copy, Default)]
        struct InstrumentStats {
            peak: f32,
            rms: f32,
            low: f32,
            mid: f32,
            high: f32,
        }
        let mut instrument_stats = vec![InstrumentStats::default(); self.instruments.len()];
        let workers = std::thread::available_parallelism()
            .map(|count| count.get())
            .unwrap_or(1)
            .clamp(1, 8)
            .min(self.instruments.len().max(1));
        let chunk = self.instruments.len().div_ceil(workers).max(1);
        let instruments = &self.instruments;
        let wave_data = &self.wave_data;
        std::thread::scope(|scope| {
            for (instrument_chunk, stats_chunk) in instruments
                .chunks(chunk)
                .zip(instrument_stats.chunks_mut(chunk))
            {
                scope.spawn(move || {
                    for (instrument, slot) in instrument_chunk.iter().zip(stats_chunk.iter_mut()) {
                        let mut peak = 0.0_f32;
                        let mut rms = 0.0_f32;
                        let mut low_acc = 0.0_f64;
                        let mut mid_acc = 0.0_f64;
                        let mut high_acc = 0.0_f64;
                        let mut weight_acc = 0.0_f64;
                        for region in &instrument.regions {
                            let start = region.get_sample_start().max(0) as usize;
                            let end =
                                region.get_sample_end().max(0).min(wave_data.len() as i32) as usize;
                            if start >= end {
                                continue;
                            }
                            let samples = &wave_data[start..end];
                            let mut sum_sq = 0.0_f64;
                            let mut crossings = 0_u64;
                            let mut previous = samples[0];
                            for &raw in samples {
                                let value = f32::from(raw) / 32768.0;
                                peak = peak.max(value.abs());
                                sum_sq += (value as f64) * (value as f64);
                                if (raw >= 0) != (previous >= 0) {
                                    crossings += 1;
                                }
                                previous = raw;
                            }
                            let count = samples.len().max(1) as f64;
                            let region_rms = (sum_sq / count).sqrt() as f32;
                            let sample_rate = f64::from(region.sample_sample_rate.max(1));
                            let zcr_hz = crossings as f64 * sample_rate / (2.0 * count);
                            let t = if zcr_hz > 60.0 {
                                ((zcr_hz / 60.0).log2() / (8000.0_f64 / 60.0).log2())
                                    .clamp(0.0, 1.0)
                            } else {
                                0.0
                            };
                            let low = (1.0 - t) * (1.0 - t);
                            let high = t * t;
                            let mid = (1.0 - low - high).max(0.0);
                            let weight = count * f64::from(region_rms.max(1e-4));
                            rms = rms.max(region_rms);
                            low_acc += low * weight;
                            mid_acc += mid * weight;
                            high_acc += high * weight;
                            weight_acc += weight;
                        }
                        if weight_acc > 0.0 {
                            low_acc /= weight_acc;
                            mid_acc /= weight_acc;
                            high_acc /= weight_acc;
                        }
                        *slot = InstrumentStats {
                            peak,
                            rms,
                            low: low_acc as f32,
                            mid: mid_acc as f32,
                            high: high_acc as f32,
                        };
                    }
                });
            }
        });

        let mut presets = Vec::with_capacity(self.presets.len());
        for preset in &self.presets {
            let mut peak = 0.0_f32;
            let mut rms = 0.0_f32;
            let mut low_acc = 0.0_f64;
            let mut mid_acc = 0.0_f64;
            let mut high_acc = 0.0_f64;
            let mut weight_acc = 0.0_f64;
            for region in &preset.regions {
                let Some(stats) = instrument_stats.get(region.get_instrument_id()) else {
                    continue;
                };
                if stats.peak <= 0.0 {
                    continue;
                }
                let weight = f64::from(stats.rms.max(1e-4));
                peak = peak.max(stats.peak);
                rms = rms.max(stats.rms);
                low_acc += f64::from(stats.low) * weight;
                mid_acc += f64::from(stats.mid) * weight;
                high_acc += f64::from(stats.high) * weight;
                weight_acc += weight;
            }
            if weight_acc > 0.0 {
                low_acc /= weight_acc;
                mid_acc /= weight_acc;
                high_acc /= weight_acc;
            }
            presets.push(SoundFontPresetStats {
                bank: preset.get_bank_number(),
                program: preset.get_patch_number(),
                peak,
                rms,
                low: low_acc as f32,
                mid: mid_acc as f32,
                high: high_acc as f32,
            });
        }

        let mut drums = vec![SoundFontDrumStats::default(); 128];
        for (key, slot) in drums.iter_mut().enumerate() {
            let key_i = key as i32;
            let mut peak = 0.0_f32;
            let mut rms = 0.0_f32;
            let mut low_acc = 0.0_f64;
            let mut mid_acc = 0.0_f64;
            let mut high_acc = 0.0_f64;
            let mut weight_acc = 0.0_f64;
            for preset in &self.presets {
                if preset.get_bank_number() < 128 {
                    continue;
                }
                for region in &preset.regions {
                    if key_i < region.get_key_range_start() || key_i > region.get_key_range_end() {
                        continue;
                    }
                    let Some(stats) = instrument_stats.get(region.get_instrument_id()) else {
                        continue;
                    };
                    if stats.peak <= 0.0 {
                        continue;
                    }
                    let weight = f64::from(stats.rms.max(1e-4));
                    peak = peak.max(stats.peak);
                    rms = rms.max(stats.rms);
                    low_acc += f64::from(stats.low) * weight;
                    mid_acc += f64::from(stats.mid) * weight;
                    high_acc += f64::from(stats.high) * weight;
                    weight_acc += weight;
                }
            }
            if weight_acc > 0.0 {
                low_acc /= weight_acc;
                mid_acc /= weight_acc;
                high_acc /= weight_acc;
            }
            *slot = SoundFontDrumStats {
                peak,
                rms,
                low: low_acc as f32,
                mid: mid_acc as f32,
                high: high_acc as f32,
            };
        }

        SoundFontAnalysis { presets, drums }
    }
}

/// Gain that brings a preset or drum peak to -3 dBFS. Boosts are capped at
/// +12 dB and cuts at -26 dB so the balance never goes wild.
fn balance_gain(peak: f32) -> f32 {
    const TARGET: f32 = 0.707_945_8;
    if !(peak > 0.000_1) {
        return 1.0;
    }
    (TARGET / peak).clamp(0.05, 4.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::{fs::File, path::PathBuf};

    fn samples_dir_path() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("samples")
    }

    #[test]
    fn test_load_reject_sf3() {
        let path = samples_dir_path().join("dummy.sf3");
        let mut file = File::open(&path).unwrap();
        assert!(matches!(
            SoundFont::new(&mut file),
            Err(SoundFontError::UnsupportedSampleFormat)
        ));
    }

    // smpl sub-chunk exists, but is zero-length.
    #[test]
    fn test_load_empty_samples() {
        let path = samples_dir_path().join("test_empty_samples.sf2");
        let mut file = File::open(&path).unwrap();
        assert!(matches!(
            SoundFont::new(&mut file),
            Err(SoundFontError::SampleDataNotFound)
        ));
    }
}
