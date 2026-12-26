//! CarbonKaraoke Bundle (`.cbk`) support.
//!
//! The `.cbk` format belongs to **CarbonKaraoke**
//! (<https://github.com/SEMET-GH/CarbonKaraoke>), which is freeware but not
//! open source. This is an independent Rust implementation written from the
//! `CbkFile` format description and the NCN2CBK converter source that the
//! format's author provided, and it is used with the author's permission. No
//! CarbonKaraoke or NCN2CBK code is included here.
//!
//! A `.cbk` file is a single-file wrapper around an NCN trio. The layout is:
//!
//! ```text
//! [4]  magic "CBK1"
//! [1]  format version (1)
//! [4]  metadata length (little-endian i32)
//! [M]  XOR-masked UTF-8 JSON metadata
//! [N]  XOR-masked Brotli payload:
//!      [mid_len][mid][lyr_len][lyr][cur_len][cur]
//! ```
//!
//! The XOR mask is an obfuscation layer, not encryption. The payload is
//! decompressed with bounded output so a damaged or hostile file cannot make
//! the player allocate an unbounded amount of memory.

use std::io::{Read, Write};
use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

/// Magic bytes at the start of every `.cbk`.
const MAGIC: &[u8; 4] = b"CBK1";
/// Format version this build reads and writes.
pub const FORMAT_VERSION: u8 = 1;
/// Repeating XOR mask used by the format.
const MASK: &[u8] = b"CarbonKaraoke#CBK1!2026";
/// The source format refuses metadata larger than this.
const MAX_METADATA: i32 = 1024 * 1024;
/// Each embedded NCN part is limited to this size.
const MAX_CHUNK: i32 = 50 * 1024 * 1024;
/// Upper bound for the decompressed payload (three 50 MB chunks plus lengths).
const MAX_DECOMPRESSED: usize = 3 * MAX_CHUNK as usize + 64;

/// Metadata stored in the readable CBK header.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CbkMetadata {
    /// Song code chosen by the packer, usually the file stem.
    pub code: String,
    pub title: String,
    pub artist: String,
    /// Musical key as written in the NCN `.lyr` header (for example `Cm`).
    pub tempo_key: String,
    /// Tempo in beats per minute.
    pub bpm: i32,
    /// Opening lyric text used by the packer for duplicate detection.
    pub lyric_preview: String,
    /// FNV-1a fingerprint of the first notes and BPM.
    pub midi_intro_hash: u64,
}

impl Default for CbkMetadata {
    fn default() -> Self {
        Self {
            code: String::new(),
            title: String::new(),
            artist: String::new(),
            tempo_key: String::new(),
            bpm: 120,
            lyric_preview: String::new(),
            midi_intro_hash: 0,
        }
    }
}

/// The three raw NCN parts stored inside a CBK.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CbkBundle {
    pub metadata: CbkMetadata,
    pub mid: Vec<u8>,
    pub lyr: Vec<u8>,
    pub cur: Vec<u8>,
}

/// Read only the metadata header. This does not decompress the payload, so it
/// is suitable for fast library scans.
pub fn read_metadata(path: &Path) -> Result<CbkMetadata> {
    let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    read_metadata_from_bytes(&bytes)
}

/// Read the metadata header from an in-memory file.
pub fn read_metadata_from_bytes(bytes: &[u8]) -> Result<CbkMetadata> {
    let (metadata, _payload) = split_header(bytes)?;
    Ok(metadata)
}

/// Read and decompress a full bundle.
pub fn unpack(path: &Path) -> Result<CbkBundle> {
    let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    unpack_from_bytes(&bytes)
}

/// Read and decompress a full bundle from memory.
pub fn unpack_from_bytes(bytes: &[u8]) -> Result<CbkBundle> {
    let (metadata, payload) = split_header(bytes)?;
    let mut masked = payload.to_vec();
    xor_in_place(&mut masked);
    let raw = decompress_bounded(&masked)?;

    let mut position = 0usize;
    let mid = read_chunk(&raw, &mut position, "MID")?;
    let lyr = read_chunk(&raw, &mut position, "LYR")?;
    let cur = read_chunk(&raw, &mut position, "CUR")?;
    Ok(CbkBundle {
        metadata,
        mid,
        lyr,
        cur,
    })
}

