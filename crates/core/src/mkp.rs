//! MKP (Midi Karaoke Pack) version 1.
//!
//! A `.mkp` file is a standard ZIP archive holding many karaoke songs in one
//! file. The layout is:
//!
//! ```text
//! mimetype      application/vnd.dontreecrab.mkp+zip   (stored, first entry)
//! manifest.json UTF-8 JSON metadata and song file list
//! songs/...     original song files grouped per song
//! ```
//!
//! Supported song formats are the MIDI-based families: NCN (`.mid` + `.lyr` +
//! `.cur`), KMID, MIDI, KAR, MKC, CBK, MKG and GTMID. Audio-only MP3/MP4 are
//! intentionally not part of MKP. The archive has no encryption or DRM and can
//! be inspected with any ZIP tool. Readers support ZIP64, and extraction reads
//! only the selected entries from disk instead of loading the whole pack into
//! memory.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, bail};
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use flate2::{Compression, Crc};
use serde::{Deserialize, Serialize};

pub const MKP_EXTENSION: &str = "mkp";
pub const MKP_MIME: &str = "application/vnd.dontreecrab.mkp+zip";
pub const MKP_FORMAT: &str = "MKP";
pub const MKP_VERSION: u32 = 1;
pub const MANIFEST_ENTRY: &str = "manifest.json";
/// Song formats allowed inside an MKP archive.
pub const SUPPORTED_FORMATS: [&str; 8] =
    ["ncn", "kmid", "midi", "kar", "mkc", "cbk", "mkg", "gtmid"];

const LOCAL_HEADER: u32 = 0x0403_4b50;
const CENTRAL_HEADER: u32 = 0x0201_4b50;
const END_OF_CENTRAL: u32 = 0x0605_4b50;
const ZIP64_EOCD: u32 = 0x0606_4b50;
const ZIP64_LOCATOR: u32 = 0x0706_4b50;
const ZIP_FLAG_UTF8: u16 = 0x0800;
const ZIP_METHOD_STORE: u16 = 0;
const ZIP_METHOD_DEFLATE: u16 = 8;
const ZIP64_LIMIT: u64 = u32::MAX as u64;
const SMALL_ENTRY_LIMIT: u64 = 64 * 1024 * 1024;
// Large packs hold tens of thousands of songs; 76k songs produce a ~52 MB
// pretty-printed manifest. Keep a cap for corrupt/malicious archives, but
// leave room for multi-gigabyte libraries.
const MAX_MANIFEST_BYTES: u64 = 256 * 1024 * 1024;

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
            format: MKP_FORMAT.to_owned(),
            version: MKP_VERSION,
            songs: Vec::new(),
        }
    }
}

impl MkpManifest {
    /// Validates the manifest identity and every referenced archive path.
    pub fn validate(&self) -> Result<()> {
        if self.format != MKP_FORMAT {
            bail!("not an MKP manifest");
        }
        if self.version == 0 || self.version > MKP_VERSION {
            bail!(
                "MKP version {} is not supported by this reader (up to {})",
                self.version,
                MKP_VERSION
            );
        }
        let mut songs = HashSet::new();
        let mut entries = HashSet::new();
        for song in &self.songs {
            let code = song.code.trim();
            if code.is_empty() {
                bail!("MKP song has an empty code");
            }
            if !SUPPORTED_FORMATS.contains(&song.format.as_str()) {
                bail!("unsupported MKP song format: {}", song.format);
            }
            if !songs.insert((code.to_lowercase(), song.format.clone())) {
                bail!("duplicate song {code} ({}) in MKP manifest", song.format);
            }
            if song.files.is_empty() {
                bail!("MKP song {code} has no files");
            }
            for name in &song.files {
                validate_entry_path(name)?;
                if !entries.insert(name.clone()) {
                    bail!("archive entry {name} is referenced more than once");
                }
            }
        }
        Ok(())
    }
}

/// Rejects absolute, parent-relative or non-canonical archive paths.
pub fn validate_entry_path(name: &str) -> Result<()> {
    if name.is_empty()
        || name.starts_with('/')
        || name.ends_with('/')
        || name.contains('\\')
        || name.contains(':')
        || name.contains('\0')
    {
        bail!("unsafe archive entry path: {name}");
    }
    let path = Path::new(name);
    let mut parts = 0usize;
    for component in path.components() {
        match component {
            Component::Normal(_) => parts += 1,
            _ => bail!("unsafe archive entry path: {name}"),
        }
    }
    if parts == 0 || path.to_string_lossy().replace('\\', "/") != name {
        bail!("non-canonical archive entry path: {name}");
    }
    Ok(())
}

#[derive(Debug, Clone)]
struct ZipEntry {
    method: u16,
    crc: u32,
    compressed_size: u64,
    uncompressed_size: u64,
    local_offset: u64,
}

