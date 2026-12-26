//! Minimal VST2 host for the mixer insert slots and VSTi instruments.
//!
//! Only the small part of the VST2 ABI that a host needs is implemented:
//! loading a DLL that matches the host's bitness, running `processReplacing`
//! (or `process` for instruments), delivering MIDI events to instruments, and
//! driving the plug-in editor (the window itself is owned by the caller).
//!
//! 32-bit plug-ins are hosted by the separate `vst-host32` process, which links
//! this crate and talks to the player through [`vst_shared`].
#![cfg(windows)]

use std::ffi::{c_char, c_void, CStr, CString};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

/// `audioMasterSizeWindow`: the plug-in asks the host to resize its editor.
const AUDIO_MASTER_SIZE_WINDOW: i32 = 15;
/// `audioMasterGetDirectory`: the plug-in asks where its DLL lives.
const AUDIO_MASTER_GET_DIRECTORY: i32 = 41;
/// `audioMasterGetSampleRate` / `audioMasterGetBlockSize`.
const AUDIO_MASTER_GET_SAMPLE_RATE: i32 = 16;
const AUDIO_MASTER_GET_BLOCK_SIZE: i32 = 17;

/// Format of the stream that currently drives every loaded plug-in.
static HOST_SAMPLE_RATE_BITS: AtomicU32 = AtomicU32::new(44_100.0f32.to_bits());
static HOST_BLOCK_SIZE: AtomicUsize = AtomicUsize::new(512);

fn plugin_dirs() -> &'static Mutex<std::collections::HashMap<usize, CString>> {
    static DIRS: OnceLock<Mutex<std::collections::HashMap<usize, CString>>> = OnceLock::new();
    DIRS.get_or_init(|| Mutex::new(std::collections::HashMap::new()))
}

/// Pending editor size requests keyed by `AEffect` pointer. VST2 passes the
/// effect handle to the host callback, which has no other way to reach the
/// plug-in object that owns the request slot.
fn resize_slots() -> &'static Mutex<std::collections::HashMap<usize, Arc<AtomicI64>>> {
    static SLOTS: OnceLock<Mutex<std::collections::HashMap<usize, Arc<AtomicI64>>>> =
        OnceLock::new();
    SLOTS.get_or_init(|| Mutex::new(std::collections::HashMap::new()))
}

/// `VstP` magic value of a valid `AEffect`.
const EFFECT_MAGIC: i32 = 0x5673_7450;

const EFF_OPEN: i32 = 0;
const EFF_CLOSE: i32 = 1;
const EFF_SET_SAMPLE_RATE: i32 = 10;
const EFF_SET_BLOCK_SIZE: i32 = 11;
const EFF_MAINS_CHANGED: i32 = 12;
const EFF_EDIT_GET_RECT: i32 = 13;
const EFF_EDIT_OPEN: i32 = 14;
const EFF_EDIT_CLOSE: i32 = 15;
const EFF_EDIT_IDLE: i32 = 19;
const EFF_EDIT_TOP: i32 = 20;
const EFF_GET_EFFECT_NAME: i32 = 45;
const EFF_GET_VENDOR_STRING: i32 = 47;
const EFF_GET_CHUNK: i32 = 23;
const EFF_SET_CHUNK: i32 = 24;
const EFF_FLAGS_HAS_EDITOR: i32 = 1;
const EFF_FLAGS_CAN_REPLACING: i32 = 16;
/// `effFlagsIsSynth`: the plug-in is an instrument and needs MIDI input.
const EFF_FLAGS_IS_SYNTH: i32 = 256;
/// `effProcessEvents`: delivers a [`VstEvents`] list before processing.
const EFF_PROCESS_EVENTS: i32 = 25;
/// `kVstMidiType`.
const VST_MIDI_TYPE: i32 = 1;
/// Errors from `process`/`processReplacing` and the block size.
const VST_MIDI_EVENT_SIZE: usize = 32;

/// PE machine type of a 32-bit x86 DLL.
pub const MACHINE_X86: u16 = 0x014c;
/// PE machine type of a 64-bit x64 DLL.
pub const MACHINE_X64: u16 = 0x8664;

// VST2 uses the C calling convention on Windows. On x64 `extern "C"` and
// `extern "system"` are identical; on x86 the difference matters (stdcall
// would corrupt the stack).
type Dispatcher = unsafe extern "C" fn(*mut AEffect, i32, i32, isize, *mut c_void, f32) -> isize;
type Process = unsafe extern "C" fn(*mut AEffect, *const *const f32, *mut *mut f32, i32);
type SetParameter = unsafe extern "C" fn(*mut AEffect, i32, f32);
type GetParameter = unsafe extern "C" fn(*mut AEffect, i32) -> f32;

#[repr(C)]
struct AEffect {
    magic: i32,
    dispatcher: Dispatcher,
    process: Option<Process>,
    set_parameter: Option<SetParameter>,
    get_parameter: Option<GetParameter>,
    num_programs: i32,
    num_params: i32,
    num_inputs: i32,
    num_outputs: i32,
    flags: i32,
    ptr1: isize,
    ptr2: isize,
    initial_delay: i32,
    real_qualities: i32,
    off_qualities: i32,
    io_ratio: f32,
    object: *mut c_void,
    user: *mut c_void,
    unique_id: i32,
    version: i32,
    process_replacing: Option<Process>,
    process_double_replacing: Option<Process>,
}

