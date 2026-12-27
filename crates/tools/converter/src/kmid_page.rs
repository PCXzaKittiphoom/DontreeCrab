//! KMID / MIDI info page: view KMID XML metadata and general MIDI metadata.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use eframe::egui::{self, RichText};
use karaoke_player::EventKind;
use karaoke_player::i18n::{tr, tr_args};
use karaoke_player::kmid::{self, KmidInspection};
use karaoke_player::midi;
use karaoke_player::model::MetaTextKind;
use karaoke_player::mp3;
use karaoke_player::mp4::{self, Mp4Metadata};
use karaoke_player::text::{EncodingChoice, decode};
use serde::Serialize;

use crate::theme::{self, Palette};

#[derive(Debug, Clone, Serialize)]
struct TextRow {
    tick: u64,
    at_us: u64,
    track: usize,
    kind: &'static str,
    text: String,
}

#[derive(Debug, Clone)]
struct Mp3Report {
    duration_us: u64,
    title: Option<String>,
    artist: Option<String>,
    audio: String,
}

#[derive(Debug, Clone)]
struct Mp4Report {
    metadata: Mp4Metadata,
    duration_us: u64,
    audio_tracks: usize,
    video_tracks: usize,
    has_video: bool,
}

#[derive(Debug, Clone)]
struct LoadedReport {
    path: PathBuf,
    file_size: u64,
    smf_format: Option<u16>,
    kmid: Option<KmidInspection>,
    ticks_per_quarter: u16,
    track_count: usize,
    max_tick: u64,
    duration_us: u64,
    bpm: f64,
    tempo_changes: usize,
    time_signatures: Vec<(u8, u8)>,
    note_on_count: usize,
    control_change_count: usize,
    event_count: usize,
    text_event_count: usize,
    chords: usize,
    channels: Vec<u8>,
    programs: Vec<(u8, u8)>,
    text_rows: Vec<TextRow>,
    mp3: Option<Mp3Report>,
    mp4: Option<Mp4Report>,
}

#[derive(Clone, Copy)]
enum Action {
    CopyJson,
    SaveJson,
    CopyXml,
    SaveXml,
    CopyLyrics,
    SaveLyrics,
}

impl LoadedReport {
    fn load(path: &Path) -> Result<Self, String> {
        let extension = path
            .extension()
            .map(|extension| extension.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        if extension == "mp3" {
            return Self::load_mp3(path);
        }
        if extension == "mp4" {
            return Self::load_mp4(path);
        }
        let bytes =
            std::fs::read(path).map_err(|error| format!("reading {}: {error}", path.display()))?;
        let repaired = midi::repair_altered_header(&bytes);
        let source = repaired.as_deref().unwrap_or(&bytes);
        let smf_format = if source.len() >= 10 && &source[..4] == b"MThd" {
            Some(u16::from_be_bytes([source[8], source[9]]))
        } else {
            None
        };
        let doc =
            midi::parse(&bytes, EncodingChoice::Auto).map_err(|error| format!("{error:#}"))?;
        let kmid = kmid::inspect(&doc).map_err(|error| format!("{error:#}"))?;

        let mut channels = BTreeSet::new();
        let mut programs = BTreeSet::new();
        let mut note_on_count = 0usize;
        let mut control_change_count = 0usize;
        for event in &doc.events {
            match &event.kind {
                EventKind::NoteOn { channel, .. } => {
                    note_on_count += 1;
                    channels.insert(channel + 1);
                }
                EventKind::NoteOff { channel, .. } => {
                    channels.insert(channel + 1);
                }
                EventKind::ControlChange { channel, .. } => {
                    control_change_count += 1;
                    channels.insert(channel + 1);
                }
                EventKind::ProgramChange { channel, program } => {
                    channels.insert(channel + 1);
                    programs.insert((channel + 1, program + 1));
                }
                EventKind::PitchBend { channel, .. }
                | EventKind::ChannelPressure { channel, .. }
                | EventKind::KeyPressure { channel, .. } => {
                    channels.insert(channel + 1);
                }
                _ => {}
            }
        }

        let text_rows = doc
            .text_events
            .iter()
            .map(|event| {
                let preview = if event.raw.windows(6).any(|window| window == b"LyrHdr") {
                    format!("KMID LyrHdr payload ({} bytes)", event.raw.len())
                } else {
                    let text = decode(&event.raw, EncodingChoice::Auto);
                    let text = text.replace(['\r', '\n'], " ");
                    truncate_chars(text.trim(), 96)
                };
                TextRow {
                    tick: event.tick,
                    at_us: event.at_us,
                    track: event.track as usize + 1,
                    kind: text_kind_label(event.kind),
                    text: preview,
                }
            })
            .collect();

        let time_signatures = doc
            .time_signatures
            .iter()
            .map(|change| (change.numerator, change.denominator))
            .collect();
        let chords = karaoke_player::chords::extract(&doc, EncodingChoice::Auto).len();

        Ok(Self {
            path: path.to_path_buf(),
            file_size: bytes.len() as u64,
            smf_format,
            kmid,
            ticks_per_quarter: doc.ticks_per_quarter,
            track_count: doc.track_count,
            max_tick: doc.max_tick,
            duration_us: doc.duration_us,
            bpm: doc.bpm(),
            tempo_changes: doc.tempo_map.segments.len(),
            time_signatures,
            note_on_count,
            control_change_count,
            event_count: doc.events.len(),
            text_event_count: doc.text_events.len(),
            chords,
            channels: channels.into_iter().collect(),
            programs: programs.into_iter().collect(),
            text_rows,
            mp3: None,
            mp4: None,
        })
    }

    fn load_mp3(path: &Path) -> Result<Self, String> {
        let bytes =
            std::fs::read(path).map_err(|error| format!("reading {}: {error}", path.display()))?;
        let song = mp3::load_song(path).map_err(|error| format!("{error:#}"))?;
        let document = mp3::open_document(path).map_err(|error| format!("{error:#}"))?;
        let kmid = document
            .as_ref()
            .map(|document| kmid::inspect_document(document, 1_000.0));
        let audio = song
            .info
            .first()
            .cloned()
            .unwrap_or_else(|| "MP3".to_owned());
        Ok(Self {
            path: path.to_path_buf(),
            file_size: bytes.len() as u64,
            smf_format: None,
            kmid,
            ticks_per_quarter: 0,
            track_count: 0,
            max_tick: 0,
            duration_us: song.duration_us,
            bpm: 0.0,
            tempo_changes: 0,
            time_signatures: Vec::new(),
            note_on_count: 0,
            control_change_count: 0,
            event_count: 0,
            text_event_count: 0,
            chords: 0,
            channels: Vec::new(),
            programs: Vec::new(),
            text_rows: Vec::new(),
            mp3: Some(Mp3Report {
                duration_us: song.duration_us,
                title: song.title.clone(),
                artist: song.artist.clone(),
                audio,
            }),
            mp4: None,
        })
    }

    fn load_mp4(path: &Path) -> Result<Self, String> {
        let bytes =
            std::fs::read(path).map_err(|error| format!("reading {}: {error}", path.display()))?;
        let info = mp4::read_info(&bytes).map_err(|error| format!("{error:#}"))?;
        Ok(Self {
            path: path.to_path_buf(),
            file_size: bytes.len() as u64,
            smf_format: None,
            kmid: None,
            ticks_per_quarter: 0,
            track_count: 0,
            max_tick: 0,
            duration_us: info.duration_us,
            bpm: 0.0,
            tempo_changes: 0,
            time_signatures: Vec::new(),
            note_on_count: 0,
            control_change_count: 0,
            event_count: 0,
            text_event_count: 0,
            chords: 0,
            channels: Vec::new(),
            programs: Vec::new(),
            text_rows: Vec::new(),
            mp3: None,
            mp4: Some(Mp4Report {
                metadata: info.metadata,
                duration_us: info.duration_us,
                audio_tracks: info.audio_tracks,
                video_tracks: info.video_tracks,
                has_video: info.has_video,
            }),
        })
    }

    fn is_kmid(&self) -> bool {
        self.kmid.is_some()
    }

    fn detected_format(&self) -> &'static str {
        if self.mp3.is_some() {
            "MP3"
        } else if self.mp4.is_some() {
            "MP4"
        } else if self.is_kmid() {
            "KMID"
        } else {
            "MIDI"
        }
    }

