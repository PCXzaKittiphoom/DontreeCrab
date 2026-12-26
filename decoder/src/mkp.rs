//! MKP v1 — Midi Karaoke Pack decoder.
//!
//! An MKP file is a standard ZIP archive grouping many MIDI-based karaoke
//! songs in one `.mkp` file. It contains `mimetype`, `manifest.json` and the
//! original song files under `songs/...`. Unlike the single-song formats
//! ([`crate::decode_file`]), an MKP archive decodes to an [`MkpPack`] with one
//! [`MkpSongEntry`] per manifest song.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path};

use serde::{Deserialize, Serialize};

use crate::{DecodeError, parse_manifest};

pub const MANIFEST_ENTRY: &str = "manifest.json";
pub const FORMAT: &str = "MKP";
pub const VERSION: u32 = 1;
pub const MIME: &str = "application/vnd.dontreecrab.mkp+zip";
pub const EXTENSION: &str = "mkp";
pub const MKP_FORMAT: &str = FORMAT;
pub const MKP_VERSION: u32 = VERSION;
pub const MKP_MIME: &str = MIME;
pub const MKP_EXTENSION: &str = EXTENSION;
/// Song formats allowed inside an MKP archive.
pub const SUPPORTED_FORMATS: [&str; 8] =
    ["ncn", "kmid", "midi", "kar", "mkc", "cbk", "mkg", "gtmid"];

/// Metadata recorded for one song inside an MKP archive.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct MkpSong {
    pub code: String,
    pub format: String,
    pub title: String,
    pub artist: String,
    pub key: Option<String>,
    pub tempo: Option<f64>,
    pub bars: Option<u32>,
    pub duration_ms: u64,
    pub language: Option<String>,
    pub vocal_channel: Option<u8>,
    pub year: Option<i32>,
    pub creator: Option<String>,
    pub lyr_preview: Option<String>,
    /// Relative archive entry names for this song, in primary-first order.
    pub files: Vec<String>,
}

/// UTF-8 `manifest.json` stored in an MKP archive.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MkpManifest {
    pub format: String,
    pub version: u32,
    pub songs: Vec<MkpSong>,
}

impl Default for MkpManifest {
    fn default() -> Self {
        Self {
            format: FORMAT.to_owned(),
            version: VERSION,
            songs: Vec::new(),
        }
    }
}

impl MkpManifest {
    /// Validates the manifest identity, song formats and archive paths.
    pub fn validate(&self) -> Result<(), DecodeError> {
        if self.format != FORMAT {
            return Err(DecodeError::new(format!(
                "not an MKP manifest (format `{}`)",
                self.format
            )));
        }
        if self.version == 0 || self.version > VERSION {
            return Err(DecodeError::new(format!(
                "unsupported MKP version {}",
                self.version
            )));
        }
        let mut songs = BTreeSet::new();
        let mut entries = BTreeSet::new();
        for song in &self.songs {
            let code = song.code.trim();
            if code.is_empty() {
                return Err(DecodeError::new("MKP song has an empty code"));
            }
            if !SUPPORTED_FORMATS.contains(&song.format.as_str()) {
                return Err(DecodeError::new(format!(
                    "unsupported MKP song format: {}",
                    song.format
                )));
            }
            if !songs.insert((code.to_lowercase(), song.format.clone())) {
                return Err(DecodeError::new(format!(
                    "duplicate song {code} ({}) in MKP manifest",
                    song.format
                )));
            }
            if song.files.is_empty() {
                return Err(DecodeError::new(format!("MKP song {code} has no files")));
            }
            for name in &song.files {
                validate_entry_path(name)?;
                if !entries.insert(name.clone()) {
                    return Err(DecodeError::new(format!(
                        "archive entry {name} is referenced more than once"
                    )));
                }
            }
        }
        Ok(())
    }
}

