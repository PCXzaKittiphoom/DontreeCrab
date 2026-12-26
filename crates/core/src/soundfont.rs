use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result, anyhow, bail};
use rustysynth::SoundFont;

/// Find a SoundFont to use.
///
/// Order of preference:
/// 1. the explicit path,
/// 2. `$KARAOKE_SF2`,
/// 3. the first `.sf2`/`.sf3` in `soundfonts` next to the executable, then in
///    `./soundfonts`, then in the working directory.
pub fn resolve(explicit: Option<&Path>) -> Result<PathBuf> {
    if let Some(path) = explicit {
        if path.exists() {
            return Ok(path.to_path_buf());
        }
        bail!("soundfont not found: {}", path.display());
    }

    if let Ok(value) = std::env::var("KARAOKE_SF2") {
        let path = PathBuf::from(value);
        if path.exists() {
            return Ok(path);
        }
    }

    // The release ships `soundfonts/` next to `DontreeCrab.exe`; a shortcut
    // may point the working directory elsewhere, so check the program folder
    // first.
    let mut dirs: Vec<(PathBuf, bool)> = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(parent) = exe.parent()
    {
        dirs.push((parent.join("soundfonts"), false));
    }
    // A debug build lives in `target/debug`, away from the workspace's
    // `soundfonts/` folder. Check the source tree too so double-clicking the
    // debug executable does not report a missing SoundFont.
    #[cfg(debug_assertions)]
    if let Some(root) = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
    {
        dirs.push((root.join("soundfonts"), true));
    }
    dirs.push((PathBuf::from("soundfonts"), false));
    dirs.push((PathBuf::from("."), false));

    for (dir, prefer_microgm) in dirs {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut found: Vec<PathBuf> = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            let is_soundfont = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("sf2") || e.eq_ignore_ascii_case("sf3"))
                .unwrap_or(false);
            if is_soundfont {
                found.push(path);
            }
        }
        found.sort_by_key(|path| {
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            (!prefer_microgm || name != "microgm.sf2", name)
        });
        if let Some(path) = found.into_iter().next() {
            return Ok(path);
        }
    }

    Err(anyhow!(
        "no .sf2/.sf3 soundfont found; pass --sf2 or put one in ./soundfonts"
    ))
}

/// A tiny built-in SoundFont with one silent instrument.
///
/// MP3 playback runs through the mixer and therefore through a
/// [`rustysynth::Synthesizer`], but it does not need an actual instrument
/// bank. This keeps MP3 working when the user has not configured a SF2.
pub fn silent() -> Result<Arc<SoundFont>> {
    const SILENT_SF2: &[u8] = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/soundfonts/silent.sf2"
    ));
    let mut reader = std::io::Cursor::new(SILENT_SF2);
    let sound_font = SoundFont::new(&mut reader)
        .map_err(|error| anyhow!("reading the built-in silent SoundFont: {error}"))?;
    Ok(Arc::new(sound_font))
}

pub fn load(path: &Path) -> Result<Arc<SoundFont>> {
    let file = std::fs::File::open(path)
        .with_context(|| format!("opening soundfont {}", path.display()))?;
    let mut reader = std::io::BufReader::new(file);
    let sound_font = SoundFont::new(&mut reader)
        .map_err(|e| anyhow!("reading soundfont {}: {e}", path.display()))?;
    Ok(Arc::new(sound_font))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_resolve_falls_back_to_the_workspace_soundfonts_folder() {
        assert!(!std::path::Path::new("soundfonts").exists());
        let path = resolve(None).expect("workspace soundfonts should be found in debug builds");
        assert!(path.is_file());
        if cfg!(debug_assertions) {
            assert!(
                path.to_string_lossy()
                    .replace('\\', "/")
                    .contains("/soundfonts/")
            );
        }
    }
}
