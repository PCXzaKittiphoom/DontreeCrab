//! GTMID (Guitar MIDI) container support.
//!
//! A `.gtmid` file is a ZIP container like MKG, but the audio tracks are
//! layered guitar stems. Up to three Ogg Vorbis files replace the fixed GM
//! guitar programs 25–32; the player filters MIDI notes by program change.
//!
//! ```text
//! mimetype
//! manifest.json
//! song.mid
//! lyrics.json
//! lyrics.txt
//! audio1.ogg
//! audio2.ogg
//! audio3.ogg   (optional)
//! ```

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::model::{LyricLine, SourceFormat, Syllable};

pub const GTMID_FORMAT: &str = "GTMID";
pub const GTMID_VERSION: u32 = 1;
pub const GTMID_MIME: &str = "application/vnd.dontreecrab.gtmid+zip";
pub const GTMID_EXTENSION: &str = "gtmid";
pub const MANIFEST_ENTRY: &str = "manifest.json";
pub const MIDI_ENTRY: &str = "song.mid";
pub const LYRICS_ENTRY: &str = "lyrics.json";
pub const LYRICS_TEXT_ENTRY: &str = "lyrics.txt";
pub const AUDIO_ENTRIES: [&str; 3] = ["audio1.ogg", "audio2.ogg", "audio3.ogg"];

/// GM programs replaced by the live guitar audio. 1-based General MIDI numbers.
pub const GUITAR_PROGRAMS: [u8; 8] = [25, 26, 27, 28, 29, 30, 31, 32];

/// True for the fixed GM guitar programs (1-based, as written in the UI).
pub fn is_guitar_program(program_1based: u8) -> bool {
    GUITAR_PROGRAMS.contains(&program_1based)
}

