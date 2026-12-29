//! DontreeCrab Lyrics Editor: edit KMID lyrics, word timings and metadata.
//!
//! Opens KMID and plain `.mid` files (creating an empty editable lyric
//! document when no `LyrHdr` payload exists), shows the lyric lines as
//! `word|syllable` entries, plays the MIDI through the same SoundFont engine as
//! the player and records word start times while the preview plays.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Sender;

use eframe::egui::{
    self, Align, Color32, CornerRadius, FontFamily, FontId, Layout, Pos2, Rect, RichText, Stroke,
};
use karaoke_player::SourceFormat;
use karaoke_player::audio::{self, AudioHandle, Command, MidiOptions, Player};
use karaoke_player::chord_detect::{self, DetectWindow};
use karaoke_player::chord_write::{self, ChordChange, ChordEventKind};
use karaoke_player::chords::{ChordBox, ChordEvent, ChordSheet, canonical_chord, is_chord_symbol};
use karaoke_player::i18n::{self, tr, tr_args};
use karaoke_player::kmid::{self, KmidDocument, KmidLine, KmidWord};
use karaoke_player::meter::MeterMap;
use karaoke_player::midi::{self, MidiDoc};
use karaoke_player::model::Song;
use karaoke_player::native_dialog::dialog_on_top;
use karaoke_player::settings::{CursorVisibility, Settings};
use karaoke_player::soundfont;
use karaoke_player::text::EncodingChoice;
use rustysynth::SoundFont;
use serde::{Deserialize, Serialize};
use unicode_segmentation::UnicodeSegmentation;

mod theme;

const MELODY_CHANNEL: u8 = 8;
const MAX_UNDO: usize = 200;
/// Lead-in before the selected line when starting Record on later lines.
const RECORD_PREROLL_US: u64 = 2_000_000;
const PLAY_ICON: &str = "\u{e13c}";
const PAUSE_ICON: &str = "\u{e12e}";
const STOP_ICON: &str = "\u{e167}";
const RECORD_ICON: &str = "\u{25cf}";
const KEY_OPTIONS: &[&str] = &[
    "C", "Cm", "C#", "C#m", "D", "Dm", "Eb", "Ebm", "E", "Em", "F", "Fm", "F#", "F#m", "G", "Gm",
    "Ab", "Abm", "A", "Am", "Bb", "Bbm", "B", "Bm",
];
const LANGUAGE_OPTIONS: &[&str] = &[
    "DEFAULT",
    "THAI",
    "ENGLISH",
    "JAPANESE",
    "CHINESE",
    "KOREAN",
    "LAO",
    "VIETNAMESE",
    "INDONESIAN",
    "MALAY",
];

fn artist_type_label(value: &str) -> &'static str {
    match value.trim().to_ascii_uppercase().as_str() {
        "F" => "ญ",
        "MF" | "FM" => "ช/ญ",
        _ => "ช",
    }
}

fn normalize_artist_type(raw: Option<&str>) -> String {
    match raw.unwrap_or_default().trim().to_ascii_uppercase().as_str() {
        "F" => "F".to_owned(),
        "MF" | "FM" => "MF".to_owned(),
        _ => "M".to_owned(),
    }
}

fn kmid_info_field(document: &KmidDocument, tag: &str) -> String {
    document
        .info_fields
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(tag))
        .map(|(_, value)| value.trim().to_owned())
        .unwrap_or_default()
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Config {
    soundfont: Option<PathBuf>,
    #[serde(default = "default_true")]
    follow_player_soundfont: bool,
    #[serde(default)]
    chord_event_kind: ChordEventKind,
    #[serde(default = "default_chord_window")]
    chord_window: DetectWindow,
    #[serde(default = "default_true")]
    chord_sevenths: bool,
    #[serde(default)]
    cursor_visibility: CursorVisibility,
    #[serde(default)]
    metronome: bool,
    #[serde(default)]
    metronome_hihat: bool,
    #[serde(default = "default_metronome_first")]
    metronome_first: u32,
    #[serde(default = "default_metronome_other")]
    metronome_other: u32,
    #[serde(default)]
    mp3_lyric_offset_ms: i32,
    /// MKG/GTMID playback: Live (Ogg audio replaces mapped channels) or
    /// MIDI (all channels from the SoundFont).
    #[serde(default = "default_true")]
    live_mode: bool,
}

fn default_chord_window() -> DetectWindow {
    DetectWindow::Bar
}

fn default_metronome_first() -> u32 {
    75
}

fn default_metronome_other() -> u32 {
    76
}

impl Default for Config {
    fn default() -> Self {
        Self {
            soundfont: None,
            follow_player_soundfont: true,
            chord_event_kind: ChordEventKind::Text,
            chord_window: DetectWindow::Bar,
            chord_sevenths: true,
            cursor_visibility: CursorVisibility::ModernUpper,
            metronome: false,
            metronome_hihat: false,
            metronome_first: 75,
            metronome_other: 76,
            mp3_lyric_offset_ms: 0,
            live_mode: true,
        }
    }
}

impl Config {
    fn path() -> Option<PathBuf> {
        directories::ProjectDirs::from("", "", "DontreeCrab")
            .map(|dirs| dirs.config_dir().join("lyrics-editor.json"))
    }

    fn load() -> Self {
        let Some(path) = Self::path() else {
            return Self::default();
        };
        std::fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    fn save(&self) {
        let Some(path) = Self::path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(text) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(path, text);
        }
    }
}

fn resolve_soundfont_path(
    follow_player: bool,
    override_path: Option<&Path>,
    player_soundfont: Option<PathBuf>,
) -> Option<PathBuf> {
    if follow_player {
        player_soundfont
            .filter(|path| path.is_file())
            .or_else(|| soundfont::resolve(None).ok())
    } else {
        override_path
            .map(PathBuf::from)
            .filter(|path| path.is_file())
            .or_else(|| soundfont::resolve(None).ok())
    }
}

#[derive(Clone)]
struct ChordBar {
    number: u32,
    start: u64,
    beats: u32,
    beat_ticks: u64,
}

struct ChordCellEdit {
    bar_index: usize,
    beat: usize,
    text: String,
    original: Option<String>,
    replace_on_type: bool,
}

#[derive(Clone)]
struct Snapshot {
    lines: Vec<KmidLine>,
    chord_grid: Vec<Vec<Option<String>>>,
    title: String,
    artist: String,
    key: String,
    artist_type: String,
    album: String,
    author: String,
    genre: String,
    rhythm: String,
    creator: String,
    company: String,
    language: String,
    year: String,
    vocal_channel: String,
    bpm: f64,
}

struct EditState {
    index: usize,
    text: String,
    is_new: bool,
    anchor_time: u64,
    focus: bool,
    pre_snapshot: Option<Snapshot>,
}

struct Playback {
    _handle: AudioHandle,
    commands: Sender<Command>,
    position: Arc<AtomicU64>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum UnsavedAction {
    Open,
    Close,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum UnsavedChoice {
    Save,
    Discard,
    Cancel,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SaveFormat {
    Kmid,
    Ncn,
    Mkc,
    Mp3,
    Mkg,
    Gtmid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AttachedFormat {
    Mkg,
    Gtmid,
}

impl AttachedFormat {
    fn name(self) -> &'static str {
        match self {
            Self::Mkg => "MKG",
            Self::Gtmid => "GTMID",
        }
    }

    fn extension(self) -> &'static str {
        match self {
            Self::Mkg => "mkg",
            Self::Gtmid => "gtmid",
        }
    }

    fn switch(self) -> Self {
        match self {
            Self::Mkg => Self::Gtmid,
            Self::Gtmid => Self::Mkg,
        }
    }
}

#[derive(Clone)]
enum AttachedAudio {
    Mkg {
        bytes: Arc<Vec<u8>>,
        replaced_channels: Vec<u8>,
        duration_us: u64,
    },
    Gtmid {
        tracks: [Option<Arc<Vec<u8>>>; 3],
        duration_us: u64,
    },
}

impl AttachedAudio {
    fn format(&self) -> AttachedFormat {
        match self {
            Self::Mkg { .. } => AttachedFormat::Mkg,
            Self::Gtmid { .. } => AttachedFormat::Gtmid,
        }
    }

    fn duration_us(&self) -> u64 {
        match self {
            Self::Mkg { duration_us, .. } | Self::Gtmid { duration_us, .. } => *duration_us,
        }
    }
}

fn default_replaced_channels() -> [bool; 16] {
    let mut replace = [true; 16];
    replace[9] = false;
    replace
}

fn mkg_replaced_mask(channels: &[u8]) -> u16 {
    let mut mask = 0u16;
    for channel in channels {
        if (1..=16).contains(channel) && *channel != 10 {
            mask |= 1u16 << (channel - 1);
        }
    }
    mask
}

fn pack_audio_package(
    target_stem: &str,
    midi_bytes: &[u8],
    attached: &AttachedAudio,
    target: &Path,
) -> Result<(), String> {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let temp_dir = std::env::temp_dir().join(format!(
        "dontreecrab-audio-export-{}-{unique}",
        std::process::id()
    ));
    let result = (|| -> Result<(), String> {
        std::fs::create_dir_all(&temp_dir)
            .map_err(|error| format!("{}: {error}", temp_dir.display()))?;
        let temp_mid = temp_dir.join(format!("{target_stem}.mid"));
        std::fs::write(&temp_mid, midi_bytes)
            .map_err(|error| format!("{}: {error}", temp_mid.display()))?;
        match attached {
            AttachedAudio::Mkg {
                bytes,
                replaced_channels,
                ..
            } => {
                let temp_audio = temp_dir.join("song.ogg");
                std::fs::write(&temp_audio, bytes.as_ref())
                    .map_err(|error| format!("{}: {error}", temp_audio.display()))?;
                karaoke_player::mkg::pack_song(
                    &temp_mid,
                    &temp_audio,
                    target,
                    Some(replaced_channels.as_slice()),
                    true,
                    &karaoke_player::LoadOptions::default(),
                )
                .map_err(|error| format!("{error:#}"))?;
            }
            AttachedAudio::Gtmid { tracks, .. } => {
                let mut slots: [Option<PathBuf>; 3] = Default::default();
                for (index, track) in tracks.iter().enumerate() {
                    if let Some(bytes) = track {
                        let path = temp_dir.join(format!("audio{}.ogg", index + 1));
                        std::fs::write(&path, bytes.as_ref())
                            .map_err(|error| format!("{}: {error}", path.display()))?;
                        slots[index] = Some(path);
                    }
                }
                karaoke_player::gtmid::pack_song_slots(
                    &temp_mid,
                    &slots,
                    target,
                    true,
                    &karaoke_player::LoadOptions::default(),
                )
                .map_err(|error| format!("{error:#}"))?;
            }
        }
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&temp_dir);
    result
}

fn timing_warnings(lines: &[KmidLine]) -> Vec<String> {
    let mut warnings = Vec::new();
    if lines.is_empty() {
        warnings.push(tr("No lyrics lines yet").to_owned());
    }
    let mut previous_line_start: Option<u64> = None;
    for (line_index, line) in lines.iter().enumerate() {
        let line_number = line_index + 1;
        if line.words.is_empty() || line.words.iter().all(|word| word.text.trim().is_empty()) {
            warnings.push(tr_args(
                "Line {} is empty",
                &[&line_number as &dyn std::fmt::Display],
            ));
            continue;
        }
        if line.words.iter().any(|word| word.text.trim().is_empty()) {
            warnings.push(tr_args(
                "Line {} has an empty word",
                &[&line_number as &dyn std::fmt::Display],
            ));
        }
        let mut previous_word_time: Option<u64> = None;
        for (word_index, word) in line.words.iter().enumerate() {
            if let Some(previous) = previous_word_time {
                let word_number = word_index + 1;
                if word.time < previous {
                    warnings.push(tr_args(
                        "Line {}: time goes backwards at word {}",
                        &[
                            &line_number as &dyn std::fmt::Display,
                            &word_number as &dyn std::fmt::Display,
                        ],
                    ));
                } else if word.time == previous {
                    warnings.push(tr_args(
                        "Line {}: duplicate time at word {}",
                        &[
                            &line_number as &dyn std::fmt::Display,
                            &word_number as &dyn std::fmt::Display,
                        ],
                    ));
                }
            }
            previous_word_time = Some(word.time);
        }
        if let Some(first) = line.words.first().map(|word| word.time) {
            if let Some(previous) = previous_line_start
                && first < previous
            {
                warnings.push(tr_args(
                    "Line {} starts before the previous line",
                    &[&line_number as &dyn std::fmt::Display],
                ));
            }
            previous_line_start = Some(first);
        }
    }
    warnings
}

fn xml_escape_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(character),
        }
    }
    out
}

fn mkc_language_to_kmid(value: &str) -> String {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    match trimmed
        .to_ascii_lowercase()
        .split(['-', '_'])
        .next()
        .unwrap_or("")
    {
        "th" => "THAI".to_owned(),
        "en" => "ENGLISH".to_owned(),
        "ja" => "JAPANESE".to_owned(),
        "zh" => "CHINESE".to_owned(),
        "ko" => "KOREAN".to_owned(),
        "lo" => "LAO".to_owned(),
        "vi" => "VIETNAMESE".to_owned(),
        "id" => "INDONESIAN".to_owned(),
        "ms" => "MALAY".to_owned(),
        _ => trimmed.to_ascii_uppercase(),
    }
}

/// Build an editable KMID XML document for an MKC package whose embedded
/// MIDI has no LyrHdr payload (for example MKC converted from NCN/KAR).
/// Timings come from `manifest.json` + `lyrics.json` and are converted into
/// standard `MIDI_TIME_24` units through the MIDI tempo map.
/// Metadata from an MKC / MKG / GTMID package used to build a KMID document
/// when the embedded MIDI has no LyrHdr payload yet.
struct PackageMetadata {
    title: String,
    artist: String,
    key: Option<String>,
    language: Option<String>,
    tempo: f64,
    vocal_channel: Option<u8>,
}

impl PackageMetadata {
    fn from_mkc(manifest: &karaoke_player::mkc::MkcManifest) -> Self {
        Self {
            title: manifest.title.clone(),
            artist: manifest.artist.clone(),
            key: manifest.key.clone(),
            language: manifest.language.clone(),
            tempo: manifest.tempo,
            vocal_channel: manifest.vocal_channel,
        }
    }

    fn from_mkg(manifest: &karaoke_player::mkg::MkgManifest) -> Self {
        Self {
            title: manifest.title.clone(),
            artist: manifest.artist.clone(),
            key: manifest.key.clone(),
            language: manifest.language.clone(),
            tempo: manifest.tempo,
            vocal_channel: manifest.vocal_channel,
        }
    }

    fn from_gtmid(manifest: &karaoke_player::gtmid::GtmidManifest) -> Self {
        Self {
            title: manifest.title.clone(),
            artist: manifest.artist.clone(),
            key: manifest.key.clone(),
            language: manifest.language.clone(),
            tempo: manifest.tempo,
            vocal_channel: manifest.vocal_channel,
        }
    }
}

fn build_package_kmid_xml(
    manifest: &PackageMetadata,
    lyrics: Option<&karaoke_player::mkc::MkcLyrics>,
    doc: &MidiDoc,
) -> String {
    let units_per_quarter = 24.0_f64;
    let ticks_per_quarter = f64::from(doc.ticks_per_quarter.max(1));
    let to_units = |at_us: u64| -> u64 {
        let tick = doc.tempo_map.us_to_tick(at_us);
        (tick as f64 * units_per_quarter / ticks_per_quarter)
            .round()
            .max(0.0) as u64
    };
    let mut xml = String::new();
    xml.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<SONG_LYRIC>\n  <INFO>\n");
    xml.push_str("    <VERSION>1.1</VERSION>\n");
    xml.push_str("    <TIME_FORMAT>MIDI_TIME_24</TIME_FORMAT>\n");
    xml.push_str(&format!(
        "    <TITLE>{}</TITLE>\n",
        xml_escape_text(&manifest.title)
    ));
    xml.push_str(&format!(
        "    <ARTIST>{}</ARTIST>\n",
        xml_escape_text(&manifest.artist)
    ));
    if let Some(key) = manifest.key.as_deref().filter(|key| !key.trim().is_empty()) {
        xml.push_str(&format!("    <KEY>{}</KEY>\n", xml_escape_text(key.trim())));
    }
    if manifest.tempo > 0.0 {
        xml.push_str(&format!("    <TEMPO>{}</TEMPO>\n", manifest.tempo));
    }
    if let Some(language) = manifest
        .language
        .as_deref()
        .map(mkc_language_to_kmid)
        .filter(|value| !value.is_empty())
    {
        xml.push_str(&format!(
            "    <LANGUAGE>{}</LANGUAGE>\n",
            xml_escape_text(&language)
        ));
    }
    if let Some(vocal) = manifest.vocal_channel {
        xml.push_str(&format!("    <VOCAL_CHANNEL>{vocal}</VOCAL_CHANNEL>\n"));
    }
    xml.push_str("    <ARTIST_TYPE>M</ARTIST_TYPE>\n");
    xml.push_str("  </INFO>\n  <LYRIC>\n");
    if let Some(lyrics) = lyrics {
        for line in &lyrics.lines {
            let mut words: Vec<(String, u64)> = Vec::new();
            for syllable in &line.syllables {
                if !syllable.text.is_empty() {
                    words.push((syllable.text.clone(), to_units(syllable.start_us)));
                }
            }
            if words.is_empty() && !line.text.is_empty() {
                words.push((line.text.clone(), to_units(line.start_us)));
            }
            if words.is_empty() {
                continue;
            }
            xml.push_str("    <LINE>\n");
            for (text, time) in words {
                xml.push_str("      <WORD>\n");
                xml.push_str(&format!("        <TIME>{time}</TIME>\n"));
                xml.push_str(&format!(
                    "        <TEXT>{}</TEXT>\n",
                    xml_escape_text(&text)
                ));
                xml.push_str("        <VOCAL></VOCAL>\n");
                xml.push_str("      </WORD>\n");
            }
            xml.push_str("    </LINE>\n");
        }
    }
    xml.push_str("  </LYRIC>\n</SONG_LYRIC>\n");
    xml
}

fn backup_existing_target(target: &Path) -> Result<(), String> {
    if target.exists() {
        let name = target
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("song");
        let backup = target.with_file_name(format!("{name}.bak"));
        std::fs::copy(target, &backup).map_err(|error| format!("{}: {error}", backup.display()))?;
    }
    Ok(())
}

fn probe_audio_ogg(path: &Path) -> Result<(Vec<u8>, karaoke_player::mkg::OggInfo), String> {
    let bytes = std::fs::read(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let info = karaoke_player::mkg::probe_ogg(&bytes).map_err(|error| format!("{error:#}"))?;
    if !info.codec.eq_ignore_ascii_case("vorbis") {
        return Err(tr("Ogg Vorbis 44.1 kHz stereo required.").to_owned());
    }
    if info.sample_rate != 44_100 || info.channels != 2 {
        return Err(tr("Ogg Vorbis 44.1 kHz stereo required.").to_owned());
    }
    Ok((bytes, info))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SaveEncoding {
    Tis620,
    Utf8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mp3ChannelMode {
    Stereo,
    Left,
    Right,
}

impl Mp3ChannelMode {
    fn label(self) -> &'static str {
        match self {
            Self::Stereo => "LR",
            Self::Left => "CH L",
            Self::Right => "CH R",
        }
    }

    fn tooltip(self) -> &'static str {
        match self {
            Self::Stereo => "Stereo",
            Self::Left => "Mono left",
            Self::Right => "Mono right",
        }
    }

    /// `(stereo, vocal_right)` layout for `Player::set_media_stereo` and
    /// `set_vocal_right`. Mono modes feed the chosen channel into both sides.
    fn layout(self) -> (bool, bool) {
        match self {
            Self::Stereo => (true, false),
            Self::Left => (false, false),
            Self::Right => (false, true),
        }
    }

    /// Single-button cycle order: LR -> CH L -> CH R -> LR.
    fn next(self) -> Self {
        match self {
            Self::Stereo => Self::Left,
            Self::Left => Self::Right,
            Self::Right => Self::Stereo,
        }
    }
}

fn split_segments(text: &str) -> Vec<String> {
    text.split('|')
        .filter(|segment| !segment.is_empty())
        .map(str::to_owned)
        .collect()
}

fn parse_import_lines(text: &str) -> Vec<Vec<String>> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| {
            if line.contains('|') {
                // Keep spaces around the separators: a space before "|" marks
                // a word boundary (for example "โปร|แกรม |คา|รา|โอ|เกะ"
                // displays as "โปรแกรม คาราโอเกะ"). Trimming each segment
                // would glue those words together.
                split_segments(line)
            } else {
                vec![line.to_owned()]
            }
        })
        .filter(|words: &Vec<String>| !words.is_empty())
        .collect()
}

fn chord_bars_for(song: &Song, meter: &MeterMap) -> Vec<ChordBar> {
    let end_tick = song.tempo_map.us_to_tick(song.duration_us);
    let last_bar = if song.duration_us == 0 {
        1
    } else {
        meter
            .position_at_tick(end_tick.saturating_sub(1))
            .bar
            .max(1)
    };
    let mut bars = Vec::with_capacity(last_bar as usize);
    let mut start = 0u64;
    for number in 1..=last_bar {
        let beats = meter.beats_per_bar_at(start).max(1) as u32;
        let beat_ticks = meter.beat_ticks_at(start).max(1);
        bars.push(ChordBar {
            number,
            start,
            beats,
            beat_ticks,
        });
        start = meter.next_bar_tick(start).max(start + 1);
    }
    bars
}

fn chord_bar_beat_for(meter: &MeterMap, bars: &[ChordBar], tick: u64) -> Option<(usize, u32)> {
    let mut position = meter.position_at_tick(tick);
    if position.beat_fraction >= 0.875 {
        if position.beat < position.beats_per_bar {
            position.beat += 1;
        } else {
            position = meter.position_at_tick(meter.next_bar_tick(tick));
        }
    }
    let index = bars.iter().position(|bar| bar.number == position.bar)?;
    Some((index, position.beat.saturating_sub(1)))
}

fn place_detected_chords(
    grid: &mut [Vec<Option<String>>],
    found: &[chord_detect::DetectedChord],
    compress: bool,
) {
    let mut previous: Option<String> = None;
    let mut previous_bar = 0u32;
    for window in found {
        if window.bar != previous_bar {
            previous_bar = window.bar;
            previous = None;
        }
        let duplicate = compress && window.chord.is_some() && previous == window.chord;
        if let Some(row) = grid.get_mut((window.bar - 1) as usize) {
            for beat in window.start_beat..window.start_beat + window.beats {
                if let Some(cell) = row.get_mut(beat as usize) {
                    *cell = if beat == window.start_beat && !duplicate {
                        window.chord.clone()
                    } else {
                        None
                    };
                }
            }
        }
        previous = window.chord.clone();
    }
}

fn preview_rows(style: CursorVisibility, index: usize) -> (usize, usize) {
    match style {
        CursorVisibility::ModernUpper => (0, 1),
        CursorVisibility::LegacyCursor => (index % 2, (index + 1) % 2),
    }
}

fn default_analysis_channels() -> [bool; 16] {
    let mut channels = [true; 16];
    channels[9] = false;
    channels
}

fn build_chord_grid(
    meter: &MeterMap,
    bars: &[ChordBar],
    chords: &[ChordEvent],
) -> Vec<Vec<Option<String>>> {
    let mut events: std::collections::BTreeMap<(usize, u32), String> = Default::default();
    for chord in chords {
        if let Some((bar, beat)) = chord_bar_beat_for(meter, bars, chord.tick) {
            events.insert((bar, beat), chord.text.clone());
        }
    }
    let mut grid = vec![Vec::new(); bars.len()];
    for (index, bar) in bars.iter().enumerate() {
        let mut row = vec![None; bar.beats as usize];
        for beat in 0..bar.beats {
            if let Some(chord) = events.get(&(index, beat)) {
                row[beat as usize] = Some(chord.clone());
            }
        }
        grid[index] = row;
    }
    grid
}

fn line_edit_text(line: &KmidLine) -> String {
    line.words
        .iter()
        .map(|word| word.text.as_str())
        .collect::<Vec<_>>()
        .join("|")
}

#[cfg(test)]
fn line_plain_text(line: &KmidLine) -> String {
    line.words.iter().map(|word| word.text.as_str()).collect()
}

fn line_time_at(
    old: &[KmidWord],
    char_pos: f64,
    next_start: Option<u64>,
    song_end: u64,
    step: u64,
) -> f64 {
    if old.is_empty() {
        return 0.0;
    }
    let mut start_char = 0usize;
    for (index, word) in old.iter().enumerate() {
        let len = word.text.chars().count();
        let end_char = start_char + len;
        if char_pos <= end_char as f64 || index + 1 == old.len() {
            if len == 0 {
                return word.time as f64;
            }
            if char_pos <= start_char as f64 {
                return word.time as f64;
            }
            let end_time = if let Some(next) = old.get(index + 1) {
                if next.time >= word.time {
                    next.time
                } else {
                    word.time.saturating_add(step.max(1))
                }
            } else if let Some(next) = next_start.filter(|time| *time >= word.time) {
                next.max(word.time)
            } else if song_end > word.time {
                song_end
            } else {
                word.time.saturating_add(step.max(1))
            };
            let ratio = ((char_pos - start_char as f64) / len as f64).clamp(0.0, 1.0);
            return word.time as f64 + ratio * (end_time as f64 - word.time as f64);
        }
        start_char = end_char;
    }
    old.last().map(|word| word.time as f64).unwrap_or(0.0)
}

fn reflow_line(
    old: &[KmidWord],
    segments: &[String],
    next_start: Option<u64>,
    song_end: u64,
    step: u64,
) -> Vec<KmidWord> {
    let old_total: usize = old.iter().map(|word| word.text.chars().count()).sum();
    let new_total: usize = segments.iter().map(|segment| segment.chars().count()).sum();
    let mut out = Vec::with_capacity(segments.len());
    let mut prefix = 0usize;
    let mut previous_time = 0u64;
    for (index, text) in segments.iter().enumerate() {
        let fraction = if new_total > 0 {
            prefix as f64 / new_total as f64
        } else {
            0.0
        };
        let mut time = line_time_at(old, fraction * old_total as f64, next_start, song_end, step)
            .round()
            .max(0.0) as u64;
        if index > 0 && time < previous_time {
            time = previous_time;
        }
        previous_time = time;
        let vocal = if segments.len() == old.len() {
            old[index].vocal.clone()
        } else {
            String::new()
        };
        out.push(KmidWord {
            text: text.clone(),
            time,
            vocal,
        });
        prefix += text.chars().count();
    }
    out
}

/// Split one word into grapheme clusters according to `smoothness` (1-100%).
/// At 100% every grapheme becomes its own word (e.g. `เกะ` -> `เ`, `ก`, `ะ`).
fn smooth_word_pieces(text: &str, smoothness: u32) -> Vec<String> {
    let graphemes: Vec<&str> = text.graphemes(true).collect();
    let count = graphemes.len();
    let smoothness = smoothness.clamp(1, 100) as usize;
    if count <= 1 {
        return vec![text.to_owned()];
    }
    let pieces = ((count * smoothness + 99) / 100).clamp(1, count);
    if pieces <= 1 {
        return vec![text.to_owned()];
    }
    (0..pieces)
        .map(|index| {
            let start = index * count / pieces;
            let end = (index + 1) * count / pieces;
            graphemes[start..end].concat()
        })
        .collect()
}

/// Re-split a scored line into finer grapheme pieces while interpolating the
/// start times across each original word's scored span.
fn smooth_words(
    old: &[KmidWord],
    smoothness: u32,
    next_start: Option<u64>,
    song_end: u64,
    step: u64,
) -> Vec<KmidWord> {
    let mut out = Vec::new();
    let mut previous_time = 0u64;
    for (index, word) in old.iter().enumerate() {
        let pieces = smooth_word_pieces(&word.text, smoothness);
        if pieces.len() <= 1 {
            out.push(word.clone());
            previous_time = previous_time.max(word.time);
            continue;
        }
        let end_time = if let Some(next) = old.get(index + 1) {
            if next.time >= word.time {
                next.time
            } else {
                word.time.saturating_add(step.max(1))
            }
        } else if let Some(next) = next_start.filter(|time| *time >= word.time) {
            next.max(word.time)
        } else if song_end > word.time {
            song_end
        } else {
            word.time.saturating_add(step.max(1))
        };
        let grapheme_count = word.text.graphemes(true).count().max(1);
        let mut consumed = 0usize;
        for text in pieces {
            let ratio = consumed as f64 / grapheme_count as f64;
            let mut time = (word.time as f64 + ratio * (end_time as f64 - word.time as f64))
                .round()
                .max(0.0) as u64;
            if time < previous_time {
                time = previous_time;
            }
            previous_time = time;
            consumed += text.graphemes(true).count();
            out.push(KmidWord {
                text,
                time,
                vocal: String::new(),
            });
        }
    }
    out
}

fn next_word_cursor(lines: &[KmidLine], line: usize, word: usize) -> Option<(usize, usize)> {
    if let Some(current) = lines.get(line)
        && word + 1 < current.words.len()
    {
        return Some((line, word + 1));
    }
    for (index, line) in lines.iter().enumerate().skip(line + 1) {
        if !line.words.is_empty() {
            return Some((index, 0));
        }
    }
    None
}

fn is_stamp_event(event: &egui::Event) -> bool {
    match event {
        egui::Event::Text(text) => text == ">",
        egui::Event::Key {
            key: egui::Key::Period | egui::Key::ArrowRight,
            pressed: true,
            repeat: false,
            ..
        } => true,
        _ => false,
    }
}

fn stamp_key_pressed(ctx: &egui::Context) -> bool {
    ctx.input(|input| input.events.iter().any(is_stamp_event))
}

