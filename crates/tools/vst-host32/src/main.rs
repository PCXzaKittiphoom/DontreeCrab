//! 32-bit VST2 plug-in host process.
//!
//! Started by the 64-bit player with the names of a shared-memory mapping and
//! four events. The process loads one 32-bit VST2 DLL, processes the audio
//! blocks the player sends and hosts the plug-in editor in its own window.

// Hidden helper process: release builds never create a console window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
#![cfg_attr(not(windows), allow(dead_code))]

#[cfg(windows)]
mod host {
    use rustysynth::VstPlugin;
    use rustysynth::vst_shared::{
        VST32_CHUNK_WINDOW, VST32_CMD_CLOSE_EDITOR, VST32_CMD_GET_CHUNK_DATA,
        VST32_CMD_GET_CHUNK_INFO, VST32_CMD_GET_PARAMS, VST32_CMD_NONE, VST32_CMD_OPEN_EDITOR,
        VST32_CMD_QUIT, VST32_CMD_SET_CHUNK_APPLY, VST32_CMD_SET_CHUNK_BEGIN,
        VST32_CMD_SET_CHUNK_DATA, VST32_CMD_SET_FORMAT, VST32_CMD_SET_PARAMS,
        VST32_FLAG_HAS_EDITOR, VST32_MAGIC, VST32_MAP_SIZE, VST32_MAX_FRAMES, VST32_PARAM_MAX,
        VST32_STATUS_FAILED, VST32_STATUS_READY, VST32_VERSION, vst32_block, vst32_header,
    };
    use std::ffi::{OsStr, c_void};
    use std::os::windows::ffi::OsStrExt;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
    use std::sync::{Arc, OnceLock};
    use windows_sys::Win32::Foundation::{
        CloseHandle, HANDLE, HWND, LPARAM, LRESULT, WAIT_OBJECT_0, WPARAM,
    };
    use windows_sys::Win32::Graphics::Gdi::{COLOR_WINDOW, HBRUSH, UpdateWindow};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::Memory::{
        FILE_MAP_ALL_ACCESS, MapViewOfFile, OpenFileMappingW, UnmapViewOfFile,
    };
    use windows_sys::Win32::System::Threading::{
        ABOVE_NORMAL_PRIORITY_CLASS, GetCurrentProcess, GetCurrentThread, OpenEventW, OpenProcess,
        PROCESS_POWER_THROTTLING_CURRENT_VERSION, PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
        PROCESS_POWER_THROTTLING_STATE, ProcessPowerThrottling, SetEvent, SetPriorityClass,
        SetProcessInformation, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL, TerminateProcess,
        WaitForSingleObject,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AdjustWindowRectEx, CW_USEDEFAULT, CreateIconFromResourceEx, CreateWindowExW,
        DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, HICON, HWND_TOPMOST,
        ICON_BIG, ICON_SMALL, KillTimer, MSG, PostMessageW, PostQuitMessage, RegisterClassW,
        SW_SHOW, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SendMessageW, SetTimer,
        SetWindowPos, ShowWindow, TranslateMessage, WM_APP, WM_CLOSE, WM_DESTROY, WM_SETICON,
        WM_TIMER, WNDCLASSW, WS_CAPTION, WS_MINIMIZEBOX, WS_OVERLAPPED, WS_SYSMENU, WS_VISIBLE,
    };

    const CONTROL_CLASS: &str = "DontreeCrabVst32Control";
    const EDITOR_CLASS: &str = "DontreeCrabVst32Editor";
    /// Posted by the control thread when the player sends a command.
    const WM_COMMAND_READY: u32 = WM_APP + 1;
    /// Posted by the watchdog when the player process has exited.
    const WM_PARENT_GONE: u32 = WM_APP + 2;
    const EDITOR_TIMER: usize = 1;
    /// `EVENT_MODIFY_STATE` from winnt.h (not exposed by windows-sys).
    const EVENT_MODIFY_STATE: u32 = 0x0002;
    /// `SYNCHRONIZE` from winnt.h.
    const SYNCHRONIZE: u32 = 0x0010_0000;

