//! Hosts a VST2 plug-in editor inside a small Win32 window.

#![cfg(windows)]

use std::sync::atomic::{AtomicIsize, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex, Once, OnceLock, Weak};

use rustysynth::InsertPlugin;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::UpdateWindow;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, CW_USEDEFAULT, CreateIconFromResourceEx, CreateWindowExW, DefWindowProcW,
    DestroyWindow, DispatchMessageW, EnumChildWindows, FindWindowW, GW_CHILD, GWL_STYLE,
    GWLP_USERDATA, GetClientRect, GetMessageW, GetWindow, GetWindowLongPtrW,
    GetWindowThreadProcessId, HICON, HWND_TOPMOST, ICON_BIG, ICON_SMALL, IsWindow, MSG, PM_REMOVE,
    PeekMessageW, PostMessageW, PostQuitMessage, RegisterClassW, SIZE_MINIMIZED, SW_SHOW,
    SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW,
    SendMessageW, SetForegroundWindow, SetTimer, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    TranslateMessage, WM_CLOSE, WM_DESTROY, WM_QUIT, WM_SETICON, WM_SIZE, WM_TIMER, WNDCLASSW,
    WS_CAPTION, WS_CHILD, WS_MINIMIZEBOX, WS_OVERLAPPED, WS_SYSMENU, WS_THICKFRAME, WS_VISIBLE,
};

static REGISTER_CLASS: Once = Once::new();
static REGISTER_MAIN_CLASS: Once = Once::new();
static REGISTER_HOST_CLASS: Once = Once::new();
static REGISTER_VIEW_CLASS: Once = Once::new();

const HOST_IDLE_TIMER: usize = 0x0DC2;

/// Borderless child that hosts the plug-in's own editor window.
///
/// Some VST2 editors resize their parent to their view size (SOUND Canvas VA
/// does this). If the parent is the top-level frame, the resize eats the title
/// bar and the view is clipped; a child container keeps the frame intact.
unsafe extern "system" fn editor_view_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}

unsafe fn create_editor_view(parent: HWND, width: i32, height: i32) -> HWND {
    let class_name: Vec<u16> = "DontreeCrabVstEditorView\0".encode_utf16().collect();
    REGISTER_VIEW_CLASS.call_once(|| unsafe {
        let class = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(editor_view_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: GetModuleHandleW(std::ptr::null()),
            hIcon: std::ptr::null_mut(),
            hCursor: std::ptr::null_mut(),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: class_name.as_ptr(),
        };
        RegisterClassW(&class);
    });
    unsafe {
        CreateWindowExW(
            0,
            class_name.as_ptr(),
            std::ptr::null(),
            WS_CHILD | WS_VISIBLE,
            0,
            0,
            width.max(1),
            height.max(1),
            parent,
            std::ptr::null_mut(),
            GetModuleHandleW(std::ptr::null()),
            std::ptr::null_mut(),
        )
    }
}

/// Editors that were opened on the app's main thread and are pumped once per
/// frame instead of running their own message loop.
struct MainThreadEditor {
    plugin: Arc<dyn InsertPlugin>,
    hwnd: usize,
}

static MAIN_EDITORS: Mutex<Vec<MainThreadEditor>> = Mutex::new(Vec::new());

/// Editors running their own message loop on a spawned thread.
static THREAD_EDITORS: AtomicUsize = AtomicUsize::new(0);
/// Editors hosted by the loader/editor thread started with `editor_channel`.
static HOST_EDITORS: AtomicUsize = AtomicUsize::new(0);

/// True while at least one plug-in editor is open.
///
/// The player keeps a silent stream running in that state so the plug-in's own
/// keyboard or pads can be auditioned without a song.
pub fn editor_open() -> bool {
    THREAD_EDITORS.load(Ordering::Relaxed) > 0
        || HOST_EDITORS.load(Ordering::Relaxed) > 0
        || MAIN_EDITORS
            .lock()
            .map(|editors| !editors.is_empty())
            .unwrap_or(false)
}

/// Application icon (ICO bytes) so the editor windows carry the same icon as
/// the player, without depending on a file next to the executable.
const ICON: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../logo/DontreeCrab_icon.ico"
));

