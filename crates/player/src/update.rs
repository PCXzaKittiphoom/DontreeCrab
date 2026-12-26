//! GitHub release checks and the in-process updater host.
//!
//! The player never overwrites its own `.exe`. It downloads a verified release
//! ZIP, starts a temporary copy of itself in `apply-update` mode, exits, and
//! lets that copy replace the files and relaunch the new build.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};
use serde::Deserialize;
use sha2::{Digest, Sha256};

pub const UPDATE_REPO: &str = "PCXzaKittiphoom/DontreeCrab";
const USER_AGENT: &str = "DontreeCrab";
pub const CHECK_INTERVAL_SECS: u64 = 86_400;
// Note: the player no longer throttles startup checks with this interval;
// it checks on every launch. The constant and last_update_check field remain
// for compatibility with older settings files.

/// Debug-only demo folder used by `scripts\update-demo.ps1`.
///
/// When set, the release JSON, ZIP and `.sha256` are read from that folder
/// instead of GitHub, so the real verify/download/install path can be shown
/// without publishing a release. Release builds always return `None`.
#[cfg(debug_assertions)]
pub fn demo_dir() -> Option<PathBuf> {
    std::env::var_os("DONTREECRAB_UPDATE_DEMO")
        .map(PathBuf::from)
        .filter(|path| path.is_dir())
}

#[cfg(not(debug_assertions))]
pub fn demo_dir() -> Option<PathBuf> {
    None
}

/// One newer release found on GitHub.
#[derive(Clone, Debug)]
pub struct UpdateInfo {
    pub version: String,
    pub zip_url: String,
    pub zip_name: String,
    pub sha256_url: String,
    /// Release notes (markdown), shown as a short preview in the notice.
    pub notes: String,
    /// The release page, for the "Details" button.
    pub page_url: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UpdatePhase {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available,
    Downloading,
    Ready,
    Error,
}

/// What the settings viewport needs to draw the update row.
#[derive(Clone, Debug, Default)]
pub struct UpdateSnapshot {
    pub phase: UpdatePhase,
    pub version: String,
    pub detail: String,
    pub progress: f32,
}

#[derive(Debug)]
pub enum DownloadMessage {
    Progress(f32),
    Ready { zip: PathBuf, staging: PathBuf },
    Error(String),
}

#[derive(Debug, Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Debug, Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
}

/// Return the newer stable release, or `None` when the current build is latest.
pub fn check_for_update(current: &str) -> Result<Option<UpdateInfo>> {
    let text = match demo_dir() {
        Some(dir) => {
            let path = dir.join("latest.json");
            fs::read_to_string(&path)
                .with_context(|| format!("reading the demo release {}", path.display()))?
        }
        None => {
            let url = format!("https://api.github.com/repos/{UPDATE_REPO}/releases/latest");
            let response = ureq::get(&url)
                .set("User-Agent", USER_AGENT)
                .set("Accept", "application/vnd.github+json")
                .call()
                .with_context(|| format!("checking {url}"))?;
            response.into_string()?
        }
    };
    let release: Release = serde_json::from_str(&text)?;
    let latest = release.tag_name.trim_start_matches(['v', 'V']).to_owned();
    if !is_newer(&latest, current)? {
        return Ok(None);
    }

    let zip = release
        .assets
        .iter()
        .find(|asset| {
            asset.name.to_ascii_lowercase().starts_with("dontreecrab-")
                && asset.name.to_ascii_lowercase().ends_with(".zip")
        })
        .or_else(|| {
            release
                .assets
                .iter()
                .find(|asset| asset.name.to_ascii_lowercase().ends_with(".zip"))
        })
        .with_context(|| format!("release v{latest} has no update zip"))?;
    let sha = release
        .assets
        .iter()
        .find(|asset| {
            asset
                .name
                .eq_ignore_ascii_case(&format!("{}.sha256", zip.name))
                || asset.name.to_ascii_lowercase().ends_with(".sha256")
        })
        .with_context(|| {
            format!("release v{latest} has no SHA-256 file; refusing an unverified update")
        })?;

    Ok(Some(UpdateInfo {
        version: latest,
        zip_url: zip.browser_download_url.clone(),
        zip_name: zip.name.clone(),
        sha256_url: sha.browser_download_url.clone(),
        notes: release.body.trim().to_owned(),
        page_url: release.html_url.clone(),
    }))
}