    fn to_json(&self) -> String {
        let mut value = serde_json::json!({
            "file": self.path.display().to_string(),
            "file_name": self
                .path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default(),
            "file_size": self.file_size,
            "detected_format": self.detected_format(),
        });
        if let Some(mp3) = &self.mp3 {
            value["mp3"] = serde_json::json!({
                "duration_us": mp3.duration_us,
                "title": mp3.title,
                "artist": mp3.artist,
                "audio": mp3.audio,
                "has_kmid_payload": self.kmid.is_some(),
            });
        } else if let Some(mp4) = &self.mp4 {
            value["mp4"] = serde_json::json!({
                "duration_us": mp4.duration_us,
                "audio_tracks": mp4.audio_tracks,
                "video_tracks": mp4.video_tracks,
                "has_video": mp4.has_video,
                "metadata": mp4.metadata,
            });
        } else {
            value["smf_format"] = serde_json::json!(self.smf_format);
            value["midi"] = serde_json::json!({
                "ticks_per_quarter": self.ticks_per_quarter,
                "track_count": self.track_count,
                "max_tick": self.max_tick,
                "duration_us": self.duration_us,
                "bpm": self.bpm,
                "tempo_changes": self.tempo_changes,
                "time_signatures": self
                    .time_signatures
                    .iter()
                    .map(|(numerator, denominator)| format!("{numerator}/{denominator}"))
                    .collect::<Vec<_>>(),
                "note_on_count": self.note_on_count,
                "control_change_count": self.control_change_count,
                "event_count": self.event_count,
                "text_event_count": self.text_event_count,
                "chord_symbol_count": self.chords,
                "channels_1_based": self.channels,
                "programs_1_based": self
                    .programs
                    .iter()
                    .map(|(channel, program)| serde_json::json!({
                        "channel": channel,
                        "program": program,
                    }))
                    .collect::<Vec<_>>(),
                "text_events": self.text_rows,
            });
        }
        value["kmid"] = serde_json::json!(self.kmid);
        serde_json::to_string_pretty(&value).unwrap_or_default()
    }

    fn lyrics_text(&self) -> Option<String> {
        let info = self.kmid.as_ref()?;
        if info.lyric_lines.is_empty() {
            return None;
        }
        let mut text = info.lyric_lines.join("\n");
        text.push('\n');
        Some(text)
    }
}

impl KmidWindow {
    fn reset(&mut self) {
        self.path = None;
        self.report = None;
        self.error = None;
        self.status = None;
    }
}

pub struct KmidWindow {
    path: Option<PathBuf>,
    report: Option<LoadedReport>,
    error: Option<String>,
    status: Option<(String, bool)>,
}