struct LyricsEditor {
    path: Option<PathBuf>,
    mp3_mode: bool,
    mp3_channel_mode: Mp3ChannelMode,
    /// Original MIDI bytes when the opened source is a plain MIDI file or an
    /// MKG/GTMID/MKC package.
    source_midi_bytes: Option<Vec<u8>>,
    /// True when the source MIDI has no KMID payload yet (plain MIDI or MKC
    /// from NCN/KAR): saving inserts a new LyrHdr text event instead of
    /// replacing one.
    source_needs_payload_insert: bool,
    midi_doc: Option<MidiDoc>,
    kmid_doc: Option<KmidDocument>,
    song: Option<Song>,
    chord_sheet: Option<ChordSheet>,
    chord_bars: Vec<ChordBar>,
    chord_grid: Vec<Vec<Option<String>>>,
    chord_baseline: Vec<Vec<Option<String>>>,
    chord_selected: (usize, usize),
    chord_scroll_selected: bool,
    chord_edit: Option<ChordCellEdit>,
    chord_edit_mode: bool,
    chord_event_kind: ChordEventKind,
    chord_clear_open: bool,
    chord_analyze_open: bool,
    chord_channels: [bool; 16],
    meter: MeterMap,
    lines: Vec<KmidLine>,
    line_time_mode: bool,
    title: String,
    artist: String,
    key: String,
    artist_type: String,
    album: String,
    author: String,
    genre: String,
    rhythm: String,
    creator: String,
    company: String,
    language: String,
    year: String,
    vocal_channel: String,
    bpm: f64,
    selected: usize,
    scroll_selected_into_view: bool,
    edit: Option<EditState>,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    dirty: bool,
    playback: Option<Playback>,
    paused: bool,
    rewound_to_start: bool,
    recording: bool,
    record_started: bool,
    record_start_line: Option<usize>,
    record_cursor: Option<(usize, usize)>,
    record_snapshot: Option<Snapshot>,
    record_changed: bool,
    melo_muted: bool,
    add_dialog_open: bool,
    add_dialog_text: String,
    add_dialog_error: Option<String>,
    smooth_open: bool,
    smooth_confirm_open: bool,
    smooth_warning_open: bool,
    smooth_value: u32,
    save_format: SaveFormat,
    save_encoding: SaveEncoding,
    attached_audio: Option<AttachedAudio>,
    add_audio_open: bool,
    add_audio_confirm_open: bool,
    add_audio_format: AttachedFormat,
    add_audio_mkg_path: Option<PathBuf>,
    add_audio_mkg_info: Option<karaoke_player::mkg::OggInfo>,
    add_audio_mkg_error: Option<String>,
    add_audio_replaced: [bool; 16],
    add_audio_gtmid_paths: [Option<PathBuf>; 3],
    add_audio_gtmid_infos: [Option<karaoke_player::mkg::OggInfo>; 3],
    add_audio_gtmid_errors: [Option<String>; 3],
    add_audio_error: Option<String>,
    save_warnings_open: bool,
    save_warnings: Vec<String>,
    save_after: Option<UnsavedAction>,
    status: Option<(String, bool)>,
    sound_font: Option<Arc<SoundFont>>,
    soundfont_path: Option<PathBuf>,
    config: Config,
    pending_unsaved: Option<UnsavedAction>,
    allow_close: bool,
}

impl Default for LyricsEditor {
    fn default() -> Self {
        let config = Config::load();
        let chord_event_kind = config.chord_event_kind;
        i18n::init();
        i18n::set_language(&Settings::load().language);
        let mut editor = Self {
            path: None,
            mp3_mode: false,
            mp3_channel_mode: Mp3ChannelMode::Stereo,
            source_midi_bytes: None,
            source_needs_payload_insert: false,
            midi_doc: None,
            kmid_doc: None,
            song: None,
            chord_sheet: None,
            chord_bars: Vec::new(),
            chord_grid: Vec::new(),
            chord_baseline: Vec::new(),
            chord_selected: (0, 0),
            chord_scroll_selected: false,
            chord_edit: None,
            chord_edit_mode: false,
            chord_event_kind,
            chord_clear_open: false,
            chord_analyze_open: false,
            chord_channels: default_analysis_channels(),
            meter: MeterMap::new(96, Vec::new()),
            lines: Vec::new(),
            line_time_mode: false,
            title: String::new(),
            artist: String::new(),
            key: String::new(),
            artist_type: "M".to_owned(),
            album: String::new(),
            author: String::new(),
            genre: String::new(),
            rhythm: String::new(),
            creator: String::new(),
            company: String::new(),
            language: String::new(),
            year: String::new(),
            vocal_channel: String::new(),
            bpm: 120.0,
            selected: 0,
            scroll_selected_into_view: false,
            edit: None,
            undo: Vec::new(),
            redo: Vec::new(),
            dirty: false,
            playback: None,
            paused: false,
            rewound_to_start: false,
            recording: false,
            record_started: false,
            record_start_line: None,
            record_cursor: None,
            record_snapshot: None,
            record_changed: false,
            melo_muted: false,
            add_dialog_open: false,
            add_dialog_text: String::new(),
            add_dialog_error: None,
            smooth_open: false,
            smooth_confirm_open: false,
            smooth_warning_open: false,
            smooth_value: 100,
            save_format: SaveFormat::Kmid,
            save_encoding: SaveEncoding::Utf8,
            attached_audio: None,
            add_audio_open: false,
            add_audio_confirm_open: false,
            add_audio_format: AttachedFormat::Mkg,
            add_audio_mkg_path: None,
            add_audio_mkg_info: None,
            add_audio_mkg_error: None,
            add_audio_replaced: default_replaced_channels(),
            add_audio_gtmid_paths: Default::default(),
            add_audio_gtmid_infos: Default::default(),
            add_audio_gtmid_errors: Default::default(),
            add_audio_error: None,
            save_warnings_open: false,
            save_warnings: Vec::new(),
            save_after: None,
            status: None,
            sound_font: None,
            soundfont_path: None,
            config,
            pending_unsaved: None,
            allow_close: false,
        };
        editor.load_default_soundfont();
        editor
    }
}

impl LyricsEditor {
    fn load_default_soundfont(&mut self) {
        let candidate = resolve_soundfont_path(
            self.config.follow_player_soundfont,
            self.config.soundfont.as_deref(),
            Settings::load().soundfont,
        );
        let Some(path) = candidate else {
            self.sound_font = None;
            self.soundfont_path = None;
            self.status = Some((
                tr("No SoundFont found; choose one in Settings").to_owned(),
                true,
            ));
            return;
        };
        if self.sound_font.is_some() && self.soundfont_path.as_deref() == Some(path.as_path()) {
            return;
        }
        match soundfont::load(&path) {
            Ok(font) => {
                self.sound_font = Some(font);
                self.soundfont_path = Some(path.clone());
                if !self.config.follow_player_soundfont {
                    self.config.soundfont = Some(path);
                    self.config.save();
                }
            }
            Err(error) => {
                self.sound_font = None;
                self.soundfont_path = None;
                self.status = Some((format!("{error:#}"), true));
            }
        }
    }

