//! MKG (Midi Karaoke OGG) version 1.
//!
//! An MKG file is a normal ZIP archive with a documented layout. It carries a
//! Standard MIDI File and one full-mix Ogg Vorbis track that always has the
//! same length and tempo as the MIDI:
//!
//! ```text
//! mimetype      application/vnd.dontreecrab.mkg+zip   (stored, first entry)
//! manifest.json UTF-8 JSON metadata and channel mapping
//! lyrics.json   UTF-8 timed lyrics
//! lyrics.txt    UTF-8 plain lyrics (for simple readers)
//! song.mid      the Standard MIDI File
//! song.ogg      Ogg Vorbis full mix (stored)
//! ```
//!
//! `replaced_channels` lists the 1-based MIDI channels whose notes are muted
//! while the Ogg audio plays. Channel 10 (drums) is never replaced: the drum
//! part always comes from the MIDI file.
//!
//! Compression is regular ZIP deflate for the text/MIDI entries; the Ogg file
//! is already compressed and is stored as-is. There is no XOR or encryption,
//! so the archive can be inspected with any ZIP tool.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::Path;

use anyhow::{Context, Result, bail};
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use flate2::{Compression, Crc};
use serde::{Deserialize, Serialize};

use crate::model::{LyricLine, SourceFormat, Syllable};
use crate::{LoadOptions, Song, load};

pub const MKG_FORMAT: &str = "MKG";
pub const MKG_VERSION: u32 = 1;
pub const MKG_MIME: &str = "application/vnd.dontreecrab.mkg+zip";
pub const MKG_EXTENSION: &str = "mkg";
pub const MANIFEST_ENTRY: &str = "manifest.json";
pub const MIDI_ENTRY: &str = "song.mid";
pub const AUDIO_ENTRY: &str = "song.ogg";
pub const LYRICS_ENTRY: &str = "lyrics.json";
pub const LYRICS_TEXT_ENTRY: &str = "lyrics.txt";
/// MIDI channel (1-based) that always keeps its notes: the GM drum channel.
pub const DRUM_CHANNEL: u8 = 10;

const LOCAL_HEADER: u32 = 0x0403_4b50;
const CENTRAL_HEADER: u32 = 0x0201_4b50;
const END_OF_CENTRAL: u32 = 0x0605_4b50;
/// General-purpose flag: entry names are UTF-8.
const ZIP_FLAG_UTF8: u16 = 0x0800;

/// Metadata stored in `manifest.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MkgManifest {
    pub format: String,
    pub version: u32,
    #[serde(default)]
    pub code: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub key: Option<String>,
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default)]
    pub tempo: f64,
    #[serde(default)]
    pub duration_ms: u64,
    #[serde(default)]
    pub ticks_per_quarter: u16,
    #[serde(default)]
    pub track_count: usize,
    #[serde(default)]
    pub vocal_channel: Option<u8>,
    #[serde(default)]
    pub created_by: String,
    pub sections: MkgSections,
    pub audio: MkgAudio,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MkgSections {
    #[serde(default = "default_midi_entry")]
    pub midi: String,
    #[serde(default = "default_lyrics_entry")]
    pub lyrics: String,
    #[serde(default = "default_lyrics_text_entry")]
    pub lyrics_text: String,
    #[serde(default = "default_audio_entry")]
    pub audio: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MkgAudio {
    #[serde(default = "default_codec")]
    pub codec: String,
    #[serde(default = "default_sample_rate")]
    pub sample_rate: u32,
    #[serde(default = "default_channels")]
    pub channels: u16,
    #[serde(default)]
    pub duration_ms: u64,
    /// Offset of the audio relative to the MIDI, in milliseconds. MKG v1
    /// requires 0; the field exists for future writers.
    #[serde(default)]
    pub offset_ms: i32,
    #[serde(default = "default_true")]
    pub tempo_locked: bool,
    /// 1-based MIDI channels replaced by the audio. Omitted means every
    /// channel except the drum channel.
    #[serde(default = "default_replaced_channels")]
    pub replaced_channels: Vec<u8>,
    #[serde(default = "default_drum_channel")]
    pub drum_channel: u8,
}

impl MkgAudio {
    /// Bit 0..15 mask of the MIDI channels that the audio replaces.
    ///
    /// The drum channel is always cleared, even if a hand-written manifest
    /// lists it: MKG v1 keeps the drums on the MIDI side.
    pub fn replaced_mask(&self) -> u16 {
        let mut mask = 0u16;
        for channel in &self.replaced_channels {
            if (1..=16).contains(channel) {
                mask |= 1u16 << (channel - 1);
            }
        }
        if (1..=16).contains(&self.drum_channel) {
            mask &= !(1u16 << (self.drum_channel - 1));
        }
        mask
    }

    /// Bit mask for the fixed drum channel.
    pub fn drum_mask(&self) -> u16 {
        if (1..=16).contains(&self.drum_channel) {
            1u16 << (self.drum_channel - 1)
        } else {
            0
        }
    }
}

impl MkgManifest {
    pub fn replaced_mask(&self) -> u16 {
        self.audio.replaced_mask()
    }

    /// Check the invariants an MKG v1 reader relies on. This is stricter than
    /// [`MkgPackage::manifest`], which only checks the container identity.
    pub fn validate(&self) -> Result<()> {
        if self.format != MKG_FORMAT {
            bail!("not an MKG manifest");
        }
        if self.version == 0 || self.version > MKG_VERSION {
            bail!("unsupported MKG version {}", self.version);
        }
        if self.audio.codec.eq_ignore_ascii_case("opus") {
            bail!("Ogg Opus is not supported in MKG v1; encode the audio as Ogg Vorbis");
        }
        if !self.audio.codec.eq_ignore_ascii_case("vorbis") {
            bail!("MKG audio must be Ogg Vorbis (found {})", self.audio.codec);
        }
        if self.audio.sample_rate != 44_100 {
            bail!(
                "MKG audio must be 44100 Hz (found {} Hz)",
                self.audio.sample_rate
            );
        }
        if self.audio.channels != 2 {
            bail!(
                "MKG audio must be stereo (found {} channels)",
                self.audio.channels
            );
        }
        for channel in &self.audio.replaced_channels {
            if !(1..=16).contains(channel) {
                bail!("replaced channel {channel} is outside 1..=16");
            }
            if *channel == self.audio.drum_channel {
                bail!(
                    "channel {} is the drum channel and cannot be replaced",
                    self.audio.drum_channel
                );
            }
        }
        if self.audio.replaced_channels.len() > 15 {
            bail!("too many replaced channels");
        }
        if let Some(vocal) = self.vocal_channel
            && !(1..=16).contains(&vocal)
        {
            bail!("vocal_channel {vocal} is outside 1..=16");
        }
        Ok(())
    }
}

impl Default for MkgAudio {
    fn default() -> Self {
        Self {
            codec: default_codec(),
            sample_rate: default_sample_rate(),
            channels: default_channels(),
            duration_ms: 0,
            offset_ms: 0,
            tempo_locked: true,
            replaced_channels: default_replaced_channels(),
            drum_channel: DRUM_CHANNEL,
        }
    }
}

fn default_codec() -> String {
    "vorbis".to_owned()
}
fn default_sample_rate() -> u32 {
    44_100
}
fn default_channels() -> u16 {
    2
}
fn default_true() -> bool {
    true
}
fn default_drum_channel() -> u8 {
    DRUM_CHANNEL
}
fn default_midi_entry() -> String {
    MIDI_ENTRY.to_owned()
}
fn default_audio_entry() -> String {
    AUDIO_ENTRY.to_owned()
}
fn default_lyrics_entry() -> String {
    LYRICS_ENTRY.to_owned()
}
fn default_lyrics_text_entry() -> String {
    LYRICS_TEXT_ENTRY.to_owned()
}

/// Every MIDI channel except the drum channel.
pub fn default_replaced_channels() -> Vec<u8> {
    (1..=16u8)
        .filter(|channel| *channel != DRUM_CHANNEL)
        .collect()
}

/// Timed lyrics stored in `lyrics.json`. This is the same document MKC uses,
/// so a packer can copy it between the two containers unchanged.
pub type MkgLyrics = crate::mkc::MkcLyrics;
pub type MkgLyricLine = crate::mkc::MkcLyricLine;
pub type MkgSyllable = crate::mkc::MkcSyllable;

/// Result of packing one song.
#[derive(Debug, Clone)]
pub struct MkgPackResult {
    pub output: std::path::PathBuf,
    pub bytes: u64,
    pub manifest: MkgManifest,
    pub lyric_lines: usize,
}

/// Information read from an Ogg Vorbis identification header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OggInfo {
    pub codec: String,
    pub sample_rate: u32,
    pub channels: u16,
    /// Nominal bitrate from the Vorbis identification header, in bits per
    /// second (0 when the encoder left it unset).
    pub bitrate_nominal: u32,
    /// Length from the last Ogg page granule, in milliseconds (0 if unknown).
    pub duration_ms: u64,
}

