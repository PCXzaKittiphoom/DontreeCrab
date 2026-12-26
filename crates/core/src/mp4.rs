//! MP4 audio songs with DontreeCrab metadata.
//!
//! MP4 files are audio-only songs in DontreeCrab: they carry metadata (title,
//! artist, key, BPM, language, year, creator and audio layout) but no lyrics.
//! The player reads metadata from the standard iTunes-style `ilst` tags and
//! from a freeform atom (`com.dontreecrab` / `metadata`) that contains a small
//! JSON record. The standalone metadata editor writes both while preserving
//! the audio and video data streams.

use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::model::{Song, SourceFormat};
use crate::tempo::TempoMap;
use crate::text::{EncodingChoice, decode};

const META_MEAN: &str = "com.dontreecrab";
const META_NAME: &str = "metadata";
const DEFAULT_BPM: f64 = 120.0;
const DEFAULT_DIVISION: u16 = 480;
const MIN_BPM: f64 = 20.0;
const MAX_BPM: f64 = 300.0;

/// Audio channel layout stored in MP4 metadata.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Mp4AudioMode {
    /// Let the player detect dual-mono vs ordinary stereo (default).
    #[default]
    Auto,
    /// Ordinary stereo mix: both channels play as-is.
    Stereo,
    /// Dual mono with the vocal on the left channel.
    DualMonoLeft,
    /// Dual mono with the vocal on the right channel.
    DualMonoRight,
}

impl Mp4AudioMode {
    /// Every choice in editor order.
    pub const ALL: [Self; 4] = [
        Self::Auto,
        Self::Stereo,
        Self::DualMonoLeft,
        Self::DualMonoRight,
    ];

    /// Message id used by the UI (translated in `locales/`).
    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Stereo => "Stereo (LR)",
            Self::DualMonoLeft => "Dual mono - vocal left",
            Self::DualMonoRight => "Dual mono - vocal right",
        }
    }

    /// `(media_stereo, vocal_right, vocal_auto)` for the player.
    pub fn layout(self) -> (bool, bool, bool) {
        match self {
            Self::Auto => (false, true, true),
            Self::Stereo => (true, false, false),
            Self::DualMonoLeft => (false, false, false),
            Self::DualMonoRight => (false, true, false),
        }
    }
}

/// Metadata stored in an MP4 song.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Mp4Metadata {
    pub title: String,
    pub artist: String,
    pub key: String,
    pub bpm: f64,
    pub language: String,
    pub year: Option<i32>,
    pub creator: String,
    pub audio_mode: Mp4AudioMode,
}

impl Default for Mp4Metadata {
    fn default() -> Self {
        Self {
            title: String::new(),
            artist: String::new(),
            key: String::new(),
            bpm: DEFAULT_BPM,
            language: String::new(),
            year: None,
            creator: String::new(),
            audio_mode: Mp4AudioMode::Auto,
        }
    }
}

impl Mp4Metadata {
    /// Trim text fields and clamp BPM to a useful musical range.
    pub fn sanitise(&mut self) {
        self.title = self.title.trim().to_owned();
        self.artist = self.artist.trim().to_owned();
        self.key = self.key.trim().to_owned();
        self.language = self.language.trim().to_owned();
        self.creator = self.creator.trim().to_owned();
        if !self.bpm.is_finite() || self.bpm <= 0.0 {
            self.bpm = DEFAULT_BPM;
        }
        self.bpm = self.bpm.clamp(MIN_BPM, MAX_BPM);
        if self.year.is_some_and(|year| year <= 0) {
            self.year = None;
        }
    }
}

/// Container facts read from an MP4 file.
#[derive(Debug, Clone, PartialEq)]
pub struct Mp4Info {
    pub metadata: Mp4Metadata,
    pub duration_us: u64,
    pub has_video: bool,
    pub audio_tracks: usize,
    pub video_tracks: usize,
}

#[derive(Clone, Copy)]
struct Atom<'a> {
    kind: [u8; 4],
    /// Byte offset relative to the slice passed to [`parse_atoms`].
    start: usize,
    /// Header length (8 or 16 bytes).
    header: usize,
    payload: &'a [u8],
    raw: &'a [u8],
}

fn kind_eq(kind: &[u8; 4], name: &[u8; 4]) -> bool {
    kind == name
}

fn parse_atoms(data: &[u8], base: usize) -> Result<Vec<Atom<'_>>> {
    let mut atoms = Vec::new();
    let mut offset = 0usize;
    while offset < data.len() {
        if data.len() - offset < 8 {
            bail!("truncated MP4 box header");
        }
        let size32 = u32::from_be_bytes([
            data[offset],
            data[offset + 1],
            data[offset + 2],
            data[offset + 3],
        ]);
        let kind = [
            data[offset + 4],
            data[offset + 5],
            data[offset + 6],
            data[offset + 7],
        ];
        let (size, header) = if size32 == 1 {
            if data.len() - offset < 16 {
                bail!("truncated MP4 box size");
            }
            let size64 = u64::from_be_bytes([
                data[offset + 8],
                data[offset + 9],
                data[offset + 10],
                data[offset + 11],
                data[offset + 12],
                data[offset + 13],
                data[offset + 14],
                data[offset + 15],
            ]);
            let size = usize::try_from(size64).context("MP4 box is too large")?;
            (size, 16usize)
        } else if size32 == 0 {
            (data.len() - offset, 8usize)
        } else {
            (size32 as usize, 8usize)
        };
        if size < header || size > data.len() - offset {
            bail!("invalid MP4 box size");
        }
        let raw = &data[offset..offset + size];
        atoms.push(Atom {
            kind,
            start: base + offset,
            header,
            payload: &data[offset + header..offset + size],
            raw,
        });
        offset += size;
    }
    Ok(atoms)
}