/// Write a bundle, replacing `path` through a temporary file.
pub fn pack(path: &Path, metadata: &CbkMetadata, mid: &[u8], lyr: &[u8], cur: &[u8]) -> Result<()> {
    let bytes = pack_to_bytes(metadata, mid, lyr, cur)?;
    crate::midi_write::write_atomic(path, &bytes)
}

/// Build the complete `.cbk` byte stream.
pub fn pack_to_bytes(
    metadata: &CbkMetadata,
    mid: &[u8],
    lyr: &[u8],
    cur: &[u8],
) -> Result<Vec<u8>> {
    for (label, part) in [("MID", mid), ("LYR", lyr), ("CUR", cur)] {
        if part.len() > MAX_CHUNK as usize {
            bail!(
                "{label} is too large for a .cbk file ({} bytes)",
                part.len()
            );
        }
    }

    let mut metadata_bytes =
        serde_json::to_vec(metadata).context("serialising the .cbk metadata")?;
    if metadata_bytes.len() > MAX_METADATA as usize {
        bail!(
            "the .cbk metadata is too large ({} bytes)",
            metadata_bytes.len()
        );
    }
    xor_in_place(&mut metadata_bytes);

    let mut raw =
        Vec::with_capacity(mid.len() + lyr.len() + cur.len() + std::mem::size_of::<i32>() * 3);
    for part in [mid, lyr, cur] {
        raw.extend_from_slice(&(part.len() as i32).to_le_bytes());
        raw.extend_from_slice(part);
    }

    let mut compressed = Vec::new();
    {
        let mut writer = brotli::CompressorWriter::new(&mut compressed, 4096, 11, 22);
        writer
            .write_all(&raw)
            .context("compressing the .cbk payload")?;
        writer.flush().context("finishing the .cbk payload")?;
    }
    xor_in_place(&mut compressed);

    let mut out = Vec::with_capacity(9 + metadata_bytes.len() + compressed.len());
    out.extend_from_slice(MAGIC);
    out.push(FORMAT_VERSION);
    out.extend_from_slice(&(metadata_bytes.len() as i32).to_le_bytes());
    out.extend_from_slice(&metadata_bytes);
    out.extend_from_slice(&compressed);
    Ok(out)
}

/// Validate the header and return the metadata plus the still-masked payload.
fn split_header(bytes: &[u8]) -> Result<(CbkMetadata, &[u8])> {
    if bytes.len() < 9 {
        bail!("the .cbk file is too short");
    }
    if &bytes[..4] != MAGIC {
        bail!("not a .cbk file (magic header does not match)");
    }
    let version = bytes[4];
    if version != FORMAT_VERSION {
        bail!("unsupported .cbk version {version} (this build reads {FORMAT_VERSION})");
    }
    let meta_len = i32::from_le_bytes([bytes[5], bytes[6], bytes[7], bytes[8]]);
    if meta_len <= 0 || meta_len > MAX_METADATA {
        bail!("invalid .cbk metadata length ({meta_len} bytes)");
    }
    let meta_end = 9usize
        .checked_add(meta_len as usize)
        .context("invalid .cbk metadata length")?;
    if meta_end > bytes.len() {
        bail!("the .cbk file is truncated inside its metadata");
    }

    let mut meta = bytes[9..meta_end].to_vec();
    xor_in_place(&mut meta);
    let metadata = serde_json::from_slice(&meta).context("reading the .cbk metadata JSON")?;
    let payload = &bytes[meta_end..];
    if payload.is_empty() {
        bail!("the .cbk file has no payload");
    }
    Ok((metadata, payload))
}

fn decompress_bounded(compressed: &[u8]) -> Result<Vec<u8>> {
    let mut reader = brotli::Decompressor::new(compressed, 4096);
    let mut out = Vec::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = reader
            .read(&mut buffer)
            .context("decompressing the .cbk payload")?;
        if read == 0 {
            break;
        }
        if out.len() + read > MAX_DECOMPRESSED {
            bail!("the .cbk payload expands beyond the supported size");
        }
        out.extend_from_slice(&buffer[..read]);
    }
    Ok(out)
}

