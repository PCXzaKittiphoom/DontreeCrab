//! Out-of-process host for 32-bit VST2 plug-ins.
//!
//! The player is a 64-bit process, so a 32-bit DLL cannot be loaded directly.
//! Every 32-bit plug-in instance gets its own `vst-host32.exe` helper process;
//! audio blocks and control messages travel through a small shared-memory
//! mapping and Win32 events (see `rustysynth::vst_shared`).
//!
//! The bridge is synchronous: [`BridgedPlugin::process`] writes a block,
//! signals the helper and waits for the processed block. If the helper stops
//! answering, audio passes through unchanged instead of stalling the stream.

#![cfg(windows)]

use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};

use rustysynth::InsertPlugin;
use rustysynth::vst_shared::{
    VST32_CMD_CLOSE_EDITOR, VST32_CMD_OPEN_EDITOR, VST32_CMD_QUIT, VST32_FLAG_HAS_EDITOR,
    VST32_MAGIC, VST32_MAP_SIZE, VST32_MAX_FRAMES, VST32_STATUS_FAILED, VST32_STATUS_READY,
    VST32_VERSION, vst32_block, vst32_header,
};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0};
use windows_sys::Win32::System::Memory::{
    CreateFileMappingW, FILE_MAP_ALL_ACCESS, MapViewOfFile, PAGE_READWRITE, UnmapViewOfFile,
};
use windows_sys::Win32::System::Threading::{CreateEventW, SetEvent, WaitForSingleObject};

/// Hides the helper's console window.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// How long the helper may take to load a plug-in.
const LOAD_TIMEOUT: Duration = Duration::from_secs(15);
/// How long one audio block may take before the bridge gives up on it.
const BLOCK_TIMEOUT: Duration = Duration::from_millis(20);
/// Consecutive stalled blocks after which the plug-in is treated as dead.
const MAX_MISSES: u32 = 3;

static NEXT_ID: AtomicU32 = AtomicU32::new(1);

fn wide(text: &str) -> Vec<u16> {
    std::ffi::OsStr::new(text)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

/// Locates `vst-host32.exe`.
///
/// Lookup order: `DONTREECRAB_VST32_HOST`, next to the player executable (the
/// release layout), then the i686 cargo target directories used in development.
fn helper_path() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("DONTREECRAB_VST32_HOST") {
        let path = PathBuf::from(path);
        if path.is_file() {
            return Some(path);
        }
    }
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?.to_path_buf();
    let mut candidates = vec![dir.join("vst-host32.exe")];
    for prefix in [
        PathBuf::new(),
        PathBuf::from(".."),
        PathBuf::from("../.."),
        PathBuf::from("../../.."),
    ] {
        for profile in ["debug", "release"] {
            candidates.push(
                dir.join(&prefix)
                    .join("i686-pc-windows-msvc")
                    .join(profile)
                    .join("vst-host32.exe"),
            );
        }
    }
    candidates.into_iter().find(|path| path.is_file())
}

struct BridgeHandles {
    mapping: HANDLE,
    view: *mut u8,
    data: HANDLE,
    done: HANDLE,
    ctrl: HANDLE,
    ready: HANDLE,
}

/// A 32-bit VST2 plug-in running in its own helper process.
pub struct BridgedPlugin {
    name: String,
    vendor: String,
    has_editor: bool,
    editor_size: (i32, i32),
    handles: BridgeHandles,
    child: Option<std::process::Child>,
    dead: AtomicBool,
    misses: AtomicU32,
    buffer: AtomicU32,
}

// All Win32 calls below are safe to make from any thread: access to the shared
// block is serialized by the data/done events.
unsafe impl Send for BridgedPlugin {}
unsafe impl Sync for BridgedPlugin {}

impl std::fmt::Debug for BridgedPlugin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BridgedPlugin")
            .field("name", &self.name)
            .finish()
    }
}