/// True for the fixed guitar programs using the 0-based values stored in MIDI
/// program-change events (24–31).
pub fn is_guitar_program_0based(program: u8) -> bool {
    (24..=31).contains(&program)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GtmidManifest {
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
    /// The fixed program list, stored so future readers can verify the rule.
    #[serde(default = "default_guitar_programs")]
    pub guitar_programs: Vec<u8>,
    #[serde(default)]
    pub sections: GtmidSections,
    #[serde(default)]
    pub audio_slots: Vec<GtmidAudioSlot>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GtmidSections {
    pub midi: String,
    pub lyrics: String,
    pub lyrics_text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GtmidAudioSlot {
    pub entry: String,
    #[serde(default)]
    pub label: String,
    #[serde(default = "default_codec")]
    pub codec: String,
    #[serde(default = "default_sample_rate")]
    pub sample_rate: u32,
    #[serde(default = "default_channels")]
    pub channels: u16,
    #[serde(default)]
    pub duration_ms: u64,
    #[serde(default)]
    pub offset_ms: i32,
    #[serde(default = "default_true")]
    pub tempo_locked: bool,
}

impl GtmidAudioSlot {
    /// Audio channel this slot belongs to, 0-based (Audio 1 = 0).
    ///
    /// The entry name is authoritative (`audio3.ogg`); older packages fall back
    /// to a number in the label (`Audio 3`).
    pub fn channel_index(&self) -> Option<usize> {
        if let Some(index) = AUDIO_ENTRIES
            .iter()
            .position(|entry| entry.eq_ignore_ascii_case(&self.entry))
        {
            return Some(index);
        }
        let digits: String = self
            .label
            .chars()
            .filter(|ch| ch.is_ascii_digit())
            .collect();
        digits
            .parse::<usize>()
            .ok()
            .and_then(|number| number.checked_sub(1))
            .filter(|index| *index < AUDIO_ENTRIES.len())
    }
}

impl Default for GtmidSections {
    fn default() -> Self {
        Self {
            midi: MIDI_ENTRY.to_owned(),
            lyrics: LYRICS_ENTRY.to_owned(),
            lyrics_text: LYRICS_TEXT_ENTRY.to_owned(),
        }
    }
}

impl Default for GtmidManifest {
    fn default() -> Self {
        Self {
            format: GTMID_FORMAT.to_owned(),
            version: GTMID_VERSION,
            code: String::new(),
            title: String::new(),
            artist: String::new(),
            key: None,
            language: None,
            tempo: 0.0,
            duration_ms: 0,
            ticks_per_quarter: 0,
            track_count: 0,
            vocal_channel: None,
            created_by: String::new(),
            guitar_programs: default_guitar_programs(),
            sections: GtmidSections::default(),
            audio_slots: Vec::new(),
        }
    }
}

fn default_guitar_programs() -> Vec<u8> {
    GUITAR_PROGRAMS.to_vec()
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

impl GtmidManifest {
    pub fn validate(&self) -> Result<()> {
        if self.format != GTMID_FORMAT {
            bail!("not a GTMID manifest");
        }
        if self.version == 0 || self.version > GTMID_VERSION {
            bail!("unsupported GTMID version {}", self.version);
        }
        if self.guitar_programs != GUITAR_PROGRAMS {
            bail!("GTMID guitar program list must be 25–32");
        }
        if self.audio_slots.is_empty() || self.audio_slots.len() > 3 {
            bail!("GTMID needs 1–3 audio slots");
        }
        let mut seen = std::collections::BTreeSet::new();
        for slot in &self.audio_slots {
            if slot.entry.is_empty() {
                bail!("GTMID audio slot has an empty entry name");
            }
            if !seen.insert(slot.entry.as_str()) {
                bail!("duplicate GTMID audio entry {}", slot.entry);
            }
            if !slot.codec.eq_ignore_ascii_case("vorbis") {
                bail!("GTMID audio must be Ogg Vorbis (found {})", slot.codec);
            }
            if slot.sample_rate != 44_100 {
                bail!(
                    "GTMID audio must be 44100 Hz (found {} Hz)",
                    slot.sample_rate
                );
            }
            if slot.channels != 2 {
                bail!(
                    "GTMID audio must be stereo (found {} channels)",
                    slot.channels
                );
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct GtmidPackage {
    entries: BTreeMap<String, Vec<u8>>,
}

#[derive(Debug, Clone)]
pub struct GtmidPack {
    pub manifest: GtmidManifest,
    pub midi: Vec<u8>,
    pub lyrics: Option<Vec<u8>>,
    pub lyrics_text: Option<String>,
    /// One entry per `manifest.audio_slots` item, in the same order.
    pub audio: Vec<Vec<u8>>,
}

#[derive(Debug, Clone)]
pub struct GtmidPackResult {
    pub output: std::path::PathBuf,
    pub bytes: u64,
    pub manifest: GtmidManifest,
    pub lyric_lines: usize,
}

pub fn read_package(path: &Path) -> Result<GtmidPackage> {
    let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    read_package_from_bytes(&bytes)
}

pub fn read_package_from_bytes(bytes: &[u8]) -> Result<GtmidPackage> {
    let entries = crate::mkg::read_zip_entries(bytes).context("reading the GTMID ZIP archive")?;
    if entries.is_empty() {
        bail!("not a GTMID/ZIP file");
    }
    if entries.get("mimetype").map(Vec::as_slice) != Some(GTMID_MIME.as_bytes()) {
        bail!("not a GTMID package (bad mimetype)");
    }
    Ok(GtmidPackage { entries })
}

impl GtmidPackage {
    pub fn manifest(&self) -> Result<GtmidManifest> {
        let bytes = self
            .entries
            .get(MANIFEST_ENTRY)
            .ok_or_else(|| anyhow::anyhow!("GTMID is missing {MANIFEST_ENTRY}"))?;
        let manifest: GtmidManifest =
            serde_json::from_slice(bytes).context("reading the GTMID manifest JSON")?;
        if manifest.format != GTMID_FORMAT {
            bail!("not a GTMID manifest");
        }
        if manifest.version == 0 || manifest.version > GTMID_VERSION {
            bail!(
                "GTMID version {} is newer than this reader ({GTMID_VERSION})",
                manifest.version
            );
        }
        Ok(manifest)
    }

    pub fn midi(&self) -> Result<&[u8]> {
        self.entry(&self.manifest()?.sections.midi)
    }

    pub fn lyrics(&self) -> Result<crate::mkc::MkcLyrics> {
        let name = self.manifest()?.sections.lyrics;
        let bytes = self.entry(&name)?;
        serde_json::from_slice(bytes).context("reading GTMID lyrics.json")
    }

    pub fn lyrics_text(&self) -> Result<String> {
        let name = self.manifest()?.sections.lyrics_text;
        let bytes = self.entry(&name)?;
        String::from_utf8(bytes.to_vec()).context("GTMID lyrics.txt is not UTF-8")
    }

    /// Audio entries in manifest order, with their metadata.
    pub fn audio_slots(&self) -> Result<Vec<(GtmidAudioSlot, &[u8])>> {
        let manifest = self.manifest()?;
        manifest
            .audio_slots
            .into_iter()
            .map(|slot| {
                let bytes = self
                    .entries
                    .get(&slot.entry)
                    .map(Vec::as_slice)
                    .ok_or_else(|| anyhow::anyhow!("GTMID is missing {}", slot.entry))?;
                Ok((slot, bytes))
            })
            .collect()
    }

    fn entry(&self, name: &str) -> Result<&[u8]> {
        self.entries
            .get(name)
            .map(Vec::as_slice)
            .ok_or_else(|| anyhow::anyhow!("GTMID is missing {name}"))
    }
}

pub fn pack_to_bytes(pack: &GtmidPack) -> Result<Vec<u8>> {
    pack.manifest.validate()?;
    if pack.audio.len() != pack.manifest.audio_slots.len() {
        bail!("GTMID audio payload count does not match the manifest slots");
    }
    let lyrics = pack.lyrics.clone().unwrap_or_else(|| {
        b"{\"format\":\"mkc-lyrics\",\"version\":1,\"time_unit\":\"us\",\"lines\":[]}".to_vec()
    });
    let lyrics_text = pack.lyrics_text.clone().unwrap_or_default();
    let mut entries = vec![
        crate::mkg::Entry::stored("mimetype", GTMID_MIME.as_bytes().to_vec()),
        crate::mkg::Entry::deflated(MANIFEST_ENTRY, serde_json::to_vec_pretty(&pack.manifest)?),
        crate::mkg::Entry::deflated(LYRICS_ENTRY, lyrics),
        crate::mkg::Entry::deflated(LYRICS_TEXT_ENTRY, lyrics_text.into_bytes()),
        crate::mkg::Entry::deflated(MIDI_ENTRY, pack.midi.clone()),
    ];
    for (slot, bytes) in pack.manifest.audio_slots.iter().zip(pack.audio.iter()) {
        entries.push(crate::mkg::Entry::stored(&slot.entry, bytes.clone()));
    }
    crate::mkg::write_zip(&entries)
}

/// Write one GTMID file, replacing `path` through a temporary file.
pub fn pack_file(path: &Path, pack: &GtmidPack) -> Result<()> {
    let bytes = pack_to_bytes(pack)?;
    crate::midi_write::write_atomic(path, &bytes)
}

/// Replace the embedded MIDI entry of an existing GTMID package.
///
/// The manifest, lyrics and guitar audio layers are preserved unchanged.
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
    ];
    for (name, store) in names {
        if let Some(data) = entries.remove(name) {
            ordered.push(if store {
                crate::mkg::Entry::stored(name, data)
            } else {
                crate::mkg::Entry::deflated(name, data)
            });
        }
    }
    for slot in &manifest.audio_slots {
        if let Some(data) = entries.remove(&slot.entry) {
            ordered.push(crate::mkg::Entry::stored(&slot.entry, data));
        }
    }
    for (name, data) in entries {
        ordered.push(crate::mkg::Entry::deflated(&name, data));
    }
    let bytes = crate::mkg::write_zip(&ordered)?;
    crate::midi_write::write_atomic(target, &bytes)
}

/// Load a GTMID package into the normalised [`Song`] model.
pub fn load_song(path: &Path, options: &crate::LoadOptions) -> Result<crate::model::Song> {
    let package = read_package(path)?;
    let manifest = package.manifest()?;
    if let Err(error) = manifest.validate() {
        eprintln!("gtmid: {error:#} ({})", path.display());
    }
    let doc = crate::midi::parse(package.midi()?, options.encoding)
        .with_context(|| format!("parsing song.mid in {}", path.display()))?;
    let mut song = crate::kar::from_doc(doc, options.encoding);
    song.format = SourceFormat::Gtmid;
    // The guitar audio is the playback clock, exactly like MKG: a package
    // whose MIDI timeline is shorter must not end before the audio does (and
    // a longer one must not keep the transport alive after the audio ends).
    // Probe the Ogg entries themselves first so stale or missing
    // `duration_ms` metadata from another writer cannot cut the song short.
    let mut probed_us = 0u64;
    for slot in &manifest.audio_slots {
        if let Ok(bytes) = package.entry(&slot.entry)
            && let Ok(info) = crate::mkg::probe_ogg(bytes)
        {
            probed_us = probed_us.max(info.duration_ms.saturating_mul(1_000));
        }
    }
    let slot_us = manifest
        .audio_slots
        .iter()
        .map(|slot| slot.duration_ms.saturating_mul(1_000))
        .max()
        .unwrap_or(0);
    let declared_us = manifest.duration_ms.saturating_mul(1_000);
    let audio_us = if probed_us > 0 {
        probed_us
    } else if slot_us > 0 {
        slot_us
    } else {
        declared_us
    };
    if audio_us > 0 {
        song.duration_us = audio_us;
    }
    if !manifest.title.trim().is_empty() {
        song.title = Some(manifest.title.clone());
    }
    if !manifest.artist.trim().is_empty() {
        song.artist = Some(manifest.artist.clone());
    }
    if let Some(key) = manifest.key.clone() {
        song.key = Some(key);
    }
    if let Some(language) = manifest.language.clone() {
        song.language = Some(language);
    }
    song.vocal_channel = manifest.vocal_channel;
    let mut info = vec![
        format!("GTMID package: {}", path.display()),
        format!(
            "guitar programs: {}",
            GUITAR_PROGRAMS
                .iter()
                .map(u8::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        ),
    ];
    for slot in &manifest.audio_slots {
        info.push(format!(
            "{}: {} ({} Hz, {} ch, {} ms)",
            slot.entry, slot.label, slot.sample_rate, slot.channels, slot.duration_ms
        ));
    }
    song.info = info;
    if let Ok(lyrics) = package.lyrics() {
        if !lyrics.lines.is_empty() {
            song.lyric_lines = lyrics
                .lines
                .into_iter()
                .map(|line| LyricLine {
                    start_us: line.start_us,
                    end_us: line.end_us,
                    text: line.text,
                    syllables: line
                        .syllables
                        .into_iter()
                        .map(|syllable| Syllable {
                            start_us: syllable.start_us,
                            end_us: syllable.end_us,
                            text: syllable.text,
                        })
                        .collect(),
                })
                .collect();
        }
    }
    Ok(song)
}

/// Pack a source song plus 1–3 guitar Ogg tracks into `.gtmid`.
///
/// The tracks are stored sequentially (`audio1.ogg`, `audio2.ogg`, ...).
/// Use [`pack_song_slots`] when the chosen Audio slot numbers must be kept.
pub fn pack_song(
    source: &Path,
    audio: &[PathBuf],
    output: &Path,
    overwrite: bool,
    options: &crate::LoadOptions,
) -> Result<GtmidPackResult> {
    let slots: Vec<Option<PathBuf>> = audio.iter().cloned().map(Some).collect();
    pack_song_slots(source, &slots, output, overwrite, options)
}

/// Pack a source song plus up to three guitar Ogg tracks, keeping each track
/// in the Audio slot it was chosen for.
///
/// `audio[0]` becomes `audio1.ogg`, `audio[1]` becomes `audio2.ogg` and so on;
/// empty slots are skipped, so `[Some(a), None, Some(c)]` produces a package
/// with Audio 1 and Audio 3 only.
pub fn pack_song_slots(
    source: &Path,
    audio: &[Option<PathBuf>],
    output: &Path,
    overwrite: bool,
    options: &crate::LoadOptions,
) -> Result<GtmidPackResult> {
    if output.exists() && !overwrite {
        bail!("{} already exists", output.display());
    }
    let chosen = audio.iter().filter(|slot| slot.is_some()).count();
    if chosen == 0 || audio.len() > AUDIO_ENTRIES.len() {
        bail!("GTMID needs 1–3 guitar audio tracks");
    }
    let song = crate::load(source, options)
        .with_context(|| format!("reading karaoke song {}", source.display()))?;
    if matches!(
        song.format,
        SourceFormat::Mp3 | SourceFormat::Mp4 | SourceFormat::Mkg | SourceFormat::Gtmid
    ) {
        bail!(
            "{} is an audio package; choose its MIDI/MKC/CBK source instead",
            source.display()
        );
    }

    let midi = match song.format {
        SourceFormat::Mkc => crate::mkc::read_package(source)?.midi()?.to_vec(),
        SourceFormat::Cbk => crate::cbk::unpack(source)?.mid,
        _ => std::fs::read(source).with_context(|| format!("reading {}", source.display()))?,
    };

    let mut slots = Vec::with_capacity(chosen);
    let mut audio_bytes = Vec::with_capacity(chosen);
    let mut max_audio_ms = 0u64;
    for (index, path) in audio.iter().enumerate().take(AUDIO_ENTRIES.len()) {
        let Some(path) = path else {
            continue;
        };
        let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
        let info =
            crate::mkg::probe_ogg(&bytes).with_context(|| format!("probing {}", path.display()))?;
        if !info.codec.eq_ignore_ascii_case("vorbis") {
            bail!("{}: GTMID audio must be Ogg Vorbis", path.display());
        }
        if info.sample_rate != 44_100 || info.channels != 2 {
            bail!("{}: GTMID audio must be 44100 Hz stereo", path.display());
        }
        max_audio_ms = max_audio_ms.max(info.duration_ms);
        slots.push(GtmidAudioSlot {
            entry: AUDIO_ENTRIES[index].to_owned(),
            label: format!("Audio {}", index + 1),
            codec: info.codec,
            sample_rate: info.sample_rate,
            channels: info.channels,
            duration_ms: info.duration_ms,
            offset_ms: 0,
            tempo_locked: true,
        });
        audio_bytes.push(bytes);
    }

    let lyrics = crate::mkg::build_lyrics(&song);
    let lyrics_json = serde_json::to_vec_pretty(&lyrics)?;
    let lyrics_text = crate::mkg::plain_lyrics(&song);
    let manifest = GtmidManifest {
        format: GTMID_FORMAT.to_owned(),
        version: GTMID_VERSION,
        code: source
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default(),
        title: song.title.clone().unwrap_or_default(),
        artist: song.artist.clone().unwrap_or_default(),
        key: song.key.clone(),
        language: song.language.clone(),
        tempo: song.bpm,
        duration_ms: if max_audio_ms > 0 {
            max_audio_ms
        } else {
            song.duration_us / 1_000
        },
        ticks_per_quarter: song.ticks_per_quarter,
        track_count: song.track_count,
        vocal_channel: song.vocal_channel,
        created_by: "DontreeCrab".to_owned(),
        guitar_programs: default_guitar_programs(),
        sections: GtmidSections::default(),
        audio_slots: slots,
    };
    manifest.validate()?;
    let pack = GtmidPack {
        manifest,
        midi,
        lyrics: Some(lyrics_json),
        lyrics_text: Some(lyrics_text),
        audio: audio_bytes,
    };
    let bytes = pack_to_bytes(&pack)?;
    crate::midi_write::write_atomic(output, &bytes)?;
    let lyric_lines = pack
        .lyrics
        .as_deref()
        .and_then(|bytes| serde_json::from_slice::<crate::mkc::MkcLyrics>(bytes).ok())
        .map(|lyrics| lyrics.lines.len())
        .unwrap_or(0);
    Ok(GtmidPackResult {
        output: output.to_path_buf(),
        bytes: bytes.len() as u64,
        manifest: pack.manifest,
        lyric_lines,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic_ogg() -> Vec<u8> {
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
        page.push(2);
        page.extend_from_slice(&0u64.to_le_bytes());
        page.extend_from_slice(&0u32.to_le_bytes());
        page.extend_from_slice(&0u32.to_le_bytes());
        page.extend_from_slice(&1u32.to_le_bytes());
        page.push(1);
        page.push(packet.len() as u8);
        page.extend_from_slice(&packet);
        page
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

    fn manifest() -> GtmidManifest {
        GtmidManifest {
            format: GTMID_FORMAT.to_owned(),
            version: GTMID_VERSION,
            code: "TEST01".to_owned(),
            title: "Test Song".to_owned(),
            artist: "Artist".to_owned(),
            key: Some("C".to_owned()),
            language: Some("en".to_owned()),
            tempo: 120.0,
            duration_ms: 2_500,
            ticks_per_quarter: 384,
            track_count: 1,
            vocal_channel: None,
            created_by: "test".to_owned(),
            guitar_programs: default_guitar_programs(),
            sections: GtmidSections::default(),
            audio_slots: vec![
                GtmidAudioSlot {
                    entry: AUDIO_ENTRIES[0].to_owned(),
                    label: "Audio 1".to_owned(),
                    codec: "vorbis".to_owned(),
                    sample_rate: 44_100,
                    channels: 2,
                    duration_ms: 2_500,
                    offset_ms: 0,
                    tempo_locked: true,
                },
                GtmidAudioSlot {
                    entry: AUDIO_ENTRIES[1].to_owned(),
                    label: "Audio 2".to_owned(),
                    codec: "vorbis".to_owned(),
                    sample_rate: 44_100,
                    channels: 2,
                    duration_ms: 2_500,
                    offset_ms: 0,
                    tempo_locked: true,
                },
            ],
        }
    }

    #[test]
    fn guitar_programs_are_fixed() {
        assert!(is_guitar_program(25));
        assert!(is_guitar_program(32));
        assert!(!is_guitar_program(24));
        assert!(!is_guitar_program(33));
        assert!(is_guitar_program_0based(24));
        assert!(is_guitar_program_0based(31));
        assert!(!is_guitar_program_0based(23));
        assert!(!is_guitar_program_0based(32));
    }

    #[test]
    fn packs_and_reads_layered_audio() {
        let ogg = synthetic_ogg();
        let pack = GtmidPack {
            manifest: manifest(),
            midi: minimal_midi(),
            lyrics: Some(
                b"{\"format\":\"mkc-lyrics\",\"version\":1,\"time_unit\":\"us\",\"lines\":[]}"
                    .to_vec(),
            ),
            lyrics_text: Some("Test Song\nArtist\nC\n\nHello\n".to_owned()),
            audio: vec![ogg.clone(), ogg.clone()],
        };
        let bytes = pack_to_bytes(&pack).unwrap();
        let package = read_package_from_bytes(&bytes).unwrap();
        assert_eq!(
            package.entries.get("mimetype").map(Vec::as_slice),
            Some(GTMID_MIME.as_bytes())
        );
        assert_eq!(package.manifest().unwrap(), pack.manifest);
        assert_eq!(package.midi().unwrap(), pack.midi.as_slice());
        let slots = package.audio_slots().unwrap();
        assert_eq!(slots.len(), 2);
        assert_eq!(slots[0].1, ogg.as_slice());
        assert_eq!(slots[1].1, ogg.as_slice());
    }

    #[test]
    fn pack_song_slots_keeps_the_chosen_audio_slots() {
        let dir = std::env::temp_dir();
        let stamp = std::process::id();
        let source = dir.join(format!("dontreecrab-gtmid-slots-source-{stamp}.mid"));
        let first = dir.join(format!("dontreecrab-gtmid-slots-a1-{stamp}.ogg"));
        let third = dir.join(format!("dontreecrab-gtmid-slots-a3-{stamp}.ogg"));
        let output = dir.join(format!("dontreecrab-gtmid-slots-{stamp}.gtmid"));
        std::fs::write(&source, minimal_midi()).unwrap();
        std::fs::write(&first, synthetic_ogg()).unwrap();
        std::fs::write(&third, synthetic_ogg()).unwrap();

        let audio = [Some(first.clone()), None, Some(third.clone())];
        let result = pack_song_slots(
            &source,
            &audio,
            &output,
            true,
            &crate::LoadOptions::default(),
        )
        .unwrap();
        assert_eq!(result.manifest.audio_slots.len(), 2);
        assert_eq!(result.manifest.audio_slots[0].entry, "audio1.ogg");
        assert_eq!(result.manifest.audio_slots[0].label, "Audio 1");
        assert_eq!(result.manifest.audio_slots[1].entry, "audio3.ogg");
        assert_eq!(result.manifest.audio_slots[1].label, "Audio 3");
        assert_eq!(result.manifest.audio_slots[1].channel_index(), Some(2));

        let package = read_package(&output).unwrap();
        let slots = package.audio_slots().unwrap();
        assert_eq!(slots.len(), 2);
        assert_eq!(slots[0].0.entry, "audio1.ogg");
        assert_eq!(slots[1].0.entry, "audio3.ogg");

        let _ = std::fs::remove_file(&source);
        let _ = std::fs::remove_file(&first);
        let _ = std::fs::remove_file(&third);
        let _ = std::fs::remove_file(&output);
    }

    #[test]
    fn validates_slots_and_programs() {
        let mut value = manifest();
        value.audio_slots.clear();
        assert!(value.validate().is_err());

        let mut value = manifest();
        value.guitar_programs.pop();
        assert!(value.validate().is_err());

        let mut value = manifest();
        value.audio_slots[0].sample_rate = 48_000;
        assert!(value.validate().is_err());
    }

    #[test]
    fn load_uses_probed_audio_duration_over_stale_manifest() {
        let mut audio = synthetic_ogg();
        let mut eos = b"OggS".to_vec();
        eos.push(0); // version
        eos.push(4); // EOS
        eos.extend_from_slice(&441_000u64.to_le_bytes()); // 10 s at 44.1 kHz
        eos.extend_from_slice(&0u32.to_le_bytes());
        eos.extend_from_slice(&1u32.to_le_bytes());
        eos.extend_from_slice(&0u32.to_le_bytes());
        eos.push(0); // no segments
        audio.extend_from_slice(&eos);

        let mut manifest = manifest();
        manifest.audio_slots.truncate(1);
        manifest.audio_slots[0].duration_ms = 2_500;
        manifest.duration_ms = 2_500;
        let pack = GtmidPack {
            manifest,
            midi: minimal_midi(),
            lyrics: None,
            lyrics_text: None,
            audio: vec![audio],
        };
        let path = std::env::temp_dir().join(format!(
            "dontreecrab-gtmid-probe-duration-{}.gtmid",
            std::process::id()
        ));
        pack_file(&path, &pack).unwrap();
        let song = crate::load(&path, &crate::LoadOptions::default()).unwrap();
        assert_eq!(song.duration_us, 10_000_000);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn loads_through_the_normal_loader() {
        let path = std::env::temp_dir().join(format!(
            "dontreecrab-gtmid-load-{}.gtmid",
            std::process::id()
        ));
        let ogg = synthetic_ogg();
        let pack = GtmidPack {
            manifest: manifest(),
            midi: minimal_midi(),
            lyrics: Some(
                b"{\"format\":\"mkc-lyrics\",\"version\":1,\"time_unit\":\"us\",\"lines\":[{\"start_us\":0,\"end_us\":1000000,\"text\":\"Hello\",\"syllables\":[]}]}"
                    .to_vec(),
            ),
            lyrics_text: None,
            audio: vec![ogg.clone(), ogg],
        };
        pack_file(&path, &pack).unwrap();
        let song = crate::load(&path, &crate::LoadOptions::default()).unwrap();
        assert_eq!(song.format, SourceFormat::Gtmid);
        assert_eq!(song.title.as_deref(), Some("Test Song"));
        assert_eq!(song.artist.as_deref(), Some("Artist"));
        assert_eq!(song.duration_us, 2_500_000);
        assert!(!song.lyric_lines.is_empty());
        let _ = std::fs::remove_file(&path);
    }
}