/// Rejects absolute, parent-relative or non-canonical archive paths.
pub fn validate_entry_path(name: &str) -> Result<(), DecodeError> {
    if name.is_empty()
        || name.starts_with('/')
        || name.ends_with('/')
        || name.contains('\\')
        || name.contains(':')
        || name.contains('\0')
    {
        return Err(DecodeError::new(format!(
            "unsafe archive entry path: {name}"
        )));
    }
    let path = Path::new(name);
    let mut parts = 0usize;
    for component in path.components() {
        match component {
            Component::Normal(_) => parts += 1,
            _ => {
                return Err(DecodeError::new(format!(
                    "unsafe archive entry path: {name}"
                )));
            }
        }
    }
    if parts == 0 || path.to_string_lossy().replace('\\', "/") != name {
        return Err(DecodeError::new(format!(
            "non-canonical archive entry path: {name}"
        )));
    }
    Ok(())
}

/// One file stored for a song inside an MKP archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MkpFile {
    /// Relative archive entry name exactly as listed in `manifest.songs[].files`.
    pub entry: String,
    pub data: Vec<u8>,
}

/// One decoded song of an MKP pack: manifest metadata plus original files.
#[derive(Debug, Clone, PartialEq)]
pub struct MkpSongEntry {
    pub song: MkpSong,
    /// Files in manifest order (`song.files`).
    pub files: Vec<MkpFile>,
}

/// Fully decoded MKP song pack.
#[derive(Debug, Clone, PartialEq)]
pub struct MkpPack {
    pub manifest: MkpManifest,
    /// Original `manifest.json` bytes.
    pub manifest_json: Vec<u8>,
    /// Decoded songs, in manifest order.
    pub songs: Vec<MkpSongEntry>,
    /// Any other archive entries not referenced by the manifest.
    pub extra_entries: BTreeMap<String, Vec<u8>>,
}

/// Decode an MKP pack from memory, including ZIP64 archives.
pub fn decode_bytes(bytes: &[u8]) -> Result<MkpPack, DecodeError> {
    let mut entries = crate::zip::read_archive(bytes)?;
    let mime = entries.remove("mimetype").ok_or_else(|| {
        DecodeError::new("not a DontreeCrab package: missing ZIP entry `mimetype`")
    })?;
    if mime.as_slice() != MIME.as_bytes() {
        return Err(DecodeError::new(format!(
            "not an MKP (Midi Karaoke Pack) archive: mimetype {:?}",
            String::from_utf8_lossy(&mime)
        )));
    }
    let manifest_json = entries
        .remove(MANIFEST_ENTRY)
        .ok_or_else(|| DecodeError::new("missing manifest entry `manifest.json`"))?;
    let manifest: MkpManifest = parse_manifest(&manifest_json)?;
    manifest.validate()?;
    for song in &manifest.songs {
        for name in &song.files {
            if !entries.contains_key(name) {
                return Err(DecodeError::new(format!(
                    "MKP manifest references missing entry {name}"
                )));
            }
        }
    }
    let mut songs = Vec::with_capacity(manifest.songs.len());
    for song in &manifest.songs {
        let mut files = Vec::with_capacity(song.files.len());
        for name in &song.files {
            let data = entries
                .remove(name)
                .ok_or_else(|| DecodeError::new(format!("MKP archive has no entry {name}")))?;
            files.push(MkpFile {
                entry: name.clone(),
                data,
            });
        }
        songs.push(MkpSongEntry {
            song: song.clone(),
            files,
        });
    }
    Ok(MkpPack {
        manifest,
        manifest_json,
        songs,
        extra_entries: entries,
    })
}

/// Read and decode an MKP pack file from disk.
pub fn decode_file(path: &Path) -> Result<MkpPack, DecodeError> {
    let bytes = std::fs::read(path)
        .map_err(|error| DecodeError::new(format!("reading {}: {error}", path.display())))?;
    decode_bytes(&bytes).map_err(|error| DecodeError::new(format!("{}: {error}", path.display())))
}