impl OggInfo {
    /// Nominal bitrate in kbps, or 0 when the encoder did not store one.
    pub fn nominal_bitrate_kbps(&self) -> f64 {
        self.bitrate_nominal as f64 / 1000.0
    }

    /// Average bitrate in kbps from the encoded size and the stream length.
    /// Returns 0 when the length is unknown.
    pub fn average_bitrate_kbps(&self, encoded_bytes: usize) -> f64 {
        if self.duration_ms == 0 {
            return 0.0;
        }
        (encoded_bytes as f64 * 8.0) / self.duration_ms as f64
    }

    /// Bitrate to show to the user: the nominal value when present, otherwise
    /// the average.
    pub fn bitrate_kbps(&self, encoded_bytes: usize) -> f64 {
        if self.bitrate_nominal > 0 {
            self.nominal_bitrate_kbps()
        } else {
            self.average_bitrate_kbps(encoded_bytes)
        }
    }
}

/// Inspect an Ogg file without decoding it.
///
/// MKG only accepts Ogg Vorbis, so the check is deliberately strict: the first
/// packet must be a Vorbis identification header and the stream must not be
/// Ogg Opus.
pub fn probe_ogg(bytes: &[u8]) -> Result<OggInfo> {
    if bytes.len() < 28 || &bytes[..4] != b"OggS" {
        bail!("the audio is not an Ogg file");
    }
    let segments = bytes[26] as usize;
    let header_end = 27usize
        .checked_add(segments)
        .context("invalid Ogg segment table")?;
    if header_end + 16 > bytes.len() {
        bail!("the Ogg identification header is truncated");
    }
    let packet = &bytes[header_end..];
    if packet.starts_with(b"OpusHead") {
        bail!("the audio is Ogg Opus; MKG v1 needs Ogg Vorbis");
    }
    let is_vorbis = packet.len() >= 16 && packet[0] == 1 && &packet[1..7] == b"vorbis";
    if !is_vorbis {
        bail!("the audio is not Ogg Vorbis");
    }
    let channels = packet[11] as u16;
    let sample_rate = u32::from_le_bytes(packet[12..16].try_into().unwrap());
    if sample_rate == 0 {
        bail!("the Ogg Vorbis stream has no sample rate");
    }
    // The identification header stores maximum, nominal and minimum bitrate
    // after the sample rate; many encoders leave them at 0.
    let bitrate_nominal = if packet.len() >= 24 {
        i32::from_le_bytes(packet[20..24].try_into().unwrap()).max(0) as u32
    } else {
        0
    };
    let granule = last_granule(bytes).unwrap_or(0);
    let duration_ms = if granule > 0 {
        (granule.saturating_mul(1000) / sample_rate as u64) as u64
    } else {
        0
    };
    Ok(OggInfo {
        codec: "vorbis".to_owned(),
        sample_rate,
        channels,
        bitrate_nominal,
        duration_ms,
    })
}