/// An opened MKP archive. Keeps the file handle and central-directory index so
/// selected entries can be streamed out one at a time.
pub struct MkpArchive {
    file: File,
    entries: BTreeMap<String, ZipEntry>,
    manifest: MkpManifest,
}

impl MkpArchive {
    /// Opens and validates an MKP package, reading only its ZIP directory,
    /// `mimetype` and `manifest.json`.
    pub fn open(path: &Path) -> Result<Self> {
        let mut file = File::open(path).with_context(|| format!("opening {}", path.display()))?;
        let entries = read_zip_central(&mut file)
            .with_context(|| format!("reading MKP archive {}", path.display()))?;
        let mimetype = read_entry_bytes_limited(&mut file, &entries, "mimetype", 1024)
            .context("reading MKP mimetype")?;
        if mimetype != MKP_MIME.as_bytes() {
            bail!(
                "{} is not an MKP (Midi Karaoke Pack) archive",
                path.display()
            );
        }
        let manifest_bytes =
            read_entry_bytes_limited(&mut file, &entries, MANIFEST_ENTRY, MAX_MANIFEST_BYTES)
                .context("reading MKP manifest.json")?;
        let manifest: MkpManifest =
            serde_json::from_slice(&manifest_bytes).context("parsing MKP manifest.json")?;
        manifest.validate()?;
        for song in &manifest.songs {
            for name in &song.files {
                if !entries.contains_key(name) {
                    bail!("MKP manifest references missing entry {name}");
                }
            }
        }
        Ok(Self {
            file,
            entries,
            manifest,
        })
    }

    pub fn manifest(&self) -> &MkpManifest {
        &self.manifest
    }

    /// Streams one song's files into `targets` (same order as `song.files`).
    /// Returns the extracted byte sizes. On failure, already written targets
    /// are removed so a failed import does not leave partial songs behind.
    pub fn extract_song(&mut self, song_index: usize, targets: &[PathBuf]) -> Result<Vec<u64>> {
        let files = self
            .manifest
            .songs
            .get(song_index)
            .with_context(|| format!("MKP song index {song_index} out of range"))?
            .files
            .clone();
        if files.len() != targets.len() {
            bail!(
                "MKP song has {} file(s), {} target(s) supplied",
                files.len(),
                targets.len()
            );
        }
        let mut written = Vec::new();
        let mut sizes = Vec::new();
        for (name, target) in files.iter().zip(targets) {
            if target.exists() {
                for path in &written {
                    let _ = std::fs::remove_file(path);
                }
                bail!("destination already exists: {}", target.display());
            }
            match self.extract_entry_to(name, target) {
                Ok(size) => {
                    written.push(target.clone());
                    sizes.push(size);
                }
                Err(error) => {
                    for path in &written {
                        let _ = std::fs::remove_file(path);
                    }
                    return Err(error);
                }
            }
        }
        Ok(sizes)
    }

    /// Streams one entry to `target`, verifying its size and CRC.
    pub fn extract_entry_to(&mut self, name: &str, target: &Path) -> Result<u64> {
        validate_entry_path(name)?;
        let entry = self
            .entries
            .get(name)
            .with_context(|| format!("MKP archive has no entry {name}"))?
            .clone();
        let parent = target
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty());
        if let Some(parent) = parent {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("creating {}", parent.display()))?;
        }
        let file_name = target
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("entry");
        let temp = target.with_file_name(format!(".{file_name}.{}.mkp-part", std::process::id()));
        let _ = std::fs::remove_file(&temp);
        let result = (|| -> Result<u64> {
            let mut out =
                File::create(&temp).with_context(|| format!("creating {}", temp.display()))?;
            let size = decode_entry_to(&mut self.file, &entry, &mut out)?;
            out.flush()?;
            out.sync_all().ok();
            drop(out);
            if target.exists() {
                bail!("destination already exists: {}", target.display());
            }
            std::fs::rename(&temp, target)
                .with_context(|| format!("writing {}", target.display()))?;
            Ok(size)
        })();
        if result.is_err() {
            let _ = std::fs::remove_file(&temp);
        }
        result
    }
}

/// Reads only the manifest from an MKP file.
pub fn read_manifest(path: &Path) -> Result<MkpManifest> {
    Ok(MkpArchive::open(path)?.manifest)
}

