#![allow(dead_code)]

use std::cmp;
use std::collections::HashMap;
use std::sync::Arc;

use crate::array_math::ArrayMath;
use crate::channel::Channel;
use crate::chorus::Chorus;
use crate::delay::StereoDelay;
use crate::error::SynthesizerError;
use crate::region_pair::RegionPair;
use crate::reverb::Reverb;
use crate::send_fx::{SendFx, SendFxSettings};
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
pub const MIXER_BUS_COUNT: usize = 12;

/// Number of effect sends.
pub const MIXER_SEND_COUNT: usize = 4;

/// Number of routable hardware output line groups (master excluded).
pub const MIXER_OUTPUT_LINES: usize = 8;

/// Number of mono channels in each direct output line group (7.1 surround:
/// FL, FR, FC, LFE/SW, RL, RR, SL, SR).
pub const MIXER_OUTPUT_CHANNELS: usize = 8;

/// Channel strip that receives the metronome notes. It sits right after the
/// song strips; keep it in sync with `MIXER_STRIPS` in the player.
pub const MIXER_METRONOME_STRIP: usize = 37;

/// Channel strip that receives the MKG full-mix Ogg audio. It sits right
/// after the metronome strip.
pub const MIXER_MKG_STRIP: usize = 38;

/// Channel strip that receives decoded MP3 audio.
pub const MIXER_MP3_STRIP: usize = 39;

/// Channel strip that receives one-shot sound effects.
pub const MIXER_SFX_STRIP: usize = 40;

/// Channel strip that receives decoded MP4 audio. It is appended after
/// the GTMID layers so every historical strip index stays unchanged; the
/// player's mixer displays it after the MP3 strip.
pub const MIXER_MP4_STRIP: usize = 60;

/// First channel strip used by the 16 VSTi instruments.
pub const MIXER_VSTI_STRIP_BASE: usize = 41;
/// Number of VSTi instrument strips.
pub const MIXER_VSTI_COUNT: usize = 16;
/// Number of GTMID guitar audio layers.
pub const MIXER_GTMID_LAYERS: usize = 3;
/// First channel strip used by the GTMID guitar layers. They follow the VSTi
/// strips so every historical strip index stays unchanged.
pub const MIXER_GTMID_STRIP_BASE: usize = MIXER_VSTI_STRIP_BASE + MIXER_VSTI_COUNT;

/// Number of log-spaced bands in the spectrum tap.
pub const SPECTRUM_BANDS: usize = 62;
const SPECTRUM_FFT: usize = 2048;

/// Upper bound for a single plug-in latency or an accumulated PDC path.
const MAX_PDC_LATENCY: usize = crate::delay::MAX_DELAY_SAMPLES;

/// Linear left/right gains for a -1..=1 pan (centre keeps both at 1.0).
fn pan_gains(pan: f32) -> (f32, f32) {
    let pan = pan.clamp(-1.0, 1.0);
    (
        (1.0 - pan.max(0.0)).clamp(0.0, 1.0),
        (1.0 + pan.min(0.0)).clamp(0.0, 1.0),
    )
}

/// Output channel pair for a placement mode. `None` as the second channel
/// means both stereo sides are folded to mono on the first channel.
fn output_mode_channels(mode: u8) -> (usize, Option<usize>) {
    match mode {
        0 => (0, Some(1)), // Stereo Front (FL+FR)
        1 => (0, None),    // Mono Front Left (FL)
        2 => (1, None),    // Mono Front Right (FR)
        3 => (4, Some(5)), // Stereo Rear (RL+RR)
        4 => (4, None),    // Mono Rear Left (RL)
        5 => (5, None),    // Mono Rear Right (RR)
        6 => (2, Some(3)), // Stereo Center/Sub (FC+SW)
        7 => (2, None),    // Mono Center (FC)
        8 => (3, None),    // Mono Subwoofer (SW)
        9 => (6, Some(7)), // Stereo Side (SL+SR)
        10 => (6, None),   // Mono Side Left (SL)
        11 => (7, None),   // Mono Side Right (SR)
        _ => (0, Some(1)),
    }
}

/// Adds one post-insert stereo signal to a direct output line group.
fn mix_output_line(
    output: &mut [f32],
    block_size: usize,
    line: usize,
    mode: u8,
    left: &[f32],
    right: &[f32],
) {
    let (first, second) = output_mode_channels(mode);
    let base = line * MIXER_OUTPUT_CHANNELS;
    if let Some(second) = second {
        let first_offset = (base + first) * block_size;
        let second_offset = (base + second) * block_size;
        for index in 0..block_size {
            output[first_offset + index] += left[index];
            output[second_offset + index] += right[index];
        }
    } else {
        let offset = (base + first) * block_size;
        for index in 0..block_size {
            output[offset + index] += 0.5 * (left[index] + right[index]);
        }
    }
}