#[repr(C)]
struct ERect {
    top: i16,
    left: i16,
    bottom: i16,
    right: i16,
}

#[repr(C)]
struct VstMidiEvent {
    type_: i32,
    byte_size: i32,
    delta_frames: i32,
    flags: i32,
    note_length: i32,
    note_offset: i32,
    midi_data: [u8; 4],
    detune: i8,
    note_off_velocity: u8,
    reserved1: u8,
    reserved2: u8,
}

#[repr(C)]
struct VstEvents {
    num_events: i32,
    reserved: isize,
    events: [*mut VstMidiEvent; 2],
}

#[repr(C)]
struct VstTimeInfo {
    sample_pos: f64,
    sample_rate: f64,
    nano_seconds: f64,
    ppq_pos: f64,
    tempo: f64,
    bar_start_pos: f64,
    cycle_start_pos: f64,
    cycle_end_pos: f64,
    time_sig_numerator: i32,
    time_sig_denominator: i32,
    sync_mode: i32,
    flags: i32,
}

static TIME_INFO: VstTimeInfo = VstTimeInfo {
    sample_pos: 0.0,
    sample_rate: 44_100.0,
    nano_seconds: 0.0,
    ppq_pos: 0.0,
    tempo: 120.0,
    bar_start_pos: 0.0,
    cycle_start_pos: 0.0,
    cycle_end_pos: 0.0,
    time_sig_numerator: 4,
    time_sig_denominator: 4,
    sync_mode: 0,
    flags: (1 << 9) | (1 << 10) | (1 << 13), // ppq, tempo, time signature valid
};

unsafe extern "C" fn audio_master(
    effect: *mut AEffect,
    opcode: i32,
    index: isize,
    value: isize,
    ptr: *mut c_void,
    _opt: f32,
) -> isize {
    match opcode {
        1 => 2400,                                      // audioMasterVersion
        3 => 0,                                         // audioMasterIdle
        4 => 0,                                         // audioMasterPinConnected
        6 => 1,                                         // audioMasterWantMidi
        7 => &TIME_INFO as *const VstTimeInfo as isize, // audioMasterGetTime
        10 => 1_200_000,                                // audioMasterTempoAt (120 bpm * 10000)
        11 => 5000,                                     // audioMasterGetNumAutomatableParameters
        12 => 1,                                        // audioMasterGetParameterQuantization
        13 => 0,                                        // audioMasterIOChanged
        14 => 1,                                        // audioMasterNeedIdle
        AUDIO_MASTER_SIZE_WINDOW => {
            // audioMasterSizeWindow: width in `index`, height in `value`.
            let width = index as i32;
            let height = value as i32;
            if width > 0 && height > 0 && !effect.is_null() {
                if let Some(slot) = resize_slots()
                    .lock()
                    .ok()
                    .and_then(|slots| slots.get(&(effect as usize)).cloned())
                {
                    slot.store(
                        ((width as i64) << 32) | (height as u32 as i64),
                        Ordering::Relaxed,
                    );
                }
            }
            1
        }
        AUDIO_MASTER_GET_SAMPLE_RATE => {
            f32::from_bits(HOST_SAMPLE_RATE_BITS.load(Ordering::Relaxed)) as isize
        }
        AUDIO_MASTER_GET_BLOCK_SIZE => HOST_BLOCK_SIZE.load(Ordering::Relaxed) as isize,
        18 | 19 => 0, // input/output latency
        20 | 21 => 0, // previous/next plug
        22 => 1,      // audioMasterWillReplaceOrAccumulate
        23 => 2,      // audioMasterGetCurrentProcessLevel (realtime)
        24 => 1,      // audioMasterGetAutomationState (read)
        25..=31 => 0, // offline / speaker arrangement
        47 => {
            if !ptr.is_null() {
                let text = b"DontreeCrab\0";
                std::ptr::copy_nonoverlapping(text.as_ptr(), ptr as *mut u8, text.len());
            }
            0
        }
        48 => {
            if !ptr.is_null() {
                let text = b"DontreeCrab\0";
                std::ptr::copy_nonoverlapping(text.as_ptr(), ptr as *mut u8, text.len());
            }
            0
        }
        49 => 1, // vendor version
        50 => 0, // vendor specific
        51 => {
            // audioMasterCanDo: `ptr` is a C string naming a capability.
            if ptr.is_null() {
                return 0;
            }
            let capability = CStr::from_ptr(ptr as *const c_char).to_string_lossy();
            let supported = matches!(
                capability.as_ref(),
                "sendVstEvents"
                    | "sendVstMidiEvent"
                    | "receiveVstEvents"
                    | "receiveVstMidiEvent"
                    | "receiveVstTimeInfo"
                    | "sizeWindow"
                    | "startStopProcess"
                    | "conformantProcess"
            );
            supported as isize
        }
        52 => 1,      // audioMasterGetLanguage (English)
        39 | 40 => 0, // window open/close
        AUDIO_MASTER_GET_DIRECTORY => {
            if effect.is_null() {
                return 0;
            }
            plugin_dirs()
                .lock()
                .ok()
                .and_then(|dirs| {
                    dirs.get(&(effect as usize))
                        .map(|dir| dir.as_ptr() as isize)
                })
                .unwrap_or(0)
        }
        42..=46 => 0, // display/edit/file selectors
        _ => 0,
    }
}

