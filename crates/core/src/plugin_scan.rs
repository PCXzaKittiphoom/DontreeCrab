//! Plug-in discovery for the insert browser.
//!
//! Scanning never instantiates a plug-in: VST3 bundles are read through their
//! `moduleinfo.json`, and VST2 DLLs only have their PE header inspected. A
//! broken plug-in therefore cannot take the player down while the list is
//! built, and a large folder scans in a fraction of a second.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Plug-in format of one entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PluginFormat {
    Vst3,
    Vst2,
}

impl PluginFormat {
    pub fn label(self) -> &'static str {
        match self {
            Self::Vst3 => "VST3",
            Self::Vst2 => "VST2",
        }
    }
}

/// One discoverable plug-in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginEntry {
    /// Bundle directory (VST3) or DLL path (VST2).
    pub path: PathBuf,
    pub name: String,
    pub vendor: String,
    pub format: PluginFormat,
    /// 32 or 64.
    pub bits: u8,
    /// The module exports at least one effect class (VST2: unknown, true).
    #[serde(default)]
    pub has_effect: bool,
    /// The module exports at least one Instrument/Synth class (VST2: unknown,
    /// true because the browser has to list it and reject it after loading).
    #[serde(default)]
    pub has_instrument: bool,
    /// True when the scan actually read VST3 class metadata. VST2 entries have
    /// no way to report instrument/effect flags without loading the DLL.
    #[serde(default)]
    pub metadata: bool,
}

/// Scanned plug-ins and the folders they came from, cached in the config
/// directory as `plugins.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginIndex {
    #[serde(default)]
    pub folders: Vec<PathBuf>,
    #[serde(default)]
    pub entries: Vec<PluginEntry>,
    /// Unix seconds of the last completed scan, 0 when never scanned.
    #[serde(default)]
    pub scanned_at: u64,
    /// True when the cache was built with the effects-only filter. An older
    /// cache without it is rescanned once so instruments disappear.
    #[serde(default)]
    pub effects_only: bool,
    /// True once the cache contains both effects and instruments.
    #[serde(default)]
    pub instruments: bool,
    /// True once every VST3 entry has been classified from module/factory
    /// metadata (older caches are rescanned once).
    #[serde(default)]
    pub classified: bool,
}

impl Default for PluginIndex {
    fn default() -> Self {
        Self {
            folders: default_folders(),
            entries: Vec::new(),
            scanned_at: 0,
            effects_only: false,
            instruments: false,
            classified: false,
        }
    }
}

impl PluginIndex {
    /// Load the cache, falling back to the default folders. A missing or
    /// damaged cache is not an error: the next scan rebuilds it.
    pub fn load() -> Self {
        let Some(path) = Self::path() else {
            return Self::default();
        };
        let Ok(text) = std::fs::read_to_string(&path) else {
            return Self::default();
        };
        let text = text.trim_start_matches('\u{feff}');
        let mut index: Self = serde_json::from_str(text).unwrap_or_default();
        if index.folders.is_empty() {
            index.folders = default_folders();
        }
        if !index.instruments || !index.classified {
            // Built before instruments/classes were included: scan again once.
            index.entries.clear();
        }
        index
            .folders
            .retain(|folder| !folder.as_os_str().is_empty());
        index
    }

    pub fn save(&self) -> anyhow::Result<()> {
        let Some(path) = Self::path() else {
            return Ok(());
        };
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let text = serde_json::to_string_pretty(self)?;
        std::fs::write(path, text)?;
        Ok(())
    }

    fn path() -> Option<PathBuf> {
        crate::settings::Settings::config_dir().map(|dir| dir.join("plugins.json"))
    }
}

/// Standard plug-in folders that exist on this machine.
pub fn default_folders() -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> = Vec::new();
    for variable in ["CommonProgramFiles", "ProgramFiles", "ProgramFiles(x86)"] {
        let Some(base) = std::env::var_os(variable) else {
            continue;
        };
        let base = PathBuf::from(base);
        for candidate in [
            base.join("VST3"),
            base.join("VST2"),
            base.join("VstPlugins"),
            base.join("Steinberg").join("VstPlugins"),
        ] {
            if candidate.is_dir() && !folders.iter().any(|known| paths_equal(known, &candidate)) {
                folders.push(candidate);
            }
        }
    }
    folders
}

fn paths_equal(left: &Path, right: &Path) -> bool {
    left.to_string_lossy()
        .eq_ignore_ascii_case(&right.to_string_lossy())
}

/// Scan `folders` for VST3 bundles and VST2 DLLs. `progress` is called with
/// `(done, total)` as each candidate is handled.
pub fn scan(folders: &[PathBuf], progress: impl FnMut(usize, usize)) -> Vec<PluginEntry> {
    scan_cancelable(folders, progress, || false)
}

/// Like [`scan`], but `should_cancel` is checked before each entry so a UI
/// scan can stop early. Partial results are returned when cancelled.
pub fn scan_cancelable(
    folders: &[PathBuf],
    mut progress: impl FnMut(usize, usize),
    should_cancel: impl Fn() -> bool,
) -> Vec<PluginEntry> {
    let mut candidates: Vec<(PathBuf, bool)> = Vec::new();
    for folder in folders {
        collect(folder, 0, &mut candidates);
    }
    let total = candidates.len();
    let mut entries: Vec<PluginEntry> = Vec::with_capacity(total);
    for (done, (path, is_vst3)) in candidates.into_iter().enumerate() {
        if should_cancel() {
            break;
        }
        if let Some(entry) = if is_vst3 {
            vst3_entry(&path)
        } else {
            vst2_entry(&path)
        } {
            if !entries
                .iter()
                .any(|known| paths_equal(&known.path, &entry.path))
            {
                entries.push(entry);
            }
        }
        progress(done + 1, total);
    }
    entries.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.vendor.to_lowercase().cmp(&b.vendor.to_lowercase()))
    });
    entries
}

