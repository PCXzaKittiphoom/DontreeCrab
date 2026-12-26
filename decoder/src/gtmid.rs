//! GTMID v1 — Guitar Live OGG decoder.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{
    AudioTrack, DecodeError, Decoded, Format, Manifest, parse_manifest, take_lyrics, take_required,
    take_text,
};

pub const FORMAT: &str = "GTMID";
pub const VERSION: u32 = 1;
pub const MIME: &str = "application/vnd.dontreecrab.gtmid+zip";
pub const GTMID_FORMAT: &str = FORMAT;
pub const GTMID_VERSION: u32 = VERSION;
pub const GTMID_MIME: &str = MIME;
/// GM programs replaced by the live guitar audio (1-based).
pub const GUITAR_PROGRAMS: [u8; 8] = [25, 26, 27, 28, 29, 30, 31, 32];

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
    /// Audio channel this slot belongs to, 0-based (`Audio 1` = 0).
    pub fn channel_index(&self) -> Option<usize> {
        if let Some(index) = ["audio1.ogg", "audio2.ogg", "audio3.ogg"]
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
            .filter(|index| *index < 3)
    }
}

impl Default for GtmidSections {
    fn default() -> Self {
        Self {
            midi: "song.mid".to_owned(),
            lyrics: "lyrics.json".to_owned(),
            lyrics_text: "lyrics.txt".to_owned(),
        }
    }
}

impl Default for GtmidManifest {
    fn default() -> Self {
        Self {
            format: FORMAT.to_owned(),
            version: VERSION,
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

pub(crate) fn decode_entries(
    mut entries: BTreeMap<String, Vec<u8>>,
) -> Result<Decoded, DecodeError> {
    let manifest_json = take_required(&mut entries, "manifest.json", "manifest")?;
    let manifest: GtmidManifest = parse_manifest(&manifest_json)?;
    if manifest.format != FORMAT {
        return Err(DecodeError::new(format!(
            "not a GTMID manifest (format `{}`)",
            manifest.format
        )));
    }
    if manifest.version == 0 || manifest.version > VERSION {
        return Err(DecodeError::new(format!(
            "unsupported GTMID version {}",
            manifest.version
        )));
    }
    if manifest.audio_slots.is_empty() || manifest.audio_slots.len() > 3 {
        return Err(DecodeError::new(format!(
            "GTMID needs 1-3 audio slots (found {})",
            manifest.audio_slots.len()
        )));
    }
    let midi = take_required(&mut entries, &manifest.sections.midi, "MIDI")?;
    let (lyrics_json, lyrics) = take_lyrics(&mut entries, &manifest.sections.lyrics)?;
    let lyrics_text = take_text(&mut entries, &manifest.sections.lyrics_text, "lyrics.txt")?;

    let mut audio = Vec::with_capacity(manifest.audio_slots.len());
    for slot in &manifest.audio_slots {
        let data = take_required(&mut entries, &slot.entry, "GTMID audio")?;
        audio.push(AudioTrack {
            entry: slot.entry.clone(),
            label: slot.label.clone(),
            slot: slot.channel_index(),
            codec: slot.codec.clone(),
            sample_rate: slot.sample_rate,
            channels: slot.channels,
            duration_ms: slot.duration_ms,
            offset_ms: slot.offset_ms,
            data,
        });
    }

    Ok(Decoded {
        format: Format::Gtmid,
        manifest: Manifest::Gtmid(manifest),
        manifest_json,
        midi,
        lyrics_json,
        lyrics,
        lyrics_text,
        audio,
        extra_entries: entries,
    })
}