/// A loaded VST2 plug-in whose bitness matches the current process.
pub struct VstPlugin {
    effect: *mut AEffect,
    library: Option<libloading::Library>,
    name: String,
    vendor: String,
    closed: AtomicBool,
    /// Sample rate bits and block size already sent to the plug-in, so a
    /// re-inserted chain does not repeat a heavy format change.
    prepared: Mutex<Option<(u32, usize)>>,
    /// Pending editor size request from `audioMasterSizeWindow`, packed as
    /// `(width << 32) | height`.
    resize: Arc<AtomicI64>,
}

// The effect pointer is only used by the audio/editor calls, which are
// serialized by the plug-in's own internal locking.
unsafe impl Send for VstPlugin {}
unsafe impl Sync for VstPlugin {}

impl std::fmt::Debug for VstPlugin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VstPlugin")
            .field("name", &self.name)
            .finish()
    }
}

/// A stereo plug-in that can sit in a mixer strip's chain or act as a VSTi.
///
/// The 64-bit host implements this directly with [`VstPlugin`]; the 32-bit
/// bridge implements it by forwarding blocks to its helper process.
pub trait InsertPlugin: Send + Sync + std::fmt::Debug {
    /// Display name reported by the plug-in.
    fn name(&self) -> &str;
    /// Vendor reported by the plug-in (empty when unknown).
    fn vendor(&self) -> &str {
        ""
    }
    /// VST2 unique id (`AEffect::uniqueID`); 0 for other formats/unknown.
    fn unique_id(&self) -> u32 {
        0
    }
    /// VST3 audio processor class id; `None` for VST2 or unknown.
    fn uid(&self) -> Option<String> {
        None
    }
    /// Opaque plug-in state for the mixer config (VST2 chunk / VST3 state).
    fn state_blob(&self) -> Option<Vec<u8>> {
        None
    }
    /// Restores a blob returned by [`Self::state_blob`]. Returns false when
    /// the format or the plug-in does not support it.
    fn restore_state_blob(&self, _data: &[u8]) -> bool {
        false
    }
    /// Updates the sample rate and block size used for processing.
    fn prepare(&self, sample_rate: f32, block_size: usize);
    /// Latency introduced by the plug-in, in samples at the current sample
    /// rate. Used for plug-in delay compensation.
    fn latency(&self) -> usize {
        0
    }
    /// True when the native editor must be created on the host's main/UI
    /// thread (VST3 editors commonly require this).
    fn needs_main_thread_editor(&self) -> bool {
        false
    }
    /// Resizes the native editor view to the host client size.
    fn set_editor_bounds(&self, _width: i32, _height: i32) {}
    /// Returns a pending editor resize request from the plug-in.
    fn take_editor_resize_request(&self) -> Option<(i32, i32)> {
        None
    }
    /// True when the editor accepts a host- or plug-in-driven size change.
    fn editor_can_resize(&self) -> bool {
        false
    }
    /// Saves the plug-in state as a standard preset file
    /// (`.vstpreset` for VST3, `.fxp` for VST2).
    fn save_preset(&self, _path: &Path) -> Result<(), String> {
        Err("this plug-in format does not support preset files".to_owned())
    }
    /// Loads a standard preset file into the running plug-in.
    fn load_preset(&self, _path: &Path) -> Result<(), String> {
        Err("this plug-in format does not support preset files".to_owned())
    }
    /// True once when the host should call [`Self::recover`] from the UI
    /// thread (a bridged plug-in whose helper stopped answering).
    fn needs_recovery(&self) -> bool {
        false
    }
    /// Restarts the plug-in's out-of-process host, if it has one.
    fn recover(&self) {}
    /// Processes a stereo block in place.
    fn process(&self, left: &mut [f32], right: &mut [f32]);
    /// Processes a stereo block with the strip's sidechain detector signal
    /// (mono, one sample per frame), when one is available.
    fn process_with_sidechain(
        &self,
        left: &mut [f32],
        right: &mut [f32],
        _sidechain: Option<&[f32]>,
    ) {
        self.process(left, right);
    }
    /// True when this plug-in is an instrument (needs MIDI, no dry input).
    fn is_instrument(&self) -> bool {
        false
    }
    /// Queues one MIDI message for the next processed block.
    fn send_midi(&self, _message: &[u8]) {}
    /// Renders a stereo instrument block from silence.
    ///
    /// The default implementation clears the buffers and processes them, so a
    /// simple instrument that writes its output through [`Self::process`]
    /// works without extra code.
    fn process_instrument(&self, left: &mut [f32], right: &mut [f32]) {
        left.fill(0.0);
        right.fill(0.0);
        self.process(left, right);
    }
    /// Gives an instrument a chance to start its audio engine before the first
    /// routed note. Most plug-ins are ready after [`Self::prepare`]; a few only
    /// start rendering once their editor view has been attached. The player
    /// calls this on the UI thread after a slot is loaded and restored.
    fn warm_up(&self) {}
    /// Whether the plug-in has an editor.
    fn has_editor(&self) -> bool;
    /// Editor client size in pixels.
    fn editor_size(&self) -> (i32, i32);
    /// Opens the editor; `parent` is a host window handle, or 0 when the
    /// plug-in lives in another process and creates its own window.
    fn open_editor(&self, parent: isize) -> bool;
    /// Closes the editor.
    fn close_editor(&self);
    /// Lets the editor run its idle loop.
    fn editor_idle(&self);
    /// True when the editor is a separate top-level window that the host does
    /// not own.
    fn external_editor(&self) -> bool {
        false
    }
    /// Number of automatable parameters (0 when the plug-in has none).
    fn parameter_count(&self) -> usize {
        0
    }
    /// Reads the current value of every parameter.
    fn parameters(&self) -> Vec<f32> {
        Vec::new()
    }
    /// Applies parameter values saved earlier.
    fn set_parameters(&self, values: &[f32]) {
        let _ = values;
    }
    /// Optional meter value for stock plug-ins (0.0 = no reading; for the
    /// limiter it is the current gain reduction, 0.0..1.0).
    fn meter(&self) -> f32 {
        0.0
    }
    /// Optional post-processing stereo level meter (linear peak, left/right)
    /// used by vintage-style VU meters. Defaults to silence.
    fn output_meter(&self) -> (f32, f32) {
        (0.0, 0.0)
    }

