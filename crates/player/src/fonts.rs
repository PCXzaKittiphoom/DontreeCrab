//! Bundled font packs for lyric scripts other than Thai and Latin.
//!
//! Sarabun already covers Thai, Latin and Vietnamese. Japanese, Chinese,
//! Korean and Lao come from the open (SIL OFL) Noto fonts shipped in
//! `assets/fonts/packs` next to the executable. Egui walks the font family in
//! order and uses the first face that has the glyph, so adding the packs as a
//! fallback chain is enough: no per-song font switching is needed.

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

/// One font installed in the operating system.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstalledFont {
    /// Friendly name shown in the font picker.
    pub name: String,
    /// Path to the font file (`.ttf`, `.otf` or `.ttc`).
    pub path: PathBuf,
}

/// Fonts installed in the operating system, sorted by name.
///
/// The list is built once per run from the Windows font registry (machine and
/// per-user) plus the font folders, so unregistered files copied into
/// `C:\Windows\Fonts` are offered too.
pub fn installed_fonts() -> &'static [InstalledFont] {
    static FONTS: OnceLock<Vec<InstalledFont>> = OnceLock::new();
    FONTS.get_or_init(enumerate_installed_fonts)
}

/// Friendly name of an installed font file, or its file stem when unknown.
pub fn installed_font_name(path: &Path) -> String {
    installed_fonts()
        .iter()
        .find(|font| paths_equal(&font.path, path))
        .map(|font| font.name.clone())
        .unwrap_or_else(|| {
            path.file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string())
        })
}

fn paths_equal(left: &Path, right: &Path) -> bool {
    #[cfg(windows)]
    {
        left.to_string_lossy()
            .eq_ignore_ascii_case(&right.to_string_lossy())
    }
    #[cfg(not(windows))]
    {
        left == right
    }
}

fn supported_font_path(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "ttf" | "otf" | "ttc" | "otc"
            )
        })
}

/// Strip the registry face-type suffix such as `(TrueType)` or `(All res)`.
fn clean_installed_font_name(raw: &str) -> String {
    let name = raw.trim();
    if !name.ends_with(')') {
        return name.to_owned();
    }
    let Some(open) = name.rfind(" (") else {
        return name.to_owned();
    };
    let suffix = name[open + 2..name.len() - 1].trim().to_ascii_lowercase();
    let registry_tag = matches!(
        suffix.as_str(),
        "truetype" | "opentype" | "all res" | "vga res" | "type 1" | "visual fonts" | "bitmap"
    ) || suffix.starts_with("truetype")
        || suffix.starts_with("opentype");
    if registry_tag {
        name[..open].trim_end().to_owned()
    } else {
        name.to_owned()
    }
}

#[cfg(windows)]
fn enumerate_installed_fonts() -> Vec<InstalledFont> {
    use std::collections::HashSet;
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ};

    let system_dir = std::env::var_os("WINDIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
        .join("Fonts");
    let user_dir = std::env::var_os("LOCALAPPDATA").map(|dir| {
        PathBuf::from(dir)
            .join("Microsoft")
            .join("Windows")
            .join("Fonts")
    });
    let mut fonts: Vec<InstalledFont> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    let mut push = |name: String, path: PathBuf| {
        if name.is_empty() || !supported_font_path(&path) || !path.is_file() {
            return;
        }
        let key = path.to_string_lossy().to_lowercase();
        if !seen.insert(key) {
            return;
        }
        fonts.push(InstalledFont { name, path });
    };

    let registry_path = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Fonts";
    for (root, base) in [
        (HKEY_LOCAL_MACHINE, Some(&system_dir)),
        (HKEY_CURRENT_USER, user_dir.as_ref()),
    ] {
        let Ok(key) = RegKey::predef(root).open_subkey_with_flags(registry_path, KEY_READ) else {
            continue;
        };
        for entry in key.enum_values().flatten() {
            let (value_name, value) = entry;
            let file = value.to_string();
            let file = file.trim().trim_matches('"');
            if file.is_empty() {
                continue;
            }
            let candidate = PathBuf::from(file);
            let path = if candidate.is_absolute() {
                candidate
            } else if let Some(base) = base {
                base.join(candidate)
            } else {
                continue;
            };
            push(clean_installed_font_name(&value_name), path);
        }
    }

    for dir in std::iter::once(system_dir).chain(user_dir) {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = path
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_default();
            push(name, path);
        }
    }

    fonts.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.path.cmp(&b.path))
    });
    fonts
}

#[cfg(not(windows))]
fn enumerate_installed_fonts() -> Vec<InstalledFont> {
    Vec::new()
}

