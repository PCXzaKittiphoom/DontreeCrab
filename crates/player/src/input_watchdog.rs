//! Windows-side recovery and diagnostics for stuck/unresponsive input.
//!
//! The app paints continuously (the top-bar clock keeps ticking even when no
//! input is arriving), so a window that has been disabled by a stray modal
//! dialog or whose pointer tracking was dropped by the windowing layer still
//! looks alive. This watchdog checks the main window once a second and repairs
//! those two failure modes without interfering with normal operation.

use eframe::egui;

#[derive(Default)]
pub struct InputWatchdog {
    next_check: f64,
    next_owner_check: f64,
    missing_pointer_checks: u32,
}

impl InputWatchdog {
    pub fn check(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        #[cfg(not(windows))]
        {
            let _ = (ctx, frame);
        }
        #[cfg(windows)]
        self.check_windows(ctx, frame);
    }

    #[cfg(windows)]
    fn check_windows(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        use windows_sys::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
        use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, IsWindowEnabled};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            EnumWindows, GetClientRect, GetCursorPos, GetForegroundWindow,
            GetWindowThreadProcessId, HWND_TOP, IsWindow, PostMessageW, SW_SHOW, SWP_NOACTIVATE,
            SWP_NOMOVE, SWP_NOSIZE, SetForegroundWindow, SetWindowPos, ShowWindow, WM_MOUSEMOVE,
            WindowFromPoint,
        };

        let now = ctx.input(|i| i.time);
        let Some(window) = frame.winit_window() else {
            return;
        };
        let Ok(handle) = window.window_handle() else {
            return;
        };
        let RawWindowHandle::Win32(win32) = handle.as_raw() else {
            return;
        };
        let hwnd = win32.hwnd.get() as HWND;
        if unsafe { IsWindow(hwnd) } == 0 {
            return;
        }

        // Keep child viewports (settings, mixer, editors, dialogs...) owned by
        // the main window, without making them globally always-on-top.
        if now >= self.next_owner_check {
            self.next_owner_check = now + 0.2;
            crate::window_policy::enforce_child_ownership(hwnd);
        }

        if now < self.next_check {
            return;
        }
        self.next_check = now + 1.0;

        let enabled = unsafe { IsWindowEnabled(hwnd) } != 0;
        let foreground = unsafe { GetForegroundWindow() };

        if !enabled {
            let mut search = DialogSearch {
                pid: std::process::id(),
                dialogs: Vec::new(),
            };
            unsafe {
                EnumWindows(
                    Some(collect_dialogs),
                    &mut search as *mut DialogSearch as LPARAM,
                );
            }
            if search.dialogs.is_empty() {
                unsafe {
                    EnableWindow(hwnd, 1);
                }
                log_event("main window was disabled with no visible dialog; re-enabled it");
            } else {
                // A modal dialog owns the disabled main window. If one of our
                // always-on-top windows is covering it, raise the dialog so the
                // operator can see and answer it instead of being stuck.
                let mut foreground_pid = 0u32;
                if !foreground.is_null() {
                    unsafe {
                        GetWindowThreadProcessId(foreground, &mut foreground_pid);
                    }
                }
                let dialog_has_focus = search.dialogs.iter().any(|&d| d == foreground);
                if foreground_pid == std::process::id() && !dialog_has_focus {
                    let dialog = search.dialogs[0];
                    unsafe {
                        ShowWindow(dialog, SW_SHOW);
                        SetWindowPos(
                            dialog,
                            HWND_TOP,
                            0,
                            0,
                            0,
                            0,
                            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                        );
                        SetForegroundWindow(dialog);
                    }
                    log_event("raised a modal dialog hidden behind the player windows");
                }
            }
            return;
        }
        self.missing_pointer_checks = 0;

        // Pointer recovery: egui-winit remembers the last cursor position and
        // can drop pointer events after a cursor leave/re-enter at the same
        // pixel (for example when an always-on-top window closes under a
        // stationary mouse). Re-syncing costs nothing and avoids a dead UI.
        let pointer_missing = ctx.input(|i| {
            i.pointer.latest_pos().is_none()
                && !i.pointer.any_down()
                && i.viewport().focused == Some(true)
        });
        if !pointer_missing || foreground != hwnd {
            self.missing_pointer_checks = 0;
            return;
        }
        let mut cursor = POINT { x: 0, y: 0 };
        let mut client = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        if unsafe { GetCursorPos(&mut cursor) } == 0
            || unsafe { GetClientRect(hwnd, &mut client) } == 0
        {
            return;
        }
        let mut origin = POINT { x: 0, y: 0 };
        if unsafe { ClientToScreen(hwnd, &mut origin) } == 0 {
            return;
        }
        let x = cursor.x - origin.x;
        let y = cursor.y - origin.y;
        let width = client.right - client.left;
        let height = client.bottom - client.top;
        let inside = x >= 0 && y >= 0 && x < width && y < height;
        let over_root = inside && unsafe { WindowFromPoint(cursor) } == hwnd;
        if !over_root {
            self.missing_pointer_checks = 0;
            return;
        }
        self.missing_pointer_checks += 1;
        if self.missing_pointer_checks < 2 {
            return;
        }
        self.missing_pointer_checks = 0;
        // Winit ignores a WM_MOUSEMOVE equal to its last remembered position,
        // so post a one-pixel nudge first and then the real position.
        let nudged = if x + 1 < width { x + 1 } else { x - 1 };
        let nudge_lparam = make_lparam(nudged, y);
        let real_lparam = make_lparam(x, y);
        unsafe {
            PostMessageW(hwnd, WM_MOUSEMOVE, 0, nudge_lparam);
            PostMessageW(hwnd, WM_MOUSEMOVE, 0, real_lparam);
        }
        log_event("pointer tracking was missing inside the focused window; re-synced it");
        ctx.request_repaint();
    }
}

