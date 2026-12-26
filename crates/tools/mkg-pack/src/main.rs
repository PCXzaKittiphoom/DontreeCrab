//! MKG (Midi Karaoke OGG) command-line packer.

// Release builds are GUI programs when launched without arguments: double-
// clicking must not flash a console window. CLI runs re-attach to the parent
// console below so `mkg-pack pack/validate/inspect` still prints.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use karaoke_player::mkg;
use mkg_pack::{DRUM_CHANNEL, run_gui, validate};

#[derive(Parser)]
#[command(
    name = "mkg-pack",
    version,
    about = "Pack and validate MKG (Midi Karaoke OGG) files"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Pack a MIDI/MKC/CBK source and an Ogg Vorbis file into `.mkg`.
    Pack {
        /// MIDI, MKC or CBK source.
        source: PathBuf,
        /// Full-mix Ogg Vorbis audio (44100 Hz, stereo, about 64 kbps, no drums).
        #[arg(long)]
        audio: PathBuf,
        /// Output `.mkg` path.
        #[arg(long)]
        out: PathBuf,
        /// Comma-separated 1-based channels replaced by the audio.
        /// Omit for every channel except the drum channel.
        #[arg(long)]
        replaced: Option<String>,
        /// Replace an existing output file.
        #[arg(long)]
        overwrite: bool,
    },
    /// Check the container, manifest and audio.
    Validate { file: PathBuf },
    /// Print the manifest and the archive entries.
    Inspect { file: PathBuf },
    /// Open the graphical packer (developer convenience).
    Gui {
        /// Optional source file to preselect.
        source: Option<PathBuf>,
    },
}

/// Attach to the console of the shell that started us so CLI commands still
/// print, while a plain double-click (no arguments, opens the GUI) shows no
/// console at all.
#[cfg(all(windows, not(debug_assertions)))]
fn prepare_console() {
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_GENERIC_WRITE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows_sys::Win32::System::Console::{
        ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE,
        SetStdHandle,
    };

    if std::env::args_os().len() <= 1 {
        return;
    }
    unsafe {
        let existing = GetStdHandle(STD_OUTPUT_HANDLE);
        if !existing.is_null() && existing != INVALID_HANDLE_VALUE {
            return;
        }
        if AttachConsole(ATTACH_PARENT_PROCESS) == 0 {
            return;
        }
        let name: Vec<u16> = "CONOUT$".encode_utf16().chain(std::iter::once(0)).collect();
        let handle = CreateFileW(
            name.as_ptr(),
            FILE_GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            std::ptr::null(),
            OPEN_EXISTING,
            0,
            std::ptr::null_mut(),
        );
        if handle != INVALID_HANDLE_VALUE {
            SetStdHandle(STD_OUTPUT_HANDLE, handle);
            SetStdHandle(STD_ERROR_HANDLE, handle);
        }
    }
}

/// Debug builds keep the console subsystem, so there is nothing to do.
#[cfg(not(all(windows, not(debug_assertions))))]
fn prepare_console() {}

fn main() -> Result<()> {
    prepare_console();
    let cli = Cli::parse();
    match cli.command {
        None | Some(Command::Gui { source: None }) => run_gui(None),
        Some(Command::Gui {
            source: Some(source),
        }) => run_gui(Some(source)),
        Some(Command::Pack {
            source,
            audio,
            out,
            replaced,
            overwrite,
        }) => pack(&source, &audio, &out, replaced.as_deref(), overwrite),
        Some(Command::Validate { file }) => {
            println!("{}", validate(&file)?);
            Ok(())
        }
        Some(Command::Inspect { file }) => inspect(&file),
    }
}

fn parse_channels(list: Option<&str>) -> Result<Option<Vec<u8>>> {
    let Some(list) = list else {
        return Ok(None);
    };
    let mut channels = Vec::new();
    for part in list.split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let channel: u8 = part
            .parse()
            .with_context(|| format!("invalid channel number {part:?}"))?;
        if !(1..=16).contains(&channel) {
            bail!("channel {channel} is outside 1..=16");
        }
        if channel == DRUM_CHANNEL {
            bail!("channel 10 is the drum channel and cannot be replaced");
        }
        if !channels.contains(&channel) {
            channels.push(channel);
        }
    }
    Ok(Some(channels))
}

fn pack(
    source: &Path,
    audio: &Path,
    out: &Path,
    replaced: Option<&str>,
    overwrite: bool,
) -> Result<()> {
    let replaced = parse_channels(replaced)?;
    let result = mkg::pack_song(
        source,
        audio,
        out,
        replaced.as_deref(),
        overwrite,
        &karaoke_player::LoadOptions::default(),
    )?;
    println!(
        "wrote {} ({} bytes, {} lyric lines, {} replaced channels)",
        result.output.display(),
        result.bytes,
        result.lyric_lines,
        result.manifest.audio.replaced_channels.len()
    );
    Ok(())
}

fn inspect(file: &Path) -> Result<()> {
    let package = mkg::read_package(file)?;
    let manifest = package.manifest()?;
    println!("{}", serde_json::to_string_pretty(&manifest)?);
    println!("\nentries:");
    for (name, bytes) in &package.entries {
        println!("  {name:20} {:10} bytes", bytes.len());
    }
    Ok(())
}