/// Collect `.vst3` bundles and `.dll` files. A bundle is not entered.
fn collect(folder: &Path, depth: usize, out: &mut Vec<(PathBuf, bool)>) {
    if depth > 8 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        // `path.is_dir()` follows junctions and symlinks; `DirEntry::file_type`
        // does not, and plug-in managers often move bundles behind a junction
        // (the whole folder would otherwise be skipped).
        if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("vst3"))
        {
            out.push((path, true));
        } else if path.is_dir() {
            collect(&path, depth + 1, out);
        } else if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("dll"))
        {
            out.push((path, false));
        }
    }
}

fn vst3_entry(bundle: &Path) -> Option<PluginEntry> {
    let mut name = bundle
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut vendor = String::new();
    let mut has_effect = true;
    let mut has_instrument = true;
    let mut metadata = false;
    if let Ok(Some(info)) = vst3_host::discovery::read_module_info(bundle) {
        if !info.name.trim().is_empty() {
            name = info.name;
        }
        vendor = info.factory.vendor;
        let is_instrument = |class: &vst3_host::discovery::ModuleClassInfo| {
            class.sub_categories.iter().any(|tag| {
                tag.eq_ignore_ascii_case("Instrument") || tag.eq_ignore_ascii_case("Synth")
            })
        };
        let is_fx = |class: &vst3_host::discovery::ModuleClassInfo| {
            class
                .sub_categories
                .iter()
                .any(|tag| tag.eq_ignore_ascii_case("Fx"))
        };
        if !info.classes.is_empty() {
            has_effect = info.classes.iter().any(is_fx);
            has_instrument = info.classes.iter().any(is_instrument);
            metadata = true;
        }
        // Pure effect modules use their effect class name; pure instruments
        // use the instrument class name. A module that exports both (Serum 2,
        // for example) keeps the neutral module name so the row is not
        // mistaken for one of the two.
        let preferred = if has_effect && !has_instrument {
            info.classes.iter().find(|class| is_fx(class))
        } else if has_instrument && !has_effect {
            info.classes.iter().find(|class| is_instrument(class))
        } else {
            None
        };
        if let Some(class) = preferred {
            if !class.name.trim().is_empty() {
                name = class.name.clone();
            }
            if !class.vendor.trim().is_empty() {
                vendor = class.vendor.clone();
            }
        }
    }
    if vendor.trim().is_empty()
        && let Some(parent) = bundle.parent().and_then(|parent| parent.file_name())
    {
        vendor = parent.to_string_lossy().into_owned();
    }
    let bits = vst3_host::discovery::get_vst3_binary_path(bundle)
        .ok()
        .and_then(|binary| machine_bits(&binary))
        .unwrap_or(64);
    Some(PluginEntry {
        path: bundle.to_path_buf(),
        name: name.trim().to_owned(),
        vendor: vendor.trim().to_owned(),
        format: PluginFormat::Vst3,
        bits,
        has_effect,
        has_instrument,
        metadata,
    })
}

/// Bitness from a PE header, `None` for an unknown machine type.
fn machine_bits(path: &Path) -> Option<u8> {
    match rustysynth::dll_machine(path).ok()? {
        rustysynth::MACHINE_X64 => Some(64),
        rustysynth::MACHINE_X86 => Some(32),
        _ => None,
    }
}

fn vst2_entry(dll: &Path) -> Option<PluginEntry> {
    let bits = machine_bits(dll)?;
    let name = dll
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default();
    let vendor = dll
        .parent()
        .and_then(|parent| parent.file_name())
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    Some(PluginEntry {
        path: dll.to_path_buf(),
        name,
        vendor,
        format: PluginFormat::Vst2,
        bits,
        // VST2 only reveals these flags after loading, so list the DLL in
        // both browser modes and reject the wrong kind with a clear message.
        has_effect: true,
        has_instrument: true,
        metadata: false,
    })
}

/// Rebuild the cache from the default folders plus `extra`.
pub fn rescan(extra: &[PathBuf]) -> PluginIndex {
    let mut folders = default_folders();
    for folder in extra {
        if !folders.iter().any(|known| paths_equal(known, folder)) {
            folders.push(folder.clone());
        }
    }
    let entries = scan(&folders, |_, _| {});
    PluginIndex {
        folders,
        entries,
        scanned_at: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|age| age.as_secs())
            .unwrap_or(0),
        effects_only: false,
        instruments: true,
        classified: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cancelled_scan_stops_before_the_next_entry() {
        let dir =
            std::env::temp_dir().join(format!("dontreecrab-plugin-cancel-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("first.dll"), b"not a plugin").unwrap();
        std::fs::write(dir.join("second.dll"), b"not a plugin").unwrap();
        let done = std::sync::atomic::AtomicUsize::new(0);
        let entries = scan_cancelable(
            std::slice::from_ref(&dir),
            |current, _| done.store(current, std::sync::atomic::Ordering::Relaxed),
            || done.load(std::sync::atomic::Ordering::Relaxed) >= 1,
        );
        let _ = entries;
        assert_eq!(done.load(std::sync::atomic::Ordering::Relaxed), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn default_folders_are_unique_and_exist() {
        let folders = default_folders();
        for (index, folder) in folders.iter().enumerate() {
            assert!(folder.is_dir());
            assert!(
                !folders[..index]
                    .iter()
                    .any(|known| paths_equal(known, folder)),
                "duplicate {}",
                folder.display()
            );
        }
    }
}
