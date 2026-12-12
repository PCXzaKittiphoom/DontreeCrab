//! Minimal VST2 plug-in used by the host tests.
//!
//! It halves the incoming signal, reports an editor and draws a small editor
//! window, so a test can prove that a block really travelled through the host
//! (and, for the 32-bit bridge, through the helper process).
//!
//! Set `DONTREECRAB_VST_TEST_INSTRUMENT=1` before loading to turn it into a
//! simple 440 Hz instrument (no audio input, MIDI-driven).
#![cfg(windows)]

use std::ffi::{OsStr, c_void};
use std::os::windows::ffi::OsStrExt;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, WS_CHILD, WS_VISIBLE,
};

/// Host callback passed to `VSTPluginMain`, used to ask for an editor size.
static HOST_CALLBACK: AtomicIsize = AtomicIsize::new(0);
type AudioMaster = unsafe extern "C" fn(*mut AEffect, i32, isize, isize, *mut c_void, f32) -> isize;

const EFFECT_MAGIC: i32 = 0x5673_7450;
const FLAG_HAS_EDITOR: i32 = 1;
const FLAG_CAN_REPLACING: i32 = 16;
const FLAG_IS_SYNTH: i32 = 256;
const EFF_PROCESS_EVENTS: i32 = 25;

const EFF_OPEN: i32 = 0;
const EFF_SET_SAMPLE_RATE: i32 = 10;
const EFF_SET_BLOCK_SIZE: i32 = 11;
const EFF_MAINS_CHANGED: i32 = 12;
const EFF_EDIT_GET_RECT: i32 = 13;
const EFF_EDIT_OPEN: i32 = 14;
const EFF_EDIT_CLOSE: i32 = 15;
const EFF_GET_EFFECT_NAME: i32 = 45;
const EFF_GET_VENDOR_STRING: i32 = 47;
const EFF_GET_CHUNK: i32 = 23;
const EFF_SET_CHUNK: i32 = 24;

/// Preset state: the chunk is deliberately larger than one bridge window
/// (64 KiB) so the multi-window transfer path is exercised.
const CHUNK_MAGIC: &[u8; 16] = b"DTC-PRESET-TEST!";
const CHUNK_LEN: usize = 150_000;
static STATE_SEED: AtomicU32 = AtomicU32::new(0);
static CHUNK: Mutex<Vec<u8>> = Mutex::new(Vec::new());

const EDITOR_WIDTH: i32 = 420;
const EDITOR_HEIGHT: i32 = 240;

type Dispatcher = unsafe extern "C" fn(*mut AEffect, i32, i32, isize, *mut c_void, f32) -> isize;
type Process = unsafe extern "C" fn(*mut AEffect, *const *const f32, *mut *mut f32, i32);

#[repr(C)]
pub struct AEffect {
    magic: i32,
    dispatcher: Dispatcher,
    process: Option<Process>,
    set_parameter: Option<unsafe extern "C" fn(*mut AEffect, i32, f32)>,
    get_parameter: Option<unsafe extern "C" fn(*mut AEffect, i32) -> f32>,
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
    /// Unused by the host; the test plug-in keeps its editor child here.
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

static NOTE_ON: AtomicBool = AtomicBool::new(false);
static PHASE: Mutex<f32> = Mutex::new(0.0);

static EDITOR_RECT: ERect = ERect {
    top: 0,
    left: 0,
    bottom: EDITOR_HEIGHT as i16,
    right: EDITOR_WIDTH as i16,
};

fn wide(text: &str) -> Vec<u16> {
    OsStr::new(text)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

unsafe fn write_text(target: *mut c_void, text: &str) -> isize {
    if target.is_null() {
        return 0;
    }
    let bytes = text.as_bytes();
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), target as *mut u8, bytes.len());
        *(target as *mut u8).add(bytes.len()) = 0;
    }
    bytes.len() as isize
}

