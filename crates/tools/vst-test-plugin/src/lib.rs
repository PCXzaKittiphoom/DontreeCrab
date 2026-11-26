//! Minimal VST2 plug-in used by the host tests.
//!
//! It halves the incoming signal, reports an editor and draws a small editor
//! window, so a test can prove that a block really travelled through the host
//! (and, for the 32-bit bridge, through the helper process).
#![cfg(windows)]

use std::ffi::{OsStr, c_void};
use std::os::windows::ffi::OsStrExt;

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, WS_CHILD, WS_VISIBLE,
};

const EFFECT_MAGIC: i32 = 0x5673_7450;
const FLAG_HAS_EDITOR: i32 = 1;
const FLAG_CAN_REPLACING: i32 = 16;

const EFF_OPEN: i32 = 0;
const EFF_SET_SAMPLE_RATE: i32 = 10;
const EFF_SET_BLOCK_SIZE: i32 = 11;
const EFF_MAINS_CHANGED: i32 = 12;
const EFF_EDIT_GET_RECT: i32 = 13;
const EFF_EDIT_OPEN: i32 = 14;
const EFF_EDIT_CLOSE: i32 = 15;
const EFF_GET_EFFECT_NAME: i32 = 45;
const EFF_GET_VENDOR_STRING: i32 = 47;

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

unsafe extern "C" fn plugin_dispatcher(
    effect: *mut AEffect,
    opcode: i32,
    _index: i32,
    _value: isize,
    ptr: *mut c_void,
    _opt: f32,
) -> isize {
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
                if child.is_null() { 0 } else { 1 }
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
pub extern "C" fn VSTPluginMain(_host: *mut c_void) -> *mut AEffect {
    let effect = Box::new(AEffect {
        magic: EFFECT_MAGIC,
        dispatcher: plugin_dispatcher,
        process: None,
        set_parameter: None,
        get_parameter: None,
        num_programs: 0,
        num_params: 0,
        num_inputs: 2,
        num_outputs: 2,
        flags: FLAG_HAS_EDITOR | FLAG_CAN_REPLACING,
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
        process_replacing: Some(plugin_process),
        process_double_replacing: None,
    });
    Box::into_raw(effect)
}