static ICONS: OnceLock<(usize, usize)> = OnceLock::new();

/// Finds the ICO image closest to `size` pixels (0 in the directory means 256).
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
        let closer = best.is_none_or(|(current, _)| width.abs_diff(size) < current.abs_diff(size));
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

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_CLOSE => {
            unsafe {
                // Take the plug-in out of the window *before* closing it:
                // close_editor can pump messages (the isolated host does), and
                // a nested WM_CLOSE that found the same pointer again would
                // free the Arc twice.
                let raw = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Arc<dyn InsertPlugin>;
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                if !raw.is_null() {
                    let plugin = Box::from_raw(raw);
                    plugin.close_editor();
                }
                DestroyWindow(hwnd);
            }
            0
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            0
        }
        WM_SIZE if wparam != SIZE_MINIMIZED as usize => {
            unsafe {
                let view = GetWindow(hwnd, GW_CHILD);
                let mut rect = RECT::default();
                if GetClientRect(hwnd, &mut rect) != 0 {
                    let width = (rect.right - rect.left).max(1);
                    let height = (rect.bottom - rect.top).max(1);
                    if !view.is_null() {
                        SetWindowPos(
                            view,
                            std::ptr::null_mut(),
                            0,
                            0,
                            width,
                            height,
                            SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
                        );
                    }
                    let raw =
                        GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Arc<dyn InsertPlugin>;
                    if !raw.is_null() {
                        (*raw).set_editor_bounds(width, height);
                    }
                }
            }
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
}

unsafe extern "system" fn main_editor_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_CLOSE => {
            unsafe {
                // See `window_proc`: clear the pointer first so a message
                // pumped from close_editor cannot free it a second time.
                let raw = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Arc<dyn InsertPlugin>;
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                if !raw.is_null() {
                    let plugin = Box::from_raw(raw);
                    plugin.close_editor();
                }
                DestroyWindow(hwnd);
            }
            0
        }
        // The app owns the thread's message loop; a spawned editor must not
        // post WM_QUIT here.
        WM_DESTROY => 0,
        WM_SIZE if wparam != SIZE_MINIMIZED as usize => {
            unsafe {
                let raw = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Arc<dyn InsertPlugin>;
                if !raw.is_null() {
                    let plugin = &*raw;
                    let mut rect = RECT::default();
                    if GetClientRect(hwnd, &mut rect) != 0 {
                        let width = (rect.right - rect.left).max(1);
                        let height = (rect.bottom - rect.top).max(1);
                        // The view container fills the client area; the plug-in
                        // view inside it is resized by set_editor_bounds.
                        let view = GetWindow(hwnd, GW_CHILD);
                        if !view.is_null() {
                            SetWindowPos(
                                view,
                                std::ptr::null_mut(),
                                0,
                                0,
                                width,
                                height,
                                SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
                            );
                        }
                        plugin.set_editor_bounds(width, height);
                    }
                }
            }
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
}