/// Writes a complete MKP archive atomically through a temporary file.
///
/// `sources` maps every `manifest.songs[..].files` entry name to its source
/// file. Small entries are deflated when that saves space; large files are
/// streamed stored (uncompressed) with ZIP64 sizes when needed.
pub fn write_package(
    output: &Path,
    manifest: &MkpManifest,
    sources: &BTreeMap<String, PathBuf>,
) -> Result<()> {
    manifest.validate()?;
    for song in &manifest.songs {
        for name in &song.files {
            let source = sources
                .get(name)
                .with_context(|| format!("no source file for MKP entry {name}"))?;
            if !source.is_file() {
                bail!("MKP source file is missing: {}", source.display());
            }
        }
    }
    let parent = output
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)?;
    let file_name = output
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("songs.mkp");
    let temp = parent.join(format!(".{file_name}.{}.mkp-part", std::process::id()));
    let _ = std::fs::remove_file(&temp);
    let result = (|| -> Result<()> {
        let mut writer =
            File::create(&temp).with_context(|| format!("creating {}", temp.display()))?;
        let central = write_archive(&mut writer, manifest, sources)?;
        write_central_directory(&mut writer, &central)?;
        writer.flush()?;
        writer.sync_all().ok();
        Ok(())
    })();
    if let Err(error) = result {
        let _ = std::fs::remove_file(&temp);
        return Err(error);
    }
    if output.exists() {
        if let Err(error) = std::fs::remove_file(output) {
            let _ = std::fs::remove_file(&temp);
            return Err(error).with_context(|| format!("replacing {}", output.display()));
        }
    }
    if let Err(error) = std::fs::rename(&temp, output) {
        let _ = std::fs::remove_file(&temp);
        return Err(error).with_context(|| format!("replacing {}", output.display()));
    }
    Ok(())
}

struct CentralRecord {
    name: String,
    method: u16,
    crc: u32,
    compressed_size: u64,
    uncompressed_size: u64,
    local_offset: u64,
    version_needed: u16,
}

fn write_archive(
    writer: &mut File,
    manifest: &MkpManifest,
    sources: &BTreeMap<String, PathBuf>,
) -> Result<Vec<CentralRecord>> {
    let mut records = Vec::new();
    let mut offset = 0u64;

    // mimetype first, stored, per MKP/MKC/MKG convention.
    let mime = MKP_MIME.as_bytes().to_vec();
    let crc = crc_of_bytes(&mime);
    let record = write_known_entry(
        writer,
        &mut offset,
        "mimetype",
        ZIP_METHOD_STORE,
        crc,
        mime.len() as u64,
        mime.len() as u64,
        &mime,
    )?;
    records.push(record);

    let manifest_json = serde_json::to_vec_pretty(manifest)?;
    write_bytes_entry(
        writer,
        &mut offset,
        &mut records,
        MANIFEST_ENTRY,
        &manifest_json,
    )?;

    let mut seen = BTreeSet::new();
    for song in &manifest.songs {
        for name in &song.files {
            if !seen.insert(name.clone()) {
                bail!("duplicate MKP entry {name}");
            }
            let source = sources.get(name).unwrap();
            write_file_entry(writer, &mut offset, &mut records, name, source)?;
        }
    }
    Ok(records)
}

fn write_bytes_entry(
    writer: &mut File,
    offset: &mut u64,
    records: &mut Vec<CentralRecord>,
    name: &str,
    data: &[u8],
) -> Result<()> {
    let crc = crc_of_bytes(data);
    let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(data)?;
    let compressed = encoder.finish()?;
    let (method, payload) = if compressed.len() < data.len() {
        (ZIP_METHOD_DEFLATE, compressed)
    } else {
        (ZIP_METHOD_STORE, data.to_vec())
    };
    let record = write_known_entry(
        writer,
        offset,
        name,
        method,
        crc,
        payload.len() as u64,
        data.len() as u64,
        &payload,
    )?;
    records.push(record);
    Ok(())
}

fn write_file_entry(
    writer: &mut File,
    offset: &mut u64,
    records: &mut Vec<CentralRecord>,
    name: &str,
    source: &Path,
) -> Result<()> {
    validate_entry_path(name)?;
    let size = std::fs::metadata(source)
        .with_context(|| format!("reading {}", source.display()))?
        .len();
    if size <= SMALL_ENTRY_LIMIT {
        let data =
            std::fs::read(source).with_context(|| format!("reading {}", source.display()))?;
        if data.len() as u64 != size {
            bail!("{} changed while packing", source.display());
        }
        let crc = crc_of_bytes(&data);
        let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(&data)?;
        let compressed = encoder.finish()?;
        let (method, payload) = if compressed.len() < data.len() {
            (ZIP_METHOD_DEFLATE, compressed)
        } else {
            (ZIP_METHOD_STORE, data)
        };
        let record = write_known_entry(
            writer,
            offset,
            name,
            method,
            crc,
            payload.len() as u64,
            size,
            &payload,
        )?;
        records.push(record);
        return Ok(());
    }
    // Large files are stored uncompressed; compute CRC first, then stream.
    let mut source_file =
        File::open(source).with_context(|| format!("opening {}", source.display()))?;
    let mut crc = Crc::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = source_file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        crc.update(&buffer[..read]);
    }
    source_file.seek(SeekFrom::Start(0))?;
    let record = write_local_header(
        writer,
        offset,
        name,
        ZIP_METHOD_STORE,
        crc.sum(),
        size,
        size,
    )?;
    let mut remaining = size;
    loop {
        let read = source_file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        writer.write_all(&buffer[..read])?;
        *offset += read as u64;
        remaining = remaining.saturating_sub(read as u64);
    }
    if remaining != 0 {
        bail!("{} ended early while packing", source.display());
    }
    records.push(record);
    Ok(())
}