    struct Arguments {
        map: String,
        data: String,
        done: String,
        ctrl: String,
        ready: String,
        dll: PathBuf,
        sample_rate: f32,
        block_size: usize,
        parent: u32,
    }

    impl Arguments {
        fn parse() -> Result<Self, String> {
            let mut map = None;
            let mut data = None;
            let mut done = None;
            let mut ctrl = None;
            let mut ready = None;
            let mut dll = None;
            let mut sample_rate = 44_100.0_f32;
            let mut block_size = 512_usize;
            let mut parent = 0_u32;
            let mut args = std::env::args().skip(1);
            while let Some(flag) = args.next() {
                let mut value = || {
                    args.next()
                        .ok_or_else(|| format!("missing value after {flag}"))
                };
                match flag.as_str() {
                    "--map" => map = Some(value()?),
                    "--data" => data = Some(value()?),
                    "--done" => done = Some(value()?),
                    "--ctrl" => ctrl = Some(value()?),
                    "--ready" => ready = Some(value()?),
                    "--dll" => dll = Some(PathBuf::from(value()?)),
                    "--rate" => {
                        sample_rate = value()?.parse().map_err(|_| "invalid --rate".to_owned())?
                    }
                    "--block" => {
                        block_size = value()?.parse().map_err(|_| "invalid --block".to_owned())?
                    }
                    "--parent" => {
                        parent = value()?
                            .parse()
                            .map_err(|_| "invalid --parent".to_owned())?
                    }
                    other => return Err(format!("unknown argument {other}")),
                }
            }
            Ok(Self {
                map: map.ok_or("missing --map")?,
                data: data.ok_or("missing --data")?,
                done: done.ok_or("missing --done")?,
                ctrl: ctrl.ok_or("missing --ctrl")?,
                ready: ready.ok_or("missing --ready")?,
                dll: dll.ok_or("missing --dll")?,
                sample_rate,
                block_size,
                parent,
            })
        }
    }