/// Condense GitHub release notes into a few plain lines for the notice.
pub fn notes_preview(body: &str, max_lines: usize, max_chars: usize) -> String {
    let mut lines: Vec<String> = Vec::new();
    for raw in body.lines() {
        // GitHub's generated notes start with "## What's Changed"; the
        // heading only wastes one of the few lines a notice can show.
        if raw.trim_start().starts_with('#') {
            continue;
        }
        let line = clean_note_line(raw);
        if line.is_empty() {
            continue;
        }
        // GitHub's generated footer is noise in a small notice.
        if line.to_ascii_lowercase().starts_with("full changelog") {
            break;
        }
        lines.push(line);
        if lines.len() >= max_lines {
            break;
        }
    }
    let mut text = lines.join("\n");
    if text.chars().count() > max_chars {
        text = text.chars().take(max_chars).collect();
        text.push('…');
    }
    text
}

fn clean_note_line(line: &str) -> String {
    let text = line
        .trim()
        .trim_start_matches(['-', '*', '#', '>', ' '])
        .trim();
    let text = text.replace("**", "").replace("__", "").replace('`', "");
    strip_links(&text)
}

/// Turn `[label](url)` into `label`; anything else is kept as written.
fn strip_links(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('[') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find("](").and_then(|mid| {
            let tail = &after[mid + 2..];
            tail.find(')').map(|end| (&after[..mid], &tail[end + 1..]))
        }) {
            Some((label, remainder)) => {
                out.push_str(label);
                rest = remainder;
            }
            None => {
                out.push('[');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out.trim().to_owned()
}

pub fn is_newer(latest: &str, current: &str) -> Result<bool> {
    let latest = semver::Version::parse(latest.trim_start_matches(['v', 'V']))
        .with_context(|| format!("invalid release version {latest:?}"))?;
    let current = semver::Version::parse(current.trim_start_matches(['v', 'V']))
        .with_context(|| format!("invalid current version {current:?}"))?;
    Ok(latest > current)
}

/// Download, verify and extract a release. The callback receives 0.0..=1.0.
pub fn download_and_stage(
    info: &UpdateInfo,
    progress: &mut dyn FnMut(f32),
) -> Result<(PathBuf, PathBuf)> {
    let temp = std::env::temp_dir();
    let zip_path = temp.join(&info.zip_name);
    let part_path = zip_path.with_extension("zip.part");
    let staging = temp.join(format!("DontreeCrab-update-{}", info.version));

    let _ = fs::remove_file(&zip_path);
    let _ = fs::remove_file(&part_path);
    let _ = fs::remove_dir_all(&staging);

    download_file(&info.zip_url, &part_path, progress)?;
    fs::rename(&part_path, &zip_path)?;

    let expected = download_text(&info.sha256_url)?
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .to_owned();
    if expected.len() != 64 || !expected.chars().all(|ch| ch.is_ascii_hexdigit()) {
        bail!("release checksum is malformed");
    }
    let actual = sha256_file(&zip_path)?;
    if !actual.eq_ignore_ascii_case(&expected) {
        let _ = fs::remove_file(&zip_path);
        bail!("update checksum does not match");
    }

    fs::create_dir_all(&staging)?;
    extract_zip(&zip_path, &staging)?;
    // A package that does not contain the launcher would replace the shared
    // files but leave the old program in place; refuse it before installing.
    if !staging.join("DontreeCrab.exe").is_file() {
        let _ = fs::remove_dir_all(&staging);
        bail!("the update package does not contain DontreeCrab.exe");
    }
    progress(1.0);
    Ok((zip_path, staging))
}

fn download_text(url: &str) -> Result<String> {
    if let Some(path) = local_source(url) {
        return fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()));
    }
    let response = ureq::get(url)
        .set("User-Agent", USER_AGENT)
        .call()
        .with_context(|| format!("downloading {url}"))?;
    response
        .into_string()
        .with_context(|| format!("reading {url}"))
}