fn read_chunk(raw: &[u8], position: &mut usize, label: &str) -> Result<Vec<u8>> {
    let start = *position;
    let end = start
        .checked_add(std::mem::size_of::<i32>())
        .filter(|end| *end <= raw.len())
        .with_context(|| format!("the .cbk {label} length is missing"))?;
    let len = i32::from_le_bytes(raw[start..end].try_into().unwrap());
    if len < 0 || len > MAX_CHUNK {
        bail!("invalid {label} length in the .cbk file ({len} bytes)");
    }
    let data_start = end;
    let data_end = data_start
        .checked_add(len as usize)
        .filter(|end| *end <= raw.len())
        .with_context(|| format!("the .cbk {label} data is truncated"))?;
    *position = data_end;
    Ok(raw[data_start..data_end].to_vec())
}

fn xor_in_place(data: &mut [u8]) {
    for (index, byte) in data.iter_mut().enumerate() {
        *byte ^= MASK[index % MASK.len()];
    }
}

/// Extension and prefix folder used by the converter.
pub const CBK_EXTENSION: &str = "cbk";
pub const CBK_PREFIX: &str = "CBK";

/// Result of writing one `.cbk` file.
#[derive(Debug, Clone)]
pub struct CbkPackResult {
    pub output: std::path::PathBuf,
    pub bytes: u64,
    pub metadata: CbkMetadata,
}

/// Destination of one source song under a base folder, mirroring MKC.
pub fn output_path(source: &Path, output_root: &Path) -> std::path::PathBuf {
    crate::mkc::output_path_for(source, output_root, CBK_PREFIX, CBK_EXTENSION)
}

/// Convert an NCN `.mid` (with its `.lyr`/`.cur` companions) to a `.cbk`.
pub fn pack_ncn(
    source: &Path,
    output: &Path,
    overwrite: bool,
    options: &crate::LoadOptions,
) -> Result<CbkPackResult> {
    if output.exists() && !overwrite {
        bail!("{} already exists", output.display());
    }
    let song = crate::load(source, options)
        .with_context(|| format!("reading karaoke song {}", source.display()))?;
    if song.format != crate::model::SourceFormat::Ncn {
        bail!(
            "{} is not an NCN song; CBK output currently accepts NCN and CBK sources",
            source.display()
        );
    }
    let (lyric_path, cursor_path) = crate::ncn::locate(source, options).ok_or_else(|| {
        anyhow::anyhow!(
            "could not find the .lyr/.cur companions of {}",
            source.display()
        )
    })?;
    let mid = std::fs::read(source).with_context(|| format!("reading {}", source.display()))?;
    let lyr =
        std::fs::read(&lyric_path).with_context(|| format!("reading {}", lyric_path.display()))?;
    let cur = std::fs::read(&cursor_path)
        .with_context(|| format!("reading {}", cursor_path.display()))?;
    let mut metadata = metadata_from_song(&song, source);
    if let Some(stem) = output.file_stem() {
        metadata.code = stem.to_string_lossy().into_owned();
    }
    pack(output, &metadata, &mid, &lyr, &cur)?;
    let bytes = std::fs::metadata(output)?.len();
    Ok(CbkPackResult {
        output: output.to_path_buf(),
        bytes,
        metadata,
    })
}

/// Copy a `.cbk` to another path, preserving its MIDI/LYR/CUR payload.
pub fn repack_cbk(source: &Path, output: &Path, overwrite: bool) -> Result<CbkPackResult> {
    if output.exists() && !overwrite {
        bail!("{} already exists", output.display());
    }
    let bundle = unpack(source).with_context(|| format!("reading {}", source.display()))?;
    let mut metadata = bundle.metadata.clone();
    if let Some(stem) = output.file_stem() {
        metadata.code = stem.to_string_lossy().into_owned();
    }
    pack(output, &metadata, &bundle.mid, &bundle.lyr, &bundle.cur)?;
    let bytes = std::fs::metadata(output)?.len();
    Ok(CbkPackResult {
        output: output.to_path_buf(),
        bytes,
        metadata,
    })
}

