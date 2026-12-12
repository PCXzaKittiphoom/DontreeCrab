//! Small native-platform helpers that are not part of the song model.

/// Keep every native picker opened by `show` above other windows.
///
/// Windows' common file dialog does not have an "always on top" option.
/// While `show` runs, a small watcher thread finds dialog windows that belong
/// to this process (class `#32770`) and marks them `HWND_TOPMOST`. This
/// covers the open, save and folder pickers from `rfd`, including dialogs
/// that appear after a navigation prompt. Other platforms simply run `show`.
pub fn dialog_on_top<T>(show: impl FnOnce() -> T) -> T {
    #[cfg(windows)]
    {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::time::Duration;

        use windows_sys::Win32::Foundation::{HWND, LPARAM};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            EnumWindows, GWL_EXSTYLE, GetClassNameW, GetWindowLongW, GetWindowThreadProcessId,
            HWND_TOPMOST, IsWindowVisible, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos,
            WS_EX_TOPMOST,
        };

        struct Search {
            pid: u32,
        }

        unsafe extern "system" fn mark_dialog(hwnd: HWND, lparam: LPARAM) -> i32 {
            let search = unsafe { &*(lparam as *const Search) };
            if unsafe { IsWindowVisible(hwnd) } == 0 {
                return 1;
            }
            let mut pid = 0u32;
            unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
            if pid != search.pid {
                return 1;
            }
            // The common dialog class is "#32770".
            const DIALOG_CLASS: [u16; 6] = [0x23, 0x33, 0x32, 0x37, 0x37, 0x30];
            let mut class = [0u16; 32];
            let len = unsafe { GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32) };
            if len as usize != DIALOG_CLASS.len() || class[..DIALOG_CLASS.len()] != DIALOG_CLASS {
                return 1;
            }
            let style = unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) } as u32;
            if style & WS_EX_TOPMOST == 0 {
                unsafe {
                    SetWindowPos(
                        hwnd,
                        HWND_TOPMOST,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                }
            }
            1
        }

        struct Stop(Arc<AtomicBool>);
        impl Drop for Stop {
            fn drop(&mut self) {
                self.0.store(false, Ordering::Relaxed);
            }
        }

        let running = Arc::new(AtomicBool::new(true));
        let stop = Stop(Arc::clone(&running));
        let pid = std::process::id();
        let watcher = std::thread::Builder::new()
            .name("dialog-topmost".to_owned())
            .spawn(move || {
                while running.load(Ordering::Relaxed) {
                    let mut search = Search { pid };
                    unsafe {
                        EnumWindows(Some(mark_dialog), &mut search as *mut Search as LPARAM);
                    }
                    std::thread::sleep(Duration::from_millis(16));
                }
            })
            .ok();
        let result = show();
        drop(stop);
        if let Some(watcher) = watcher {
            let _ = watcher.join();
        }
        result
    }
    #[cfg(not(windows))]
    {
        show()
    }
}