    /// Recent L/R sample pairs for a phase scope / goniometer display.
    /// Defaults to empty (not an analyser).
    fn phase_scope(&self) -> Vec<(f32, f32)> {
        Vec::new()
    }

    /// Recent normalised frequency-band levels (0..1) for a spectrum display.
    /// Defaults to empty (not an analyser).
    fn spectrum(&self) -> Vec<f32> {
        Vec::new()
    }

    /// Loudness meter values: (short-term LUFS, integrated LUFS, true peak dBFS).
    /// Defaults to silence (not a meter).
    fn loudness(&self) -> (f32, f32, f32) {
        (-100.0, -100.0, -100.0)
    }

    /// Current gain applied by an automatic level rider, in dB.
    /// Defaults to 0.0 (not a rider).
    fn rider_gain(&self) -> f32 {
        0.0
    }

    /// Chromatic tuner values: (frequency Hz, nearest MIDI note, cents).
    /// Defaults to no signal (0.0, 0.0, 0.0).
    fn tuner(&self) -> (f32, f32, f32) {
        (0.0, 0.0, 0.0)
    }

    /// Called on the UI thread right after set_parameters() so plug-ins can
    /// precompute parameter-dependent tables away from the audio callback.
    fn parameters_changed(&self) {}

    /// Called after prepare() so plug-ins can rebuild sample-rate dependent
    /// tables on the calling thread (normally startup, before playback).
    fn after_prepare(&self, _sample_rate: f32) {}

    /// Load an external WAV impulse response for this plug-in.
    fn load_ir_file(&self, _path: &str) -> Result<String, String> {
        Err("external IR is not supported by this plug-in".to_owned())
    }

    /// Name of the currently loaded external impulse response.
    fn ir_name(&self) -> String {
        String::new()
    }

    /// Recent mono waveform samples for an oscilloscope display.
    fn waveform(&self) -> Vec<f32> {
        Vec::new()
    }

    /// Scrolling spectrogram history, oldest column first (48 bands per column).
    fn spectrogram(&self) -> Vec<f32> {
        Vec::new()
    }

    /// Clear the recorded loop of a looper plug-in.
    fn looper_clear(&self) {}

    /// Looper progress: (loop length in seconds, play/record head in seconds).
    fn looper_progress(&self) -> (f32, f32) {
        (0.0, 0.0)
    }
}

impl InsertPlugin for VstPlugin {
    fn name(&self) -> &str {
        VstPlugin::name(self)
    }

    fn vendor(&self) -> &str {
        VstPlugin::vendor(self)
    }

    fn unique_id(&self) -> u32 {
        VstPlugin::unique_id(self) as u32
    }

    fn state_blob(&self) -> Option<Vec<u8>> {
        self.state_chunk(1)
    }

    fn restore_state_blob(&self, data: &[u8]) -> bool {
        self.set_state_chunk(1, data)
    }

    fn prepare(&self, sample_rate: f32, block_size: usize) {
        VstPlugin::prepare(self, sample_rate, block_size);
    }