/// Opens a VST3 editor on the app's main thread.
///
/// Many VST3 editors create their `IEditController` on the host's main thread
/// and require the view to be attached from that same thread. The window is
/// kept in `MAIN_EDITORS` and [`pump_main_thread_editors`] drives its message
/// queue once per UI frame, so the player stays responsive.
pub fn open_on_main_thread(plugin: Arc<dyn InsertPlugin>, title: String) {
    let mut editors = MAIN_EDITORS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(existing) = editors
        .iter()
        .find(|editor| Arc::ptr_eq(&editor.plugin, &plugin))
    {
        unsafe {
            SetForegroundWindow(existing.hwnd as HWND);
        }
        return;
    }

    let class_name: Vec<u16> = "DontreeCrabVst3EditorHost\0".encode_utf16().collect();
    let (small_icon, big_icon) = editor_icons();
    REGISTER_MAIN_CLASS.call_once(|| unsafe {
        let class = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(main_editor_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: GetModuleHandleW(std::ptr::null()),
            hIcon: big_icon as HICON,
            hCursor: std::ptr::null_mut(),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: class_name.as_ptr(),
        };
        RegisterClassW(&class);
    });

    let (width, height) = plugin.editor_size();
    // A resizable frame: plug-in editors show their own resize grip (and
    // follow a zoom toggle) only for hosts that can grow the window.
    let style =
        WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_THICKFRAME | WS_VISIBLE;
    let mut rect = windows_sys::Win32::Foundation::RECT {
        left: 0,
        top: 0,
        right: width,
        bottom: height,
    };
    unsafe {
        AdjustWindowRectEx(&mut rect, style, 0, 0);
    }
    let title_wide: Vec<u16> = format!("{title}\0").encode_utf16().collect();
    let hwnd = unsafe {
        CreateWindowExW(
            0,
            class_name.as_ptr(),
            title_wide.as_ptr(),
            style,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            rect.right - rect.left,
            rect.bottom - rect.top,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            GetModuleHandleW(std::ptr::null()),
            std::ptr::null_mut(),
        )
    };
    if hwnd.is_null() {
        return;
    }

    let view = unsafe {
        let mut client = RECT::default();
        GetClientRect(hwnd, &mut client);
        create_editor_view(
            hwnd,
            (client.right - client.left).max(1),
            (client.bottom - client.top).max(1),
        )
    };
    if view.is_null() {
        unsafe {
            DestroyWindow(hwnd);
        }
        return;
    }

    unsafe {
        let raw = Box::into_raw(Box::new(plugin.clone()));
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw as isize);
        SendMessageW(hwnd, WM_SETICON, ICON_SMALL as usize, small_icon as isize);
        SendMessageW(hwnd, WM_SETICON, ICON_BIG as usize, big_icon as isize);
        ShowWindow(hwnd, SW_SHOW);
        UpdateWindow(hwnd);
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
        );
    }

    if !plugin.open_editor(view as isize) {
        unsafe {
            let raw = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Arc<dyn InsertPlugin>;
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            if !raw.is_null() {
                drop(Box::from_raw(raw));
            }
            DestroyWindow(hwnd);
        }
        return;
    }
    if !plugin.editor_can_resize() {
        // A fixed-size editor: remove the resize frame so the user cannot
        // stretch the window past the view, then fit the frame to the view.
        unsafe {
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
            let fixed = (style & !WS_THICKFRAME) | WS_VISIBLE;
            SetWindowLongPtrW(hwnd, GWL_STYLE, fixed as isize);
            let (width, height) = plugin.editor_size();
            let mut rect = RECT {
                left: 0,
                top: 0,
                right: width,
                bottom: height,
            };
            AdjustWindowRectEx(&mut rect, fixed, 0, 0);
            SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                0,
                0,
                rect.right - rect.left,
                rect.bottom - rect.top,
                SWP_NOMOVE | SWP_NOZORDER | SWP_FRAMECHANGED,
            );
        }
    } else {
        // An out-of-process host cannot know the view's size before the window
        // exists, so the frame starts from a guess; fit it to what the plug-in
        // just reported.
        unsafe {
            let (width, height) = plugin.editor_size();
            let mut rect = RECT {
                left: 0,
                top: 0,
                right: width,
                bottom: height,
            };
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
            AdjustWindowRectEx(&mut rect, style, 0, 0);
            SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                0,
                0,
                rect.right - rect.left,
                rect.bottom - rect.top,
                SWP_NOMOVE | SWP_NOZORDER | SWP_FRAMECHANGED,
            );
        }
    }
    editors.push(MainThreadEditor {
        plugin,
        hwnd: hwnd as usize,
    });
}

