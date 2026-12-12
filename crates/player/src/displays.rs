//! Monitor enumeration for the dual-screen display.
//!
//! egui viewports are positioned in points, while Win32 reports monitor
//! rectangles in physical pixels. `monitors` converts once so the caller can
//! place the secondary window exactly over a monitor.

#![cfg(windows)]

use eframe::egui::{Pos2, Rect};
use windows_sys::Win32::Foundation::{LPARAM, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW,
};

/// One connected monitor in egui points.
#[derive(Clone, Debug)]
pub struct MonitorInfo {
    /// Win32 device name, stable across restarts while the monitor is connected.
    pub id: String,
    /// Full monitor rectangle (includes the taskbar area).
    pub rect: Rect,
    /// Work area (excludes the taskbar).
    pub work: Rect,
    pub primary: bool,
}

impl MonitorInfo {
    pub fn contains(&self, point: Pos2) -> bool {
        self.rect.contains(point)
    }
}

unsafe extern "system" fn collect(
    monitor: HMONITOR,
    _hdc: HDC,
    _rect: *mut RECT,
    data: LPARAM,
) -> i32 {
    let list = unsafe { &mut *(data as *mut Vec<MonitorInfo>) };
    let mut info: MONITORINFOEXW = unsafe { std::mem::zeroed() };
    info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
    if unsafe { GetMonitorInfoW(monitor, &mut info.monitorInfo) } == 0 {
        return 1;
    }
    let scale = SCALE.with(|value| *value.borrow()).max(0.1);
    let convert = |rect: RECT| {
        Rect::from_min_max(
            Pos2::new(rect.left as f32 / scale, rect.top as f32 / scale),
            Pos2::new(rect.right as f32 / scale, rect.bottom as f32 / scale),
        )
    };
    let len = info
        .szDevice
        .iter()
        .position(|value| *value == 0)
        .unwrap_or(info.szDevice.len());
    let id = String::from_utf16_lossy(&info.szDevice[..len]);
    list.push(MonitorInfo {
        id,
        rect: convert(info.monitorInfo.rcMonitor),
        work: convert(info.monitorInfo.rcWork),
        // MONITORINFOF_PRIMARY is 1; the windows-sys binding does not export
        // the constant in every feature set.
        primary: info.monitorInfo.dwFlags & 1 != 0,
    });
    1
}

thread_local! {
    static SCALE: std::cell::RefCell<f32> = const { std::cell::RefCell::new(1.0) };
}

/// All monitors, sorted left-to-right then top-to-bottom. `pixels_per_point`
/// is the egui scale (DPI × UI zoom) used to convert physical rects to points.
pub fn monitors(pixels_per_point: f32) -> Vec<MonitorInfo> {
    SCALE.with(|value| *value.borrow_mut() = pixels_per_point);
    let mut list: Vec<MonitorInfo> = Vec::new();
    unsafe {
        EnumDisplayMonitors(
            std::ptr::null_mut(),
            std::ptr::null(),
            Some(collect),
            &mut list as *mut _ as LPARAM,
        );
    }
    list.sort_by(|a, b| {
        a.rect
            .min
            .x
            .partial_cmp(&b.rect.min.x)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(
                a.rect
                    .min
                    .y
                    .partial_cmp(&b.rect.min.y)
                    .unwrap_or(std::cmp::Ordering::Equal),
            )
    });
    list
}

/// Monitor under a point in egui points.
pub fn monitor_at(monitors: &[MonitorInfo], point: Pos2) -> Option<&MonitorInfo> {
    monitors
        .iter()
        .find(|monitor| monitor.contains(point))
        .or_else(|| monitors.first())
}

/// Choose the non-control monitor for the display window. Prefers a saved
/// device name when it is still connected, then the first monitor that is not
/// the control monitor.
pub fn display_monitor<'a>(
    monitors: &'a [MonitorInfo],
    control: Option<&MonitorInfo>,
    saved: Option<&str>,
) -> Option<&'a MonitorInfo> {
    if let Some(id) = saved
        && let Some(found) = monitors.iter().find(|monitor| monitor.id == id)
        && control.is_none_or(|control| control.id != found.id)
    {
        return Some(found);
    }
    monitors
        .iter()
        .find(|monitor| !monitor.primary && control.is_none_or(|control| control.id != monitor.id))
        .or_else(|| {
            monitors
                .iter()
                .find(|monitor| control.is_none_or(|control| control.id != monitor.id))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_the_connected_monitors() {
        let monitors = monitors(1.0);
        assert!(!monitors.is_empty());
        assert!(monitors.iter().all(|monitor| monitor.rect.width() > 0.0));
        assert!(monitors.iter().any(|monitor| monitor.primary));
    }

    fn fake(id: &str, x: f32, primary: bool) -> MonitorInfo {
        MonitorInfo {
            id: id.to_owned(),
            rect: Rect::from_min_size(Pos2::new(x, 0.0), eframe::egui::vec2(1280.0, 720.0)),
            work: Rect::from_min_size(Pos2::new(x, 0.0), eframe::egui::vec2(1280.0, 680.0)),
            primary,
        }
    }

    #[test]
    fn display_monitor_prefers_a_saved_secondary() {
        let primary = fake("primary", 0.0, true);
        let second = fake("second", 1280.0, false);
        let monitors = vec![primary.clone(), second.clone()];
        let found = display_monitor(&monitors, Some(&primary), Some("second")).unwrap();
        assert_eq!(found.id, "second");
        let fallback = display_monitor(&monitors, Some(&primary), None).unwrap();
        assert_eq!(fallback.id, "second");
        // A stale saved id that names the control monitor must not be reused.
        let swapped = display_monitor(&monitors, Some(&second), Some("second")).unwrap();
        assert_eq!(swapped.id, "primary");
    }
}