/// Convert a supported source to `.cbk`. NCN and CBK keep their original
/// MIDI/LYR/CUR bytes; other MIDI-based formats get generated NCN lyric and
/// cursor streams from the parsed song.
pub fn pack_supported(
    source: &Path,
    output: &Path,
    overwrite: bool,
    options: &crate::LoadOptions,
) -> Result<CbkPackResult> {
    let song = crate::load(source, options)
        .with_context(|| format!("reading karaoke song {}", source.display()))?;
    match song.format {
        crate::model::SourceFormat::Ncn => pack_ncn(source, output, overwrite, options),
        crate::model::SourceFormat::Cbk => repack_cbk(source, output, overwrite),
        crate::model::SourceFormat::Mp3 | crate::model::SourceFormat::Mp4 => bail!(
            "MP3/MP4 sources have no MIDI timeline and cannot become CBK: {}",
            source.display()
        ),
        _ => pack_generated(source, output, overwrite, &song),
    }
}

/// Build a CBK from a song that is not already an NCN trio. The MIDI payload is
/// taken from the source container and the LYR/CUR streams are generated from
/// the parsed lyric lines and syllable timings.
pub fn pack_generated(
    source: &Path,
    output: &Path,
    overwrite: bool,
    song: &crate::model::Song,
) -> Result<CbkPackResult> {
    if output.exists() && !overwrite {
        bail!("{} already exists", output.display());
    }
    let mid = midi_bytes_for(source, song)?;
    let (lyr, cur) = generated_ncn_parts(song, source);
    let mut metadata = metadata_from_song(song, source);
    if let Some(stem) = output.file_stem() {
        metadata.code = stem.to_string_lossy().into_owned();
    }
    pack(output, &metadata, &mid, &lyr, &cur)?;
    let bytes = std::fs::metadata(output)?.len();
    Ok(CbkPackResult {
        output: output.to_path_buf(),
        bytes,
        metadata,
    })
}

/// Raw SMF bytes for a loaded source, including MIDI embedded in MKC/MKG.
fn midi_bytes_for(source: &Path, song: &crate::model::Song) -> Result<Vec<u8>> {
    match song.format {
        crate::model::SourceFormat::Ncn
        | crate::model::SourceFormat::Kar
        | crate::model::SourceFormat::Kmid
        | crate::model::SourceFormat::Midi => {
            std::fs::read(source).with_context(|| format!("reading {}", source.display()))
        }
        crate::model::SourceFormat::Mkc => {
            let package = crate::mkc::read_package(source)
                .with_context(|| format!("reading {}", source.display()))?;
            Ok(package.midi()?.to_vec())
        }
        crate::model::SourceFormat::Mkg => {
            let package = crate::mkg::read_package(source)
                .with_context(|| format!("reading {}", source.display()))?;
            Ok(package.midi()?.to_vec())
        }
        crate::model::SourceFormat::Gtmid => {
            let package = crate::gtmid::read_package(source)
                .with_context(|| format!("reading {}", source.display()))?;
            Ok(package.midi()?.to_vec())
        }
        crate::model::SourceFormat::Cbk => {
            let bundle = unpack(source).with_context(|| format!("reading {}", source.display()))?;
            Ok(bundle.mid)
        }
        crate::model::SourceFormat::Mp3 | crate::model::SourceFormat::Mp4 => {
            bail!("Audio-only sources have no MIDI timeline and cannot become CBK")
        }
    }
}

