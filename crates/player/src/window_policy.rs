//! Window ownership policy: child windows and dialogs stay in front of the
//! player's main window without being globally always-on-top over other apps.
//!
//! Native popups in a desktop app belong to the main window. An owned window
//! is always above its owner, minimizes with it, and sits in the normal
//! (non-topmost) z-order band, so switching to another program covers the
//! whole player together instead of leaving stray popups floating over it.

#[cfg(windows)]
use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, RawDisplayHandle,
    RawWindowHandle, Win32WindowHandle, WindowsDisplayHandle,
};
#[cfg(windows)]
use windows_sys::Win32::Foundation::{HWND, LPARAM};

/// Create a file dialog owned by the player's main window when it can be
/// found, so the picker stays above the player but does not float over other
/// applications.
pub fn file_dialog() -> rfd::FileDialog {
    #[cfg(windows)]
    {
        let main = main_window_hwnd();
        if !main.is_null() {
            let parent = MainWindowParent { hwnd: main };
            return rfd::FileDialog::new().set_parent(&parent);
        }
    }
    rfd::FileDialog::new()
}

#[cfg(windows)]
struct MainWindowParent {
    hwnd: *mut core::ffi::c_void,
}

#[cfg(windows)]
impl HasWindowHandle for MainWindowParent {
    fn window_handle(&self) -> Result<raw_window_handle::WindowHandle<'_>, HandleError> {
        let raw = RawWindowHandle::Win32(Win32WindowHandle::new(
            std::num::NonZeroIsize::new(self.hwnd as isize).ok_or(HandleError::Unavailable)?,
        ));
        // SAFETY: the handle borrows nothing and the main window outlives the
        // dialog call.
        Ok(unsafe { raw_window_handle::WindowHandle::borrow_raw(raw) })
    }
}

#[cfg(windows)]
impl HasDisplayHandle for MainWindowParent {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Ok(unsafe {
            DisplayHandle::borrow_raw(RawDisplayHandle::Windows(WindowsDisplayHandle::new()))
        })
    }
}

/// The player's root window, found by its title among this process's top-level
/// windows.
#[cfg(windows)]
pub fn main_window_hwnd() -> HWND {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GW_OWNER, GetWindow, GetWindowTextLengthW, GetWindowTextW,
        GetWindowThreadProcessId,
    };

    struct Search {
        pid: u32,
        found: HWND,
    }

    unsafe extern "system" fn find(hwnd: HWND, lparam: LPARAM) -> i32 {
        let search = unsafe { &mut *(lparam as *mut Search) };
        if search.found.is_null() {
            let mut pid = 0u32;
            unsafe {
                GetWindowThreadProcessId(hwnd, &mut pid);
            }
            if pid == search.pid && unsafe { GetWindow(hwnd, GW_OWNER) }.is_null() {
                let len = unsafe { GetWindowTextLengthW(hwnd) };
                if len > 0 {
                    let mut title = vec![0u16; len as usize + 1];
                    let copied =
                        unsafe { GetWindowTextW(hwnd, title.as_mut_ptr(), title.len() as i32) };
                    if copied > 0 {
                        let title = String::from_utf16_lossy(&title[..copied as usize]);
                        if title == "DontreeCrab" {
                            search.found = hwnd;
                        }
                    }
                }
            }
        }
        1
    }

    let mut search = Search {
        pid: std::process::id(),
        found: std::ptr::null_mut(),
    };
    unsafe {
        EnumWindows(Some(find), &mut search as *mut Search as LPARAM);
    }
    search.found
}

/// Make every visible titled top-level window of this process (except the main
/// window) owned by the main window when it has no owner yet. This covers
/// eframe's child viewports, which winit creates without an owner, plus any
/// plugin or dialog windows that were not given one directly.
#[cfg(windows)]
pub fn enforce_child_ownership(main_hwnd: HWND) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GW_OWNER, GWL_EXSTYLE, GWL_STYLE, GWLP_HWNDPARENT, GetWindow, GetWindowLongW,
        GetWindowTextLengthW, GetWindowThreadProcessId, IsWindowVisible, SetWindowLongPtrW,
        WS_DISABLED, WS_EX_TOPMOST,
    };

    if main_hwnd.is_null() {
        return;
    }
    struct Search {
        pid: u32,
        main: HWND,
    }
    unsafe extern "system" fn assign(hwnd: HWND, lparam: LPARAM) -> i32 {
        let search = unsafe { &mut *(lparam as *mut Search) };
        if hwnd == search.main || unsafe { IsWindowVisible(hwnd) } == 0 {
            return 1;
        }
        let mut pid = 0u32;
        unsafe {
            GetWindowThreadProcessId(hwnd, &mut pid);
        }
        if pid != search.pid {
            return 1;
        }
        // Skip the hidden winit message-only event target and other untitled
        // helper windows.
        if unsafe { GetWindowTextLengthW(hwnd) } <= 0 {
            return 1;
        }
        let style = unsafe { GetWindowLongW(hwnd, GWL_STYLE) } as u32;
        let ex_style = unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) } as u32;
        if style & WS_DISABLED != 0 {
            return 1;
        }
        if unsafe { GetWindow(hwnd, GW_OWNER) }.is_null() {
            // A previous build may have made one of these windows topmost;
            // clear that so switching apps can cover the player and its popups
            // together.
            if ex_style & WS_EX_TOPMOST != 0 {
                unsafe {
                    windows_sys::Win32::UI::WindowsAndMessaging::SetWindowPos(
                        hwnd,
                        windows_sys::Win32::UI::WindowsAndMessaging::HWND_NOTOPMOST,
                        0,
                        0,
                        0,
                        0,
                        windows_sys::Win32::UI::WindowsAndMessaging::SWP_NOMOVE
                            | windows_sys::Win32::UI::WindowsAndMessaging::SWP_NOSIZE
                            | windows_sys::Win32::UI::WindowsAndMessaging::SWP_NOACTIVATE,
                    );
                }
            }
            unsafe {
                SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, search.main as isize);
            }
        }
        1
    }
    let mut search = Search {
        pid: std::process::id(),
        main: main_hwnd,
    };
    unsafe {
        EnumWindows(Some(assign), &mut search as *mut Search as LPARAM);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn file_dialog_can_be_created_without_a_main_window() {
        let _dialog = super::file_dialog();
    }
}