impl Default for KmidWindow {
    fn default() -> Self {
        Self {
            path: None,
            report: None,
            error: None,
            status: None,
        }
    }
}

impl KmidWindow {
    pub fn set_source(&mut self, path: PathBuf) {
        self.path = Some(path.clone());
        self.status = None;
        match LoadedReport::load(&path) {
            Ok(report) => {
                self.report = Some(report);
                self.error = None;
            }
            Err(error) => {
                self.report = None;
                self.error = Some(error);
            }
        }
    }

    /// True when a file has been opened or an error/result is displayed.
    pub fn can_reset(&self) -> bool {
        self.path.is_some() || self.report.is_some() || self.error.is_some()
    }

    pub fn reset_defaults(&mut self) {
        self.reset();
    }

    fn open_dialog(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter(
                &tr("MIDI / KMID / MP3 / MP4"),
                &["mid", "midi", "kmid", "mp3", "mp4"],
            )
            .pick_file()
        {
            self.set_source(path);
        }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui) {
        let p = &theme::PURPLE;
        theme::apply_theme(ui, p);
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing = egui::vec2(8.0, 0.0);

        theme::page_header(
            ui,
            p,
            "KMID",
            &tr("KMID Info"),
            &tr("Inspect KMID lyric metadata and general MIDI, MP3 and MP4 file information."),
        );
        ui.add_space(8.0);

        let mut open_requested = false;
        theme::card(ui, p, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.add_sized(
                    [72.0, theme::PATH_HEIGHT],
                    egui::Label::new(RichText::new(tr("Source")).size(11.5).color(p.muted)),
                );
                let text = self
                    .path
                    .as_ref()
                    .map(|path| path.display().to_string())
                    .unwrap_or_else(|| tr("No file selected"));
                let width = (ui.available_width() - 140.0 - 8.0).max(80.0);
                let response = theme::path_box(ui, p, width, &text, self.path.is_none());
                if self.path.is_some() {
                    response.on_hover_text(&text);
                }
                if theme::dark_button(
                    ui,
                    p,
                    &tr("Open file…"),
                    egui::vec2(140.0, theme::PATH_HEIGHT),
                )
                .clicked()
                {
                    open_requested = true;
                }
            });
        });
        ui.add_space(8.0);

        if let Some(error) = &self.error {
            theme::card(ui, p, |ui| {
                ui.label(
                    RichText::new(tr_args(
                        "Could not read file: {}",
                        &[error as &dyn std::fmt::Display],
                    ))
                    .size(11.5)
                    .color(p.error),
                );
            });
            ui.add_space(8.0);
        }

        let mut action: Option<Action> = None;
        if self.report.is_some() {
            self.report_ui(ui, &mut action, p);
        } else if self.error.is_none() {
            theme::card(ui, p, |ui| {
                theme::section_note(
                    ui,
                    p,
                    &tr("Open a .mid, .midi, .kmid, .mp3 or .mp4 file to inspect its metadata."),
                );
            });
        }

        if open_requested {
            self.open_dialog();
        }
        if let Some(action) = action {
            self.perform(ui.ctx(), action);
        }
    }

    fn report_ui(&self, ui: &mut egui::Ui, action: &mut Option<Action>, p: &Palette) {
        let Some(report) = self.report.as_ref() else {
            return;
        };

        theme::card(ui, p, |ui| {
            theme::section_title(ui, p, &tr("Details"));
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let badge = report.detected_format();
                badge_chip(ui, p, badge, report.is_kmid());
                let name = report
                    .path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| report.path.display().to_string());
                ui.add(
                    egui::Label::new(RichText::new(name).size(13.0).strong().color(p.text))
                        .truncate(),
                );
            });
            ui.add_space(6.0);
            ui.spacing_mut().item_spacing.y = 4.0;
            info_row(
                ui,
                p,
                tr("File size"),
                format!("{} bytes", report.file_size),
            );
            if let Some(mp3) = &report.mp3 {
                info_row(ui, p, tr("Duration"), format_time(mp3.duration_us));
                info_row(ui, p, tr("Audio"), &mp3.audio);
            } else if let Some(mp4) = &report.mp4 {
                info_row(ui, p, tr("Duration"), format_time(mp4.duration_us));
                info_row(ui, p, tr("Audio tracks"), format!("{}", mp4.audio_tracks));
                info_row(ui, p, tr("Video tracks"), format!("{}", mp4.video_tracks));
            } else {
                info_row(
                    ui,
                    p,
                    tr("SMF format"),
                    report
                        .smf_format
                        .map(|format| format!("{format}"))
                        .unwrap_or_else(|| "-".to_owned()),
                );
                info_row(
                    ui,
                    p,
                    tr("PPQN / division"),
                    format!("{}", report.ticks_per_quarter),
                );
                info_row(ui, p, tr("Tracks"), format!("{}", report.track_count));
                info_row(ui, p, tr("Duration"), format_time(report.duration_us));
            }
        });
        ui.add_space(8.0);

        if let Some(info) = &report.kmid {
            theme::card(ui, p, |ui| {
                theme::section_title(ui, p, &tr("KMID metadata"));
                ui.add_space(2.0);
                ui.spacing_mut().item_spacing.y = 4.0;
                info_row(ui, p, tr("Title"), info.title.as_deref().unwrap_or("-"));
                info_row(ui, p, tr("Artist"), info.artist.as_deref().unwrap_or("-"));
                info_row(ui, p, tr("Key"), info.key.as_deref().unwrap_or("-"));
                info_row(
                    ui,
                    p,
                    tr("Language"),
                    info.language.as_deref().unwrap_or("-"),
                );
                info_row(ui, p, tr("Creator"), info.creator.as_deref().unwrap_or("-"));
                info_row(
                    ui,
                    p,
                    tr("Year"),
                    info.year
                        .map(|year| year.to_string())
                        .unwrap_or_else(|| "-".to_owned()),
                );
                info_row(
                    ui,
                    p,
                    tr("Vocal channel"),
                    info.vocal_channel
                        .map(|channel| channel.to_string())
                        .unwrap_or_else(|| "-".to_owned()),
                );
                info_row(ui, p, tr("Time format"), &info.time_format);
                info_row(
                    ui,
                    p,
                    tr("KMID version"),
                    info.version.as_deref().unwrap_or("-"),
                );
                info_row(
                    ui,
                    p,
                    tr("Lyrics summary"),
                    tr_args(
                        "{} line(s), {} word(s)",
                        &[
                            &info.lyric_lines.len() as &dyn std::fmt::Display,
                            &info.lyric_word_count as &dyn std::fmt::Display,
                        ],
                    ),
                );
                info_row(
                    ui,
                    p,
                    tr("First lyric"),
                    info.first_lyric_us
                        .map(format_time)
                        .unwrap_or_else(|| "-".to_owned()),
                );
                info_row(
                    ui,
                    p,
                    tr("Last lyric"),
                    info.last_lyric_us
                        .map(format_time)
                        .unwrap_or_else(|| "-".to_owned()),
                );
                ui.add_space(8.0);
                ui.label(
                    RichText::new(tr("XML INFO fields (raw)"))
                        .size(11.5)
                        .strong()
                        .color(p.text),
                );
                ui.add_space(4.0);
                if info.info_fields.is_empty() {
                    ui.label(
                        RichText::new(tr("No INFO fields"))
                            .size(11.0)
                            .color(p.muted),
                    );
                } else {
                    output_box(ui, p, "kmid_info_fields", 240.0, |ui| {
                        ui.spacing_mut().item_spacing.y = 3.0;
                        for (tag, value) in &info.info_fields {
                            ui.horizontal(|ui| {
                                ui.add_sized(
                                    [180.0, 18.0],
                                    egui::Label::new(
                                        RichText::new(tag).monospace().size(10.5).color(p.accent),
                                    )
                                    .truncate(),
                                );
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(value).monospace().size(10.5).color(p.text),
                                    )
                                    .wrap(),
                                );
                            });
                        }
                    });
                }
            });
            ui.add_space(8.0);
        } else {
            let note = if report.mp3.is_some() {
                "No KMID LyrHdr payload found in this MP3 file. General MP3 metadata is shown below."
            } else if report.mp4.is_some() {
                "MP4 files carry metadata only; no KMID LyrHdr lyric payload is embedded. General MP4 metadata is shown below."
            } else {
                "No KMID LyrHdr payload found in this MIDI file. General MIDI metadata is shown below."
            };
            theme::card(ui, p, |ui| {
                theme::section_note(ui, p, &tr(note));
            });
            ui.add_space(8.0);
        }

        theme::section_title(ui, p, &tr("Copy / save metadata"));
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            if theme::accent_button_auto(ui, p, &tr("Copy JSON"), 28.0).clicked() {
                *action = Some(Action::CopyJson);
            }
            if theme::accent_button_auto(ui, p, &tr("Save JSON…"), 28.0).clicked() {
                *action = Some(Action::SaveJson);
            }
            let has_xml = report.kmid.is_some();
            ui.add_enabled_ui(has_xml, |ui| {
                if theme::accent_button_auto(ui, p, &tr("Copy XML"), 28.0).clicked() {
                    *action = Some(Action::CopyXml);
                }
                if theme::accent_button_auto(ui, p, &tr("Save XML…"), 28.0).clicked() {
                    *action = Some(Action::SaveXml);
                }
            });
            let has_lyrics = report
                .kmid
                .as_ref()
                .is_some_and(|info| !info.lyric_lines.is_empty());
            ui.add_enabled_ui(has_lyrics, |ui| {
                if theme::accent_button_auto(ui, p, &tr("Copy lyrics"), 28.0).clicked() {
                    *action = Some(Action::CopyLyrics);
                }
                if theme::accent_button_auto(ui, p, &tr("Save lyrics…"), 28.0).clicked() {
                    *action = Some(Action::SaveLyrics);
                }
            });
        });
        if let Some((message, error)) = &self.status {
            ui.add_space(6.0);
            ui.label(RichText::new(message).size(11.0).color(if *error {
                p.error
            } else {
                p.success
            }));
        }
        ui.add_space(8.0);

        if let Some(mp3) = &report.mp3 {
            theme::card(ui, p, |ui| {
                theme::section_title(ui, p, &tr("MP3 metadata"));
                ui.add_space(2.0);
                ui.spacing_mut().item_spacing.y = 4.0;
                info_row(ui, p, tr("Title"), mp3.title.as_deref().unwrap_or("-"));
                info_row(ui, p, tr("Artist"), mp3.artist.as_deref().unwrap_or("-"));
                info_row(ui, p, tr("Duration"), format_time(mp3.duration_us));
                info_row(ui, p, tr("Audio"), &mp3.audio);
            });
            ui.add_space(8.0);
        } else if let Some(mp4) = &report.mp4 {
            theme::card(ui, p, |ui| {
                theme::section_title(ui, p, &tr("MP4 metadata"));
                ui.add_space(2.0);
                ui.spacing_mut().item_spacing.y = 4.0;
                let metadata = &mp4.metadata;
                let text = |value: &str| {
                    if value.trim().is_empty() {
                        "-".to_owned()
                    } else {
                        value.trim().to_owned()
                    }
                };
                info_row(ui, p, tr("Title"), text(&metadata.title));
                info_row(ui, p, tr("Artist"), text(&metadata.artist));
                info_row(ui, p, tr("Key"), text(&metadata.key));
                let bpm = if (metadata.bpm - metadata.bpm.round()).abs() < 0.001 {
                    format!("{:.0}", metadata.bpm)
                } else {
                    format!("{:.2}", metadata.bpm)
                };
                info_row(ui, p, "BPM", bpm);
                info_row(ui, p, tr("Language"), text(&metadata.language));
                info_row(
                    ui,
                    p,
                    tr("Year"),
                    metadata
                        .year
                        .map(|year| year.to_string())
                        .unwrap_or_else(|| "-".to_owned()),
                );
                info_row(ui, p, tr("Creator"), text(&metadata.creator));
                info_row(ui, p, tr("Audio mode"), tr(metadata.audio_mode.label()));
            });
            ui.add_space(8.0);
        } else {
            theme::card(ui, p, |ui| {
                theme::section_title(ui, p, &tr("MIDI metadata"));
                ui.add_space(2.0);
                ui.spacing_mut().item_spacing.y = 4.0;
                info_row(
                    ui,
                    p,
                    tr("Initial tempo"),
                    tr_args(
                        "{} BPM ({} changes)",
                        &[
                            &format!("{:.2}", report.bpm) as &dyn std::fmt::Display,
                            &report.tempo_changes as &dyn std::fmt::Display,
                        ],
                    ),
                );
                let time_signature = if report.time_signatures.is_empty() {
                    "4/4".to_owned()
                } else {
                    report
                        .time_signatures
                        .iter()
                        .map(|(numerator, denominator)| format!("{numerator}/{denominator}"))
                        .collect::<Vec<_>>()
                        .join(" -> ")
                };
                info_row(ui, p, tr("Time signature"), time_signature);
                info_row(ui, p, tr("Note-ons"), format!("{}", report.note_on_count));
                info_row(
                    ui,
                    p,
                    tr("Control changes"),
                    format!("{}", report.control_change_count),
                );
                info_row(ui, p, tr("Events"), format!("{}", report.event_count));
                info_row(
                    ui,
                    p,
                    tr("Text events"),
                    format!("{}", report.text_event_count),
                );
                info_row(ui, p, tr("Chord symbols"), format!("{}", report.chords));
                let channels = if report.channels.is_empty() {
                    "-".to_owned()
                } else {
                    report
                        .channels
                        .iter()
                        .map(u8::to_string)
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                info_row(ui, p, tr("Channels"), channels);
                let programs = if report.programs.is_empty() {
                    "-".to_owned()
                } else {
                    report
                        .programs
                        .iter()
                        .map(|(channel, program)| format!("ch {channel}: {program}"))
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                info_row(ui, p, tr("Programs"), programs);
                info_row(ui, p, tr("Max tick"), format!("{}", report.max_tick));
            });
            ui.add_space(8.0);

            theme::card(ui, p, |ui| {
                theme::section_title(
                    ui,
                    p,
                    &tr_args(
                        "Text meta events ({})",
                        &[&report.text_rows.len() as &dyn std::fmt::Display],
                    ),
                );
                ui.add_space(6.0);
                if report.text_rows.is_empty() {
                    ui.label(
                        RichText::new(tr("No text meta events"))
                            .size(11.0)
                            .color(p.muted),
                    );
                } else {
                    output_box(ui, p, "kmid_text_events", 260.0, |ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        for row in &report.text_rows {
                            let line = format!(
                                "[{}] tr {} {}: {}",
                                format_time(row.at_us),
                                row.track,
                                row.kind,
                                row.text
                            );
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&line).monospace().size(10.5).color(p.text),
                                )
                                .truncate(),
                            )
                            .on_hover_text(line);
                        }
                    });
                }
            });
            ui.add_space(8.0);
        }

        if let Some(info) = &report.kmid {
            theme::card(ui, p, |ui| {
                theme::section_title(ui, p, &tr("Raw KMID XML"));
                ui.add_space(6.0);
                output_box(ui, p, "kmid_raw_xml", 360.0, |ui| {
                    ui.add(
                        egui::Label::new(
                            RichText::new(&info.xml)
                                .monospace()
                                .size(10.0)
                                .color(p.text),
                        )
                        .wrap(),
                    );
                });
            });
        }
    }
    fn perform(&mut self, ctx: &egui::Context, action: Action) {
        let Some(report) = self.report.as_ref() else {
            return;
        };
        let path = report.path.clone();
        let stem = path
            .file_stem()
            .map(|value| value.to_string_lossy().into_owned())
            .unwrap_or_else(|| "song".to_owned());
        match action {
            Action::CopyJson => {
                ctx.copy_text(report.to_json());
                self.status = Some((tr("Copied JSON to clipboard"), false));
            }
            Action::SaveJson => {
                let json = report.to_json();
                if let Some(target) = save_file_dialog(
                    &tr("Save JSON"),
                    "JSON",
                    "json",
                    &format!("{stem}.json"),
                    &path,
                ) {
                    self.write_status(&target, &json);
                }
            }
            Action::CopyXml => {
                if let Some(info) = &report.kmid {
                    ctx.copy_text(info.xml.clone());
                    self.status = Some((tr("Copied XML to clipboard"), false));
                }
            }
            Action::SaveXml => {
                let xml = report.kmid.as_ref().map(|info| info.xml.clone());
                if let Some(xml) = xml
                    && let Some(target) = save_file_dialog(
                        &tr("Save XML"),
                        "XML",
                        "xml",
                        &format!("{stem}.xml"),
                        &path,
                    )
                {
                    self.write_status(&target, &xml);
                }
            }
            Action::CopyLyrics => {
                if let Some(text) = report.lyrics_text() {
                    ctx.copy_text(text);
                    self.status = Some((tr("Copied lyrics to clipboard"), false));
                }
            }
            Action::SaveLyrics => {
                if let Some(text) = report.lyrics_text()
                    && let Some(target) = save_file_dialog(
                        &tr("Save lyrics"),
                        "Text",
                        "txt",
                        &format!("{stem}.lyrics.txt"),
                        &path,
                    )
                {
                    self.write_status(&target, &text);
                }
            }
        }
    }

    fn write_status(&mut self, target: &Path, content: &str) {
        match std::fs::write(target, content) {
            Ok(()) => {
                self.status = Some((
                    tr_args("Saved {}", &[&target.display() as &dyn std::fmt::Display]),
                    false,
                ));
            }
            Err(error) => {
                self.status = Some((
                    tr_args(
                        "Could not save {}: {}",
                        &[
                            &target.display() as &dyn std::fmt::Display,
                            &error as &dyn std::fmt::Display,
                        ],
                    ),
                    true,
                ));
            }
        }
    }
}