fn crc_of_bytes(data: &[u8]) -> u32 {
    let mut crc = Crc::new();
    crc.update(data);
    crc.sum()
}

#[allow(clippy::too_many_arguments)]
fn write_known_entry(
    writer: &mut File,
    offset: &mut u64,
    name: &str,
    method: u16,
    crc: u32,
    compressed_size: u64,
    uncompressed_size: u64,
    payload: &[u8],
) -> Result<CentralRecord> {
    let record = write_local_header(
        writer,
        offset,
        name,
        method,
        crc,
        compressed_size,
        uncompressed_size,
    )?;
    writer.write_all(payload)?;
    *offset += payload.len() as u64;
    Ok(record)
}

fn write_local_header(
    writer: &mut File,
    offset: &mut u64,
    name: &str,
    method: u16,
    crc: u32,
    compressed_size: u64,
    uncompressed_size: u64,
) -> Result<CentralRecord> {
    validate_entry_path(name)?;
    let name_bytes = name.as_bytes();
    if name_bytes.len() > u16::MAX as usize {
        bail!("MKP entry name is too long: {name}");
    }
    let zip64_sizes = uncompressed_size >= ZIP64_LIMIT || compressed_size >= ZIP64_LIMIT;
    let version_needed = if zip64_sizes { 45 } else { 20 };
    let mut extra = Vec::new();
    if zip64_sizes {
        extra.extend_from_slice(&0x0001u16.to_le_bytes());
        extra.extend_from_slice(&16u16.to_le_bytes());
        extra.extend_from_slice(&uncompressed_size.to_le_bytes());
        extra.extend_from_slice(&compressed_size.to_le_bytes());
    }
    let local_offset = *offset;
    push_u32(writer, LOCAL_HEADER)?;
    push_u16(writer, version_needed)?;
    push_u16(writer, ZIP_FLAG_UTF8)?;
    push_u16(writer, method)?;
    push_u16(writer, 0)?;
    push_u16(writer, 0)?;
    push_u32(writer, crc)?;
    push_u32(
        writer,
        if zip64_sizes {
            u32::MAX
        } else {
            compressed_size as u32
        },
    )?;
    push_u32(
        writer,
        if zip64_sizes {
            u32::MAX
        } else {
            uncompressed_size as u32
        },
    )?;
    push_u16(writer, name_bytes.len() as u16)?;
    push_u16(writer, extra.len() as u16)?;
    writer.write_all(name_bytes)?;
    writer.write_all(&extra)?;
    *offset += 30 + name_bytes.len() as u64 + extra.len() as u64;
    Ok(CentralRecord {
        name: name.to_owned(),
        method,
        crc,
        compressed_size,
        uncompressed_size,
        local_offset,
        version_needed,
    })
}