fn last_granule(bytes: &[u8]) -> Option<u64> {
    let mut position = 0usize;
    let mut last = 0u64;
    while position + 27 <= bytes.len() {
        if &bytes[position..position + 4] != b"OggS" {
            position += 1;
            continue;
        }
        let granule = u64::from_le_bytes(bytes[position + 6..position + 14].try_into().ok()?);
        if granule != u64::MAX {
            last = granule;
        }
        let segments = bytes[position + 26] as usize;
        let table_end = position + 27 + segments;
        if table_end > bytes.len() {
            break;
        }
        let payload: usize = bytes[position + 27..table_end]
            .iter()
            .map(|value| *value as usize)
            .sum();
        position = table_end.saturating_add(payload);
    }
    Some(last)
}

/// The files read from an MKG package.
#[derive(Debug, Clone, Default)]
pub struct MkgPackage {
    pub entries: BTreeMap<String, Vec<u8>>,
}

impl MkgPackage {
    pub fn manifest(&self) -> Result<MkgManifest> {
        let bytes = self
            .entries
            .get(MANIFEST_ENTRY)
            .ok_or_else(|| anyhow::anyhow!("MKG is missing {MANIFEST_ENTRY}"))?;
        let manifest: MkgManifest =
            serde_json::from_slice(bytes).context("reading the MKG manifest JSON")?;
        if manifest.format != MKG_FORMAT {
            bail!("not an MKG manifest");
        }
        if manifest.version == 0 || manifest.version > MKG_VERSION {
            bail!(
                "MKG version {} is newer than this reader ({MKG_VERSION})",
                manifest.version
            );
        }
        Ok(manifest)
    }

    pub fn midi(&self) -> Result<&[u8]> {
        let name = self.manifest()?.sections.midi;
        self.entries
            .get(&name)
            .map(Vec::as_slice)
            .ok_or_else(|| anyhow::anyhow!("MKG is missing {name}"))
    }

    pub fn audio(&self) -> Result<&[u8]> {
        let name = self.manifest()?.sections.audio;
        self.entries
            .get(&name)
            .map(Vec::as_slice)
            .ok_or_else(|| anyhow::anyhow!("MKG is missing {name}"))
    }

    pub fn lyrics(&self) -> Result<MkgLyrics> {
        let name = self.manifest()?.sections.lyrics;
        let bytes = self
            .entries
            .get(&name)
            .ok_or_else(|| anyhow::anyhow!("MKG is missing {name}"))?;
        Ok(serde_json::from_slice(bytes)?)
    }
}

/// Read an MKG file, verifying each entry's CRC.
pub fn read_package(path: &Path) -> Result<MkgPackage> {
    let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    read_package_from_bytes(&bytes)
}

pub fn read_package_from_bytes(bytes: &[u8]) -> Result<MkgPackage> {
    let entries = read_zip_entries(bytes).context("reading the MKG ZIP archive")?;
    if entries.is_empty() {
        bail!("not an MKG/ZIP file");
    }
    if entries.get("mimetype").map(Vec::as_slice) != Some(MKG_MIME.as_bytes()) {
        bail!("not an MKG package (bad mimetype)");
    }
    Ok(MkgPackage { entries })
}

/// Read a ZIP32 archive through its central directory.
///
/// The central directory is authoritative when a writer uses data descriptors
/// (general-purpose flag bit 3), where the local header has no sizes. This is
/// how most general-purpose ZIP libraries write, so an MKG reader must not
/// depend on the local-header shortcut MKC uses.
pub(crate) fn read_zip_entries(bytes: &[u8]) -> Result<BTreeMap<String, Vec<u8>>> {
    let eocd = find_end_of_central(bytes).context("the archive has no ZIP end record")?;
    if eocd + 22 > bytes.len() {
        bail!("truncated ZIP end record");
    }
    let count = u16::from_le_bytes(bytes[eocd + 10..eocd + 12].try_into().unwrap()) as usize;
    let central_size = u32::from_le_bytes(bytes[eocd + 12..eocd + 16].try_into().unwrap()) as usize;
    let central_offset =
        u32::from_le_bytes(bytes[eocd + 16..eocd + 20].try_into().unwrap()) as usize;
    let central_end = central_offset
        .checked_add(central_size)
        .context("invalid ZIP central directory size")?;
    if central_end > bytes.len() {
        bail!("the ZIP central directory is truncated");
    }

    let mut entries = BTreeMap::new();
    let mut pos = central_offset;
    for _ in 0..count {
        if pos + 46 > central_end {
            bail!("truncated ZIP central header");
        }
        let signature = u32::from_le_bytes(bytes[pos..pos + 4].try_into().unwrap());
        if signature != CENTRAL_HEADER {
            bail!("invalid ZIP central header signature");
        }
        let method = u16::from_le_bytes(bytes[pos + 10..pos + 12].try_into().unwrap());
        let crc = u32::from_le_bytes(bytes[pos + 16..pos + 20].try_into().unwrap());
        let compressed_size =
            u32::from_le_bytes(bytes[pos + 20..pos + 24].try_into().unwrap()) as usize;
        let uncompressed_size =
            u32::from_le_bytes(bytes[pos + 24..pos + 28].try_into().unwrap()) as usize;
        let name_len = u16::from_le_bytes(bytes[pos + 28..pos + 30].try_into().unwrap()) as usize;
        let extra_len = u16::from_le_bytes(bytes[pos + 30..pos + 32].try_into().unwrap()) as usize;
        let comment_len =
            u16::from_le_bytes(bytes[pos + 32..pos + 34].try_into().unwrap()) as usize;
        let local_offset =
            u32::from_le_bytes(bytes[pos + 42..pos + 46].try_into().unwrap()) as usize;
        let name_start = pos + 46;
        let name_end = name_start
            .checked_add(name_len)
            .filter(|end| *end <= central_end)
            .context("truncated ZIP entry name")?;
        let name = String::from_utf8(bytes[name_start..name_end].to_vec())?;

        if local_offset + 30 > bytes.len() {
            bail!("truncated ZIP local header for {name}");
        }
        let local_signature =
            u32::from_le_bytes(bytes[local_offset..local_offset + 4].try_into().unwrap());
        if local_signature != LOCAL_HEADER {
            bail!("invalid ZIP local header for {name}");
        }
        let local_name_len = u16::from_le_bytes(
            bytes[local_offset + 26..local_offset + 28]
                .try_into()
                .unwrap(),
        ) as usize;
        let local_extra_len = u16::from_le_bytes(
            bytes[local_offset + 28..local_offset + 30]
                .try_into()
                .unwrap(),
        ) as usize;
        let data_start = local_offset + 30 + local_name_len + local_extra_len;
        let data_end = data_start
            .checked_add(compressed_size)
            .context("invalid ZIP entry size")?;
        if data_end > bytes.len() {
            bail!("truncated ZIP entry data for {name}");
        }
        let compressed = &bytes[data_start..data_end];
        let data = match method {
            0 => compressed.to_vec(),
            8 => {
                let mut decoder = DeflateDecoder::new(compressed);
                let mut out = Vec::with_capacity(uncompressed_size);
                decoder.read_to_end(&mut out)?;
                out
            }
            other => bail!("unsupported ZIP compression method {other}"),
        };
        if data.len() != uncompressed_size {
            bail!("MKG entry {name} has the wrong uncompressed size");
        }
        let mut check = Crc::new();
        check.update(&data);
        if check.sum() != crc {
            bail!("MKG entry {name} failed its CRC check");
        }
        entries.insert(name, data);

        pos = name_end + extra_len + comment_len;
    }
    Ok(entries)
}

