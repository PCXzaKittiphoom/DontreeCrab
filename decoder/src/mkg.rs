//! MKG v1 — Midi Karaoke OGG decoder.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{
    AudioTrack, DecodeError, Decoded, Format, Manifest, parse_manifest, take_lyrics, take_required,
    take_text,
};

pub const FORMAT: &str = "MKG";
pub const VERSION: u32 = 1;
pub const MIME: &str = "application/vnd.dontreecrab.mkg+zip";
pub const MKG_FORMAT: &str = FORMAT;
pub const MKG_VERSION: u32 = VERSION;
pub const MKG_MIME: &str = MIME;
/// MIDI channel (1-based) that always keeps its notes: the GM drum channel.
pub const DRUM_CHANNEL: u8 = 10;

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
    #[serde(default)]
    pub offset_ms: i32,
    #[serde(default = "default_true")]
    pub tempo_locked: bool,
    #[serde(default = "default_replaced_channels")]
    pub replaced_channels: Vec<u8>,
    #[serde(default = "default_drum_channel")]
    pub drum_channel: u8,
}

impl MkgAudio {
    /// Bit 0..15 mask of the MIDI channels whose notes the Ogg audio replaces.
    /// The drum channel is always cleared, as required by MKG v1.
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
    "song.mid".to_owned()
}
fn default_audio_entry() -> String {
    "song.ogg".to_owned()
}
fn default_lyrics_entry() -> String {
    "lyrics.json".to_owned()
}
fn default_lyrics_text_entry() -> String {
    "lyrics.txt".to_owned()
}

/// Every MIDI channel except the drum channel.
pub fn default_replaced_channels() -> Vec<u8> {
    (1..=16u8)
        .filter(|channel| *channel != DRUM_CHANNEL)
        .collect()
}

pub(crate) fn decode_entries(
    mut entries: BTreeMap<String, Vec<u8>>,
) -> Result<Decoded, DecodeError> {
    let manifest_json = take_required(&mut entries, "manifest.json", "manifest")?;
    let manifest: MkgManifest = parse_manifest(&manifest_json)?;
    if manifest.format != FORMAT {
        return Err(DecodeError::new(format!(
            "not an MKG manifest (format `{}`)",
            manifest.format
        )));
    }
    if manifest.version == 0 || manifest.version > VERSION {
        return Err(DecodeError::new(format!(
            "unsupported MKG version {}",
            manifest.version
        )));
    }
    let midi = take_required(&mut entries, &manifest.sections.midi, "MIDI")?;
    let audio_data = take_required(&mut entries, &manifest.sections.audio, "audio")?;
    let (lyrics_json, lyrics) = take_lyrics(&mut entries, &manifest.sections.lyrics)?;
    let lyrics_text = take_text(&mut entries, &manifest.sections.lyrics_text, "lyrics.txt")?;

    let audio = vec![AudioTrack {
        entry: manifest.sections.audio.clone(),
        label: "Full mix".to_owned(),
        slot: None,
        codec: manifest.audio.codec.clone(),
        sample_rate: manifest.audio.sample_rate,
        channels: manifest.audio.channels,
        duration_ms: manifest.audio.duration_ms,
        offset_ms: manifest.audio.offset_ms,
        data: audio_data,
    }];

    Ok(Decoded {
        format: Format::Mkg,
        manifest: Manifest::Mkg(manifest),
        manifest_json,
        midi,
        lyrics_json,
        lyrics,
        lyrics_text,
        audio,
        extra_entries: entries,
    })
}
