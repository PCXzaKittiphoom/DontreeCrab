//! Standalone MKC / CBK converter window.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

fn main() -> eframe::Result<()> {
    mkc_gui::run_gui()
}