/// A `file:`-style entry from the demo release, or `None` for a real URL.
fn local_source(url: &str) -> Option<PathBuf> {
    let path = PathBuf::from(url);
    path.is_file().then_some(path)
}

fn download_file(url: &str, destination: &Path, progress: &mut dyn FnMut(f32)) -> Result<()> {
    if let Some(source) = local_source(url) {
        // Demo path: copy the package as if it had been downloaded, slowly
        // enough that the progress bar is visible.
        let total = fs::metadata(&source)?.len();
        let mut reader = File::open(&source)?;
        let mut file = File::create(destination)
            .with_context(|| format!("creating {}", destination.display()))?;
        let mut buffer = vec![0u8; 512 * 1024];
        let mut done = 0u64;
        loop {
            let read = reader.read(&mut buffer)?;
            if read == 0 {
                break;
            }
            file.write_all(&buffer[..read])?;
            done += read as u64;
            if total > 0 {
                progress((done as f32 / total as f32).min(0.99));
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        file.flush()?;
        progress(1.0);
        return Ok(());
    }
    let response = ureq::get(url)
        .set("User-Agent", USER_AGENT)
        .call()
        .with_context(|| format!("downloading {url}"))?;
    let total = response
        .header("Content-Length")
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(0);
    let mut reader = response.into_reader();
    let mut file =
        File::create(destination).with_context(|| format!("creating {}", destination.display()))?;
    let mut buffer = [0u8; 64 * 1024];
    let mut done = 0u64;
    loop {
        let read = reader.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        file.write_all(&buffer[..read])?;
        done += read as u64;
        if total > 0 {
            progress((done as f32 / total as f32).min(0.99));
        }
    }
    file.flush()?;
    progress(1.0);
    Ok(())
}

fn sha256_file(path: &Path) -> Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    let digest = hasher.finalize();
    let mut text = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(text, "{byte:02x}");
    }
    Ok(text)
}

fn extract_zip(zip_path: &Path, destination: &Path) -> Result<()> {
    let file = File::open(zip_path)?;
    let mut archive = zip::ZipArchive::new(file)?;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index)?;
        let Some(relative) = entry.enclosed_name() else {
            continue;
        };
        if relative
            .components()
            .next()
            .is_some_and(|part| part.as_os_str() == "__MACOSX")
        {
            continue;
        }
        let output = destination.join(relative);
        if entry.is_dir() {
            fs::create_dir_all(&output)?;
            continue;
        }
        if let Some(parent) = output.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut out =
            File::create(&output).with_context(|| format!("creating {}", output.display()))?;
        std::io::copy(&mut entry, &mut out)?;
    }
    Ok(())
}

/// Start a temporary copy of this executable in update-apply mode.
pub fn spawn_update_host(staging: &Path, zip: &Path, target: &Path) -> Result<()> {
    let current = std::env::current_exe()?;
    let host =
        std::env::temp_dir().join(format!("DontreeCrabUpdateHost-{}.exe", std::process::id()));
    let _ = fs::remove_file(&host);
    fs::copy(&current, &host)
        .with_context(|| format!("copying the updater to {}", host.display()))?;
    let name = current
        .file_name()
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| "DontreeCrab.exe".into());
    let relaunch = target.join(name);
    Command::new(&host)
        .arg("apply-update")
        .arg("--source")
        .arg(staging)
        .arg("--zip")
        .arg(zip)
        .arg("--target")
        .arg(target)
        .arg("--relaunch")
        .arg(&relaunch)
        .arg("--parent")
        .arg(std::process::id().to_string())
        .spawn()
        .with_context(|| format!("starting {}", host.display()))?;
    Ok(())
}

fn write_update_log(message: &str) {
    let path = std::env::temp_dir().join("DontreeCrab-update.log");
    if let Ok(mut file) = fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "{}", message);
    }
}