    /// Application icon (ICO bytes) so the plug-in editor window looks like
    /// the player instead of a generic console process.
    const ICON: &[u8] = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../logo/DontreeCrab_icon.ico"
    ));

    static ICONS: OnceLock<(usize, usize)> = OnceLock::new();

    /// Finds the ICO image closest to `size` pixels (0 in the directory means
    /// 256).
    fn ico_image(size: u32) -> Option<&'static [u8]> {
        if ICON.len() < 6 || ICON[2] != 1 || ICON[3] != 0 {
            return None;
        }
        let count = u16::from_le_bytes([ICON[4], ICON[5]]) as usize;
        let mut best: Option<(u32, &'static [u8])> = None;
        for index in 0..count {
            let base = 6 + index * 16;
            if base + 16 > ICON.len() {
                break;
            }
            let width = if ICON[base] == 0 {
                256
            } else {
                ICON[base] as u32
            };
            let bytes = u32::from_le_bytes([
                ICON[base + 8],
                ICON[base + 9],
                ICON[base + 10],
                ICON[base + 11],
            ]) as usize;
            let offset = u32::from_le_bytes([
                ICON[base + 12],
                ICON[base + 13],
                ICON[base + 14],
                ICON[base + 15],
            ]) as usize;
            let Some(image) = ICON.get(offset..offset + bytes) else {
                continue;
            };
            let closer =
                best.is_none_or(|(current, _)| width.abs_diff(size) < current.abs_diff(size));
            if closer {
                best = Some((width, image));
            }
        }
        best.map(|(_, image)| image)
    }

    fn create_icon(image: &[u8], size: i32) -> usize {
        unsafe {
            CreateIconFromResourceEx(
                image.as_ptr(),
                image.len() as u32,
                1,
                0x0003_0000,
                size,
                size,
                0,
            ) as usize
        }
    }

    /// Small (16 px) and large (32 px) title-bar icons, created once.
    fn editor_icons() -> (usize, usize) {
        *ICONS.get_or_init(|| {
            let small = ico_image(16)
                .map(|image| create_icon(image, 16))
                .unwrap_or(0);
            let big = ico_image(32)
                .map(|image| create_icon(image, 32))
                .filter(|handle| *handle != 0)
                .unwrap_or(small);
            (small, big)
        })
    }

    fn wide(text: &str) -> Vec<u16> {
        OsStr::new(text)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    struct Host {
        plugin: Arc<VstPlugin>,
        /// Mapping base address, used by the window thread for commands.
        view: usize,
        quit: AtomicBool,
        editor: AtomicIsize,
        control: AtomicIsize,
        /// Sequence number of the last command this thread handled.
        last_command: AtomicU32,
        /// Chunk read for `GET_CHUNK_INFO`, served window by window through
        /// `GET_CHUNK_DATA`.
        read_chunk: std::sync::Mutex<Vec<u8>>,
        /// Chunk being uploaded through `SET_CHUNK_*`.
        write_chunk: std::sync::Mutex<Vec<u8>>,
    }

    unsafe impl Send for Host {}
    unsafe impl Sync for Host {}

    static HOST: OnceLock<Host> = OnceLock::new();
    static AUDIO_THREAD: std::sync::Mutex<Option<std::thread::JoinHandle<()>>> =
        std::sync::Mutex::new(None);

    fn host() -> &'static Host {
        HOST.get().expect("host is initialized first")
    }

    pub fn main() -> i32 {
        unsafe {
            // Stay responsive while the player renders audio in the foreground.
            SetPriorityClass(GetCurrentProcess(), ABOVE_NORMAL_PRIORITY_CLASS);
            // Windows 11 otherwise power-throttles a background process; a
            // throttled audio thread misses the bridge's 20 ms block deadline.
            let state = PROCESS_POWER_THROTTLING_STATE {
                Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
                ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
                StateMask: 0,
            };
            let _ = SetProcessInformation(
                GetCurrentProcess(),
                ProcessPowerThrottling,
                &state as *const PROCESS_POWER_THROTTLING_STATE as *const c_void,
                std::mem::size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
            );
        }
        let arguments = match Arguments::parse() {
            Ok(arguments) => arguments,
            Err(error) => {
                eprintln!("vst-host32: {error}");
                return 2;
            }
        };
        let map_name = wide(&arguments.map);
        let data_name = wide(&arguments.data);
        let done_name = wide(&arguments.done);
        let ctrl_name = wide(&arguments.ctrl);
        let ready_name = wide(&arguments.ready);

        unsafe {
            let mapping = OpenFileMappingW(FILE_MAP_ALL_ACCESS, 0, map_name.as_ptr());
            if mapping.is_null() {
                eprintln!("vst-host32: could not open the shared memory");
                return 3;
            }
            let view =
                MapViewOfFile(mapping, FILE_MAP_ALL_ACCESS, 0, 0, VST32_MAP_SIZE).Value as *mut u8;
            if view.is_null() {
                eprintln!("vst-host32: could not map the shared memory");
                CloseHandle(mapping);
                return 3;
            }
            let data = OpenEventW(EVENT_MODIFY_STATE | SYNCHRONIZE, 0, data_name.as_ptr());
            let done = OpenEventW(EVENT_MODIFY_STATE | SYNCHRONIZE, 0, done_name.as_ptr());
            let ctrl = OpenEventW(EVENT_MODIFY_STATE | SYNCHRONIZE, 0, ctrl_name.as_ptr());
            let ready = OpenEventW(EVENT_MODIFY_STATE | SYNCHRONIZE, 0, ready_name.as_ptr());
            if data.is_null() || done.is_null() || ctrl.is_null() || ready.is_null() {
                eprintln!("vst-host32: could not open the shared events");
                UnmapViewOfFile(
                    windows_sys::Win32::System::Memory::MEMORY_MAPPED_VIEW_ADDRESS {
                        Value: view as *mut c_void,
                    },
                );
                CloseHandle(mapping);
                return 3;
            }

            let header = vst32_header(view);
            if header.magic != VST32_MAGIC || header.version != VST32_VERSION {
                header.status = VST32_STATUS_FAILED;
                header.set_error("the 32-bit plug-in host protocol does not match the player");
                SetEvent(ready);
                return 4;
            }

            let plugin = match VstPlugin::load(
                &arguments.dll,
                arguments.sample_rate,
                arguments.block_size,
            ) {
                Ok(plugin) => plugin,
                Err(error) => {
                    header.status = VST32_STATUS_FAILED;
                    header.set_error(&error);
                    SetEvent(ready);
                    return 5;
                }
            };
            let has_editor = plugin.has_editor();
            let (width, height) = plugin.editor_size();

            let _ = HOST.set(Host {
                plugin: plugin.clone(),
                view: view as usize,
                quit: AtomicBool::new(false),
                editor: AtomicIsize::new(0),
                control: AtomicIsize::new(0),
                last_command: AtomicU32::new(0),
                read_chunk: std::sync::Mutex::new(Vec::new()),
                write_chunk: std::sync::Mutex::new(Vec::new()),
            });

            // The control window must exist before the player is told that we
            // are ready; otherwise a command sent right after loading is lost.
            let instance = GetModuleHandleW(std::ptr::null());
            register_class(CONTROL_CLASS, instance);
            register_class(EDITOR_CLASS, instance);
            let control = CreateWindowExW(
                0,
                wide(CONTROL_CLASS).as_ptr(),
                std::ptr::null(),
                0,
                0,
                0,
                0,
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                instance,
                std::ptr::null_mut(),
            );
            if control.is_null() {
                header.status = VST32_STATUS_FAILED;
                header.set_error("the 32-bit plug-in host could not create its window");
                SetEvent(ready);
                return 6;
            }
            host().control.store(control as isize, Ordering::Relaxed);

            header.set_name(VstPlugin::name(&plugin));
            header.set_vendor(VstPlugin::vendor(&plugin));
            header.flags = if has_editor { VST32_FLAG_HAS_EDITOR } else { 0 };
            header.latency = VstPlugin::latency(&plugin) as u32;
            header.editor_width = width;
            header.editor_height = height;
            header.unique_id = VstPlugin::unique_id(&plugin);
            header.plugin_version = VstPlugin::plugin_version(&plugin);

            // The audio thread must be waiting before the player is told that
            // the host is ready, otherwise the first blocks race the thread
            // start and the bridge can time out.
            // Audio thread: one block per data event.
            {
                let plugin = plugin.clone();
                let quit = &host().quit;
                let view = view as usize;
                let data = data as usize;
                let done = done as usize;
                let mut sample_rate = arguments.sample_rate;
                let mut block_size = arguments.block_size;
                let handle = std::thread::spawn(move || {
                    SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
                    let data = data as HANDLE;
                    let done = done as HANDLE;
                    let view = view as *mut u8;
                    loop {
                        if quit.load(Ordering::Relaxed) {
                            break;
                        }
                        let signaled = WaitForSingleObject(data, 100) == WAIT_OBJECT_0;
                        if quit.load(Ordering::Relaxed) {
                            break;
                        }
                        if !signaled {
                            continue;
                        }
                        let (seq, index, frames, rate, block) = {
                            let header = vst32_header(view);
                            (
                                header.seq,
                                (header.buffer & 1) as usize,
                                header.frames as usize,
                                header.sample_rate,
                                header.block_size as usize,
                            )
                        };
                        if rate != sample_rate || block != block_size {
                            // Reconfigure between blocks so the plug-in is
                            // never prepared while it is processing.
                            plugin.prepare(rate, block);
                            sample_rate = rate;
                            block_size = block;
                            vst32_header(view).latency = VstPlugin::latency(&plugin) as u32;
                        }
                        if frames == 0 || frames > VST32_MAX_FRAMES {
                            continue;
                        }
                        let block = vst32_block(view, index);
                        plugin.process(&mut block.left[..frames], &mut block.right[..frames]);
                        vst32_header(view).done_seq = seq;
                        SetEvent(done);
                    }
                });
                *AUDIO_THREAD.lock().unwrap() = Some(handle);
            }

            header.status = VST32_STATUS_READY;
            SetEvent(ready);

            // Control thread: turn control events into window messages.
            {
                let ctrl = ctrl as usize;
                std::thread::spawn(move || {
                    let ctrl = ctrl as HANDLE;
                    loop {
                        if host().quit.load(Ordering::Relaxed) {
                            break;
                        }
                        if WaitForSingleObject(ctrl, 200) == WAIT_OBJECT_0 {
                            let control = host().control.load(Ordering::Relaxed) as HWND;
                            if !control.is_null() {
                                PostMessageW(control, WM_COMMAND_READY, 0, 0);
                            }
                        }
                    }
                });
            }

            // Watchdog: exit when the player closes.
            if arguments.parent != 0 {
                let parent = OpenProcess(SYNCHRONIZE, 0, arguments.parent);
                if !parent.is_null() {
                    let parent = parent as usize;
                    std::thread::spawn(move || {
                        let parent = parent as HANDLE;
                        WaitForSingleObject(parent, u32::MAX);
                        let control = host().control.load(Ordering::Relaxed) as HWND;
                        if !control.is_null() {
                            PostMessageW(control, WM_PARENT_GONE, 0, 0);
                        }
                        CloseHandle(parent);
                    });
                }
            }

            let mut message: MSG = std::mem::zeroed();
            while GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) > 0 {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
            host().quit.store(true, Ordering::Relaxed);
            DestroyWindow(control);
            // The audio thread reads the shared mapping and the events, so it
            // must be finished before anything is released.
            if let Some(handle) = AUDIO_THREAD.lock().unwrap().take() {
                let _ = handle.join();
            }
            plugin.close_editor();
            VstPlugin::close(&plugin);
            CloseHandle(data);
            CloseHandle(done);
            CloseHandle(ctrl);
            CloseHandle(ready);
            UnmapViewOfFile(
                windows_sys::Win32::System::Memory::MEMORY_MAPPED_VIEW_ADDRESS {
                    Value: view as *mut c_void,
                },
            );
            CloseHandle(mapping);
            // Everything the plug-in owns is released; end the process
            // without running DLL detach handlers, which many plug-ins do not
            // expect from a host that is already shutting down.
            TerminateProcess(
                windows_sys::Win32::System::Threading::GetCurrentProcess(),
                0,
            );
            0
        }
    }

    fn register_class(name: &str, instance: windows_sys::Win32::Foundation::HINSTANCE) {
        // Windows keeps the pointer, not a copy, so the UTF-16 name must live
        // for as long as the class is registered.
        let class_name: &'static [u16] = Box::leak(wide(name).into_boxed_slice());
        let (_, big_icon) = editor_icons();
        let class = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(window_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: instance,
            hIcon: big_icon as HICON,
            hCursor: std::ptr::null_mut(),
            hbrBackground: (COLOR_WINDOW as usize + 1) as HBRUSH,
            lpszMenuName: std::ptr::null(),
            lpszClassName: class_name.as_ptr(),
        };
        unsafe {
            RegisterClassW(&class);
        }
    }

    fn is_editor(hwnd: HWND) -> bool {
        host().editor.load(Ordering::Relaxed) == hwnd as isize
    }

    fn open_editor() {
        unsafe {
            let state = host();
            if state.editor.load(Ordering::Relaxed) != 0 {
                return;
            }
            let (width, height) = state.plugin.editor_size();
            let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_VISIBLE;
            let mut rect = windows_sys::Win32::Foundation::RECT {
                left: 0,
                top: 0,
                right: width,
                bottom: height,
            };
            AdjustWindowRectEx(&mut rect, style, 0, 0);
            let title = wide(state.plugin.name());
            let hwnd = CreateWindowExW(
                0,
                wide(EDITOR_CLASS).as_ptr(),
                title.as_ptr(),
                style,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                rect.right - rect.left,
                rect.bottom - rect.top,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                GetModuleHandleW(std::ptr::null()),
                std::ptr::null_mut(),
            );
            if hwnd.is_null() {
                return;
            }
            state.editor.store(hwnd as isize, Ordering::Relaxed);
            let (small_icon, big_icon) = editor_icons();
            SendMessageW(hwnd, WM_SETICON, ICON_SMALL as usize, small_icon as isize);
            SendMessageW(hwnd, WM_SETICON, ICON_BIG as usize, big_icon as isize);
            state.plugin.open_editor(hwnd as isize);
            ShowWindow(hwnd, SW_SHOW);
            UpdateWindow(hwnd);
            // The player's effect panel is always-on-top; keep the editor
            // above it too.
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
            );
            SetTimer(hwnd, EDITOR_TIMER, 15, None);
        }
    }

    fn close_editor() {
        let editor = host().editor.load(Ordering::Relaxed) as HWND;
        if !editor.is_null() {
            unsafe {
                PostMessageW(editor, WM_CLOSE, 0, 0);
            }
        }
    }

    /// Follows a size request the plug-in made with `audioMasterSizeWindow`
    /// (its own zoom button or resize grip) by growing the editor window.
    unsafe fn apply_editor_resize(hwnd: HWND) {
        let Some((width, height)) = host().plugin.take_editor_resize_request() else {
            return;
        };
        let width = width.clamp(120, 4096);
        let height = height.clamp(80, 4096);
        unsafe {
            let style = windows_sys::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
                hwnd,
                windows_sys::Win32::UI::WindowsAndMessaging::GWL_STYLE,
            ) as u32;
            let mut rect = windows_sys::Win32::Foundation::RECT {
                left: 0,
                top: 0,
                right: width,
                bottom: height,
            };
            AdjustWindowRectEx(&mut rect, style, 0, 0);
            SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                0,
                0,
                rect.right - rect.left,
                rect.bottom - rect.top,
                SWP_NOMOVE | SWP_NOZORDER,
            );
        }
    }

    unsafe fn handle_command() {
        let header = unsafe { vst32_header(host().view as *mut u8) };
        // The player and this thread share one command slot; compare the
        // sequence number instead of clearing the slot, otherwise a command
        // written while another one is being handled would be lost.
        let sequence = header.command_seq;
        if sequence == host().last_command.load(Ordering::Relaxed) {
            return;
        }
        host().last_command.store(sequence, Ordering::Relaxed);
        let command = header.command;
        match command {
            VST32_CMD_OPEN_EDITOR => open_editor(),
            VST32_CMD_CLOSE_EDITOR => close_editor(),
            VST32_CMD_SET_FORMAT => {
                let rate = header.sample_rate;
                let block = header.block_size as usize;
                host().plugin.prepare(rate, block);
                let header = unsafe { vst32_header(host().view as *mut u8) };
                header.latency = VstPlugin::latency(&host().plugin) as u32;
            }
            VST32_CMD_GET_PARAMS => {
                let values = host().plugin.parameters();
                let header = unsafe { vst32_header(host().view as *mut u8) };
                let count = values.len().min(VST32_PARAM_MAX);
                header.params[..count].copy_from_slice(&values[..count]);
                header.param_count = count as u32;
                header.param_ack = sequence;
            }
            VST32_CMD_SET_PARAMS => {
                let header = unsafe { vst32_header(host().view as *mut u8) };
                let count = (header.param_count as usize).min(VST32_PARAM_MAX);
                let values = header.params[..count].to_vec();
                host().plugin.set_parameters(&values);
                header.param_ack = sequence;
            }
            VST32_CMD_GET_CHUNK_INFO => {
                let chunk = host().plugin.state_chunk(1).unwrap_or_default();
                let header = unsafe { vst32_header(host().view as *mut u8) };
                header.chunk_total = chunk.len() as u32;
                header.unique_id = VstPlugin::unique_id(&host().plugin);
                header.plugin_version = VstPlugin::plugin_version(&host().plugin);
                if let Ok(mut cache) = host().read_chunk.lock() {
                    *cache = chunk;
                }
                header.param_ack = sequence;
            }
            VST32_CMD_GET_CHUNK_DATA => {
                let header = unsafe { vst32_header(host().view as *mut u8) };
                let offset = header.chunk_offset as usize;
                let Ok(cache) = host().read_chunk.lock() else {
                    header.set_error("the preset chunk cache is unavailable");
                    return;
                };
                let remaining = cache.len().saturating_sub(offset);
                let count = remaining.min(VST32_CHUNK_WINDOW);
                header.chunk[..count].copy_from_slice(&cache[offset..offset + count]);
                header.chunk_size = count as u32;
                header.param_ack = sequence;
            }
            VST32_CMD_SET_CHUNK_BEGIN => {
                let header = unsafe { vst32_header(host().view as *mut u8) };
                let total = header.chunk_total as usize;
                // A host can only send what it has already parsed from a file;
                // the cap keeps a malformed size from reserving the world.
                const MAX_CHUNK: usize = 64 * 1024 * 1024;
                if total > MAX_CHUNK {
                    header.set_error("the preset chunk is too large for the 32-bit bridge");
                    return;
                }
                if let Ok(mut pending) = host().write_chunk.lock() {
                    pending.clear();
                    pending.resize(total, 0);
                }
                header.param_ack = sequence;
            }
            VST32_CMD_SET_CHUNK_DATA => {
                let header = unsafe { vst32_header(host().view as *mut u8) };
                let offset = header.chunk_offset as usize;
                let count = (header.chunk_size as usize).min(VST32_CHUNK_WINDOW);
                let Ok(mut pending) = host().write_chunk.lock() else {
                    header.set_error("the preset chunk buffer is unavailable");
                    return;
                };
                if offset + count > pending.len() {
                    header.set_error("the preset chunk window is out of range");
                    return;
                }
                pending[offset..offset + count].copy_from_slice(&header.chunk[..count]);
                header.param_ack = sequence;
            }
            VST32_CMD_SET_CHUNK_APPLY => {
                let header = unsafe { vst32_header(host().view as *mut u8) };
                let chunk = match host().write_chunk.lock() {
                    Ok(pending) => pending.clone(),
                    Err(_) => {
                        header.set_error("the preset chunk buffer is unavailable");
                        return;
                    }
                };
                if !host().plugin.set_state_chunk(1, &chunk) {
                    header.set_error("the plug-in rejected the preset chunk");
                    return;
                }
                header.param_ack = sequence;
            }
            VST32_CMD_QUIT => {
                host().quit.store(true, Ordering::Relaxed);
                unsafe {
                    DestroyWindow(host().control.load(Ordering::Relaxed) as HWND);
                }
            }
            VST32_CMD_NONE | _ => {}
        }
    }

    unsafe extern "system" fn window_proc(
        hwnd: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match message {
            WM_COMMAND_READY => {
                unsafe { handle_command() };
                0
            }
            WM_PARENT_GONE => {
                host().quit.store(true, Ordering::Relaxed);
                unsafe {
                    DestroyWindow(hwnd);
                }
                0
            }
            WM_TIMER if wparam == EDITOR_TIMER => {
                host().plugin.editor_idle();
                unsafe { apply_editor_resize(hwnd) };
                0
            }
            WM_CLOSE if is_editor(hwnd) => {
                unsafe {
                    host().plugin.close_editor();
                    KillTimer(hwnd, EDITOR_TIMER);
                    DestroyWindow(hwnd);
                }
                0
            }
            WM_DESTROY if is_editor(hwnd) => {
                host().editor.store(0, Ordering::Relaxed);
                0
            }
            WM_DESTROY => {
                unsafe { PostQuitMessage(0) };
                0
            }
            _ => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
        }
    }
}

#[cfg(windows)]
fn main() {
    std::process::exit(host::main());
}

#[cfg(not(windows))]
fn main() {
    eprintln!("vst-host32 only runs on Windows");
    std::process::exit(1);
}
