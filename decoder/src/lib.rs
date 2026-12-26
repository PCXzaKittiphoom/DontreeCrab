//! Standalone decoder for the DontreeCrab container formats: MKC, MKG and
//! GTMID single-song packages, plus MKP song packs through [`mkp`].
//!
//! This crate is deliberately independent from the player and its audio stack.
//! Copy the `decoder` folder into another Rust project and add it as a path
//! dependency; it only needs `flate2`, `serde` and `serde_json`.
//!
//! The unified [`decode_file`] / [`decode_bytes`] entry points identify a
//! single-song package from its ZIP `mimetype` entry and return a [`Decoded`]
//! value with the parsed manifest, untouched MIDI bytes, timed lyrics and the
//! packaged audio tracks. MKP packs are decoded with [`mkp::decode_file`] /
//! [`mkp::decode_bytes`], returning an [`MkpPack`] with each song's manifest
//! metadata and original files.

use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

mod lyrics;
mod zip;

pub mod gtmid;
pub mod mkc;
pub mod mkg;
pub mod mkp;

pub use gtmid::{
    GTMID_FORMAT, GTMID_MIME, GTMID_VERSION, GUITAR_PROGRAMS, GtmidAudioSlot, GtmidManifest,
    GtmidSections,
};
pub use lyrics::{LyricLine, Lyrics, Syllable};
pub use mkc::{
    MKC_FORMAT, MKC_MIME, MKC_VERSION, MkcLyricLine, MkcLyrics, MkcManifest, MkcSections,
    MkcSource, MkcSyllable,
};
pub use mkg::{
    DRUM_CHANNEL, MKG_FORMAT, MKG_MIME, MKG_VERSION, MkgAudio, MkgManifest, MkgSections,
};
pub use mkp::{
    MKP_EXTENSION, MKP_FORMAT, MKP_MIME, MKP_VERSION, MkpFile, MkpManifest, MkpPack, MkpSong,
    MkpSongEntry, SUPPORTED_FORMATS,
};

/// Error returned by the decoder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodeError {
    message: String,
}

impl DecodeError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }

    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for DecodeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for DecodeError {}

impl From<std::io::Error> for DecodeError {
    fn from(error: std::io::Error) -> Self {
        Self::new(error.to_string())
    }
}

/// Container format decoded by this crate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Mkc,
    Mkg,
    Gtmid,
}

impl Format {
    /// Uppercase format name, as stored in `manifest.json`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Mkc => MKC_FORMAT,
            Self::Mkg => MKG_FORMAT,
            Self::Gtmid => GTMID_FORMAT,
        }
    }

    /// Lower-case file extension without the dot.
    pub fn extension(self) -> &'static str {
        match self {
            Self::Mkc => "mkc",
            Self::Mkg => "mkg",
            Self::Gtmid => "gtmid",
        }
    }

    /// ZIP `mimetype` entry value.
    pub fn mime(self) -> &'static str {
        match self {
            Self::Mkc => MKC_MIME,
            Self::Mkg => MKG_MIME,
            Self::Gtmid => GTMID_MIME,
        }
    }
}

impl fmt::Display for Format {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.name())
    }
}

/// Typed manifest of the decoded package.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Manifest {
    Mkc(MkcManifest),
    Mkg(MkgManifest),
    Gtmid(GtmidManifest),
}

/// Metadata common to all three packages.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Metadata {
    pub code: String,
    pub title: String,
    pub artist: String,
    pub key: Option<String>,
    pub language: Option<String>,
    pub tempo: f64,
    pub duration_ms: u64,
    pub ticks_per_quarter: u16,
    pub track_count: usize,
    pub vocal_channel: Option<u8>,
    pub created_by: String,
}

impl Manifest {
    /// Common metadata fields copied out of the format-specific manifest.
    pub fn metadata(&self) -> Metadata {
        match self {
            Self::Mkc(manifest) => Metadata {
                code: manifest.code.clone(),
                title: manifest.title.clone(),
                artist: manifest.artist.clone(),
                key: manifest.key.clone(),
                language: manifest.language.clone(),
                tempo: manifest.tempo,
                duration_ms: manifest.duration_ms,
                ticks_per_quarter: manifest.ticks_per_quarter,
                track_count: manifest.track_count,
                vocal_channel: manifest.vocal_channel,
                created_by: manifest.created_by.clone(),
            },
            Self::Mkg(manifest) => Metadata {
                code: manifest.code.clone(),
                title: manifest.title.clone(),
                artist: manifest.artist.clone(),
                key: manifest.key.clone(),
                language: manifest.language.clone(),
                tempo: manifest.tempo,
                duration_ms: manifest.duration_ms,
                ticks_per_quarter: manifest.ticks_per_quarter,
                track_count: manifest.track_count,
                vocal_channel: manifest.vocal_channel,
                created_by: manifest.created_by.clone(),
            },
            Self::Gtmid(manifest) => Metadata {
                code: manifest.code.clone(),
                title: manifest.title.clone(),
                artist: manifest.artist.clone(),
                key: manifest.key.clone(),
                language: manifest.language.clone(),
                tempo: manifest.tempo,
                duration_ms: manifest.duration_ms,
                ticks_per_quarter: manifest.ticks_per_quarter,
                track_count: manifest.track_count,
                vocal_channel: manifest.vocal_channel,
                created_by: manifest.created_by.clone(),
            },
        }
    }
}

