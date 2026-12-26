mod error;

mod array_math;
mod binary_reader;
mod four_cc;
mod read_counter;

mod generator;
mod generator_type;
mod instrument;
mod instrument_info;
mod instrument_region;
mod loop_mode;
mod preset;
mod preset_info;
mod preset_region;
mod sample_header;
mod soundfont;
mod soundfont_info;
mod soundfont_math;
mod soundfont_parameters;
mod soundfont_sampledata;
mod soundfont_version;
mod zone;
mod zone_info;

mod bi_quad_filter;
mod channel;
mod delay;
mod envelope_stage;
#[cfg(windows)]
pub mod fxp;
mod lfo;
mod modulation_envelope;
mod oscillator;
mod region_ex;
mod region_pair;
mod send_fx;
mod strip_fx;
mod synthesizer;
mod synthesizer_settings;
mod voice;
mod voice_collection;
mod volume_envelope;
#[cfg(windows)]
mod vst;
#[cfg(windows)]
pub mod vst_shared;

mod midifile;
mod midifile_looptype;
mod midifile_sequencer;

mod chorus;
mod reverb;

pub use self::error::MidiFileError;
pub use self::error::SoundFontError;
pub use self::error::SynthesizerError;
pub use self::instrument::Instrument;
pub use self::instrument_region::InstrumentRegion;
pub use self::loop_mode::LoopMode;
pub use self::midifile::MidiFile;
pub use self::midifile_looptype::MidiFileLoopType;
pub use self::midifile_sequencer::MidiFileSequencer;
pub use self::preset::Preset;
pub use self::preset_region::PresetRegion;
pub use self::sample_header::SampleHeader;
pub use self::send_fx::SendFxSettings;
pub use self::soundfont::{SoundFont, SoundFontAnalysis, SoundFontDrumStats, SoundFontPresetStats};
pub use self::soundfont_info::SoundFontInfo;
pub use self::soundfont_version::SoundFontVersion;
pub use self::strip_fx::{eq_response_db, EqBand, StripFxSettings, SHELF_Q};
pub use self::synthesizer::{Synthesizer, MIXER_METRONOME_STRIP, MIXER_OUTPUT_CHANNELS};
pub use self::synthesizer_settings::SynthesizerSettings;
#[cfg(windows)]
pub use self::vst::{dll_machine, InsertPlugin, VstPlugin, MACHINE_X64, MACHINE_X86};