/// Apply an already extracted update from the temporary host process.
pub fn apply_update(
    source: &Path,
    zip: Option<&Path>,
    target: &Path,
    relaunch: &Path,
    parent: u32,
) {
    write_update_log(&format!(
        "update start: source={} target={} relaunch={} parent={parent}",
        source.display(),
        target.display(),
        relaunch.display()
    ));
    wait_for_process(parent);
    let result = (|| -> Result<()> {
        copy_tree(source, target)?;
        Command::new(relaunch)
            .spawn()
            .with_context(|| format!("relaunching {}", relaunch.display()))?;
        Ok(())
    })();
    match result {
        Ok(()) => {
            write_update_log("update complete");
            let _ = fs::remove_dir_all(source);
            if let Some(zip) = zip {
                let _ = fs::remove_file(zip);
            }
        }
        Err(err) => {
            let message = format!("DontreeCrab could not install the update:\n\n{err:#}");
            write_update_log(&message);
            show_error_box(&message);
            let _ = Command::new(relaunch).spawn();
        }
    }
}

fn copy_tree(source: &Path, target: &Path) -> Result<()> {
    fs::create_dir_all(target)?;
    let mut files = Vec::new();
    collect_files(source, Path::new(""), &mut files)?;
    // Replace resources first; copy the executables last so a locked file
    // leaves the old, working launcher in place.
    files.sort_by_key(|(_, relative)| {
        relative
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
    });
    for (from, relative) in files {
        let to = target.join(&relative);
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent)?;
        }
        copy_with_retry(&from, &to)?;
    }
    Ok(())
}

/// Copy one file, retrying while another process still holds it.
///
/// The previous build has exited by now, but a plug-in helper such as
/// `vst-host32.exe` can take a moment longer to release its image, so a single
/// `fs::copy` would fail the whole update.
fn copy_with_retry(from: &Path, to: &Path) -> Result<()> {
    const ATTEMPTS: u32 = 20;
    let mut last = None;
    for attempt in 0..ATTEMPTS {
        match fs::copy(from, to) {
            Ok(_) => return Ok(()),
            Err(error) => {
                last = Some(error);
                if attempt + 1 < ATTEMPTS {
                    std::thread::sleep(std::time::Duration::from_millis(250));
                }
            }
        }
    }
    let error = last.unwrap_or_else(|| std::io::Error::other("the update copy failed"));
    Err(error).with_context(|| format!("copying {}", to.display()))
}

fn collect_files(root: &Path, relative: &Path, out: &mut Vec<(PathBuf, PathBuf)>) -> Result<()> {
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let path = entry.path();
        let name = entry.file_name();
        let next = relative.join(&name);
        let is_excluded = relative.as_os_str().is_empty()
            && (name.eq_ignore_ascii_case("soundfonts")
                || name.eq_ignore_ascii_case("soundeffect"));
        if is_excluded {
            continue;
        }
        if path.is_dir() {
            collect_files(&path, &next, out)?;
        } else if path.is_file() {
            out.push((path, next));
        }
    }
    Ok(())
}

#[cfg(windows)]
fn wait_for_process(pid: u32) {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, WaitForSingleObject};
    const SYNCHRONIZE: u32 = 0x0010_0000;
    unsafe {
        let process = OpenProcess(SYNCHRONIZE, 0, pid);
        if !process.is_null() {
            let _ = WaitForSingleObject(process, 120_000);
            CloseHandle(process);
        }
    }
}

#[cfg(not(windows))]
fn wait_for_process(_pid: u32) {
    std::thread::sleep(std::time::Duration::from_secs(1));
}

#[cfg(windows)]
fn show_error_box(message: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
    let title: Vec<u16> = "DontreeCrab update".encode_utf16().chain(Some(0)).collect();
    let body: Vec<u16> = message.encode_utf16().chain(Some(0)).collect();
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            body.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}