/// Clamps bus routes to the valid range and breaks any routing cycle.
///
/// A cycle cannot be rendered because the buses feeding each other would have
/// no input; the offending route falls back to the master instead.
fn sanitize_bus_routes(routes: &mut [u8; MIXER_BUS_COUNT]) {
    for route in routes.iter_mut() {
        if *route as usize > MIXER_BUS_COUNT {
            *route = 0;
        }
    }
    for start in 0..MIXER_BUS_COUNT {
        let mut current = start;
        for _ in 0..=MIXER_BUS_COUNT {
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

/// One VSTi instrument on a dedicated mixer strip.
#[derive(Debug, Default)]
struct InstrumentSlot {
    plugin: Option<Arc<dyn InsertPlugin>>,
    /// MIDI messages waiting for the next render block.
    events: Vec<[u8; 3]>,
}

/// Bank/program lookup data for one SoundFont in the Multi SoundFont set.
#[derive(Debug)]
struct FontPresetMap {
    preset_lookup: HashMap<i32, usize>,
    default_preset: usize,
}

impl FontPresetMap {
    fn new(sound_font: &SoundFont) -> Self {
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
        Self {
            preset_lookup,
            default_preset,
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

    /// The fonts used by the Multi SoundFont presets. Index 0 is always the
    /// main font; the rest are the preset's extra fonts in pool order.
    multi_fonts: Vec<Arc<SoundFont>>,
    /// Bank/program lookup for every entry in `multi_fonts`.
    font_presets: Vec<FontPresetMap>,
    /// Resolved font index for each GM program (0 = main).
    instrument_fonts: [u8; 128],
    /// Resolved font index for each percussion note (0 = main).
    drum_fonts: [u8; 128],

    /// Hardware output line group per mixer strip (0 = master).
    output_strip_lines: [u8; MIXER_STRIP_COUNT],
    /// Placement per mixer strip (0 = stereo, 1 = mono left, 2 = mono right).
    output_strip_modes: [u8; MIXER_STRIP_COUNT],
    /// Hardware output line group per Insert bus (0 = master).
    output_bus_lines: [u8; MIXER_BUS_COUNT],
    output_bus_modes: [u8; MIXER_BUS_COUNT],
    /// Hardware output line group per effect send return (0 = master).
    output_send_lines: [u8; MIXER_SEND_COUNT],
    output_send_modes: [u8; MIXER_SEND_COUNT],
    /// Number of active line groups (0 = everything on master).
    output_line_count: usize,
    /// Planar 8-channel signal for each line group, after the channel insert
    /// chain. Layout: `(line * MIXER_OUTPUT_CHANNELS + channel) * block_size`.
    output_line_data: Vec<f32>,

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
    /// Notes that play through the metronome strip instead of their drum
    /// strip (empty while the click track is off).
    metronome_notes: [bool; 128],
    /// Linear gain for each mixer strip.
    mixer_gains: [f32; MIXER_STRIP_COUNT],
    /// Last rendered mixer values used to ramp gain and pan changes
    /// click-free across one block (solo, mute, faders, bus/send changes).
    mixer_gains_prev: [f32; MIXER_STRIP_COUNT],
    mixer_bus_gains_prev: [f32; MIXER_BUS_COUNT],
    mixer_send_volumes_prev: [f32; MIXER_SEND_COUNT],
    mixer_bus_pans_prev: [f32; MIXER_BUS_COUNT],
    mixer_send_pans_prev: [f32; MIXER_SEND_COUNT],
    master_gain_prev: f32,
    master_pan_prev: f32,
    mixer_ramp_primed: bool,
    /// Per-note drum detune in semitones (indexed by MIDI key).
    drum_tuning: [f32; 128],
    /// Apply the SoundFont's Auto Balance gains to new voices.
    auto_balance: bool,
    /// Mixer strip -> Insert bus (0 = Master, 1..=8 = bus).
    mixer_buses: [u8; MIXER_STRIP_COUNT],
    /// Insert bus -> target bus (0 = Master, 1..=8 = another bus).
    mixer_bus_routes: [u8; MIXER_BUS_COUNT],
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
    /// Pan of each effect send return (-1 = left, 1 = right).
    mixer_send_pans: [f32; MIXER_SEND_COUNT],
    send_left: Vec<f32>,
    send_right: Vec<f32>,
    send_peaks: [f32; MIXER_SEND_COUNT],
    send_fx: Vec<SendFx>,
    strip_left: Vec<f32>,
    strip_right: Vec<f32>,
    strip_active: [bool; MIXER_STRIP_COUNT],
    strip_fx: Vec<StripFx>,
    /// VSTi instruments on strips 41..57 and their queued MIDI messages.
    instruments: [InstrumentSlot; MIXER_VSTI_COUNT],
    /// Decoded MP3 frames waiting for the next render blocks.
    external_left: Vec<f32>,
    external_right: Vec<f32>,
    /// Target mixer strip for the queued external audio (MP3 or MP4).
    external_strip: usize,
    /// Decoded MKG Ogg frames waiting for the next render blocks.
    mkg_left: Vec<f32>,
    mkg_right: Vec<f32>,
    /// Decoded GTMID guitar-layer frames waiting for the next render blocks.
    gtmid_left: [Vec<f32>; MIXER_GTMID_LAYERS],
    gtmid_right: [Vec<f32>; MIXER_GTMID_LAYERS],
    /// One-shot sound-effect frames waiting for the next render blocks.
    sfx_left: Vec<f32>,
    sfx_right: Vec<f32>,
    bus_fx: Vec<StripFx>,
    master_fx: StripFx,
    master_pan: f32,
    master_mute: bool,
    spectrum_target: Option<(u8, usize)>,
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

    /// Plug-in delay compensation delay lines. Each possible route owns its
    /// own line so changing one strip's plug-in chain cannot shift another
    /// strip's alignment.
    strip_bus_delay: Vec<StereoDelay>,
    strip_master_delay: Vec<StereoDelay>,
    strip_send_delay: Vec<StereoDelay>,
    bus_master_delay: Vec<StereoDelay>,
    bus_send_delay: Vec<StereoDelay>,
    /// One line per (source bus, target bus) pair.
    bus_bus_delay: Vec<StereoDelay>,
    send_master_delay: Vec<StereoDelay>,
    /// Aligns unrouted voices and the legacy GM chorus/reverb with the
    /// compensated mixer paths.
    bypass_delay: StereoDelay,
    bypass_left: Vec<f32>,
    bypass_right: Vec<f32>,
    /// Scratch buffers used while a delayed copy is summed into a destination.
    pdc_left: Vec<f32>,
    pdc_right: Vec<f32>,
    /// Mono pre-insert detector signal for every strip, used by sidechain
    /// compressors.
    sidechain_detectors: Vec<f32>,
    /// Total compensation delay applied before the master insert chain.
    pdc_latency: usize,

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
            multi_fonts: vec![Arc::clone(sound_font)],
            font_presets: vec![FontPresetMap::new(sound_font)],
            instrument_fonts: [0; 128],
            drum_fonts: [0; 128],
            output_strip_lines: [0; MIXER_STRIP_COUNT],
            output_strip_modes: [0; MIXER_STRIP_COUNT],
            output_bus_lines: [0; MIXER_BUS_COUNT],
            output_bus_modes: [0; MIXER_BUS_COUNT],
            output_send_lines: [0; MIXER_SEND_COUNT],
            output_send_modes: [0; MIXER_SEND_COUNT],
            output_line_count: 0,
            output_line_data: vec![
                0.0;
                settings.block_size * MIXER_OUTPUT_LINES * MIXER_OUTPUT_CHANNELS
            ],
            channels,
            voices,
            block_left,
            block_right,
            inverse_block_size,
            block_read,
            master_volume,
            mixer_program_strip: [u8::MAX; 128],
            mixer_drum_strip: [u8::MAX; 128],
            metronome_notes: [false; 128],
            mixer_gains: [1.0; MIXER_STRIP_COUNT],
            mixer_gains_prev: [1.0; MIXER_STRIP_COUNT],
            mixer_bus_gains_prev: [1.0; MIXER_BUS_COUNT],
            mixer_send_volumes_prev: [1.0; MIXER_SEND_COUNT],
            mixer_bus_pans_prev: [0.0; MIXER_BUS_COUNT],
            mixer_send_pans_prev: [0.0; MIXER_SEND_COUNT],
            master_gain_prev: 0.5,
            master_pan_prev: 0.0,
            mixer_ramp_primed: false,
            drum_tuning: [0.0; 128],
            auto_balance: false,
            mixer_buses: [0; MIXER_STRIP_COUNT],
            mixer_bus_routes: [0; MIXER_BUS_COUNT],
            mixer_bus_gains: [1.0; MIXER_BUS_COUNT],
            mixer_pans: [0.0; MIXER_STRIP_COUNT],
            mixer_bus_pans: [0.0; MIXER_BUS_COUNT],
            mixer_strip_sends: [[0.0; MIXER_SEND_COUNT]; MIXER_STRIP_COUNT],
            mixer_bus_sends: [[0.0; MIXER_SEND_COUNT]; MIXER_BUS_COUNT],
            mixer_send_volumes: [1.0; MIXER_SEND_COUNT],
            mixer_send_pans: [0.0; MIXER_SEND_COUNT],
            send_left,
            send_right,
            send_peaks: [0.0; MIXER_SEND_COUNT],
            send_fx: (0..MIXER_SEND_COUNT)
                .map(|_| SendFx::new(settings.sample_rate as f32, settings.block_size))
                .collect(),
            strip_left,
            strip_right,
            strip_active: [false; MIXER_STRIP_COUNT],
            strip_fx: (0..MIXER_STRIP_COUNT)
                .map(|_| StripFx::new(settings.sample_rate as f32))
                .collect(),
            instruments: std::array::from_fn(|_| InstrumentSlot::default()),
            external_left: Vec::new(),
            external_right: Vec::new(),
            external_strip: MIXER_MP3_STRIP,
            mkg_left: Vec::new(),
            mkg_right: Vec::new(),
            gtmid_left: std::array::from_fn(|_| Vec::new()),
            gtmid_right: std::array::from_fn(|_| Vec::new()),
            sfx_left: Vec::new(),
            sfx_right: Vec::new(),
            bus_fx: (0..MIXER_BUS_COUNT)
                .map(|_| StripFx::new(settings.sample_rate as f32))
                .collect(),
            master_fx: StripFx::new(settings.sample_rate as f32),
            master_pan: 0.0,
            master_mute: false,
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
            strip_bus_delay: (0..MIXER_STRIP_COUNT)
                .map(|_| StereoDelay::default())
                .collect(),
            strip_master_delay: (0..MIXER_STRIP_COUNT)
                .map(|_| StereoDelay::default())
                .collect(),
            strip_send_delay: (0..MIXER_STRIP_COUNT)
                .map(|_| StereoDelay::default())
                .collect(),
            bus_master_delay: (0..MIXER_BUS_COUNT)
                .map(|_| StereoDelay::default())
                .collect(),
            bus_send_delay: (0..MIXER_BUS_COUNT)
                .map(|_| StereoDelay::default())
                .collect(),
            bus_bus_delay: (0..MIXER_BUS_COUNT * MIXER_BUS_COUNT)
                .map(|_| StereoDelay::default())
                .collect(),
            send_master_delay: (0..MIXER_SEND_COUNT)
                .map(|_| StereoDelay::default())
                .collect(),
            bypass_delay: StereoDelay::default(),
            bypass_left: vec![0.0; settings.block_size],
            bypass_right: vec![0.0; settings.block_size],
            pdc_left: vec![0.0; settings.block_size],
            pdc_right: vec![0.0; settings.block_size],
            sidechain_detectors: vec![0.0; settings.block_size * MIXER_STRIP_COUNT],
            pdc_latency: 0,
            effects,
        })
    }

    /// Replaces the extra SoundFonts used by the Multi SoundFont presets.
    ///
    /// `extra_fonts` are the preset's additional fonts in pool order; the main
    /// font of this synthesizer stays at index 0. `instrument_fonts` and
    /// `drum_fonts` are resolved 128-entry tables (program / percussion note
    /// to font index); out-of-range indices fall back to the main font.
    pub fn set_multi_soundfonts(
        &mut self,
        extra_fonts: Vec<Arc<SoundFont>>,
        instrument_fonts: [u8; 128],
        drum_fonts: [u8; 128],
    ) {
        let extra_count = extra_fonts.len();
        let mut fonts = Vec::with_capacity(extra_count + 1);
        fonts.push(Arc::clone(&self.sound_font));
        fonts.extend(extra_fonts);

        let same = fonts.len() == self.multi_fonts.len()
            && fonts
                .iter()
                .zip(&self.multi_fonts)
                .all(|(left, right)| Arc::ptr_eq(left, right));

        self.font_presets = fonts.iter().map(|font| FontPresetMap::new(font)).collect();
        self.multi_fonts = fonts;
        let clamp = |index: u8| {
            if index as usize <= extra_count {
                index
            } else {
                0
            }
        };
        self.instrument_fonts = std::array::from_fn(|i| clamp(instrument_fonts[i]));
        self.drum_fonts = std::array::from_fn(|i| clamp(drum_fonts[i]));
        if !same {
            // Existing voices hold an index into the previous font list, so
            // stopping them is safer than letting them read another font.
            self.voices.clear();
        }
    }

    /// Routes mixer strips, Insert buses and effect send returns to hardware
    /// output devices. `0` means the master mix; `1..=line_count` selects one
    /// of the direct device buses. Modes are 0 = stereo front, 1 = mono front
    /// left, 2 = mono front right, 3 = stereo rear, 4 = mono rear left,
    /// 5 = mono rear right, 6 = stereo centre/sub, 7 = mono centre,
    /// 8 = mono subwoofer, 9 = stereo side, 10 = mono side left, 11 = mono
    /// side right. Extra entries in the slices are ignored.
    pub fn set_output_routing(
        &mut self,
        strip_lines: &[u8],
        strip_modes: &[u8],
        bus_lines: &[u8],
        bus_modes: &[u8],
        send_lines: &[u8],
        send_modes: &[u8],
        line_count: usize,
    ) {
        let line_count = line_count.min(MIXER_OUTPUT_LINES) as u8;
        self.output_line_count = line_count as usize;
        let clamp = |value: u8| value.min(line_count);
        let mode = |value: Option<&u8>| value.copied().unwrap_or(0).min(11);
        self.output_strip_lines =
            std::array::from_fn(|index| strip_lines.get(index).copied().map(clamp).unwrap_or(0));
        self.output_strip_modes = std::array::from_fn(|index| mode(strip_modes.get(index)));
        self.output_bus_lines =
            std::array::from_fn(|index| bus_lines.get(index).copied().map(clamp).unwrap_or(0));
        self.output_bus_modes = std::array::from_fn(|index| mode(bus_modes.get(index)));
        self.output_send_lines =
            std::array::from_fn(|index| send_lines.get(index).copied().map(clamp).unwrap_or(0));
        self.output_send_modes = std::array::from_fn(|index| mode(send_modes.get(index)));
    }

    /// Looks a bank/program up in the selected font, then in the main font.
    fn find_preset(&self, font_index: usize, preset_id: i32, gm_preset_id: i32) -> (usize, usize) {
        if let Some(map) = self.font_presets.get(font_index) {
            if let Some(value) = map.preset_lookup.get(&preset_id) {
                return (font_index, *value);
            }
            if let Some(value) = map.preset_lookup.get(&gm_preset_id) {
                return (font_index, *value);
            }
        }
        if font_index != 0 {
            if let Some(map) = self.font_presets.first() {
                if let Some(value) = map.preset_lookup.get(&preset_id) {
                    return (0, *value);
                }
                if let Some(value) = map.preset_lookup.get(&gm_preset_id) {
                    return (0, *value);
                }
            }
        }
        (
            0,
            self.font_presets
                .first()
                .map_or(0, |map| map.default_preset),
        )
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
        // Normally, the given patch number + the bank number 0 will work.
        // For drums (bank number >= 128), it seems to be better to select the standard set (128:0).
        let gm_preset_id = if channel_info.get_bank_number() < 128 {
            channel_info.get_patch_number()
        } else {
            128 << 16
        };

        let drum = channel as usize == Self::PERCUSSION_CHANNEL;
        let key_index = key.clamp(0, 127) as usize;
        let font_index = if drum {
            self.drum_fonts[key_index] as usize
        } else {
            self.instrument_fonts[channel_info.get_patch_number().clamp(0, 127) as usize] as usize
        };
        let (font_index, preset_index) = self.find_preset(font_index, preset_id, gm_preset_id);

        let sound_font = self
            .multi_fonts
            .get(font_index)
            .unwrap_or(&self.sound_font)
            .clone();
        let preset = &sound_font.presets[preset_index];
        let balance_gain = if self.auto_balance {
            if drum {
                sound_font.balance_drums[key_index]
            } else {
                sound_font
                    .balance_presets
                    .get(preset_index)
                    .copied()
                    .unwrap_or(1_f32)
            }
        } else {
            1_f32
        };
        for preset_region in preset.regions.iter() {
            if preset_region.contains(key, velocity) {
                let instrument = &sound_font.instruments[preset_region.instrument];
                for instrument_region in instrument.regions.iter() {
                    if instrument_region.contains(key, velocity) {
                        let region_pair = RegionPair::new(preset_region, instrument_region);

                        if let Some(value) = self.voices.request_new(instrument_region, channel) {
                            value.start(&region_pair, channel, key, velocity);
                            value.set_font_index(font_index);
                            value.set_balance_gain(balance_gain);
                            if drum {
                                value.set_pitch_offset(self.drum_tuning[key_index]);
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
        for slot in 0..MIXER_VSTI_COUNT {
            self.instrument_all_notes_off(slot, None);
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

        // A seek resets the voices; the compensated paths must not replay the
        // audio that was buffered before the jump.
        self.clear_pdc_history();

        // VSTi notes belong to the old timeline too: drop pending events and
        // queue an all-notes-off for the next render.
        for instrument in &mut self.instruments {
            instrument.events.clear();
        }
        for slot in 0..MIXER_VSTI_COUNT {
            self.instrument_all_notes_off(slot, None);
        }

        self.block_read = self.block_size;
    }

    /// Empties every plug-in delay line without changing its latency.
    fn clear_pdc_history(&mut self) {
        for delay in &mut self.strip_bus_delay {
            delay.clear();
        }
        for delay in &mut self.strip_master_delay {
            delay.clear();
        }
        for delay in &mut self.strip_send_delay {
            delay.clear();
        }
        for delay in &mut self.bus_master_delay {
            delay.clear();
        }
        for delay in &mut self.bus_send_delay {
            delay.clear();
        }
        for delay in &mut self.bus_bus_delay {
            delay.clear();
        }
        for delay in &mut self.send_master_delay {
            delay.clear();
        }
        self.bypass_delay.clear();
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
        self.render_with_lines(left, right, &mut []);
    }

    /// Renders the master stereo mix and the direct line groups.
    ///
    /// `line_data` is a flat, group-major buffer of planarly packed 8-channel
    /// frames with `output_line_count() * MIXER_OUTPUT_CHANNELS * left.len()`
    /// values. Layout: `(line * MIXER_OUTPUT_CHANNELS + channel) * left.len()
    /// + frame`. Passing an empty slice renders the line groups internally but
    /// does not copy them out.
    pub fn render_with_lines(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        line_data: &mut [f32],
    ) {
        if left.len() != right.len() {
            panic!("The output buffers for the left and right must be the same length.");
        }

        let left_length = left.len();
        let line_count = self.output_line_count.min(MIXER_OUTPUT_LINES);
        let line_length = left_length * MIXER_OUTPUT_CHANNELS;
        let copy_lines = line_data.len() >= line_length * line_count;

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
            if copy_lines {
                for line in 0..line_count {
                    for channel in 0..MIXER_OUTPUT_CHANNELS {
                        let src = ((line * MIXER_OUTPUT_CHANNELS + channel) * self.block_size)
                            + self.block_read;
                        let dst = (line * MIXER_OUTPUT_CHANNELS + channel) * left_length + wrote;
                        line_data[dst..dst + rem]
                            .copy_from_slice(&self.output_line_data[src..src + rem]);
                    }
                }
            }

            self.block_read += rem;
            wrote += rem;
        }
    }

    /// Number of active direct output line groups.
    pub fn output_line_count(&self) -> usize {
        self.output_line_count.min(MIXER_OUTPUT_LINES)
    }

    fn render_block(&mut self) {
        self.voices.process(&self.multi_fonts, &self.channels);

        self.block_left.fill(0_f32);
        self.block_right.fill(0_f32);
        self.output_line_data.fill(0_f32);
        self.bypass_left.fill(0_f32);
        self.bypass_right.fill(0_f32);
        self.bus_left.fill(0_f32);
        self.bus_right.fill(0_f32);
        self.send_left.fill(0_f32);
        self.send_right.fill(0_f32);
        self.strip_left.fill(0_f32);
        self.strip_right.fill(0_f32);
        self.strip_active = [false; MIXER_STRIP_COUNT];
        if !self.mixer_ramp_primed {
            self.mixer_gains_prev = self.mixer_gains;
            self.mixer_bus_gains_prev = self.mixer_bus_gains;
            self.mixer_send_volumes_prev = self.mixer_send_volumes;
            self.mixer_bus_pans_prev = self.mixer_bus_pans;
            self.mixer_send_pans_prev = self.mixer_send_pans;
            self.master_gain_prev = if self.master_mute {
                0.0
            } else {
                self.master_volume
            };
            self.master_pan_prev = self.master_pan;
            self.mixer_ramp_primed = true;
        }

        // Decoded audio enters its own strip before the fader, EQ, sends and
        // bus routing are applied, so it behaves like an instrument channel
        // and reaches the master EQ/spectrum too.
        let external = self.external_left.len().min(self.block_size);
        if external > 0 {
            let strip = self.external_strip.min(MIXER_STRIP_COUNT - 1);
            let offset = strip * self.block_size;
            self.strip_left[offset..offset + external]
                .copy_from_slice(&self.external_left[..external]);
            self.strip_right[offset..offset + external]
                .copy_from_slice(&self.external_right[..external]);
            self.external_left.drain(..external);
            self.external_right.drain(..external);
            self.strip_active[strip] = true;
        }

        // MKG full-mix audio has its own strip so it can be mixed separately
        // from an MP3 even though only one of the two is used per song.
        let mkg = self.mkg_left.len().min(self.block_size);
        if mkg > 0 {
            let offset = MIXER_MKG_STRIP * self.block_size;
            self.strip_left[offset..offset + mkg].copy_from_slice(&self.mkg_left[..mkg]);
            self.strip_right[offset..offset + mkg].copy_from_slice(&self.mkg_right[..mkg]);
            self.mkg_left.drain(..mkg);
            self.mkg_right.drain(..mkg);
            self.strip_active[MIXER_MKG_STRIP] = true;
        }

        // Each GTMID guitar layer feeds its own strip, so the fader, pan,
        // mute, EQ and insert chain of one layer never affect the others.
        for slot in 0..MIXER_GTMID_LAYERS {
            let frames = self.gtmid_left[slot].len().min(self.block_size);
            if frames == 0 {
                continue;
            }
            let strip = MIXER_GTMID_STRIP_BASE + slot;
            let offset = strip * self.block_size;
            self.strip_left[offset..offset + frames]
                .copy_from_slice(&self.gtmid_left[slot][..frames]);
            self.strip_right[offset..offset + frames]
                .copy_from_slice(&self.gtmid_right[slot][..frames]);
            self.gtmid_left[slot].drain(..frames);
            self.gtmid_right[slot].drain(..frames);
            self.strip_active[strip] = true;
        }

        let sfx = self.sfx_left.len().min(self.block_size);
        if sfx > 0 {
            let offset = MIXER_SFX_STRIP * self.block_size;
            self.strip_left[offset..offset + sfx].copy_from_slice(&self.sfx_left[..sfx]);
            self.strip_right[offset..offset + sfx].copy_from_slice(&self.sfx_right[..sfx]);
            self.sfx_left.drain(..sfx);
            self.sfx_right.drain(..sfx);
            self.strip_active[MIXER_SFX_STRIP] = true;
        }

        // VSTi instruments write straight into their own mixer strips, before
        // the fader, inserts and sends. Processing a loaded instrument even
        // without events lets its release tails ring out.
        for slot in 0..MIXER_VSTI_COUNT {
            let Some(plugin) = self.instruments[slot].plugin.clone() else {
                continue;
            };
            let events = std::mem::take(&mut self.instruments[slot].events);
            for event in &events {
                plugin.send_midi(event);
            }
            let strip = MIXER_VSTI_STRIP_BASE + slot;
            let offset = strip * self.block_size;
            let end = offset + self.block_size;
            plugin.process_instrument(
                &mut self.strip_left[offset..end],
                &mut self.strip_right[offset..end],
            );
            let (pan_left, pan_right) = pan_gains(self.mixer_pans[strip]);
            for index in offset..end {
                self.strip_left[index] *= pan_left;
                self.strip_right[index] *= pan_right;
            }
            self.strip_active[strip] = true;
        }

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
                &self.metronome_notes,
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
            let previous_gain_left = voice.previous_mix_gain_left * pan_left;
            let current_gain_left = voice.current_mix_gain_left * pan_left;
            let previous_gain_right = voice.previous_mix_gain_right * pan_right;
            let current_gain_right = voice.current_mix_gain_right * pan_right;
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
                        &mut self.bypass_left[..],
                        self.inverse_block_size,
                    );
                    Synthesizer::write_block(
                        previous_gain_right,
                        current_gain_right,
                        voice.block(),
                        &mut self.bypass_right[..],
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
                let peak = (block_peak * mix_peak * gain).clamp(0.0, 8.0);
                self.channel_peaks[channel] = self.channel_peaks[channel].max(peak);
                if channel == Self::PERCUSSION_CHANNEL {
                    self.drum_peaks[key] = self.drum_peaks[key].max(peak);
                }
            }
        }

        // ---- Plug-in delay compensation ----
        //
        // Every path is padded to the latency of the slowest path that is
        // summed into the same destination. A strip routed to a bus is padded
        // to the bus input maximum; the bus output is then padded to the
        // master and send maxima, and so on. The master insert chain is common
        // to every path, so only paths that bypass it need no extra alignment.
        let mut strip_latency = [0usize; MIXER_STRIP_COUNT];
        for (strip, latency) in strip_latency.iter_mut().enumerate() {
            *latency = self.strip_fx[strip].latency().min(MAX_PDC_LATENCY);
            if let Some(slot) = strip
                .checked_sub(MIXER_VSTI_STRIP_BASE)
                .filter(|slot| *slot < MIXER_VSTI_COUNT)
            {
                if let Some(plugin) = &self.instruments[slot].plugin {
                    *latency = latency
                        .saturating_add(plugin.latency())
                        .min(MAX_PDC_LATENCY);
                }
            }
        }
        let mut bus_latency = [0usize; MIXER_BUS_COUNT];
        for (bus, latency) in bus_latency.iter_mut().enumerate() {
            *latency = self.bus_fx[bus].latency().min(MAX_PDC_LATENCY);
        }
        let mut send_latency = [0usize; MIXER_SEND_COUNT];
        for (send, latency) in send_latency.iter_mut().enumerate() {
            *latency = self.send_fx[send].latency().min(MAX_PDC_LATENCY);
        }

        // Sanitize the bus graph for this block. The setter already does it,
        // but a defensive copy keeps a malformed route from looping.
        // Fixed-size storage keeps render_block allocation-free on the audio
        // thread (this runs every 256 frames).
        let mut bus_routes = self.mixer_bus_routes;
        sanitize_bus_routes(&mut bus_routes);
        let mut children = [[0usize; MIXER_BUS_COUNT]; MIXER_BUS_COUNT];
        let mut child_count = [0usize; MIXER_BUS_COUNT];
        let mut bus_used = [false; MIXER_BUS_COUNT];
        for strip in 0..MIXER_STRIP_COUNT {
            let route = self.mixer_buses[strip] as usize;
            if (1..=MIXER_BUS_COUNT).contains(&route) {
                bus_used[route - 1] = true;
            }
        }
        for bus in 0..MIXER_BUS_COUNT {
            let target = bus_routes[bus] as usize;
            if (1..=MIXER_BUS_COUNT).contains(&target) {
                let parent = target - 1;
                let count = child_count[parent];
                if count < MIXER_BUS_COUNT {
                    children[parent][count] = bus;
                    child_count[parent] = count + 1;
                }
            }
        }

        // A bus that feeds another bus must be rendered first.
        fn visit_bus(
            bus: usize,
            children: &[[usize; MIXER_BUS_COUNT]; MIXER_BUS_COUNT],
            child_count: &[usize; MIXER_BUS_COUNT],
            visited: &mut [bool; MIXER_BUS_COUNT],
            order: &mut [usize; MIXER_BUS_COUNT],
            order_len: &mut usize,
        ) {
            if visited[bus] {
                return;
            }
            visited[bus] = true;
            for &child in &children[bus][..child_count[bus]] {
                visit_bus(child, children, child_count, visited, order, order_len);
            }
            if *order_len < MIXER_BUS_COUNT {
                order[*order_len] = bus;
                *order_len += 1;
            }
        }
        let mut visited = [false; MIXER_BUS_COUNT];
        let mut bus_order = [0usize; MIXER_BUS_COUNT];
        let mut bus_order_len = 0usize;
        for bus in 0..MIXER_BUS_COUNT {
            visit_bus(
                bus,
                &children,
                &child_count,
                &mut visited,
                &mut bus_order,
                &mut bus_order_len,
            );
        }

        let mut bus_input_latency = [0usize; MIXER_BUS_COUNT];
        let mut bus_output_latency = [0usize; MIXER_BUS_COUNT];
        for &bus in &bus_order[..bus_order_len] {
            let mut input = 0usize;
            for strip in 0..MIXER_STRIP_COUNT {
                if self.mixer_buses[strip] as usize == bus + 1 {
                    input = input.max(strip_latency[strip]);
                }
            }
            for &child in &children[bus][..child_count[bus]] {
                if bus_used[child] {
                    bus_used[bus] = true;
                    input = input.max(bus_output_latency[child]);
                }
            }
            bus_input_latency[bus] = input;
            bus_output_latency[bus] = (input + bus_latency[bus]).min(MAX_PDC_LATENCY);
        }

        let mut send_used = [false; MIXER_SEND_COUNT];
        let mut send_input_latency = 0usize;
        for strip in 0..MIXER_STRIP_COUNT {
            let levels = self.mixer_strip_sends[strip];
            for send in 0..MIXER_SEND_COUNT {
                if levels[send] > 0.0 {
                    send_used[send] = true;
                    send_input_latency = send_input_latency.max(strip_latency[strip]);
                }
            }
        }
        for bus in 0..MIXER_BUS_COUNT {
            if !bus_used[bus] {
                continue;
            }
            let levels = self.mixer_bus_sends[bus];
            for send in 0..MIXER_SEND_COUNT {
                if levels[send] > 0.0 {
                    send_used[send] = true;
                    send_input_latency = send_input_latency.max(bus_output_latency[bus]);
                }
            }
        }
        // All send inputs share one alignment point; each return then adds its
        // own plug-in latency.
        let mut send_output_latency = [0usize; MIXER_SEND_COUNT];
        for send in 0..MIXER_SEND_COUNT {
            send_output_latency[send] =
                (send_input_latency + send_latency[send]).min(MAX_PDC_LATENCY);
        }

        let mut master_input_latency = 0usize;
        for strip in 0..MIXER_STRIP_COUNT {
            let route = self.mixer_buses[strip] as usize;
            if !(1..=MIXER_BUS_COUNT).contains(&route) {
                master_input_latency = master_input_latency.max(strip_latency[strip]);
            }
        }
        for bus in 0..MIXER_BUS_COUNT {
            if bus_used[bus] && bus_routes[bus] == 0 {
                master_input_latency = master_input_latency.max(bus_output_latency[bus]);
            }
        }
        for send in 0..MIXER_SEND_COUNT {
            if send_used[send] {
                master_input_latency = master_input_latency.max(send_output_latency[send]);
            }
        }
        master_input_latency = master_input_latency.min(MAX_PDC_LATENCY);
        self.pdc_latency = master_input_latency.saturating_add(self.master_fx.latency());

        for strip in 0..MIXER_STRIP_COUNT {
            let route = self.mixer_buses[strip] as usize;
            let (bus_delay, master_delay) = if (1..=MIXER_BUS_COUNT).contains(&route) {
                (
                    bus_input_latency[route - 1].saturating_sub(strip_latency[strip]),
                    0,
                )
            } else {
                (0, master_input_latency.saturating_sub(strip_latency[strip]))
            };
            self.strip_bus_delay[strip].set_delay(bus_delay, self.block_size);
            self.strip_master_delay[strip].set_delay(master_delay, self.block_size);
            let send_delay = if self.mixer_strip_sends[strip]
                .iter()
                .any(|level| *level > 0.0)
            {
                send_input_latency.saturating_sub(strip_latency[strip])
            } else {
                0
            };
            self.strip_send_delay[strip].set_delay(send_delay, self.block_size);
        }
        for bus in 0..MIXER_BUS_COUNT {
            let target = bus_routes[bus] as usize;
            for other in 0..MIXER_BUS_COUNT {
                let delay = if (1..=MIXER_BUS_COUNT).contains(&target) && other + 1 == target {
                    bus_input_latency[target - 1].saturating_sub(bus_output_latency[bus])
                } else {
                    0
                };
                self.bus_bus_delay[bus * MIXER_BUS_COUNT + other].set_delay(delay, self.block_size);
            }
            let master_delay = if bus_used[bus] && target == 0 {
                master_input_latency.saturating_sub(bus_output_latency[bus])
            } else {
                0
            };
            self.bus_master_delay[bus].set_delay(master_delay, self.block_size);
            let send_delay =
                if bus_used[bus] && self.mixer_bus_sends[bus].iter().any(|level| *level > 0.0) {
                    send_input_latency.saturating_sub(bus_output_latency[bus])
                } else {
                    0
                };
            self.bus_send_delay[bus].set_delay(send_delay, self.block_size);
        }
        for send in 0..MIXER_SEND_COUNT {
            let delay = if send_used[send] {
                master_input_latency.saturating_sub(send_output_latency[send])
            } else {
                0
            };
            self.send_master_delay[send].set_delay(delay, self.block_size);
        }
        self.bypass_delay
            .set_delay(master_input_latency, self.block_size);

        // Sidechain detectors use each source strip's pre-insert signal, so a
        // compressor can key from any strip without ordering dependencies.
        let mut sidechain_needed = [false; MIXER_STRIP_COUNT];
        for strip in 0..MIXER_STRIP_COUNT {
            if let Some(source) = self.strip_fx[strip].sidechain_source() {
                if source < MIXER_STRIP_COUNT {
                    sidechain_needed[source] = true;
                }
            }
        }
        for bus in 0..MIXER_BUS_COUNT {
            if let Some(source) = self.bus_fx[bus].sidechain_source() {
                if source < MIXER_STRIP_COUNT {
                    sidechain_needed[source] = true;
                }
            }
        }
        for send in 0..MIXER_SEND_COUNT {
            if let Some(source) = self.send_fx[send].sidechain_source() {
                if source < MIXER_STRIP_COUNT {
                    sidechain_needed[source] = true;
                }
            }
        }
        for (source, needed) in sidechain_needed.iter().enumerate() {
            if !*needed {
                continue;
            }
            let offset = source * self.block_size;
            let gain_start = self.mixer_gains_prev[source];
            let gain_end = self.mixer_gains[source];
            let gain_step = (gain_end - gain_start) * self.inverse_block_size;
            for index in 0..self.block_size {
                let gain = gain_start + gain_step * (index + 1) as f32;
                self.sidechain_detectors[offset + index] = (self.strip_left[offset + index]
                    + self.strip_right[offset + index])
                    * 0.5
                    * gain;
            }
        }

        // Insert effects run pre-fader; the strip fader then scales the post-insert
        // signal before metering, bus routing and post-fader effect sends.
        let spectrum_target = self.spectrum_target;
        let mut spectrum_ready = false;
        for strip in 0..MIXER_STRIP_COUNT {
            let is_spectrum_target = spectrum_target == Some((0, strip));
            // A strip without voices still has to run its insert chain so
            // plug-in tails (reverb, delay) ring out instead of being cut and
            // left frozen until the next note. It must also keep its delay
            // line moving so a later note does not replay stale audio.
            let has_pdc = self.strip_bus_delay[strip].delay() > 0
                || self.strip_master_delay[strip].delay() > 0
                || self.strip_send_delay[strip].delay() > 0;
            if !self.strip_active[strip] && !self.strip_fx[strip].has_processing() && !has_pdc {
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
            let gain_start = self.mixer_gains_prev[strip];
            let gain_end = self.mixer_gains[strip];
            let gain_step = (gain_end - gain_start) * self.inverse_block_size;
            let bus = self.mixer_buses[strip];
            let levels = self.mixer_strip_sends[strip];
            let left = &mut self.strip_left[offset..end];
            let right = &mut self.strip_right[offset..end];
            let sidechain_source = self.strip_fx[strip].sidechain_source();
            let sidechain = sidechain_source.and_then(|source| {
                (source < MIXER_STRIP_COUNT).then(|| {
                    let start = source * self.block_size;
                    &self.sidechain_detectors[start..start + self.block_size]
                })
            });
            self.strip_fx[strip].process_with_sidechain(left, right, sidechain);
            // The channel fader sits after the insert chain (as on the master
            // strip), so it always controls the post-effect level without
            // altering plug-in drive, and also fades reverb/delay tails.
            if (gain_end - gain_start).abs() < 1e-6 {
                for index in 0..self.block_size {
                    left[index] *= gain_end;
                    right[index] *= gain_end;
                }
            } else {
                for index in 0..self.block_size {
                    let gain = gain_start + gain_step * (index + 1) as f32;
                    left[index] *= gain;
                    right[index] *= gain;
                }
            }
            let mut peak = 0.0_f32;
            let mut peak_left = 0.0_f32;
            let mut peak_right = 0.0_f32;
            for index in 0..self.block_size {
                let l = left[index];
                let r = right[index];
                if is_spectrum_target {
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
            }
            self.strip_peaks[strip] = self.strip_peaks[strip].max(peak);
            self.strip_peaks_left[strip] = self.strip_peaks_left[strip].max(peak_left);
            self.strip_peaks_right[strip] = self.strip_peaks_right[strip].max(peak_right);

            if (1..=MIXER_BUS_COUNT as u8).contains(&bus) {
                let bus_index = bus as usize - 1;
                self.pdc_left.copy_from_slice(left);
                self.pdc_right.copy_from_slice(right);
                self.strip_bus_delay[strip].process(&mut self.pdc_left, &mut self.pdc_right);
                let bus_offset = bus_index * self.block_size;
                for index in 0..self.block_size {
                    self.bus_left[bus_offset + index] += self.pdc_left[index];
                    self.bus_right[bus_offset + index] += self.pdc_right[index];
                }
            } else {
                self.pdc_left.copy_from_slice(left);
                self.pdc_right.copy_from_slice(right);
                self.strip_master_delay[strip].process(&mut self.pdc_left, &mut self.pdc_right);
                let line = self.output_strip_lines[strip] as usize;
                if line > 0 && line <= self.output_line_count {
                    let mode = self.output_strip_modes[strip];
                    mix_output_line(
                        &mut self.output_line_data,
                        self.block_size,
                        line - 1,
                        mode,
                        &self.pdc_left,
                        &self.pdc_right,
                    );
                } else {
                    for index in 0..self.block_size {
                        self.block_left[index] += self.pdc_left[index];
                        self.block_right[index] += self.pdc_right[index];
                    }
                }
            }

            let has_send = levels.iter().any(|level| *level > 0.0);
            if has_send || self.strip_send_delay[strip].delay() > 0 {
                self.pdc_left.copy_from_slice(left);
                self.pdc_right.copy_from_slice(right);
                self.strip_send_delay[strip].process(&mut self.pdc_left, &mut self.pdc_right);
                if has_send {
                    for (send, level) in levels.iter().enumerate() {
                        if *level <= 0.0 {
                            continue;
                        }
                        let send_offset = send * self.block_size;
                        for index in 0..self.block_size {
                            self.send_left[send_offset + index] += self.pdc_left[index] * *level;
                            self.send_right[send_offset + index] += self.pdc_right[index] * *level;
                        }
                    }
                }
            }
        }
        if spectrum_ready {
            compute_spectrum(
                &self.spectrum_buffer,
                &mut self.spectrum_bands,
                self.sample_rate,
            );
        }

        let mut bus_spectrum_ready = false;
        for &bus in &bus_order[..bus_order_len] {
            let offset = bus * self.block_size;
            let end = offset + self.block_size;
            let sidechain_source = self.bus_fx[bus].sidechain_source();
            let sidechain = sidechain_source.and_then(|source| {
                (source < MIXER_STRIP_COUNT).then(|| {
                    let start = source * self.block_size;
                    &self.sidechain_detectors[start..start + self.block_size]
                })
            });
            self.bus_fx[bus].process_with_sidechain(
                &mut self.bus_left[offset..end],
                &mut self.bus_right[offset..end],
                sidechain,
            );
            let gain_start = self.mixer_bus_gains_prev[bus];
            let gain_end = self.mixer_bus_gains[bus];
            let gain_step = (gain_end - gain_start) * self.inverse_block_size;
            let (pan_start_l, pan_start_r) = pan_gains(self.mixer_bus_pans_prev[bus]);
            let (pan_end_l, pan_end_r) = pan_gains(self.mixer_bus_pans[bus]);
            let pan_step_l = (pan_end_l - pan_start_l) * self.inverse_block_size;
            let pan_step_r = (pan_end_r - pan_start_r) * self.inverse_block_size;
            let mut peak = 0.0_f32;
            let mut peak_left = 0.0_f32;
            let mut peak_right = 0.0_f32;
            for index in 0..self.block_size {
                let t = (index + 1) as f32;
                let gain = gain_start + gain_step * t;
                let pan_left = pan_start_l + pan_step_l * t;
                let pan_right = pan_start_r + pan_step_r * t;
                let left = self.bus_left[offset + index] * gain * pan_left;
                let right = self.bus_right[offset + index] * gain * pan_right;
                if spectrum_target == Some((1, bus)) {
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
            }
            self.bus_peaks[bus] = self.bus_peaks[bus].max(peak);
            self.bus_peaks_left[bus] = self.bus_peaks_left[bus].max(peak_left);
            self.bus_peaks_right[bus] = self.bus_peaks_right[bus].max(peak_right);

            // Buses feed the effect sends post-fader and post-pan, after
            // their own delay line so a bus with a plug-in latency lines up
            // with the strip sends.
            let levels = self.mixer_bus_sends[bus];
            let has_send = levels.iter().any(|level| *level > 0.0);
            if has_send || self.bus_send_delay[bus].delay() > 0 {
                self.pdc_left.copy_from_slice(&self.bus_left[offset..end]);
                self.pdc_right.copy_from_slice(&self.bus_right[offset..end]);
                self.bus_send_delay[bus].process(&mut self.pdc_left, &mut self.pdc_right);
                if has_send {
                    for (send, level) in levels.iter().enumerate() {
                        if *level <= 0.0 {
                            continue;
                        }
                        let send_offset = send * self.block_size;
                        for index in 0..self.block_size {
                            self.send_left[send_offset + index] += self.pdc_left[index] * *level;
                            self.send_right[send_offset + index] += self.pdc_right[index] * *level;
                        }
                    }
                }
            }

            self.pdc_left.copy_from_slice(&self.bus_left[offset..end]);
            self.pdc_right.copy_from_slice(&self.bus_right[offset..end]);
            let target = bus_routes[bus] as usize;
            if (1..=MIXER_BUS_COUNT).contains(&target) {
                let target_index = target - 1;
                self.bus_bus_delay[bus * MIXER_BUS_COUNT + target_index]
                    .process(&mut self.pdc_left, &mut self.pdc_right);
                let target_offset = target_index * self.block_size;
                for index in 0..self.block_size {
                    self.bus_left[target_offset + index] += self.pdc_left[index];
                    self.bus_right[target_offset + index] += self.pdc_right[index];
                }
            } else {
                self.bus_master_delay[bus].process(&mut self.pdc_left, &mut self.pdc_right);
                let line = self.output_bus_lines[bus] as usize;
                if line > 0 && line <= self.output_line_count {
                    let mode = self.output_bus_modes[bus];
                    mix_output_line(
                        &mut self.output_line_data,
                        self.block_size,
                        line - 1,
                        mode,
                        &self.pdc_left,
                        &self.pdc_right,
                    );
                } else {
                    for index in 0..self.block_size {
                        self.block_left[index] += self.pdc_left[index];
                        self.block_right[index] += self.pdc_right[index];
                    }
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

        // Effect returns: delay -> reverb -> plug-ins -> EQ -> compressor,
        // then the send fader, summed into the master mix.
        let mut send_spectrum_ready = false;
        for send in 0..MIXER_SEND_COUNT {
            let offset = send * self.block_size;
            let end = offset + self.block_size;
            let sidechain_source = self.send_fx[send].sidechain_source();
            let sidechain = sidechain_source.and_then(|source| {
                (source < MIXER_STRIP_COUNT).then(|| {
                    let start = source * self.block_size;
                    &self.sidechain_detectors[start..start + self.block_size]
                })
            });
            self.send_fx[send].process_with_sidechain(
                &mut self.send_left[offset..end],
                &mut self.send_right[offset..end],
                sidechain,
            );
            let gain_start = self.mixer_send_volumes_prev[send];
            let gain_end = self.mixer_send_volumes[send];
            let gain_step = (gain_end - gain_start) * self.inverse_block_size;
            let (pan_start_l, pan_start_r) = pan_gains(self.mixer_send_pans_prev[send]);
            let (pan_end_l, pan_end_r) = pan_gains(self.mixer_send_pans[send]);
            let pan_step_l = (pan_end_l - pan_start_l) * self.inverse_block_size;
            let pan_step_r = (pan_end_r - pan_start_r) * self.inverse_block_size;
            let is_spectrum_target = spectrum_target == Some((2, send));
            let mut peak = 0.0_f32;
            for index in 0..self.block_size {
                let t = (index + 1) as f32;
                let gain = gain_start + gain_step * t;
                let pan_left = pan_start_l + pan_step_l * t;
                let pan_right = pan_start_r + pan_step_r * t;
                let left = self.send_left[offset + index] * gain * pan_left;
                let right = self.send_right[offset + index] * gain * pan_right;
                if is_spectrum_target {
                    self.spectrum_buffer[self.spectrum_pos] = (left + right) * 0.5;
                    self.spectrum_pos += 1;
                    if self.spectrum_pos == SPECTRUM_FFT {
                        self.spectrum_pos = 0;
                        send_spectrum_ready = true;
                    }
                }
                peak = peak.max(left.abs()).max(right.abs());
                self.send_left[offset + index] = left;
                self.send_right[offset + index] = right;
            }
            self.send_peaks[send] = self.send_peaks[send].max(peak);

            // A return with a plug-in latency is padded to the master
            // alignment point before it is summed.
            self.pdc_left.copy_from_slice(&self.send_left[offset..end]);
            self.pdc_right
                .copy_from_slice(&self.send_right[offset..end]);
            self.send_master_delay[send].process(&mut self.pdc_left, &mut self.pdc_right);
            let line = self.output_send_lines[send] as usize;
            if line > 0 && line <= self.output_line_count {
                let mode = self.output_send_modes[send];
                mix_output_line(
                    &mut self.output_line_data,
                    self.block_size,
                    line - 1,
                    mode,
                    &self.pdc_left,
                    &self.pdc_right,
                );
            } else {
                for index in 0..self.block_size {
                    self.block_left[index] += self.pdc_left[index];
                    self.block_right[index] += self.pdc_right[index];
                }
            }
        }
        if send_spectrum_ready {
            compute_spectrum(
                &self.spectrum_buffer,
                &mut self.spectrum_bands,
                self.sample_rate,
            );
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
                    &self.metronome_notes,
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
            ArrayMath::multiply_add(1.0, chorus_output_left, &mut self.bypass_left[..]);
            ArrayMath::multiply_add(1.0, chorus_output_right, &mut self.bypass_right[..]);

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
                    &self.metronome_notes,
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
            ArrayMath::multiply_add(1.0, reverb_output_left, &mut self.bypass_left[..]);
            ArrayMath::multiply_add(1.0, reverb_output_right, &mut self.bypass_right[..]);
        }

        // Unrouted voices and the legacy GM chorus/reverb are aligned with
        // the compensated mixer paths before the master insert chain.
        if self.bypass_delay.delay() > 0 {
            self.bypass_delay
                .process(&mut self.bypass_left, &mut self.bypass_right);
        }
        for index in 0..self.block_size {
            self.block_left[index] += self.bypass_left[index];
            self.block_right[index] += self.bypass_right[index];
        }

        // Master insert chain, then the master pan, mute and fader.
        self.master_fx
            .process(&mut self.block_left[..], &mut self.block_right[..]);
        let gain_end = if self.master_mute {
            0.0
        } else {
            self.master_volume
        };
        let gain_start = self.master_gain_prev;
        let gain_step = (gain_end - gain_start) * self.inverse_block_size;
        let (pan_start_l, pan_start_r) = pan_gains(self.master_pan_prev);
        let (pan_end_l, pan_end_r) = pan_gains(self.master_pan);
        let pan_step_l = (pan_end_l - pan_start_l) * self.inverse_block_size;
        let pan_step_r = (pan_end_r - pan_start_r) * self.inverse_block_size;
        for (index, sample) in self.block_left.iter_mut().enumerate() {
            let t = (index + 1) as f32;
            let gain = gain_start + gain_step * t;
            let pan_left = pan_start_l + pan_step_l * t;
            *sample *= gain * pan_left;
        }
        for (index, sample) in self.block_right.iter_mut().enumerate() {
            let t = (index + 1) as f32;
            let gain = gain_start + gain_step * t;
            let pan_right = pan_start_r + pan_step_r * t;
            *sample *= gain * pan_right;
        }
        self.mixer_gains_prev = self.mixer_gains;
        self.mixer_bus_gains_prev = self.mixer_bus_gains;
        self.mixer_send_volumes_prev = self.mixer_send_volumes;
        self.mixer_bus_pans_prev = self.mixer_bus_pans;
        self.mixer_send_pans_prev = self.mixer_send_pans;
        self.master_gain_prev = gain_end;
        self.master_pan_prev = self.master_pan;

        // The master strip can feed the spectrum of its own EQ graph.
        if spectrum_target == Some((3, 0)) {
            let mut ready = false;
            for index in 0..self.block_size {
                self.spectrum_buffer[self.spectrum_pos] =
                    (self.block_left[index] + self.block_right[index]) * 0.5;
                self.spectrum_pos += 1;
                if self.spectrum_pos == SPECTRUM_FFT {
                    self.spectrum_pos = 0;
                    ready = true;
                }
            }
            if ready {
                compute_spectrum(
                    &self.spectrum_buffer,
                    &mut self.spectrum_bands,
                    self.sample_rate,
                );
            }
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

    /// Gain applied to each master channel after the insert chain (fader,
    /// mute and pan). Metering can divide it out to show the pre-fader bus.
    pub fn master_output_gain(&self) -> (f32, f32) {
        if self.master_mute {
            return (0.0, 0.0);
        }
        let (left, right) = pan_gains(self.master_pan);
        (self.master_volume * left, self.master_volume * right)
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

    /// Routes the metronome notes to their own strip while the click is on.
    ///
    /// The closed hi-hat (42) is never moved: it belongs to the drum kit, so a
    /// song's hi-hat keeps playing through its normal strip.
    pub fn set_metronome_routing(&mut self, on: bool, first: u8, other: u8) {
        self.metronome_notes = [false; 128];
        if !on {
            return;
        }
        for note in [first, other] {
            let index = note as usize;
            if index < 128 && note != 42 {
                self.metronome_notes[index] = true;
            }
        }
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

    /// Enables the SoundFont's Auto Balance gains for new notes.
    pub fn set_auto_balance(&mut self, enabled: bool) {
        self.auto_balance = enabled;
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

    /// Sets where each Insert bus goes: 0 = Master, 1..=8 = another bus.
    ///
    /// Cycles are broken and the offending bus is sent to the master instead.
    pub fn set_mixer_bus_routes(&mut self, routes: &[u8; MIXER_BUS_COUNT]) {
        self.mixer_bus_routes = *routes;
        sanitize_bus_routes(&mut self.mixer_bus_routes);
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

    /// Sets the delay and reverb of one effect send.
    pub fn set_send_fx(&mut self, send: usize, settings: &SendFxSettings) {
        if let Some(fx) = self.send_fx.get_mut(send) {
            fx.set_settings(settings);
        }
    }

    /// Sets the EQ/compressor of one effect send.
    pub fn set_send_strip_fx(&mut self, send: usize, settings: &StripFxSettings) {
        if let Some(fx) = self.send_fx.get_mut(send) {
            fx.set_strip_settings(*settings);
        }
    }

    /// Replaces the VST2 insert chain of one effect send.
    pub fn set_send_plugins(&mut self, send: usize, plugins: Vec<Arc<dyn InsertPlugin>>) {
        if let Some(fx) = self.send_fx.get_mut(send) {
            fx.strip.plugins = plugins;
        }
    }

    /// Sets the master insert effects.
    pub fn set_master_fx(&mut self, settings: &StripFxSettings) {
        self.master_fx.set_settings(*settings);
    }

    /// Replaces the VST2 insert chain of the master strip.
    pub fn set_master_plugins(&mut self, plugins: Vec<Arc<dyn InsertPlugin>>) {
        self.master_fx.plugins = plugins;
    }

    /// Sets the master pan (-1 = left, 0 = centre, 1 = right).
    pub fn set_master_pan(&mut self, pan: f32) {
        self.master_pan = pan.clamp(-1.0, 1.0);
    }

    /// Mutes the master output.
    pub fn set_master_mute(&mut self, muted: bool) {
        self.master_mute = muted;
    }

    /// Sets the pan of every effect send return.
    pub fn set_send_pans(&mut self, pans: &[f32; MIXER_SEND_COUNT]) {
        for (slot, pan) in self.mixer_send_pans.iter_mut().zip(pans.iter()) {
            *slot = pan.clamp(-1.0, 1.0);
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
        if let Some(fx) = self.strip_fx.get_mut(strip) {
            fx.plugins = plugins;
        }
    }

    /// Loads or removes one VSTi instrument.
    pub fn set_instrument(&mut self, slot: usize, plugin: Option<Arc<dyn InsertPlugin>>) {
        if let Some(instrument) = self.instruments.get_mut(slot) {
            instrument.plugin = plugin;
            instrument.events.clear();
        }
    }

    /// Queues one MIDI message for a VSTi slot.
    pub fn instrument_midi(&mut self, slot: usize, message: &[u8]) {
        let Some(instrument) = self.instruments.get_mut(slot) else {
            return;
        };
        if instrument.plugin.is_none() || message.is_empty() {
            return;
        }
        // A full queue means the audio thread is not running; drop the oldest
        // event instead of growing without bound.
        const MAX_EVENTS: usize = 4096;
        let mut bytes = [0_u8; 3];
        let length = message.len().min(3);
        bytes[..length].copy_from_slice(&message[..length]);
        if instrument.events.len() >= MAX_EVENTS {
            instrument.events.remove(0);
        }
        instrument.events.push(bytes);
    }

    /// Starts a note on a VSTi slot.
    pub fn instrument_note_on(&mut self, slot: usize, channel: i32, key: i32, velocity: i32) {
        if velocity <= 0 {
            self.instrument_note_off(slot, channel, key);
            return;
        }
        let channel = channel.clamp(0, 15) as u8;
        self.instrument_midi(
            slot,
            &[
                0x90 | channel,
                key.clamp(0, 127) as u8,
                velocity.clamp(0, 127) as u8,
            ],
        );
    }

    /// Releases a note on a VSTi slot.
    pub fn instrument_note_off(&mut self, slot: usize, channel: i32, key: i32) {
        let channel = channel.clamp(0, 15) as u8;
        self.instrument_midi(slot, &[0x80 | channel, key.clamp(0, 127) as u8, 0]);
    }

    /// Stops every note in one channel, or in all 16 channels of a slot.
    pub fn instrument_all_notes_off(&mut self, slot: usize, channel: Option<u8>) {
        let first = channel.unwrap_or(0).min(15);
        let last = channel.unwrap_or(15).min(15);
        for channel in first..=last {
            self.instrument_midi(slot, &[0xB0 | channel, 120, 0]);
            self.instrument_midi(slot, &[0xB0 | channel, 123, 0]);
        }
    }

    /// Removes every VSTi and drops its pending MIDI.
    pub fn clear_instruments(&mut self) {
        for instrument in &mut self.instruments {
            instrument.plugin = None;
            instrument.events.clear();
        }
    }

    /// Puts every VSTi in a clean state: all notes off, controllers reset and
    /// pitch bend centred. Used when a new song takes over the stream.
    pub fn reset_instruments(&mut self) {
        for slot in 0..MIXER_VSTI_COUNT {
            self.instrument_all_notes_off(slot, None);
            for channel in 0u8..16 {
                self.instrument_midi(slot, &[0xB0 | channel, 121, 0]);
                self.instrument_midi(slot, &[0xE0 | channel, 0, 64]);
            }
        }
    }

    /// Replaces the VST2 insert chain of one Insert bus.
    pub fn set_bus_plugins(&mut self, bus: usize, plugins: Vec<Arc<dyn InsertPlugin>>) {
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

    /// Queues decoded stereo audio for the MP3 strip.
    ///
    /// The samples are mixed into the strip on the next render blocks, before
    /// its fader, EQ, sends and bus routing run.
    pub fn push_external_stereo(&mut self, left: &[f32], right: &[f32]) {
        self.push_external_stereo_to(MIXER_MP3_STRIP, left, right);
    }

    /// Queues decoded stereo audio for a chosen strip (MP3 or MP4).
    pub fn push_external_stereo_to(&mut self, strip: usize, left: &[f32], right: &[f32]) {
        let frames = left.len().min(right.len());
        if self.external_left.is_empty() {
            self.external_strip = strip.min(MIXER_STRIP_COUNT - 1);
        }
        self.external_left.extend_from_slice(&left[..frames]);
        self.external_right.extend_from_slice(&right[..frames]);
    }

    /// Queues decoded MKG full-mix audio for its own strip.
    pub fn push_mkg_stereo(&mut self, left: &[f32], right: &[f32]) {
        let frames = left.len().min(right.len());
        self.mkg_left.extend_from_slice(&left[..frames]);
        self.mkg_right.extend_from_slice(&right[..frames]);
    }

    /// Queues one GTMID guitar layer for its own strip.
    pub fn push_gtmid_stereo(&mut self, slot: usize, left: &[f32], right: &[f32]) {
        if slot >= MIXER_GTMID_LAYERS {
            return;
        }
        let frames = left.len().min(right.len());
        self.gtmid_left[slot].extend_from_slice(&left[..frames]);
        self.gtmid_right[slot].extend_from_slice(&right[..frames]);
    }

    /// Queues one-shot sound-effect audio for its own strip.
    pub fn push_sfx_stereo(&mut self, left: &[f32], right: &[f32]) {
        let frames = left.len().min(right.len());
        self.sfx_left.extend_from_slice(&left[..frames]);
        self.sfx_right.extend_from_slice(&right[..frames]);
    }

    /// Drops queued external audio (used after a seek).
    pub fn clear_external(&mut self) {
        self.external_left.clear();
        self.external_right.clear();
        self.external_strip = MIXER_MP3_STRIP;
        self.mkg_left.clear();
        self.mkg_right.clear();
        for slot in 0..MIXER_GTMID_LAYERS {
            self.gtmid_left[slot].clear();
            self.gtmid_right[slot].clear();
        }
        self.sfx_left.clear();
        self.sfx_right.clear();
        // Do not replay pre-seek audio from a compensated path either.
        self.clear_pdc_history();
    }

    /// Drops only the queued MKG audio, keeping any MP3 queue intact.
    pub fn clear_mkg(&mut self) {
        self.mkg_left.clear();
        self.mkg_right.clear();
        self.clear_pdc_history();
    }

    /// Drops only the queued GTMID guitar layers.
    pub fn clear_gtmid(&mut self) {
        for slot in 0..MIXER_GTMID_LAYERS {
            self.gtmid_left[slot].clear();
            self.gtmid_right[slot].clear();
        }
        self.clear_pdc_history();
    }

    /// Drops only the queued sound-effect audio.
    pub fn clear_sfx(&mut self) {
        self.sfx_left.clear();
        self.sfx_right.clear();
        self.clear_pdc_history();
    }

    /// Chooses the strip whose output feeds the spectrum tap.
    pub fn set_spectrum_target(&mut self, target: Option<(u8, usize)>) {
        if self.spectrum_target != target {
            self.spectrum_target = target;
            self.spectrum_pos = 0;
            self.spectrum_bands = [0.0; SPECTRUM_BANDS];
        }
    }

    /// Total latency introduced by plug-in delay compensation, in samples.
    ///
    /// This is the alignment delay applied to the fastest mixer path plus the
    /// latency of the master insert chain, so it is also the delay between a
    /// source sample and the rendered output.
    pub fn pdc_latency(&self) -> usize {
        self.pdc_latency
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
        metronome_notes: &[bool; 128],
        channel: i32,
        key: i32,
    ) -> Option<usize> {
        if channel as usize == Self::PERCUSSION_CHANNEL {
            let note = key.clamp(0, 127) as usize;
            if metronome_notes[note] {
                return Some(MIXER_METRONOME_STRIP);
            }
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