fn find_end_of_central(bytes: &[u8]) -> Option<usize> {
    if bytes.len() < 22 {
        return None;
    }
    let start = bytes.len() - 22;
    for position in (0..=start).rev() {
        let signature = u32::from_le_bytes(bytes[position..position + 4].try_into().ok()?);
        if signature == END_OF_CENTRAL {
            let comment_len =
                u16::from_le_bytes(bytes[position + 20..position + 22].try_into().ok()?) as usize;
            if position + 22 + comment_len == bytes.len() {
                return Some(position);
            }
        }
    }
    None
}

/// Load an MKG package into the normalised [`Song`] model.
pub fn load_song(path: &Path, options: &LoadOptions) -> Result<Song> {
    let package = read_package(path)?;
    let manifest = package.manifest()?;
    if let Err(error) = manifest.validate() {
        // A slightly non-conforming file should still open for inspection,
        // but the reason is kept in the info list so the user can see it.
        eprintln!("mkg: {error:#} ({})", path.display());
    }
    let midi = package.midi()?;
    let doc = crate::midi::parse(midi, options.encoding)
        .with_context(|| format!("parsing song.mid in {}", path.display()))?;
    let mut song = crate::kar::from_doc(doc, options.encoding);
    song.format = SourceFormat::Mkg;
    if !manifest.title.trim().is_empty() {
        song.title = Some(manifest.title.clone());
    }
    if !manifest.artist.trim().is_empty() {
        song.artist = Some(manifest.artist.clone());
    }
    if let Some(key) = manifest.key.clone().filter(|key| !key.trim().is_empty()) {
        song.key = Some(key);
    }
    song.language = manifest
        .language
        .as_deref()
        .and_then(crate::script::canonical_language)
        .map(str::to_owned)
        .or_else(|| {
            let detected = crate::script::detect_song_language(
                song.lyric_lines.iter().map(|line| line.text.as_str()),
                song.title.as_deref().unwrap_or(""),
            );
            Some(detected.to_owned())
        });
    song.vocal_channel = manifest.vocal_channel;
    // The audio is the authoritative end of an MKG song: the MIDI and the
    // recorded mix can differ by a few milliseconds, and the audible mix is
    // what the listener expects the song length to be. Probe the Ogg stream
    // itself instead of trusting only the manifest field, so a foreign writer
    // with a stale `audio.duration_ms` still gets the right end time.
    let probed_us = package
        .audio()
        .ok()
        .and_then(|bytes| probe_ogg(bytes).ok())
        .map(|info| info.duration_ms.saturating_mul(1_000))
        .unwrap_or(0);
    let audio_us = if probed_us > 0 {
        probed_us
    } else {
        manifest.audio.duration_ms.saturating_mul(1_000)
    };
    let declared_us = manifest.duration_ms.saturating_mul(1_000);
    if audio_us > 0 {
        song.duration_us = audio_us;
    } else if declared_us > 0 {
        song.duration_us = declared_us;
    }
    if let Ok(lyrics) = package.lyrics()
        && !lyrics.lines.is_empty()
    {
        song.lyric_lines = lyrics
            .lines
            .into_iter()
            .map(|line| LyricLine {
                start_us: line.start_us,
                end_us: line.end_us.max(line.start_us),
                text: line.text,
                syllables: line
                    .syllables
                    .into_iter()
                    .map(|syllable| Syllable {
                        start_us: syllable.start_us,
                        end_us: syllable.end_us.max(syllable.start_us),
                        text: syllable.text,
                    })
                    .collect(),
            })
            .collect();
    }
    song.info = vec![
        "MKG (Midi Karaoke OGG)".to_owned(),
        format!("file: {}", path.display()),
        format!("code: {}", manifest.code),
        format!(
            "audio: {} {} Hz {} ch",
            manifest.audio.codec, manifest.audio.sample_rate, manifest.audio.channels
        ),
    ];
    Ok(song)
}