    fn latency(&self) -> usize {
        VstPlugin::latency(self)
    }

    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        VstPlugin::process(self, left, right);
    }

    fn has_editor(&self) -> bool {
        VstPlugin::has_editor(self)
    }

    fn editor_size(&self) -> (i32, i32) {
        VstPlugin::editor_size(self)
    }

    fn open_editor(&self, parent: isize) -> bool {
        VstPlugin::open_editor(self, parent)
    }

    fn close_editor(&self) {
        VstPlugin::close_editor(self);
    }

    fn take_editor_resize_request(&self) -> Option<(i32, i32)> {
        VstPlugin::take_editor_resize_request(self)
    }

    fn save_preset(&self, path: &Path) -> Result<(), String> {
        VstPlugin::save_preset(self, path)
    }

    fn load_preset(&self, path: &Path) -> Result<(), String> {
        VstPlugin::load_preset(self, path)
    }

    fn editor_idle(&self) {
        VstPlugin::editor_idle(self);
    }

    fn parameter_count(&self) -> usize {
        VstPlugin::parameter_count(self)
    }

    fn parameters(&self) -> Vec<f32> {
        VstPlugin::parameters(self)
    }

    fn set_parameters(&self, values: &[f32]) {
        VstPlugin::set_parameters(self, values);
    }

    fn is_instrument(&self) -> bool {
        VstPlugin::is_instrument(self)
    }

    fn send_midi(&self, message: &[u8]) {
        VstPlugin::send_midi(self, message);
    }

    fn process_instrument(&self, left: &mut [f32], right: &mut [f32]) {
        VstPlugin::process_instrument(self, left, right);
    }
}

/// Reads the PE machine type of a DLL.
///
/// `MACHINE_X86` means a 32-bit plug-in (needs the `vst-host32` bridge),
/// `MACHINE_X64` means a 64-bit plug-in that can be loaded in-process.
pub fn dll_machine(path: &Path) -> Result<u16, String> {
    use std::io::{Read, Seek, SeekFrom};

    let not_a_dll = || format!("{} is not a Windows DLL", path.display());
    let mut file = std::fs::File::open(path)
        .map_err(|error| format!("opening {}: {error}", path.display()))?;
    let mut dos = [0_u8; 64];
    file.read_exact(&mut dos).map_err(|_| not_a_dll())?;
    if &dos[0..2] != b"MZ" {
        return Err(not_a_dll());
    }
    let offset = u32::from_le_bytes([dos[0x3C], dos[0x3D], dos[0x3E], dos[0x3F]]) as u64;
    file.seek(SeekFrom::Start(offset))
        .map_err(|_| not_a_dll())?;
    let mut header = [0_u8; 6];
    file.read_exact(&mut header).map_err(|_| not_a_dll())?;
    if &header[0..4] != b"PE\0\0" {
        return Err(not_a_dll());
    }
    Ok(u16::from_le_bytes([header[4], header[5]]))
}

impl VstPlugin {
    /// Loads a VST2 effect DLL of the same bitness as this process and
    /// initializes it for `sample_rate`.
    pub fn load(path: &Path, sample_rate: f32, block_size: usize) -> Result<Arc<Self>, String> {
        Self::load_for_role(path, sample_rate, block_size, false)
    }

    /// Loads a VST2 instrument DLL (no audio input, MIDI-driven output).
    pub fn load_instrument(
        path: &Path,
        sample_rate: f32,
        block_size: usize,
    ) -> Result<Arc<Self>, String> {
        Self::load_for_role(path, sample_rate, block_size, true)
    }

    fn load_for_role(
        path: &Path,
        sample_rate: f32,
        block_size: usize,
        instrument: bool,
    ) -> Result<Arc<Self>, String> {
        let file_name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        let machine = dll_machine(path)?;
        let expected = if cfg!(target_pointer_width = "64") {
            MACHINE_X64
        } else {
            MACHINE_X86
        };
        if machine != expected {
            return Err(format!(
                "{file_name} is a {}-bit plug-in and this host is {}-bit.",
                if machine == MACHINE_X86 { 32 } else { 64 },
                if cfg!(target_pointer_width = "64") {
                    64
                } else {
                    32
                }
            ));
        }
        unsafe {
            HOST_SAMPLE_RATE_BITS.store(sample_rate.to_bits(), Ordering::Relaxed);
            HOST_BLOCK_SIZE.store(block_size, Ordering::Relaxed);
            let library = libloading::Library::new(path)
                .map_err(|error| format!("loading {}: {error}", path.display()))?;
            let entry: libloading::Symbol<unsafe extern "C" fn(*mut c_void) -> *mut AEffect> =
                library
                    .get(b"VSTPluginMain\0")
                    .or_else(|_| library.get(b"main\0"))
                    .map_err(|error| format!("not a VST2 plug-in: {error}"))?;
            let effect = entry(audio_master as *mut c_void);
            if effect.is_null() {
                return Err("the plug-in returned no effect".to_owned());
            }
            if (*effect).magic != EFFECT_MAGIC {
                return Err("invalid VST2 effect structure".to_owned());
            }
            if let Some(parent) = path.parent() {
                let mut directory = parent.to_string_lossy().into_owned();
                if !directory.ends_with('\\') && !directory.ends_with('/') {
                    directory.push('\\');
                }
                if let Ok(directory) = CString::new(directory) {
                    if let Ok(mut dirs) = plugin_dirs().lock() {
                        dirs.insert(effect as usize, directory);
                    }
                }
            }
            let mut plugin = Self {
                effect,
                library: Some(library),
                name: String::new(),
                vendor: String::new(),
                closed: AtomicBool::new(false),
                prepared: Mutex::new(None),
                resize: Arc::new(AtomicI64::new(0)),
            };
            if let Ok(mut slots) = resize_slots().lock() {
                slots.insert(effect as usize, plugin.resize.clone());
            }
            plugin.dispatch(EFF_OPEN, 0, 0, std::ptr::null_mut(), 0.0);
            let has_input = (*effect).num_inputs > 0;
            let is_synth = (*effect).flags & EFF_FLAGS_IS_SYNTH != 0;
            if instrument {
                // A VSTi reports `effFlagsIsSynth`; a few old instruments
                // only leave `num_inputs` at zero, so accept either.
                if has_input && !is_synth {
                    return Err(format!("{file_name} is an effect, not a VSTi instrument"));
                }
            } else if !has_input {
                // Returning drops `plugin`; its Drop closes the effect and
                // keeps the DLL loaded (unloading a VST2 in-process is unsafe).
                return Err(format!(
                    "{file_name} is an instrument (no audio input); the mixer \
                     slots only accept effects"
                ));
            }
            plugin.prepare(sample_rate, block_size);
            let can_process = (*effect).process_replacing.is_some() || (*effect).process.is_some();
            if instrument {
                if !can_process {
                    return Err("the instrument has no process function".to_owned());
                }
            } else if !plugin.supports_replacing() {
                return Err("the plug-in does not support processReplacing".to_owned());
            }
            plugin.start_process();
            plugin.name = plugin.text(EFF_GET_EFFECT_NAME);
            plugin.vendor = plugin.text(EFF_GET_VENDOR_STRING);
            Ok(Arc::new(plugin))
        }
    }