unsafe extern "C" fn plugin_process(
    effect: *mut AEffect,
    inputs: *const *const f32,
    outputs: *mut *mut f32,
    frames: i32,
) {
    if effect.is_null() || inputs.is_null() || outputs.is_null() || frames <= 0 {
        return;
    }
    unsafe {
        let count = (*effect).num_outputs.min((*effect).num_inputs).max(1) as usize;
        for channel in 0..count.min(2) {
            let input = *inputs.add(channel);
            let output = *outputs.add(channel);
            if input.is_null() || output.is_null() {
                continue;
            }
            for index in 0..frames as usize {
                *output.add(index) = *input.add(index) * 0.5;
            }
        }
    }
}

/// Instrument mode: render a 440 Hz sine while a note is held.
unsafe extern "C" fn plugin_process_tone(
    _effect: *mut AEffect,
    _inputs: *const *const f32,
    outputs: *mut *mut f32,
    frames: i32,
) {
    if outputs.is_null() || frames <= 0 {
        return;
    }
    let mut phase = PHASE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let step = std::f32::consts::TAU * 440.0 / 44_100.0;
    let active = NOTE_ON.load(Ordering::Relaxed);
    for index in 0..frames as usize {
        let sample = if active { phase.sin() * 0.2 } else { 0.0 };
        for channel in 0..2 {
            let output = unsafe { *outputs.add(channel) };
            if !output.is_null() {
                unsafe {
                    *output.add(index) = sample;
                }
            }
        }
        *phase += step;
        if *phase >= std::f32::consts::TAU {
            *phase -= std::f32::consts::TAU;
        }
    }
}

fn build_chunk(seed: u32) -> Vec<u8> {
    let mut chunk = Vec::with_capacity(CHUNK_LEN);
    chunk.extend_from_slice(CHUNK_MAGIC);
    chunk.extend_from_slice(&seed.to_le_bytes());
    chunk.resize(CHUNK_LEN, seed as u8);
    chunk
}

unsafe extern "C" fn plugin_set_parameter(_effect: *mut AEffect, index: i32, value: f32) {
    if index == 0 {
        let seed = (value.clamp(0.0, 1.0) * 255.0).round() as u32;
        STATE_SEED.store(seed, Ordering::Relaxed);
    }
}

unsafe extern "C" fn plugin_get_parameter(_effect: *mut AEffect, index: i32) -> f32 {
    if index == 0 {
        STATE_SEED.load(Ordering::Relaxed) as f32 / 255.0
    } else {
        0.0
    }
}