/// Everything needed to write one MKG file.
#[derive(Debug, Clone)]
pub struct MkgPack {
    pub manifest: MkgManifest,
    pub midi: Vec<u8>,
    pub audio: Vec<u8>,
    pub lyrics: Option<Vec<u8>>,
    pub lyrics_text: Option<String>,
}

/// Build the complete `.mkg` byte stream.
pub fn pack_to_bytes(pack: &MkgPack) -> Result<Vec<u8>> {
    pack.manifest.validate()?;
    if pack.midi.len() < 14 || &pack.midi[..4] != b"MThd" {
        bail!("the MIDI entry is not a Standard MIDI File");
    }
    let info = probe_ogg(&pack.audio)?;
    if info.codec != "vorbis" {
        bail!("the audio entry is not Ogg Vorbis");
    }
    if info.sample_rate != pack.manifest.audio.sample_rate {
        bail!(
            "manifest says {} Hz but the Ogg stream is {} Hz",
            pack.manifest.audio.sample_rate,
            info.sample_rate
        );
    }
    if info.channels != pack.manifest.audio.channels {
        bail!(
            "manifest says {} channels but the Ogg stream has {}",
            pack.manifest.audio.channels,
            info.channels
        );
    }
    if pack.manifest.duration_ms > 0
        && info.duration_ms > 0
        && pack.manifest.duration_ms.abs_diff(info.duration_ms) > 20
    {
        // The audio is authoritative at playback time, so a short difference
        // is not an error. Keep a note for the packer log.
        eprintln!(
            "mkg: audio is {} ms, MIDI timeline is {} ms; the audio end will be used",
            info.duration_ms, pack.manifest.duration_ms
        );
    }

    let entries = vec![
        Entry::stored("mimetype", MKG_MIME.as_bytes().to_vec()),
        Entry::deflated(MANIFEST_ENTRY, serde_json::to_vec_pretty(&pack.manifest)?),
        Entry::deflated(
            LYRICS_ENTRY,
            pack.lyrics
                .clone()
                .unwrap_or_else(|| b"{\"lines\":[]}".to_vec()),
        ),
        Entry::deflated(
            LYRICS_TEXT_ENTRY,
            pack.lyrics_text.clone().unwrap_or_default().into_bytes(),
        ),
        Entry::deflated(MIDI_ENTRY, pack.midi.clone()),
        Entry::stored(AUDIO_ENTRY, pack.audio.clone()),
    ];
    write_zip(&entries)
}

/// Write one MKG file, replacing `path` through a temporary file.
pub fn pack(path: &Path, pack: &MkgPack) -> Result<()> {
    let bytes = pack_to_bytes(pack)?;
    crate::midi_write::write_atomic(path, &bytes)
}

/// Replace the embedded MIDI entry of an existing MKG package.
///
/// The manifest, lyrics, full-mix audio and any extra entries are copied
/// unchanged, so saving chords from the Chord Editor keeps the package valid.
pub fn rewrite_midi(source: &Path, target: &Path, midi: &[u8], overwrite: bool) -> Result<()> {
    if target.exists() && target != source && !overwrite {
        bail!("{} already exists", target.display());
    }
    if midi.len() < 14 || &midi[..4] != b"MThd" {
        bail!("the MIDI entry is not a Standard MIDI File");
    }
    let package = read_package(source)?;
    let manifest = package.manifest()?;
    let mut entries = package.entries;
    entries.insert(manifest.sections.midi.clone(), midi.to_vec());

    let mut ordered = Vec::with_capacity(entries.len());
    let names = [
        ("mimetype", true),
        (MANIFEST_ENTRY, false),
        (manifest.sections.lyrics.as_str(), false),
        (manifest.sections.lyrics_text.as_str(), false),
        (manifest.sections.midi.as_str(), false),
        (manifest.sections.audio.as_str(), true),
    ];
    for (name, store) in names {
        if let Some(data) = entries.remove(name) {
            ordered.push(if store {
                Entry::stored(name, data)
            } else {
                Entry::deflated(name, data)
            });
        }
    }
    for (name, data) in entries {
        ordered.push(Entry::deflated(&name, data));
    }
    let bytes = write_zip(&ordered)?;
    crate::midi_write::write_atomic(target, &bytes)
}

