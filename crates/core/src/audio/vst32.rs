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
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rustysynth::InsertPlugin;
use rustysynth::vst_shared::{
    VST32_CHUNK_WINDOW, VST32_CMD_CLOSE_EDITOR, VST32_CMD_GET_CHUNK_DATA, VST32_CMD_GET_CHUNK_INFO,
    VST32_CMD_GET_PARAMS, VST32_CMD_NONE, VST32_CMD_OPEN_EDITOR, VST32_CMD_QUIT,
    VST32_CMD_SET_CHUNK_APPLY, VST32_CMD_SET_CHUNK_BEGIN, VST32_CMD_SET_CHUNK_DATA,
    VST32_CMD_SET_PARAMS, VST32_FLAG_HAS_EDITOR, VST32_MAGIC, VST32_MAP_SIZE, VST32_MAX_FRAMES,
    VST32_PARAM_MAX, VST32_STATUS_FAILED, VST32_STATUS_READY, VST32_VERSION, vst32_block,
    vst32_header,
};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0};
use windows_sys::Win32::System::Memory::{
    CreateFileMappingW, FILE_MAP_ALL_ACCESS, MapViewOfFile, PAGE_READWRITE, UnmapViewOfFile,
};
use windows_sys::Win32::System::Threading::{
    CreateEventW, ResetEvent, SetEvent, WaitForSingleObject,
};

/// Hides the helper's console window.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// How long the helper may take to load a plug-in.
const LOAD_TIMEOUT: Duration = Duration::from_secs(15);
/// How long one audio block may take before the bridge gives up on it.
const BLOCK_TIMEOUT: Duration = Duration::from_millis(20);
/// A run of missed blocks must last at least this long before the helper is
/// treated as unresponsive; one slow block under load is only a glitch.
const FAILURE_WINDOW: Duration = Duration::from_millis(400);
/// How long to stay in passthrough after the plug-in stopped answering.
const RETRY_AFTER: Duration = Duration::from_millis(1000);
/// Passthrough time after a failed restart, so a dead plug-in cannot stall
/// every block with timeouts.
const LONG_RETRY: Duration = Duration::from_secs(300);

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