#[cfg(not(windows))]
fn show_error_box(message: &str) {
    eprintln!("{message}");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newer_versions_compare_semantically() {
        assert!(is_newer("0.1.4", "0.1.3").unwrap());
        assert!(is_newer("v0.2.0", "0.1.9").unwrap());
        assert!(!is_newer("0.1.3", "0.1.3").unwrap());
        assert!(!is_newer("0.1.2", "0.1.3").unwrap());
    }

    #[test]
    fn sha256_matches_a_known_value() {
        let path = std::env::temp_dir().join(format!(
            "dontreecrab-update-hash-{}.bin",
            std::process::id()
        ));
        fs::write(&path, b"abc").unwrap();
        assert_eq!(
            sha256_file(&path).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let _ = fs::remove_file(path);
    }

    #[test]
    fn release_notes_are_condensed_for_the_notice() {
        let body = "## What's Changed\n\
                    * Fix the About row by [PXCza](https://example.com) in #12\n\
                    * Add a `progress` bar\n\
                    \n\
                    **Full Changelog**: https://example.com/compare";
        assert_eq!(
            notes_preview(body, 3, 200),
            "Fix the About row by PXCza in #12\nAdd a progress bar"
        );
        assert_eq!(notes_preview("", 3, 200), "");
    }

    #[test]
    fn notes_preview_stops_at_the_character_budget() {
        let body = "- one two three four five six seven eight";
        let text = notes_preview(body, 3, 12);
        assert!(text.ends_with('…'), "{text}");
        assert_eq!(text.chars().count(), 13);
    }

    /// Fresh scratch directory for a test; removed by `remove_dir_all`.
    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "dontreecrab-update-test-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn extracted_zip_skips_junk_and_stays_inside() {
        use std::io::Write as _;
        use zip::write::SimpleFileOptions;

        let root = scratch("extract");
        let zip_path = root.join("release.zip");
        {
            let file = File::create(&zip_path).unwrap();
            let mut writer = zip::ZipWriter::new(file);
            let options = SimpleFileOptions::default();
            writer.add_directory("assets", options).unwrap();
            writer.start_file("assets/note.txt", options).unwrap();
            writer.write_all(b"payload").unwrap();
            writer.start_file("DontreeCrab.exe", options).unwrap();
            writer.write_all(b"exe").unwrap();
            writer.start_file("__MACOSX/._resource", options).unwrap();
            writer.write_all(b"junk").unwrap();
            writer.finish().unwrap();
        }

        let out = root.join("staging");
        fs::create_dir_all(&out).unwrap();
        extract_zip(&zip_path, &out).unwrap();

        assert_eq!(fs::read(out.join("assets/note.txt")).unwrap(), b"payload");
        assert_eq!(fs::read(out.join("DontreeCrab.exe")).unwrap(), b"exe");
        assert!(!out.join("__MACOSX").exists());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn copy_tree_keeps_user_sound_folders() {
        let root = scratch("copy");
        let source = root.join("source");
        let target = root.join("target");
        fs::create_dir_all(source.join("locales")).unwrap();
        fs::create_dir_all(source.join("soundfonts")).unwrap();
        fs::create_dir_all(source.join("soundeffect")).unwrap();
        fs::create_dir_all(target.join("soundfonts")).unwrap();
        fs::write(source.join("DontreeCrab.exe"), b"new exe").unwrap();
        fs::write(source.join("locales/en.po"), b"new catalog").unwrap();
        fs::write(
            source.join("soundfonts/PUT-YOUR-SOUNDFONT-HERE.txt"),
            b"note",
        )
        .unwrap();
        fs::write(source.join("soundeffect/README.txt"), b"note").unwrap();
        fs::write(target.join("DontreeCrab.exe"), b"old exe").unwrap();
        fs::write(target.join("locales.po"), b"old").unwrap();
        fs::write(target.join("soundfonts/GeneralUser.sf2"), b"font").unwrap();

        copy_tree(&source, &target).unwrap();

        assert_eq!(
            fs::read(target.join("DontreeCrab.exe")).unwrap(),
            b"new exe"
        );
        assert_eq!(
            fs::read(target.join("locales/en.po")).unwrap(),
            b"new catalog"
        );
        assert_eq!(
            fs::read(target.join("soundfonts/GeneralUser.sf2")).unwrap(),
            b"font"
        );
        assert!(
            !target
                .join("soundfonts/PUT-YOUR-SOUNDFONT-HERE.txt")
                .exists()
        );
        assert!(!target.join("soundeffect/README.txt").exists());
        let _ = fs::remove_dir_all(root);
    }
}