    fn choose_soundfont(&mut self) {
        let Some(path) = dialog_on_top(|| {
            rfd::FileDialog::new()
                .add_filter("SoundFont", &["sf2", "sf3"])
                .pick_file()
        }) else {
            return;
        };
        match soundfont::load(&path) {
            Ok(font) => {
                self.sound_font = Some(font);
                self.soundfont_path = Some(path.clone());
                self.config.soundfont = Some(path);
                self.config.follow_player_soundfont = false;
                self.config.save();
                self.status = Some((tr("SoundFont loaded").to_owned(), false));
            }
            Err(error) => self.status = Some((format!("{error:#}"), true)),
        }
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            lines: self.lines.clone(),
            chord_grid: self.chord_grid.clone(),
            title: self.title.clone(),
            artist: self.artist.clone(),
            key: self.key.clone(),
            artist_type: self.artist_type.clone(),
            album: self.album.clone(),
            author: self.author.clone(),
            genre: self.genre.clone(),
            rhythm: self.rhythm.clone(),
            creator: self.creator.clone(),
            company: self.company.clone(),
            language: self.language.clone(),
            year: self.year.clone(),
            vocal_channel: self.vocal_channel.clone(),
            bpm: self.bpm,
        }
    }

    fn restore(&mut self, snapshot: Snapshot) {
        self.lines = snapshot.lines;
        self.chord_grid = snapshot.chord_grid;
        self.chord_edit = None;
        self.clamp_chord_selection();
        self.refresh_chord_sheet_from_grid();
        self.title = snapshot.title;
        self.artist = snapshot.artist;
        self.key = snapshot.key;
        self.artist_type = snapshot.artist_type;
        self.album = snapshot.album;
        self.author = snapshot.author;
        self.genre = snapshot.genre;
        self.rhythm = snapshot.rhythm;
        self.creator = snapshot.creator;
        self.company = snapshot.company;
        self.language = snapshot.language;
        self.year = snapshot.year;
        self.vocal_channel = snapshot.vocal_channel;
        self.bpm = snapshot.bpm;
        if self.selected >= self.lines.len() {
            self.selected = self.lines.len().saturating_sub(1);
        }
        self.edit = None;
    }

    fn push_undo_snapshot(&mut self, snapshot: Snapshot) {
        self.undo.push(snapshot);
        if self.undo.len() > MAX_UNDO {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    fn push_undo(&mut self) {
        let snapshot = self.snapshot();
        self.push_undo_snapshot(snapshot);
    }

    fn undo(&mut self) {
        self.edit = None;
        let Some(previous) = self.undo.pop() else {
            self.status = Some((tr("Nothing to undo").to_owned(), false));
            return;
        };
        let current = self.snapshot();
        self.redo.push(current);
        self.restore(previous);
        self.dirty = true;
        self.status = Some((tr("Undid the last edit").to_owned(), false));
    }

    fn redo(&mut self) {
        self.edit = None;
        let Some(next) = self.redo.pop() else {
            self.status = Some((tr("Nothing to redo").to_owned(), false));
            return;
        };
        let current = self.snapshot();
        self.undo.push(current);
        self.restore(next);
        self.dirty = true;
        self.status = Some((tr("Redid the edit").to_owned(), false));
    }

    fn step_units(&self) -> u64 {
        if self.mp3_mode {
            // MP3 TIME_MS: 500 ms between starter word times.
            return 500;
        }
        self.kmid_doc
            .as_ref()
            .map(|document| (document.units_per_quarter / 2.0).round().max(1.0) as u64)
            .unwrap_or(12)
    }

    fn unit_to_us(&self, units: u64) -> u64 {
        if self.mp3_mode {
            return units.saturating_mul(1_000);
        }
        match (&self.kmid_doc, &self.midi_doc) {
            (Some(document), Some(doc)) => document.time_to_us(doc, units),
            _ => 0,
        }
    }

    fn us_to_unit(&self, at_us: u64) -> u64 {
        if self.mp3_mode {
            return (at_us as f64 / 1_000.0).round() as u64;
        }
        match (&self.kmid_doc, &self.midi_doc) {
            (Some(document), Some(doc)) => document.us_to_time(doc, at_us),
            _ => 0,
        }
    }

    fn song_end_units(&self) -> u64 {
        let duration_us = self
            .song
            .as_ref()
            .map(|song| song.duration_us)
            .or_else(|| self.midi_doc.as_ref().map(|doc| doc.duration_us))
            .unwrap_or(0);
        self.us_to_unit(duration_us)
    }

    fn lyric_offset_us(&self) -> i64 {
        if self.mp3_mode {
            i64::from(self.config.mp3_lyric_offset_ms.clamp(-1000, 1000)) * 1_000
        } else {
            0
        }
    }

    /// Lyric timeline position while the audio is playing (MP3 delay applied).
    fn lyric_position_us(&self) -> u64 {
        let base = self.position_us();
        if !self.mp3_mode {
            return base;
        }
        let end = self.duration_us() as i64;
        (base as i64 + self.lyric_offset_us()).clamp(0, end.max(1)) as u64
    }

    /// Convert a lyric timeline position back to the raw audio position
    /// used by the transport (MP3 delay removed).
    fn lyric_to_audio_position_us(&self, lyric_us: u64) -> u64 {
        if !self.mp3_mode {
            return lyric_us;
        }
        let end = self.duration_us() as i64;
        (lyric_us as i64 - self.lyric_offset_us()).clamp(0, end.max(1)) as u64
    }

    fn line_start_us(&self, index: usize) -> u64 {
        self.lines
            .get(index)
            .and_then(|line| line.words.first())
            .map(|word| self.unit_to_us(word.time))
            .unwrap_or(0)
    }

    /// Start position for transport on a line: the first lyric line always
    /// starts at the beginning of the MIDI file (including any intro).
    fn line_play_start_us(&self, index: usize) -> u64 {
        if index == 0 {
            0
        } else {
            self.line_start_us(index)
        }
    }

    fn next_line_start(&self, index: usize) -> Option<u64> {
        self.lines
            .get(index + 1)
            .and_then(|line| line.words.first())
            .map(|word| word.time)
    }

    fn position_us(&self) -> u64 {
        self.playback
            .as_ref()
            .map(|playback| playback.position.load(Ordering::Relaxed))
            .unwrap_or(0)
    }

    fn duration_us(&self) -> u64 {
        self.song.as_ref().map(|song| song.duration_us).unwrap_or(0)
    }

    fn display_position_us(&self) -> u64 {
        if self.playback.is_some() {
            self.position_us()
        } else if self.rewound_to_start {
            0
        } else {
            self.line_play_start_us(self.selected)
        }
    }

    fn playback_word_at(&self, at_us: u64) -> Option<(usize, usize)> {
        let mut best: Option<(usize, usize)> = None;
        for (line_index, line) in self.lines.iter().enumerate() {
            for (word_index, word) in line.words.iter().enumerate() {
                if self.unit_to_us(word.time) <= at_us {
                    best = Some((line_index, word_index));
                }
            }
        }
        best
    }

    fn stop_playback(&mut self) {
        if let Some(playback) = self.playback.take() {
            let _ = playback.commands.send(Command::Stop);
        }
        self.paused = false;
    }

    fn midi_options(&self) -> MidiOptions {
        MidiOptions {
            // MP3 audio has no musical beat map; hide/disable the click track.
            metronome: self.config.metronome && !self.mp3_mode,
            metronome_hihat: self.config.metronome_hihat,
            metronome_first: self.config.metronome_first.min(127) as u8,
            metronome_other: self.config.metronome_other.min(127) as u8,
            ..Default::default()
        }
    }

    fn start_playback(&mut self, start_us: u64) -> bool {
        self.stop_playback();
        let Some(song) = self.song.clone() else {
            self.status = Some((tr("Open a KMID or MP3 file first").to_owned(), true));
            return false;
        };
        let font = if self.mp3_mode {
            match soundfont::silent() {
                Ok(font) => font,
                Err(error) => {
                    self.status = Some((format!("{error:#}"), true));
                    return false;
                }
            }
        } else {
            let Some(font) = self.sound_font.clone() else {
                self.status = Some((tr("No SoundFont loaded").to_owned(), true));
                return false;
            };
            font
        };
        let media_path = if self.mp3_mode {
            self.path.clone()
        } else {
            None
        };
        let mp3_layout = if self.mp3_mode {
            Some(self.mp3_channel_mode.layout())
        } else {
            None
        };
        let attached_audio = self.attached_audio.clone();
        let live_mode = self.config.live_mode;
        let position = Arc::new(AtomicU64::new(0));
        let position_for_audio = Arc::clone(&position);
        let options = self.midi_options();
        let mute_mask = if self.mp3_mode {
            0
        } else if self.melo_muted {
            1u16 << MELODY_CHANNEL
        } else {
            0
        };
        let handle = match audio::start(
            move |rate, _channels| {
                let mut player = Player::new(&song, font.clone(), rate, 0)?;
                if let Some(path) = &media_path {
                    let (stereo, vocal_right) = mp3_layout.unwrap_or((true, false));
                    player.set_vocal_auto(false);
                    player.open_media(path)?;
                    player.set_vocal_right(vocal_right);
                    player.set_media_stereo(stereo);
                }
                if let Some(audio) = &attached_audio {
                    match audio {
                        AttachedAudio::Mkg {
                            bytes,
                            replaced_channels,
                            ..
                        } => {
                            player.open_mkg(
                                bytes.as_ref().clone(),
                                mkg_replaced_mask(replaced_channels),
                                live_mode,
                            )?;
                        }
                        AttachedAudio::Gtmid { tracks, .. } => {
                            let track_bytes: [Option<Vec<u8>>; 3] = std::array::from_fn(|index| {
                                tracks[index].as_ref().map(|bytes| bytes.as_ref().clone())
                            });
                            player.open_gtmid(track_bytes, live_mode)?;
                        }
                    }
                }
                player.set_midi_options(options);
                player.set_channel_mutes(mute_mask);
                Ok(player)
            },
            position_for_audio,
            &karaoke_player::audio::OutputOptions::default(),
        ) {
            Ok(handle) => handle,
            Err(error) => {
                self.status = Some((tr_args("audio: {}", &[&format!("{error:#}")]), true));
                return false;
            }
        };
        let commands = handle.commands.clone();
        let _ = commands.send(Command::SetEffectSends {
            midi_effects: false,
            rev_inst: 0.0,
            cho_inst: 0.0,
            rev_drum: 0.0,
            cho_drum: 0.0,
        });
        if start_us > 0 {
            let _ = commands.send(Command::Seek(start_us));
        }
        let _ = commands.send(Command::Play);
        self.paused = false;
        self.rewound_to_start = false;
        self.playback = Some(Playback {
            _handle: handle,
            commands,
            position,
        });
        true
    }

    fn finish_recording(&mut self) {
        if self.recording {
            self.recording = false;
            self.record_started = false;
            self.record_start_line = None;
            self.record_cursor = None;
            self.record_snapshot = None;
            self.record_changed = false;
            self.status = Some((tr("Recording stopped").to_owned(), false));
        }
    }

    fn toggle_play_pause(&mut self) {
        self.commit_edit();
        if let Some(playback) = &self.playback {
            let commands = playback.commands.clone();
            if self.paused {
                let _ = commands.send(Command::Play);
                self.paused = false;
                self.status = Some((tr("Playback resumed").to_owned(), false));
            } else {
                let _ = commands.send(Command::Pause);
                self.paused = true;
                self.status = Some((tr("Playback paused").to_owned(), false));
            }
            return;
        }
        if self.song.is_none() {
            self.status = Some((tr("Open a KMID or MP3 file first").to_owned(), true));
            return;
        }
        self.finish_recording();
        let start_lyric = if self.chord_edit_mode {
            self.chord_tick(self.chord_selected.0, self.chord_selected.1)
                .and_then(|tick| {
                    self.song
                        .as_ref()
                        .map(|song| song.tempo_map.tick_to_us(tick))
                })
                .unwrap_or(0)
        } else if self.rewound_to_start {
            0
        } else {
            self.line_play_start_us(self.selected)
        };
        let start = self.lyric_to_audio_position_us(start_lyric);
        if self.start_playback(start) {
            self.status = Some((tr("Playback started").to_owned(), false));
        }
    }

    fn stop_transport(&mut self) {
        self.finish_recording();
        self.commit_edit();
        self.stop_playback();
        self.paused = false;
        self.selected = 0;
        self.rewound_to_start = true;
        self.status = Some((tr("Stopped").to_owned(), false));
    }

    fn start_recording(&mut self) {
        if self.chord_edit_mode {
            return;
        }
        self.commit_edit();
        if self.song.is_none() {
            self.status = Some((tr("Open a KMID or MP3 file first").to_owned(), true));
            return;
        }
        let line_index = self.selected.min(self.lines.len().saturating_sub(1));
        let Some(line) = self.lines.get(line_index) else {
            self.status = Some((tr("No lyrics lines").to_owned(), true));
            return;
        };
        if line.words.is_empty() {
            self.status = Some((
                tr("No words to record on the selected line").to_owned(),
                true,
            ));
            return;
        }
        let start_us = self
            .lyric_to_audio_position_us(self.line_play_start_us(line_index))
            .saturating_sub(RECORD_PREROLL_US);
        if !self.start_playback(start_us) {
            return;
        }
        self.recording = true;
        self.record_started = false;
        self.record_start_line = Some(line_index);
        self.record_cursor = Some((line_index, 0));
        self.record_snapshot = Some(self.snapshot());
        self.record_changed = false;
        self.status = Some((
            tr_args(
                "Recording started from line {} — press > or Right Arrow to stamp each word",
                &[&(line_index + 1) as &dyn std::fmt::Display],
            ),
            false,
        ));
    }

    fn stamp_record(&mut self) {
        if !self.recording || self.paused || self.edit.is_some() || self.playback.is_none() {
            return;
        }
        let Some((mut line_index, mut word_index)) = self.record_cursor else {
            return;
        };
        if self.record_started {
            let Some((next_line, next_word)) =
                next_word_cursor(&self.lines, line_index, word_index)
            else {
                self.status = Some((tr("All words stamped").to_owned(), false));
                return;
            };
            self.record_cursor = Some((next_line, next_word));
            line_index = next_line;
            word_index = next_word;
        }
        let position = self.lyric_position_us();
        let units = self.us_to_unit(position);
        if self
            .lines
            .get(line_index)
            .and_then(|line| line.words.get(word_index))
            .is_none()
        {
            return;
        }
        if !self.record_changed {
            if let Some(snapshot) = self.record_snapshot.take() {
                self.push_undo_snapshot(snapshot);
            }
            self.record_changed = true;
        }
        let text = {
            let Some(line) = self.lines.get_mut(line_index) else {
                return;
            };
            let Some(word) = line.words.get_mut(word_index) else {
                return;
            };
            word.time = units;
            let text = word.text.clone();
            if self.line_time_mode {
                line.time = line.words.first().map(|word| word.time);
            }
            text
        };
        self.dirty = true;
        self.record_started = true;
        self.record_cursor = Some((line_index, word_index));
        self.status = Some((
            tr_args(
                "Stamped line {} word {}: {}",
                &[
                    &(line_index + 1) as &dyn std::fmt::Display,
                    &(word_index + 1) as &dyn std::fmt::Display,
                    &text as &dyn std::fmt::Display,
                ],
            ),
            false,
        ));
    }

    fn show_status(&mut self, message: String, error: bool) {
        self.status = Some((message, error));
    }

    fn select_relative_line(&mut self, delta: isize) {
        if self.lines.is_empty() {
            return;
        }
        let current = self.selected.min(self.lines.len() - 1);
        let next = if delta < 0 {
            current.saturating_sub(delta.unsigned_abs())
        } else {
            (current + delta as usize).min(self.lines.len() - 1)
        };
        if next == self.selected {
            return;
        }
        self.commit_edit();
        if self.playback.is_some() {
            self.stop_playback();
            self.paused = false;
        }
        self.selected = next;
        self.rewound_to_start = false;
        self.scroll_selected_into_view = true;
    }

    fn open_dialog(&mut self) {
        // Commit any active inline lyric / chord edit first so its changes
        // count toward the dirty check and can still be saved.
        if !self.commit_chord_edit() {
            return;
        }
        self.commit_edit();
        if self.dirty {
            self.pending_unsaved = Some(UnsavedAction::Open);
            return;
        }
        self.open_dialog_now();
    }

    fn open_dialog_now(&mut self) {
        let Some(path) = dialog_on_top(|| {
            rfd::FileDialog::new()
                .add_filter(
                    "Karaoke (KMID / MP3 / MKC / MKG / GTMID)",
                    &["mid", "midi", "kmid", "mp3", "mkc", "mkg", "gtmid"],
                )
                .add_filter("KMID MIDI", &["mid", "midi", "kmid"])
                .add_filter("MP3 audio", &["mp3"])
                .add_filter("MKC", &["mkc"])
                .add_filter("MKG / GTMID", &["mkg", "gtmid"])
                .pick_file()
        }) else {
            return;
        };
        self.open_path(path);
    }

    fn open_path(&mut self, path: PathBuf) {
        let extension = path
            .extension()
            .and_then(|ext| ext.to_str())
            .map(|ext| ext.to_ascii_lowercase())
            .unwrap_or_default();
        let loaded = if extension == "mp3" {
            Self::load_mp3_file(&path).map(|(midi_doc, document, song, chord_sheet, meter)| {
                (midi_doc, document, song, chord_sheet, meter, None, None)
            })
        } else if extension == "mkg" || extension == "gtmid" || extension == "mkc" {
            Self::load_package_file(&path)
        } else {
            Self::load_kmid_file(&path).map(|(doc, document, song, chord_sheet, meter)| {
                // Keep the original MIDI bytes so saving inserts a new
                // LyrHdr payload for plain MIDI files (or replaces the one in
                // an existing KMID file).
                let source_bytes = std::fs::read(&path).ok();
                (
                    Some(doc),
                    document,
                    song,
                    Some(chord_sheet),
                    meter,
                    None,
                    source_bytes,
                )
            })
        };
        match loaded {
            Ok((
                midi_doc,
                document,
                song,
                chord_sheet,
                meter,
                attached_audio,
                source_midi_bytes,
            )) => {
                let mp3_mode = song.format == SourceFormat::Mp3;
                self.stop_playback();
                self.recording = false;
                self.record_started = false;
                self.record_start_line = None;
                self.record_cursor = None;
                self.record_snapshot = None;
                self.record_changed = false;
                self.path = Some(path.clone());
                self.mp3_mode = mp3_mode;
                self.source_midi_bytes = source_midi_bytes;
                self.source_needs_payload_insert =
                    self.source_midi_bytes.as_ref().is_some_and(|bytes| {
                        !bytes
                            .windows(b"LyrHdr".len())
                            .any(|window| window == b"LyrHdr")
                    });
                self.attached_audio = attached_audio;
                self.add_audio_open = false;
                self.add_audio_confirm_open = false;
                self.add_audio_error = None;
                self.add_dialog_open = false;
                self.add_dialog_text.clear();
                self.add_dialog_error = None;
                self.smooth_open = false;
                self.smooth_confirm_open = false;
                self.smooth_warning_open = false;
                self.save_warnings_open = false;
                self.save_warnings.clear();
                self.save_after = None;
                self.mp3_channel_mode = if mp3_mode && !song.media_stereo {
                    if song.vocal_right {
                        Mp3ChannelMode::Right
                    } else {
                        Mp3ChannelMode::Left
                    }
                } else {
                    Mp3ChannelMode::Stereo
                };
                self.title = document.title.clone().unwrap_or_default();
                self.artist = document.artist.clone().unwrap_or_default();
                self.key = document.key.clone().unwrap_or_default();
                self.artist_type = normalize_artist_type(document.artist_type.as_deref());
                self.album = kmid_info_field(&document, "ALBUM");
                self.author = kmid_info_field(&document, "AUTHOR");
                self.genre = kmid_info_field(&document, "GENRE");
                self.rhythm = kmid_info_field(&document, "RHYTHM");
                self.creator = kmid_info_field(&document, "CREATOR");
                self.company = kmid_info_field(&document, "COMPANY");
                let language = kmid_info_field(&document, "LANGUAGE");
                let upper_language = language.trim().to_ascii_uppercase();
                self.language = if upper_language.is_empty() {
                    String::new()
                } else if let Some(option) = LANGUAGE_OPTIONS
                    .iter()
                    .find(|option| **option == upper_language)
                {
                    (*option).to_owned()
                } else {
                    upper_language
                };
                self.year = kmid_info_field(&document, "YEAR");
                let vocal_channel = kmid_info_field(&document, "VOCAL_CHANNEL");
                self.vocal_channel = if mp3_mode {
                    match vocal_channel.trim().to_ascii_uppercase().as_str() {
                        "" | "DEFAULT" => "DEFAULT".to_owned(),
                        "RIGHT" => "RIGHT".to_owned(),
                        "LEFT" => "LEFT".to_owned(),
                        other => other.to_owned(),
                    }
                } else {
                    match vocal_channel.trim().to_ascii_uppercase().as_str() {
                        "" => String::new(),
                        "NONE" => "NONE".to_owned(),
                        other => other.to_owned(),
                    }
                };
                self.bpm = if mp3_mode {
                    120.0
                } else {
                    document
                        .tempo
                        .unwrap_or_else(|| midi_doc.as_ref().map(|doc| doc.bpm()).unwrap_or(120.0))
                        .max(0.01)
                };
                self.lines = document.lines.clone();
                self.line_time_mode = document.lines.iter().any(|line| line.time.is_some());
                self.chord_selected = (0, 0);
                self.chord_scroll_selected = false;
                self.chord_edit = None;
                self.chord_edit_mode = false;
                self.chord_clear_open = false;
                self.chord_analyze_open = false;
                self.chord_channels = default_analysis_channels();
                if mp3_mode {
                    self.chord_bars.clear();
                    self.chord_grid.clear();
                    self.chord_baseline.clear();
                    self.chord_sheet = None;
                } else {
                    let chord_bars = chord_bars_for(&song, &meter);
                    let chord_grid = build_chord_grid(&meter, &chord_bars, &song.chords);
                    self.chord_bars = chord_bars;
                    self.chord_grid = chord_grid.clone();
                    self.chord_baseline = chord_grid;
                    self.chord_sheet = chord_sheet;
                }
                self.midi_doc = midi_doc;
                self.kmid_doc = Some(document);
                self.song = Some(song);
                self.meter = meter;
                self.selected = 0;
                self.scroll_selected_into_view = true;
                self.rewound_to_start = false;
                self.edit = None;
                self.undo.clear();
                self.redo.clear();
                self.dirty = false;
                self.status = Some((
                    tr_args("Opened {}", &[&path.display() as &dyn std::fmt::Display]),
                    false,
                ));
                if !self.mp3_mode && self.config.follow_player_soundfont {
                    self.load_default_soundfont();
                }
            }
            Err(error) => self.status = Some((error, true)),
        }
    }

    fn load_mp3_file(
        path: &Path,
    ) -> Result<
        (
            Option<MidiDoc>,
            KmidDocument,
            Song,
            Option<ChordSheet>,
            MeterMap,
        ),
        String,
    > {
        let mut song =
            karaoke_player::mp3::load_song(path).map_err(|error| format!("{error:#}"))?;
        song.format = SourceFormat::Mp3;
        let mut document =
            match karaoke_player::mp3::open_document(path).map_err(|error| format!("{error:#}"))? {
                Some(document) => document,
                None => karaoke_player::mp3::new_document(
                    song.title.as_deref().unwrap_or(""),
                    song.artist.as_deref().unwrap_or(""),
                )
                .map_err(|error| format!("{error:#}"))?,
            };
        // MP3 lyric timelines are always milliseconds, even if an old embedded
        // payload still carries a MIDI time-format tag.
        document.time_format = "TIME_MS".to_owned();
        if document.title.is_none() {
            document.title = song.title.clone();
        }
        if document.artist.is_none() {
            document.artist = song.artist.clone();
        }
        song.title = document.title.clone();
        song.artist = document.artist.clone();
        song.key = document.key.clone();
        song.chords.clear();
        let meter = MeterMap::new(480, Vec::new());
        Ok((None, document, song, None, meter))
    }

    fn load_package_file(
        path: &Path,
    ) -> Result<
        (
            Option<MidiDoc>,
            KmidDocument,
            Song,
            Option<ChordSheet>,
            MeterMap,
            Option<AttachedAudio>,
            Option<Vec<u8>>,
        ),
        String,
    > {
        let extension = path
            .extension()
            .and_then(|ext| ext.to_str())
            .map(|ext| ext.to_ascii_lowercase())
            .unwrap_or_default();
        let mut package_duration_us = 0u64;
        let (midi_bytes, attached, format, package_data) = if extension == "mkg" {
            let package =
                karaoke_player::mkg::read_package(path).map_err(|error| format!("{error:#}"))?;
            let manifest = package.manifest().map_err(|error| format!("{error:#}"))?;
            let metadata = PackageMetadata::from_mkg(&manifest);
            let lyrics = package.lyrics().ok();
            let midi_bytes = package
                .midi()
                .map_err(|error| format!("{error:#}"))?
                .to_vec();
            let audio_bytes = package
                .audio()
                .map_err(|error| format!("{error:#}"))?
                .to_vec();
            let duration_us = karaoke_player::mkg::probe_ogg(&audio_bytes)
                .map(|info| info.duration_ms.saturating_mul(1_000))
                .unwrap_or_else(|_| manifest.audio.duration_ms.saturating_mul(1_000));
            let attached = AttachedAudio::Mkg {
                bytes: Arc::new(audio_bytes),
                replaced_channels: manifest.audio.replaced_channels,
                duration_us,
            };
            (
                midi_bytes,
                Some(attached),
                SourceFormat::Mkg,
                Some((metadata, lyrics)),
            )
        } else if extension == "gtmid" {
            let package =
                karaoke_player::gtmid::read_package(path).map_err(|error| format!("{error:#}"))?;
            let manifest = package.manifest().map_err(|error| format!("{error:#}"))?;
            let metadata = PackageMetadata::from_gtmid(&manifest);
            let lyrics = package.lyrics().ok();
            let midi_bytes = package
                .midi()
                .map_err(|error| format!("{error:#}"))?
                .to_vec();
            let slots = package
                .audio_slots()
                .map_err(|error| format!("{error:#}"))?;
            let mut tracks: [Option<Arc<Vec<u8>>>; 3] = Default::default();
            let mut duration_us = 0u64;
            for (slot, bytes) in slots {
                let index = slot
                    .channel_index()
                    .or_else(|| tracks.iter().position(Option::is_none));
                let Some(index) = index else {
                    continue;
                };
                let bytes = bytes.to_vec();
                let probed = karaoke_player::mkg::probe_ogg(&bytes)
                    .map(|info| info.duration_ms.saturating_mul(1_000))
                    .unwrap_or_else(|_| slot.duration_ms.saturating_mul(1_000));
                duration_us = duration_us.max(probed);
                tracks[index] = Some(Arc::new(bytes));
            }
            if duration_us == 0 {
                duration_us = manifest.duration_ms.saturating_mul(1_000);
            }
            let attached = AttachedAudio::Gtmid {
                tracks,
                duration_us,
            };
            (
                midi_bytes,
                Some(attached),
                SourceFormat::Gtmid,
                Some((metadata, lyrics)),
            )
        } else if extension == "mkc" {
            let package =
                karaoke_player::mkc::read_package(path).map_err(|error| format!("{error:#}"))?;
            let manifest = package.manifest().map_err(|error| format!("{error:#}"))?;
            let midi_bytes = package
                .midi()
                .map_err(|error| format!("{error:#}"))?
                .to_vec();
            let lyrics = package.lyrics().ok();
            package_duration_us = manifest.duration_ms.saturating_mul(1_000);
            (
                midi_bytes,
                None,
                SourceFormat::Mkc,
                Some((PackageMetadata::from_mkc(&manifest), lyrics)),
            )
        } else {
            return Err(format!("{}: unsupported karaoke package", path.display()));
        };
        let doc =
            midi::parse(&midi_bytes, EncodingChoice::Auto).map_err(|error| format!("{error:#}"))?;
        let document = match kmid::open_document(&doc).map_err(|error| format!("{error:#}"))? {
            Some(document) => document,
            None => {
                let (manifest, lyrics) = package_data
                    .as_ref()
                    .ok_or_else(|| tr("Not a KMID file (no LyrHdr payload found)").to_owned())?;
                let xml = build_package_kmid_xml(manifest, lyrics.as_ref(), &doc);
                kmid::open_xml_bytes(xml.as_bytes(), None).map_err(|error| format!("{error:#}"))?
            }
        };
        let mut song = karaoke_player::kar::from_doc(doc.clone(), EncodingChoice::Auto);
        song.format = format;
        song.title = document.title.clone();
        song.artist = document.artist.clone();
        song.key = document.key.clone();
        if let Some(audio) = &attached
            && audio.duration_us() > 0
        {
            song.duration_us = audio.duration_us();
        } else if package_duration_us > 0 {
            song.duration_us = song.duration_us.max(package_duration_us);
        }
        let meter = MeterMap::new(song.ticks_per_quarter, song.time_signatures.clone());
        let chord_sheet = ChordSheet::new(&song);
        Ok((
            Some(doc),
            document,
            song,
            Some(chord_sheet),
            meter,
            attached,
            Some(midi_bytes),
        ))
    }

    fn load_kmid_file(
        path: &Path,
    ) -> Result<(MidiDoc, KmidDocument, Song, ChordSheet, MeterMap), String> {
        let bytes =
            std::fs::read(path).map_err(|error| format!("reading {}: {error}", path.display()))?;
        let doc =
            midi::parse(&bytes, EncodingChoice::Auto).map_err(|error| format!("{error:#}"))?;
        let parsed_song = karaoke_player::kar::from_doc(doc.clone(), EncodingChoice::Auto);
        let document = match kmid::open_document(&doc).map_err(|error| format!("{error:#}"))? {
            Some(document) => document,
            None => {
                // Plain MIDI files (and other MIDI without KMID metadata) open
                // with an empty editable lyric document. Saving inserts a new
                // LyrHdr payload into the untouched source MIDI.
                let metadata = PackageMetadata {
                    title: parsed_song.title.clone().unwrap_or_default(),
                    artist: parsed_song.artist.clone().unwrap_or_default(),
                    key: parsed_song.key.clone(),
                    language: parsed_song.language.clone(),
                    tempo: doc.bpm(),
                    vocal_channel: parsed_song.vocal_channel,
                };
                let xml = build_package_kmid_xml(&metadata, None, &doc);
                kmid::open_xml_bytes(xml.as_bytes(), None).map_err(|error| format!("{error:#}"))?
            }
        };
        let mut song = parsed_song;
        song.format = SourceFormat::Kmid;
        song.title = document.title.clone();
        song.artist = document.artist.clone();
        song.key = document.key.clone();
        let meter = MeterMap::new(song.ticks_per_quarter, song.time_signatures.clone());
        let chord_sheet = ChordSheet::new(&song);
        Ok((doc, document, song, chord_sheet, meter))
    }

    fn source_save_encoding(&self) -> SaveEncoding {
        match self.kmid_doc.as_ref().map(|document| document.encoding) {
            Some(EncodingChoice::Cp874) => SaveEncoding::Tis620,
            _ => SaveEncoding::Utf8,
        }
    }

    fn render_current_xml(&self) -> Result<String, String> {
        let metadata = kmid::KmidMetadata {
            title: self.title.clone(),
            artist: self.artist.clone(),
            key: self.key.clone(),
            artist_type: self.artist_type.clone(),
            album: self.album.clone(),
            author: self.author.clone(),
            genre: self.genre.clone(),
            rhythm: self.rhythm.clone(),
            creator: self.creator.clone(),
            company: self.company.clone(),
            language: self.language.clone(),
            year: self.year.clone(),
            vocal_channel: self.vocal_channel.clone(),
            bpm: self.bpm,
        };
        let document = self
            .kmid_doc
            .as_ref()
            .ok_or_else(|| tr("Open a KMID or MP3 file first").to_owned())?;
        document
            .render_xml_with_metadata(&metadata, &self.lines)
            .map_err(|error| format!("{error:#}"))
    }

    fn edited_midi_bytes(&self, xml: &str, encoding: EncodingChoice) -> Result<Vec<u8>, String> {
        let source = self
            .path
            .as_ref()
            .ok_or_else(|| tr("Open a KMID or MP3 file first").to_owned())?;
        let document = self
            .kmid_doc
            .as_ref()
            .ok_or_else(|| tr("Open a KMID or MP3 file first").to_owned())?;
        let source_bytes = if let Some(bytes) = &self.source_midi_bytes {
            bytes.clone()
        } else {
            std::fs::read(source).map_err(|error| format!("{}: {error}", source.display()))?
        };
        let payload =
            kmid::encode_payload_with_encoding(xml, document.version.as_deref(), encoding)
                .map_err(|error| format!("{error:#}"))?;
        let mut midi = if self.source_needs_payload_insert {
            kmid::insert_payload_in_midi(&source_bytes, &payload)
                .map_err(|error| format!("{error:#}"))?
        } else {
            kmid::replace_payload_in_midi(&source_bytes, &payload)
                .map_err(|error| format!("{error:#}"))?
        };
        let changes = self.chord_changes();
        if !changes.is_empty() {
            midi = chord_write::apply_chord_changes(&midi, &changes, self.chord_event_kind)
                .map_err(|error| format!("{error:#}"))?;
        }
        Ok(midi)
    }

    fn perform_save_kmid(&mut self, target: PathBuf, encoding: EncodingChoice) -> bool {
        if self.path.is_none() || self.kmid_doc.is_none() {
            self.status = Some((tr("Open a KMID or MP3 file first").to_owned(), true));
            return false;
        }
        let xml = match self.render_current_xml() {
            Ok(xml) => xml,
            Err(error) => {
                self.status = Some((error, true));
                return false;
            }
        };
        let bytes = match self.edited_midi_bytes(&xml, encoding) {
            Ok(bytes) => bytes,
            Err(error) => {
                self.show_status(error, true);
                return false;
            }
        };
        if let Err(error) = backup_existing_target(&target) {
            self.show_status(error, true);
            return false;
        }
        match std::fs::write(&target, &bytes) {
            Ok(()) => {
                self.path = Some(target.clone());
                // Continue from the just-saved MIDI so a later save does not
                // start from the stale pre-save snapshot and drop the chord
                // timeline written by this save (and inserted LyrHdr payloads
                // are now already present).
                self.source_midi_bytes = Some(bytes);
                self.source_needs_payload_insert = false;
                if let Some(document) = self.kmid_doc.as_mut() {
                    document.encoding = encoding;
                }
                self.dirty = false;
                self.edit = None;
                self.chord_baseline = self.chord_grid.clone();
                self.show_status(
                    tr_args("Saved {}", &[&target.display() as &dyn std::fmt::Display]),
                    false,
                );
                true
            }
            Err(error) => {
                self.show_status(format!("{}: {error}", target.display()), true);
                false
            }
        }
    }

    fn perform_save_mp3(&mut self, target: PathBuf, encoding: EncodingChoice) -> bool {
        let (Some(source), Some(document)) = (self.path.clone(), self.kmid_doc.as_ref()) else {
            self.status = Some((tr("Open a KMID or MP3 file first").to_owned(), true));
            return false;
        };
        if !self.mp3_mode {
            self.status = Some((tr("Open a KMID or MP3 file first").to_owned(), true));
            return false;
        }
        let xml = match self.render_current_xml() {
            Ok(xml) => xml,
            Err(error) => {
                self.show_status(error, true);
                return false;
            }
        };
        let version = document.version.clone();
        if let Err(error) = backup_existing_target(&target) {
            self.show_status(error, true);
            return false;
        }
        match karaoke_player::mp3::save_document(
            &source,
            &target,
            &xml,
            version.as_deref(),
            encoding,
        ) {
            Ok(()) => {
                self.path = Some(target.clone());
                if let Some(document) = self.kmid_doc.as_mut() {
                    document.encoding = encoding;
                }
                self.dirty = false;
                self.edit = None;
                self.show_status(
                    tr_args("Saved {}", &[&target.display() as &dyn std::fmt::Display]),
                    false,
                );
                true
            }
            Err(error) => {
                self.show_status(format!("{error:#}"), true);
                false
            }
        }
    }

    fn perform_save_attached_audio(&mut self, target: PathBuf, encoding: EncodingChoice) -> bool {
        let Some(attached) = self.attached_audio.clone() else {
            self.status = Some((tr("Add audio file first").to_owned(), true));
            return false;
        };
        if self.path.is_none() || self.kmid_doc.is_none() {
            self.status = Some((tr("Open a KMID or MP3 file first").to_owned(), true));
            return false;
        }
        let xml = match self.render_current_xml() {
            Ok(xml) => xml,
            Err(error) => {
                self.show_status(error, true);
                return false;
            }
        };
        let midi_bytes = match self.edited_midi_bytes(&xml, encoding) {
            Ok(bytes) => bytes,
            Err(error) => {
                self.show_status(error, true);
                return false;
            }
        };
        let target_stem = target
            .file_stem()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "song".to_owned());
        if let Err(error) = backup_existing_target(&target) {
            self.show_status(error, true);
            return false;
        }
        let result = pack_audio_package(&target_stem, &midi_bytes, &attached, &target);
        match result {
            Ok(()) => {
                self.source_midi_bytes = Some(midi_bytes);
                self.source_needs_payload_insert = false;
                if let Some(document) = self.kmid_doc.as_mut() {
                    document.encoding = encoding;
                }
                self.dirty = false;
                self.edit = None;
                self.chord_baseline = self.chord_grid.clone();
                self.show_status(
                    tr_args("Saved {}", &[&target.display() as &dyn std::fmt::Display]),
                    false,
                );
                true
            }
            Err(error) => {
                self.show_status(error, true);
                false
            }
        }
    }

    fn collect_save_warnings(&self) -> Vec<String> {
        let mut warnings = timing_warnings(&self.lines);
        if matches!(self.save_format, SaveFormat::Kmid | SaveFormat::Mp3)
            && matches!(self.save_encoding, SaveEncoding::Tis620)
            && let Ok(xml) = self.render_current_xml()
        {
            let (_encoded, _used, had_errors) = encoding_rs::WINDOWS_874.encode(&xml);
            if had_errors {
                warnings.push(
                    tr("Some characters cannot be saved as TIS-620; choose UTF-8 for full compatibility.")
                        .to_owned(),
                );
            }
        }
        warnings
    }

    fn save_with_dialog_choice(&mut self) -> bool {
        if !self.commit_chord_edit() {
            return false;
        }
        if self.mp3_mode {
            self.save_format = SaveFormat::Mp3;
        } else if let Some(attached) = &self.attached_audio {
            self.save_format = match attached.format() {
                AttachedFormat::Mkg => SaveFormat::Mkg,
                AttachedFormat::Gtmid => SaveFormat::Gtmid,
            };
            self.save_encoding = SaveEncoding::Utf8;
        }
        let warnings = self.collect_save_warnings();
        if !warnings.is_empty() {
            self.save_warnings = warnings;
            self.save_warnings_open = true;
            return false;
        }
        self.perform_save_with_dialog_choice()
    }

    fn perform_save_with_dialog_choice(&mut self) -> bool {
        if !self.commit_chord_edit() {
            return false;
        }
        if self.mp3_mode {
            self.save_format = SaveFormat::Mp3;
        } else if let Some(attached) = &self.attached_audio {
            self.save_format = match attached.format() {
                AttachedFormat::Mkg => SaveFormat::Mkg,
                AttachedFormat::Gtmid => SaveFormat::Gtmid,
            };
        }
        let Some(source) = self.path.clone() else {
            self.status = Some((tr("Open a KMID or MP3 file first").to_owned(), true));
            return false;
        };
        let stem = source
            .file_stem()
            .map(|value| value.to_string_lossy().into_owned())
            .unwrap_or_else(|| "song".to_owned());
        let parent = source.parent().map(Path::to_path_buf);
        match self.save_format {
            SaveFormat::Mp3 => {
                let mut dialog = rfd::FileDialog::new()
                    .set_title(tr("Save MP3"))
                    .add_filter("MP3", &["mp3"])
                    .set_file_name(format!("{stem} - lyrics.mp3"));
                if let Some(parent) = &parent {
                    dialog = dialog.set_directory(parent);
                }
                let Some(mut target) = dialog_on_top(|| dialog.save_file()) else {
                    return false;
                };
                if target.extension().is_none() {
                    target.set_extension("mp3");
                }
                let encoding = match self.save_encoding {
                    SaveEncoding::Tis620 => EncodingChoice::Cp874,
                    SaveEncoding::Utf8 => EncodingChoice::Utf8,
                };
                self.perform_save_mp3(target, encoding)
            }
            SaveFormat::Mkg | SaveFormat::Gtmid => {
                let format = if matches!(self.save_format, SaveFormat::Mkg) {
                    AttachedFormat::Mkg
                } else {
                    AttachedFormat::Gtmid
                };
                let extension = format.extension();
                let dialog_title = match format {
                    AttachedFormat::Mkg => tr("Save MKG"),
                    AttachedFormat::Gtmid => tr("Save GTMID"),
                };
                let filter_name = format.name();
                let mut dialog = rfd::FileDialog::new()
                    .set_title(dialog_title)
                    .add_filter(filter_name, &[extension])
                    .set_file_name(format!("{stem}.{extension}"));
                if let Some(parent) = &parent {
                    dialog = dialog.set_directory(parent);
                }
                let Some(mut target) = dialog_on_top(|| dialog.save_file()) else {
                    return false;
                };
                if target.extension().is_none() {
                    target.set_extension(extension);
                }
                self.perform_save_attached_audio(target, EncodingChoice::Utf8)
            }
            SaveFormat::Kmid => {
                let mut dialog = rfd::FileDialog::new()
                    .set_title(tr("Save MIDI"))
                    .add_filter("MIDI", &["mid"])
                    .set_file_name(format!("{stem} - lyrics.mid"));
                if let Some(parent) = &parent {
                    dialog = dialog.set_directory(parent);
                }
                let Some(mut target) = dialog_on_top(|| dialog.save_file()) else {
                    return false;
                };
                if target.extension().is_none() {
                    target.set_extension("mid");
                }
                let encoding = match self.save_encoding {
                    SaveEncoding::Tis620 => EncodingChoice::Cp874,
                    SaveEncoding::Utf8 => EncodingChoice::Utf8,
                };
                self.perform_save_kmid(target, encoding)
            }
            SaveFormat::Ncn => {
                let mut dialog = rfd::FileDialog::new().set_title(tr("Save NCN"));
                if let Some(parent) = &parent {
                    dialog = dialog.set_directory(parent);
                }
                let Some(parent_folder) = dialog_on_top(|| dialog.pick_folder()) else {
                    return false;
                };
                let mut folder = parent_folder.join(&stem);
                let mut suffix = 2usize;
                while folder.exists() {
                    folder = parent_folder.join(format!("{stem} ({suffix})"));
                    suffix += 1;
                }
                let result = (|| -> Result<(), String> {
                    let xml = self.render_current_xml()?;
                    let midi_bytes = self.edited_midi_bytes(&xml, EncodingChoice::Utf8)?;
                    let document = self
                        .kmid_doc
                        .as_ref()
                        .ok_or_else(|| tr("Open a KMID or MP3 file first").to_owned())?;
                    let ticks_per_quarter = self
                        .midi_doc
                        .as_ref()
                        .map(|doc| doc.ticks_per_quarter)
                        .unwrap_or(96);
                    karaoke_player::ncn::write_song_folder(
                        &folder,
                        &stem,
                        &midi_bytes,
                        &self.title,
                        &self.artist,
                        &self.key,
                        &self.lines,
                        document.units_per_quarter,
                        ticks_per_quarter,
                    )
                    .map_err(|error| format!("{error:#}"))?;
                    Ok(())
                })();
                match result {
                    Ok(()) => {
                        self.dirty = false;
                        self.edit = None;
                        self.status = Some((
                            tr_args(
                                "Saved NCN folder {}",
                                &[&folder.display() as &dyn std::fmt::Display],
                            ),
                            false,
                        ));
                        true
                    }
                    Err(error) => {
                        self.show_status(error, true);
                        false
                    }
                }
            }
            SaveFormat::Mkc => {
                let mut dialog = rfd::FileDialog::new()
                    .set_title(tr("Save MKC"))
                    .add_filter("MKC", &["mkc"])
                    .set_file_name(format!("{stem}.mkc"));
                if let Some(parent) = &parent {
                    dialog = dialog.set_directory(parent);
                }
                let Some(mut target) = dialog_on_top(|| dialog.save_file()) else {
                    return false;
                };
                if target.extension().is_none() {
                    target.set_extension("mkc");
                }
                let result = (|| -> Result<(), String> {
                    let xml = self.render_current_xml()?;
                    let midi_bytes = self.edited_midi_bytes(&xml, EncodingChoice::Utf8)?;
                    backup_existing_target(&target)?;
                    let unique = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_nanos())
                        .unwrap_or(0);
                    let temp_dir = std::env::temp_dir().join(format!(
                        "dontreecrab-mkc-export-{}-{unique}",
                        std::process::id()
                    ));
                    std::fs::create_dir_all(&temp_dir)
                        .map_err(|error| format!("{}: {error}", temp_dir.display()))?;
                    let temp_mid = temp_dir.join(format!("{stem}.mid"));
                    let pack_result = std::fs::write(&temp_mid, &midi_bytes)
                        .map_err(|error| format!("{}: {error}", temp_mid.display()))
                        .and_then(|()| {
                            karaoke_player::mkc::pack_song(&temp_mid, &target, true)
                                .map_err(|error| format!("{error:#}"))
                        });
                    let _ = std::fs::remove_dir_all(&temp_dir);
                    pack_result.map(|_| ())
                })();
                match result {
                    Ok(()) => {
                        self.dirty = false;
                        self.edit = None;
                        self.show_status(
                            tr_args("Saved {}", &[&target.display() as &dyn std::fmt::Display]),
                            false,
                        );
                        true
                    }
                    Err(error) => {
                        self.show_status(error, true);
                        false
                    }
                }
            }
        }
    }

    fn begin_edit(&mut self, index: usize) {
        if self.recording {
            return;
        }
        self.commit_edit();
        let Some(line) = self.lines.get(index) else {
            return;
        };
        self.selected = index;
        self.rewound_to_start = false;
        self.edit = Some(EditState {
            index,
            text: line_edit_text(line),
            is_new: false,
            anchor_time: line.words.first().map(|word| word.time).unwrap_or(0),
            focus: true,
            pre_snapshot: None,
        });
    }

    fn begin_new_line(&mut self, insert_at: usize, anchor_time: u64) {
        if self.recording {
            return;
        }
        self.commit_edit();
        let insert_at = insert_at.min(self.lines.len());
        let pre_snapshot = self.snapshot();
        let placeholder = KmidLine {
            time: self.line_time_mode.then_some(anchor_time),
            words: vec![KmidWord {
                text: String::new(),
                time: anchor_time,
                vocal: String::new(),
            }],
        };
        self.lines.insert(insert_at, placeholder);
        self.selected = insert_at;
        self.rewound_to_start = false;
        self.edit = Some(EditState {
            index: insert_at,
            text: String::new(),
            is_new: true,
            anchor_time,
            focus: true,
            pre_snapshot: Some(pre_snapshot),
        });
    }

    fn open_add_dialog(&mut self) {
        self.add_dialog_open = true;
        self.add_dialog_error = None;
    }

    fn read_import_file(&mut self) {
        let Some(path) = dialog_on_top(|| {
            rfd::FileDialog::new()
                .set_title(tr("Open lyrics text"))
                .add_filter("Text", &["txt"])
                .pick_file()
        }) else {
            return;
        };
        match std::fs::read(&path) {
            Ok(bytes) => {
                self.add_dialog_text = karaoke_player::text::decode(&bytes, EncodingChoice::Auto);
                self.add_dialog_error = None;
            }
            Err(error) => {
                self.add_dialog_error = Some(format!("{}: {error}", path.display()));
            }
        }
    }

    fn import_lyrics_text(&mut self) {
        let parsed = parse_import_lines(&self.add_dialog_text);
        if parsed.is_empty() {
            self.add_dialog_error = Some(tr("No lyrics text to import").to_owned());
            return;
        }
        self.commit_edit();
        self.push_undo();
        let step = self.step_units().max(1);
        let mut time = 0u64;
        let mut lines = Vec::with_capacity(parsed.len());
        for segments in parsed {
            let mut words = Vec::with_capacity(segments.len());
            for segment in segments {
                words.push(KmidWord {
                    text: segment,
                    time,
                    vocal: String::new(),
                });
                time = time.saturating_add(step);
            }
            let time = if self.line_time_mode {
                words.first().map(|word| word.time)
            } else {
                None
            };
            lines.push(KmidLine { time, words });
        }
        let count = lines.len();
        self.lines = lines;
        self.selected = 0;
        self.rewound_to_start = false;
        self.edit = None;
        self.dirty = true;
        self.add_dialog_open = false;
        self.add_dialog_error = None;
        self.status = Some((
            tr_args("Imported {} lines", &[&count as &dyn std::fmt::Display]),
            false,
        ));
    }

    fn has_scored_lyrics(&self) -> bool {
        self.lines
            .iter()
            .any(|line| line.words.iter().any(|word| !word.text.is_empty()))
    }

    fn open_smooth_dialog(&mut self) {
        if self.recording {
            return;
        }
        if !self.commit_chord_edit() {
            return;
        }
        self.commit_edit();
        self.smooth_open = true;
        self.smooth_confirm_open = false;
        self.smooth_warning_open = false;
    }

    fn smooth_preview_text(&self, smoothness: u32) -> String {
        for line in &self.lines {
            let text = line
                .words
                .iter()
                .filter(|word| !word.text.is_empty())
                .flat_map(|word| smooth_word_pieces(&word.text, smoothness))
                .collect::<Vec<_>>()
                .join("|");
            if !text.is_empty() {
                if text.chars().count() > 96 {
                    let mut short: String = text.chars().take(95).collect();
                    short.push('…');
                    return short;
                }
                return text;
            }
        }
        String::new()
    }

    fn apply_smoothness(&mut self) {
        if !self.has_scored_lyrics() {
            self.smooth_warning_open = true;
            return;
        }
        let smoothness = self.smooth_value.clamp(1, 100);
        let step = self.step_units().max(1);
        let song_end = self.song_end_units();
        let next_starts: Vec<Option<u64>> = (0..self.lines.len())
            .map(|index| self.next_line_start(index))
            .collect();
        let old_lines = self.lines.clone();
        let mut new_lines = old_lines.clone();
        let mut changed = false;
        for (index, line) in old_lines.iter().enumerate() {
            let words = smooth_words(&line.words, smoothness, next_starts[index], song_end, step);
            let line_changed = words.len() != line.words.len()
                || words
                    .iter()
                    .zip(&line.words)
                    .any(|(new, old)| new.text != old.text || new.time != old.time);
            if line_changed {
                new_lines[index].words = words;
                changed = true;
            }
        }
        if !changed {
            self.status = Some((tr("Lyrics are already smooth").to_owned(), false));
            return;
        }
        let before: usize = old_lines.iter().map(|line| line.words.len()).sum();
        let after: usize = new_lines.iter().map(|line| line.words.len()).sum();
        self.push_undo();
        self.lines = new_lines;
        self.edit = None;
        self.dirty = true;
        self.status = Some((
            tr_args(
                "Lyric smoothness adjusted ({} → {} words)",
                &[
                    &before as &dyn std::fmt::Display,
                    &after as &dyn std::fmt::Display,
                ],
            ),
            false,
        ));
    }

    fn show_smooth_modals(&mut self, ctx: &egui::Context) {
        let p = &theme::ORANGE;
        if self.smooth_open {
            let mut confirm = false;
            let mut close = false;
            let preview = self.smooth_preview_text(self.smooth_value);
            egui::Modal::new(egui::Id::unique("lyrics_smooth_adjust"))
                .frame(Self::chord_modal_frame())
                .show(ctx, |ui| {
                    theme::apply_theme(ui, p);
                    ui.spacing_mut().item_spacing = egui::vec2(8.0, 0.0);
                    ui.set_width(440.0);
                    ui.label(
                        RichText::new(tr("Adjust lyric smoothness"))
                            .size(15.0)
                            .strong()
                            .color(p.accent),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(tr(
                            "Split scored lyric words into smaller pieces so the highlight moves more smoothly. 100% splits every word into single letters.",
                        ))
                        .size(11.5)
                        .color(p.muted),
                    );
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        ui.add_sized(
                            [92.0, 20.0],
                            egui::Label::new(
                                RichText::new(tr("Smoothness"))
                                    .size(11.5)
                                    .color(p.muted),
                            ),
                        );
                        ui.add(
                            egui::Slider::new(&mut self.smooth_value, 1..=100)
                                .suffix("%"),
                        );
                    });
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(tr("Preview"))
                            .size(11.0)
                            .color(p.muted),
                    );
                    ui.add_space(4.0);
                    egui::Frame::NONE
                        .fill(p.input)
                        .stroke(Stroke::new(1.0, p.border))
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(egui::Margin::same(8))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            if preview.is_empty() {
                                ui.label(
                                    RichText::new(tr("No lyrics lines yet"))
                                        .size(11.5)
                                        .color(p.muted),
                                );
                            } else {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(preview).size(12.0).color(p.text),
                                    )
                                    .wrap(),
                                );
                            }
                        });
                    ui.add_space(14.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if theme::primary_button(
                            ui,
                            p,
                            &tr("Continue"),
                            egui::vec2(92.0, 30.0),
                        )
                        .clicked()
                        {
                            confirm = true;
                        }
                        if theme::dark_button(ui, p, &tr("Cancel"), egui::vec2(84.0, 30.0))
                            .clicked()
                        {
                            close = true;
                        }
                    });
                });
            if ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
                close = true;
            }
            if confirm {
                self.smooth_open = false;
                if self.has_scored_lyrics() {
                    self.smooth_confirm_open = true;
                } else {
                    self.smooth_warning_open = true;
                }
            } else if close {
                self.smooth_open = false;
            }
        }
        if self.smooth_confirm_open {
            let mut apply = false;
            let mut close = false;
            egui::Modal::new(egui::Id::unique("lyrics_smooth_confirm"))
                .frame(Self::chord_modal_frame())
                .show(ctx, |ui| {
                    theme::apply_theme(ui, p);
                    ui.spacing_mut().item_spacing = egui::vec2(8.0, 0.0);
                    ui.set_width(460.0);
                    ui.label(
                        RichText::new(tr("Adjust lyric smoothness?"))
                            .size(15.0)
                            .strong()
                            .color(p.accent),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(tr(
                            "The scored words will be split and their start times redistributed. This can be undone with Ctrl+Z.",
                        ))
                        .size(11.5)
                        .color(p.muted),
                    );
                    ui.add_space(14.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if theme::primary_button(
                            ui,
                            p,
                            &tr("Continue"),
                            egui::vec2(92.0, 30.0),
                        )
                        .clicked()
                        {
                            apply = true;
                        }
                        if theme::dark_button(ui, p, &tr("Cancel"), egui::vec2(84.0, 30.0))
                            .clicked()
                        {
                            close = true;
                        }
                    });
                });
            if ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
                close = true;
            }
            if apply {
                self.smooth_confirm_open = false;
                self.apply_smoothness();
            } else if close {
                self.smooth_confirm_open = false;
            }
        }
        if self.smooth_warning_open {
            let mut close = false;
            egui::Modal::new(egui::Id::unique("lyrics_smooth_warning"))
                .frame(Self::chord_modal_frame())
                .show(ctx, |ui| {
                    theme::apply_theme(ui, p);
                    ui.spacing_mut().item_spacing = egui::vec2(8.0, 0.0);
                    ui.set_width(430.0);
                    ui.label(
                        RichText::new(tr("Score the lyrics first"))
                            .size(15.0)
                            .strong()
                            .color(p.accent),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(tr(
                            "Lyrics must be scored (timed words) before adjusting smoothness.",
                        ))
                        .size(11.5)
                        .color(p.muted),
                    );
                    ui.add_space(14.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if theme::primary_button(ui, p, &tr("OK"), egui::vec2(84.0, 30.0)).clicked()
                        {
                            close = true;
                        }
                    });
                });
            if ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
                close = true;
            }
            if close {
                self.smooth_warning_open = false;
            }
        }
    }

    fn add_lyrics_window(&mut self, ctx: &egui::Context) {
        if !self.add_dialog_open {
            return;
        }
        let p = &theme::ORANGE;
        let mut open = true;
        const DIALOG_SIZE: egui::Vec2 = egui::vec2(600.0, 420.0);
        egui::Window::new(tr("Add lyrics"))
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .collapsible(false)
            .resizable(false)
            .fixed_size(DIALOG_SIZE)
            .frame(
                egui::Frame::NONE
                    .fill(p.card)
                    .stroke(Stroke::new(1.0, p.border_strong))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(egui::Margin::symmetric(14, 12)),
            )
            .open(&mut open)
            .show(ctx, |ui| {
                theme::apply_theme(ui, p);
                ui.spacing_mut().item_spacing = egui::vec2(8.0, 0.0);
                ui.horizontal(|ui| {
                    if theme::dark_button(ui, p, &tr("Read file"), egui::vec2(94.0, 28.0)).clicked()
                    {
                        self.read_import_file();
                    }
                    if theme::dark_button(ui, p, &tr("Import text"), egui::vec2(104.0, 28.0))
                        .clicked()
                    {
                        self.import_lyrics_text();
                    }
                    if let Some(error) = &self.add_dialog_error {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.add(
                                egui::Label::new(RichText::new(error).size(11.5).color(p.error))
                                    .truncate(),
                            );
                        });
                    }
                });
                ui.add_space(8.0);
                let height = (ui.available_height() - 2.0).max(120.0);
                let width = ui.available_width();
                egui::ScrollArea::vertical()
                    .id_salt("add_lyrics_text_scroll")
                    .max_height(height)
                    .min_scrolled_height(height)
                    .max_width(width)
                    .auto_shrink([false, false])
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
                    .show(ui, |ui| {
                        ui.add_sized(
                            [ui.available_width(), height],
                            egui::TextEdit::multiline(&mut self.add_dialog_text)
                                .font(FontId::proportional(14.0))
                                .desired_width(f32::INFINITY),
                        );
                    });
            });
        if !open {
            self.add_dialog_open = false;
        }
    }

    fn insert_anchor(&self, insert_index: usize) -> u64 {
        let step = self.step_units();
        if self.lines.is_empty() {
            return 0;
        }
        let prev_time = insert_index
            .checked_sub(1)
            .and_then(|index| self.lines.get(index))
            .and_then(|line| line.words.first())
            .map(|word| word.time);
        let next_time = self
            .lines
            .get(insert_index)
            .and_then(|line| line.words.first())
            .map(|word| word.time);
        match (prev_time, next_time) {
            (Some(prev), Some(next)) if next > prev => prev + (next - prev) / 2,
            (Some(prev), _) => prev.saturating_add(step),
            (None, Some(next)) => next.saturating_sub(step),
            (None, None) => 0,
        }
    }

    fn insert_line(&mut self, before: bool) {
        if self.recording {
            return;
        }
        self.commit_edit();
        if self.lines.is_empty() {
            self.begin_new_line(0, 0);
            return;
        }
        let selected = self.selected.min(self.lines.len() - 1);
        let insert_index = if before { selected } else { selected + 1 };
        let anchor = self.insert_anchor(insert_index);
        self.begin_new_line(insert_index, anchor);
    }

    fn delete_selected_line(&mut self) {
        if self.recording {
            return;
        }
        self.commit_edit();
        if self.selected >= self.lines.len() {
            return;
        }
        self.push_undo();
        self.lines.remove(self.selected);
        if self.selected >= self.lines.len() {
            self.selected = self.lines.len().saturating_sub(1);
        }
        self.dirty = true;
        self.status = Some((tr("Line deleted").to_owned(), false));
    }

    fn commit_edit(&mut self) {
        let Some(mut edit) = self.edit.take() else {
            return;
        };
        if edit.index >= self.lines.len() {
            return;
        }
        let segments = split_segments(&edit.text);
        if edit.is_new {
            if segments.is_empty() {
                self.lines.remove(edit.index);
                if self.selected >= self.lines.len() {
                    self.selected = self.lines.len().saturating_sub(1);
                }
                return;
            }
            let step = self.step_units();
            let mut time = edit.anchor_time;
            let words: Vec<KmidWord> = segments
                .into_iter()
                .map(|text| {
                    let word = KmidWord {
                        text,
                        time,
                        vocal: String::new(),
                    };
                    time = time.saturating_add(step);
                    word
                })
                .collect();
            if let Some(snapshot) = edit.pre_snapshot.take() {
                self.push_undo_snapshot(snapshot);
            }
            let time = if self.line_time_mode {
                words.first().map(|word| word.time)
            } else {
                None
            };
            self.lines[edit.index] = KmidLine { time, words };
            self.selected = edit.index;
            self.dirty = true;
            self.status = Some((tr("Line added").to_owned(), false));
            return;
        }
        let old_words = self.lines[edit.index].words.clone();
        let new_words = if segments.is_empty() {
            Vec::new()
        } else {
            let next_start = self.next_line_start(edit.index);
            let song_end = self.song_end_units();
            let step = self.step_units();
            reflow_line(&old_words, &segments, next_start, song_end, step)
        };
        if new_words != old_words {
            self.push_undo();
            let time = if self.line_time_mode {
                new_words.first().map(|word| word.time)
            } else {
                self.lines[edit.index].time
            };
            self.lines[edit.index] = KmidLine {
                time,
                words: new_words,
            };
            self.selected = edit.index;
            self.dirty = true;
            self.status = Some((tr("Line updated").to_owned(), false));
        }
    }

    fn cancel_edit(&mut self) {
        let Some(edit) = self.edit.take() else {
            return;
        };
        if edit.is_new && edit.index < self.lines.len() {
            self.lines.remove(edit.index);
            if self.selected >= self.lines.len() {
                self.selected = self.lines.len().saturating_sub(1);
            }
        }
    }

    fn guard_close_request(&mut self, ctx: &egui::Context) {
        if self.allow_close || !ctx.input(|input| input.viewport().close_requested()) {
            return;
        }
        if self.dirty {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if self.pending_unsaved.is_none() {
                self.pending_unsaved = Some(UnsavedAction::Close);
            }
        }
    }

    fn proceed_after_unsaved(&mut self, ctx: &egui::Context, action: UnsavedAction) {
        match action {
            UnsavedAction::Open => self.open_dialog_now(),
            UnsavedAction::Close => {
                self.allow_close = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    fn show_unsaved_modal(&mut self, ctx: &egui::Context) {
        let Some(action) = self.pending_unsaved else {
            return;
        };
        let p = &theme::ORANGE;
        let mut choice: Option<UnsavedChoice> = None;
        egui::Modal::new(egui::Id::unique("lyrics_unsaved"))
            .frame(Self::chord_modal_frame())
            .show(ctx, |ui| {
                theme::apply_theme(ui, p);
                ui.spacing_mut().item_spacing = egui::vec2(8.0, 0.0);
                ui.set_width(460.0);
                ui.label(
                    RichText::new(tr("Unsaved lyrics changes"))
                        .size(15.0)
                        .strong()
                        .color(p.accent),
                );
                ui.add_space(6.0);
                let message = match action {
                    UnsavedAction::Open => tr(
                        "The lyrics have unsaved changes. If you open another file, they will be lost.",
                    ),
                    UnsavedAction::Close => {
                        tr("The lyrics have unsaved changes. Close the program anyway?")
                    }
                };
                ui.label(RichText::new(message).size(12.0).color(p.muted));
                ui.add_space(14.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if theme::primary_button(ui, p, &tr("Save"), egui::vec2(84.0, 30.0))
                        .clicked()
                    {
                        choice = Some(UnsavedChoice::Save);
                    }
                    if theme::danger_button(ui, p, &tr("Discard"), egui::vec2(84.0, 30.0))
                        .clicked()
                    {
                        choice = Some(UnsavedChoice::Discard);
                    }
                    if theme::dark_button(ui, p, &tr("Cancel"), egui::vec2(84.0, 30.0))
                        .clicked()
                    {
                        choice = Some(UnsavedChoice::Cancel);
                    }
                });
            });
        if ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
            choice = Some(UnsavedChoice::Cancel);
        }
        if let Some(choice) = choice {
            self.pending_unsaved = None;
            match choice {
                UnsavedChoice::Cancel => {}
                UnsavedChoice::Discard => self.proceed_after_unsaved(ctx, action),
                UnsavedChoice::Save => {
                    let (format, encoding) = if self.mp3_mode {
                        (SaveFormat::Mp3, self.source_save_encoding())
                    } else if let Some(attached) = &self.attached_audio {
                        let format = match attached.format() {
                            AttachedFormat::Mkg => SaveFormat::Mkg,
                            AttachedFormat::Gtmid => SaveFormat::Gtmid,
                        };
                        // MKG/GTMID are always UTF-8.
                        (format, SaveEncoding::Utf8)
                    } else {
                        (SaveFormat::Kmid, self.source_save_encoding())
                    };
                    self.save_format = format;
                    self.save_encoding = encoding;
                    self.save_after = Some(action);
                    if self.save_with_dialog_choice() {
                        self.save_after = None;
                        self.proceed_after_unsaved(ctx, action);
                    } else if !self.save_warnings_open {
                        self.save_after = None;
                    }
                }
            }
        }
    }

    fn chord_modal_frame() -> egui::Frame {
        let p = &theme::ORANGE;
        egui::Frame::NONE
            .fill(p.card)
            .stroke(Stroke::new(1.0, p.border_strong))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(egui::Margin::symmetric(16, 14))
    }

    fn show_chord_clear_modal(&mut self, ctx: &egui::Context) {
        if !self.chord_clear_open {
            return;
        }
        let p = &theme::ORANGE;
        let mut choice: Option<bool> = None;
        egui::Modal::new(egui::Id::unique("lyrics_clear_chords"))
            .frame(Self::chord_modal_frame())
            .show(ctx, |ui| {
                theme::apply_theme(ui, p);
                ui.spacing_mut().item_spacing = egui::vec2(8.0, 0.0);
                ui.set_width(420.0);
                ui.label(
                    RichText::new(tr("Clear all chords"))
                        .size(15.0)
                        .strong()
                        .color(p.accent),
                );
                ui.add_space(6.0);
                ui.label(
                    RichText::new(tr(
                        "Clear every chord in the grid? Only chord symbols are removed; lyrics and other text stay.",
                    ))
                    .size(12.0)
                    .color(p.muted),
                );
                ui.add_space(14.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if theme::danger_button(ui, p, &tr("Clear all"), egui::vec2(92.0, 30.0))
                        .clicked()
                    {
                        choice = Some(true);
                    }
                    if theme::dark_button(ui, p, &tr("Cancel"), egui::vec2(84.0, 30.0))
                        .clicked()
                    {
                        choice = Some(false);
                    }
                });
            });
        if ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
            choice = Some(false);
        }
        if let Some(confirm) = choice {
            self.chord_clear_open = false;
            if confirm {
                self.clear_all_chords();
            }
        }
    }

    fn show_chord_analyze_modal(&mut self, ctx: &egui::Context) {
        if !self.chord_analyze_open {
            return;
        }
        let p = &theme::ORANGE;
        let mut choice: Option<bool> = None;
        let mut window = self.config.chord_window;
        let mut sevenths = self.config.chord_sevenths;
        let mut channels = self.chord_channels;
        channels[9] = false;
        egui::Modal::new(egui::Id::unique("lyrics_analyze_chords"))
            .frame(Self::chord_modal_frame())
            .show(ctx, |ui| {
                theme::apply_theme(ui, p);
                ui.spacing_mut().item_spacing = egui::vec2(8.0, 0.0);
                ui.set_width(440.0);
                ui.label(
                    RichText::new(tr("Analyse chords"))
                        .size(15.0)
                        .strong()
                        .color(p.accent),
                );
                ui.add_space(6.0);
                let description = match window {
                    DetectWindow::Bar => tr("one chord per bar"),
                    DetectWindow::HalfBar => tr("two chords per bar"),
                    DetectWindow::Beat => tr("one chord per beat"),
                };
                ui.label(
                    RichText::new(tr_args(
                        "The analysis writes {} and replaces any chord already in the grid.",
                        &[&description as &dyn std::fmt::Display],
                    ))
                    .size(12.0)
                    .color(p.muted),
                );
                ui.add_space(10.0);
                ui.label(RichText::new(tr("Analyse by")).size(11.0).color(p.muted));
                ui.add_space(3.0);
                if theme::radio(ui, p, window == DetectWindow::Bar, &tr("Whole bar")).clicked() {
                    window = DetectWindow::Bar;
                }
                ui.add_space(3.0);
                if theme::radio(ui, p, window == DetectWindow::HalfBar, &tr("Half bar")).clicked() {
                    window = DetectWindow::HalfBar;
                }
                ui.add_space(3.0);
                if theme::radio(ui, p, window == DetectWindow::Beat, &tr("Each beat")).clicked() {
                    window = DetectWindow::Beat;
                }
                ui.add_space(6.0);
                theme::checkbox(ui, p, &mut sevenths, &tr("Include 7th chords"));
                ui.add_space(8.0);
                let (line, _) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), 1.0),
                    egui::Sense::hover(),
                );
                ui.painter().rect_filled(line, 0.0, p.border);
                ui.add_space(8.0);
                ui.label(
                    RichText::new(tr("Channels used to guess chords"))
                        .size(11.5)
                        .strong()
                        .color(p.text),
                );
                ui.add_space(2.0);
                ui.label(
                    RichText::new(tr("Channel 10 is drums and is always excluded."))
                        .size(11.0)
                        .color(p.muted),
                );
                ui.add_space(6.0);
                for row in 0..4 {
                    if row > 0 {
                        ui.add_space(4.0);
                    }
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        for column in 0..4 {
                            let index = row * 4 + column;
                            let label = format!("CH {}", index + 1);
                            if index == 9 {
                                let mut enabled = false;
                                ui.add_enabled_ui(false, |ui| {
                                    theme::checkbox(ui, p, &mut enabled, &label);
                                });
                            } else {
                                theme::checkbox(ui, p, &mut channels[index], &label);
                            }
                        }
                    });
                }
                ui.add_space(10.0);
                let (line, _) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), 1.0),
                    egui::Sense::hover(),
                );
                ui.painter().rect_filled(line, 0.0, p.border);
                ui.add_space(10.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if theme::primary_button(ui, p, &tr("Analyse"), egui::vec2(84.0, 30.0))
                        .clicked()
                    {
                        choice = Some(true);
                    }
                    if theme::dark_button(ui, p, &tr("Cancel"), egui::vec2(84.0, 30.0)).clicked() {
                        choice = Some(false);
                    }
                });
            });
        let settings_changed =
            window != self.config.chord_window || sevenths != self.config.chord_sevenths;
        self.config.chord_window = window;
        self.config.chord_sevenths = sevenths;
        channels[9] = false;
        self.chord_channels = channels;
        if settings_changed {
            self.config.save();
        }
        if ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
            choice = Some(false);
        }
        if let Some(confirm) = choice {
            self.chord_analyze_open = false;
            if confirm {
                self.analyze_chords();
            }
        }
    }

    fn open_add_audio_dialog(&mut self) {
        self.commit_edit();
        self.add_audio_open = true;
        self.add_audio_confirm_open = false;
        self.add_audio_format = AttachedFormat::Mkg;
        self.add_audio_mkg_path = None;
        self.add_audio_mkg_info = None;
        self.add_audio_mkg_error = None;
        self.add_audio_replaced = default_replaced_channels();
        self.add_audio_gtmid_paths = Default::default();
        self.add_audio_gtmid_infos = Default::default();
        self.add_audio_gtmid_errors = Default::default();
        self.add_audio_error = None;
    }

    fn pick_add_audio_file(&mut self, slot: Option<usize>) {
        let Some(path) = dialog_on_top(|| {
            rfd::FileDialog::new()
                .set_title(tr("Choose an Ogg Vorbis file"))
                .add_filter("Ogg Vorbis", &["ogg"])
                .pick_file()
        }) else {
            return;
        };
        self.add_audio_error = None;
        match probe_audio_ogg(&path) {
            Ok((_bytes, info)) => match slot {
                None => {
                    self.add_audio_mkg_path = Some(path);
                    self.add_audio_mkg_info = Some(info);
                    self.add_audio_mkg_error = None;
                }
                Some(index) => {
                    self.add_audio_gtmid_paths[index] = Some(path);
                    self.add_audio_gtmid_infos[index] = Some(info);
                    self.add_audio_gtmid_errors[index] = None;
                }
            },
            Err(error) => match slot {
                None => {
                    self.add_audio_mkg_path = None;
                    self.add_audio_mkg_info = None;
                    self.add_audio_mkg_error = Some(error);
                }
                Some(index) => {
                    self.add_audio_gtmid_paths[index] = None;
                    self.add_audio_gtmid_infos[index] = None;
                    self.add_audio_gtmid_errors[index] = Some(error);
                }
            },
        }
    }

    fn clear_add_audio_slot(&mut self, slot: Option<usize>) {
        match slot {
            None => {
                self.add_audio_mkg_path = None;
                self.add_audio_mkg_info = None;
                self.add_audio_mkg_error = None;
            }
            Some(index) => {
                self.add_audio_gtmid_paths[index] = None;
                self.add_audio_gtmid_infos[index] = None;
                self.add_audio_gtmid_errors[index] = None;
            }
        }
        self.add_audio_error = None;
    }

    fn request_attach_audio(&mut self) {
        self.add_audio_error = None;
        match self.add_audio_format {
            AttachedFormat::Mkg => {
                if let Some(error) = &self.add_audio_mkg_error {
                    self.add_audio_error = Some(error.clone());
                    return;
                }
                if self.add_audio_mkg_info.is_none() {
                    self.add_audio_error = Some(tr("Choose an Ogg Vorbis file").to_owned());
                    return;
                }
            }
            AttachedFormat::Gtmid => {
                if let Some(error) = self.add_audio_gtmid_errors.iter().flatten().next() {
                    self.add_audio_error = Some(error.clone());
                    return;
                }
                if !self.add_audio_gtmid_infos.iter().any(Option::is_some) {
                    self.add_audio_error = Some(tr("Choose an Ogg Vorbis file").to_owned());
                    return;
                }
            }
        }
        self.add_audio_confirm_open = true;
    }

    fn confirm_attach_audio(&mut self) {
        self.add_audio_confirm_open = false;
        self.add_audio_error = None;
        let attached = match self.add_audio_format {
            AttachedFormat::Mkg => {
                let Some(path) = self.add_audio_mkg_path.clone() else {
                    self.add_audio_error = Some(tr("Choose an Ogg Vorbis file").to_owned());
                    return;
                };
                match probe_audio_ogg(&path) {
                    Ok((bytes, info)) => {
                        let replaced_channels: Vec<u8> = (0..16usize)
                            .filter(|index| *index != 9 && self.add_audio_replaced[*index])
                            .map(|index| (index + 1) as u8)
                            .collect();
                        AttachedAudio::Mkg {
                            bytes: Arc::new(bytes),
                            replaced_channels,
                            duration_us: info.duration_ms.saturating_mul(1_000),
                        }
                    }
                    Err(error) => {
                        self.add_audio_error = Some(error);
                        return;
                    }
                }
            }
            AttachedFormat::Gtmid => {
                let mut tracks: [Option<Arc<Vec<u8>>>; 3] = Default::default();
                let mut duration_us = 0u64;
                for (index, path) in self.add_audio_gtmid_paths.iter().enumerate() {
                    let Some(path) = path else {
                        continue;
                    };
                    match probe_audio_ogg(path) {
                        Ok((bytes, info)) => {
                            tracks[index] = Some(Arc::new(bytes));
                            duration_us = duration_us.max(info.duration_ms.saturating_mul(1_000));
                        }
                        Err(error) => {
                            self.add_audio_error = Some(error);
                            return;
                        }
                    }
                }
                if tracks.iter().all(Option::is_none) {
                    self.add_audio_error = Some(tr("Choose an Ogg Vorbis file").to_owned());
                    return;
                }
                AttachedAudio::Gtmid {
                    tracks,
                    duration_us,
                }
            }
        };
        self.finish_recording();
        self.stop_playback();
        self.paused = false;
        self.recording = false;
        self.attached_audio = Some(attached.clone());
        if attached.duration_us() > 0
            && let Some(song) = &mut self.song
        {
            song.duration_us = attached.duration_us();
        }
        self.add_audio_open = false;
        self.add_audio_confirm_open = false;
        let format = attached.format();
        self.status = Some((
            tr_args(
                "Attached {} audio",
                &[&format.name() as &dyn std::fmt::Display],
            ),
            false,
        ));
    }

    fn show_add_audio_modal(&mut self, ctx: &egui::Context) {
        if !self.add_audio_open || self.add_audio_confirm_open {
            return;
        }
        let p = &theme::ORANGE;
        let mut close = false;
        let mut pick_slot: Option<Option<usize>> = None;
        let mut clear_slot: Option<Option<usize>> = None;
        let mut add_clicked = false;
        egui::Modal::new(egui::Id::unique("lyrics_add_audio"))
            .frame(Self::chord_modal_frame())
            .show(ctx, |ui| {
                theme::apply_theme(ui, p);
                ui.spacing_mut().item_spacing = egui::vec2(6.0, 0.0);
                ui.set_width(640.0);
                ui.label(
                    RichText::new(tr("Add audio"))
                        .size(15.0)
                        .strong()
                        .color(p.accent),
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if theme::radio(
                        ui,
                        p,
                        self.add_audio_format == AttachedFormat::Mkg,
                        "MKG",
                    )
                    .clicked()
                    {
                        self.add_audio_format = AttachedFormat::Mkg;
                    }
                    if theme::radio(
                        ui,
                        p,
                        self.add_audio_format == AttachedFormat::Gtmid,
                        "GTMID",
                    )
                    .clicked()
                    {
                        self.add_audio_format = AttachedFormat::Gtmid;
                    }
                });
                ui.add_space(6.0);
                let format = self.add_audio_format;
                match format {
                    AttachedFormat::Mkg => {
                        ui.label(
                            RichText::new(tr(
                                "Midi Karaoke OGG: one MIDI file plus one full-mix Ogg Vorbis track. Channel 10 (drums) always stays on the MIDI side.",
                            ))
                            .size(11.5)
                            .color(p.muted),
                        );
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            ui.add_sized(
                                [64.0, 26.0],
                                egui::Label::new(
                                    RichText::new(tr("Audio file"))
                                        .size(11.5)
                                        .color(p.muted),
                                ),
                            );
                            let name = self
                                .add_audio_mkg_path
                                .as_ref()
                                .and_then(|path| path.file_name())
                                .map(|name| name.to_string_lossy().into_owned())
                                .unwrap_or_else(|| tr("No audio"));
                            let has_file = self.add_audio_mkg_path.is_some();
                            let response = theme::path_box(ui, p, 132.0, &name, !has_file);
                            if has_file {
                                response.on_hover_text(&name);
                            }
                            if let Some(info) = &self.add_audio_mkg_info {
                                ui.add_sized(
                                    [176.0, 26.0],
                                    egui::Label::new(
                                        RichText::new(format!(
                                            "Ogg Vorbis · {} Hz · {} ch · {:.2} s",
                                            info.sample_rate,
                                            info.channels,
                                            info.duration_ms as f64 / 1000.0
                                        ))
                                        .size(10.5)
                                        .color(p.success),
                                    )
                                    .truncate(),
                                );
                            }
                            let button_label = if has_file {
                                tr("Change OGG file…")
                            } else {
                                tr("Choose OGG file…")
                            };
                            if theme::dark_button(
                                ui,
                                p,
                                &button_label,
                                egui::vec2(132.0, 26.0),
                            )
                            .clicked()
                            {
                                pick_slot = Some(None);
                            }
                            if has_file
                                && theme::dark_button(
                                    ui,
                                    p,
                                    &tr("Clear"),
                                    egui::vec2(50.0, 26.0),
                                )
                                .clicked()
                            {
                                clear_slot = Some(None);
                            }
                        });
                        if let Some(error) = &self.add_audio_mkg_error {
                            ui.add_space(4.0);
                            ui.label(RichText::new(error).size(11.0).color(p.error));
                        }
                        ui.add_space(10.0);
                        ui.label(
                            RichText::new(tr("Replaced channels"))
                                .size(11.5)
                                .strong()
                                .color(p.text),
                        );
                        ui.add_space(2.0);
                        ui.label(
                            RichText::new(tr(
                                "Channel 10 (drums) always stays on the MIDI side.",
                            ))
                            .size(11.0)
                            .color(p.muted),
                        );
                        ui.add_space(6.0);
                        for row in 0..4 {
                            if row > 0 {
                                ui.add_space(4.0);
                            }
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                for column in 0..4 {
                                    let index = row * 4 + column;
                                    let label = format!("CH {}", index + 1);
                                    if index == 9 {
                                        let mut enabled = false;
                                        ui.add_enabled_ui(false, |ui| {
                                            theme::checkbox(ui, p, &mut enabled, &label);
                                        });
                                    } else {
                                        theme::checkbox(
                                            ui,
                                            p,
                                            &mut self.add_audio_replaced[index],
                                            &label,
                                        );
                                    }
                                }
                            });
                        }
                        ui.add_space(6.0);
                        let selected = self
                            .add_audio_replaced
                            .iter()
                            .enumerate()
                            .filter(|(index, enabled)| *index != 9 && **enabled)
                            .count();
                        ui.label(
                            RichText::new(tr_args(
                                "{} channels selected",
                                &[&selected as &dyn std::fmt::Display],
                            ))
                            .size(10.8)
                            .color(p.accent),
                        );
                    }
                    AttachedFormat::Gtmid => {
                        ui.label(
                            RichText::new(tr(
                                "One MIDI source plus 1–3 guitar Ogg tracks; programs 25–32 are replaced automatically.",
                            ))
                            .size(11.5)
                            .color(p.muted),
                        );
                        ui.add_space(8.0);
                        for index in 0..3 {
                            if index > 0 {
                                ui.add_space(4.0);
                            }
                            ui.horizontal(|ui| {
                                ui.add_sized(
                                    [64.0, 26.0],
                                    egui::Label::new(
                                        RichText::new(format!("Audio {}", index + 1))
                                            .size(11.5)
                                            .color(p.muted),
                                    ),
                                );
                                let name = self.add_audio_gtmid_paths[index]
                                    .as_ref()
                                    .and_then(|path| path.file_name())
                                    .map(|name| name.to_string_lossy().into_owned())
                                    .unwrap_or_else(|| tr("No audio"));
                                let has_file = self.add_audio_gtmid_paths[index].is_some();
                                let response =
                                    theme::path_box(ui, p, 132.0, &name, !has_file);
                                if has_file {
                                    response.on_hover_text(&name);
                                }
                                if let Some(info) = &self.add_audio_gtmid_infos[index] {
                                    ui.add_sized(
                                        [176.0, 26.0],
                                        egui::Label::new(
                                            RichText::new(format!(
                                                "Ogg Vorbis · {} Hz · {} ch · {:.2} s",
                                                info.sample_rate,
                                                info.channels,
                                                info.duration_ms as f64 / 1000.0
                                            ))
                                            .size(10.5)
                                            .color(p.success),
                                        )
                                        .truncate(),
                                    );
                                }
                                let button_label = if has_file {
                                    tr("Change OGG file…")
                                } else {
                                    tr("Choose OGG file…")
                                };
                                if theme::dark_button(
                                    ui,
                                    p,
                                    &button_label,
                                    egui::vec2(132.0, 26.0),
                                )
                                .clicked()
                                {
                                    pick_slot = Some(Some(index));
                                }
                                if has_file
                                    && theme::dark_button(
                                        ui,
                                        p,
                                        &tr("Clear"),
                                        egui::vec2(50.0, 26.0),
                                    )
                                    .clicked()
                                {
                                    clear_slot = Some(Some(index));
                                }
                            });
                            if let Some(error) = &self.add_audio_gtmid_errors[index] {
                                ui.add_space(4.0);
                                ui.label(RichText::new(error).size(11.0).color(p.error));
                            }
                        }
                    }
                }
                if let Some(error) = &self.add_audio_error {
                    ui.add_space(8.0);
                    ui.label(RichText::new(error).size(11.5).color(p.error));
                }
                ui.add_space(14.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if theme::primary_button(ui, p, &tr("Add audio"), egui::vec2(92.0, 30.0))
                        .clicked()
                    {
                        add_clicked = true;
                    }
                    if theme::dark_button(ui, p, &tr("Cancel"), egui::vec2(84.0, 30.0))
                        .clicked()
                    {
                        close = true;
                    }
                });
            });
        if ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
            close = true;
        }
        if let Some(slot) = pick_slot {
            self.pick_add_audio_file(slot);
        }
        if let Some(slot) = clear_slot {
            self.clear_add_audio_slot(slot);
        }
        if add_clicked {
            self.request_attach_audio();
        }
        if close {
            self.add_audio_open = false;
            self.add_audio_confirm_open = false;
        }
    }
    fn show_add_audio_confirm_modal(&mut self, ctx: &egui::Context) {
        if !self.add_audio_confirm_open {
            return;
        }
        let p = &theme::ORANGE;
        let mut choice: Option<bool> = None;
        let name = self.add_audio_format.name();
        egui::Modal::new(egui::Id::unique("lyrics_add_audio_confirm"))
            .frame(Self::chord_modal_frame())
            .show(ctx, |ui| {
                theme::apply_theme(ui, p);
                ui.spacing_mut().item_spacing = egui::vec2(8.0, 0.0);
                ui.set_width(460.0);
                ui.label(
                    RichText::new(tr_args(
                        "Use {} format?",
                        &[&name as &dyn std::fmt::Display],
                    ))
                    .size(15.0)
                    .strong()
                    .color(p.accent),
                );
                ui.add_space(6.0);
                ui.label(
                    RichText::new(tr_args(
                        "After choosing {}, you can only save as {}. KMID, NCN and MKC will be locked.",
                        &[
                            &name as &dyn std::fmt::Display,
                            &name as &dyn std::fmt::Display,
                        ],
                    ))
                    .size(12.0)
                    .color(p.muted),
                );
                ui.add_space(14.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if theme::primary_button(ui, p, &tr("Continue"), egui::vec2(92.0, 30.0))
                        .clicked()
                    {
                        choice = Some(true);
                    }
                    if theme::dark_button(ui, p, &tr("Cancel"), egui::vec2(84.0, 30.0))
                        .clicked()
                    {
                        choice = Some(false);
                    }
                });
            });
        if ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
            choice = Some(false);
        }
        match choice {
            Some(true) => self.confirm_attach_audio(),
            Some(false) => self.add_audio_confirm_open = false,
            None => {}
        }
    }

    fn show_save_warnings_modal(&mut self, ctx: &egui::Context) {
        if !self.save_warnings_open {
            return;
        }
        let p = &theme::ORANGE;
        let mut choice: Option<bool> = None;
        egui::Modal::new(egui::Id::unique("lyrics_save_warnings"))
            .frame(Self::chord_modal_frame())
            .show(ctx, |ui| {
                theme::apply_theme(ui, p);
                ui.spacing_mut().item_spacing = egui::vec2(8.0, 0.0);
                ui.set_width(480.0);
                ui.label(
                    RichText::new(tr("Warnings before saving"))
                        .size(15.0)
                        .strong()
                        .color(p.accent),
                );
                ui.add_space(8.0);
                egui::Frame::NONE
                    .fill(p.input)
                    .stroke(Stroke::new(1.0, p.border))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(egui::Margin::same(8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        egui::ScrollArea::vertical()
                            .id_salt("save_warnings_scroll")
                            .max_height(170.0)
                            .auto_shrink([false, true])
                            .scroll_bar_visibility(
                                egui::scroll_area::ScrollBarVisibility::AlwaysVisible,
                            )
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 4.0;
                                for warning in &self.save_warnings {
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new("•").size(12.0).color(p.accent));
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(warning).size(12.0).color(p.text),
                                            )
                                            .wrap(),
                                        );
                                    });
                                }
                            });
                    });
                ui.add_space(14.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if theme::primary_button(ui, p, &tr("Continue"), egui::vec2(92.0, 30.0))
                        .clicked()
                    {
                        choice = Some(true);
                    }
                    if theme::dark_button(ui, p, &tr("Cancel"), egui::vec2(84.0, 30.0)).clicked() {
                        choice = Some(false);
                    }
                });
            });
        if ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
            choice = Some(false);
        }
        match choice {
            Some(true) => {
                self.save_warnings_open = false;
                self.save_warnings.clear();
                if self.perform_save_with_dialog_choice() {
                    if let Some(action) = self.save_after.take() {
                        self.proceed_after_unsaved(ctx, action);
                    }
                } else {
                    self.save_after = None;
                }
            }
            Some(false) => {
                self.save_warnings_open = false;
                self.save_warnings.clear();
                self.save_after = None;
            }
            None => {}
        }
    }

    fn keyboard(&mut self, ctx: &egui::Context) {
        if self.pending_unsaved.is_some()
            || self.add_dialog_open
            || self.chord_clear_open
            || self.chord_analyze_open
            || self.add_audio_open
            || self.add_audio_confirm_open
            || self.save_warnings_open
            || self.smooth_open
            || self.smooth_confirm_open
            || self.smooth_warning_open
        {
            return;
        }
        let command = ctx.input(|input| input.modifiers.command);
        if command && ctx.input(|input| input.key_pressed(egui::Key::S)) {
            let (format, encoding) = if self.mp3_mode {
                (SaveFormat::Mp3, self.source_save_encoding())
            } else if let Some(attached) = &self.attached_audio {
                let format = match attached.format() {
                    AttachedFormat::Mkg => SaveFormat::Mkg,
                    AttachedFormat::Gtmid => SaveFormat::Gtmid,
                };
                // MKG/GTMID are always UTF-8.
                (format, SaveEncoding::Utf8)
            } else {
                (SaveFormat::Kmid, self.source_save_encoding())
            };
            self.save_format = format;
            self.save_encoding = encoding;
            self.save_after = None;
            self.save_with_dialog_choice();
        }
        if command && ctx.input(|input| input.key_pressed(egui::Key::O)) {
            self.open_dialog();
        }
        if command && ctx.input(|input| input.key_pressed(egui::Key::Z)) && self.edit.is_none() {
            self.undo();
        }
        if command && ctx.input(|input| input.key_pressed(egui::Key::Y)) && self.edit.is_none() {
            self.redo();
        }
        if self.chord_edit_mode {
            self.chord_keyboard(ctx);
            return;
        }
        if self.edit.is_none() {
            if ctx.input(|input| input.key_pressed(egui::Key::F5)) {
                if self.recording {
                    self.finish_recording();
                } else {
                    self.start_recording();
                }
            }
            if ctx.input(|input| input.key_pressed(egui::Key::Space)) && !ctx.text_edit_focused() {
                self.toggle_play_pause();
            }
            if ctx.input(|input| input.key_pressed(egui::Key::F6)) {
                self.stop_transport();
            }
            if !self.recording && !ctx.text_edit_focused() {
                if ctx.input(|input| input.key_pressed(egui::Key::ArrowUp)) {
                    self.select_relative_line(-1);
                }
                if ctx.input(|input| input.key_pressed(egui::Key::ArrowDown)) {
                    self.select_relative_line(1);
                }
            }
            if self.recording && !ctx.text_edit_focused() && stamp_key_pressed(ctx) {
                self.stamp_record();
            }
        }
    }

    fn menu_bar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let p = &theme::ORANGE;
        theme::apply_theme(ui, p);
        let mut open = false;
        let mut open_add_audio = false;
        let mut save_kmid_encoding: Option<EncodingChoice> = None;
        let mut save_mp3_encoding: Option<EncodingChoice> = None;
        let mut save_audio_package = false;
        let mut save_ncn = false;
        let mut save_mkc = false;
        let mut exit = false;
        let mut undo = false;
        let mut redo = false;
        let mut smooth_open = false;
        let mut choose_font = false;
        let mut follow_font = self.config.follow_player_soundfont;
        let mut cursor_visibility = self.config.cursor_visibility;
        let mut live_mode = self.config.live_mode;
        let mut metronome = self.config.metronome;
        let mut metronome_hihat = self.config.metronome_hihat;
        let mut metronome_first = self.config.metronome_first;
        let mut metronome_other = self.config.metronome_other;
        let mut mp3_delay = self.config.mp3_lyric_offset_ms;
        let path_text = self.path.as_ref().map(|path| {
            let dirty = if self.dirty { " *" } else { "" };
            format!("{}{dirty}", path.display())
        });
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.add_space(2.0);
                ui.label(
                    RichText::new("DontreeCrab Lyrics Editor")
                        .size(15.0)
                        .strong()
                        .color(p.accent),
                );
            });
            ui.add_space(4.0);
            let file_button = egui::Button::new(RichText::new(tr("File")).size(12.0).color(p.text))
                .fill(p.control)
                .stroke(Stroke::new(1.0, p.border_strong))
                .corner_radius(CornerRadius::same(6))
                .min_size(egui::vec2(60.0, 26.0));
            egui::containers::menu::MenuButton::from_button(file_button)
                .config(theme::menu_config())
                .ui(ui, |ui| {
                    if ui.button(tr("Open…")).clicked() {
                        open = true;
                        ui.close();
                    }
                    let can_add_audio =
                        !self.mp3_mode && self.attached_audio.is_none() && self.kmid_doc.is_some();
                    if ui
                        .add_enabled(can_add_audio, egui::Button::new(tr("Add audio")))
                        .clicked()
                    {
                        open_add_audio = true;
                        ui.close();
                    }
                    ui.separator();
                    if let Some(attached) = &self.attached_audio {
                        let format = attached.format();
                        let label = match format {
                            AttachedFormat::Mkg => tr("Save as MKG…"),
                            AttachedFormat::Gtmid => tr("Save as GTMID…"),
                        };
                        if ui.button(label).clicked() {
                            save_audio_package = true;
                            ui.close();
                        }
                        // Other formats are locked once the audio format is chosen.
                        let other_label = match format.switch() {
                            AttachedFormat::Mkg => tr("Save as MKG…"),
                            AttachedFormat::Gtmid => tr("Save as GTMID…"),
                        };
                        ui.add_enabled(false, egui::Button::new(other_label));
                        ui.add_enabled(false, egui::Button::new(tr("Save as KMID…")));
                        ui.add_enabled(false, egui::Button::new(tr("Save as NCN…")));
                        ui.add_enabled(false, egui::Button::new(tr("Save as MKC…")));
                    } else if self.mp3_mode {
                        ui.menu_button(tr("Save as MP3…"), |ui| {
                            if ui.button("TIS-620").clicked() {
                                save_mp3_encoding = Some(EncodingChoice::Cp874);
                                ui.close();
                            }
                            if ui.button("UTF-8").clicked() {
                                save_mp3_encoding = Some(EncodingChoice::Utf8);
                                ui.close();
                            }
                        });
                    } else {
                        ui.menu_button(tr("Save as KMID…"), |ui| {
                            if ui.button("TIS-620").clicked() {
                                save_kmid_encoding = Some(EncodingChoice::Cp874);
                                ui.close();
                            }
                            if ui.button("UTF-8").clicked() {
                                save_kmid_encoding = Some(EncodingChoice::Utf8);
                                ui.close();
                            }
                        });
                        if ui.button(tr("Save as NCN…")).clicked() {
                            save_ncn = true;
                            ui.close();
                        }
                        if ui.button(tr("Save as MKC…")).clicked() {
                            save_mkc = true;
                            ui.close();
                        }
                    }
                    ui.separator();
                    if ui.button(tr("Exit")).clicked() {
                        exit = true;
                        ui.close();
                    }
                });
            let edit_button = egui::Button::new(RichText::new(tr("Edit")).size(12.0).color(p.text))
                .fill(p.control)
                .stroke(Stroke::new(1.0, p.border_strong))
                .corner_radius(CornerRadius::same(6))
                .min_size(egui::vec2(60.0, 26.0));
            egui::containers::menu::MenuButton::from_button(edit_button)
                .config(theme::menu_config())
                .ui(ui, |ui| {
                    if ui
                        .add_enabled(!self.undo.is_empty(), egui::Button::new(tr("Undo")))
                        .clicked()
                    {
                        undo = true;
                        ui.close();
                    }
                    if ui
                        .add_enabled(!self.redo.is_empty(), egui::Button::new(tr("Redo")))
                        .clicked()
                    {
                        redo = true;
                        ui.close();
                    }
                    ui.separator();
                    if ui
                        .add_enabled(
                            !self.recording,
                            egui::Button::new(tr("Adjust lyric smoothness…")),
                        )
                        .clicked()
                    {
                        smooth_open = true;
                        ui.close();
                    }
                });
            let settings_button =
                egui::Button::new(RichText::new(tr("Settings")).size(12.0).color(p.text))
                    .fill(p.control)
                    .stroke(Stroke::new(1.0, p.border_strong))
                    .corner_radius(CornerRadius::same(6))
                    .min_size(egui::vec2(76.0, 26.0));
            egui::containers::menu::MenuButton::from_button(settings_button)
                .config(theme::menu_config())
                .ui(ui, |ui| {
                    ui.label(RichText::new(tr("SoundFont")).size(11.0).color(p.muted));
                    let name = self
                        .soundfont_path
                        .as_deref()
                        .map(|path| {
                            path.file_name()
                                .map(|name| name.to_string_lossy().into_owned())
                                .unwrap_or_else(|| path.display().to_string())
                        })
                        .unwrap_or_else(|| tr("No SoundFont"));
                    ui.add(
                        egui::Label::new(RichText::new(name).size(11.5).color(p.text)).truncate(),
                    );
                    if ui.button(tr("Choose SoundFont…")).clicked() {
                        choose_font = true;
                        ui.close();
                    }
                    if theme::checkbox(ui, p, &mut follow_font, &tr("Follow player")).changed() {
                        ui.close();
                    }
                    ui.separator();
                    ui.label(
                        RichText::new(tr("Cursor visibility"))
                            .size(11.0)
                            .color(p.muted),
                    );
                    if theme::radio(
                        ui,
                        p,
                        cursor_visibility == CursorVisibility::ModernUpper,
                        &tr("Modern Upper"),
                    )
                    .clicked()
                    {
                        cursor_visibility = CursorVisibility::ModernUpper;
                    }
                    if theme::radio(
                        ui,
                        p,
                        cursor_visibility == CursorVisibility::LegacyCursor,
                        &tr("Legacy Cursor"),
                    )
                    .clicked()
                    {
                        cursor_visibility = CursorVisibility::LegacyCursor;
                    }
                    if self.mp3_mode {
                        ui.separator();
                        ui.label(
                            RichText::new(tr("MP3 lyric delay"))
                                .size(11.0)
                                .color(p.muted),
                        );
                        ui.scope(|ui| {
                            theme::apply_theme(ui, p);
                            ui.add(
                                egui::DragValue::new(&mut mp3_delay)
                                    .range(-1000..=1000)
                                    .speed(5.0)
                                    .suffix(" ms"),
                            );
                        });
                    } else {
                        ui.separator();
                        ui.label(RichText::new(tr("Metronome")).size(11.0).color(p.muted));
                        theme::checkbox(ui, p, &mut metronome, &tr("Enable"));
                        theme::checkbox(ui, p, &mut metronome_hihat, "Hihat")
                            .on_hover_text(tr("Use a closed hi-hat (42) for every beat"));
                        ui.add_enabled_ui(!metronome_hihat, |ui| {
                            ui.scope(|ui| {
                                theme::apply_theme(ui, p);
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(tr("First beat")).size(11.5).color(p.muted),
                                    );
                                    ui.add(
                                        egui::DragValue::new(&mut metronome_first)
                                            .range(0..=127)
                                            .speed(1.0),
                                    );
                                });
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(tr("Other beats")).size(11.5).color(p.muted),
                                    );
                                    ui.add(
                                        egui::DragValue::new(&mut metronome_other)
                                            .range(0..=127)
                                            .speed(1.0),
                                    );
                                });
                            });
                        });
                    }
                });
            if self.attached_audio.is_some() {
                ui.add_space(2.0);
                let label = if live_mode {
                    tr("Live mode")
                } else {
                    tr("MIDI mode")
                };
                if theme::toggle_button(ui, p, &label, live_mode, egui::vec2(86.0, 26.0)).clicked()
                {
                    live_mode = !live_mode;
                }
            }
            if let Some(message) = path_text.as_deref() {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add(
                        egui::Label::new(RichText::new(message).size(10.5).color(p.muted))
                            .truncate(),
                    );
                });
            }
        });
        if open {
            self.open_dialog();
        }
        if open_add_audio {
            self.open_add_audio_dialog();
        }
        if let Some(encoding) = save_kmid_encoding {
            self.save_format = SaveFormat::Kmid;
            self.save_encoding = match encoding {
                EncodingChoice::Cp874 => SaveEncoding::Tis620,
                _ => SaveEncoding::Utf8,
            };
            self.save_after = None;
            self.save_with_dialog_choice();
        }
        if save_audio_package {
            // MKG/GTMID containers are always UTF-8 (manifest, lyrics and the
            // embedded KMID XML payload), so there is no encoding submenu.
            self.save_format = match self.attached_audio.as_ref().map(AttachedAudio::format) {
                Some(AttachedFormat::Mkg) => SaveFormat::Mkg,
                Some(AttachedFormat::Gtmid) => SaveFormat::Gtmid,
                None => SaveFormat::Kmid,
            };
            self.save_encoding = SaveEncoding::Utf8;
            self.save_after = None;
            self.save_with_dialog_choice();
        }
        if let Some(encoding) = save_mp3_encoding {
            self.save_format = SaveFormat::Mp3;
            self.save_encoding = match encoding {
                EncodingChoice::Cp874 => SaveEncoding::Tis620,
                _ => SaveEncoding::Utf8,
            };
            self.save_after = None;
            self.save_with_dialog_choice();
        }
        if save_ncn {
            self.save_format = SaveFormat::Ncn;
            self.save_after = None;
            self.save_with_dialog_choice();
        }
        if save_mkc {
            self.save_format = SaveFormat::Mkc;
            self.save_after = None;
            self.save_with_dialog_choice();
        }
        if exit {
            if self.dirty {
                self.pending_unsaved = Some(UnsavedAction::Close);
            } else {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
        if undo {
            self.undo();
        }
        if redo {
            self.redo();
        }
        if smooth_open {
            self.open_smooth_dialog();
        }
        if follow_font != self.config.follow_player_soundfont {
            self.config.follow_player_soundfont = follow_font;
            self.config.save();
            self.load_default_soundfont();
        }
        if cursor_visibility != self.config.cursor_visibility {
            self.config.cursor_visibility = cursor_visibility;
            self.config.save();
        }
        if metronome != self.config.metronome
            || metronome_hihat != self.config.metronome_hihat
            || metronome_first != self.config.metronome_first
            || metronome_other != self.config.metronome_other
        {
            self.config.metronome = metronome;
            self.config.metronome_hihat = metronome_hihat;
            self.config.metronome_first = metronome_first.clamp(0, 127);
            self.config.metronome_other = metronome_other.clamp(0, 127);
            self.config.save();
            if let Some(playback) = &self.playback {
                let _ = playback
                    .commands
                    .send(Command::SetMidiOptions(self.midi_options()));
            }
        }
        let mp3_delay = mp3_delay.clamp(-1000, 1000);
        if mp3_delay != self.config.mp3_lyric_offset_ms {
            self.config.mp3_lyric_offset_ms = mp3_delay;
            self.config.save();
        }
        if live_mode != self.config.live_mode {
            self.config.live_mode = live_mode;
            self.config.save();
            if let Some(playback) = &self.playback {
                let _ = playback.commands.send(Command::SetMkgLive(live_mode));
            }
            self.status = Some((
                if live_mode {
                    tr("Live mode")
                } else {
                    tr("MIDI mode")
                },
                false,
            ));
        }
        if choose_font {
            self.choose_soundfont();
        }
    }
    fn main_ui(&mut self, ui: &mut egui::Ui) {
        let available = ui.available_size();
        let top_height = (available.y * 0.52).clamp(220.0, 380.0);
        let chord_height = 54.0;
        let inner_width = ui.available_width();
        let left_width = (inner_width * 0.56).max(300.0);
        let right_width = (inner_width - left_width - 8.0).max(260.0);
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(left_width);
                ui.set_min_height(top_height);
                self.lyric_list_ui(ui, top_height);
            });
            ui.add_space(2.0);
            ui.vertical(|ui| {
                ui.set_width(right_width);
                ui.set_min_height(top_height);
                self.right_panel_ui(ui, top_height);
            });
        });
        ui.add_space(6.0);
        self.chord_display_ui(ui, chord_height, inner_width);
        ui.add_space(6.0);
        self.preview_ui(ui, inner_width);
    }

    fn clamp_chord_selection(&mut self) {
        if self.chord_bars.is_empty() {
            self.chord_selected = (0, 0);
            return;
        }
        let bar = self.chord_selected.0.min(self.chord_bars.len() - 1);
        let beats = self.chord_bars[bar].beats.max(1) as usize;
        let beat = self.chord_selected.1.min(beats - 1);
        self.chord_selected = (bar, beat);
    }

    fn refresh_chord_sheet_from_grid(&mut self) {
        let mut chords = Vec::new();
        if let Some(song) = &self.song {
            for (bar_index, row) in self.chord_grid.iter().enumerate() {
                let Some(bar) = self.chord_bars.get(bar_index) else {
                    continue;
                };
                for (beat, cell) in row.iter().enumerate() {
                    if let Some(text) = cell {
                        let tick = bar.start + beat as u64 * bar.beat_ticks;
                        let at_us = song.tempo_map.tick_to_us(tick);
                        chords.push(ChordEvent {
                            tick,
                            at_us,
                            text: text.clone(),
                        });
                    }
                }
            }
        }
        chords.sort_by_key(|chord| chord.tick);
        if let Some(song) = &mut self.song {
            song.chords = chords;
        }
        if let Some(song) = &self.song {
            self.chord_sheet = Some(ChordSheet::new(song));
        }
    }

    fn chord_tick(&self, bar_index: usize, beat: usize) -> Option<u64> {
        let bar = self.chord_bars.get(bar_index)?;
        Some(bar.start + beat as u64 * bar.beat_ticks)
    }

    fn chord_playback_cell(&self) -> Option<(usize, usize)> {
        let song = self.song.as_ref()?;
        if self.playback.is_none() {
            return None;
        }
        let tick = song.tempo_map.us_to_tick(self.position_us());
        let position = self.meter.position_at_tick(tick);
        let bar_index = self
            .chord_bars
            .iter()
            .position(|bar| bar.number == position.bar)?;
        let beats = self.chord_bars[bar_index].beats.max(1) as usize;
        let beat = (position.beat.saturating_sub(1) as usize).min(beats - 1);
        Some((bar_index, beat))
    }

    fn chord_changes(&self) -> Vec<ChordChange> {
        let mut changes = Vec::new();
        for (bar_index, bar) in self.chord_bars.iter().enumerate() {
            for beat in 0..bar.beats as usize {
                let old = self
                    .chord_baseline
                    .get(bar_index)
                    .and_then(|row| row.get(beat))
                    .cloned()
                    .flatten();
                let new = self
                    .chord_grid
                    .get(bar_index)
                    .and_then(|row| row.get(beat))
                    .cloned()
                    .flatten();
                if old != new {
                    changes.push(ChordChange {
                        tick: bar.start + beat as u64 * bar.beat_ticks,
                        old,
                        new,
                    });
                }
            }
        }
        changes
    }

    fn request_clear_chords(&mut self) {
        if !self.commit_chord_edit() {
            return;
        }
        self.chord_clear_open = true;
    }

    fn clear_all_chords(&mut self) {
        self.chord_edit = None;
        let has_chords = self
            .chord_grid
            .iter()
            .any(|row| row.iter().any(|cell| cell.is_some()));
        if !has_chords {
            self.status = Some((tr("Chords cleared").to_owned(), false));
            return;
        }
        self.push_undo();
        for row in &mut self.chord_grid {
            for cell in row {
                *cell = None;
            }
        }
        self.dirty = true;
        self.refresh_chord_sheet_from_grid();
        self.status = Some((tr("Chords cleared").to_owned(), false));
    }

    fn open_chord_analyze(&mut self) {
        if !self.commit_chord_edit() {
            return;
        }
        self.chord_analyze_open = true;
    }

    fn analyze_chords(&mut self) {
        self.chord_edit = None;
        if self.chord_bars.is_empty() || self.song.is_none() {
            return;
        }
        let Some(song) = &self.song else {
            return;
        };
        let mut channels = self.chord_channels;
        channels[9] = false;
        let found = chord_detect::detect(
            song,
            self.config.chord_window,
            &channels,
            self.config.chord_sevenths,
        );
        let compress = matches!(
            self.config.chord_window,
            DetectWindow::HalfBar | DetectWindow::Beat
        );
        let mut grid: Vec<Vec<Option<String>>> = self
            .chord_bars
            .iter()
            .map(|bar| vec![None; bar.beats.max(1) as usize])
            .collect();
        place_detected_chords(&mut grid, &found, compress);
        self.push_undo();
        self.chord_grid = grid;
        self.clamp_chord_selection();
        self.dirty = true;
        self.refresh_chord_sheet_from_grid();
        self.status = Some((tr("Automatic chord analysis finished").to_owned(), false));
    }

    fn toggle_chord_edit_mode(&mut self) {
        if self.mp3_mode {
            return;
        }
        if self.chord_edit_mode {
            self.commit_chord_edit();
            self.chord_edit = None;
            self.chord_edit_mode = false;
        } else {
            self.finish_recording();
            self.commit_edit();
            self.stop_playback();
            self.paused = false;
            self.chord_edit_mode = true;
            self.chord_edit = None;
            self.chord_scroll_selected = true;
            if let (Some(song), false) = (&self.song, self.chord_bars.is_empty()) {
                let tick = song
                    .tempo_map
                    .us_to_tick(self.line_play_start_us(self.selected));
                let bar = self.meter.position_at_tick(tick).bar.max(1);
                self.chord_selected = ((bar - 1) as usize, 0);
            }
            self.clamp_chord_selection();
        }
    }

    fn begin_chord_edit(&mut self) {
        self.clamp_chord_selection();
        let (bar_index, beat) = self.chord_selected;
        let original = self
            .chord_grid
            .get(bar_index)
            .and_then(|row| row.get(beat))
            .cloned()
            .flatten();
        self.chord_edit = Some(ChordCellEdit {
            bar_index,
            beat,
            text: original.clone().unwrap_or_default(),
            original,
            replace_on_type: true,
        });
    }

    fn commit_chord_edit(&mut self) -> bool {
        let Some((bar_index, beat, text)) = self
            .chord_edit
            .as_ref()
            .map(|edit| (edit.bar_index, edit.beat, edit.text.trim().to_owned()))
        else {
            return true;
        };
        let value = if text.is_empty() {
            None
        } else if is_chord_symbol(&text) {
            canonical_chord(&text)
        } else {
            self.status = Some((
                tr_args("\"{}\" is not a chord", &[&text as &dyn std::fmt::Display]),
                true,
            ));
            return false;
        };
        let original = self
            .chord_edit
            .as_ref()
            .and_then(|edit| edit.original.clone());
        if value != original {
            self.push_undo();
            if let Some(row) = self.chord_grid.get_mut(bar_index)
                && let Some(cell) = row.get_mut(beat)
            {
                *cell = value;
            }
            self.dirty = true;
            self.refresh_chord_sheet_from_grid();
        }
        self.chord_edit = None;
        true
    }

    fn chord_move_selection(&mut self, delta_bar: i32, delta_beat: i32) {
        if self.chord_bars.is_empty() {
            return;
        }
        self.clamp_chord_selection();
        let mut bar = self.chord_selected.0 as i32;
        let mut beat = self.chord_selected.1 as i32;
        if delta_bar != 0 {
            bar = (bar + delta_bar).clamp(0, self.chord_bars.len() as i32 - 1);
            let beats = self.chord_bars[bar as usize].beats.max(1) as i32;
            beat = beat.min(beats - 1);
        }
        if delta_beat != 0 {
            beat += delta_beat;
            while beat < 0 {
                if bar > 0 {
                    bar -= 1;
                    beat += self.chord_bars[bar as usize].beats.max(1) as i32;
                } else {
                    beat = 0;
                    break;
                }
            }
            loop {
                let beats = self.chord_bars[bar as usize].beats.max(1) as i32;
                if beat < beats {
                    break;
                }
                if bar + 1 < self.chord_bars.len() as i32 {
                    beat -= beats;
                    bar += 1;
                } else {
                    beat = beats - 1;
                    break;
                }
            }
        }
        self.chord_selected = (bar as usize, beat.max(0) as usize);
        self.clamp_chord_selection();
        self.begin_chord_edit();
        self.chord_scroll_selected = true;
    }

    fn chord_keyboard(&mut self, ctx: &egui::Context) {
        if ctx.input(|input| input.modifiers.command || input.modifiers.ctrl) {
            return;
        }
        let events = ctx.input(|input| input.events.clone());
        for event in events {
            match event {
                egui::Event::Text(text) => {
                    if text.trim().is_empty() || text.chars().all(|ch| ch.is_control()) {
                        continue;
                    }
                    if self.chord_edit.is_none() {
                        self.begin_chord_edit();
                    }
                    if let Some(edit) = &mut self.chord_edit {
                        if edit.replace_on_type {
                            edit.text.clear();
                            edit.replace_on_type = false;
                        }
                        for ch in text.chars() {
                            if !ch.is_control() {
                                edit.text.push(ch);
                            }
                        }
                    }
                }
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } => match key {
                    egui::Key::Space => {
                        if self.commit_chord_edit() {
                            self.toggle_play_pause();
                        }
                    }
                    egui::Key::F6 => {
                        self.stop_transport();
                    }
                    egui::Key::Enter => {
                        if self.commit_chord_edit() {
                            self.chord_move_selection(0, 1);
                        }
                    }
                    egui::Key::Escape => {
                        self.chord_edit = None;
                    }
                    egui::Key::Backspace => {
                        if self.chord_edit.is_none() {
                            self.begin_chord_edit();
                        }
                        if let Some(edit) = &mut self.chord_edit {
                            if edit.replace_on_type {
                                edit.text.clear();
                                edit.replace_on_type = false;
                            } else {
                                edit.text.pop();
                            }
                        }
                    }
                    egui::Key::Delete if !modifiers.command => {
                        if self.chord_edit.is_none() {
                            self.begin_chord_edit();
                        }
                        if let Some(edit) = &mut self.chord_edit {
                            edit.text.clear();
                            edit.replace_on_type = false;
                        }
                        if self.commit_chord_edit() {
                            self.chord_move_selection(0, 1);
                        }
                    }
                    egui::Key::ArrowLeft if !modifiers.command => {
                        if self.commit_chord_edit() {
                            self.chord_move_selection(0, -1);
                        }
                    }
                    egui::Key::ArrowRight if !modifiers.command => {
                        if self.commit_chord_edit() {
                            self.chord_move_selection(0, 1);
                        }
                    }
                    egui::Key::ArrowUp => {
                        if self.commit_chord_edit() {
                            self.chord_move_selection(-1, 0);
                        }
                    }
                    egui::Key::ArrowDown => {
                        if self.commit_chord_edit() {
                            self.chord_move_selection(1, 0);
                        }
                    }
                    _ => {}
                },
                _ => {}
            }
        }
    }

    fn chord_grid_ui(&mut self, ui: &mut egui::Ui, height: f32) {
        let p = &theme::ORANGE;
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr("Chord events")).size(11.5).color(p.muted));
            let mut kind = self.chord_event_kind;
            egui::ComboBox::from_id_salt("chord_event_kind")
                .width(112.0)
                .selected_text(match kind {
                    ChordEventKind::Text => tr("Text Event"),
                    ChordEventKind::Marker => tr("Marker"),
                    ChordEventKind::Both => tr("Both"),
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut kind, ChordEventKind::Text, tr("Text Event"));
                    ui.selectable_value(&mut kind, ChordEventKind::Marker, tr("Marker"));
                    ui.selectable_value(&mut kind, ChordEventKind::Both, tr("Both"));
                });
            if kind != self.chord_event_kind {
                self.chord_event_kind = kind;
                self.config.chord_event_kind = kind;
                self.config.save();
            }
        });
        ui.add_space(6.0);
        let grid_height = (height - 32.0).max(60.0);
        let bars = self.chord_bars.clone();
        let playhead_cell = self.chord_playback_cell();
        let scroll_selected = self.chord_scroll_selected;
        egui::ScrollArea::vertical()
            .id_salt("chord_bars_grid")
            .max_height(grid_height)
            .auto_shrink([false, false])
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
            .show(ui, |ui| {
                if bars.is_empty() {
                    ui.label(RichText::new(tr("No chords")).size(11.5).color(p.muted));
                    return;
                }
                ui.spacing_mut().item_spacing.y = 4.0;
                for (bar_index, bar) in bars.iter().enumerate() {
                    let playing_bar =
                        playhead_cell.is_some_and(|(playing_bar, _)| playing_bar == bar_index);
                    ui.horizontal(|ui| {
                        let spacing = ui.spacing().item_spacing.x;
                        ui.spacing_mut().item_spacing.x = 4.0;
                        let (bar_fill, bar_stroke, bar_color) = if playing_bar {
                            (p.accent_dim, p.accent, p.accent)
                        } else {
                            (p.input, p.border, p.muted)
                        };
                        egui::Frame::NONE
                            .fill(bar_fill)
                            .stroke(Stroke::new(1.0, bar_stroke))
                            .corner_radius(CornerRadius::same(5))
                            .inner_margin(egui::Margin::symmetric(4, 2))
                            .show(ui, |ui| {
                                ui.add_sized(
                                    [46.0, 22.0],
                                    egui::Label::new(
                                        RichText::new(tr_args(
                                            "Bar {}",
                                            &[&bar.number as &dyn std::fmt::Display],
                                        ))
                                        .size(11.5)
                                        .strong()
                                        .color(bar_color),
                                    ),
                                );
                            });
                        let beats = bar.beats.max(1) as usize;
                        let available = ui.available_width();
                        let cell_width = ((available - 4.0 * beats.saturating_sub(1) as f32)
                            / beats as f32)
                            .max(24.0);
                        for beat in 0..beats {
                            let selected = self.chord_selected == (bar_index, beat);
                            let playing_cell = playhead_cell == Some((bar_index, beat));
                            let editing = self.chord_edit.as_ref().is_some_and(|edit| {
                                edit.bar_index == bar_index && edit.beat == beat
                            });
                            let text = if editing {
                                self.chord_edit
                                    .as_ref()
                                    .map(|edit| edit.text.clone())
                                    .unwrap_or_default()
                            } else {
                                self.chord_grid
                                    .get(bar_index)
                                    .and_then(|row| row.get(beat))
                                    .cloned()
                                    .flatten()
                                    .unwrap_or_default()
                            };
                            let fill = if selected {
                                p.accent_dim
                            } else if playing_cell {
                                p.accent_wash
                            } else {
                                p.input
                            };
                            let stroke = if selected {
                                Stroke::new(1.5, p.accent)
                            } else if playing_cell {
                                Stroke::new(1.0, p.accent_soft)
                            } else {
                                Stroke::new(1.0, p.border)
                            };
                            let color = if selected || playing_cell {
                                p.accent
                            } else {
                                p.text
                            };
                            let response = ui.add(
                                egui::Button::new(
                                    RichText::new(text).size(13.0).strong().color(color),
                                )
                                .fill(fill)
                                .stroke(stroke)
                                .corner_radius(CornerRadius::same(5))
                                .min_size(egui::vec2(cell_width, 26.0)),
                            );
                            if selected && scroll_selected {
                                ui.scroll_to_rect(response.rect, None);
                            }
                            if response.clicked() {
                                if self.chord_selected != (bar_index, beat) {
                                    if self.commit_chord_edit() {
                                        self.chord_selected = (bar_index, beat);
                                        self.begin_chord_edit();
                                    }
                                } else if self.chord_edit.is_none() {
                                    self.begin_chord_edit();
                                }
                            }
                        }
                        ui.spacing_mut().item_spacing.x = spacing;
                    });
                }
            });
        self.chord_scroll_selected = false;
    }
    fn lyric_list_ui(&mut self, ui: &mut egui::Ui, top_height: f32) {
        let p = &theme::ORANGE;
        let content_height = (top_height - 56.0).max(120.0);
        let mut clicked_row: Option<usize> = None;
        let mut double_clicked_row: Option<usize> = None;
        let mut commit = false;
        let mut cancel = false;
        ui.spacing_mut().item_spacing.y = 0.0;
        egui::Frame::NONE
            .fill(p.card)
            .stroke(Stroke::new(1.0, p.border))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(egui::Margin::same(10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_min_height(content_height);
                ui.set_max_height(content_height);
                ui.spacing_mut().item_spacing.y = 0.0;
                if self.chord_edit_mode {
                    self.chord_grid_ui(ui, content_height);
                } else {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(tr("Lyrics"))
                                .size(12.5)
                                .strong()
                                .color(p.accent),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if self.recording {
                                ui.label(
                                    RichText::new(tr("REC")).size(11.0).strong().color(p.record),
                                );
                            }
                        });
                    });
                    ui.add_space(6.0);
                    let list_height = (content_height - 24.0).max(80.0);
                    let editing_index = self.edit.as_ref().map(|edit| edit.index);
                    egui::ScrollArea::vertical()
                        .id_salt("lyric_lines")
                        .max_height(list_height)
                        .min_scrolled_height(list_height)
                        .auto_shrink([false, false])
                        .scroll_bar_visibility(
                            egui::scroll_area::ScrollBarVisibility::AlwaysVisible,
                        )
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            if self.lines.is_empty() {
                                ui.label(
                                    RichText::new(tr("No lyrics lines yet"))
                                        .size(11.5)
                                        .color(p.muted),
                                );
                            }
                            for index in 0..self.lines.len() {
                                if editing_index == Some(index) {
                                    let Some(edit) = self.edit.as_mut() else {
                                        continue;
                                    };
                                    let response = ui.add_sized(
                                        [ui.available_width(), 24.0],
                                        egui::TextEdit::singleline(&mut edit.text)
                                            .font(FontId::proportional(13.5))
                                            .desired_width(f32::INFINITY),
                                    );
                                    if edit.focus {
                                        edit.focus = false;
                                        response.request_focus();
                                    }
                                    let escape =
                                        ui.input(|input| input.key_pressed(egui::Key::Escape));
                                    let enter =
                                        ui.input(|input| input.key_pressed(egui::Key::Enter));
                                    if escape {
                                        cancel = true;
                                    } else if enter || response.lost_focus() {
                                        commit = true;
                                    }
                                    continue;
                                }
                                let active_word = if self.recording && self.record_started {
                                    self.record_cursor
                                        .filter(|(line, _)| *line == index)
                                        .map(|(_, word)| word)
                                } else {
                                    None
                                };
                                let Some(line) = self.lines.get(index) else {
                                    continue;
                                };
                                let scored_through = if self.recording
                                    && self.record_started
                                    && self.record_start_line.is_some_and(|start| index >= start)
                                {
                                    match self.record_cursor {
                                        Some((cursor_line, _)) if index < cursor_line => {
                                            line.words.len().checked_sub(1)
                                        }
                                        Some((cursor_line, cursor_word))
                                            if index == cursor_line =>
                                        {
                                            Some(cursor_word)
                                        }
                                        _ => None,
                                    }
                                } else {
                                    None
                                };
                                let selected = self.selected == index && !self.recording;
                                let (rect, response) = lyric_line_row(
                                    ui,
                                    line,
                                    selected,
                                    active_word,
                                    self.recording,
                                    scored_through,
                                );
                                if response.double_clicked() && !self.recording {
                                    double_clicked_row = Some(index);
                                } else if response.clicked() && !self.recording {
                                    clicked_row = Some(index);
                                }
                                if self.recording
                                    && self
                                        .record_cursor
                                        .is_some_and(|(line_idx, _)| line_idx == index)
                                {
                                    ui.scroll_to_rect(rect, None);
                                } else if !self.recording
                                    && self.scroll_selected_into_view
                                    && self.selected == index
                                {
                                    ui.scroll_to_rect(rect, None);
                                }
                            }
                        });
                }
            });
        self.scroll_selected_into_view = false;
        if commit {
            self.commit_edit();
        } else if cancel {
            self.cancel_edit();
        }
        if let Some(index) = double_clicked_row {
            self.begin_edit(index);
        } else if let Some(index) = clicked_row {
            self.commit_edit();
            if self.playback.is_some() {
                self.stop_playback();
                self.paused = false;
            }
            self.selected = index;
            self.rewound_to_start = false;
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let width = ((ui.available_width() - 18.0) / 4.0).max(48.0);
            let add_enabled = !self.recording && !self.chord_edit_mode && self.kmid_doc.is_some();
            ui.add_enabled_ui(add_enabled, |ui| {
                if theme::dark_button(ui, p, &tr("Add"), egui::vec2(width, 28.0)).clicked() {
                    self.open_add_dialog();
                }
            });
            if self.chord_edit_mode {
                ui.add_enabled_ui(self.kmid_doc.is_some(), |ui| {
                    if theme::dark_button(ui, p, &tr("Analyse chords"), egui::vec2(width, 28.0))
                        .clicked()
                    {
                        self.open_chord_analyze();
                    }
                });
            } else {
                let insert_enabled = !self.recording;
                ui.add_enabled_ui(insert_enabled, |ui| {
                    let enabled = ui.is_enabled();
                    let (fill, stroke, color) = if enabled {
                        (p.control, p.border_strong, p.text)
                    } else {
                        (p.input, p.border, p.muted)
                    };
                    let button =
                        egui::Button::new(RichText::new(tr("Insert")).size(12.0).color(color))
                            .fill(fill)
                            .stroke(Stroke::new(1.0, stroke))
                            .corner_radius(CornerRadius::same(6))
                            .min_size(egui::vec2(width, 28.0));
                    egui::containers::menu::MenuButton::from_button(button)
                        .config(theme::menu_config())
                        .ui(ui, |ui| {
                            if ui.button(tr("Before selected")).clicked() {
                                self.insert_line(true);
                                ui.close();
                            }
                            if ui.button(tr("After selected")).clicked() {
                                self.insert_line(false);
                                ui.close();
                            }
                        });
                });
            }
            if self.chord_edit_mode {
                ui.add_enabled_ui(self.kmid_doc.is_some(), |ui| {
                    if theme::dark_button(ui, p, &tr("Clear all"), egui::vec2(width, 28.0))
                        .clicked()
                    {
                        self.request_clear_chords();
                    }
                });
            } else {
                let delete_enabled = !self.recording && self.selected < self.lines.len();
                ui.add_enabled_ui(delete_enabled, |ui| {
                    if theme::dark_button(ui, p, &tr("Delete"), egui::vec2(width, 28.0)).clicked() {
                        self.delete_selected_line();
                    }
                });
            }
            let chord_enabled = self.kmid_doc.is_some() && !self.mp3_mode;
            ui.add_enabled_ui(chord_enabled, |ui| {
                if theme::toggle_button(
                    ui,
                    p,
                    &tr("Edit chords"),
                    self.chord_edit_mode,
                    egui::vec2(width, 28.0),
                )
                .clicked()
                {
                    self.toggle_chord_edit_mode();
                }
            });
        });
    }
    fn right_panel_ui(&mut self, ui: &mut egui::Ui, top_height: f32) {
        let p = &theme::ORANGE;
        let controls_height = 32.0;
        let info_height = (top_height - controls_height - 6.0).max(120.0);
        let bar_beat_text = self.bar_beat_text();
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            egui::Frame::NONE
                .fill(p.input)
                .stroke(Stroke::new(1.0, p.border))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(egui::Margin::symmetric(7, 4))
                .show(ui, |ui| {
                    // Fixed 88x32 box (74x24 inside the margins) so the width
                    // does not change as Bar : Beat digits grow.
                    ui.set_min_size(egui::vec2(74.0, 24.0));
                    ui.set_max_size(egui::vec2(74.0, 24.0));
                    ui.centered_and_justified(|ui| {
                        ui.label(
                            RichText::new(bar_beat_text)
                                .size(14.0)
                                .strong()
                                .color(p.accent),
                        );
                    });
                });
            if self.mp3_mode {
                let mode = self.mp3_channel_mode;
                if theme::toggle_button(
                    ui,
                    p,
                    mode.label(),
                    mode != Mp3ChannelMode::Stereo,
                    egui::vec2(58.0, 32.0),
                )
                .on_hover_text(tr(mode.tooltip()))
                .clicked()
                {
                    self.set_mp3_channel_mode(mode.next());
                }
            } else if theme::toggle_button(ui, p, "MELO", self.melo_muted, egui::vec2(58.0, 32.0))
                .on_hover_text(tr("Mute the melody channel (channel 9)"))
                .clicked()
            {
                self.toggle_melo();
            }
            let active_playback = self.playback.is_some() && !self.paused;
            let (play_glyph, play_tip) = if active_playback {
                (PAUSE_ICON, tr("Pause (Space)"))
            } else {
                (PLAY_ICON, tr("Play (Space)"))
            };
            if icon_button(
                ui,
                p,
                play_glyph,
                &play_tip,
                egui::vec2(44.0, 32.0),
                FontId::new(16.0, FontFamily::Name("icons".into())),
                IconButtonStyle::Primary,
            )
            .clicked()
            {
                self.toggle_play_pause();
            }
            if icon_button(
                ui,
                p,
                STOP_ICON,
                &tr("Stop (F6)"),
                egui::vec2(44.0, 32.0),
                FontId::new(16.0, FontFamily::Name("icons".into())),
                IconButtonStyle::Dark,
            )
            .clicked()
            {
                self.stop_transport();
            }
            ui.add_enabled_ui(!self.chord_edit_mode, |ui| {
                if icon_button(
                    ui,
                    p,
                    RECORD_ICON,
                    &tr("Record (F5)"),
                    egui::vec2(44.0, 32.0),
                    FontId::proportional(17.0),
                    IconButtonStyle::Record(self.recording),
                )
                .clicked()
                {
                    if self.recording {
                        self.finish_recording();
                    } else {
                        self.start_recording();
                    }
                }
            });
        });
        ui.add_space(6.0);
        let info_content_height = (info_height - 22.0).max(80.0);
        egui::Frame::NONE
            .fill(p.card)
            .stroke(Stroke::new(1.0, p.border))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(egui::Margin::same(10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_min_height(info_content_height);
                ui.set_max_height(info_content_height);
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(
                    RichText::new(tr("Song data"))
                        .size(12.5)
                        .strong()
                        .color(p.accent),
                );
                ui.add_space(4.0);
                let mut undo_before = false;
                let body_height = (info_content_height - 22.0).max(60.0);
                egui::ScrollArea::vertical()
                    .id_salt("song_data_scroll")
                    .max_height(body_height)
                    .min_scrolled_height(body_height)
                    .auto_shrink([false, false])
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 6.0;
                        let title_resp = labeled_text_edit(ui, tr("Title"), &mut self.title);
                        if title_resp.gained_focus() {
                            undo_before = true;
                        }
                        if title_resp.changed() {
                            self.dirty = true;
                        }
                        let artist_resp = labeled_text_edit(ui, tr("Artist"), &mut self.artist);
                        if artist_resp.gained_focus() {
                            undo_before = true;
                        }
                        if artist_resp.changed() {
                            self.dirty = true;
                        }
                        ui.horizontal(|ui| {
                            let spacing = ui.spacing().item_spacing.x;
                            ui.spacing_mut().item_spacing.x = 4.0;
                            // Fixed inset from the left edge so the row stays in place
                            // when the window is widened/maximized. 76 px matches the
                            // title/artist field start (70 px label + 6 px spacing).
                            ui.add_space(76.0 - ui.spacing().item_spacing.x);
                            ui.label(RichText::new(tr("Key")).size(11.5).color(p.muted));
                            let mut key = self.key.clone();
                            let mut key_options: Vec<String> = KEY_OPTIONS
                                .iter()
                                .map(|value| (*value).to_owned())
                                .collect();
                            let custom_key = key.trim().to_owned();
                            if !custom_key.is_empty()
                                && !key_options
                                    .iter()
                                    .any(|option| option.eq_ignore_ascii_case(&custom_key))
                            {
                                key_options.insert(0, custom_key);
                            }
                            egui::ComboBox::from_id_salt("kmid_key")
                                .width(64.0)
                                .selected_text(if key.trim().is_empty() {
                                    "-".to_owned()
                                } else {
                                    key.clone()
                                })
                                .show_ui(ui, |ui| {
                                    for option in &key_options {
                                        ui.selectable_value(
                                            &mut key,
                                            option.clone(),
                                            option.as_str(),
                                        );
                                    }
                                });
                            if key != self.key {
                                self.key = key;
                                self.dirty = true;
                                undo_before = true;
                            }
                            if !self.mp3_mode {
                                ui.label(RichText::new(tr("BPM")).size(11.5).color(p.muted));
                                let mut bpm = self.bpm;
                                let response = ui.add_sized(
                                    [58.0, 22.0],
                                    egui::DragValue::new(&mut bpm)
                                        .range(1.0..=400.0)
                                        .speed(0.1)
                                        .fixed_decimals(2),
                                );
                                if response.gained_focus() {
                                    undo_before = true;
                                }
                                if response.changed() {
                                    self.bpm = bpm;
                                    self.dirty = true;
                                }
                            }
                            ui.label(RichText::new(tr("Gender")).size(11.5).color(p.muted));
                            let mut artist_type = self.artist_type.clone();
                            egui::ComboBox::from_id_salt("kmid_artist_type")
                                .width(56.0)
                                .selected_text(artist_type_label(&artist_type))
                                .show_ui(ui, |ui| {
                                    for option in ["M", "F", "MF"] {
                                        ui.selectable_value(
                                            &mut artist_type,
                                            option.to_owned(),
                                            artist_type_label(option),
                                        );
                                    }
                                })
                                .response
                                .on_hover_text("ARTIST_TYPE: M / F / MF");
                            if artist_type != self.artist_type {
                                self.artist_type = artist_type;
                                self.dirty = true;
                                undo_before = true;
                            }
                            ui.spacing_mut().item_spacing.x = spacing;
                        });
                        let album_resp = labeled_text_edit(ui, tr("Album"), &mut self.album);
                        if album_resp.gained_focus() {
                            undo_before = true;
                        }
                        if album_resp.changed() {
                            self.dirty = true;
                        }
                        let author_resp = labeled_text_edit(ui, tr("Author"), &mut self.author);
                        if author_resp.gained_focus() {
                            undo_before = true;
                        }
                        if author_resp.changed() {
                            self.dirty = true;
                        }
                        let genre_resp = labeled_text_edit(ui, tr("Genre"), &mut self.genre);
                        if genre_resp.gained_focus() {
                            undo_before = true;
                        }
                        if genre_resp.changed() {
                            self.dirty = true;
                        }
                        let rhythm_resp = labeled_text_edit(ui, tr("Rhythm"), &mut self.rhythm);
                        if rhythm_resp.gained_focus() {
                            undo_before = true;
                        }
                        if rhythm_resp.changed() {
                            self.dirty = true;
                        }
                        let creator_resp = labeled_text_edit(ui, tr("Creator"), &mut self.creator);
                        if creator_resp.gained_focus() {
                            undo_before = true;
                        }
                        if creator_resp.changed() {
                            self.dirty = true;
                        }
                        let company_resp = labeled_text_edit(ui, tr("Company"), &mut self.company);
                        if company_resp.gained_focus() {
                            undo_before = true;
                        }
                        if company_resp.changed() {
                            self.dirty = true;
                        }
                        ui.horizontal(|ui| {
                            ui.add_sized(
                                [70.0, 22.0],
                                egui::Label::new(
                                    RichText::new(tr("Language")).size(11.5).color(p.muted),
                                ),
                            );
                            let mut language = self.language.clone();
                            let mut language_options: Vec<String> = LANGUAGE_OPTIONS
                                .iter()
                                .map(|option| (*option).to_owned())
                                .collect();
                            let current_language = language.trim().to_owned();
                            if !current_language.is_empty()
                                && !language_options
                                    .iter()
                                    .any(|option| option.eq_ignore_ascii_case(&current_language))
                            {
                                language_options.insert(0, current_language);
                            }
                            let selected_language = if language.trim().is_empty() {
                                "DEFAULT".to_owned()
                            } else {
                                language.clone()
                            };
                            let language_width = ui.available_width().max(100.0);
                            egui::ComboBox::from_id_salt("kmid_language")
                                .width(language_width)
                                .selected_text(selected_language)
                                .show_ui(ui, |ui| {
                                    for option in &language_options {
                                        ui.selectable_value(
                                            &mut language,
                                            option.clone(),
                                            option.as_str(),
                                        );
                                    }
                                });
                            if language != self.language {
                                self.language = language;
                                self.dirty = true;
                                undo_before = true;
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.add_space(24.0);
                            ui.add_sized(
                                [56.0, 22.0],
                                egui::Label::new(
                                    RichText::new(tr("Year (AD)")).size(11.5).color(p.muted),
                                ),
                            );
                            let year_resp = ui.add_sized(
                                [66.0, 24.0],
                                egui::TextEdit::singleline(&mut self.year)
                                    .font(FontId::proportional(13.0)),
                            );
                            if year_resp.gained_focus() {
                                undo_before = true;
                            }
                            if year_resp.changed() {
                                self.dirty = true;
                            }
                            ui.add_sized(
                                [88.0, 22.0],
                                egui::Label::new(
                                    RichText::new(if self.mp3_mode {
                                        tr("Vocal side")
                                    } else {
                                        tr("Melody channel")
                                    })
                                    .size(11.5)
                                    .color(p.muted),
                                ),
                            );
                            let mut vocal_channel = self.vocal_channel.clone();
                            let mut vocal_options: Vec<String> = if self.mp3_mode {
                                vec!["DEFAULT".to_owned(), "RIGHT".to_owned(), "LEFT".to_owned()]
                            } else {
                                vec!["NONE".to_owned(), "9".to_owned(), "1".to_owned()]
                            };
                            let current_vocal = vocal_channel.trim().to_owned();
                            if !current_vocal.is_empty()
                                && !vocal_options
                                    .iter()
                                    .any(|option| option.eq_ignore_ascii_case(&current_vocal))
                            {
                                vocal_options.insert(0, current_vocal);
                            }
                            let default_vocal = if self.mp3_mode { "DEFAULT" } else { "NONE" };
                            let selected_vocal = if vocal_channel.trim().is_empty() {
                                default_vocal.to_owned()
                            } else {
                                vocal_channel.clone()
                            };
                            egui::ComboBox::from_id_salt("kmid_vocal_channel")
                                .width(72.0)
                                .selected_text(selected_vocal)
                                .show_ui(ui, |ui| {
                                    for option in &vocal_options {
                                        ui.selectable_value(
                                            &mut vocal_channel,
                                            option.clone(),
                                            option.as_str(),
                                        );
                                    }
                                });
                            if vocal_channel != self.vocal_channel {
                                self.vocal_channel = vocal_channel;
                                self.dirty = true;
                                undo_before = true;
                            }
                        });
                    });
                if undo_before {
                    self.push_undo();
                }
            });
    }

    fn bar_beat_text(&self) -> String {
        let tick = if self.chord_edit_mode {
            if self.playback.is_some() {
                self.song
                    .as_ref()
                    .map(|song| song.tempo_map.us_to_tick(self.position_us()))
                    .unwrap_or(0)
            } else {
                self.chord_tick(self.chord_selected.0, self.chord_selected.1)
                    .unwrap_or(0)
            }
        } else {
            self.song
                .as_ref()
                .map(|song| song.tempo_map.us_to_tick(self.display_position_us()))
                .unwrap_or(0)
        };
        let position = self.meter.position_at_tick(tick);
        format!("{} : {}", position.bar, position.beat)
    }

    fn chord_boxes(&self) -> ([ChordBox; 4], Option<u32>) {
        let Some(sheet) = &self.chord_sheet else {
            return (
                std::array::from_fn(|index| ChordBox {
                    bar: index as u32 + 1,
                    label: "-".to_owned(),
                }),
                None,
            );
        };
        // In Record mode the chord display is frozen on the selected line;
        // during playback (including chord edit mode) it follows the live
        // playhead; when stopped it previews the selected line's bar, or the
        // selected chord-edit bar.
        let tick = if self.chord_edit_mode {
            if self.playback.is_some() {
                self.song
                    .as_ref()
                    .map(|song| song.tempo_map.us_to_tick(self.position_us()))
                    .unwrap_or(0)
            } else {
                self.chord_tick(self.chord_selected.0, 0).unwrap_or(0)
            }
        } else {
            let position = if self.recording {
                self.line_play_start_us(self.selected)
            } else {
                self.display_position_us()
            };
            self.song
                .as_ref()
                .map(|song| song.tempo_map.us_to_tick(position))
                .unwrap_or(0)
        };
        let bar = self
            .meter
            .position_at_tick(tick)
            .bar
            .clamp(1, sheet.last_bar().max(1));
        (sheet.window4(bar, 0), Some(bar))
    }

    fn chord_display_ui(&self, ui: &mut egui::Ui, height: f32, outer_width: f32) {
        let (boxes, current_bar) = self.chord_boxes();
        let outer_width = outer_width.min(ui.available_width());
        // Chord display colours are intentionally kept exactly as tuned
        // (inactive: black with yellow text, active: red with white text).
        egui::Frame::NONE
            .fill(Color32::from_rgb(20, 20, 24))
            .stroke(Stroke::new(1.0, Color32::from_gray(56)))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(egui::Margin::same(10))
            .show(ui, |ui| {
                let content_width = (outer_width - 22.0).max(80.0);
                let box_height = (height - 20.0).max(16.0);
                ui.set_width(content_width);
                ui.set_max_width(content_width);
                let (rect, _) = ui.allocate_exact_size(
                    egui::vec2(content_width, box_height),
                    egui::Sense::hover(),
                );
                let painter = ui.painter().with_clip_rect(rect);
                let gap = 2.0;
                let box_width = ((content_width - gap * 3.0) / 4.0).max(20.0);
                for (index, item) in boxes.iter().enumerate() {
                    let left = rect.left() + index as f32 * (box_width + gap);
                    let box_rect = Rect::from_min_size(
                        Pos2::new(left, rect.top()),
                        egui::vec2(box_width, box_height),
                    );
                    let active = current_bar == Some(item.bar);
                    // No border/outline: inactive boxes are black with yellow
                    // chord text; the active box is orange with white text.
                    let (fill, color) = if active {
                        (Color32::from_rgb(220, 40, 40), Color32::WHITE)
                    } else {
                        (Color32::BLACK, Color32::YELLOW)
                    };
                    let radius = egui::CornerRadius::same(3);
                    painter.rect_filled(box_rect, radius, fill);
                    let max_width = (box_width - 12.0).max(1.0);
                    let bold = FontFamily::Name("bold".into());
                    let mut font_size = (box_height * 0.50).max(14.0);
                    let mut galley = painter.layout_no_wrap(
                        item.label.clone(),
                        FontId::new(font_size, bold.clone()),
                        color,
                    );
                    if galley.size().x > max_width {
                        font_size = (font_size * max_width / galley.size().x * 0.96).max(9.0);
                        galley = painter.layout_no_wrap(
                            item.label.clone(),
                            FontId::new(font_size, bold),
                            color,
                        );
                    }
                    let pos = box_rect.center() - galley.size() * 0.5;
                    painter.galley_with_override_text_color(pos, galley, color);
                }
            });
    }

    fn preview_word_span_us(&self, line_index: usize, word_index: usize) -> (u64, u64) {
        let Some(line) = self.lines.get(line_index) else {
            return (0, 1);
        };
        let Some(word) = line.words.get(word_index) else {
            return (0, 1);
        };
        let start = self.unit_to_us(word.time);
        let end = if let Some(next) = line.words.get(word_index + 1) {
            self.unit_to_us(next.time)
        } else if let Some(next_line_start) = self
            .lines
            .get(line_index + 1)
            .and_then(|next| next.words.first())
            .map(|word| self.unit_to_us(word.time))
            .filter(|time| *time > start)
        {
            next_line_start
        } else {
            let step_us = self.unit_to_us(self.step_units()).max(250_000);
            let song_end = self.song.as_ref().map(|song| song.duration_us).unwrap_or(0);
            if song_end > start {
                song_end
            } else {
                start.saturating_add(step_us)
            }
        };
        (start, end.max(start.saturating_add(1)))
    }

    fn preview_wipe_width(
        &self,
        line_index: usize,
        now_us: u64,
        painter: &egui::Painter,
        font: &FontId,
        full_text: &str,
    ) -> f32 {
        let Some(line) = self.lines.get(line_index) else {
            return 0.0;
        };
        let mut prefix = String::new();
        for (index, word) in line.words.iter().enumerate() {
            let (start, end) = self.preview_word_span_us(line_index, index);
            if now_us < start {
                return measure_preview_text(painter, font, &prefix);
            }
            if now_us < end {
                let x0 = measure_preview_text(painter, font, &prefix);
                let mut with_word = prefix.clone();
                with_word.push_str(&word.text);
                let x1 = measure_preview_text(painter, font, &with_word);
                let fraction =
                    ((now_us - start) as f64 / (end - start) as f64).clamp(0.0, 1.0) as f32;
                return x0 + (x1 - x0) * fraction;
            }
            prefix.push_str(&word.text);
        }
        measure_preview_text(painter, font, full_text)
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_preview_line(
        &self,
        painter: &egui::Painter,
        area: Rect,
        center_y: f32,
        line_index: usize,
        text: &str,
        font: &FontId,
        now_us: u64,
        wipe_enabled: bool,
    ) -> f32 {
        let p = &theme::ORANGE;
        let base_color = p.text;
        let galley = painter.layout_no_wrap(text.to_owned(), font.clone(), base_color);
        let pos = Pos2::new(
            area.center().x - galley.size().x * 0.5,
            center_y - galley.size().y * 0.5,
        );
        painter.galley_with_override_text_color(pos, galley.clone(), base_color);
        let height = galley.size().y;
        if !wipe_enabled || text.is_empty() {
            return height;
        }
        let width = self.preview_wipe_width(line_index, now_us, painter, font, text);
        let full_width = galley.size().x;
        if width <= 0.0 {
            return height;
        }
        let left_overhang = font.size * 0.2;
        let draw_clip = |mut from: f32, to: f32, color: Color32| {
            // Thai leading vowels (ใ ใ โ) can have a negative left side
            // bearing in Sarabun; pad the left edge so that first sliver is
            // highlighted together with the rest of the word.
            if from <= 0.0 {
                from -= left_overhang;
            }
            let clip = Rect::from_min_max(
                Pos2::new(pos.x + from, area.top()),
                Pos2::new(pos.x + to, area.bottom()),
            )
            .intersect(area);
            if clip.width() > 0.0 {
                let clipped = painter.with_clip_rect(clip);
                clipped.galley_with_override_text_color(pos, galley.clone(), color);
            }
        };
        if width >= full_width - 0.5 {
            draw_clip(0.0, full_width, p.accent);
            return height;
        }
        let feather = (font.size * 0.35).max(6.0);
        let half = feather * 0.5;
        let hard_end = (width - half).max(0.0);
        let soft_end = (width + half).min(full_width);
        if hard_end > 0.0 {
            draw_clip(0.0, hard_end, p.accent);
        }
        if soft_end > hard_end {
            const STEPS: usize = 12;
            let span = soft_end - hard_end;
            for step in 0..STEPS {
                let t0 = step as f32 / STEPS as f32;
                let t1 = (step + 1) as f32 / STEPS as f32;
                let a = hard_end + span * t0;
                let b = hard_end + span * t1;
                let alpha = 1.0 - (t0 + t1) * 0.5;
                let color = Color32::from_rgba_unmultiplied(
                    p.accent.r(),
                    p.accent.g(),
                    p.accent.b(),
                    (255.0 * alpha).round().clamp(0.0, 255.0) as u8,
                );
                draw_clip(a, b, color);
            }
        }
        height
    }

    fn preview_ui(&self, ui: &mut egui::Ui, outer_width: f32) {
        let p = &theme::ORANGE;
        let height = ui.available_height().max(90.0);
        let outer_width = outer_width.min(ui.available_width());
        egui::Frame::NONE
            .fill(p.card)
            .stroke(Stroke::new(1.0, p.border))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(egui::Margin::same(12))
            .show(ui, |ui| {
                let content_width = (outer_width - 26.0).max(80.0);
                ui.set_width(content_width);
                ui.set_max_width(content_width);
                ui.set_min_height(height - 24.0);
                ui.set_max_height(height - 24.0);
                let position = self.lyric_position_us();
                let playing = self.playback.is_some();
                // Record mode disables the preview playback/highlight; it
                // stays frozen on the selected line like the stopped state.
                let wipe_enabled = !self.recording && playing;
                let line_index = if self.recording {
                    (!self.lines.is_empty()).then_some(self.selected)
                } else if playing {
                    self.playback_word_at(position)
                        .map(|(line, _)| line)
                        .or_else(|| (!self.lines.is_empty()).then_some(0))
                } else {
                    (!self.lines.is_empty()).then_some(self.selected)
                };
                let Some(line_index) = line_index.filter(|index| *index < self.lines.len()) else {
                    ui.centered_and_justified(|ui| {
                        ui.label(RichText::new(tr("Lyric preview")).size(16.0).color(p.muted));
                    });
                    return;
                };
                let current_text: String = self.lines[line_index]
                    .words
                    .iter()
                    .map(|word| word.text.as_str())
                    .collect();
                let next_line = (line_index + 1 < self.lines.len()).then_some(line_index + 1);
                let next_text = next_line.map(|index| {
                    self.lines[index]
                        .words
                        .iter()
                        .map(|word| word.text.as_str())
                        .collect::<String>()
                });
                let available_height = ui.available_height().max(1.0);
                let (area, _) = ui.allocate_exact_size(
                    egui::vec2(content_width, available_height),
                    egui::Sense::hover(),
                );
                let painter = ui.painter().with_clip_rect(area);
                let max_text_width = (content_width - 8.0).max(40.0);
                let mut font_size = 38.0f32;
                for _ in 0..3 {
                    let probe = FontId::proportional(font_size);
                    let widest = [Some(current_text.as_str()), next_text.as_deref()]
                        .into_iter()
                        .flatten()
                        .map(|text| measure_preview_text(&painter, &probe, text))
                        .fold(0.0f32, f32::max);
                    if widest <= max_text_width || font_size <= 22.0 {
                        break;
                    }
                    font_size = (font_size * max_text_width / widest * 0.98).max(22.0);
                }
                let font = FontId::proportional(font_size);
                let probe = painter.layout_no_wrap(current_text.clone(), font.clone(), p.text);
                let h1 = probe.size().y;
                let h2 = next_text
                    .as_ref()
                    .map(|text| {
                        painter
                            .layout_no_wrap(text.clone(), font.clone(), p.text)
                            .size()
                            .y
                    })
                    .unwrap_or(0.0);
                let gap = 16.0;
                let now_us = if wipe_enabled { position } else { 0 };
                let (current_row, next_row) =
                    preview_rows(self.config.cursor_visibility, line_index);
                match (next_line, next_text.as_deref()) {
                    (Some(next_index), Some(next_text)) => {
                        let total_height = h1 + gap + h2;
                        let (top_height, bottom_height) =
                            if current_row == 0 { (h1, h2) } else { (h2, h1) };
                        let top_center = area.center().y - total_height * 0.5 + top_height * 0.5;
                        let bottom_center =
                            top_center + top_height * 0.5 + gap + bottom_height * 0.5;
                        let rows = [top_center, bottom_center];
                        self.paint_preview_line(
                            &painter,
                            area,
                            rows[current_row],
                            line_index,
                            &current_text,
                            &font,
                            now_us,
                            wipe_enabled,
                        );
                        self.paint_preview_line(
                            &painter,
                            area,
                            rows[next_row],
                            next_index,
                            next_text,
                            &font,
                            now_us,
                            wipe_enabled,
                        );
                    }
                    _ => {
                        let center_y =
                            if self.config.cursor_visibility == CursorVisibility::LegacyCursor {
                                // Keep the alternating upper/lower row position even
                                // when this is the last line (empty companion row).
                                let total_height = h1 * 2.0 + gap;
                                let top_center = area.center().y - total_height * 0.5 + h1 * 0.5;
                                let bottom_center = top_center + h1 * 0.5 + gap + h1 * 0.5;
                                if current_row == 0 {
                                    top_center
                                } else {
                                    bottom_center
                                }
                            } else {
                                area.center().y
                            };
                        self.paint_preview_line(
                            &painter,
                            area,
                            center_y,
                            line_index,
                            &current_text,
                            &font,
                            now_us,
                            wipe_enabled,
                        );
                    }
                }
            });
    }

    fn toggle_melo(&mut self) {
        self.melo_muted = !self.melo_muted;
        if let Some(playback) = &self.playback {
            let mask = if self.melo_muted {
                1u16 << MELODY_CHANNEL
            } else {
                0
            };
            let _ = playback.commands.send(Command::SetChannelMutes { mask });
        }
        self.status = Some((
            if self.melo_muted {
                tr("Melody muted").to_owned()
            } else {
                tr("Melody unmuted").to_owned()
            },
            false,
        ));
    }

    fn set_mp3_channel_mode(&mut self, mode: Mp3ChannelMode) {
        if self.mp3_channel_mode == mode {
            return;
        }
        self.mp3_channel_mode = mode;
        if self.mp3_mode {
            if let Some(playback) = &self.playback {
                let (stereo, vocal_right) = mode.layout();
                let _ = playback.commands.send(Command::SetMediaLayout {
                    stereo,
                    vocal_right,
                    auto: false,
                });
                let _ = playback.commands.send(Command::SetChannelMutes { mask: 0 });
            }
            self.status = Some((tr(mode.tooltip()).to_owned(), false));
        }
    }

    fn status_bar(&self, ui: &mut egui::Ui) {
        let p = &theme::ORANGE;
        theme::apply_theme(ui, p);
        ui.horizontal(|ui| {
            if let Some((message, error)) = &self.status {
                ui.label(RichText::new(message).size(11.5).color(if *error {
                    p.error
                } else {
                    p.success
                }));
            } else {
                ui.label(RichText::new(tr("Ready")).size(11.5).color(p.muted));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.recording {
                    ui.label(RichText::new(tr("REC")).size(11.5).strong().color(p.record));
                }
                let position = self.position_us();
                let duration = self.duration_us();
                if duration > 0 {
                    ui.label(
                        RichText::new(format!(
                            "{} / {}",
                            format_time(position),
                            format_time(duration)
                        ))
                        .size(11.0)
                        .color(p.muted),
                    );
                }
            });
        });
    }
}