fn save_file_dialog(
    title: &str,
    filter_name: &str,
    extension: &str,
    default_name: &str,
    source: &Path,
) -> Option<PathBuf> {
    let mut dialog = rfd::FileDialog::new()
        .set_title(title)
        .add_filter(filter_name, &[extension])
        .set_file_name(default_name);
    if let Some(parent) = source.parent() {
        dialog = dialog.set_directory(parent);
    }
    dialog.save_file()
}

fn badge_chip(ui: &mut egui::Ui, p: &Palette, text: &str, highlight: bool) {
    let color = if highlight { p.accent } else { p.text };
    let fill = if highlight { p.accent_dim } else { p.control };
    let stroke = if highlight { p.accent } else { p.border_strong };
    let galley =
        ui.painter()
            .layout_no_wrap(text.to_owned(), egui::FontId::proportional(12.0), color);
    let size = egui::vec2(galley.size().x + 18.0, 22.0);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 5.0, fill);
    painter.rect_stroke(
        rect,
        5.0,
        egui::Stroke::new(1.0, stroke),
        egui::StrokeKind::Inside,
    );
    painter.galley(rect.center() - galley.size() * 0.5, galley, color);
}

/// Dark inset scroll box used for the inspectable text outputs.
fn output_box(
    ui: &mut egui::Ui,
    p: &Palette,
    id_salt: &str,
    height: f32,
    add: impl FnOnce(&mut egui::Ui),
) {
    theme::input_frame(ui, p, |ui| {
        egui::ScrollArea::vertical()
            .id_salt(id_salt)
            .max_height(height)
            .min_scrolled_height(height)
            .auto_shrink([false, false])
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
            .show(ui, add);
    });
}

