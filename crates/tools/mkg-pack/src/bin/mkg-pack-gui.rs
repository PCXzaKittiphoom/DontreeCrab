//! Standalone MKG converter window. No console is attached in release builds.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

fn main() -> anyhow::Result<()> {
    let source = std::env::args().nth(1).map(std::path::PathBuf::from);
    mkg_pack::run_gui(source)
}