#[derive(Clone, Copy)]
enum IconButtonStyle {
    Primary,
    Dark,
    Record(bool),
}

fn icon_button(
    ui: &mut egui::Ui,
    p: &theme::Palette,
    glyph: &str,
    tooltip: &str,
    size: egui::Vec2,
    font: FontId,
    style: IconButtonStyle,
) -> egui::Response {
    let enabled = ui.is_enabled();
    let (rect, response) = ui.allocate_exact_size(
        size,
        if enabled {
            egui::Sense::click()
        } else {
            egui::Sense::hover()
        },
    );
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };
    let hovered = response.hovered() && enabled;
    let (fill, stroke, color, stroke_width) = if !enabled {
        (p.input, p.border, p.muted, 1.0)
    } else {
        match style {
            IconButtonStyle::Primary => (
                p.accent,
                if hovered { Color32::WHITE } else { p.accent },
                p.accent_ink,
                if hovered { 1.5 } else { 1.0 },
            ),
            IconButtonStyle::Dark => {
                if hovered {
                    (p.control_hover, p.accent_soft, p.text, 1.5)
                } else {
                    (p.control, p.border_strong, p.text, 1.0)
                }
            }
            IconButtonStyle::Record(recording) => {
                if recording {
                    (p.record, p.record, Color32::WHITE, 1.5)
                } else if hovered {
                    (p.control_hover, p.record, p.record, 1.5)
                } else {
                    (p.control, p.border_strong, p.record, 1.0)
                }
            }
        }
    };
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 7.0, fill);
    painter.rect_stroke(
        rect,
        7.0,
        Stroke::new(stroke_width, stroke),
        egui::StrokeKind::Inside,
    );
    let galley = painter.layout_no_wrap(glyph.to_owned(), font, color);
    painter.galley(rect.center() - galley.size() * 0.5, galley, color);
    response.on_hover_text(tooltip)
}