fn info_row(ui: &mut egui::Ui, p: &Palette, label: impl Into<String>, value: impl Into<String>) {
    ui.horizontal(|ui| {
        ui.add_sized(
            [150.0, 18.0],
            egui::Label::new(RichText::new(label.into()).size(11.0).color(p.muted)),
        );
        ui.add(egui::Label::new(RichText::new(value.into()).size(11.5).color(p.text)).wrap());
    });
}
fn text_kind_label(kind: MetaTextKind) -> &'static str {
    match kind {
        MetaTextKind::Text => "Text",
        MetaTextKind::Lyric => "Lyric",
        MetaTextKind::Marker => "Marker",
        MetaTextKind::CuePoint => "Cue point",
        MetaTextKind::TrackName => "Track name",
        MetaTextKind::InstrumentName => "Instrument name",
        MetaTextKind::Other => "Other",
    }
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(max_chars).collect();
    out.push('…');
    out
}

fn format_time(us: u64) -> String {
    let total_ms = us / 1_000;
    let ms = total_ms % 1_000;
    let seconds = total_ms / 1_000 % 60;
    let minutes = total_ms / 60_000;
    format!("{minutes:02}:{seconds:02}.{ms:03}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn vlq(mut value: usize) -> Vec<u8> {
        let mut bytes = vec![(value & 0x7F) as u8];
        value >>= 7;
        while value > 0 {
            bytes.push(((value & 0x7F) as u8) | 0x80);
            value >>= 7;
        }
        bytes.reverse();
        bytes
    }

    fn kmid_midi() -> Vec<u8> {
        let xml = r#"<SONG_LYRIC><INFO><TITLE>Example</TITLE><ARTIST>Artist</ARTIST><KEY>C</KEY><LANGUAGE>th</LANGUAGE><CREATOR>Maker</CREATOR><YEAR>2024</YEAR><VOCAL_CHANNEL>1</VOCAL_CHANNEL><TIME_FORMAT>MIDI_TIME_24</TIME_FORMAT><CUSTOM_TAG>extra value</CUSTOM_TAG></INFO><LYRIC><LINE><WORD><TEXT>Hello</TEXT><TIME>0</TIME></WORD><WORD><TEXT> world</TEXT><TIME>24</TIME></WORD></LINE><LINE><WORD><TEXT>Second</TEXT><TIME>48</TIME></WORD></LINE></LYRIC></SONG_LYRIC>"#;
        let mut encoder =
            flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(xml.as_bytes()).unwrap();
        let compressed = encoder.finish().unwrap();
        use base64::Engine as _;
        let encoded = base64::engine::general_purpose::STANDARD.encode(compressed);
        let mut payload = b"LyrHdr1".to_vec();
        payload.extend_from_slice(encoded.as_bytes());

        let mut track = vec![0x00, 0xFF, 0x51, 0x03, 0x07, 0xA1, 0x20]; // tempo 120
        track.extend_from_slice(&[0x00, 0x90, 0x3C, 0x64]);
        track.extend_from_slice(&[0x83, 0x60, 0x80, 0x3C, 0x00]);
        track.extend_from_slice(&[0x00, 0xFF, 0x01]);
        track.extend_from_slice(&vlq(payload.len()));
        track.extend_from_slice(&payload);
        track.extend_from_slice(&[0x00, 0xFF, 0x2F, 0x00]);

        let mut midi = b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x00\x60".to_vec();
        midi.extend_from_slice(b"MTrk");
        midi.extend_from_slice(&(track.len() as u32).to_be_bytes());
        midi.extend_from_slice(&track);
        midi
    }

    fn temp_path(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "dontreecrab-tools-kmid-{name}-{}.mid",
            std::process::id()
        ))
    }

    #[test]
    fn loads_kmid_metadata_and_general_midi_info() {
        let path = temp_path("kmid");
        std::fs::write(&path, kmid_midi()).unwrap();
        let mut window = KmidWindow::default();
        window.set_source(path.clone());
        let report = window.report.as_ref().expect("KMID should load");
        assert!(report.is_kmid());
        assert_eq!(report.smf_format, Some(0));
        assert_eq!(report.ticks_per_quarter, 96);
        assert_eq!(report.note_on_count, 1);
        assert_eq!(report.channels, vec![1]);
        let info = report.kmid.as_ref().unwrap();
        assert_eq!(info.title.as_deref(), Some("Example"));
        assert_eq!(info.artist.as_deref(), Some("Artist"));
        assert_eq!(info.year, Some(2024));
        assert_eq!(info.version.as_deref(), Some("1"));
        assert_eq!(info.lyric_lines, vec!["Hello world", "Second"]);
        assert!(
            info.info_fields
                .iter()
                .any(|(tag, value)| tag == "CUSTOM_TAG" && value == "extra value")
        );
        assert!(report.to_json().contains("\"CUSTOM_TAG\""));
        assert_eq!(
            report.lyrics_text().as_deref(),
            Some("Hello world\nSecond\n")
        );
        let json = report.to_json();
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed["detected_format"], "KMID");
        assert_eq!(parsed["kmid"]["title"], "Example");
        let _ = std::fs::remove_file(path);
    }

    fn temp_path_with_ext(name: &str, extension: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "dontreecrab-tools-kmid-{name}-{}.{extension}",
            std::process::id()
        ))
    }

    fn box_bytes(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
        let size = (8 + payload.len()) as u32;
        let mut out = Vec::with_capacity(8 + payload.len());
        out.extend_from_slice(&size.to_be_bytes());
        out.extend_from_slice(kind);
        out.extend_from_slice(payload);
        out
    }

    fn mp4_with_metadata(metadata: &Mp4Metadata) -> Vec<u8> {
        let mut moov_payload = Vec::new();
        let mut mvhd = vec![0u8; 100];
        mvhd[12..16].copy_from_slice(&1_000u32.to_be_bytes());
        mvhd[16..20].copy_from_slice(&5_000u32.to_be_bytes());
        moov_payload.extend_from_slice(&box_bytes(b"mvhd", &mvhd));
        let mut hdlr = vec![0u8; 24];
        hdlr[8..12].copy_from_slice(b"soun");
        let mdia = box_bytes(b"mdia", &box_bytes(b"hdlr", &hdlr));
        moov_payload.extend_from_slice(&box_bytes(b"trak", &mdia));
        let mut file = box_bytes(b"ftyp", b"isom\0\0\0\0isommp42");
        file.extend_from_slice(&box_bytes(b"moov", &moov_payload));
        mp4::write_metadata_bytes(&file, metadata).unwrap()
    }

    #[test]
    fn defaults_stay_locked_until_a_file_is_opened() {
        let mut window = KmidWindow::default();
        assert!(!window.can_reset());
        window.set_source(temp_path_with_ext("missing-defaults-check", "mid"));
        assert!(window.can_reset());
        window.reset_defaults();
        assert!(!window.can_reset());
    }

    #[test]
    fn loads_embedded_mp3_lyrics_and_metadata() {
        let xml = r#"<SONG_LYRIC><INFO><TITLE>MP3 Example</TITLE><ARTIST>MP3 Artist</ARTIST><KEY>Am</KEY><LANGUAGE>th</LANGUAGE><CREATOR>Maker</CREATOR><YEAR>2024</YEAR><VOCAL_CHANNEL>RIGHT</VOCAL_CHANNEL><TIME_FORMAT>TIME_MS</TIME_FORMAT></INFO><LYRIC><LINE><WORD><TEXT>Hello</TEXT><TIME>1000</TIME></WORD><WORD><TEXT> world</TEXT><TIME>1500</TIME></WORD></LINE><LINE><WORD><TEXT>Second</TEXT><TIME>2000</TIME></WORD></LINE></LYRIC></SONG_LYRIC>"#;
        let payload =
            kmid::encode_payload_with_encoding(xml, Some("1"), EncodingChoice::Utf8).unwrap();
        let audio = b"ID3\x03\x00\x00\x00\x00\x00\x00\xFF\xFB\x90\x00raw";
        let mp3 = mp3::embed_lyrics_payload(audio, &payload).unwrap();
        let path = temp_path_with_ext("mp3-embedded", "mp3");
        std::fs::write(&path, mp3).unwrap();
        let mut window = KmidWindow::default();
        window.set_source(path.clone());
        let report = window.report.as_ref().expect("MP3 should load");
        assert!(report.is_kmid());
        assert_eq!(report.detected_format(), "MP3");
        assert_eq!(
            report.mp3.as_ref().unwrap().title.as_deref(),
            Some("MP3 Example")
        );
        let info = report.kmid.as_ref().unwrap();
        assert_eq!(info.title.as_deref(), Some("MP3 Example"));
        assert_eq!(info.artist.as_deref(), Some("MP3 Artist"));
        assert_eq!(info.time_format, "TIME_MS");
        assert_eq!(info.lyric_lines, vec!["Hello world", "Second"]);
        assert_eq!(info.lyric_word_count, 3);
        assert_eq!(info.first_lyric_us, Some(1_000_000));
        assert_eq!(info.last_lyric_us, Some(2_000_000));
        let parsed: serde_json::Value = serde_json::from_str(&report.to_json()).unwrap();
        assert_eq!(parsed["detected_format"], "MP3");
        assert_eq!(parsed["mp3"]["has_kmid_payload"], true);
        assert_eq!(parsed["kmid"]["title"], "MP3 Example");
        assert_eq!(
            report.lyrics_text().as_deref(),
            Some("Hello world\nSecond\n")
        );
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn plain_mp3_shows_file_metadata_without_kmid_payload() {
        let path = temp_path_with_ext("mp3-plain", "mp3");
        std::fs::write(&path, b"\xFF\xFB\x90\x00plain-audio").unwrap();
        let mut window = KmidWindow::default();
        window.set_source(path.clone());
        let report = window.report.as_ref().expect("plain MP3 should load");
        assert!(!report.is_kmid());
        assert_eq!(report.detected_format(), "MP3");
        assert!(report.mp3.is_some());
        assert!(report.lyrics_text().is_none());
        let parsed: serde_json::Value = serde_json::from_str(&report.to_json()).unwrap();
        assert_eq!(parsed["detected_format"], "MP3");
        assert_eq!(parsed["mp3"]["has_kmid_payload"], false);
        assert!(parsed["kmid"].is_null());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn loads_mp4_embedded_metadata() {
        let metadata = Mp4Metadata {
            title: "Video Song".to_owned(),
            artist: "Singer".to_owned(),
            key: "Dm".to_owned(),
            bpm: 132.0,
            language: "th".to_owned(),
            year: Some(2026),
            creator: "Maker".to_owned(),
            ..Mp4Metadata::default()
        };
        let path = temp_path_with_ext("mp4-metadata", "mp4");
        std::fs::write(&path, mp4_with_metadata(&metadata)).unwrap();
        let mut window = KmidWindow::default();
        window.set_source(path.clone());
        let report = window.report.as_ref().expect("MP4 should load");
        assert!(!report.is_kmid());
        assert_eq!(report.detected_format(), "MP4");
        assert!(report.kmid.is_none());
        let mp4_report = report.mp4.as_ref().unwrap();
        assert_eq!(mp4_report.metadata.title, "Video Song");
        assert_eq!(mp4_report.metadata.artist, "Singer");
        assert_eq!(mp4_report.metadata.key, "Dm");
        assert_eq!(mp4_report.metadata.bpm, 132.0);
        assert_eq!(mp4_report.metadata.language, "th");
        assert_eq!(mp4_report.metadata.year, Some(2026));
        assert_eq!(mp4_report.metadata.creator, "Maker");
        assert_eq!(mp4_report.duration_us, 5_000_000);
        assert_eq!(mp4_report.audio_tracks, 1);
        let parsed: serde_json::Value = serde_json::from_str(&report.to_json()).unwrap();
        assert_eq!(parsed["detected_format"], "MP4");
        assert_eq!(parsed["mp4"]["metadata"]["title"], "Video Song");
        assert_eq!(parsed["mp4"]["metadata"]["bpm"], 132.0);
        assert!(parsed["kmid"].is_null());
        assert!(report.lyrics_text().is_none());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn plain_midi_still_loads_general_midi_metadata() {
        let mut midi = b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x00\x60".to_vec();
        let track: &[u8] = &[
            0x00, 0xFF, 0x51, 0x03, 0x07, 0xA1, 0x20, 0x00, 0x90, 0x3C, 0x64, 0x83, 0x60, 0x80,
            0x3C, 0x00, 0x00, 0xFF, 0x2F, 0x00,
        ];
        midi.extend_from_slice(b"MTrk");
        midi.extend_from_slice(&(track.len() as u32).to_be_bytes());
        midi.extend_from_slice(track);
        let path = temp_path("plain");
        std::fs::write(&path, midi).unwrap();
        let mut window = KmidWindow::default();
        window.set_source(path.clone());
        let report = window.report.as_ref().expect("plain MIDI should load");
        assert!(!report.is_kmid());
        assert_eq!(report.note_on_count, 1);
        assert_eq!(report.channels, vec![1]);
        assert!(report.lyrics_text().is_none());
        let json = report.to_json();
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed["detected_format"], "MIDI");
        assert!(parsed["kmid"].is_null());
        let _ = std::fs::remove_file(path);
    }
}