fn write_central_directory(writer: &mut File, records: &[CentralRecord]) -> Result<()> {
    let central_offset = writer.stream_position()?;
    let mut central_size = 0u64;
    for record in records {
        let name = record.name.as_bytes();
        let need_uncomp = record.uncompressed_size >= ZIP64_LIMIT;
        let need_comp = record.compressed_size >= ZIP64_LIMIT;
        let need_offset = record.local_offset >= ZIP64_LIMIT;
        let zip64 = need_uncomp || need_comp || need_offset;
        let mut extra = Vec::new();
        if zip64 {
            let fields = (need_uncomp as usize) + (need_comp as usize) + (need_offset as usize);
            extra.extend_from_slice(&0x0001u16.to_le_bytes());
            extra.extend_from_slice(&((fields * 8) as u16).to_le_bytes());
            if need_uncomp {
                extra.extend_from_slice(&record.uncompressed_size.to_le_bytes());
            }
            if need_comp {
                extra.extend_from_slice(&record.compressed_size.to_le_bytes());
            }
            if need_offset {
                extra.extend_from_slice(&record.local_offset.to_le_bytes());
            }
        }
        push_u32(writer, CENTRAL_HEADER)?;
        push_u16(writer, if zip64 { 45 } else { 20 })?;
        push_u16(writer, if zip64 { 45 } else { record.version_needed })?;
        push_u16(writer, ZIP_FLAG_UTF8)?;
        push_u16(writer, record.method)?;
        push_u16(writer, 0)?;
        push_u16(writer, 0)?;
        push_u32(writer, record.crc)?;
        push_u32(
            writer,
            if need_comp {
                u32::MAX
            } else {
                record.compressed_size as u32
            },
        )?;
        push_u32(
            writer,
            if need_uncomp {
                u32::MAX
            } else {
                record.uncompressed_size as u32
            },
        )?;
        push_u16(writer, name.len() as u16)?;
        push_u16(writer, extra.len() as u16)?;
        push_u16(writer, 0)?;
        push_u16(writer, 0)?;
        push_u16(writer, 0)?;
        push_u32(writer, 0)?;
        push_u32(
            writer,
            if need_offset {
                u32::MAX
            } else {
                record.local_offset as u32
            },
        )?;
        writer.write_all(name)?;
        writer.write_all(&extra)?;
        central_size += 46 + name.len() as u64 + extra.len() as u64;
    }
    let zip64_eocd = records.len() > u16::MAX as usize
        || central_size >= ZIP64_LIMIT
        || central_offset >= ZIP64_LIMIT;
    if zip64_eocd {
        let zip64_offset = writer.stream_position()?;
        push_u32(writer, ZIP64_EOCD)?;
        writer.write_all(&44u64.to_le_bytes())?;
        push_u16(writer, 45)?;
        push_u16(writer, 45)?;
        push_u32(writer, 0)?;
        push_u32(writer, 0)?;
        writer.write_all(&(records.len() as u64).to_le_bytes())?;
        writer.write_all(&(records.len() as u64).to_le_bytes())?;
        writer.write_all(&central_size.to_le_bytes())?;
        writer.write_all(&central_offset.to_le_bytes())?;
        push_u32(writer, ZIP64_LOCATOR)?;
        push_u32(writer, 0)?;
        writer.write_all(&zip64_offset.to_le_bytes())?;
        push_u32(writer, 1)?;
    }
    push_u32(writer, END_OF_CENTRAL)?;
    push_u16(writer, 0)?;
    push_u16(writer, 0)?;
    push_u16(
        writer,
        if zip64_eocd {
            u16::MAX
        } else {
            records.len() as u16
        },
    )?;
    push_u16(
        writer,
        if zip64_eocd {
            u16::MAX
        } else {
            records.len() as u16
        },
    )?;
    push_u32(
        writer,
        if central_size >= ZIP64_LIMIT {
            u32::MAX
        } else {
            central_size as u32
        },
    )?;
    push_u32(
        writer,
        if central_offset >= ZIP64_LIMIT {
            u32::MAX
        } else {
            central_offset as u32
        },
    )?;
    push_u16(writer, 0)?;
    Ok(())
}