    unsafe fn dispatch(
        &self,
        opcode: i32,
        index: i32,
        value: isize,
        ptr: *mut c_void,
        opt: f32,
    ) -> isize {
        ((*self.effect).dispatcher)(self.effect, opcode, index, value, ptr, opt)
    }

    fn text(&self, opcode: i32) -> String {
        let mut buffer = [0_u8; 256];
        let written =
            unsafe { self.dispatch(opcode, 0, 0, buffer.as_mut_ptr() as *mut c_void, 0.0) };
        if written <= 0 {
            return String::new();
        }
        unsafe { CStr::from_ptr(buffer.as_ptr() as *const c_char) }
            .to_string_lossy()
            .into_owned()
    }

    /// Sets the sample rate / block size used by the audio engine.
    pub fn prepare(&self, sample_rate: f32, block_size: usize) {
        HOST_SAMPLE_RATE_BITS.store(sample_rate.to_bits(), Ordering::Relaxed);
        HOST_BLOCK_SIZE.store(block_size, Ordering::Relaxed);
        let key = (sample_rate.to_bits(), block_size);
        let mut prepared = self
            .prepared
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if *prepared == Some(key) {
            return;
        }
        unsafe {
            self.dispatch(EFF_SET_SAMPLE_RATE, 0, 0, std::ptr::null_mut(), sample_rate);
            self.dispatch(
                EFF_SET_BLOCK_SIZE,
                0,
                block_size as isize,
                std::ptr::null_mut(),
                0.0,
            );
            self.dispatch(EFF_MAINS_CHANGED, 0, 1, std::ptr::null_mut(), 0.0);
        }
        *prepared = Some(key);
    }

    pub fn name(&self) -> &str {
        if self.name.is_empty() {
            "VST2"
        } else {
            &self.name
        }
    }

    pub fn vendor(&self) -> &str {
        &self.vendor
    }

    pub fn has_editor(&self) -> bool {
        unsafe { (*self.effect).flags & EFF_FLAGS_HAS_EDITOR != 0 }
    }

    pub fn supports_replacing(&self) -> bool {
        unsafe { (*self.effect).flags & EFF_FLAGS_CAN_REPLACING != 0 }
    }

    /// Latency reported by the plug-in (`AEffect::initialDelay`), in samples.
    ///
    /// VST2 plug-ins update this field after a format change; it is read on
    /// every render block so a look-ahead change is picked up.
    pub fn latency(&self) -> usize {
        unsafe { (*self.effect).initial_delay.max(0) as usize }
    }