fn find_atom<'a>(atoms: &[Atom<'a>], kind: &[u8; 4]) -> Option<Atom<'a>> {
    atoms.iter().copied().find(|atom| kind_eq(&atom.kind, kind))
}

fn make_box(kind: &[u8; 4], payload: &[u8]) -> Result<Vec<u8>> {
    let size = payload.len() + 8;
    if size > u32::MAX as usize {
        bail!("MP4 box is too large");
    }
    let mut out = Vec::with_capacity(size);
    out.extend_from_slice(&(size as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(payload);
    Ok(out)
}

fn meta_atoms(payload: &[u8]) -> Result<Vec<Atom<'_>>> {
    if payload.len() >= 4 && payload[..4] == [0, 0, 0, 0] {
        if let Ok(atoms) = parse_atoms(&payload[4..], 4) {
            return Ok(atoms);
        }
    }
    parse_atoms(payload, 0)
}

fn decode_text_data(data: &[u8]) -> Option<String> {
    Some(
        decode(data, EncodingChoice::Auto)
            .trim_end_matches('\0')
            .to_owned(),
    )
}

fn data_text(atom: &Atom<'_>) -> Option<String> {
    let atoms = parse_atoms(atom.payload, 0).ok()?;
    let data = find_atom(&atoms, b"data")?;
    if data.payload.len() < 8 {
        return None;
    }
    let kind = u32::from_be_bytes([
        data.payload[0],
        data.payload[1],
        data.payload[2],
        data.payload[3],
    ]);
    let bytes = &data.payload[8..];
    let text = if kind == 2 {
        let units: Vec<u16> = bytes
            .chunks_exact(2)
            .map(|pair| u16::from_be_bytes([pair[0], pair[1]]))
            .collect();
        String::from_utf16_lossy(&units)
    } else {
        decode_text_data(bytes)?
    };
    let text = text.trim_end_matches('\0').trim().to_owned();
    (!text.is_empty()).then_some(text)
}

fn parse_year(text: &str) -> Option<i32> {
    let trimmed = text.trim();
    let digits: String = trimmed.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.len() >= 4 {
        digits[..4].parse().ok()
    } else {
        None
    }
}

fn parse_freeform(atom: &Atom<'_>) -> Option<Mp4Metadata> {
    let atoms = parse_atoms(atom.payload, 0).ok()?;
    let mean_atom = find_atom(&atoms, b"mean")?;
    let name_atom = find_atom(&atoms, b"name")?;
    let data_atom = find_atom(&atoms, b"data")?;
    let mean = mean_atom
        .payload
        .get(4..)
        .map(|bytes| decode(bytes, EncodingChoice::Auto))
        .unwrap_or_default();
    let name = name_atom
        .payload
        .get(4..)
        .map(|bytes| decode(bytes, EncodingChoice::Auto))
        .unwrap_or_default();
    if mean.trim_end_matches('\0') != META_MEAN || name.trim_end_matches('\0') != META_NAME {
        return None;
    }
    let bytes = data_atom.payload.get(8..)?;
    let mut metadata: Mp4Metadata = serde_json::from_slice(bytes).ok()?;
    metadata.sanitise();
    Some(metadata)
}

fn metadata_from_moov(moov_payload: &[u8]) -> Result<Mp4Metadata> {
    let moov_atoms = parse_atoms(moov_payload, 0)?;
    let Some(udta) = find_atom(&moov_atoms, b"udta") else {
        return Ok(Mp4Metadata::default());
    };
    let udta_atoms = parse_atoms(udta.payload, 0)?;
    let Some(meta) = find_atom(&udta_atoms, b"meta") else {
        return Ok(Mp4Metadata::default());
    };
    let meta_children = meta_atoms(meta.payload)?;
    let Some(ilst) = find_atom(&meta_children, b"ilst") else {
        return Ok(Mp4Metadata::default());
    };
    let ilst_atoms = parse_atoms(ilst.payload, 0)?;
    let mut standard = Mp4Metadata::default();
    let mut custom: Option<Mp4Metadata> = None;
    for atom in ilst_atoms {
        if kind_eq(&atom.kind, b"\xa9nam") {
            if let Some(title) = data_text(&atom) {
                standard.title = title;
            }
        } else if kind_eq(&atom.kind, b"\xa9ART") {
            if let Some(artist) = data_text(&atom) {
                standard.artist = artist;
            }
        } else if kind_eq(&atom.kind, b"\xa9day") {
            if let Some(day) = data_text(&atom) {
                standard.year = parse_year(&day);
            }
        } else if kind_eq(&atom.kind, b"----") {
            if let Some(parsed) = parse_freeform(&atom) {
                custom = Some(parsed);
            }
        }
    }
    if let Some(custom) = custom {
        if !custom.title.is_empty() {
            standard.title = custom.title;
        }
        if !custom.artist.is_empty() {
            standard.artist = custom.artist;
        }
        standard.key = custom.key;
        standard.bpm = custom.bpm;
        standard.language = custom.language;
        if custom.year.is_some() {
            standard.year = custom.year;
        }
        standard.creator = custom.creator;
        standard.audio_mode = custom.audio_mode;
    }
    standard.sanitise();
    Ok(standard)
}

fn time_box_us(payload: &[u8]) -> Option<u64> {
    if payload.len() < 4 {
        return None;
    }
    let version = payload[0];
    let (timescale, duration) = if version == 1 {
        if payload.len() < 32 {
            return None;
        }
        let timescale = u32::from_be_bytes([payload[20], payload[21], payload[22], payload[23]]);
        let duration = u64::from_be_bytes([
            payload[24],
            payload[25],
            payload[26],
            payload[27],
            payload[28],
            payload[29],
            payload[30],
            payload[31],
        ]);
        (timescale, duration)
    } else {
        if payload.len() < 20 {
            return None;
        }
        let timescale = u32::from_be_bytes([payload[12], payload[13], payload[14], payload[15]]);
        let duration =
            u32::from_be_bytes([payload[16], payload[17], payload[18], payload[19]]) as u64;
        (timescale, duration)
    };
    if timescale == 0 {
        return None;
    }
    Some((duration as u128 * 1_000_000u128 / timescale as u128) as u64)
}

fn track_kind(trak: &Atom<'_>) -> Option<[u8; 4]> {
    let atoms = parse_atoms(trak.payload, 0).ok()?;
    let mdia = find_atom(&atoms, b"mdia")?;
    let mdia_atoms = parse_atoms(mdia.payload, 0).ok()?;
    let hdlr = find_atom(&mdia_atoms, b"hdlr")?;
    if hdlr.payload.len() < 12 {
        return None;
    }
    Some([
        hdlr.payload[8],
        hdlr.payload[9],
        hdlr.payload[10],
        hdlr.payload[11],
    ])
}

fn track_duration_us(trak: &Atom<'_>) -> Option<u64> {
    let atoms = parse_atoms(trak.payload, 0).ok()?;
    let mdia = find_atom(&atoms, b"mdia")?;
    let mdia_atoms = parse_atoms(mdia.payload, 0).ok()?;
    let mdhd = find_atom(&mdia_atoms, b"mdhd")?;
    time_box_us(mdhd.payload)
}

fn container_has_kind(payload: &[u8], kind: &[u8; 4]) -> bool {
    parse_atoms(payload, 0)
        .map(|atoms| atoms.iter().any(|atom| kind_eq(&atom.kind, kind)))
        .unwrap_or(false)
}

/// Read metadata, duration and track kinds from MP4 bytes.
pub fn read_info(bytes: &[u8]) -> Result<Mp4Info> {
    let top = parse_atoms(bytes, 0).context("parsing MP4 boxes")?;
    let moov = find_atom(&top, b"moov").context("MP4 file has no moov box")?;
    let moov_atoms = parse_atoms(moov.payload, 0)?;
    let movie_duration = find_atom(&moov_atoms, b"mvhd")
        .and_then(|atom| time_box_us(atom.payload))
        .unwrap_or(0);
    let mut audio_tracks = 0usize;
    let mut video_tracks = 0usize;
    let mut audio_duration = 0u64;
    for atom in &moov_atoms {
        if !kind_eq(&atom.kind, b"trak") {
            continue;
        }
        match track_kind(atom) {
            Some(kind) if kind_eq(&kind, b"soun") => {
                audio_tracks += 1;
                if let Some(duration) = track_duration_us(atom) {
                    audio_duration = audio_duration.max(duration);
                }
            }
            Some(kind) if kind_eq(&kind, b"vide") => video_tracks += 1,
            _ => {}
        }
    }
    let duration_us = if audio_duration > 0 {
        audio_duration
    } else {
        movie_duration
    };
    Ok(Mp4Info {
        metadata: metadata_from_moov(moov.payload)?,
        duration_us,
        has_video: video_tracks > 0,
        audio_tracks,
        video_tracks,
    })
}

/// Read only the metadata from an MP4 file.
pub fn read_metadata(path: &Path) -> Result<Mp4Metadata> {
    let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    let info =
        read_info(&bytes).with_context(|| format!("reading MP4 metadata in {}", path.display()))?;
    Ok(info.metadata)
}

fn metadata_json(metadata: &Mp4Metadata) -> Result<Vec<u8>> {
    let mut value = serde_json::to_value(metadata)?;
    if let Some(object) = value.as_object_mut() {
        object.insert("version".to_owned(), serde_json::Value::from(1));
    }
    Ok(serde_json::to_vec(&value)?)
}

fn text_data_box(text: &str) -> Result<Vec<u8>> {
    let mut payload = Vec::with_capacity(8 + text.len());
    payload.extend_from_slice(&1u32.to_be_bytes());
    payload.extend_from_slice(&0u32.to_be_bytes());
    payload.extend_from_slice(text.as_bytes());
    make_box(b"data", &payload)
}

fn freeform_box(metadata: &Mp4Metadata) -> Result<Vec<u8>> {
    let mut mean_body = vec![0, 0, 0, 0];
    mean_body.extend_from_slice(META_MEAN.as_bytes());
    let mut name_body = vec![0, 0, 0, 0];
    name_body.extend_from_slice(META_NAME.as_bytes());
    let mut payload = Vec::new();
    payload.extend_from_slice(&make_box(b"mean", &mean_body)?);
    payload.extend_from_slice(&make_box(b"name", &name_body)?);
    let json = metadata_json(metadata)?;
    let mut data_body = Vec::with_capacity(8 + json.len());
    data_body.extend_from_slice(&1u32.to_be_bytes());
    data_body.extend_from_slice(&0u32.to_be_bytes());
    data_body.extend_from_slice(&json);
    payload.extend_from_slice(&make_box(b"data", &data_body)?);
    make_box(b"----", &payload)
}

fn is_our_freeform(atom: &Atom<'_>) -> bool {
    let Ok(atoms) = parse_atoms(atom.payload, 0) else {
        return false;
    };
    let mean = atoms
        .iter()
        .find(|item| kind_eq(&item.kind, b"mean"))
        .and_then(|item| item.payload.get(4..))
        .map(|bytes| decode(bytes, EncodingChoice::Auto))
        .unwrap_or_default();
    let name = atoms
        .iter()
        .find(|item| kind_eq(&item.kind, b"name"))
        .and_then(|item| item.payload.get(4..))
        .map(|bytes| decode(bytes, EncodingChoice::Auto))
        .unwrap_or_default();
    mean.trim_end_matches('\0') == META_MEAN && name.trim_end_matches('\0') == META_NAME
}

fn rewrite_ilst(payload: &[u8], metadata: &Mp4Metadata) -> Result<Vec<u8>> {
    let atoms = parse_atoms(payload, 0)?;
    let mut out = Vec::new();
    for atom in atoms {
        if kind_eq(&atom.kind, b"\xa9nam")
            || kind_eq(&atom.kind, b"\xa9ART")
            || kind_eq(&atom.kind, b"\xa9day")
            || (kind_eq(&atom.kind, b"----") && is_our_freeform(&atom))
        {
            continue;
        }
        out.extend_from_slice(atom.raw);
    }
    if !metadata.title.is_empty() {
        out.extend_from_slice(&make_box(b"\xa9nam", &text_data_box(&metadata.title)?)?);
    }
    if !metadata.artist.is_empty() {
        out.extend_from_slice(&make_box(b"\xa9ART", &text_data_box(&metadata.artist)?)?);
    }
    if let Some(year) = metadata.year {
        out.extend_from_slice(&make_box(b"\xa9day", &text_data_box(&year.to_string())?)?);
    }
    out.extend_from_slice(&freeform_box(metadata)?);
    Ok(out)
}

fn meta_prefix_len(payload: &[u8]) -> usize {
    if payload.len() >= 4 && payload[..4] == [0, 0, 0, 0] && parse_atoms(&payload[4..], 0).is_ok() {
        4
    } else {
        0
    }
}

fn rewrite_meta(payload: &[u8], metadata: &Mp4Metadata) -> Result<Vec<u8>> {
    let prefix_len = meta_prefix_len(payload);
    let mut out = Vec::new();
    out.extend_from_slice(&payload[..prefix_len]);
    let atoms = parse_atoms(&payload[prefix_len..], 0)?;
    let mut found = false;
    for atom in atoms {
        if kind_eq(&atom.kind, b"ilst") && !found {
            let ilst_payload = rewrite_ilst(atom.payload, metadata)?;
            out.extend_from_slice(&make_box(b"ilst", &ilst_payload)?);
            found = true;
        } else {
            out.extend_from_slice(atom.raw);
        }
    }
    if !found {
        let ilst_payload = rewrite_ilst(&[], metadata)?;
        out.extend_from_slice(&make_box(b"ilst", &ilst_payload)?);
    }
    Ok(out)
}

fn new_meta(metadata: &Mp4Metadata) -> Result<Vec<u8>> {
    let mut payload = vec![0, 0, 0, 0];
    let mut hdlr = Vec::with_capacity(25);
    hdlr.extend_from_slice(&[0, 0, 0, 0]);
    hdlr.extend_from_slice(&[0, 0, 0, 0]);
    hdlr.extend_from_slice(b"mdir");
    hdlr.extend_from_slice(b"appl");
    hdlr.extend_from_slice(&[0; 9]);
    payload.extend_from_slice(&make_box(b"hdlr", &hdlr)?);
    let ilst_payload = rewrite_ilst(&[], metadata)?;
    payload.extend_from_slice(&make_box(b"ilst", &ilst_payload)?);
    make_box(b"meta", &payload)
}

fn rewrite_udta(payload: &[u8], metadata: &Mp4Metadata) -> Result<Vec<u8>> {
    let atoms = parse_atoms(payload, 0)?;
    let mut out = Vec::new();
    let mut found = false;
    for atom in atoms {
        if kind_eq(&atom.kind, b"meta") && !found {
            let meta_payload = rewrite_meta(atom.payload, metadata)?;
            out.extend_from_slice(&make_box(b"meta", &meta_payload)?);
            found = true;
        } else {
            out.extend_from_slice(atom.raw);
        }
    }
    if !found {
        out.extend_from_slice(&new_meta(metadata)?);
    }
    Ok(out)
}

fn rewrite_moov(payload: &[u8], metadata: &Mp4Metadata) -> Result<Vec<u8>> {
    let atoms = parse_atoms(payload, 0)?;
    let mut out = Vec::new();
    let mut found = false;
    for atom in atoms {
        if kind_eq(&atom.kind, b"udta") && !found {
            let udta_payload = rewrite_udta(atom.payload, metadata)?;
            out.extend_from_slice(&make_box(b"udta", &udta_payload)?);
            found = true;
        } else {
            out.extend_from_slice(atom.raw);
        }
    }
    if !found {
        let udta_payload = rewrite_udta(&[], metadata)?;
        out.extend_from_slice(&make_box(b"udta", &udta_payload)?);
    }
    Ok(out)
}

/// Relative ranges of `stco` / `co64` entry tables inside a rebuilt moov
/// payload.
fn collect_offset_tables(
    payload: &[u8],
    base: usize,
    out: &mut Vec<(usize, usize, bool)>,
) -> Result<()> {
    for atom in parse_atoms(payload, base)? {
        let payload_start = atom.start + atom.header;
        if kind_eq(&atom.kind, b"trak")
            || kind_eq(&atom.kind, b"mdia")
            || kind_eq(&atom.kind, b"minf")
            || kind_eq(&atom.kind, b"stbl")
        {
            collect_offset_tables(atom.payload, payload_start, out)?;
        } else if kind_eq(&atom.kind, b"stco") {
            if atom.payload.len() < 8 {
                bail!("truncated MP4 stco box");
            }
            let count = u32::from_be_bytes([
                atom.payload[4],
                atom.payload[5],
                atom.payload[6],
                atom.payload[7],
            ]) as usize;
            if count > (atom.payload.len() - 8) / 4 {
                bail!("truncated MP4 stco table");
            }
            let start = payload_start + 8;
            out.push((start, count, false));
        } else if kind_eq(&atom.kind, b"co64") {
            if atom.payload.len() < 8 {
                bail!("truncated MP4 co64 box");
            }
            let count = u32::from_be_bytes([
                atom.payload[4],
                atom.payload[5],
                atom.payload[6],
                atom.payload[7],
            ]) as usize;
            if count > (atom.payload.len() - 8) / 8 {
                bail!("truncated MP4 co64 table");
            }
            let start = payload_start + 8;
            out.push((start, count, true));
        }
    }
    Ok(())
}

fn shift_chunk_offsets(moov_payload: &mut [u8], old_moov_end: u64, delta: i64) -> Result<()> {
    let mut tables = Vec::new();
    collect_offset_tables(moov_payload, 0, &mut tables)?;
    for (start, count, wide) in tables {
        if wide {
            for index in 0..count {
                let at = start + index * 8;
                let offset = u64::from_be_bytes([
                    moov_payload[at],
                    moov_payload[at + 1],
                    moov_payload[at + 2],
                    moov_payload[at + 3],
                    moov_payload[at + 4],
                    moov_payload[at + 5],
                    moov_payload[at + 6],
                    moov_payload[at + 7],
                ]);
                if offset >= old_moov_end {
                    let shifted = (offset as i128 + delta as i128).max(0) as u64;
                    moov_payload[at..at + 8].copy_from_slice(&shifted.to_be_bytes());
                }
            }
        } else {
            for index in 0..count {
                let at = start + index * 4;
                let offset = u32::from_be_bytes([
                    moov_payload[at],
                    moov_payload[at + 1],
                    moov_payload[at + 2],
                    moov_payload[at + 3],
                ]);
                if offset as u64 >= old_moov_end {
                    let shifted = offset as i64 + delta;
                    if shifted < 0 || shifted > u32::MAX as i64 {
                        bail!("MP4 chunk offset overflow");
                    }
                    moov_payload[at..at + 4].copy_from_slice(&(shifted as u32).to_be_bytes());
                }
            }
        }
    }
    Ok(())
}

/// Rewrite the metadata atoms in an MP4 byte stream, preserving every media
/// byte and correcting chunk offsets when `moov` moves.
pub fn write_metadata_bytes(original: &[u8], metadata: &Mp4Metadata) -> Result<Vec<u8>> {
    let mut metadata = metadata.clone();
    metadata.sanitise();
    let top = parse_atoms(original, 0).context("parsing MP4 boxes")?;
    let Some(moov_index) = top.iter().position(|atom| kind_eq(&atom.kind, b"moov")) else {
        bail!("MP4 file has no moov box");
    };
    let moov = top[moov_index];
    if container_has_kind(moov.payload, b"mvex") {
        bail!("fragmented MP4 metadata editing is not supported");
    }
    let old_moov_end = (moov.start + moov.raw.len()) as u64;
    let old_moov_size = moov.raw.len() as i64;
    let mut new_moov_payload = rewrite_moov(moov.payload, &metadata)?;
    let new_moov_size = new_moov_payload.len() as i64 + 8;
    let delta = new_moov_size - old_moov_size;
    if delta != 0 {
        shift_chunk_offsets(&mut new_moov_payload, old_moov_end, delta)?;
    }
    let new_moov = make_box(b"moov", &new_moov_payload)?;
    let mut out = Vec::with_capacity(original.len().saturating_add(delta.max(0) as usize));
    for (index, atom) in top.iter().enumerate() {
        if index == moov_index {
            out.extend_from_slice(&new_moov);
        } else {
            out.extend_from_slice(atom.raw);
        }
    }
    Ok(out)
}

/// Write updated metadata into `path`, atomically replacing the file.
pub fn save_metadata(path: &Path, metadata: &Mp4Metadata) -> Result<()> {
    let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    let updated = write_metadata_bytes(&bytes, metadata)
        .with_context(|| format!("writing MP4 metadata in {}", path.display()))?;
    crate::midi_write::write_atomic(path, &updated)
}

/// Read an MP4 song as an audio-only [`Song`] with metadata and no lyrics.
pub fn load_song(path: &Path) -> Result<Song> {
    let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    let info =
        read_info(&bytes).with_context(|| format!("reading MP4 metadata in {}", path.display()))?;
    let metadata = info.metadata;
    let duration_us = if info.duration_us == 0 {
        600_000_000
    } else {
        info.duration_us
    };
    let (media_stereo, vocal_right, vocal_auto) = metadata.audio_mode.layout();
    let non_empty = |value: String| (!value.is_empty()).then_some(value);
    let mut song_info = Vec::new();
    if let Some(creator) = &non_empty(metadata.creator.clone()) {
        song_info.push(format!("creator: {creator}"));
    }
    if let Some(year) = metadata.year {
        song_info.push(format!("year: {year}"));
    }
    song_info.push(if info.has_video {
        "audio: MP4".to_owned()
    } else {
        "audio: MP4 (audio only)".to_owned()
    });
    Ok(Song {
        format: SourceFormat::Mp4,
        title: non_empty(metadata.title.clone()),
        artist: non_empty(metadata.artist.clone()),
        key: non_empty(metadata.key.clone()),
        language: non_empty(metadata.language.clone()),
        info: song_info,
        tempo_map: TempoMap::new(DEFAULT_DIVISION),
        time_signatures: Vec::new(),
        ticks_per_quarter: DEFAULT_DIVISION,
        bpm: metadata.bpm,
        duration_us,
        track_count: 1,
        has_video: info.has_video,
        events: Vec::new(),
        lyric_lines: Vec::new(),
        chords: Vec::new(),
        vocal_channel: None,
        vocal_right,
        media_stereo,
        vocal_auto,
        year: metadata.year,
        creator: non_empty(metadata.creator),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn full_box(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
        let mut body = vec![0, 0, 0, 0];
        body.extend_from_slice(payload);
        make_box(kind, &body).unwrap()
    }

    fn mvhd(timescale: u32, duration: u32) -> Vec<u8> {
        let mut body = Vec::new();
        body.extend_from_slice(&[0, 0, 0, 0]); // creation
        body.extend_from_slice(&[0, 0, 0, 0]); // modification
        body.extend_from_slice(&timescale.to_be_bytes());
        body.extend_from_slice(&duration.to_be_bytes());
        body.extend_from_slice(&[0; 80]);
        full_box(b"mvhd", &body)
    }

    fn mdhd(timescale: u32, duration: u32) -> Vec<u8> {
        let mut body = Vec::new();
        body.extend_from_slice(&[0, 0, 0, 0]);
        body.extend_from_slice(&[0, 0, 0, 0]);
        body.extend_from_slice(&timescale.to_be_bytes());
        body.extend_from_slice(&duration.to_be_bytes());
        body.extend_from_slice(&[0; 4]);
        full_box(b"mdhd", &body)
    }

    fn hdlr(handler: &[u8; 4]) -> Vec<u8> {
        let mut body = Vec::new();
        body.extend_from_slice(&[0, 0, 0, 0]);
        body.extend_from_slice(&[0, 0, 0, 0]);
        body.extend_from_slice(handler);
        body.extend_from_slice(&[0; 12]);
        make_box(b"hdlr", &body).unwrap()
    }

    fn stco(offset: u32) -> Vec<u8> {
        let mut body = Vec::new();
        body.extend_from_slice(&1u32.to_be_bytes());
        body.extend_from_slice(&offset.to_be_bytes());
        full_box(b"stco", &body)
    }

    fn build_moov(chunk_offset: u32) -> Vec<u8> {
        let mut mdia_body = Vec::new();
        mdia_body.extend_from_slice(&mdhd(1000, 5000));
        mdia_body.extend_from_slice(&hdlr(b"soun"));
        let mut stbl_body = Vec::new();
        stbl_body.extend_from_slice(&stco(chunk_offset));
        let stbl = make_box(b"stbl", &stbl_body).unwrap();
        let minf = make_box(b"minf", &stbl).unwrap();
        mdia_body.extend_from_slice(&minf);
        let mdia = make_box(b"mdia", &mdia_body).unwrap();
        let trak = make_box(b"trak", &mdia).unwrap();
        let mut moov_body = Vec::new();
        moov_body.extend_from_slice(&mvhd(1000, 5000));
        moov_body.extend_from_slice(&trak);
        make_box(b"moov", &moov_body).unwrap()
    }

    /// Minimal non-fragmented MP4 with one audio track. `moov_first` chooses
    /// fast-start layout so the chunk offset adjusts when metadata grows.
    fn sample_mp4(moov_first: bool, _offset: u32) -> Vec<u8> {
        let ftyp = make_box(b"ftyp", b"isom\0\0\0\0isommp42").unwrap();
        let mdat = make_box(b"mdat", b"audio-data").unwrap();
        if moov_first {
            let probe = build_moov(0);
            let offset = (ftyp.len() + probe.len() + 8) as u32;
            let moov = build_moov(offset);
            let mut out = Vec::new();
            out.extend_from_slice(&ftyp);
            out.extend_from_slice(&moov);
            out.extend_from_slice(&mdat);
            out
        } else {
            let offset = (ftyp.len() + 8) as u32;
            let moov = build_moov(offset);
            let mut out = Vec::new();
            out.extend_from_slice(&ftyp);
            out.extend_from_slice(&mdat);
            out.extend_from_slice(&moov);
            out
        }
    }

    fn sample_metadata() -> Mp4Metadata {
        Mp4Metadata {
            title: "เพลงทดสอบ".to_owned(),
            artist: "นักร้อง".to_owned(),
            key: "Am".to_owned(),
            bpm: 128.0,
            language: "th".to_owned(),
            year: Some(2026),
            creator: "Tester".to_owned(),
            audio_mode: Mp4AudioMode::DualMonoLeft,
        }
    }

    #[test]
    fn writes_and_reads_metadata_preserving_mdat() {
        let mut original = sample_mp4(false, 0);
        // Fix the chunk offset to point into the mdat payload.
        let original_len = original.len();
        let metadata = sample_metadata();
        let updated = write_metadata_bytes(&original, &metadata).unwrap();
        let info = read_info(&updated).unwrap();
        assert_eq!(info.metadata, metadata);
        assert_eq!(info.duration_us, 5_000_000);
        assert_eq!(info.audio_tracks, 1);
        assert!(!info.has_video);
        // mdat payload is still present and untouched.
        let mdat = b"audio-data";
        assert!(updated.windows(mdat.len()).any(|window| window == mdat));
        assert!(updated.len() > original_len);
        // Rewriting the same metadata is stable in size.
        let again = write_metadata_bytes(&updated, &metadata).unwrap();
        assert_eq!(again.len(), updated.len());
        assert_eq!(read_info(&again).unwrap().metadata, metadata);
        original.clear();
    }

    #[test]
    fn moov_first_updates_stco_chunk_offsets() {
        let original = sample_mp4(true, 0);
        let info_before = read_info(&original).unwrap();
        assert_eq!(info_before.duration_us, 5_000_000);
        let offset_before = {
            let top = parse_atoms(&original, 0).unwrap();
            let moov = find_atom(&top, b"moov").unwrap();
            let mut tables = Vec::new();
            collect_offset_tables(moov.payload, 0, &mut tables).unwrap();
            assert_eq!(tables.len(), 1);
            let (start, _, wide) = tables[0];
            assert!(!wide);
            // `start` is relative to moov payload; locate the value there.
            u32::from_be_bytes([
                moov.payload[start],
                moov.payload[start + 1],
                moov.payload[start + 2],
                moov.payload[start + 3],
            ])
        };
        let updated = write_metadata_bytes(&original, &sample_metadata()).unwrap();
        let delta = updated.len() as i64 - original.len() as i64;
        assert_ne!(delta, 0);
        let top = parse_atoms(&updated, 0).unwrap();
        let moov = find_atom(&top, b"moov").unwrap();
        let mut tables = Vec::new();
        collect_offset_tables(moov.payload, 0, &mut tables).unwrap();
        let (start, _, wide) = tables[0];
        assert!(!wide);
        let offset_after = u32::from_be_bytes([
            moov.payload[start],
            moov.payload[start + 1],
            moov.payload[start + 2],
            moov.payload[start + 3],
        ]);
        assert_eq!(offset_after as i64, offset_before as i64 + delta);
    }

    #[test]
    fn reads_standard_itunes_tags_without_custom_metadata() {
        let mut ilst = Vec::new();
        ilst.extend_from_slice(
            &make_box(b"\xa9nam", &text_data_box("Standard Title").unwrap()).unwrap(),
        );
        ilst.extend_from_slice(
            &make_box(b"\xa9ART", &text_data_box("Standard Artist").unwrap()).unwrap(),
        );
        ilst.extend_from_slice(
            &make_box(b"\xa9day", &text_data_box("2024-05-01").unwrap()).unwrap(),
        );
        let ilst_box = make_box(b"ilst", &ilst).unwrap();
        let meta = {
            let mut payload = vec![0, 0, 0, 0];
            let mut hdlr_body = vec![0; 8];
            hdlr_body.extend_from_slice(b"mdir");
            hdlr_body.extend_from_slice(b"appl");
            hdlr_body.extend_from_slice(&[0; 9]);
            payload.extend_from_slice(&make_box(b"hdlr", &hdlr_body).unwrap());
            payload.extend_from_slice(&ilst_box);
            make_box(b"meta", &payload).unwrap()
        };
        let udta = make_box(b"udta", &meta).unwrap();
        let mut moov_body = Vec::new();
        moov_body.extend_from_slice(&mvhd(1000, 4000));
        moov_body.extend_from_slice(&udta);
        let moov = make_box(b"moov", &moov_body).unwrap();
        let ftyp = make_box(b"ftyp", b"isom\0\0\0\0isom").unwrap();
        let mut bytes = ftyp;
        bytes.extend_from_slice(&moov);
        let info = read_info(&bytes).unwrap();
        assert_eq!(info.metadata.title, "Standard Title");
        assert_eq!(info.metadata.artist, "Standard Artist");
        assert_eq!(info.metadata.year, Some(2024));
        assert_eq!(info.metadata.bpm, 120.0);
        assert_eq!(info.metadata.audio_mode, Mp4AudioMode::Auto);
    }

    #[test]
    fn load_song_maps_metadata_and_audio_mode() {
        let bytes = {
            let mut bytes = sample_mp4(false, 0);
            bytes = write_metadata_bytes(&bytes, &sample_metadata()).unwrap();
            bytes
        };
        let path =
            std::env::temp_dir().join(format!("dontreecrab-mp4-test-{}.mp4", std::process::id()));
        std::fs::write(&path, &bytes).unwrap();
        let song = load_song(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!(song.format, SourceFormat::Mp4);
        assert_eq!(song.title.as_deref(), Some("เพลงทดสอบ"));
        assert_eq!(song.artist.as_deref(), Some("นักร้อง"));
        assert_eq!(song.key.as_deref(), Some("Am"));
        assert_eq!(song.language.as_deref(), Some("th"));
        assert_eq!(song.bpm, 128.0);
        assert_eq!(song.year, Some(2026));
        assert_eq!(song.creator.as_deref(), Some("Tester"));
        assert_eq!(song.duration_us, 5_000_000);
        assert!(song.lyric_lines.is_empty());
        assert!(!song.media_stereo);
        assert!(!song.vocal_right);
        assert!(!song.vocal_auto);
    }

    #[test]
    fn metadata_sanitise_and_round_trip() {
        let mut metadata = sample_metadata();
        metadata.title = "  Title  ".to_owned();
        metadata.bpm = 9999.0;
        metadata.sanitise();
        assert_eq!(metadata.title, "Title");
        assert_eq!(metadata.bpm, 300.0);
        let json = serde_json::to_string(&metadata).unwrap();
        let back: Mp4Metadata = serde_json::from_str(&json).unwrap();
        assert_eq!(back, metadata);
        let partial: Mp4Metadata = serde_json::from_str(r#"{"title":"X","version":1}"#).unwrap();
        assert_eq!(partial.title, "X");
        assert_eq!(partial.bpm, 120.0);
        assert_eq!(partial.audio_mode, Mp4AudioMode::Auto);
    }
    fn ffmpeg_path() -> Option<std::path::PathBuf> {
        let mut candidates = Vec::new();
        if let Some(value) = std::env::var_os("DONTREECRAB_FFMPEG")
            && !value.is_empty()
        {
            candidates.push(std::path::PathBuf::from(value));
        }
        candidates.push(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/ffmpeg/ffmpeg.exe"),
        );
        if let Ok(cwd) = std::env::current_dir() {
            candidates.push(cwd.join("tools/ffmpeg/ffmpeg.exe"));
        }
        candidates.into_iter().find(|path| path.is_file())
    }

    #[test]
    fn ffmpeg_mp4_metadata_round_trip_keeps_media_and_stays_decodable() {
        let Some(ffmpeg) = ffmpeg_path() else {
            return;
        };
        let dir =
            std::env::temp_dir().join(format!("dontreecrab-mp4-roundtrip-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("sample.mp4");
        let generated = std::process::Command::new(&ffmpeg)
            .args([
                "-y",
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=0.6",
                "-c:a",
                "aac",
                "-b:a",
                "64k",
                "-metadata",
                "title=Ffmpeg Title",
                "-metadata",
                "artist=Ffmpeg Artist",
                "-metadata",
                "date=2021",
                "-movflags",
                "+faststart",
            ])
            .arg(&path)
            .status()
            .map(|status| status.success())
            .unwrap_or(false);
        if !generated {
            let _ = std::fs::remove_dir_all(&dir);
            return;
        }
        let original = std::fs::read(&path).unwrap();
        let top_before = parse_atoms(&original, 0).unwrap();
        let mdat_before = find_atom(&top_before, b"mdat").unwrap().raw.to_vec();
        let metadata = read_metadata(&path).unwrap();
        assert_eq!(metadata.title, "Ffmpeg Title");
        assert_eq!(metadata.artist, "Ffmpeg Artist");
        assert_eq!(metadata.year, Some(2021));
        assert_eq!(metadata.bpm, 120.0);
        assert_eq!(metadata.audio_mode, Mp4AudioMode::Auto);

        let mut updated_metadata = metadata;
        updated_metadata.title = "Edited Title".to_owned();
        updated_metadata.artist = "Edited Artist".to_owned();
        updated_metadata.key = "Am".to_owned();
        updated_metadata.bpm = 132.0;
        updated_metadata.language = "th".to_owned();
        updated_metadata.year = Some(2026);
        updated_metadata.creator = "Editor".to_owned();
        updated_metadata.audio_mode = Mp4AudioMode::DualMonoLeft;
        save_metadata(&path, &updated_metadata).unwrap();
        let saved = std::fs::read(&path).unwrap();
        let top_after = parse_atoms(&saved, 0).unwrap();
        let mdat_after = find_atom(&top_after, b"mdat").unwrap().raw.to_vec();
        assert_eq!(mdat_before, mdat_after, "media data changed");
        assert_eq!(read_metadata(&path).unwrap(), {
            let mut expected = updated_metadata;
            expected.sanitise();
            expected
        });
        let decodes = std::process::Command::new(&ffmpeg)
            .args(["-v", "error", "-i"])
            .arg(&path)
            .args(["-f", "null", "-"])
            .status()
            .map(|status| status.success())
            .unwrap_or(false);
        assert!(decodes, "edited MP4 no longer decodes");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