fn read_zip_central(file: &mut File) -> Result<BTreeMap<String, ZipEntry>> {
    let file_len = file.metadata()?.len();
    if file_len < 22 {
        bail!("file is too small to be a ZIP archive");
    }
    let tail_len = file_len.min(22 + u16::MAX as u64);
    let mut tail = vec![0u8; tail_len as usize];
    file.seek(SeekFrom::Start(file_len - tail_len))?;
    file.read_exact(&mut tail)?;
    let mut eocd_rel = None;
    for position in (0..=tail.len() - 22).rev() {
        if u32_at(&tail, position) == Some(END_OF_CENTRAL) {
            let comment = u16_at(&tail, position + 20).unwrap_or(0) as usize;
            if position + 22 + comment == tail.len() {
                eocd_rel = Some(position);
                break;
            }
        }
    }
    let eocd_rel = eocd_rel.context("the archive has no ZIP end record")?;
    let eocd = &tail[eocd_rel..];
    let disk = u16_at(eocd, 4).unwrap_or(0);
    let central_disk = u16_at(eocd, 6).unwrap_or(0);
    if disk != 0 || central_disk != 0 {
        bail!("multi-disk ZIP archives are not supported");
    }
    let mut entry_count = u16_at(eocd, 10).unwrap_or(0) as u64;
    let mut central_size = u32_at(eocd, 12).unwrap_or(0) as u64;
    let mut central_offset = u32_at(eocd, 16).unwrap_or(0) as u64;

    // ZIP64 end-of-central-directory locator sits immediately before EOCD.
    if eocd_rel >= 20 && u32_at(&tail, eocd_rel - 20) == Some(ZIP64_LOCATOR) {
        let locator = &tail[eocd_rel - 20..eocd_rel];
        if u32_at(locator, 4) != Some(0) || u32_at(locator, 16) != Some(1) {
            bail!("multi-disk ZIP64 archives are not supported");
        }
        let zip64_offset = u64_at(locator, 8).unwrap_or(0);
        if zip64_offset + 56 > file_len {
            bail!("truncated ZIP64 end record");
        }
        let mut record = [0u8; 56];
        file.seek(SeekFrom::Start(zip64_offset))?;
        file.read_exact(&mut record)?;
        if u32_at(&record, 0) != Some(ZIP64_EOCD) {
            bail!("invalid ZIP64 end record signature");
        }
        let record_size = u64_at(&record, 4).unwrap_or(0);
        if record_size < 44 {
            bail!("invalid ZIP64 end record size");
        }
        entry_count = u64_at(&record, 32).unwrap_or(0);
        central_size = u64_at(&record, 40).unwrap_or(0);
        central_offset = u64_at(&record, 48).unwrap_or(0);
    } else if u16_at(eocd, 10) == Some(u16::MAX)
        || u32_at(eocd, 12) == Some(u32::MAX)
        || u32_at(eocd, 16) == Some(u32::MAX)
    {
        bail!("ZIP64 locator is missing");
    }
    let central_end = central_offset
        .checked_add(central_size)
        .context("invalid ZIP central directory size")?;
    if central_end > file_len {
        bail!("the ZIP central directory is truncated");
    }
    if central_size > 512 * 1024 * 1024 {
        bail!("the ZIP central directory is too large");
    }
    let mut central = vec![0u8; central_size as usize];
    file.seek(SeekFrom::Start(central_offset))?;
    file.read_exact(&mut central)?;
    let mut entries = BTreeMap::new();
    let mut pos = 0usize;
    for _ in 0..entry_count {
        if pos + 46 > central.len() {
            bail!("truncated ZIP central header");
        }
        if u32_at(&central, pos) != Some(CENTRAL_HEADER) {
            bail!("invalid ZIP central header signature");
        }
        let flags = u16_at(&central, pos + 8).unwrap_or(0);
        let method = u16_at(&central, pos + 10).unwrap_or(0);
        let crc = u32_at(&central, pos + 16).unwrap_or(0);
        let compressed32 = u32_at(&central, pos + 20).unwrap_or(0);
        let uncompressed32 = u32_at(&central, pos + 24).unwrap_or(0);
        let name_len = u16_at(&central, pos + 28).unwrap_or(0) as usize;
        let extra_len = u16_at(&central, pos + 30).unwrap_or(0) as usize;
        let comment_len = u16_at(&central, pos + 32).unwrap_or(0) as usize;
        let disk_start32 = u16_at(&central, pos + 34).unwrap_or(0);
        let local32 = u32_at(&central, pos + 42).unwrap_or(0);
        let name_start = pos + 46;
        let name_end = name_start
            .checked_add(name_len)
            .filter(|end| *end <= central.len())
            .context("truncated ZIP entry name")?;
        let extra_end = name_end
            .checked_add(extra_len)
            .filter(|end| *end <= central.len())
            .context("truncated ZIP extra field")?;
        let comment_end = extra_end
            .checked_add(comment_len)
            .filter(|end| *end <= central.len())
            .context("truncated ZIP comment")?;
        if flags & 1 != 0 {
            bail!("encrypted ZIP entries are not supported");
        }
        if method != ZIP_METHOD_STORE && method != ZIP_METHOD_DEFLATE {
            bail!("unsupported ZIP compression method {method}");
        }
        let name = String::from_utf8(central[name_start..name_end].to_vec())
            .context("ZIP entry name is not UTF-8")?;
        let mut compressed = compressed32 as u64;
        let mut uncompressed = uncompressed32 as u64;
        let mut local_offset = local32 as u64;
        let mut disk_start = disk_start32;
        let mut extra_pos = name_end;
        while extra_pos + 4 <= extra_end {
            let id = u16_at(&central, extra_pos).unwrap_or(0);
            let size = u16_at(&central, extra_pos + 2).unwrap_or(0) as usize;
            let data_start = extra_pos + 4;
            let data_end = data_start
                .checked_add(size)
                .filter(|end| *end <= extra_end)
                .context("truncated ZIP extra field data")?;
            if id == 0x0001 {
                let mut p = data_start;
                if uncompressed32 == u32::MAX {
                    if p + 8 > data_end {
                        bail!("truncated ZIP64 uncompressed size");
                    }
                    uncompressed = u64::from_le_bytes(central[p..p + 8].try_into().unwrap());
                    p += 8;
                }
                if compressed32 == u32::MAX {
                    if p + 8 > data_end {
                        bail!("truncated ZIP64 compressed size");
                    }
                    compressed = u64::from_le_bytes(central[p..p + 8].try_into().unwrap());
                    p += 8;
                }
                if local32 == u32::MAX {
                    if p + 8 > data_end {
                        bail!("truncated ZIP64 local header offset");
                    }
                    local_offset = u64::from_le_bytes(central[p..p + 8].try_into().unwrap());
                    p += 8;
                }
                if disk_start32 == u16::MAX {
                    if p + 4 > data_end {
                        bail!("truncated ZIP64 disk number");
                    }
                    disk_start = u32::from_le_bytes(central[p..p + 4].try_into().unwrap()) as u16;
                }
            }
            extra_pos = data_end;
        }
        if disk_start != 0 {
            bail!("multi-disk ZIP archives are not supported");
        }
        if entries.contains_key(&name) {
            bail!("duplicate ZIP entry {name}");
        }
        entries.insert(
            name,
            ZipEntry {
                method,
                crc,
                compressed_size: compressed,
                uncompressed_size: uncompressed,
                local_offset,
            },
        );
        pos = comment_end;
    }
    if pos != central.len() {
        bail!("unexpected trailing data in ZIP central directory");
    }
    Ok(entries)
}