/// Generate UTF-8 NCN `.lyr` bytes and its little-endian cursor stream.
fn generated_ncn_parts(song: &crate::model::Song, source: &Path) -> (Vec<u8>, Vec<u8>) {
    let fallback = source
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default();
    let title = sanitize_header(song.title.as_deref().unwrap_or(&fallback));
    let artist = sanitize_header(song.artist.as_deref().unwrap_or(""));
    let key = sanitize_header(song.key.as_deref().unwrap_or(""));

    let mut lyr = String::new();
    lyr.push_str(&title);
    lyr.push_str("\r\n");
    lyr.push_str(&artist);
    lyr.push_str("\r\n");
    lyr.push_str(&key);
    lyr.push_str("\r\n\r\n");

    let scale = (song.ticks_per_quarter as u64 / 24).max(1);
    let mut values: Vec<u16> = Vec::new();
    values.push(0); // leading display separator

    if song.lyric_lines.is_empty() {
        // Keep the five-line NCN header valid even for an instrumental MIDI.
        lyr.push_str("\r\n");
        values.push(0);
    } else {
        for line in &song.lyric_lines {
            lyr.push_str(&line.text);
            lyr.push_str("\r\n");
            let times = char_times(line);
            let mut last = line.start_us;
            for time in times {
                last = time;
                values.push(tick_value(song, time, scale));
            }
            values.push(tick_value(song, line.end_us.max(last), scale));
        }
    }
    values.push(0xFFFF);

    let mut cur = Vec::with_capacity(values.len() * 2);
    for value in values {
        cur.extend_from_slice(&value.to_le_bytes());
    }
    (lyr.into_bytes(), cur)
}

fn sanitize_header(text: &str) -> String {
    text.replace(['\r', '\n'], " ").trim().to_owned()
}

fn char_times(line: &crate::model::LyricLine) -> Vec<u64> {
    let count = line.text.chars().count();
    if count == 0 {
        return Vec::new();
    }
    let mut times = Vec::with_capacity(count);
    for syllable in &line.syllables {
        let chars = syllable.text.chars().count().max(1);
        for _ in 0..chars {
            times.push(syllable.start_us);
        }
    }
    if times.is_empty() {
        let span = line.end_us.saturating_sub(line.start_us);
        for index in 0..count {
            times.push(line.start_us + span * index as u64 / count as u64);
        }
    } else if times.len() < count {
        let last = *times.last().unwrap();
        times.resize(count, last);
    }
    times.truncate(count);
    times
}

fn tick_value(song: &crate::model::Song, at_us: u64, scale: u64) -> u16 {
    let tick = song.tempo_map.us_to_tick(at_us);
    (tick / scale).min(0xFFFE) as u16
}