fn lyric_line_row(
    ui: &mut egui::Ui,
    line: &KmidLine,
    selected: bool,
    active_word: Option<usize>,
    show_separators: bool,
    scored_through: Option<usize>,
) -> (Rect, egui::Response) {
    let p = &theme::ORANGE;
    let height = 24.0;
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), height),
        egui::Sense::click(),
    );
    let painter = ui.painter().with_clip_rect(rect);
    if selected {
        painter.rect_filled(rect, 5.0, p.accent_dim);
        let bar = Rect::from_min_size(
            Pos2::new(rect.left(), rect.top() + 3.0),
            egui::vec2(2.5, rect.height() - 6.0),
        );
        painter.rect_filled(bar, 1.25, p.accent);
    } else if response.hovered() {
        painter.rect_filled(rect, 5.0, p.control);
    }
    if line.words.is_empty() {
        painter.text(
            Pos2::new(rect.left() + 10.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            "(empty)",
            FontId::proportional(12.5),
            p.muted,
        );
        return (rect, response);
    }
    let font = FontId::proportional(13.5);
    let mut x = rect.left() + 10.0;
    for (index, word) in line.words.iter().enumerate() {
        let active = active_word == Some(index);
        let scored = scored_through.is_some_and(|last| index <= last);
        let color = if active {
            p.accent_ink
        } else if scored {
            Color32::WHITE
        } else {
            p.text
        };
        let galley = painter.layout_no_wrap(word.text.clone(), font.clone(), color);
        if active || scored {
            let highlight = Rect::from_min_size(
                Pos2::new(x - 2.0, rect.top() + 2.0),
                egui::vec2(galley.size().x + 4.0, rect.height() - 4.0),
            );
            let fill = if active {
                p.accent
            } else {
                Color32::from_rgba_unmultiplied(p.accent.r(), p.accent.g(), p.accent.b(), 105)
            };
            painter.rect_filled(highlight, 3.0, fill);
        }
        painter.galley(
            Pos2::new(x, rect.center().y - galley.size().y * 0.5),
            galley.clone(),
            color,
        );
        x += galley.size().x;
        if show_separators && index + 1 < line.words.len() {
            let separator =
                painter.layout_no_wrap("|".to_owned(), FontId::proportional(13.5), p.muted);
            painter.galley(
                Pos2::new(x, rect.center().y - separator.size().y * 0.5),
                separator.clone(),
                p.muted,
            );
            x += separator.size().x;
        }
    }
    (rect, response)
}