fn read_entry_bytes_limited(
    file: &mut File,
    entries: &BTreeMap<String, ZipEntry>,
    name: &str,
    limit: u64,
) -> Result<Vec<u8>> {
    let entry = entries
        .get(name)
        .with_context(|| format!("ZIP archive has no {name} entry"))?;
    if entry.uncompressed_size > limit {
        bail!("ZIP entry {name} is too large");
    }
    let mut out = Vec::with_capacity(entry.uncompressed_size as usize);
    decode_entry_to(file, entry, &mut out)?;
    Ok(out)
}

fn decode_entry_to(file: &mut File, entry: &ZipEntry, out: &mut dyn Write) -> Result<u64> {
    let file_len = file.metadata()?.len();
    if entry.local_offset + 30 > file_len {
        bail!("truncated ZIP local header");
    }
    file.seek(SeekFrom::Start(entry.local_offset))?;
    let mut local = [0u8; 30];
    file.read_exact(&mut local)?;
    if u32_at(&local, 0) != Some(LOCAL_HEADER) {
        bail!("invalid ZIP local header signature");
    }
    let name_len = u16_at(&local, 26).unwrap_or(0) as u64;
    let extra_len = u16_at(&local, 28).unwrap_or(0) as u64;
    let data_start = entry
        .local_offset
        .checked_add(30 + name_len + extra_len)
        .context("invalid ZIP entry offset")?;
    let data_end = data_start
        .checked_add(entry.compressed_size)
        .context("invalid ZIP entry size")?;
    if data_end > file_len {
        bail!("truncated ZIP entry data");
    }
    file.seek(SeekFrom::Start(data_start))?;
    let mut crc = Crc::new();
    let mut written = 0u64;
    let mut buffer = [0u8; 64 * 1024];
    match entry.method {
        ZIP_METHOD_STORE => {
            let mut remaining = entry.compressed_size;
            while remaining > 0 {
                let want = remaining.min(buffer.len() as u64) as usize;
                let read = file.read(&mut buffer[..want])?;
                if read == 0 {
                    bail!("truncated stored ZIP entry");
                }
                crc.update(&buffer[..read]);
                out.write_all(&buffer[..read])?;
                written += read as u64;
                remaining -= read as u64;
            }
        }
        ZIP_METHOD_DEFLATE => {
            let limited = (&mut *file).take(entry.compressed_size);
            let mut decoder = DeflateDecoder::new(limited);
            loop {
                let read = decoder.read(&mut buffer)?;
                if read == 0 {
                    break;
                }
                written += read as u64;
                if written > entry.uncompressed_size {
                    bail!("deflated ZIP entry is larger than declared");
                }
                crc.update(&buffer[..read]);
                out.write_all(&buffer[..read])?;
            }
        }
        method => bail!("unsupported ZIP compression method {method}"),
    }
    if written != entry.uncompressed_size {
        bail!(
            "ZIP entry has {} bytes, expected {}",
            written,
            entry.uncompressed_size
        );
    }
    if crc.sum() != entry.crc {
        bail!("ZIP entry failed its CRC check");
    }
    Ok(written)
}