    /// Processes a stereo block in place.
    pub fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let Some(process) = (unsafe { (*self.effect).process_replacing }) else {
            return;
        };
        let frames = left.len().min(right.len()) as i32;
        if frames <= 0 {
            return;
        }
        let left_ptr = left.as_mut_ptr();
        let right_ptr = right.as_mut_ptr();
        let inputs = [left_ptr as *const f32, right_ptr as *const f32];
        let mut outputs = [left_ptr, right_ptr];
        unsafe {
            process(self.effect, inputs.as_ptr(), outputs.as_mut_ptr(), frames);
        }
    }

    /// True when the VST2 plug-in is an instrument: it either sets
    /// `effFlagsIsSynth` or reports no audio input.
    pub fn is_instrument(&self) -> bool {
        unsafe { (*self.effect).flags & EFF_FLAGS_IS_SYNTH != 0 || (*self.effect).num_inputs <= 0 }
    }

    /// Delivers one MIDI message through `effProcessEvents`.
    ///
    /// Only channel messages (note on/off, controller, program, pressure and
    /// pitch bend) are forwarded; system messages are ignored.
    pub fn send_midi(&self, message: &[u8]) {
        if message.len() < 3 {
            return;
        }
        let mut event = VstMidiEvent {
            type_: VST_MIDI_TYPE,
            byte_size: VST_MIDI_EVENT_SIZE as i32,
            delta_frames: 0,
            flags: 0,
            note_length: 0,
            note_offset: 0,
            midi_data: [message[0], message[1], message[2], 0],
            detune: 0,
            note_off_velocity: 0,
            reserved1: 0,
            reserved2: 0,
        };
        let mut events = VstEvents {
            num_events: 1,
            reserved: 0,
            events: [&mut event, std::ptr::null_mut()],
        };
        unsafe {
            self.dispatch(
                EFF_PROCESS_EVENTS,
                0,
                0,
                &mut events as *mut VstEvents as *mut c_void,
                0.0,
            );
        }
    }

    /// Renders a VSTi block from silence.
    ///
    /// Instruments usually implement `process` rather than
    /// `processReplacing`; both entry points are supported.
    pub fn process_instrument(&self, left: &mut [f32], right: &mut [f32]) {
        let frames = left.len().min(right.len()) as i32;
        if frames <= 0 {
            return;
        }
        left.fill(0.0);
        right.fill(0.0);
        let left_ptr = left.as_mut_ptr();
        let right_ptr = right.as_mut_ptr();
        let inputs = [left_ptr as *const f32, right_ptr as *const f32];
        let mut outputs = [left_ptr, right_ptr];
        unsafe {
            // A pure instrument has no input buses; pass null like other VST2
            // hosts so plug-ins that check the pointer are happy.
            let input_ptr = if (*self.effect).num_inputs > 0 {
                inputs.as_ptr()
            } else {
                std::ptr::null()
            };
            if let Some(process) = (*self.effect).process_replacing {
                process(self.effect, input_ptr, outputs.as_mut_ptr(), frames);
            } else if let Some(process) = (*self.effect).process {
                process(self.effect, input_ptr, outputs.as_mut_ptr(), frames);
            }
        }
    }

    /// VST2 unique id of the plug-in (`AEffect::uniqueID`).
    pub fn unique_id(&self) -> i32 {
        unsafe { (*self.effect).unique_id }
    }

    /// VST2 version of the plug-in (`AEffect::version`).
    pub fn plugin_version(&self) -> i32 {
        unsafe { (*self.effect).version }
    }

    /// Number of automatable parameters (0 when the plug-in has none).
    pub fn parameter_count(&self) -> usize {
        unsafe { (*self.effect).num_params.max(0) as usize }
    }

    /// Reads the name of one parameter (VST2 `effGetParamName`).
    pub fn parameter_name(&self, index: i32) -> String {
        let mut buffer = [0_u8; 256];
        let written =
            unsafe { self.dispatch(8, index, 0, buffer.as_mut_ptr() as *mut c_void, 0.0) };
        if written <= 0 {
            return String::new();
        }
        unsafe { CStr::from_ptr(buffer.as_ptr() as *const c_char) }
            .to_string_lossy()
            .into_owned()
    }

    /// Reads the current value of every parameter.
    pub fn parameters(&self) -> Vec<f32> {
        let count = self.parameter_count();
        if count == 0 {
            return Vec::new();
        }
        let Some(get) = (unsafe { (*self.effect).get_parameter }) else {
            return Vec::new();
        };
        (0..count)
            .map(|index| unsafe { get(self.effect, index as i32) })
            .collect()
    }

    /// Applies parameter values saved earlier; extra values are ignored.
    pub fn set_parameters(&self, values: &[f32]) {
        if values.is_empty() {
            return;
        }
        let Some(set) = (unsafe { (*self.effect).set_parameter }) else {
            return;
        };
        for (index, value) in values.iter().take(self.parameter_count()).enumerate() {
            if value.is_finite() {
                unsafe { set(self.effect, index as i32, *value) };
            }
        }
    }

    /// Reads the plug-in state as an opaque chunk (VST2 `effGetChunk`).
    ///
    /// `index` 1 asks for the current program (what an FXP stores); 0 asks for
    /// the whole bank. Returns `None` when the plug-in does not export a
    /// chunk.
    pub fn state_chunk(&self, index: i32) -> Option<Vec<u8>> {
        let mut data: *mut c_void = std::ptr::null_mut();
        let size = unsafe {
            self.dispatch(
                EFF_GET_CHUNK,
                index,
                0,
                &mut data as *mut _ as *mut c_void,
                0.0,
            )
        };
        if size <= 0 || data.is_null() {
            return None;
        }
        // SAFETY: the plug-in returned a pointer to `size` readable bytes that
        // stay valid until the next state change.
        Some(unsafe { std::slice::from_raw_parts(data as *const u8, size as usize) }.to_vec())
    }

    /// Restores a chunk read by [`Self::state_chunk`].
    pub fn set_state_chunk(&self, index: i32, data: &[u8]) -> bool {
        if data.is_empty() {
            return false;
        }
        // Some plug-ins modify the block in place, so hand them a copy.
        let mut copy = data.to_vec();
        let written = unsafe {
            self.dispatch(
                EFF_SET_CHUNK,
                index,
                copy.len() as isize,
                copy.as_mut_ptr() as *mut c_void,
                0.0,
            )
        };
        written != 0
    }

    /// Editor client size in pixels.
    pub fn editor_size(&self) -> (i32, i32) {
        let mut rect: *mut ERect = std::ptr::null_mut();
        unsafe {
            self.dispatch(
                EFF_EDIT_GET_RECT,
                0,
                0,
                &mut rect as *mut _ as *mut c_void,
                0.0,
            );
            if !rect.is_null() {
                let width = ((*rect).right - (*rect).left).max(120) as i32;
                let height = ((*rect).bottom - (*rect).top).max(80) as i32;
                return (width, height);
            }
        }
        (480, 360)
    }

    pub fn open_editor(&self, parent: isize) -> bool {
        if !self.has_editor() {
            return false;
        }
        let opened = unsafe { self.dispatch(EFF_EDIT_OPEN, 0, 0, parent as *mut c_void, 0.0) != 0 };
        if opened {
            // Bring the plug-in's own window to the front; some editors also
            // finish their layout on this call.
            unsafe {
                self.dispatch(EFF_EDIT_TOP, 0, 0, std::ptr::null_mut(), 0.0);
            }
        }
        opened
    }

    pub fn close_editor(&self) {
        unsafe {
            self.dispatch(EFF_EDIT_CLOSE, 0, 0, std::ptr::null_mut(), 0.0);
        }
    }

    pub fn editor_idle(&self) {
        unsafe {
            self.dispatch(EFF_EDIT_IDLE, 0, 0, std::ptr::null_mut(), 0.0);
        }
    }

    /// Saves the plug-in state as a standard VST2 FXP program.
    ///
    /// A chunk (`FPCh`) is preferred because it carries the complete state,
    /// including anything the plug-in keeps outside its parameters. Plug-ins
    /// without a chunk fall back to a parameter list (`FxCk`).
    pub fn save_preset(&self, path: &Path) -> Result<(), String> {
        let name = path
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default();
        let unique_id = self.unique_id();
        let version = self.plugin_version();
        let bytes = if let Some(chunk) = self.state_chunk(1) {
            crate::fxp::chunk_bytes(&chunk, unique_id, version, &name)
        } else {
            let params = self.parameters();
            if params.is_empty() {
                return Err(format!(
                    "{} reports neither a state chunk nor automatable parameters",
                    self.name()
                ));
            }
            crate::fxp::param_bytes(&params, unique_id, version, &name)
        };
        std::fs::write(path, bytes).map_err(|error| format!("writing {}: {error}", path.display()))
    }

    /// Loads a standard VST2 FXP program (parameter or chunk form).
    pub fn load_preset(&self, path: &Path) -> Result<(), String> {
        let bytes =
            std::fs::read(path).map_err(|error| format!("reading {}: {error}", path.display()))?;
        match crate::fxp::parse(&bytes)? {
            crate::fxp::FxpProgram::Params(params) => self.set_parameters(&params),
            crate::fxp::FxpProgram::Chunk(chunk) => {
                if !self.set_state_chunk(1, &chunk) {
                    return Err(format!("{} did not accept the preset chunk", self.name()));
                }
            }
        }
        Ok(())
    }

    /// Takes a pending editor size request made with
    /// `audioMasterSizeWindow` (the plug-in's own zoom or resize grip).
    pub fn take_editor_resize_request(&self) -> Option<(i32, i32)> {
        let packed = self.resize.swap(0, Ordering::Relaxed);
        if packed == 0 {
            return None;
        }
        let width = (packed >> 32) as i32;
        let height = packed as u32 as i32;
        (width > 0 && height > 0).then_some((width, height))
    }

    /// Tells the plug-in that processing starts (VST2 `effStartProcess`).
    pub fn start_process(&self) {
        unsafe {
            self.dispatch(71, 0, 0, std::ptr::null_mut(), 0.0);
        }
    }

    /// Tells the plug-in that the host is closing it (VST2 `effClose`).
    ///
    /// The separate helper process calls this before it exits; the regular
    /// `Drop` does the same when the list of inserts is rebuilt.
    pub fn close(&self) {
        if !self.closed.swap(true, Ordering::SeqCst) {
            unsafe {
                self.dispatch(72, 0, 0, std::ptr::null_mut(), 0.0);
                self.dispatch(EFF_CLOSE, 0, 0, std::ptr::null_mut(), 0.0);
            }
        }
    }
}

impl Drop for VstPlugin {
    fn drop(&mut self) {
        unsafe {
            if let Ok(mut slots) = resize_slots().lock() {
                slots.remove(&(self.effect as usize));
            }
            if let Ok(mut dirs) = plugin_dirs().lock() {
                dirs.remove(&(self.effect as usize));
            }
            self.dispatch(EFF_EDIT_CLOSE, 0, 0, std::ptr::null_mut(), 0.0);
            self.close();
            // Keep the DLL loaded until the process exits: unloading a VST
            // while it still owns threads or windows is unsafe.
            if let Some(library) = self.library.take() {
                std::mem::forget(library);
            }
        }
    }
}