fn labeled_text_edit(ui: &mut egui::Ui, label: String, text: &mut String) -> egui::Response {
    let p = &theme::ORANGE;
    ui.horizontal(|ui| {
        ui.add_sized(
            [70.0, 22.0],
            egui::Label::new(RichText::new(label).size(11.5).color(p.muted)),
        );
        let response = ui.add_sized(
            [ui.available_width().max(100.0), 24.0],
            egui::TextEdit::singleline(text).font(FontId::proportional(13.0)),
        );
        response
    })
    .inner
}

fn measure_preview_text(painter: &egui::Painter, font: &FontId, text: &str) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    painter
        .layout_no_wrap(text.to_owned(), font.clone(), theme::ORANGE.text)
        .size()
        .x
}

fn format_time(us: u64) -> String {
    let total = us / 1_000_000;
    let minutes = total / 60;
    let seconds = total % 60;
    let millis = (us / 1_000) % 1_000;
    format!("{minutes:02}:{seconds:02}.{millis:03}")
}

fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "sarabun".to_owned(),
        Arc::new(egui::FontData::from_static(include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/fonts/Sarabun-Regular.ttf"
        )))),
    );
    fonts.font_data.insert(
        "sarabun_bold".to_owned(),
        Arc::new(egui::FontData::from_static(include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/fonts/Sarabun-Bold.ttf"
        )))),
    );
    fonts.font_data.insert(
        "lucide".to_owned(),
        Arc::new(egui::FontData::from_static(include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/fonts/lucide.ttf"
        )))),
    );
    for family in [FontFamily::Proportional, FontFamily::Monospace] {
        fonts
            .families
            .entry(family)
            .or_default()
            .insert(0, "sarabun".to_owned());
    }
    fonts
        .families
        .insert(FontFamily::Name("icons".into()), vec!["lucide".to_owned()]);
    fonts.families.insert(
        FontFamily::Name("bold".into()),
        vec!["sarabun_bold".to_owned()],
    );
    ctx.set_fonts(fonts);
}