#[cfg(windows)]
fn make_lparam(x: i32, y: i32) -> isize {
    (((y as u32 & 0xffff) << 16) | (x as u32 & 0xffff)) as isize
}

#[cfg(windows)]
struct DialogSearch {
    pid: u32,
    dialogs: Vec<windows_sys::Win32::Foundation::HWND>,
}

#[cfg(windows)]
unsafe extern "system" fn collect_dialogs(
    hwnd: windows_sys::Win32::Foundation::HWND,
    lparam: windows_sys::Win32::Foundation::LPARAM,
) -> i32 {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetClassNameW, GetWindowLongW, IsWindowVisible, WS_EX_TOPMOST,
    };
    let search = unsafe { &mut *(lparam as *mut DialogSearch) };
    if unsafe { IsWindowVisible(hwnd) } == 0 {
        return 1;
    }
    let mut pid = 0u32;
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(hwnd, &mut pid);
    }
    if pid != search.pid {
        return 1;
    }
    let mut class = [0u16; 32];
    let len = unsafe { GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32) };
    const DIALOG_CLASS: [u16; 6] = [0x23, 0x33, 0x32, 0x37, 0x37, 0x30];
    if len as usize == DIALOG_CLASS.len() && class[..DIALOG_CLASS.len()] == DIALOG_CLASS {
        // Prefer dialogs that are not already marked topmost; they are the
        // ones most likely to be hidden behind our always-on-top tool windows.
        let style = unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) } as u32;
        if style & WS_EX_TOPMOST == 0 {
            search.dialogs.insert(0, hwnd);
        } else {
            search.dialogs.push(hwnd);
        }
    }
    1
}

#[cfg(windows)]
fn log_event(message: &str) {
    use std::io::Write as _;
    let path = std::env::temp_dir().join("DontreeCrab-input.log");
    if let Ok(meta) = std::fs::metadata(&path)
        && meta.len() > 256 * 1024
    {
        return;
    }
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let _ = writeln!(file, "[{stamp}] {message}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn watchdog_is_idle_without_a_native_window() {
        let mut watchdog = InputWatchdog::default();
        let ctx = egui::Context::default();
        // The non-Windows path is a no-op; on Windows the kittest frame has no
        // native window, so this must also be safe and silent.
        let frame = eframe::Frame::_new_kittest();
        watchdog.check(&ctx, &frame);
    }
}