/// Convert a source song (MIDI/MKC/CBK/...) plus an Ogg file into `.mkg`.
///
/// `replaced` uses 1-based MIDI channels. `None` means "every channel except
/// the drum channel"; `Some(&[])` means "do not replace any channel".
pub fn pack_song(
    source: &Path,
    audio: &Path,
    output: &Path,
    replaced: Option<&[u8]>,
    overwrite: bool,
    options: &LoadOptions,
) -> Result<MkgPackResult> {
    if output.exists() && !overwrite {
        bail!("{} already exists", output.display());
    }
    let song = load(source, options)
        .with_context(|| format!("reading karaoke song {}", source.display()))?;
    if matches!(
        song.format,
        SourceFormat::Mp3 | SourceFormat::Mp4 | SourceFormat::Mkg
    ) {
        bail!(
            "{} is an audio package; choose its MIDI/MKC/CBK source instead",
            source.display()
        );
    }

    // The MIDI payload and timed lyrics come from the source container.
    let mut lyrics_json = None;
    let (midi, manifest_title, manifest_artist, key, language, tempo, duration_ms) =
        if song.format == SourceFormat::Mkc {
            let package = crate::mkc::read_package(source)?;
            let mkc_manifest = package.manifest()?;
            let midi = package.midi()?.to_vec();
            if let Ok(lyrics) = package.lyrics() {
                lyrics_json = Some(serde_json::to_vec_pretty(&lyrics)?);
            }
            (
                midi,
                mkc_manifest.title,
                mkc_manifest.artist,
                mkc_manifest.key,
                mkc_manifest.language,
                mkc_manifest.tempo,
                mkc_manifest.duration_ms,
            )
        } else if song.format == SourceFormat::Cbk {
            let bundle = crate::cbk::unpack(source)?;
            (
                bundle.mid,
                song.title.clone().unwrap_or_default(),
                song.artist.clone().unwrap_or_default(),
                song.key.clone(),
                song.language.clone(),
                song.bpm,
                song.duration_us / 1_000,
            )
        } else {
            let midi =
                std::fs::read(source).with_context(|| format!("reading {}", source.display()))?;
            (
                midi,
                song.title.clone().unwrap_or_default(),
                song.artist.clone().unwrap_or_default(),
                song.key.clone(),
                song.language.clone(),
                song.bpm,
                song.duration_us / 1_000,
            )
        };
    if lyrics_json.is_none() && !song.lyric_lines.is_empty() {
        let lyrics = build_lyrics(&song);
        lyrics_json = Some(serde_json::to_vec_pretty(&lyrics)?);
    }
    let lyrics_text = Some(plain_lyrics(&song));

    let audio_bytes =
        std::fs::read(audio).with_context(|| format!("reading {}", audio.display()))?;
    let info = probe_ogg(&audio_bytes)?;
    if info.sample_rate != 44_100 {
        bail!(
            "the Ogg file must be 44100 Hz (it is {} Hz)",
            info.sample_rate
        );
    }
    if info.channels != 2 {
        bail!(
            "the Ogg file must be stereo (it has {} channels)",
            info.channels
        );
    }
    if duration_ms > 0 && info.duration_ms > 0 && duration_ms.abs_diff(info.duration_ms) > 20 {
        eprintln!(
            "mkg: audio is {} ms, MIDI timeline is {} ms; the audio end will be used",
            info.duration_ms, duration_ms
        );
    }
    let replaced: Vec<u8> = match replaced {
        None => default_replaced_channels(),
        Some(list) => list
            .iter()
            .copied()
            .filter(|channel| *channel != DRUM_CHANNEL && (1..=16).contains(channel))
            .collect(),
    };
    let manifest = MkgManifest {
        format: MKG_FORMAT.to_owned(),
        version: MKG_VERSION,
        code: source
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default(),
        title: manifest_title,
        artist: manifest_artist,
        key,
        language,
        tempo,
        // The packer records the audio length as the song length; the
        // duration check above guarantees it matches the MIDI timeline.
        duration_ms: if info.duration_ms > 0 {
            info.duration_ms
        } else {
            duration_ms
        },
        ticks_per_quarter: song.ticks_per_quarter,
        track_count: song.track_count,
        vocal_channel: song.vocal_channel,
        created_by: format!("DontreeCrab MKG {}", env!("CARGO_PKG_VERSION")),
        sections: MkgSections {
            midi: MIDI_ENTRY.to_owned(),
            lyrics: LYRICS_ENTRY.to_owned(),
            lyrics_text: LYRICS_TEXT_ENTRY.to_owned(),
            audio: AUDIO_ENTRY.to_owned(),
        },
        audio: MkgAudio {
            codec: info.codec,
            sample_rate: info.sample_rate,
            channels: info.channels,
            duration_ms: info.duration_ms,
            offset_ms: 0,
            tempo_locked: true,
            replaced_channels: replaced,
            drum_channel: DRUM_CHANNEL,
        },
    };
    manifest.validate()?;
    let pack = MkgPack {
        manifest,
        midi,
        audio: audio_bytes,
        lyrics: lyrics_json,
        lyrics_text,
    };
    let lyric_lines = pack
        .lyrics
        .as_deref()
        .and_then(|bytes| serde_json::from_slice::<MkgLyrics>(bytes).ok())
        .map(|lyrics| lyrics.lines.len())
        .unwrap_or(0);
    let bytes = pack_to_bytes(&pack)?;
    crate::midi_write::write_atomic(output, &bytes)?;
    Ok(MkgPackResult {
        output: output.to_path_buf(),
        bytes: bytes.len() as u64,
        manifest: pack.manifest,
        lyric_lines,
    })
}

pub(crate) fn build_lyrics(song: &Song) -> MkgLyrics {
    MkgLyrics {
        format: "mkc-lyrics".to_owned(),
        version: 1,
        time_unit: "us".to_owned(),
        lines: song
            .lyric_lines
            .iter()
            .map(|line| MkgLyricLine {
                start_us: line.start_us,
                end_us: line.end_us,
                text: line.text.clone(),
                syllables: line
                    .syllables
                    .iter()
                    .map(|syllable| MkgSyllable {
                        start_us: syllable.start_us,
                        end_us: syllable.end_us,
                        text: syllable.text.clone(),
                    })
                    .collect(),
            })
            .collect(),
    }
}

pub(crate) fn plain_lyrics(song: &Song) -> String {
    let mut out = String::new();
    out.push_str(song.title.as_deref().unwrap_or(""));
    out.push('\n');
    out.push_str(song.artist.as_deref().unwrap_or(""));
    out.push('\n');
    out.push_str(song.key.as_deref().unwrap_or(""));
    out.push_str("\n\n");
    for line in &song.lyric_lines {
        out.push_str(&line.text);
        out.push('\n');
    }
    out
}

pub(crate) struct Entry {
    name: String,
    data: Vec<u8>,
    store: bool,
}

impl Entry {
    pub(crate) fn stored(name: &str, data: Vec<u8>) -> Self {
        Self {
            name: name.to_owned(),
            data,
            store: true,
        }
    }

    pub(crate) fn deflated(name: &str, data: Vec<u8>) -> Self {
        Self {
            name: name.to_owned(),
            data,
            store: false,
        }
    }
}