fn metadata_from_song(song: &crate::model::Song, source: &Path) -> CbkMetadata {
    let preview = song
        .lyric_lines
        .iter()
        .map(|line| line.text.trim())
        .find(|text| !text.is_empty())
        .unwrap_or("")
        .chars()
        .take(80)
        .collect();
    CbkMetadata {
        code: source
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default(),
        title: song.title.clone().unwrap_or_default(),
        artist: song.artist.clone().unwrap_or_default(),
        tempo_key: song.key.clone().unwrap_or_default(),
        bpm: song.bpm.round().clamp(1.0, 1000.0) as i32,
        lyric_preview: preview,
        midi_intro_hash: 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_metadata() -> CbkMetadata {
        CbkMetadata {
            code: "A00001".to_owned(),
            title: "ทดสอบ".to_owned(),
            artist: "ศิลปิน".to_owned(),
            tempo_key: "Cm".to_owned(),
            bpm: 135,
            lyric_preview: "เนื้อเพลง".to_owned(),
            midi_intro_hash: 0x1234_5678_9abc_def0,
        }
    }

    #[test]
    fn packs_and_unpacks_all_three_parts() {
        let mid = b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x00\x60".to_vec();
        let lyr = "ชื่อเพลง\nศิลปิน\nC\n.\nเนื้อเพลง".as_bytes().to_vec();
        let cur = vec![0u8, 0, 1, 0, 2, 0, 255, 255];
        let metadata = sample_metadata();

        let bytes = pack_to_bytes(&metadata, &mid, &lyr, &cur).unwrap();
        assert_eq!(&bytes[..4], MAGIC);
        assert_eq!(read_metadata_from_bytes(&bytes).unwrap(), metadata);

        let bundle = unpack_from_bytes(&bytes).unwrap();
        assert_eq!(bundle.metadata, metadata);
        assert_eq!(bundle.mid, mid);
        assert_eq!(bundle.lyr, lyr);
        assert_eq!(bundle.cur, cur);
    }

    #[test]
    fn repacking_an_edited_midi_keeps_the_lyrics_and_cursor() {
        let mid = minimal_midi();
        let lyr = b"Test Song\nArtist\nC\n\nHello\n".to_vec();
        let cur = vec![0xFF, 0xFF];
        let edited = crate::midi_write::edit_bytes(
            &mid,
            &crate::midi_write::SmfEdits {
                transpose: 12,
                ..Default::default()
            },
        )
        .unwrap();
        assert_ne!(edited, mid);

        let bytes = pack_to_bytes(&sample_metadata(), &edited, &lyr, &cur).unwrap();
        let bundle = unpack_from_bytes(&bytes).unwrap();
        assert_eq!(bundle.mid, edited);
        assert_eq!(bundle.lyr, lyr);
        assert_eq!(bundle.cur, cur);
    }

    #[test]
    fn rejects_a_foreign_or_truncated_file() {
        assert!(unpack_from_bytes(b"not a cbk").is_err());

        let metadata = sample_metadata();
        let bytes = pack_to_bytes(&metadata, b"mid", b"lyr", b"cur").unwrap();
        assert!(unpack_from_bytes(&bytes[..bytes.len() - 1]).is_err());

        let mut wrong_version = bytes.clone();
        wrong_version[4] = 2;
        assert!(unpack_from_bytes(&wrong_version).is_err());
    }

    fn minimal_midi() -> Vec<u8> {
        let track: &[u8] = &[
            0x00, 0xFF, 0x51, 0x03, 0x07, 0xA1, 0x20, 0x00, 0x90, 0x3C, 0x64, 0x83, 0x60, 0x80,
            0x3C, 0x00, 0x00, 0xFF, 0x2F, 0x00,
        ];
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"MThd");
        bytes.extend_from_slice(&6u32.to_be_bytes());
        bytes.extend_from_slice(&0u16.to_be_bytes());
        bytes.extend_from_slice(&1u16.to_be_bytes());
        bytes.extend_from_slice(&384u16.to_be_bytes());
        bytes.extend_from_slice(b"MTrk");
        bytes.extend_from_slice(&(track.len() as u32).to_be_bytes());
        bytes.extend_from_slice(track);
        bytes
    }

    #[test]
    fn ncn_to_cbk_preserves_the_original_parts() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("dontreecrab-cbk-ncn-{unique}"));
        let song_dir = root.join("NCN").join("Song").join("1");
        std::fs::create_dir_all(&song_dir).unwrap();
        let mid = song_dir.join("1001.mid");
        let mid_bytes = minimal_midi();
        std::fs::write(&mid, &mid_bytes).unwrap();
        std::fs::create_dir_all(root.join("NCN").join("Lyrics").join("1")).unwrap();
        let lyr = b"Test Song\nArtist\nC\n\nHello\n".to_vec();
        std::fs::write(
            root.join("NCN").join("Lyrics").join("1").join("1001.lyr"),
            &lyr,
        )
        .unwrap();
        std::fs::create_dir_all(root.join("NCN").join("Cursor").join("1")).unwrap();
        let cur = vec![0u8, 0, 1, 0, 2, 0, 255, 255];
        std::fs::write(
            root.join("NCN").join("Cursor").join("1").join("1001.cur"),
            &cur,
        )
        .unwrap();

        let output = root.join("CBK").join("1001.cbk");
        let result = pack_ncn(&mid, &output, true, &crate::LoadOptions::default()).unwrap();
        assert_eq!(result.metadata.title, "Test Song");
        let bundle = unpack(&output).unwrap();
        assert_eq!(bundle.mid, mid_bytes);
        assert_eq!(bundle.lyr, lyr);
        assert_eq!(bundle.cur, cur);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn cbk_repack_keeps_the_payload_and_prefix_layout() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("dontreecrab-cbk-repack-{unique}"));
        std::fs::create_dir_all(root.join("CBK")).unwrap();
        let source = root.join("CBK").join("OLD.cbk");
        let mid = minimal_midi();
        let lyr = b"Song\nArtist\nC\n\nHello\n".to_vec();
        let cur = vec![255u8, 255];
        let metadata = sample_metadata();
        pack(&source, &metadata, &mid, &lyr, &cur).unwrap();

        let output = root.join("CBK").join("NEW.cbk");
        repack_cbk(&source, &output, true).unwrap();
        let bundle = unpack(&output).unwrap();
        assert_eq!(bundle.mid, mid);
        assert_eq!(bundle.lyr, lyr);
        assert_eq!(bundle.cur, cur);
        assert_eq!(bundle.metadata.code, "NEW");

        assert_eq!(
            output_path(&source, &root),
            root.join("CBK").join("OLD.cbk")
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn generated_cbk_from_a_lyric_midi_loads_back() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("dontreecrab-cbk-gen-{unique}"));
        std::fs::create_dir_all(&root).unwrap();
        let source = root.join("lyric.mid");
        let mut midi = b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x01\x80".to_vec();
        let mut track = Vec::new();
        track.extend_from_slice(&[0x00, 0xFF, 0x51, 0x03, 0x07, 0xA1, 0x20]);
        track.extend_from_slice(&[0x00, 0xFF, 0x05, 0x05]);
        track.extend_from_slice(b"Hello");
        track.extend_from_slice(&[0x00, 0x90, 0x3C, 0x64]);
        track.extend_from_slice(&[0x83, 0x60, 0x80, 0x3C, 0x00]);
        track.extend_from_slice(&[0x00, 0xFF, 0x2F, 0x00]);
        midi.extend_from_slice(b"MTrk");
        midi.extend_from_slice(&(track.len() as u32).to_be_bytes());
        midi.extend_from_slice(&track);
        std::fs::write(&source, &midi).unwrap();

        let output = root.join("CBK").join("lyric.cbk");
        pack_supported(&source, &output, true, &crate::LoadOptions::default()).unwrap();
        let bundle = unpack(&output).unwrap();
        assert!(String::from_utf8_lossy(&bundle.lyr).contains("Hello"));
        assert!(bundle.cur.len() > 2);

        let song = crate::load(&output, &crate::LoadOptions::default()).unwrap();
        assert_eq!(song.format, crate::model::SourceFormat::Cbk);
        assert!(
            song.lyric_lines
                .iter()
                .any(|line| line.text.trim() == "Hello")
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn loads_as_a_song_through_the_normal_loader() {
        use crate::model::SourceFormat;

        let path =
            std::env::temp_dir().join(format!("dontreecrab-cbk-load-{}.cbk", std::process::id()));
        let mid = minimal_midi();
        let lyr = b"Test Song\nArtist\nC\n\nHello\n".to_vec();
        let cur = vec![0xFF, 0xFF];
        let metadata = CbkMetadata {
            code: "TEST01".to_owned(),
            title: "Test Song".to_owned(),
            artist: "Artist".to_owned(),
            tempo_key: "C".to_owned(),
            bpm: 120,
            lyric_preview: "Hello".to_owned(),
            midi_intro_hash: 0,
        };
        pack(&path, &metadata, &mid, &lyr, &cur).unwrap();

        let song = crate::load(&path, &crate::LoadOptions::default()).unwrap();
        assert_eq!(song.format, SourceFormat::Cbk);
        assert_eq!(song.title.as_deref(), Some("Test Song"));
        assert_eq!(song.artist.as_deref(), Some("Artist"));
        assert_eq!(song.key.as_deref(), Some("C"));
        assert!(!song.lyric_lines.is_empty());

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn rejects_bad_metadata_lengths() {
        let mut bytes = vec![b'C', b'B', b'K', b'1', 1];
        bytes.extend_from_slice(&0i32.to_le_bytes());
        assert!(read_metadata_from_bytes(&bytes).is_err());

        let mut bytes = vec![b'C', b'B', b'K', b'1', 1];
        bytes.extend_from_slice(&(MAX_METADATA + 1).to_le_bytes());
        assert!(read_metadata_from_bytes(&bytes).is_err());
    }
}
