//! Minimal VST2 host for the mixer insert slots.
//!
//! Only the small part of the VST2 ABI that a host needs is implemented:
//! loading a DLL that matches the host's bitness, running `processReplacing`
//! on the per-strip buffers, and driving the plug-in editor (the window itself
//! is owned by the caller).
//!
//! 32-bit plug-ins are hosted by the separate `vst-host32` process, which links
//! this crate and talks to the player through [`vst_shared`].
#![cfg(windows)]

use std::ffi::{c_char, c_void, CStr};
use std::path::Path;
use std::sync::Arc;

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
const EFF_GET_EFFECT_NAME: i32 = 45;
const EFF_GET_VENDOR_STRING: i32 = 47;
const EFF_FLAGS_HAS_EDITOR: i32 = 1;
const EFF_FLAGS_CAN_REPLACING: i32 = 16;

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
    flags: (1 << 1) | (1 << 2) | (1 << 5),
};

unsafe extern "C" fn audio_master(
    _effect: *mut AEffect,
    opcode: i32,
    _index: isize,
    _value: isize,
    ptr: *mut c_void,
    _opt: f32,
) -> isize {
    match opcode {
        1 => 2400,                                      // audioMasterVersion
        7 => &TIME_INFO as *const VstTimeInfo as isize, // audioMasterGetTime
        17 => 44_100,                                   // audioMasterGetSampleRate
        18 => 512,                                      // audioMasterGetBlockSize
        24 => 2,                                        // audioMasterGetCurrentProcessLevel (audio)
        25 => 1,                                        // audioMasterGetAutomationState (off)
        49 => 1,                                        // audioMasterGetVendorVersion
        51 => 0,                                        // audioMasterCanDo
        52 => 1,                                        // audioMasterGetLanguage (English)
        47 | 48 => {
            if !ptr.is_null() {
                let text = b"DontreeCrab\0";
                std::ptr::copy_nonoverlapping(text.as_ptr(), ptr as *mut u8, text.len());
            }
            0
        }
        _ => 0,
    }
}

/// A loaded VST2 plug-in whose bitness matches the current process.
pub struct VstPlugin {
    effect: *mut AEffect,
    library: Option<libloading::Library>,
    name: String,
    vendor: String,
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

/// A stereo insert processor that can sit in a mixer strip's plug-in chain.
///
/// The 64-bit host implements this directly with [`VstPlugin`]; the 32-bit
/// bridge implements it by forwarding blocks to its helper process.
pub trait InsertPlugin: Send + Sync + std::fmt::Debug {
    /// Display name reported by the plug-in.
    fn name(&self) -> &str;
    /// Updates the sample rate and block size used for processing.
    fn prepare(&self, sample_rate: f32, block_size: usize);
    /// Processes a stereo block in place.
    fn process(&self, left: &mut [f32], right: &mut [f32]);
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
}

impl InsertPlugin for VstPlugin {
    fn name(&self) -> &str {
        VstPlugin::name(self)
    }

    fn prepare(&self, sample_rate: f32, block_size: usize) {
        VstPlugin::prepare(self, sample_rate, block_size);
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

    fn editor_idle(&self) {
        VstPlugin::editor_idle(self);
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
    /// Loads a VST2 DLL of the same bitness as this process and initializes it
    /// for `sample_rate`.
    pub fn load(path: &Path, sample_rate: f32, block_size: usize) -> Result<Arc<Self>, String> {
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
            let mut plugin = Self {
                effect,
                library: Some(library),
                name: String::new(),
                vendor: String::new(),
            };
            plugin.dispatch(EFF_OPEN, 0, 0, std::ptr::null_mut(), 0.0);
            plugin.prepare(sample_rate, block_size);
            if !plugin.supports_replacing() {
                return Err("the plug-in does not support processReplacing".to_owned());
            }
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
        unsafe { self.dispatch(EFF_EDIT_OPEN, 0, 0, parent as *mut c_void, 0.0) != 0 }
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
}

impl Drop for VstPlugin {
    fn drop(&mut self) {
        unsafe {
            self.dispatch(EFF_EDIT_CLOSE, 0, 0, std::ptr::null_mut(), 0.0);
            self.dispatch(EFF_CLOSE, 0, 0, std::ptr::null_mut(), 0.0);
            // Keep the DLL loaded until the process exits: unloading a VST
            // while it still owns threads or windows is unsafe.
            if let Some(library) = self.library.take() {
                std::mem::forget(library);
            }
        }
    }
}
