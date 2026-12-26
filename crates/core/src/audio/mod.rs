pub mod humanize;
pub mod midi_out;
pub mod mixer;
pub mod monitor;
pub mod output;
pub mod player;
pub mod stock;
pub mod tuner;
pub mod wav;

pub use humanize::{
    HUMANIZE_COWBELL_NOTE, HUMANIZE_KICK_NOTES, HUMANIZE_MAX_TIMING_MS, HUMANIZE_MAX_VELOCITY,
    HumanizeCategory, HumanizeOptions,
};
pub use midi_out::{
    DRUM_GROUPS, GROUPS, INTERNAL_PORT, MidiOut, MidiRoute, MidiRouting, VSTI_PORT_PREFIX,
    drum_group, output_ports, program_group, vsti_port_name, vsti_slot_from_name,
};
pub use mixer::{
    AutomationCurve, MIXER_BUSES, MIXER_CHANNELS, MIXER_DEFAULT_BUS_NAMES,
    MIXER_DEFAULT_SEND_NAMES, MIXER_DEFAULT_VSTI_NAMES, MIXER_DRUM_GROUPS, MIXER_DRUM_IMAGES,
    MIXER_DRUM_NAMES, MIXER_FX_TARGETS, MIXER_GROUP_IMAGES, MIXER_GROUP_NAMES, MIXER_GROUPS,
    MIXER_GTMID_BASE, MIXER_GTMID_LAYERS, MIXER_GTMID_NAMES, MIXER_ICON_SLOTS, MIXER_METRONOME,
    MIXER_METRONOME_NAME, MIXER_MKG, MIXER_MKG_NAME, MIXER_MP3, MIXER_MP3_NAME, MIXER_MP4,
    MIXER_MP4_NAME, MIXER_PLUGIN_SLOTS, MIXER_SENDS, MIXER_SFX, MIXER_SFX_NAME,
    MIXER_SPECTRUM_BANDS, MIXER_STRIPS, MIXER_VST_MAX_PARAMETERS, MIXER_VSTI, MIXER_VSTI_BASE,
    MixerAutomation, MixerEqBand, MixerFx, MixerMeters, MixerMonitor, MixerSendFx,
    mixer_drum_group, mixer_group, sanitize_bus_routes, strip_index, true_peak_stereo,
    true_peak_stereo_scaled,
};
pub use monitor::{
    LiveNoteEvent, MidiMonitor, MidiMonitorSnapshot, NoteEventCursor, live_note_time_us,
};
pub use output::{
    AudioDevice, AudioHandle, OutputLinePlan, OutputOptions, device_buffer_range,
    device_output_channels, device_sample_rates, output_devices, start,
};
pub use rustysynth::MIXER_OUTPUT_CHANNELS;
mod media;
pub use media::{decode_sound_effect, estimate_vocal_offset_ms};
pub use player::{Command, MidiOptions, Player, SongLoad};
#[cfg(windows)]
pub mod vst3;
#[cfg(windows)]
mod vst32;
pub use tuner::{DRUM_TUNER_NOTES, DrumTunerNote};
#[cfg(windows)]
pub use vst3::{AudioClassInfo, Vst3Insert, classes as vst3_classes, module_has_class};
#[cfg(windows)]
pub use vst32::BridgedPlugin;