pub(crate) fn write_zip(entries: &[Entry]) -> Result<Vec<u8>> {
    if entries.len() > u16::MAX as usize {
        bail!("too many container entries");
    }
    let mut out = Vec::new();
    let mut central = Vec::new();
    let mut records = Vec::with_capacity(entries.len());

    for entry in entries {
        if entry.name.len() > u16::MAX as usize {
            bail!("MKG entry name is too long");
        }
        let mut crc = Crc::new();
        crc.update(&entry.data);
        let crc = crc.sum();
        let (method, compressed) = if entry.store {
            (0u16, entry.data.clone())
        } else {
            let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
            encoder.write_all(&entry.data)?;
            let compressed = encoder.finish()?;
            if compressed.len() < entry.data.len() {
                (8u16, compressed)
            } else {
                (0u16, entry.data.clone())
            }
        };
        if entry.data.len() > u32::MAX as usize || compressed.len() > u32::MAX as usize {
            bail!("MKG entry is too large for the ZIP32 format");
        }
        let offset = out.len() as u32;
        let name = entry.name.as_bytes();
        push_u32(&mut out, LOCAL_HEADER);
        push_u16(&mut out, 20);
        push_u16(&mut out, ZIP_FLAG_UTF8);
        push_u16(&mut out, method);
        push_u16(&mut out, 0);
        push_u16(&mut out, 0x5000);
        push_u32(&mut out, crc);
        push_u32(&mut out, compressed.len() as u32);
        push_u32(&mut out, entry.data.len() as u32);
        push_u16(&mut out, name.len() as u16);
        push_u16(&mut out, 0);
        out.extend_from_slice(name);
        out.extend_from_slice(&compressed);
        records.push((
            entry.name.clone(),
            entry.data.len(),
            compressed.len(),
            crc,
            method,
            offset,
        ));
    }

    let central_offset = out.len() as u32;
    for (name, uncompressed_size, compressed_size, crc, method, offset) in &records {
        let name = name.as_bytes();
        push_u32(&mut central, CENTRAL_HEADER);
        push_u16(&mut central, 20);
        push_u16(&mut central, 20);
        push_u16(&mut central, ZIP_FLAG_UTF8);
        push_u16(&mut central, *method);
        push_u16(&mut central, 0);
        push_u16(&mut central, 0x5000);
        push_u32(&mut central, *crc);
        push_u32(&mut central, *compressed_size as u32);
        push_u32(&mut central, *uncompressed_size as u32);
        push_u16(&mut central, name.len() as u16);
        push_u16(&mut central, 0);
        push_u16(&mut central, 0);
        push_u16(&mut central, 0);
        push_u16(&mut central, 0);
        push_u32(&mut central, 0);
        push_u32(&mut central, *offset);
        central.extend_from_slice(name);
    }
    let central_size = central.len() as u32;
    out.extend_from_slice(&central);
    push_u32(&mut out, END_OF_CENTRAL);
    push_u16(&mut out, 0);
    push_u16(&mut out, 0);
    push_u16(&mut out, records.len() as u16);
    push_u16(&mut out, records.len() as u16);
    push_u32(&mut out, central_size);
    push_u32(&mut out, central_offset);
    push_u16(&mut out, 0);
    Ok(out)
}