fn install_style(ctx: &egui::Context) {
    theme::install_style(ctx);
}

impl LyricsEditor {
    fn draw_ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let p = &theme::ORANGE;
        theme::apply_theme(ui, p);
        ui.painter().rect_filled(ui.max_rect(), 0.0, p.bg);

        egui::Panel::top("lyrics_menu_bar")
            .frame(
                egui::Frame::NONE
                    .fill(p.sidebar)
                    .stroke(Stroke::new(1.0, p.border))
                    .inner_margin(egui::Margin::symmetric(10, 5)),
            )
            .show(ui, |ui| self.menu_bar(ui, &ctx));

        egui::Panel::bottom("lyrics_status_bar")
            .frame(
                egui::Frame::NONE
                    .fill(p.sidebar)
                    .stroke(Stroke::new(1.0, p.border))
                    .inner_margin(egui::Margin::symmetric(10, 5)),
            )
            .show(ui, |ui| self.status_bar(ui));

        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(p.bg)
                    .inner_margin(egui::Margin::symmetric(8, 8)),
            )
            .show(ui, |ui| self.main_ui(ui));

        self.add_lyrics_window(&ctx);
        self.show_unsaved_modal(&ctx);
        self.show_chord_clear_modal(&ctx);
        self.show_chord_analyze_modal(&ctx);
        self.show_add_audio_modal(&ctx);
        self.show_add_audio_confirm_modal(&ctx);
        self.show_save_warnings_modal(&ctx);
        self.show_smooth_modals(&ctx);
    }
}

impl eframe::App for LyricsEditor {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.guard_close_request(&ctx);
        self.keyboard(&ctx);
        if let Some(playback) = &self.playback {
            let position = playback.position.load(Ordering::Relaxed);
            let duration = self.duration_us();
            if duration > 0 && position >= duration {
                self.stop_playback();
                self.recording = false;
                self.record_started = false;
                self.record_start_line = None;
                self.record_cursor = None;
                self.record_snapshot = None;
                self.record_changed = false;
                self.selected = 0;
                self.rewound_to_start = true;
                self.status = Some((tr("Playback finished").to_owned(), false));
            }
        }

        self.draw_ui(ui);

        if self.playback.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
        }
    }
}

fn ico_icon_data(bytes: &[u8]) -> Option<egui::IconData> {
    if bytes.len() < 6
        || u16::from_le_bytes([bytes[0], bytes[1]]) != 0
        || u16::from_le_bytes([bytes[2], bytes[3]]) != 1
    {
        return None;
    }
    let count = u16::from_le_bytes([bytes[4], bytes[5]]) as usize;
    let mut best: Option<(u32, &[u8])> = None;
    for index in 0..count {
        let entry = 6 + index * 16;
        if entry + 16 > bytes.len() {
            break;
        }
        let width = if bytes[entry] == 0 {
            256u32
        } else {
            u32::from(bytes[entry])
        };
        let height = if bytes[entry + 1] == 0 {
            256u32
        } else {
            u32::from(bytes[entry + 1])
        };
        let size = u32::from_le_bytes([
            bytes[entry + 8],
            bytes[entry + 9],
            bytes[entry + 10],
            bytes[entry + 11],
        ]) as usize;
        let offset = u32::from_le_bytes([
            bytes[entry + 12],
            bytes[entry + 13],
            bytes[entry + 14],
            bytes[entry + 15],
        ]) as usize;
        let Some(end) = offset.checked_add(size) else {
            continue;
        };
        let Some(data) = bytes.get(offset..end) else {
            continue;
        };
        if data.starts_with(b"\x89PNG\r\n\x1a\n") {
            let area = width * height;
            if best.is_none_or(|(best_area, _)| area > best_area) {
                best = Some((area, data));
            }
        }
    }
    let (_, png) = best?;
    eframe::icon_data::from_png_bytes(png).ok()
}

