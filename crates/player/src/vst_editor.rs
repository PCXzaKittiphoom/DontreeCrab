//! Hosts a VST2 plug-in editor inside a small Win32 window.

#![cfg(windows)]

use std::sync::Arc;
use std::sync::Once;
use std::time::Duration;

use rustysynth::InsertPlugin;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::UpdateWindow;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, CW_USEDEFAULT, CreateWindowExW, DefWindowProcW, DestroyWindow,
    DispatchMessageW, GWLP_USERDATA, GetWindowLongPtrW, IsWindow, MSG, PM_REMOVE, PeekMessageW,
    PostQuitMessage, RegisterClassW, SW_SHOW, SetWindowLongPtrW, ShowWindow, TranslateMessage,
    WM_CLOSE, WM_DESTROY, WM_QUIT, WNDCLASSW, WS_CAPTION, WS_MINIMIZEBOX, WS_OVERLAPPED,
    WS_SYSMENU, WS_VISIBLE,
};

static REGISTER_CLASS: Once = Once::new();

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_CLOSE => {
            unsafe {
                let raw = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Arc<dyn InsertPlugin>;
                if !raw.is_null() {
                    let plugin = Box::from_raw(raw);
                    plugin.close_editor();
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                }
                DestroyWindow(hwnd);
            }
            0
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
}

/// Opens the plug-in editor in its own window on a dedicated thread.
pub fn open(plugin: Arc<dyn InsertPlugin>, title: String) {
    std::thread::spawn(move || unsafe {
        run_editor(plugin, title);
    });
}

unsafe fn run_editor(plugin: Arc<dyn InsertPlugin>, title: String) {
    let class_name: Vec<u16> = "DontreeCrabVstEditor\0".encode_utf16().collect();
    REGISTER_CLASS.call_once(|| unsafe {
        let class = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(window_proc),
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
    unsafe {
        let raw = Box::into_raw(Box::new(plugin.clone()));
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw as isize);
        ShowWindow(hwnd, SW_SHOW);
        UpdateWindow(hwnd);
    }
    plugin.open_editor(hwnd as isize);

    let mut message: MSG = unsafe { std::mem::zeroed() };
    loop {
        unsafe {
            while PeekMessageW(&mut message, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                if message.message == WM_QUIT {
                    return;
                }
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
            if IsWindow(hwnd) == 0 {
                return;
            }
        }
        plugin.editor_idle();
        std::thread::sleep(Duration::from_millis(15));
    }
}
