//! MKC v0.1 — MIDI Karaoke Container decoder.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{
    DecodeError, Decoded, Format, Manifest, parse_manifest, take_lyrics, take_required, take_text,
};

pub const FORMAT: &str = "MKC";
pub const VERSION: u32 = 1;
pub const MIME: &str = "application/mkc+zip";
pub const MKC_FORMAT: &str = FORMAT;
pub const MKC_VERSION: u32 = VERSION;
pub const MKC_MIME: &str = MIME;

/// Timed lyrics document (`lyrics.json`), identical across MKC/MKG/GTMID.
pub type MkcLyrics = crate::Lyrics;
pub type MkcLyricLine = crate::LyricLine;
pub type MkcSyllable = crate::Syllable;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MkcManifest {
    pub format: String,
    pub version: u32,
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
    pub sections: MkcSections,
    pub source: MkcSource,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MkcSections {
    pub midi: String,
    pub lyrics: String,
    pub lyrics_text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MkcSource {
    pub format: String,
    pub midi_file: String,
    pub lyric_file: String,
    pub cursor_file: String,
    pub lyric_encoding: String,
}

pub(crate) fn decode_entries(
    mut entries: BTreeMap<String, Vec<u8>>,
) -> Result<Decoded, DecodeError> {
    let manifest_json = take_required(&mut entries, "manifest.json", "manifest")?;
    let manifest: MkcManifest = parse_manifest(&manifest_json)?;
    if manifest.format != FORMAT {
        return Err(DecodeError::new(format!(
            "not an MKC manifest (format `{}`)",
            manifest.format
        )));
    }
    if manifest.version == 0 || manifest.version > VERSION {
        return Err(DecodeError::new(format!(
            "unsupported MKC version {}",
            manifest.version
        )));
    }
    let midi = take_required(&mut entries, &manifest.sections.midi, "MIDI")?;
    let (lyrics_json, lyrics) = take_lyrics(&mut entries, &manifest.sections.lyrics)?;
    let lyrics_text = take_text(&mut entries, &manifest.sections.lyrics_text, "lyrics.txt")?;

    Ok(Decoded {
        format: Format::Mkc,
        manifest: Manifest::Mkc(manifest),
        manifest_json,
        midi,
        lyrics_json,
        lyrics,
        lyrics_text,
        audio: Vec::new(),
        extra_entries: entries,
    })
}