/// Starts one helper process for the shared objects named `base`.
fn spawn_helper(
    base: &str,
    path: &Path,
    sample_rate: f32,
    block_size: usize,
) -> Result<std::process::Child, String> {
    let helper = helper_path().ok_or_else(|| {
        "vst-host32.exe was not found. Build it with \
         `cargo build --release --target i686-pc-windows-msvc -p vst-host32` \
         and keep it next to DontreeCrab.exe."
            .to_owned()
    })?;
    std::process::Command::new(&helper)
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
        .spawn()
        .map_err(|error| format!("could not start {}: {error}", helper.display()))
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
    unique_id: u32,
    has_editor: bool,
    editor_size: (i32, i32),
    handles: BridgeHandles,
    child: Mutex<Option<std::process::Child>>,
    /// Shared-memory/event base name, re-used when the helper is restarted.
    base: String,
    path: PathBuf,
    sample_rate: f32,
    block_size: usize,
    /// Values from the last `set_parameters`, re-applied after a restart.
    last_params: Mutex<Vec<f32>>,
    /// Milliseconds (since `start`) before the plug-in is tried again.
    retry_at: AtomicU32,
    start: Instant,
    misses: AtomicU32,
    buffer: AtomicU32,
    /// First missed block of the current streak (ms + 1; 0 = no streak).
    miss_since: AtomicU32,
    /// The audio thread asked the UI thread to restart the helper.
    recover_requested: AtomicBool,
    /// A restart is in progress; audio passes through meanwhile.
    recovering: AtomicBool,
    /// The "stopped answering" notice was printed for this streak.
    reported: AtomicBool,
    /// When the last restart was requested (ms since `start`; 0 = never).
    last_recovery: AtomicU32,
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

        let child = match spawn_helper(&base, path, sample_rate, block_size) {
            Ok(child) => child,
            Err(error) => {
                unsafe { close_handles(&mut handles) };
                return Err(error);
            }
        };

        let mut plugin = Self {
            name: String::new(),
            vendor: String::new(),
            unique_id: 0,
            has_editor: false,
            editor_size: (480, 360),
            handles,
            child: Mutex::new(Some(child)),
            base,
            path: path.to_path_buf(),
            sample_rate,
            block_size,
            last_params: Mutex::new(Vec::new()),
            retry_at: AtomicU32::new(0),
            start: Instant::now(),
            misses: AtomicU32::new(0),
            buffer: AtomicU32::new(0),
            miss_since: AtomicU32::new(0),
            recover_requested: AtomicBool::new(false),
            recovering: AtomicBool::new(false),
            reported: AtomicBool::new(false),
            last_recovery: AtomicU32::new(0),
        };

        let ready = unsafe {
            WaitForSingleObject(
                plugin.handles.ready,
                LOAD_TIMEOUT.as_millis().min(u32::MAX as u128) as u32,
            )
        };
        let (status, error, name, vendor, unique_id, has_editor, editor_size) = unsafe {
            let header = vst32_header(plugin.handles.view);
            (
                header.status,
                header.error(),
                header.name(),
                header.vendor(),
                header.unique_id as u32,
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
        plugin.unique_id = unique_id;
        plugin.has_editor = has_editor;
        if editor_size.0 >= 120 && editor_size.1 >= 80 {
            plugin.editor_size = editor_size;
        }
        // Run a few silent blocks so the helper's audio thread is warm and
        // the first real block cannot race its start-up.
        let mut warm_left = vec![0.0f32; block_size.clamp(64, VST32_MAX_FRAMES)];
        let mut warm_right = warm_left.clone();
        for _ in 0..4 {
            if plugin.round_trip_with(&mut warm_left, &mut warm_right, Duration::from_millis(500)) {
                break;
            }
        }
        plugin.misses.store(0, Ordering::Relaxed);
        plugin.retry_at.store(0, Ordering::Relaxed);
        Ok(Arc::new(plugin))
    }

    /// Sends a control command to the helper.
    fn command(&self, command: u32) {
        // Control commands must still work when audio has been given up on.
        unsafe {
            let header = vst32_header(self.handles.view);
            header.command = command;
            header.command_seq = header.command_seq.wrapping_add(1);
            SetEvent(self.handles.ctrl);
        }
    }

    /// Sends a control command and waits until the helper handled it.
    fn command_and_wait(&self, command: u32, timeout: Duration) -> bool {
        unsafe {
            let header = vst32_header(self.handles.view);
            header.command = command;
            let sequence = header.command_seq.wrapping_add(1);
            header.command_seq = sequence;
            SetEvent(self.handles.ctrl);
            let deadline = Instant::now() + timeout;
            loop {
                if header.param_ack == sequence {
                    return true;
                }
                if Instant::now() >= deadline {
                    return false;
                }
                std::thread::sleep(Duration::from_millis(1));
            }
        }
    }

    /// Sends a control command and reports the helper's error text when it does
    /// not acknowledge.
    fn command_expect(&self, command: u32, timeout: Duration) -> Result<(), String> {
        if self.handles.view.is_null() {
            return Err("the 32-bit plug-in host is not running".to_owned());
        }
        if self.command_and_wait(command, timeout) {
            return Ok(());
        }
        let message = unsafe { vst32_header(self.handles.view).error() };
        Err(if message.is_empty() {
            "the 32-bit plug-in host did not answer".to_owned()
        } else {
            message
        })
    }

    fn apply_parameters(&self, values: &[f32]) {
        if values.is_empty() || self.handles.view.is_null() {
            return;
        }
        if let Ok(mut saved) = self.last_params.lock() {
            *saved = values.to_vec();
        }
        unsafe {
            let header = vst32_header(self.handles.view);
            let count = values.len().min(VST32_PARAM_MAX);
            header.params[..count].copy_from_slice(&values[..count]);
            header.param_count = count as u32;
        }
        self.command_and_wait(VST32_CMD_SET_PARAMS, Duration::from_millis(500));
    }

    /// Reads the plug-in's FXP identity and whether it exports a state chunk.
    fn preset_identity(&self) -> Result<(u32, i32, i32), String> {
        self.command_expect(VST32_CMD_GET_CHUNK_INFO, Duration::from_secs(2))?;
        unsafe {
            let header = vst32_header(self.handles.view);
            Ok((header.chunk_total, header.unique_id, header.plugin_version))
        }
    }

    /// Pulls the whole chunk the helper cached for [`Self::preset_identity`].
    fn read_chunk(&self, total: usize) -> Result<Vec<u8>, String> {
        let mut chunk = Vec::with_capacity(total);
        while chunk.len() < total {
            unsafe {
                vst32_header(self.handles.view).chunk_offset = chunk.len() as u32;
            }
            self.command_expect(VST32_CMD_GET_CHUNK_DATA, Duration::from_secs(2))?;
            let (offset, window) = unsafe {
                let header = vst32_header(self.handles.view);
                let offset = header.chunk_offset as usize;
                let size = (header.chunk_size as usize)
                    .min(VST32_CHUNK_WINDOW)
                    .min(total.saturating_sub(offset));
                (offset, header.chunk[..size].to_vec())
            };
            if offset != chunk.len() || window.is_empty() {
                return Err("the 32-bit plug-in host returned an empty preset chunk".to_owned());
            }
            chunk.extend_from_slice(&window);
        }
        Ok(chunk)
    }

    /// Saves the plug-in state as a standard FXP program.
    ///
    /// A chunk (`FPCh`) is preferred because it carries the complete state.
    /// Plug-ins without a chunk fall back to their parameter list (`FxCk`).
    pub fn save_preset(&self, path: &Path) -> Result<(), String> {
        let (total, unique_id, version) = self.preset_identity()?;
        let name = path
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default();
        let bytes = if total > 0 {
            let chunk = self.read_chunk(total as usize)?;
            rustysynth::fxp::chunk_bytes(&chunk, unique_id, version, &name)
        } else {
            let params = self.parameters();
            if params.is_empty() {
                return Err(format!(
                    "{} reports neither a state chunk nor automatable parameters",
                    self.name()
                ));
            }
            rustysynth::fxp::param_bytes(&params, unique_id, version, &name)
        };
        std::fs::write(path, bytes).map_err(|error| format!("writing {}: {error}", path.display()))
    }

    /// Uploads a VST2 state chunk through the helper's transfer windows.
    fn write_chunk(&self, chunk: &[u8]) -> Result<(), String> {
        if self.handles.view.is_null() {
            return Err("the 32-bit plug-in host is not running".to_owned());
        }
        unsafe {
            vst32_header(self.handles.view).chunk_total = chunk.len() as u32;
        }
        self.command_expect(VST32_CMD_SET_CHUNK_BEGIN, Duration::from_secs(2))?;
        for (index, window) in chunk.chunks(VST32_CHUNK_WINDOW).enumerate() {
            unsafe {
                let header = vst32_header(self.handles.view);
                header.chunk_offset = (index * VST32_CHUNK_WINDOW) as u32;
                header.chunk_size = window.len() as u32;
                header.chunk[..window.len()].copy_from_slice(window);
            }
            self.command_expect(VST32_CMD_SET_CHUNK_DATA, Duration::from_secs(2))?;
        }
        self.command_expect(VST32_CMD_SET_CHUNK_APPLY, Duration::from_secs(5))?;
        // Keep the cached parameter list in step with the new state, so the
        // settings file restores something close after a restart.
        let values = self.parameters();
        if !values.is_empty() {
            if let Ok(mut saved) = self.last_params.lock() {
                *saved = values;
            }
        }
        Ok(())
    }

    /// Loads a standard FXP program (parameter or chunk form).
    pub fn load_preset(&self, path: &Path) -> Result<(), String> {
        let bytes =
            std::fs::read(path).map_err(|error| format!("reading {}: {error}", path.display()))?;
        match rustysynth::fxp::parse(&bytes)? {
            rustysynth::fxp::FxpProgram::Params(values) => {
                self.apply_parameters(&values);
            }
            rustysynth::fxp::FxpProgram::Chunk(chunk) => {
                self.write_chunk(&chunk)?;
            }
        }
        Ok(())
    }

    fn round_trip(&self, left: &mut [f32], right: &mut [f32]) -> bool {
        self.round_trip_with(left, right, BLOCK_TIMEOUT)
    }

    fn round_trip_with(&self, left: &mut [f32], right: &mut [f32], timeout: Duration) -> bool {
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

            let deadline = Instant::now() + timeout;
            loop {
                if header.done_seq == seq {
                    left[..frames].copy_from_slice(&block.left[..frames]);
                    right[..frames].copy_from_slice(&block.right[..frames]);
                    self.misses.store(0, Ordering::Relaxed);
                    self.miss_since.store(0, Ordering::Relaxed);
                    self.reported.store(false, Ordering::Relaxed);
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
        // A missed block is only a glitch until the run lasts long enough to
        // mean the helper is stuck. This keeps one slow block under system
        // load from being reported as a dead plug-in.
        let now = self.start.elapsed().as_millis() as u32;
        let since = self.miss_since.load(Ordering::Relaxed);
        if since == 0 {
            self.miss_since
                .store(now.saturating_add(1), Ordering::Relaxed);
        } else if now.saturating_sub(since.saturating_sub(1)) >= FAILURE_WINDOW.as_millis() as u32 {
            self.miss_since.store(0, Ordering::Relaxed);
            self.retry_at.store(
                now.saturating_add(RETRY_AFTER.as_millis() as u32),
                Ordering::Relaxed,
            );
            // Restarting twice within a few seconds means the plug-in itself
            // is stuck; stop thrashing and pass audio through for a while.
            let last = self.last_recovery.load(Ordering::Relaxed);
            if last != 0 && now.saturating_sub(last) < 5_000 {
                if !self.reported.swap(true, Ordering::Relaxed) {
                    eprintln!(
                        "DontreeCrab: the 32-bit plug-in \"{}\" keeps stopping; passing audio through",
                        self.name
                    );
                }
                self.retry_at.store(
                    now.saturating_add(LONG_RETRY.as_millis() as u32),
                    Ordering::Relaxed,
                );
                return false;
            }
            self.last_recovery.store(now.max(1), Ordering::Relaxed);
            if !self.reported.swap(true, Ordering::Relaxed) {
                eprintln!(
                    "DontreeCrab: the 32-bit plug-in \"{}\" stopped answering; restarting its host",
                    self.name
                );
            }
            // The UI thread owns the restart (killing and starting a process
            // must not run on the audio thread).
            self.recover_requested.store(true, Ordering::Relaxed);
        }
        false
    }

    /// Restarts the helper after it stopped answering.
    ///
    /// The shared mapping and events are kept; only the process is replaced,
    /// and the last parameter values are pushed back into the fresh plug-in.
    /// Runs off the audio thread (driven by [`Self::needs_recovery`]).
    pub fn recover(&self) {
        if self.recovering.swap(true, Ordering::SeqCst) {
            return;
        }
        // Let an in-flight `round_trip` hit its timeout before touching the
        // handshake fields.
        std::thread::sleep(Duration::from_millis(50));
        if let Some(mut child) = self.child.lock().ok().and_then(|mut slot| slot.take()) {
            let _ = child.kill();
            let _ = child.wait();
        }
        unsafe {
            ResetEvent(self.handles.ready);
            ResetEvent(self.handles.data);
            ResetEvent(self.handles.done);
            let header = vst32_header(self.handles.view);
            header.command = VST32_CMD_NONE;
            header.command_seq = header.command_seq.wrapping_add(1);
            header.param_ack = header.command_seq;
            header.seq = header.seq.wrapping_add(1);
            header.done_seq = header.seq;
            header.status = 0;
            header.sample_rate = self.sample_rate;
            header.block_size = self.block_size as u32;
        }
        let started = spawn_helper(&self.base, &self.path, self.sample_rate, self.block_size)
            .and_then(|child| {
                if let Ok(mut slot) = self.child.lock() {
                    *slot = Some(child);
                }
                let ready = unsafe {
                    WaitForSingleObject(
                        self.handles.ready,
                        LOAD_TIMEOUT.as_millis().min(u32::MAX as u128) as u32,
                    )
                };
                if ready != WAIT_OBJECT_0 {
                    return Err("the plug-in host did not answer".to_owned());
                }
                let status = unsafe { vst32_header(self.handles.view).status };
                if status != VST32_STATUS_READY {
                    return Err("the plug-in host could not reload the plug-in".to_owned());
                }
                Ok(())
            });
        match started {
            Ok(()) => {
                // Warm the new audio thread and restore the saved parameters.
                let mut left = vec![0.0f32; self.block_size.clamp(64, VST32_MAX_FRAMES)];
                let mut right = left.clone();
                for _ in 0..4 {
                    if self.round_trip_with(&mut left, &mut right, Duration::from_millis(500)) {
                        break;
                    }
                }
                let params = self
                    .last_params
                    .lock()
                    .map(|values| values.clone())
                    .unwrap_or_default();
                if !params.is_empty() {
                    self.set_parameters(&params);
                }
                self.misses.store(0, Ordering::Relaxed);
                self.miss_since.store(0, Ordering::Relaxed);
                self.retry_at.store(0, Ordering::Relaxed);
                self.reported.store(false, Ordering::Relaxed);
            }
            Err(error) => {
                // Keep passing audio through rather than timing out on every
                // block; the user can remove and re-add the plug-in.
                eprintln!(
                    "DontreeCrab: the 32-bit plug-in \"{}\" could not be restarted ({error}); passing audio through",
                    self.name
                );
                let now = self.start.elapsed().as_millis() as u32;
                self.retry_at.store(
                    now.saturating_add(LONG_RETRY.as_millis() as u32),
                    Ordering::Relaxed,
                );
            }
        }
        self.recovering.store(false, Ordering::SeqCst);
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
        let child = self.child.lock().ok().and_then(|mut slot| slot.take());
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

    fn vendor(&self) -> &str {
        &self.vendor
    }

    fn unique_id(&self) -> u32 {
        self.unique_id
    }

    fn state_blob(&self) -> Option<Vec<u8>> {
        let (total, _, _) = self.preset_identity().ok()?;
        if total == 0 {
            return None;
        }
        self.read_chunk(total as usize).ok()
    }

    fn restore_state_blob(&self, data: &[u8]) -> bool {
        self.write_chunk(data).is_ok()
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

    fn latency(&self) -> usize {
        if self.handles.view.is_null() {
            return 0;
        }
        unsafe { vst32_header(self.handles.view).latency as usize }
    }

    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        // A restart is under way: pass the block through untouched instead of
        // waiting on a helper that is being replaced.
        if self.recovering.load(Ordering::Relaxed) {
            return;
        }
        let retry_at = self.retry_at.load(Ordering::Relaxed);
        if retry_at != 0 {
            if (self.start.elapsed().as_millis() as u32) < retry_at {
                return;
            }
            self.retry_at.store(0, Ordering::Relaxed);
            self.misses.store(0, Ordering::Relaxed);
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

    fn parameter_count(&self) -> usize {
        // The helper reports the count together with the values.
        self.parameters().len()
    }

    fn parameters(&self) -> Vec<f32> {
        if self.handles.view.is_null() {
            return Vec::new();
        }
        if !self.command_and_wait(VST32_CMD_GET_PARAMS, Duration::from_millis(500)) {
            return Vec::new();
        }
        unsafe {
            let header = vst32_header(self.handles.view);
            let count = (header.param_count as usize).min(VST32_PARAM_MAX);
            header.params[..count].to_vec()
        }
    }

    fn set_parameters(&self, values: &[f32]) {
        self.apply_parameters(values);
    }

    fn save_preset(&self, path: &Path) -> Result<(), String> {
        BridgedPlugin::save_preset(self, path)
    }

    fn load_preset(&self, path: &Path) -> Result<(), String> {
        BridgedPlugin::load_preset(self, path)
    }

    fn needs_recovery(&self) -> bool {
        self.recover_requested.swap(false, Ordering::Relaxed)
    }

    fn recover(&self) {
        BridgedPlugin::recover(self);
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
        let child = self.child.lock().ok().and_then(|mut slot| slot.take());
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