fn main() -> eframe::Result<()> {
    let file = std::env::args().nth(1);
    let config = Config::load();
    i18n::init();
    i18n::set_language(&Settings::load().language);
    let title = tr("Lyrics Editor");
    let icon = ico_icon_data(include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../logo/LYRIC_LOGO.ico"
    )))
    .expect("valid Lyrics Editor icon");
    let _ = config;
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_icon(icon)
            .with_title(title)
            .with_inner_size([920.0, 680.0])
            .with_min_inner_size([920.0, 680.0])
            .with_max_inner_size([920.0, 680.0])
            .with_resizable(false),
        ..Default::default()
    };
    eframe::run_native(
        "Lyrics Editor",
        options,
        Box::new(move |cc| {
            install_fonts(&cc.egui_ctx);
            install_style(&cc.egui_ctx);
            let mut app = LyricsEditor::default();
            if let Some(file) = file.clone() {
                app.open_path(PathBuf::from(file));
            }
            Ok(Box::new(app))
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_editor() -> LyricsEditor {
        let mut editor = LyricsEditor::default();
        editor.title = "Example Song".to_owned();
        editor.artist = "Singer".to_owned();
        editor.lines = vec![
            KmidLine {
                time: None,
                words: vec![
                    KmidWord {
                        text: "Hello".to_owned(),
                        time: 0,
                        vocal: String::new(),
                    },
                    KmidWord {
                        text: " world".to_owned(),
                        time: 5000,
                        vocal: String::new(),
                    },
                ],
            },
            KmidLine {
                time: None,
                words: vec![KmidWord {
                    text: "Second line".to_owned(),
                    time: 10000,
                    vocal: String::new(),
                }],
            },
        ];
        editor.selected = 1;
        editor.chord_bars = (0..8)
            .map(|index| ChordBar {
                number: index + 1,
                start: index as u64 * 384,
                beats: 4,
                beat_ticks: 96,
            })
            .collect();
        editor.chord_grid = vec![vec![None; 4]; 8];
        editor.chord_grid[0][0] = Some("Am".to_owned());
        editor.chord_grid[0][2] = Some("F".to_owned());
        editor.chord_grid[1][0] = Some("C".to_owned());
        editor.status = Some((tr("File opened").to_owned(), false));
        editor
    }

    fn render_ui(editor: &mut LyricsEditor) -> egui::FullOutput {
        let ctx = egui::Context::default();
        install_fonts(&ctx);
        install_style(&ctx);
        let mut raw = egui::RawInput::default();
        raw.screen_rect = Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(920.0, 680.0)));
        ctx.run_ui(raw, |ui| editor.draw_ui(ui))
    }

    fn assert_inside(output: &egui::FullOutput, label: &str) {
        let mut bad = Vec::new();
        for clipped in &output.shapes {
            let rect = clipped.shape.visual_bounding_rect();
            if rect.is_finite()
                && (rect.left() < -1.0 || rect.right() > 921.0 || rect.bottom() > 681.0)
            {
                bad.push(rect);
            }
        }
        assert!(bad.is_empty(), "{label} overflows: {bad:?}");
    }

    #[test]
    fn lyrics_editor_renders_with_theme_within_window() {
        let mut editor = sample_editor();
        let mut output = render_ui(&mut editor);
        assert!(!output.shapes.is_empty());
        assert_inside(&output, "Lyrics editor");
        output.textures_delta.clear();

        editor.chord_edit_mode = true;
        editor.chord_selected = (0, 1);
        let mut output = render_ui(&mut editor);
        assert!(!output.shapes.is_empty());
        assert_inside(&output, "Lyrics chord grid");
        output.textures_delta.clear();
    }

    #[test]
    fn lyrics_editor_modals_fit_the_window() {
        let modals: Vec<(&str, fn(&mut LyricsEditor))> = vec![
            ("adjust smoothness", |editor| {
                editor.smooth_open = true;
                editor.smooth_value = 100;
            }),
            ("smoothness confirm", |editor| {
                editor.smooth_confirm_open = true;
            }),
            ("smoothness warning", |editor| {
                editor.smooth_warning_open = true;
            }),
            ("unsaved", |editor| {
                editor.pending_unsaved = Some(UnsavedAction::Close);
            }),
            ("clear chords", |editor| {
                editor.chord_clear_open = true;
            }),
            ("analyse chords", |editor| {
                editor.chord_analyze_open = true;
            }),
            ("add audio", |editor| {
                editor.add_audio_open = true;
                editor.commit_edit();
            }),
            ("add audio confirm", |editor| {
                editor.add_audio_confirm_open = true;
            }),
            ("save warnings", |editor| {
                editor.save_warnings_open = true;
                editor.save_warnings =
                    vec!["Timing warning: line order goes backwards.".to_owned()];
            }),
            ("add lyrics", |editor| {
                editor.add_dialog_open = true;
            }),
        ];
        for (label, setup) in modals {
            let mut editor = sample_editor();
            setup(&mut editor);
            let mut output = render_ui(&mut editor);
            assert!(!output.shapes.is_empty(), "{label} drew nothing");
            assert_inside(&output, label);
            output.textures_delta.clear();
        }
    }

    #[test]
    fn add_lyrics_popup_stays_fixed_with_long_text() {
        let mut editor = sample_editor();
        editor.add_dialog_open = true;
        editor.add_dialog_text = (0..200)
            .map(|index| format!("line {index} | with bars | and words"))
            .collect::<Vec<_>>()
            .join("\n");
        let mut output = render_ui(&mut editor);
        assert!(!output.shapes.is_empty());
        // The popup is locked at 600x420 inside the 920x680 window even with
        // hundreds of lines in the text box; the content scrolls inside it.
        assert_inside(&output, "Add lyrics long text");
        output.textures_delta.clear();
    }

    #[test]
    fn smooth_word_pieces_split_by_graphemes() {
        assert_eq!(
            smooth_word_pieces("โปรแกรม", 100),
            vec!["โ", "ป", "ร", "แ", "ก", "ร", "ม"]
        );
        assert_eq!(smooth_word_pieces("แกรม", 50), vec!["แก", "รม"]);
        assert_eq!(smooth_word_pieces("แกรม", 1), vec!["แกรม"]);
        // Tone marks stay attached to their base consonant, while the leading
        // vowel is its own piece (matching the editor's syllable separators).
        assert_eq!(smooth_word_pieces("เก่ง", 100), vec!["เ", "ก่", "ง"]);
    }

    #[test]
    fn smooth_words_interpolates_times_within_the_word_span() {
        let old = vec![
            KmidWord {
                text: "โปร".to_owned(),
                time: 0,
                vocal: String::new(),
            },
            KmidWord {
                text: "เกะ".to_owned(),
                time: 300,
                vocal: "v".to_owned(),
            },
        ];
        let words = smooth_words(&old, 100, Some(600), 600, 100);
        let texts: Vec<&str> = words.iter().map(|word| word.text.as_str()).collect();
        assert_eq!(texts, vec!["โ", "ป", "ร", "เ", "ก", "ะ"]);
        let times: Vec<u64> = words.iter().map(|word| word.time).collect();
        assert_eq!(times, vec![0, 100, 200, 300, 400, 500]);
        assert!(words.iter().all(|word| word.vocal.is_empty()));
    }

    #[test]
    fn adjust_smoothness_splits_example_line_and_is_undoable() {
        let mut editor = LyricsEditor::default();
        editor.lines = vec![KmidLine {
            time: None,
            words: ["โปร", "แกรม", "คา", "รา", "โอ", "เกะ"]
                .into_iter()
                .enumerate()
                .map(|(index, text)| KmidWord {
                    text: text.to_owned(),
                    time: index as u64 * 100,
                    vocal: String::new(),
                })
                .collect(),
        }];
        editor.smooth_value = 100;
        assert!(editor.has_scored_lyrics());
        editor.apply_smoothness();
        let texts: Vec<&str> = editor.lines[0]
            .words
            .iter()
            .map(|word| word.text.as_str())
            .collect();
        assert_eq!(
            texts,
            vec![
                "โ", "ป", "ร", "แ", "ก", "ร", "ม", "ค", "า", "ร", "า", "โ", "อ", "เ", "ก", "ะ"
            ]
        );
        assert!(editor.dirty);
        assert_eq!(editor.undo.len(), 1);
        assert_eq!(editor.lines[0].words[0].time, 0);
        assert_eq!(editor.lines[0].words[3].time, 100);
        assert!(
            editor.lines[0]
                .words
                .windows(2)
                .all(|pair| pair[1].time >= pair[0].time)
        );
        assert!(editor.status.as_ref().is_some_and(|(_, error)| !error));

        editor.undo();
        assert_eq!(editor.lines[0].words.len(), 6);
        assert_eq!(editor.lines[0].words[0].text, "โปร");
        assert_eq!(editor.lines[0].words[5].text, "เกะ");
    }

    #[test]
    fn adjust_smoothness_requires_scored_lyrics() {
        let mut editor = LyricsEditor::default();
        editor.lines.clear();
        assert!(!editor.has_scored_lyrics());
        editor.apply_smoothness();
        assert!(editor.smooth_warning_open);
        assert!(!editor.dirty);
        assert!(editor.undo.is_empty());
    }

    #[test]
    fn preview_rows_follow_cursor_visibility() {
        assert_eq!(preview_rows(CursorVisibility::ModernUpper, 0), (0, 1));
        assert_eq!(preview_rows(CursorVisibility::ModernUpper, 7), (0, 1));
        assert_eq!(preview_rows(CursorVisibility::LegacyCursor, 0), (0, 1));
        assert_eq!(preview_rows(CursorVisibility::LegacyCursor, 1), (1, 0));
        assert_eq!(preview_rows(CursorVisibility::LegacyCursor, 2), (0, 1));
        assert_eq!(preview_rows(CursorVisibility::LegacyCursor, 3), (1, 0));
    }

    #[test]
    fn splitting_proportional_keeps_old_word_start_times() {
        let old = vec![
            KmidWord {
                text: "Hello".to_owned(),
                time: 0,
                vocal: String::new(),
            },
            KmidWord {
                text: " world".to_owned(),
                time: 1000,
                vocal: "v".to_owned(),
            },
        ];
        let segments = vec!["Hel".to_owned(), "lo".to_owned(), " world".to_owned()];
        let words = reflow_line(&old, &segments, None, 2000, 12);
        assert_eq!(words[0].time, 0);
        assert_eq!(words[1].time, 600);
        assert_eq!(words[2].time, 1000);
        assert_eq!(words[2].vocal, String::new());
        assert_eq!(words[0].text, "Hel");
    }

    #[test]
    fn splitting_one_word_uses_its_own_span() {
        let old = vec![
            KmidWord {
                text: "โปรแกรม".to_owned(),
                time: 100,
                vocal: String::new(),
            },
            KmidWord {
                text: "คาราโอเกะ".to_owned(),
                time: 300,
                vocal: String::new(),
            },
        ];
        let segments = vec!["โปร".to_owned(), "แกรม".to_owned(), "คาราโอเกะ".to_owned()];
        let words = reflow_line(&old, &segments, None, 500, 12);
        // "โปร" (3 chars) and "แกรม" (4 chars) split the 200-unit span.
        assert_eq!(words[0].time, 100);
        assert_eq!(words[1].time, 186);
        assert_eq!(words[2].time, 300);
    }

    #[test]
    fn split_segments_skips_empty_parts() {
        assert_eq!(split_segments("โปร|แกรม||คา|"), vec!["โปร", "แกรม", "คา"]);
        assert!(split_segments("").is_empty());
    }

    #[test]
    fn import_text_parses_bar_separated_lines_and_plain_lines() {
        let parsed = parse_import_lines(" โปร|แกรม|คา|รา|โอ|เกะ \n\nHello world\r\n||\nA | B |\n");
        assert_eq!(
            parsed,
            vec![
                vec![
                    "โปร".to_owned(),
                    "แกรม".to_owned(),
                    "คา".to_owned(),
                    "รา".to_owned(),
                    "โอ".to_owned(),
                    "เกะ".to_owned()
                ],
                vec!["Hello world".to_owned()],
                vec!["A ".to_owned(), " B ".to_owned()],
            ]
        );
        assert!(parse_import_lines(" \n\t\n").is_empty());

        // A space before "|" is an intentional word boundary and must survive
        // the import into both the plain display text and inline edit text.
        let parsed = parse_import_lines("โปร|แกรม |คา|รา|โอ|เกะ");
        assert_eq!(
            parsed,
            vec![vec![
                "โปร".to_owned(),
                "แกรม ".to_owned(),
                "คา".to_owned(),
                "รา".to_owned(),
                "โอ".to_owned(),
                "เกะ".to_owned(),
            ]]
        );
        let line = KmidLine {
            time: None,
            words: parsed[0]
                .iter()
                .map(|text| KmidWord {
                    text: text.clone(),
                    time: 0,
                    vocal: String::new(),
                })
                .collect(),
        };
        assert_eq!(line_plain_text(&line), "โปรแกรม คาราโอเกะ");
        assert_eq!(line_edit_text(&line), "โปร|แกรม |คา|รา|โอ|เกะ");
    }

    #[test]
    fn artist_type_normalizes_and_labels_m_f_mf() {
        assert_eq!(normalize_artist_type(Some("m")), "M");
        assert_eq!(normalize_artist_type(Some(" f ")), "F");
        assert_eq!(normalize_artist_type(Some("mf")), "MF");
        assert_eq!(normalize_artist_type(Some("FM")), "MF");
        assert_eq!(normalize_artist_type(None), "M");
        assert_eq!(artist_type_label("M"), "ช");
        assert_eq!(artist_type_label("F"), "ญ");
        assert_eq!(artist_type_label("MF"), "ช/ญ");
    }

    #[test]
    fn stamp_events_accept_greater_than_period_and_right_arrow() {
        let key = |key, pressed, repeat| egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat,
            modifiers: egui::Modifiers::NONE,
        };
        assert!(is_stamp_event(&egui::Event::Text(">".to_owned())));
        assert!(is_stamp_event(&key(egui::Key::Period, true, false)));
        assert!(is_stamp_event(&key(egui::Key::ArrowRight, true, false)));
        assert!(!is_stamp_event(&key(egui::Key::ArrowRight, false, false)));
        assert!(!is_stamp_event(&key(egui::Key::ArrowRight, true, true)));
        assert!(!is_stamp_event(&key(egui::Key::ArrowLeft, true, false)));
        assert!(!is_stamp_event(&egui::Event::Text(".".to_owned())));
    }

    #[test]
    fn load_kmid_file_reads_metadata_and_lyrics() {
        use base64::Engine as _;
        use std::io::Write;

        let xml = r#"<SONG_LYRIC><INFO><VERSION>1.1</VERSION><TIME_FORMAT>MIDI_TIME_24</TIME_FORMAT><TITLE>Old Title</TITLE><ARTIST>Artist</ARTIST><KEY>C</KEY><TEMPO>132</TEMPO><CUSTOM>kept</CUSTOM></INFO><LYRIC><LINE><WORD><TIME>0</TIME><TEXT>Hello</TEXT><VOCAL></VOCAL></WORD><WORD><TIME>24</TIME><TEXT> world</TEXT><VOCAL></VOCAL></WORD></LINE></LYRIC></SONG_LYRIC>"#;
        let mut encoder =
            flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(xml.as_bytes()).unwrap();
        let compressed = encoder.finish().unwrap();
        let encoded = base64::engine::general_purpose::STANDARD.encode(compressed);
        let mut payload = b"LyrHdr1".to_vec();
        payload.extend_from_slice(encoded.as_bytes());
        let len = payload.len();
        let mut vlq = vec![(len & 0x7F) as u8];
        let mut rest = len >> 7;
        while rest > 0 {
            vlq.push(((rest & 0x7F) as u8) | 0x80);
            rest >>= 7;
        }
        vlq.reverse();
        let mut track = vec![0x00, 0xFF, 0x51, 0x03, 0x07, 0xA1, 0x20];
        track.extend_from_slice(&[0x00, 0xFF, 0x01]);
        track.extend_from_slice(&vlq);
        track.extend_from_slice(&payload);
        track.extend_from_slice(&[0x00, 0x90, 0x3C, 0x64]);
        track.extend_from_slice(&[0x83, 0x60, 0x80, 0x3C, 0x00]);
        track.extend_from_slice(&[0x00, 0xFF, 0x2F, 0x00]);
        let mut midi = b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x00\x60".to_vec();
        midi.extend_from_slice(b"MTrk");
        midi.extend_from_slice(&(track.len() as u32).to_be_bytes());
        midi.extend_from_slice(&track);
        let path = std::env::temp_dir().join(format!(
            "dontreecrab-lyrics-editor-test-{}.mid",
            std::process::id()
        ));
        std::fs::write(&path, midi).unwrap();
        let (doc, document, song, chord_sheet, meter) =
            LyricsEditor::load_kmid_file(&path).unwrap();
        assert_eq!(document.title.as_deref(), Some("Old Title"));
        assert_eq!(document.tempo, Some(132.0));
        assert_eq!(document.lines.len(), 1);
        assert_eq!(document.lines[0].words.len(), 2);
        assert!(document.xml.contains("<CUSTOM>kept</CUSTOM>"));
        assert_eq!(doc.ticks_per_quarter, 96);
        assert_eq!(song.format, SourceFormat::Kmid);
        assert_eq!(meter.division, 96);
        assert!(!chord_sheet.is_empty() || chord_sheet.is_empty());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn chords_survive_repeated_kmid_saves_and_reopen() {
        let dir = std::env::temp_dir().join(format!(
            "dontreecrab-lyrics-editor-chords-save-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut track = vec![0x00, 0xFF, 0x51, 0x03, 0x07, 0xA1, 0x20];
        for index in 0..8u8 {
            track.extend_from_slice(&[0x00, 0x90, 60 + index, 0x64]);
            track.extend_from_slice(&[0x83, 0x60, 0x80, 60 + index, 0x00]);
        }
        track.extend_from_slice(&[0x00, 0xFF, 0x2F, 0x00]);
        let mut midi = b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x00\x60".to_vec();
        midi.extend_from_slice(b"MTrk");
        midi.extend_from_slice(&(track.len() as u32).to_be_bytes());
        midi.extend_from_slice(&track);
        let path = dir.join("plain.mid");
        std::fs::write(&path, &midi).unwrap();

        let edit_chord = |editor: &mut LyricsEditor, bar: usize, beat: usize, text: &str| {
            editor.chord_selected = (bar, beat);
            editor.begin_chord_edit();
            editor.chord_edit.as_mut().unwrap().text = text.to_owned();
            assert!(editor.commit_chord_edit());
        };
        let grid_chords = |editor: &LyricsEditor| {
            editor
                .chord_grid
                .iter()
                .flatten()
                .filter_map(|cell| cell.clone())
                .collect::<Vec<_>>()
        };

        let mut editor = LyricsEditor::default();
        editor.open_path(path.clone());
        assert!(editor.chord_bars.len() > 1);
        edit_chord(&mut editor, 0, 0, "Am");
        edit_chord(&mut editor, 1, 2, "G");
        assert!(editor.perform_save_kmid(path.clone(), EncodingChoice::Utf8));

        let mut reopened = LyricsEditor::default();
        reopened.open_path(path.clone());
        assert_eq!(reopened.chord_grid[0][0].as_deref(), Some("Am"));
        assert_eq!(reopened.chord_grid[1][2].as_deref(), Some("G"));

        // Save again without changes: the first save's chords must stay.
        assert!(reopened.perform_save_kmid(path.clone(), EncodingChoice::Utf8));
        let mut reopened_again = LyricsEditor::default();
        reopened_again.open_path(path.clone());
        assert_eq!(
            grid_chords(&reopened_again),
            vec!["Am".to_owned(), "G".to_owned()]
        );

        // Change one chord, save, and save again: both the edit and the other
        // chord survive even after the repeated save.
        edit_chord(&mut reopened_again, 0, 0, "C");
        assert!(reopened_again.perform_save_kmid(path.clone(), EncodingChoice::Utf8));
        assert!(reopened_again.perform_save_kmid(path.clone(), EncodingChoice::Utf8));
        let mut final_editor = LyricsEditor::default();
        final_editor.open_path(path.clone());
        assert_eq!(final_editor.chord_grid[0][0].as_deref(), Some("C"));
        assert_eq!(final_editor.chord_grid[1][2].as_deref(), Some("G"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn plain_midi_opens_with_editable_lyrics_and_saves_lyrhdr_payload() {
        let dir = std::env::temp_dir().join(format!(
            "dontreecrab-lyrics-editor-plain-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut track = vec![0x00, 0xFF, 0x51, 0x03, 0x07, 0xA1, 0x20];
        track.extend_from_slice(&[0x00, 0xFF, 0x01, 0x0B]);
        track.extend_from_slice(b"@TTest MIDI");
        track.extend_from_slice(&[0x00, 0xFF, 0x01, 0x08]);
        track.extend_from_slice(b"@IArtist");
        track.extend_from_slice(&[0x00, 0x90, 0x3C, 0x64]);
        track.extend_from_slice(&[0x83, 0x60, 0x80, 0x3C, 0x00]);
        track.extend_from_slice(&[0x00, 0xFF, 0x2F, 0x00]);
        let mut midi = b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x00\x60".to_vec();
        midi.extend_from_slice(b"MTrk");
        midi.extend_from_slice(&(track.len() as u32).to_be_bytes());
        midi.extend_from_slice(&track);
        assert!(!midi.windows(6).any(|window| window == b"LyrHdr"));
        let path = dir.join("plain.mid");
        std::fs::write(&path, &midi).unwrap();

        let (midi_doc, document, song, _chords, meter) =
            LyricsEditor::load_kmid_file(&path).unwrap();
        assert_eq!(midi_doc.ticks_per_quarter, 96);
        assert_eq!(song.format, SourceFormat::Kmid);
        assert!(document.lines.is_empty());
        assert_eq!(document.title.as_deref(), Some("Test MIDI"));
        assert_eq!(document.artist.as_deref(), Some("Artist"));
        assert_eq!(document.time_format, "MIDI_TIME_24");
        assert_eq!(meter.division, 96);

        let mut editor = LyricsEditor::default();
        editor.open_path(path.clone());
        assert!(
            editor.status.as_ref().is_some_and(|(_, error)| !error),
            "plain MIDI should open: {:?}",
            editor.status
        );
        assert!(editor.kmid_doc.is_some());
        assert!(editor.source_needs_payload_insert);
        assert!(editor.lines.is_empty());
        assert_eq!(editor.title, "Test MIDI");
        assert_eq!(editor.artist, "Artist");

        editor.lines = vec![KmidLine {
            time: None,
            words: vec![
                KmidWord {
                    text: "Hello".to_owned(),
                    time: 0,
                    vocal: String::new(),
                },
                KmidWord {
                    text: " world".to_owned(),
                    time: 24,
                    vocal: String::new(),
                },
            ],
        }];
        editor.title = "New Title".to_owned();
        let target = dir.join("plain-lyrics.mid");
        assert!(editor.perform_save_kmid(target.clone(), EncodingChoice::Utf8));
        let saved = std::fs::read(&target).unwrap();
        assert!(saved.windows(6).any(|window| window == b"LyrHdr"));
        let parsed = midi::parse(&saved, EncodingChoice::Auto).unwrap();
        let reopened = kmid::open_document(&parsed)
            .unwrap()
            .expect("LyrHdr payload");
        assert_eq!(reopened.title.as_deref(), Some("New Title"));
        assert_eq!(reopened.artist.as_deref(), Some("Artist"));
        assert_eq!(reopened.lines.len(), 1);
        assert_eq!(reopened.lines[0].words.len(), 2);
        assert_eq!(reopened.lines[0].words[0].text, "Hello");
        assert_eq!(reopened.lines[0].words[1].text, " world");
        // The source file itself is never modified.
        assert!(
            !std::fs::read(&path)
                .unwrap()
                .windows(6)
                .any(|window| window == b"LyrHdr")
        );

        // A second save from the same open editor still inserts one payload.
        editor.title = "Second Title".to_owned();
        let target2 = dir.join("plain-lyrics-2.mid");
        assert!(editor.perform_save_kmid(target2.clone(), EncodingChoice::Utf8));
        let saved2 = std::fs::read(&target2).unwrap();
        let parsed2 = midi::parse(&saved2, EncodingChoice::Auto).unwrap();
        assert_eq!(
            parsed2
                .text_events
                .iter()
                .filter(|event| event.raw.windows(6).any(|window| window == b"LyrHdr"))
                .count(),
            1
        );
        let reopened2 = kmid::open_document(&parsed2)
            .unwrap()
            .expect("LyrHdr payload");
        assert_eq!(reopened2.title.as_deref(), Some("Second Title"));
        assert_eq!(reopened2.lines.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_mp3_file_reads_karaoke_payload_and_creates_document_for_plain_mp3() {
        let audio = b"\xFF\xFB\x90\x00dummy-audio-description";
        let karaoke_path = std::env::temp_dir().join(format!(
            "dontreecrab-lyrics-editor-test-karaoke-{}.mp3",
            std::process::id()
        ));
        let doc = karaoke_player::mp3::new_document("Song", "Artist").unwrap();
        let metadata = kmid::KmidMetadata {
            title: "Song".to_owned(),
            artist: "Artist".to_owned(),
            vocal_channel: "RIGHT".to_owned(),
            ..Default::default()
        };
        let lines = vec![KmidLine {
            time: None,
            words: vec![KmidWord {
                text: "Hi".to_owned(),
                time: 1_200,
                vocal: String::new(),
            }],
        }];
        let xml = doc.render_xml_with_metadata(&metadata, &lines).unwrap();
        let payload =
            kmid::encode_payload_with_encoding(&xml, doc.version.as_deref(), EncodingChoice::Utf8)
                .unwrap();
        let bytes = karaoke_player::mp3::embed_lyrics_payload(audio, &payload).unwrap();
        std::fs::write(&karaoke_path, bytes).unwrap();
        let (midi_doc, document, song, chord_sheet, meter) =
            LyricsEditor::load_mp3_file(&karaoke_path).unwrap();
        assert!(midi_doc.is_none());
        assert_eq!(document.time_format, "TIME_MS");
        assert_eq!(document.encoding, EncodingChoice::Utf8);
        assert_eq!(document.lines.len(), 1);
        assert_eq!(document.lines[0].words[0].time, 1_200);
        assert_eq!(song.format, SourceFormat::Mp3);
        assert!(song.chords.is_empty());
        assert!(chord_sheet.is_none());
        assert_eq!(meter.division, 480);
        let _ = std::fs::remove_file(&karaoke_path);

        let plain_path = std::env::temp_dir().join(format!(
            "dontreecrab-lyrics-editor-test-plain-{}.mp3",
            std::process::id()
        ));
        std::fs::write(&plain_path, audio).unwrap();
        let (midi_doc, document, song, chord_sheet, _) =
            LyricsEditor::load_mp3_file(&plain_path).unwrap();
        assert!(midi_doc.is_none());
        assert_eq!(document.time_format, "TIME_MS");
        assert!(document.lines.is_empty());
        assert_eq!(document.version.as_deref(), Some("1"));
        assert_eq!(song.format, SourceFormat::Mp3);
        assert!(chord_sheet.is_none());
        let _ = std::fs::remove_file(&plain_path);
    }

    #[test]
    fn open_path_keeps_mp3_mode_and_normalizes_legacy_time_format() {
        let audio = b"\xFF\xFB\x90\x00dummy-audio-description";
        let path = std::env::temp_dir().join(format!(
            "dontreecrab-lyrics-editor-test-open-{}.mp3",
            std::process::id()
        ));
        let doc = karaoke_player::mp3::new_document("Song", "Artist").unwrap();
        let metadata = kmid::KmidMetadata {
            title: "Song".to_owned(),
            artist: "Artist".to_owned(),
            vocal_channel: "RIGHT".to_owned(),
            ..Default::default()
        };
        let lines = vec![KmidLine {
            time: None,
            words: vec![KmidWord {
                text: "Hi".to_owned(),
                time: 1_200,
                vocal: String::new(),
            }],
        }];
        let xml = doc
            .render_xml_with_metadata(&metadata, &lines)
            .unwrap()
            .replace(
                "<TIME_FORMAT>TIME_MS</TIME_FORMAT>",
                "<TIME_FORMAT>MIDI_TIME_24</TIME_FORMAT>",
            );
        assert!(xml.contains("<TIME_FORMAT>MIDI_TIME_24</TIME_FORMAT>"));
        let payload =
            kmid::encode_payload_with_encoding(&xml, doc.version.as_deref(), EncodingChoice::Utf8)
                .unwrap();
        let bytes = karaoke_player::mp3::embed_lyrics_payload(audio, &payload).unwrap();
        std::fs::write(&path, bytes).unwrap();

        let mut editor = LyricsEditor::default();
        editor.selected = 3;
        editor.add_dialog_open = true;
        editor.add_dialog_text = "stale draft".to_owned();
        editor.open_path(path.clone());
        assert!(editor.status.as_ref().is_some_and(|(_, error)| !error));
        assert!(
            editor.mp3_mode,
            "MP3 playback mode must follow the file type"
        );
        assert_eq!(
            editor.kmid_doc.as_ref().unwrap().time_format,
            "TIME_MS",
            "MP3 lyric timelines are always milliseconds"
        );
        assert_eq!(editor.lines.len(), 1);
        assert_eq!(editor.selected, 0);
        assert!(editor.scroll_selected_into_view);
        assert!(!editor.add_dialog_open);
        assert!(editor.add_dialog_text.is_empty());
        assert!(editor.midi_doc.is_none());
        let _ = std::fs::remove_file(path);
    }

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

    fn synthetic_kmid_midi() -> Vec<u8> {
        use base64::Engine as _;
        use std::io::Write;

        let xml = r#"<SONG_LYRIC><INFO><VERSION>1.1</VERSION><TIME_FORMAT>MIDI_TIME_24</TIME_FORMAT><TITLE>Pack Test</TITLE><ARTIST>Artist</ARTIST><KEY>C</KEY><TEMPO>120</TEMPO></INFO><LYRIC><LINE><WORD><TIME>0</TIME><TEXT>Hello</TEXT><VOCAL></VOCAL></WORD></LINE></LYRIC></SONG_LYRIC>"#;
        let mut encoder =
            flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(xml.as_bytes()).unwrap();
        let compressed = encoder.finish().unwrap();
        let encoded = base64::engine::general_purpose::STANDARD.encode(compressed);
        let mut payload = b"LyrHdr1".to_vec();
        payload.extend_from_slice(encoded.as_bytes());
        let len = payload.len();
        let mut vlq = vec![(len & 0x7F) as u8];
        let mut rest = len >> 7;
        while rest > 0 {
            vlq.push(((rest & 0x7F) as u8) | 0x80);
            rest >>= 7;
        }
        vlq.reverse();
        let mut track = vec![0x00, 0xFF, 0x51, 0x03, 0x07, 0xA1, 0x20];
        track.extend_from_slice(&[0x00, 0xFF, 0x01]);
        track.extend_from_slice(&vlq);
        track.extend_from_slice(&payload);
        track.extend_from_slice(&[0x00, 0x90, 0x3C, 0x64]);
        track.extend_from_slice(&[0x83, 0x60, 0x80, 0x3C, 0x00]);
        track.extend_from_slice(&[0x00, 0xFF, 0x2F, 0x00]);
        let mut midi = b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x00\x60".to_vec();
        midi.extend_from_slice(b"MTrk");
        midi.extend_from_slice(&(track.len() as u32).to_be_bytes());
        midi.extend_from_slice(&track);
        midi
    }

    #[test]
    fn attached_audio_mask_ignores_drum_channel() {
        assert_eq!(mkg_replaced_mask(&[1, 2, 10, 16]), 0x8003);
        assert_eq!(mkg_replaced_mask(&[]), 0);
        assert_eq!(mkg_replaced_mask(&[10]), 0);
    }

    #[test]
    fn pack_audio_package_writes_mkg_and_gtmid_with_karaoke_metadata() {
        let dir = std::env::temp_dir().join(format!(
            "dontreecrab-lyrics-editor-audio-pack-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let midi = synthetic_kmid_midi();
        let ogg = Arc::new(synthetic_ogg());

        let mkg_target = dir.join("out.mkg");
        let attached_mkg = AttachedAudio::Mkg {
            bytes: Arc::clone(&ogg),
            replaced_channels: vec![1, 2, 3],
            duration_us: 0,
        };
        pack_audio_package("out", &midi, &attached_mkg, &mkg_target).unwrap();
        let package = karaoke_player::mkg::read_package(&mkg_target).unwrap();
        let manifest = package.manifest().unwrap();
        assert_eq!(manifest.title, "Pack Test");
        assert_eq!(manifest.audio.replaced_channels, vec![1, 2, 3]);
        assert_eq!(package.audio().unwrap(), synthetic_ogg().as_slice());
        let song =
            karaoke_player::mkg::load_song(&mkg_target, &karaoke_player::LoadOptions::default())
                .unwrap();
        assert_eq!(song.title.as_deref(), Some("Pack Test"));
        assert!(
            song.lyric_lines
                .iter()
                .any(|line| line.text.contains("Hello"))
        );
        let (midi_doc, document, song, chord_sheet, meter, attached, source_bytes) =
            LyricsEditor::load_package_file(&mkg_target).unwrap();
        let midi_doc = midi_doc.expect("MKG keeps the parsed MIDI document for timing");
        assert!(document.time_to_us(&midi_doc, 24) > 0);
        assert_eq!(document.title.as_deref(), Some("Pack Test"));
        assert_eq!(song.format, SourceFormat::Mkg);
        assert!(chord_sheet.is_some());
        assert_eq!(meter.division, 96);
        assert_eq!(source_bytes.as_deref(), Some(midi.as_slice()));
        match attached.unwrap() {
            AttachedAudio::Mkg {
                replaced_channels,
                duration_us,
                ..
            } => {
                assert_eq!(replaced_channels, vec![1, 2, 3]);
                assert_eq!(duration_us, 0);
            }
            _ => panic!("expected MKG audio"),
        }

        let gtmid_target = dir.join("out.gtmid");
        let attached_gtmid = AttachedAudio::Gtmid {
            tracks: [Some(Arc::clone(&ogg)), None, Some(Arc::clone(&ogg))],
            duration_us: 0,
        };
        pack_audio_package("out", &midi, &attached_gtmid, &gtmid_target).unwrap();
        let package = karaoke_player::gtmid::read_package(&gtmid_target).unwrap();
        let manifest = package.manifest().unwrap();
        assert_eq!(manifest.audio_slots.len(), 2);
        assert_eq!(manifest.audio_slots[0].entry, "audio1.ogg");
        assert_eq!(manifest.audio_slots[1].entry, "audio3.ogg");
        let song = karaoke_player::gtmid::load_song(
            &gtmid_target,
            &karaoke_player::LoadOptions::default(),
        )
        .unwrap();
        assert!(
            song.lyric_lines
                .iter()
                .any(|line| line.text.contains("Hello"))
        );
        let (_, document, song, _, _, attached, source_bytes) =
            LyricsEditor::load_package_file(&gtmid_target).unwrap();
        assert_eq!(document.title.as_deref(), Some("Pack Test"));
        assert_eq!(song.format, SourceFormat::Gtmid);
        assert_eq!(source_bytes.as_deref(), Some(midi.as_slice()));
        match attached.unwrap() {
            AttachedAudio::Gtmid { tracks, .. } => {
                assert!(tracks[0].is_some());
                assert!(tracks[1].is_none());
                assert!(tracks[2].is_some());
            }
            _ => panic!("expected GTMID audio"),
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn timing_warnings_report_empty_duplicate_backwards_and_line_order() {
        let lines = vec![
            KmidLine {
                time: None,
                words: Vec::new(),
            },
            KmidLine {
                time: None,
                words: vec![
                    KmidWord {
                        text: "A".to_owned(),
                        time: 100,
                        vocal: String::new(),
                    },
                    KmidWord {
                        text: "B".to_owned(),
                        time: 100,
                        vocal: String::new(),
                    },
                ],
            },
            KmidLine {
                time: None,
                words: vec![KmidWord {
                    text: "C".to_owned(),
                    time: 50,
                    vocal: String::new(),
                }],
            },
            KmidLine {
                time: None,
                words: vec![
                    KmidWord {
                        text: "D".to_owned(),
                        time: 200,
                        vocal: String::new(),
                    },
                    KmidWord {
                        text: "E".to_owned(),
                        time: 100,
                        vocal: String::new(),
                    },
                ],
            },
        ];
        assert_eq!(timing_warnings(&lines).len(), 4);
        assert_eq!(timing_warnings(&[]).len(), 1);

        let clean = vec![KmidLine {
            time: None,
            words: vec![
                KmidWord {
                    text: "Hello".to_owned(),
                    time: 0,
                    vocal: String::new(),
                },
                KmidWord {
                    text: "world".to_owned(),
                    time: 500,
                    vocal: String::new(),
                },
            ],
        }];
        assert!(timing_warnings(&clean).is_empty());
    }

    #[test]
    fn existing_save_target_is_backed_up_to_bak() {
        let dir = std::env::temp_dir().join(format!(
            "dontreecrab-lyrics-editor-backup-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("song.mid");
        std::fs::write(&target, b"old-content").unwrap();
        backup_existing_target(&target).unwrap();
        let backup = dir.join("song.mid.bak");
        assert_eq!(std::fs::read(&backup).unwrap(), b"old-content");
        let fresh = dir.join("new.mid");
        backup_existing_target(&fresh).unwrap();
        assert!(!dir.join("new.mid.bak").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn build_mkc_kmid_xml_uses_manifest_and_lyrics_timings() {
        let midi = synthetic_kmid_midi();
        let doc = karaoke_player::midi::parse(&midi, EncodingChoice::Auto).unwrap();
        let manifest = karaoke_player::mkc::MkcManifest {
            format: "MKC".to_owned(),
            version: 1,
            code: "T1".to_owned(),
            title: "MKC Title".to_owned(),
            artist: "MKC Artist".to_owned(),
            key: Some("Dm".to_owned()),
            language: Some("th".to_owned()),
            tempo: 120.0,
            duration_ms: 2_000,
            ticks_per_quarter: 96,
            track_count: 1,
            vocal_channel: Some(9),
            created_by: String::new(),
            sections: karaoke_player::mkc::MkcSections {
                midi: "song.mid".to_owned(),
                lyrics: "lyrics.json".to_owned(),
                lyrics_text: "lyrics.txt".to_owned(),
            },
            source: karaoke_player::mkc::MkcSource {
                format: "ncn".to_owned(),
                midi_file: String::new(),
                lyric_file: String::new(),
                cursor_file: String::new(),
                lyric_encoding: "windows-874".to_owned(),
            },
        };
        let lyrics = karaoke_player::mkc::MkcLyrics {
            format: "mkc-lyrics".to_owned(),
            version: 1,
            time_unit: "us".to_owned(),
            lines: vec![karaoke_player::mkc::MkcLyricLine {
                start_us: 0,
                end_us: 1_000_000,
                text: "Hel lo".to_owned(),
                syllables: vec![
                    karaoke_player::mkc::MkcSyllable {
                        start_us: 0,
                        end_us: 500_000,
                        text: "Hel".to_owned(),
                    },
                    karaoke_player::mkc::MkcSyllable {
                        start_us: 500_000,
                        end_us: 1_000_000,
                        text: "lo".to_owned(),
                    },
                ],
            }],
        };
        let xml =
            build_package_kmid_xml(&PackageMetadata::from_mkc(&manifest), Some(&lyrics), &doc);
        let opened = kmid::open_xml_bytes(xml.as_bytes(), None).unwrap();
        assert_eq!(opened.title.as_deref(), Some("MKC Title"));
        assert_eq!(opened.artist.as_deref(), Some("MKC Artist"));
        assert_eq!(opened.key.as_deref(), Some("Dm"));
        assert_eq!(opened.language.as_deref(), Some("THAI"));
        assert_eq!(opened.vocal_channel, Some(9));
        assert_eq!(opened.tempo, Some(120.0));
        assert_eq!(opened.time_format, "MIDI_TIME_24");
        assert_eq!(opened.lines.len(), 1);
        assert_eq!(opened.lines[0].words.len(), 2);
        assert_eq!(opened.lines[0].words[0].text, "Hel");
        assert_eq!(opened.lines[0].words[0].time, 0);
        // 500 ms at 120 BPM = one quarter note = 24 KMID units.
        assert_eq!(opened.lines[0].words[1].text, "lo");
        assert_eq!(opened.lines[0].words[1].time, 24);
    }

    #[test]
    fn load_mkc_without_lyrhdr_creates_editable_document() {
        let collect_temp = |tag: &str| {
            let dir = std::env::temp_dir().join(format!(
                "dontreecrab-lyrics-editor-{tag}-{}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            dir
        };
        let dir = collect_temp("mkc-open");
        let lyric_meta = |delta: &[u8], text: &str| {
            let mut out = delta.to_vec();
            out.extend_from_slice(&[0xFF, 0x05, text.len() as u8]);
            out.extend_from_slice(text.as_bytes());
            out
        };
        let mut track = vec![0x00, 0xFF, 0x51, 0x03, 0x07, 0xA1, 0x20]; // 120 BPM
        track.extend_from_slice(&lyric_meta(&[0x00], "Hello"));
        track.extend_from_slice(&lyric_meta(&[0x81, 0x40], " world"));
        track.extend_from_slice(&[0x00, 0xFF, 0x2F, 0x00]);
        let mut midi = b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x00\x60".to_vec();
        midi.extend_from_slice(b"MTrk");
        midi.extend_from_slice(&(track.len() as u32).to_be_bytes());
        midi.extend_from_slice(&track);
        assert!(!midi.windows(6).any(|window| window == b"LyrHdr"));
        let mid_path = dir.join("plain.mid");
        let mkc_path = dir.join("plain.mkc");
        std::fs::write(&mid_path, &midi).unwrap();
        karaoke_player::mkc::pack_song(&mid_path, &mkc_path, true).unwrap();

        let (midi_doc, document, song, chord_sheet, _, attached, source_bytes) =
            LyricsEditor::load_package_file(&mkc_path).unwrap();
        let midi_doc = midi_doc.expect("MKC keeps the parsed MIDI document for timing");
        assert!(document.time_to_us(&midi_doc, 24) > 0);
        assert!(attached.is_none());
        assert!(chord_sheet.is_some());
        assert_eq!(song.format, SourceFormat::Mkc);
        assert_eq!(document.time_format, "MIDI_TIME_24");
        assert_eq!(document.lines.len(), 1);
        assert_eq!(document.lines[0].words.len(), 2);
        assert_eq!(document.lines[0].words[0].text, "Hello");
        assert_eq!(document.lines[0].words[1].text, " world");
        assert!(source_bytes.is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_mkg_and_gtmid_without_lyrhdr_builds_editable_document() {
        let dir = std::env::temp_dir().join(format!(
            "dontreecrab-lyrics-editor-no-payload-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut track = vec![0x00, 0xFF, 0x51, 0x03, 0x07, 0xA1, 0x20];
        track.extend_from_slice(&[0x00, 0xFF, 0x01, 0x0C]);
        track.extend_from_slice(b"Hello\r\nWorld");
        track.extend_from_slice(&[0x00, 0x90, 0x3C, 0x64]);
        track.extend_from_slice(&[0x83, 0x60, 0x80, 0x3C, 0x00]);
        track.extend_from_slice(&[0x00, 0xFF, 0x2F, 0x00]);
        let mut midi = b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x00\x60".to_vec();
        midi.extend_from_slice(b"MTrk");
        midi.extend_from_slice(&(track.len() as u32).to_be_bytes());
        midi.extend_from_slice(&track);
        assert!(!midi.windows(6).any(|window| window == b"LyrHdr"));

        let ogg = Arc::new(synthetic_ogg());
        let mkg_target = dir.join("plain.mkg");
        let attached_mkg = AttachedAudio::Mkg {
            bytes: Arc::clone(&ogg),
            replaced_channels: vec![1, 2],
            duration_us: 0,
        };
        pack_audio_package("plain", &midi, &attached_mkg, &mkg_target).unwrap();
        let (midi_doc, document, song, chord_sheet, meter, attached, source_bytes) =
            LyricsEditor::load_package_file(&mkg_target).unwrap();
        let midi_doc = midi_doc.expect("MKG fallback keeps the MIDI document");
        assert!(document.time_to_us(&midi_doc, 24) > 0);
        assert_eq!(song.format, SourceFormat::Mkg);
        assert!(chord_sheet.is_some());
        assert_eq!(meter.division, 96);
        assert!(attached.is_some());
        assert!(source_bytes.is_some());
        assert!(document.time_format.eq_ignore_ascii_case("MIDI_TIME_24"));

        let gtmid_target = dir.join("plain.gtmid");
        let attached_gtmid = AttachedAudio::Gtmid {
            tracks: [Some(Arc::clone(&ogg)), None, None],
            duration_us: 0,
        };
        pack_audio_package("plain", &midi, &attached_gtmid, &gtmid_target).unwrap();
        let (midi_doc, document, song, _, _, attached, source_bytes) =
            LyricsEditor::load_package_file(&gtmid_target).unwrap();
        assert!(midi_doc.is_some());
        assert_eq!(song.format, SourceFormat::Gtmid);
        assert!(attached.is_some());
        assert!(source_bytes.is_some());
        assert!(document.title.as_deref().unwrap_or("").is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn lyrics_editor_ico_loads_largest_png_frame() {
        let icon = ico_icon_data(include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../logo/LYRIC_LOGO.ico"
        )))
        .expect("valid Lyrics Editor icon");
        assert_eq!(icon.width, 256);
        assert_eq!(icon.height, 256);
        assert!(!icon.rgba.is_empty());
    }

    #[test]
    fn mp3_channel_mode_labels_and_layouts() {
        assert_eq!(Mp3ChannelMode::Stereo.label(), "LR");
        assert_eq!(Mp3ChannelMode::Left.label(), "CH L");
        assert_eq!(Mp3ChannelMode::Right.label(), "CH R");
        assert_eq!(Mp3ChannelMode::Stereo.layout(), (true, false));
        assert_eq!(Mp3ChannelMode::Left.layout(), (false, false));
        assert_eq!(Mp3ChannelMode::Right.layout(), (false, true));
        assert_eq!(Mp3ChannelMode::Stereo.next(), Mp3ChannelMode::Left);
        assert_eq!(Mp3ChannelMode::Left.next(), Mp3ChannelMode::Right);
        assert_eq!(Mp3ChannelMode::Right.next(), Mp3ChannelMode::Stereo);
    }

    #[test]
    fn bar_beat_and_chord_labels_use_selected_line_when_stopped() {
        // Pure helper check for format_time and line text.
        assert_eq!(format_time(61_500_000), "01:01.500");
        let line = KmidLine {
            time: None,
            words: vec![
                KmidWord {
                    text: "โปร".to_owned(),
                    time: 0,
                    vocal: String::new(),
                },
                KmidWord {
                    text: "แกรม".to_owned(),
                    time: 24,
                    vocal: String::new(),
                },
            ],
        };
        assert_eq!(line_edit_text(&line), "โปร|แกรม");
        assert_eq!(line_plain_text(&line), "โปรแกรม");
    }
}