fn u16_at(data: &[u8], offset: usize) -> Option<u16> {
    data.get(offset..offset + 2)
        .map(|bytes| u16::from_le_bytes(bytes.try_into().unwrap()))
}
fn u32_at(data: &[u8], offset: usize) -> Option<u32> {
    data.get(offset..offset + 4)
        .map(|bytes| u32::from_le_bytes(bytes.try_into().unwrap()))
}
fn u64_at(data: &[u8], offset: usize) -> Option<u64> {
    data.get(offset..offset + 8)
        .map(|bytes| u64::from_le_bytes(bytes.try_into().unwrap()))
}
fn push_u16(out: &mut File, value: u16) -> Result<()> {
    out.write_all(&value.to_le_bytes())?;
    Ok(())
}
fn push_u32(out: &mut File, value: u32) -> Result<()> {
    out.write_all(&value.to_le_bytes())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("dontreecrab-mkp-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn manifest_validates_paths_and_formats() {
        let mut manifest = MkpManifest::default();
        manifest.songs.push(MkpSong {
            code: "0001".to_owned(),
            format: "kmid".to_owned(),
            title: "Song".to_owned(),
            artist: "Artist".to_owned(),
            files: vec!["songs/0001/0001.mid".to_owned()],
            ..MkpSong::default()
        });
        manifest.validate().unwrap();

        let mut bad = manifest.clone();
        bad.songs[0].format = "mp3".to_owned();
        assert!(bad.validate().is_err());

        let mut bad = manifest.clone();
        bad.songs[0].files = vec!["../escape.mid".to_owned()];
        assert!(bad.validate().is_err());

        let mut bad = manifest;
        bad.songs[0].files = vec!["songs/0001/0001.mid".to_owned()];
        bad.songs.push(MkpSong {
            code: "0001".to_owned(),
            format: "kmid".to_owned(),
            files: vec!["songs/0001/other.mid".to_owned()],
            ..MkpSong::default()
        });
        assert!(bad.validate().is_err());
    }

    #[test]
    fn package_round_trips_manifest_and_selected_files() {
        let dir = temp_dir("roundtrip");
        let mid = dir.join("song.mid");
        let lyr = dir.join("song.lyr");
        let cur = dir.join("song.cur");
        std::fs::write(&mid, b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x00\x60").unwrap();
        std::fs::write(&lyr, "line one\nline two\n").unwrap();
        std::fs::write(&cur, b"cursor-bytes").unwrap();
        let mut manifest = MkpManifest::default();
        manifest.songs.push(MkpSong {
            code: "0001".to_owned(),
            format: "ncn".to_owned(),
            title: "Song".to_owned(),
            artist: "Artist".to_owned(),
            key: Some("C".to_owned()),
            duration_ms: 123_000,
            files: vec![
                "songs/0001/song.mid".to_owned(),
                "songs/0001/song.lyr".to_owned(),
                "songs/0001/song.cur".to_owned(),
            ],
            ..MkpSong::default()
        });
        let mut sources = BTreeMap::new();
        sources.insert("songs/0001/song.mid".to_owned(), mid);
        sources.insert("songs/0001/song.lyr".to_owned(), lyr);
        sources.insert("songs/0001/song.cur".to_owned(), cur);
        let output = dir.join("pack.mkp");
        write_package(&output, &manifest, &sources).unwrap();

        let mut archive = MkpArchive::open(&output).unwrap();
        assert_eq!(archive.manifest(), &manifest);
        let out_dir = dir.join("out");
        std::fs::create_dir_all(&out_dir).unwrap();
        let targets = vec![
            out_dir.join("0001.mid"),
            out_dir.join("0001.lyr"),
            out_dir.join("0001.cur"),
        ];
        let sizes = archive.extract_song(0, &targets).unwrap();
        assert_eq!(sizes.len(), 3);
        assert_eq!(
            std::fs::read(&targets[0]).unwrap(),
            b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x00\x60"
        );
        assert_eq!(
            std::fs::read_to_string(&targets[1]).unwrap(),
            "line one\nline two\n"
        );
        assert_eq!(std::fs::read(&targets[2]).unwrap(), b"cursor-bytes");
        // Existing destination must be refused.
        assert!(archive.extract_song(0, &targets).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_non_mkp_zip_and_missing_manifest_entries() {
        let dir = temp_dir("reject");
        let bad = dir.join("bad.mkp");
        std::fs::write(&bad, b"not a zip").unwrap();
        assert!(MkpArchive::open(&bad).is_err());

        // Valid ZIP but wrong mimetype (old MKP/MKG style).
        let mut manifest = MkpManifest::default();
        manifest.format = "MKG".to_owned();
        let mut sources = BTreeMap::new();
        let file = dir.join("a.mid");
        std::fs::write(&file, b"data").unwrap();
        sources.insert("songs/a/a.mid".to_owned(), file);
        assert!(write_package(&dir.join("wrong.mkp"), &manifest, &sources).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn manifest_larger_than_32_mb_opens() {
        let dir = temp_dir("large-manifest");
        let source = dir.join("song.mid");
        std::fs::write(&source, b"dummy").unwrap();
        let mut manifest = MkpManifest::default();
        manifest.songs.push(MkpSong {
            code: "0001".to_owned(),
            format: "midi".to_owned(),
            title: "Large".to_owned(),
            lyr_preview: Some("a".repeat(33 * 1024 * 1024)),
            files: vec!["songs/0001/song.mid".to_owned()],
            ..MkpSong::default()
        });
        let mut sources = BTreeMap::new();
        sources.insert("songs/0001/song.mid".to_owned(), source);
        let output = dir.join("large.mkp");
        write_package(&output, &manifest, &sources).unwrap();
        let archive = MkpArchive::open(&output).unwrap();
        assert_eq!(archive.manifest().songs.len(), 1);
        assert_eq!(
            archive.manifest().songs[0]
                .lyr_preview
                .as_deref()
                .map(str::len),
            Some(33 * 1024 * 1024)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