impl BridgedPlugin {
    /// Starts a 32-bit helper process and loads `path` inside it.
    pub fn load(path: &Path, sample_rate: f32, block_size: usize) -> Result<Arc<Self>, String> {
        let helper = helper_path().ok_or_else(|| {
            "vst-host32.exe was not found. Build it with \
             `cargo build --release --target i686-pc-windows-msvc -p vst-host32` \
             and keep it next to DontreeCrab.exe."
                .to_owned()
        })?;
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        // Include the startup time so a helper left over from an earlier run
        // with a recycled process id can never share these object names.
        let epoch = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.subsec_nanos())
            .unwrap_or(0);
        let base = format!("DontreeCrabVst32-{}-{id}-{epoch}", std::process::id());
        let map_name = wide(&format!("{base}-map"));
        let data_name = wide(&format!("{base}-data"));
        let done_name = wide(&format!("{base}-done"));
        let ctrl_name = wide(&format!("{base}-ctrl"));
        let ready_name = wide(&format!("{base}-ready"));

        let mut handles = unsafe {
            let mapping = CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                std::ptr::null(),
                PAGE_READWRITE,
                0,
                VST32_MAP_SIZE as u32,
                map_name.as_ptr(),
            );
            if mapping.is_null() {
                return Err("could not create the 32-bit plug-in shared memory".to_owned());
            }
            let view =
                MapViewOfFile(mapping, FILE_MAP_ALL_ACCESS, 0, 0, VST32_MAP_SIZE).Value as *mut u8;
            if view.is_null() {
                CloseHandle(mapping);
                return Err("could not map the 32-bit plug-in shared memory".to_owned());
            }
            std::ptr::write_bytes(view, 0, VST32_MAP_SIZE);
            let data = CreateEventW(std::ptr::null(), 0, 0, data_name.as_ptr());
            let done = CreateEventW(std::ptr::null(), 0, 0, done_name.as_ptr());
            let ctrl = CreateEventW(std::ptr::null(), 0, 0, ctrl_name.as_ptr());
            let ready = CreateEventW(std::ptr::null(), 0, 0, ready_name.as_ptr());
            if data.is_null() || done.is_null() || ctrl.is_null() || ready.is_null() {
                for handle in [data, done, ctrl, ready] {
                    if !handle.is_null() {
                        CloseHandle(handle);
                    }
                }
                UnmapViewOfFile(
                    windows_sys::Win32::System::Memory::MEMORY_MAPPED_VIEW_ADDRESS {
                        Value: view as *mut c_void,
                    },
                );
                CloseHandle(mapping);
                return Err("could not create the 32-bit plug-in events".to_owned());
            }
            let header = vst32_header(view);
            header.magic = VST32_MAGIC;
            header.version = VST32_VERSION;
            header.sample_rate = sample_rate;
            header.block_size = block_size as u32;
            BridgeHandles {
                mapping,
                view,
                data,
                done,
                ctrl,
                ready,
            }
        };

        let spawn = std::process::Command::new(&helper)
            .arg("--map")
            .arg(format!("{base}-map"))
            .arg("--data")
            .arg(format!("{base}-data"))
            .arg("--done")
            .arg(format!("{base}-done"))
            .arg("--ctrl")
            .arg(format!("{base}-ctrl"))
            .arg("--ready")
            .arg(format!("{base}-ready"))
            .arg("--dll")
            .arg(path)
            .arg("--rate")
            .arg(format!("{sample_rate}"))
            .arg("--block")
            .arg(block_size.to_string())
            .arg("--parent")
            .arg(std::process::id().to_string())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();

        let child = match spawn {
            Ok(child) => child,
            Err(error) => {
                unsafe { close_handles(&mut handles) };
                return Err(format!("could not start {}: {error}", helper.display()));
            }
        };

        let mut plugin = Self {
            name: String::new(),
            vendor: String::new(),
            has_editor: false,
            editor_size: (480, 360),
            handles,
            child: Some(child),
            dead: AtomicBool::new(false),
            misses: AtomicU32::new(0),
            buffer: AtomicU32::new(0),
        };

        let ready = unsafe {
            WaitForSingleObject(
                plugin.handles.ready,
                LOAD_TIMEOUT.as_millis().min(u32::MAX as u128) as u32,
            )
        };
        let (status, error, name, vendor, has_editor, editor_size) = unsafe {
            let header = vst32_header(plugin.handles.view);
            (
                header.status,
                header.error(),
                header.name(),
                header.vendor(),
                header.flags & VST32_FLAG_HAS_EDITOR != 0,
                (header.editor_width, header.editor_height),
            )
        };
        if ready != WAIT_OBJECT_0 {
            plugin.shutdown();
            return Err(format!(
                "the 32-bit plug-in host did not answer within {} seconds",
                LOAD_TIMEOUT.as_secs()
            ));
        }
        if status == VST32_STATUS_FAILED {
            plugin.shutdown();
            return Err(if error.is_empty() {
                "the 32-bit plug-in could not be loaded".to_owned()
            } else {
                error
            });
        }
        if status != VST32_STATUS_READY {
            plugin.shutdown();
            return Err("the 32-bit plug-in host reported an unknown state".to_owned());
        }
        plugin.name = name;
        plugin.vendor = vendor;
        plugin.has_editor = has_editor;
        if editor_size.0 >= 120 && editor_size.1 >= 80 {
            plugin.editor_size = editor_size;
        }
        Ok(Arc::new(plugin))
    }

    /// Sends a control command to the helper.
    fn command(&self, command: u32) {
        if self.dead.load(Ordering::Relaxed) {
            return;
        }
        unsafe {
            let header = vst32_header(self.handles.view);
            header.command = command;
            header.command_seq = header.command_seq.wrapping_add(1);
            SetEvent(self.handles.ctrl);
        }
    }

    fn round_trip(&self, left: &mut [f32], right: &mut [f32]) -> bool {
        let frames = left.len().min(right.len()).min(VST32_MAX_FRAMES);
        if frames == 0 {
            return true;
        }
        unsafe {
            let header = vst32_header(self.handles.view);
            let index = (self.buffer.fetch_add(1, Ordering::Relaxed) & 1) as usize;
            let block = vst32_block(self.handles.view, index);
            block.left[..frames].copy_from_slice(&left[..frames]);
            block.right[..frames].copy_from_slice(&right[..frames]);
            header.buffer = index as u32;
            header.frames = frames as u32;
            header.seq = header.seq.wrapping_add(1);
            let seq = header.seq;
            SetEvent(self.handles.data);

            let deadline = Instant::now() + BLOCK_TIMEOUT;
            loop {
                if header.done_seq == seq {
                    left[..frames].copy_from_slice(&block.left[..frames]);
                    right[..frames].copy_from_slice(&block.right[..frames]);
                    self.misses.store(0, Ordering::Relaxed);
                    return true;
                }
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    break;
                }
                WaitForSingleObject(
                    self.handles.done,
                    remaining.as_millis().max(1).min(u32::MAX as u128) as u32,
                );
            }
        }
        if self.misses.fetch_add(1, Ordering::Relaxed) + 1 >= MAX_MISSES {
            self.dead.store(true, Ordering::Relaxed);
            eprintln!(
                "DontreeCrab: the 32-bit plug-in \"{}\" stopped answering; audio is passing through",
                self.name
            );
        }
        false
    }

    /// Stops the helper process and releases the shared objects.
    fn shutdown(&mut self) {
        unsafe {
            {
                let header = vst32_header(self.handles.view);
                header.command = VST32_CMD_QUIT;
                header.command_seq = header.command_seq.wrapping_add(1);
            }
            SetEvent(self.handles.ctrl);
        }
        if let Some(child) = self.child.as_mut() {
            let deadline = Instant::now() + Duration::from_secs(3);
            loop {
                match child.try_wait() {
                    Ok(Some(_)) | Err(_) => break,
                    Ok(None) => {}
                }
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    break;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
        }
        unsafe { close_handles(&mut self.handles) };
    }
}