unsafe extern "C" fn plugin_dispatcher(
    effect: *mut AEffect,
    opcode: i32,
    _index: i32,
    value: isize,
    ptr: *mut c_void,
    _opt: f32,
) -> isize {
    if opcode == EFF_PROCESS_EVENTS {
        if ptr.is_null() {
            return 0;
        }
        unsafe {
            let events = ptr as *const VstEvents;
            if (*events).num_events > 0 {
                let event = *(*events).events.as_ptr();
                if !event.is_null() {
                    let status = (*event).midi_data[0] & 0xF0;
                    let velocity = (*event).midi_data[2];
                    if status == 0x90 {
                        NOTE_ON.store(velocity > 0, Ordering::Relaxed);
                    } else if status == 0x80 {
                        NOTE_ON.store(false, Ordering::Relaxed);
                    }
                }
            }
        }
        return 1;
    }
    if opcode == EFF_GET_CHUNK {
        let seed = STATE_SEED.load(Ordering::Relaxed);
        let mut chunk = CHUNK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *chunk = build_chunk(seed);
        if !ptr.is_null() {
            unsafe {
                *(ptr as *mut *mut c_void) = chunk.as_mut_ptr() as *mut c_void;
            }
        }
        return chunk.len() as isize;
    }
    if opcode == EFF_SET_CHUNK {
        if ptr.is_null() || value <= 0 {
            return 0;
        }
        let bytes = unsafe { std::slice::from_raw_parts(ptr as *const u8, value as usize) };
        if bytes.len() < 20 || &bytes[..16] != CHUNK_MAGIC {
            return 0;
        }
        let seed = u32::from_le_bytes(bytes[16..20].try_into().expect("four bytes"));
        STATE_SEED.store(seed, Ordering::Relaxed);
        return 1;
    }
    match opcode {
        EFF_OPEN | EFF_SET_SAMPLE_RATE | EFF_SET_BLOCK_SIZE | EFF_MAINS_CHANGED => 0,
        EFF_EDIT_GET_RECT => {
            if !ptr.is_null() {
                unsafe {
                    *(ptr as *mut *mut ERect) = &EDITOR_RECT as *const ERect as *mut ERect;
                }
                return 1;
            }
            0
        }
        EFF_EDIT_OPEN => {
            if effect.is_null() || ptr.is_null() {
                return 0;
            }
            unsafe {
                let parent = ptr as HWND;
                let child = CreateWindowExW(
                    0,
                    wide("STATIC").as_ptr(),
                    wide("DontreeCrab VST2 test plug-in").as_ptr(),
                    WS_CHILD | WS_VISIBLE,
                    0,
                    0,
                    EDITOR_WIDTH,
                    EDITOR_HEIGHT,
                    parent,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                );
                (*effect).object = child as *mut c_void;
                if child.is_null() {
                    return 0;
                }
                // Ask the host to grow the editor frame, like a real plug-in's
                // zoom button does, so the VST2 resize path can be tested.
                let host = HOST_CALLBACK.load(Ordering::Relaxed);
                if host != 0 {
                    let callback: AudioMaster = std::mem::transmute(host);
                    callback(
                        effect,
                        15, // audioMasterSizeWindow
                        520,
                        280,
                        std::ptr::null_mut(),
                        0.0,
                    );
                }
                1
            }
        }
        EFF_EDIT_CLOSE => {
            if effect.is_null() {
                return 0;
            }
            unsafe {
                let child = (*effect).object as HWND;
                if !child.is_null() {
                    DestroyWindow(child);
                    (*effect).object = std::ptr::null_mut();
                }
            }
            0
        }
        EFF_GET_EFFECT_NAME => unsafe {
            write_text(
                ptr,
                if cfg!(target_pointer_width = "64") {
                    "DontreeCrab Test 64"
                } else {
                    "DontreeCrab Test 32"
                },
            )
        },
        EFF_GET_VENDOR_STRING => unsafe { write_text(ptr, "DontreeCrab") },
        _ => 0,
    }
}

/// VST2 entry point.
#[unsafe(no_mangle)]
pub extern "C" fn VSTPluginMain(host: *mut c_void) -> *mut AEffect {
    HOST_CALLBACK.store(host as isize, Ordering::Relaxed);
    let instrument = std::env::var_os("DONTREECRAB_VST_TEST_INSTRUMENT").is_some();
    let effect = Box::new(AEffect {
        magic: EFFECT_MAGIC,
        dispatcher: plugin_dispatcher,
        process: None,
        set_parameter: Some(plugin_set_parameter),
        get_parameter: Some(plugin_get_parameter),
        num_programs: 0,
        num_params: 1,
        num_inputs: if instrument { 0 } else { 2 },
        num_outputs: 2,
        flags: FLAG_HAS_EDITOR | FLAG_CAN_REPLACING | if instrument { FLAG_IS_SYNTH } else { 0 },
        ptr1: 0,
        ptr2: 0,
        initial_delay: 0,
        real_qualities: 0,
        off_qualities: 0,
        io_ratio: 1.0,
        object: std::ptr::null_mut(),
        user: std::ptr::null_mut(),
        unique_id: 0x4453_5433,
        version: 1,
        process_replacing: Some(if instrument {
            plugin_process_tone
        } else {
            plugin_process
        }),
        process_double_replacing: None,
    });
    Box::into_raw(effect)
}