/// Pumps the message queue of one plug-in child window.
unsafe extern "system" fn pump_child_messages(child: HWND, _: LPARAM) -> i32 {
    let mut message: MSG = unsafe { std::mem::zeroed() };
    unsafe {
        while PeekMessageW(&mut message, child, 0, 0, PM_REMOVE) != 0 {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    1
}

/// Pumps the messages and idle callbacks of main-thread editors.
///
/// Call this once per UI frame. It never enters a blocking message loop.
pub fn pump_main_thread_editors() {
    let Ok(mut editors) = MAIN_EDITORS.lock() else {
        return;
    };
    editors.retain(|editor| {
        let hwnd = editor.hwnd as HWND;
        if unsafe { IsWindow(hwnd) } == 0 {
            let _ = editor.plugin.close_editor();
            return false;
        }
        // A resizable editor (Pro-Q's zoom, a "big view" toggle) asks the host
        // to grow through `IPlugFrame::resizeView`. Apply it to the window so
        // the view is not clipped by a frame that never follows.
        if let Some((width, height)) = editor.plugin.take_editor_resize_request() {
            let width = width.max(80);
            let height = height.max(60);
            let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_THICKFRAME;
            let mut rect = RECT {
                left: 0,
                top: 0,
                right: width,
                bottom: height,
            };
            let mut current = RECT::default();
            if unsafe { GetClientRect(hwnd, &mut current) } != 0 {
                let current_width = current.right - current.left;
                let current_height = current.bottom - current.top;
                if (current_width - width).abs() > 1 || (current_height - height).abs() > 1 {
                    unsafe {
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
                    // Our WM_SIZE handler forwards the new client size.
                }
            }
        }
        let mut message: MSG = unsafe { std::mem::zeroed() };
        unsafe {
            while PeekMessageW(&mut message, hwnd, 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
            // Editors often create their own child window (FabFilter's
            // FF_UIWindow, VSTGUI canvases) whose timers paint the meters and
            // analyser. Pump those queues as well.
            EnumChildWindows(hwnd, Some(pump_child_messages), 0);
            // Timers registered without a window handle belong to the thread
            // queue and are invisible to a per-window PeekMessage.
            let mut timer: MSG = std::mem::zeroed();
            while PeekMessageW(&mut timer, std::ptr::null_mut(), 0x0113, 0x0113, PM_REMOVE) != 0 {
                TranslateMessage(&timer);
                DispatchMessageW(&timer);
            }
        }
        editor.plugin.editor_idle();
        true
    });
}

/// Commands sent to the thread that loaded a plug-in and hosts its editor.
pub enum EditorCommand {
    Open {
        title: String,
        /// Title of the mixer window that should own the editor, so the mixer
        /// (which is always-on-top) cannot cover it.
        owner: Option<String>,
    },
}

/// Shared by every clone of an [`EditorHandle`]. When the last handle drops,
/// the editor window (if any) is closed from the UI thread.
#[derive(Debug, Default)]
pub(crate) struct EditorControl {
    hwnd: AtomicIsize,
}

impl Drop for EditorControl {
    fn drop(&mut self) {
        let hwnd = self.hwnd.swap(0, Ordering::SeqCst);
        if hwnd != 0 {
            unsafe {
                PostMessageW(hwnd as HWND, WM_CLOSE, 0, 0);
            }
        }
    }
}

/// Handle used by the UI to open or close a plug-in editor. The owning thread
/// is the thread that loaded the plug-in, which keeps editors with thread
/// affinity (Addictive Drums 2, most VST3 controllers) working.
#[derive(Clone, Debug)]
pub struct EditorHandle {
    sender: Sender<EditorCommand>,
    /// Keeps the shared control alive until the last UI handle drops.
    #[allow(dead_code)]
    control: Arc<EditorControl>,
}

impl EditorHandle {
    pub fn open(&self, title: String, owner: Option<String>) {
        let _ = self.sender.send(EditorCommand::Open { title, owner });
    }
}

/// Finds one of our own top-level windows by its exact title.
fn owner_window(title: Option<&str>) -> HWND {
    let Some(title) = title else {
        return std::ptr::null_mut();
    };
    let title = title
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    let hwnd = unsafe { FindWindowW(std::ptr::null(), title.as_ptr()) };
    if hwnd.is_null() {
        return hwnd;
    }
    let mut process = 0_u32;
    unsafe {
        GetWindowThreadProcessId(hwnd, &mut process);
    }
    if process == std::process::id() {
        hwnd
    } else {
        std::ptr::null_mut()
    }
}

/// Creates the two ends of an editor host. Run [`host`] on the thread that
/// loaded the plug-in; give the handle to the UI.
pub fn editor_channel() -> (EditorHandle, Receiver<EditorCommand>, Weak<EditorControl>) {
    let (sender, receiver) = std::sync::mpsc::channel();
    let control = Arc::new(EditorControl::default());
    (
        EditorHandle {
            sender,
            control: Arc::clone(&control),
        },
        receiver,
        Arc::downgrade(&control),
    )
}

struct HostState {
    plugin: Arc<dyn InsertPlugin>,
    control: Weak<EditorControl>,
}

unsafe extern "system" fn host_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_CLOSE => {
            if let Some(state) = unsafe { take_host_state(hwnd) } {
                state.plugin.close_editor();
            }
            unsafe {
                DestroyWindow(hwnd);
            }
            0
        }
        WM_DESTROY => {
            // Covers a window destroyed without WM_CLOSE. Closing the editor
            // clears the plug-in's view state so a later Open creates a fresh
            // view instead of showing an empty white frame.
            if let Some(state) = unsafe { take_host_state(hwnd) } {
                state.plugin.close_editor();
            }
            unsafe { PostQuitMessage(0) };
            0
        }
        WM_SIZE if wparam != SIZE_MINIMIZED as usize => {
            unsafe {
                let raw = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const HostState;
                let mut rect = RECT::default();
                if !raw.is_null() && GetClientRect(hwnd, &mut rect) != 0 {
                    let width = (rect.right - rect.left).max(1);
                    let height = (rect.bottom - rect.top).max(1);
                    let view = GetWindow(hwnd, GW_CHILD);
                    if !view.is_null() {
                        SetWindowPos(
                            view,
                            std::ptr::null_mut(),
                            0,
                            0,
                            width,
                            height,
                            SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
                        );
                    }
                    (*raw).plugin.set_editor_bounds(width, height);
                }
            }
            0
        }
        WM_TIMER => {
            unsafe {
                let raw = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const HostState;
                if raw.is_null() {
                    return 0;
                }
                let state = &*raw;
                if state.control.upgrade().is_some() {
                    state.plugin.editor_idle();
                } else {
                    DestroyWindow(hwnd);
                }
            }
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
}

unsafe fn take_host_state(hwnd: HWND) -> Option<Box<HostState>> {
    let raw = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut HostState;
    if raw.is_null() {
        return None;
    }
    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        Some(Box::from_raw(raw))
    }
}

/// Hosts one editor window at a time. Blocks until the handle is dropped;
/// returns then.
pub fn host(
    plugin: Arc<dyn InsertPlugin>,
    receiver: Receiver<EditorCommand>,
    control: Weak<EditorControl>,
) {
    loop {
        match receiver.recv() {
            Ok(EditorCommand::Open { title, owner }) => {
                run_host_window(&plugin, &control, title, owner)
            }
            Err(_) => return,
        }
    }
}

fn run_host_window(
    plugin: &Arc<dyn InsertPlugin>,
    control: &Weak<EditorControl>,
    title: String,
    owner_title: Option<String>,
) {
    let Some(control_arc) = control.upgrade() else {
        return;
    };
    let owner = owner_window(owner_title.as_deref());
    let class_name: Vec<u16> = "DontreeCrabVstEditorHostThread\0".encode_utf16().collect();
    let (small_icon, big_icon) = editor_icons();
    REGISTER_HOST_CLASS.call_once(|| unsafe {
        let class = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(host_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: GetModuleHandleW(std::ptr::null()),
            hIcon: big_icon as HICON,
            hCursor: std::ptr::null_mut(),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: class_name.as_ptr(),
        };
        RegisterClassW(&class);
    });

    let (width, height) = plugin.editor_size();
    let width = width.max(120);
    let height = height.max(80);
    let mut style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_VISIBLE;
    if plugin.editor_can_resize() {
        style |= WS_THICKFRAME;
    }
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: width,
        bottom: height,
    };
    unsafe {
        AdjustWindowRectEx(&mut rect, style, 0, 0);
    }
    let title_wide: Vec<u16> = format!("{title}\0").encode_utf16().collect();
    let hwnd = unsafe {
        CreateWindowExW(
            windows_sys::Win32::UI::WindowsAndMessaging::WS_EX_TOPMOST,
            class_name.as_ptr(),
            title_wide.as_ptr(),
            style,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            rect.right - rect.left,
            rect.bottom - rect.top,
            owner,
            std::ptr::null_mut(),
            GetModuleHandleW(std::ptr::null()),
            std::ptr::null_mut(),
        )
    };
    if hwnd.is_null() {
        return;
    }
    let view = unsafe {
        let mut client = RECT::default();
        GetClientRect(hwnd, &mut client);
        create_editor_view(
            hwnd,
            (client.right - client.left).max(1),
            (client.bottom - client.top).max(1),
        )
    };
    if view.is_null() {
        unsafe {
            DestroyWindow(hwnd);
        }
        return;
    }

    control_arc.hwnd.store(hwnd as isize, Ordering::SeqCst);
    let state = Box::new(HostState {
        plugin: Arc::clone(plugin),
        control: Arc::downgrade(&control_arc),
    });
    let state_ptr = Box::into_raw(state);
    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr as isize);
        SendMessageW(hwnd, WM_SETICON, ICON_SMALL as usize, small_icon as isize);
        SendMessageW(hwnd, WM_SETICON, ICON_BIG as usize, big_icon as isize);
        ShowWindow(hwnd, SW_SHOW);
        UpdateWindow(hwnd);
        SetForegroundWindow(hwnd);
        SetTimer(hwnd, HOST_IDLE_TIMER, 15, None);
    }
    let opened = plugin.open_editor(view as isize);
    if !opened {
        control_arc.hwnd.store(0, Ordering::SeqCst);
        drop(control_arc);
        unsafe {
            let raw = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut HostState;
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            if !raw.is_null() {
                drop(Box::from_raw(raw));
            }
            DestroyWindow(hwnd);
        }
        return;
    }
    HOST_EDITORS.fetch_add(1, Ordering::Relaxed);

    // Fit the frame to the view the plug-in actually attached (some editors
    // only report their real size after the first attach).
    let (live_width, live_height) = plugin.editor_size();
    let live_width = live_width.max(width);
    let live_height = live_height.max(height);
    if live_width != width || live_height != height {
        unsafe {
            let mut frame = RECT {
                left: 0,
                top: 0,
                right: live_width,
                bottom: live_height,
            };
            AdjustWindowRectEx(&mut frame, style, 0, 0);
            SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                0,
                0,
                frame.right - frame.left,
                frame.bottom - frame.top,
                SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
            SetWindowPos(
                view,
                std::ptr::null_mut(),
                0,
                0,
                live_width,
                live_height,
                SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }

    // The handle keeps the control alive; the host only watches it, so the
    // last handle can post WM_CLOSE from the UI thread.
    drop(control_arc);

    let mut message: MSG = unsafe { std::mem::zeroed() };
    loop {
        let result = unsafe { GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) };
        if result <= 0 || message.message == WM_QUIT {
            break;
        }
        unsafe {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    HOST_EDITORS.fetch_sub(1, Ordering::Relaxed);
    if let Some(control) = control.upgrade() {
        control.hwnd.store(0, Ordering::SeqCst);
    }

    if let Some(state) = unsafe { take_host_state(hwnd) } {
        state.plugin.close_editor();
    }
    if unsafe { IsWindow(hwnd) } != 0 {
        unsafe {
            DestroyWindow(hwnd);
        }
    }
}

/// Opens the plug-in editor in its own window on a dedicated thread.
pub fn open(plugin: Arc<dyn InsertPlugin>, title: String) {
    if plugin.needs_main_thread_editor() {
        open_on_main_thread(plugin, title);
        return;
    }
    std::thread::spawn(move || unsafe {
        run_editor(plugin, title);
    });
}

unsafe fn run_editor(plugin: Arc<dyn InsertPlugin>, title: String) {
    let class_name: Vec<u16> = "DontreeCrabVstEditor\0".encode_utf16().collect();
    let (small_icon, big_icon) = editor_icons();
    REGISTER_CLASS.call_once(|| unsafe {
        let class = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(window_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: GetModuleHandleW(std::ptr::null()),
            hIcon: big_icon as HICON,
            hCursor: std::ptr::null_mut(),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: class_name.as_ptr(),
        };
        RegisterClassW(&class);
    });

    let (width, height) = plugin.editor_size();
    let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_VISIBLE;
    let mut rect = windows_sys::Win32::Foundation::RECT {
        left: 0,
        top: 0,
        right: width,
        bottom: height,
    };
    unsafe {
        AdjustWindowRectEx(&mut rect, style, 0, 0);
    }
    let title_wide: Vec<u16> = format!("{title}\0").encode_utf16().collect();
    let hwnd = unsafe {
        let instance = GetModuleHandleW(std::ptr::null());
        CreateWindowExW(
            0,
            class_name.as_ptr(),
            title_wide.as_ptr(),
            style,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            rect.right - rect.left,
            rect.bottom - rect.top,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            instance,
            std::ptr::null_mut(),
        )
    };
    if hwnd.is_null() {
        return;
    }
    let view = unsafe {
        let mut client = RECT::default();
        GetClientRect(hwnd, &mut client);
        create_editor_view(
            hwnd,
            (client.right - client.left).max(1),
            (client.bottom - client.top).max(1),
        )
    };
    if view.is_null() {
        unsafe {
            DestroyWindow(hwnd);
        }
        return;
    }
    unsafe {
        let raw = Box::into_raw(Box::new(plugin.clone()));
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw as isize);
        SendMessageW(hwnd, WM_SETICON, ICON_SMALL as usize, small_icon as isize);
        SendMessageW(hwnd, WM_SETICON, ICON_BIG as usize, big_icon as isize);
        ShowWindow(hwnd, SW_SHOW);
        UpdateWindow(hwnd);
        // The effect panel is always-on-top; keep the editor above it.
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
        );
    }
    plugin.open_editor(view as isize);
    // Some editors only report their real size after the view is attached.
    // Grow the frame and the container when that happens; the plug-in may also
    // have resized the container itself.
    let mut view_client = RECT::default();
    unsafe {
        GetClientRect(view, &mut view_client);
    }
    let (live_width, live_height) = plugin.editor_size();
    let target_width = (view_client.right - view_client.left)
        .max(live_width)
        .max(1);
    let target_height = (view_client.bottom - view_client.top)
        .max(live_height)
        .max(1);
    if target_width != width || target_height != height {
        unsafe {
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
            let mut frame_rect = RECT {
                left: 0,
                top: 0,
                right: target_width,
                bottom: target_height,
            };
            AdjustWindowRectEx(&mut frame_rect, style, 0, 0);
            SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                0,
                0,
                frame_rect.right - frame_rect.left,
                frame_rect.bottom - frame_rect.top,
                SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
            SetWindowPos(
                view,
                std::ptr::null_mut(),
                0,
                0,
                target_width,
                target_height,
                SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }
    THREAD_EDITORS.fetch_add(1, Ordering::Relaxed);
    struct EditorGuard;
    impl Drop for EditorGuard {
        fn drop(&mut self) {
            THREAD_EDITORS.fetch_sub(1, Ordering::Relaxed);
        }
    }
    let _guard = EditorGuard;

    /// Timer used to tick the plug-in editor while the queue is idle.
    const IDLE_TIMER: usize = 0x0DC1;
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::SetTimer(hwnd, IDLE_TIMER, 15, None);
    }
    let mut message: MSG = unsafe { std::mem::zeroed() };
    loop {
        unsafe {
            let result = windows_sys::Win32::UI::WindowsAndMessaging::GetMessageW(
                &mut message,
                std::ptr::null_mut(),
                0,
                0,
            );
            if result <= 0 || message.message == WM_QUIT {
                return;
            }
            if message.message == 0x0113 && message.wParam == IDLE_TIMER {
                plugin.editor_idle();
                // The plug-in's own zoom/resize grip asks for a new size
                // through `audioMasterSizeWindow`; grow the frame to match so
                // the view is never clipped.
                if let Some((width, height)) = plugin.take_editor_resize_request() {
                    let width = width.clamp(120, 4096);
                    let height = height.clamp(80, 4096);
                    let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
                    let mut rect = RECT {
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
                continue;
            }
            TranslateMessage(&message);
            DispatchMessageW(&message);
            if IsWindow(hwnd) == 0 {
                return;
            }
        }
    }
}