/// One audio payload stored in the package.
///
/// MKG always has one full-mix track (`slot = None`). GTMID has one track per
/// manifest audio slot, in manifest order; `slot` is the zero-based guitar
/// layer index (`Audio 1` = 0) when it can be derived from the entry name or
/// label.
#[derive(Debug, Clone, PartialEq)]
pub struct AudioTrack {
    pub entry: String,
    pub label: String,
    pub slot: Option<usize>,
    pub codec: String,
    pub sample_rate: u32,
    pub channels: u16,
    pub duration_ms: u64,
    pub offset_ms: i32,
    pub data: Vec<u8>,
}

/// Fully decoded package.
#[derive(Debug, Clone)]
pub struct Decoded {
    pub format: Format,
    /// Typed manifest for this container format.
    pub manifest: Manifest,
    /// Original `manifest.json` bytes.
    pub manifest_json: Vec<u8>,
    /// Standard MIDI File bytes, exactly as stored in the package.
    pub midi: Vec<u8>,
    /// Original `lyrics.json` bytes, if present.
    pub lyrics_json: Option<Vec<u8>>,
    /// Parsed timed lyrics, if present.
    pub lyrics: Option<Lyrics>,
    /// Plain-text lyrics entry, if present.
    pub lyrics_text: Option<String>,
    /// Embedded Ogg audio payload(s); empty for MKC.
    pub audio: Vec<AudioTrack>,
    /// Any other entries (including future optional entries).
    pub extra_entries: BTreeMap<String, Vec<u8>>,
}

impl Decoded {
    /// Common metadata fields of the decoded manifest.
    pub fn metadata(&self) -> Metadata {
        self.manifest.metadata()
    }
}

/// Decode a single-song package (MKC / MKG / GTMID) from memory, detecting
/// the format from its ZIP `mimetype` entry. For MKP song packs use
/// [`mkp::decode_bytes`].
pub fn decode_bytes(bytes: &[u8]) -> Result<Decoded, DecodeError> {
    let mut entries = zip::read_archive(bytes)?;
    let mime = entries.remove("mimetype").ok_or_else(|| {
        DecodeError::new("not a DontreeCrab package: missing ZIP entry `mimetype`")
    })?;
    match mime.as_slice() {
        mime if mime == MKC_MIME.as_bytes() => mkc::decode_entries(entries),
        mime if mime == MKG_MIME.as_bytes() => mkg::decode_entries(entries),
        mime if mime == GTMID_MIME.as_bytes() => gtmid::decode_entries(entries),
        mime if mime == mkp::MKP_MIME.as_bytes() => Err(DecodeError::new(
            "MKP is a song pack; use mkp::decode_bytes or mkp::decode_file",
        )),
        other => Err(DecodeError::new(format!(
            "unsupported package mimetype: {:?}",
            String::from_utf8_lossy(other)
        ))),
    }
}

/// Read and decode a package file.
pub fn decode_file(path: &Path) -> Result<Decoded, DecodeError> {
    let bytes = std::fs::read(path)
        .map_err(|error| DecodeError::new(format!("reading {}: {error}", path.display())))?;
    decode_bytes(&bytes).map_err(|error| DecodeError::new(format!("{}: {error}", path.display())))
}

pub(crate) fn parse_manifest<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, DecodeError> {
    serde_json::from_slice(bytes)
        .map_err(|error| DecodeError::new(format!("parsing manifest.json: {error}")))
}

pub(crate) fn take_required(
    entries: &mut BTreeMap<String, Vec<u8>>,
    name: &str,
    label: &str,
) -> Result<Vec<u8>, DecodeError> {
    if name.is_empty() {
        return Err(DecodeError::new(format!("{label} entry name is empty")));
    }
    entries
        .remove(name)
        .ok_or_else(|| DecodeError::new(format!("missing {label} entry `{name}`")))
}

pub(crate) fn take_optional(
    entries: &mut BTreeMap<String, Vec<u8>>,
    name: &str,
) -> Option<Vec<u8>> {
    if name.is_empty() {
        None
    } else {
        entries.remove(name)
    }
}

pub(crate) fn take_lyrics(
    entries: &mut BTreeMap<String, Vec<u8>>,
    name: &str,
) -> Result<(Option<Vec<u8>>, Option<Lyrics>), DecodeError> {
    let Some(bytes) = take_optional(entries, name) else {
        return Ok((None, None));
    };
    let parsed = lyrics::parse(&bytes)?;
    Ok((Some(bytes), Some(parsed)))
}

pub(crate) fn take_text(
    entries: &mut BTreeMap<String, Vec<u8>>,
    name: &str,
    label: &str,
) -> Result<Option<String>, DecodeError> {
    let Some(bytes) = take_optional(entries, name) else {
        return Ok(None);
    };
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|error| DecodeError::new(format!("{label} is not UTF-8: {error}")))
}