unsafe fn close_handles(handles: &mut BridgeHandles) {
    unsafe {
        UnmapViewOfFile(
            windows_sys::Win32::System::Memory::MEMORY_MAPPED_VIEW_ADDRESS {
                Value: handles.view as *mut c_void,
            },
        );
        CloseHandle(handles.mapping);
        CloseHandle(handles.data);
        CloseHandle(handles.done);
        CloseHandle(handles.ctrl);
        CloseHandle(handles.ready);
        handles.view = std::ptr::null_mut();
        handles.mapping = std::ptr::null_mut();
        handles.data = std::ptr::null_mut();
        handles.done = std::ptr::null_mut();
        handles.ctrl = std::ptr::null_mut();
        handles.ready = std::ptr::null_mut();
    }
}

impl InsertPlugin for BridgedPlugin {
    fn name(&self) -> &str {
        if self.name.is_empty() {
            "VST2 (32-bit)"
        } else {
            &self.name
        }
    }

    fn prepare(&self, sample_rate: f32, block_size: usize) {
        // The helper picks the new format up between two blocks, so the
        // plug-in is never reconfigured while it is processing.
        unsafe {
            let header = vst32_header(self.handles.view);
            header.sample_rate = sample_rate;
            header.block_size = block_size as u32;
        }
    }

    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        if self.dead.load(Ordering::Relaxed) {
            return;
        }
        let frames = left.len().min(right.len());
        let mut done = 0;
        while done < frames {
            let count = (frames - done).min(VST32_MAX_FRAMES);
            if !self.round_trip(
                &mut left[done..done + count],
                &mut right[done..done + count],
            ) {
                return;
            }
            done += count;
        }
    }

    fn has_editor(&self) -> bool {
        self.has_editor
    }

    fn editor_size(&self) -> (i32, i32) {
        self.editor_size
    }

    fn open_editor(&self, _parent: isize) -> bool {
        if !self.has_editor {
            return false;
        }
        self.command(VST32_CMD_OPEN_EDITOR);
        true
    }

    fn close_editor(&self) {
        self.command(VST32_CMD_CLOSE_EDITOR);
    }

    fn editor_idle(&self) {}

    fn external_editor(&self) -> bool {
        true
    }
}