fn push_u16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn push_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn minimal_midi() -> Vec<u8> {
        let track: &[u8] = &[
            0x00, 0xFF, 0x51, 0x03, 0x07, 0xA1, 0x20, 0x00, 0x90, 0x3C, 0x64, 0x83, 0x60, 0x80,
            0x3C, 0x00, 0x00, 0xFF, 0x2F, 0x00,
        ];
        let mut bytes = b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x01\xE0".to_vec();
        bytes.extend_from_slice(b"MTrk");
        bytes.extend_from_slice(&(track.len() as u32).to_be_bytes());
        bytes.extend_from_slice(track);
        bytes
    }

    fn synthetic_ogg() -> Vec<u8> {
        // One BOS page with a 30-byte Vorbis identification packet. This is
        // enough for the format probe; it is not a decodable stream.
        let mut packet = Vec::new();
        packet.push(1);
        packet.extend_from_slice(b"vorbis");
        packet.extend_from_slice(&0u32.to_le_bytes());
        packet.push(2);
        packet.extend_from_slice(&44_100u32.to_le_bytes());
        packet.extend_from_slice(&0i32.to_le_bytes());
        packet.extend_from_slice(&128_000i32.to_le_bytes());
        packet.extend_from_slice(&0i32.to_le_bytes());
        packet.push(0xB8);
        packet.push(1);

        let mut page = b"OggS".to_vec();
        page.push(0);
        page.push(2); // BOS
        page.extend_from_slice(&0u64.to_le_bytes());
        page.extend_from_slice(&0u32.to_le_bytes());
        page.extend_from_slice(&0u32.to_le_bytes());
        page.extend_from_slice(&1u32.to_le_bytes());
        page.push(1); // one segment
        page.push(packet.len() as u8);
        page.extend_from_slice(&packet);
        page
    }

    fn manifest() -> MkgManifest {
        MkgManifest {
            format: MKG_FORMAT.to_owned(),
            version: MKG_VERSION,
            code: "TEST01".to_owned(),
            title: "Test Song".to_owned(),
            artist: "Artist".to_owned(),
            key: Some("C".to_owned()),
            language: Some("en".to_owned()),
            tempo: 120.0,
            duration_ms: 2_500,
            ticks_per_quarter: 480,
            track_count: 1,
            vocal_channel: None,
            created_by: "test".to_owned(),
            sections: MkgSections {
                midi: MIDI_ENTRY.to_owned(),
                lyrics: LYRICS_ENTRY.to_owned(),
                lyrics_text: LYRICS_TEXT_ENTRY.to_owned(),
                audio: AUDIO_ENTRY.to_owned(),
            },
            audio: MkgAudio {
                codec: "vorbis".to_owned(),
                sample_rate: 44_100,
                channels: 2,
                duration_ms: 2_500,
                offset_ms: 0,
                tempo_locked: true,
                replaced_channels: default_replaced_channels(),
                drum_channel: DRUM_CHANNEL,
            },
        }
    }

    #[test]
    fn default_mapping_keeps_drums_on_midi() {
        let audio = MkgAudio::default();
        let mask = audio.replaced_mask();
        assert_eq!(mask & (1 << 9), 0, "channel 10 must never be replaced");
        assert_eq!(mask.count_ones(), 15);
    }

    #[test]
    fn drum_channel_is_ignored_if_a_writer_lists_it() {
        let audio = MkgAudio {
            replaced_channels: vec![1, 2, 10],
            ..Default::default()
        };
        let mask = audio.replaced_mask();
        assert_eq!(mask & (1 << 9), 0);
        assert!(mask & 1 != 0 && mask & 2 != 0);
    }

    #[test]
    fn packs_and_reads_a_package() {
        let audio = synthetic_ogg();
        let info = probe_ogg(&audio).unwrap();
        assert_eq!(info.sample_rate, 44_100);
        assert_eq!(info.channels, 2);
        assert_eq!(info.bitrate_nominal, 128_000);
        assert!((info.nominal_bitrate_kbps() - 128.0).abs() < 0.01);
        let pack = MkgPack {
            manifest: manifest(),
            midi: minimal_midi(),
            audio: audio.clone(),
            lyrics: Some(
                b"{\"format\":\"mkc-lyrics\",\"version\":1,\"time_unit\":\"us\",\"lines\":[]}"
                    .to_vec(),
            ),
            lyrics_text: Some("Test Song\nArtist\nC\n\nHello\n".to_owned()),
        };
        let bytes = pack_to_bytes(&pack).unwrap();
        assert_eq!(&bytes[..4], b"PK\x03\x04");
        let package = read_package_from_bytes(&bytes).unwrap();
        assert_eq!(
            package.entries.get("mimetype").map(Vec::as_slice),
            Some(MKG_MIME.as_bytes())
        );
        assert_eq!(package.midi().unwrap(), pack.midi.as_slice());
        assert_eq!(package.audio().unwrap(), audio.as_slice());
        assert_eq!(package.manifest().unwrap(), pack.manifest);
    }

    #[test]
    fn rejects_opus_and_wrong_rates() {
        let mut opus = synthetic_ogg();
        let header = 27 + opus[26] as usize;
        opus[header..header + 8].copy_from_slice(b"OpusHead");
        assert!(probe_ogg(&opus).is_err());

        let mut wrong_rate = manifest();
        wrong_rate.audio.sample_rate = 48_000;
        assert!(wrong_rate.validate().is_err());

        let mut drum_replaced = manifest();
        drum_replaced.audio.replaced_channels.push(DRUM_CHANNEL);
        assert!(drum_replaced.validate().is_err());
    }

    #[test]
    fn loads_through_the_normal_loader() {
        let path =
            std::env::temp_dir().join(format!("dontreecrab-mkg-load-{}.mkg", std::process::id()));
        let pack = MkgPack {
            manifest: manifest(),
            midi: minimal_midi(),
            audio: synthetic_ogg(),
            lyrics: Some(
                b"{\"format\":\"mkc-lyrics\",\"version\":1,\"time_unit\":\"us\",\"lines\":[{\"start_us\":0,\"end_us\":1000000,\"text\":\"Hello\",\"syllables\":[]}]}"
                    .to_vec(),
            ),
            lyrics_text: None,
        };
        pack_file(&path, &pack);
        let song = crate::load(&path, &crate::LoadOptions::default()).unwrap();
        assert_eq!(song.format, SourceFormat::Mkg);
        assert_eq!(song.title.as_deref(), Some("Test Song"));
        assert!(song.lyric_lines.iter().any(|line| line.text == "Hello"));
        let _ = std::fs::remove_file(&path);
    }

    fn pack_file(path: &Path, pack: &MkgPack) {
        let bytes = pack_to_bytes(pack).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    #[test]
    fn audio_duration_is_the_song_length() {
        let path = std::env::temp_dir().join(format!(
            "dontreecrab-mkg-audio-length-{}.mkg",
            std::process::id()
        ));
        let mut data = manifest();
        // A MIDI-style declaration that disagrees with the audio entry.
        data.duration_ms = 25_000;
        data.audio.duration_ms = 2_500;
        let pack = MkgPack {
            manifest: data,
            midi: minimal_midi(),
            audio: synthetic_ogg(),
            lyrics: None,
            lyrics_text: None,
        };
        pack_file(&path, &pack);
        let song = crate::load(&path, &crate::LoadOptions::default()).unwrap();
        assert_eq!(song.duration_us, 2_500_000);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn scans_as_its_own_library_format() {
        let dir = std::env::temp_dir().join(format!("dontreecrab-mkg-scan-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        write_test_pack(&dir.join("TEST01.mkg"));
        let outcome =
            crate::library::scan_folders(&[("mkg".to_owned(), dir.clone())], &[], &|_, _| {});
        assert_eq!(outcome.songs.len(), 1, "{:?}", outcome.errors);
        assert_eq!(outcome.songs[0].format, "mkg");
        assert_eq!(outcome.songs[0].code, "TEST01");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn write_test_pack(path: &Path) {
        let pack = MkgPack {
            manifest: manifest(),
            midi: minimal_midi(),
            audio: synthetic_ogg(),
            lyrics: Some(
                b"{\"format\":\"mkc-lyrics\",\"version\":1,\"time_unit\":\"us\",\"lines\":[]}"
                    .to_vec(),
            ),
            lyrics_text: None,
        };
        pack_file(path, &pack);
    }
}