/// One face in the fallback chain.
pub struct FontPack {
    /// Name used inside [`egui::FontDefinitions`].
    pub id: &'static str,
    /// File name inside `assets/fonts/packs`.
    pub file: &'static str,
    /// Human-readable name, used by tests and diagnostics.
    #[allow(dead_code)]
    pub label: &'static str,
    /// Language this pack is primarily for.
    #[allow(dead_code)]
    pub language: &'static str,
}

/// Fallback order for the CJK and Lao packs.
///
/// Japanese comes first because it also carries kana; Chinese simplified
/// characters that only exist in GB fonts still resolve to the SC pack.
pub const PACKS: &[FontPack] = &[
    FontPack {
        id: "pack-ja",
        file: "NotoSansJP-Regular.otf",
        label: "Noto Sans JP",
        language: "ja",
    },
    FontPack {
        id: "pack-ko",
        file: "NotoSansKR-Regular.otf",
        label: "Noto Sans KR",
        language: "ko",
    },
    FontPack {
        id: "pack-zh",
        file: "NotoSansSC-Regular.otf",
        label: "Noto Sans SC",
        language: "zh",
    },
    FontPack {
        id: "pack-lo",
        file: "NotoSansLao.ttf",
        label: "Noto Sans Lao",
        language: "lo",
    },
];

/// Directories searched for the packs, in order.
///
/// The release zip ships `assets/fonts/packs` beside the executable; a
/// development checkout falls back to the workspace assets.
fn pack_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        dirs.push(dir.join("assets").join("fonts").join("packs"));
    }
    let source = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("assets")
        .join("fonts")
        .join("packs");
    if !dirs.contains(&source) {
        dirs.push(source);
    }
    dirs
}

/// Pack bytes, loaded once and shared with every egui viewport.
///
/// Missing files are skipped, so a build without the packs still runs (the
/// lyrics simply fall back to the Thai face).
pub fn loaded_packs() -> &'static [(&'static str, Arc<Vec<u8>>)] {
    static CACHE: OnceLock<Vec<(&'static str, Arc<Vec<u8>>)>> = OnceLock::new();
    CACHE.get_or_init(|| {
        let dirs = pack_dirs();
        let mut loaded = Vec::new();
        for pack in PACKS {
            for dir in &dirs {
                let path = dir.join(pack.file);
                if let Ok(bytes) = std::fs::read(&path) {
                    loaded.push((pack.id, Arc::new(bytes)));
                    break;
                }
            }
        }
        loaded
    })
}

/// Pack labels that were found on disk (empty when the assets are missing).
#[allow(dead_code)]
pub fn available_packs() -> Vec<&'static str> {
    let dirs = pack_dirs();
    PACKS
        .iter()
        .filter(|pack| dirs.iter().any(|dir| dir.join(pack.file).is_file()))
        .map(|pack| pack.label)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_source_tree_ships_every_pack() {
        let labels = available_packs();
        for pack in PACKS {
            assert!(
                labels.contains(&pack.label),
                "missing font pack: {} ({})",
                pack.label,
                pack.file
            );
        }
    }

    #[test]
    fn packs_load_into_memory() {
        let loaded = loaded_packs();
        assert_eq!(loaded.len(), PACKS.len());
        for (id, bytes) in loaded {
            assert!(!bytes.is_empty(), "{id} is empty");
        }
    }

    #[test]
    fn registry_font_names_lose_their_face_suffix() {
        assert_eq!(clean_installed_font_name("Arial (TrueType)"), "Arial");
        assert_eq!(
            clean_installed_font_name("Leelawadee UI (OpenType)"),
            "Leelawadee UI"
        );
        assert_eq!(
            clean_installed_font_name("Microsoft Sans Serif (All res)"),
            "Microsoft Sans Serif"
        );
        assert_eq!(
            clean_installed_font_name("Some Font (Custom)"),
            "Some Font (Custom)"
        );
        assert_eq!(
            clean_installed_font_name("  Angsana New (TrueType)  "),
            "Angsana New"
        );
    }

    #[test]
    fn installed_fonts_are_sorted_and_use_supported_files() {
        let fonts = installed_fonts();
        #[cfg(windows)]
        assert!(
            !fonts.is_empty(),
            "Windows always ships at least a few fonts in C:\\Windows\\Fonts"
        );
        for pair in fonts.windows(2) {
            let left = pair[0].name.to_lowercase();
            let right = pair[1].name.to_lowercase();
            assert!(left <= right, "{} before {}", pair[0].name, pair[1].name);
        }
        for font in fonts {
            assert!(supported_font_path(&font.path), "{}", font.path.display());
            assert!(!font.name.is_empty());
        }
    }
}