impl Drop for BridgedPlugin {
    fn drop(&mut self) {
        if self.handles.view.is_null() {
            return;
        }
        // Ask the helper to stop, but never wait for it here: `drop` can run
        // on the audio thread when the chain changes, and blocking there would
        // stall the mixer. A reaper thread waits, kills if needed and then
        // releases the shared objects.
        unsafe {
            let header = vst32_header(self.handles.view);
            header.command = VST32_CMD_QUIT;
            header.command_seq = header.command_seq.wrapping_add(1);
            SetEvent(self.handles.ctrl);
        }
        let child = self.child.take();
        let mapping = self.handles.mapping as usize;
        let view = self.handles.view as usize;
        let data = self.handles.data as usize;
        let done = self.handles.done as usize;
        let ctrl = self.handles.ctrl as usize;
        let ready = self.handles.ready as usize;
        self.handles.mapping = std::ptr::null_mut();
        self.handles.view = std::ptr::null_mut();
        self.handles.data = std::ptr::null_mut();
        self.handles.done = std::ptr::null_mut();
        self.handles.ctrl = std::ptr::null_mut();
        self.handles.ready = std::ptr::null_mut();
        std::thread::spawn(move || {
            if let Some(mut child) = child {
                let deadline = Instant::now() + Duration::from_secs(3);
                loop {
                    match child.try_wait() {
                        Ok(Some(_)) | Err(_) => break,
                        Ok(None) => {}
                    }
                    if Instant::now() >= deadline {
                        let _ = child.kill();
                        let _ = child.wait();
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
            }
            unsafe {
                UnmapViewOfFile(
                    windows_sys::Win32::System::Memory::MEMORY_MAPPED_VIEW_ADDRESS {
                        Value: view as *mut c_void,
                    },
                );
                for handle in [mapping, data, done, ctrl, ready] {
                    if handle != 0 {
                        CloseHandle(handle as HANDLE);
                    }
                }
            }
        });
    }
}
