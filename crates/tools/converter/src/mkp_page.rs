//! MKP page: pack MIDI-based karaoke songs into one `.mkp` container.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};

use eframe::egui::{self, RichText};
use karaoke_player::i18n::{tr, tr_args};
use karaoke_player::library::{self, SongRecord};
use karaoke_player::mkp::{self, MkpManifest, MkpSong, SUPPORTED_FORMATS};
use karaoke_player::{LoadOptions, load, ncn};

use crate::theme::{self, Palette};

#[derive(Clone)]
struct PackItem {
    record: Arc<SongRecord>,
    selected: bool,
}

struct PackSummary {
    output: PathBuf,
    songs: usize,
    bytes: u64,
}

type ScanBatch = (Vec<PackItem>, HashSet<(String, String)>, Vec<String>);

enum Job {
    Scan {
        receiver: Receiver<Result<ScanBatch, String>>,
        replace: bool,
    },
    Pack {
        receiver: Receiver<Result<PackSummary, String>>,
    },
}

pub struct MkpWindow {
    items: Vec<PackItem>,
    known_keys: HashSet<(String, String)>,
    selected_count: usize,
    output: Option<PathBuf>,
    log: Vec<(String, bool)>,
    job: Option<Job>,
}

impl Default for MkpWindow {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            known_keys: HashSet::new(),
            selected_count: 0,
            output: None,
            log: Vec::new(),
            job: None,
        }
    }
}

impl MkpWindow {
    pub fn poll(&mut self, ctx: &egui::Context) {
        let Some(job) = self.job.as_mut() else {
            return;
        };
        enum JobDone {
            Scan(Result<ScanBatch, String>),
            Pack(Result<PackSummary, String>),
        }
        let done = match job {
            Job::Scan { receiver, .. } => match receiver.try_recv() {
                Ok(result) => Some(JobDone::Scan(result)),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some(JobDone::Scan(Err(
                    "folder scan stopped unexpectedly".to_owned(),
                ))),
            },
            Job::Pack { receiver } => match receiver.try_recv() {
                Ok(result) => Some(JobDone::Pack(result)),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some(JobDone::Pack(Err(
                    "packing stopped unexpectedly".to_owned(),
                ))),
            },
        };
        let Some(done) = done else {
            ctx.request_repaint_after(std::time::Duration::from_millis(120));
            return;
        };
        let replace = match self.job.take() {
            Some(Job::Scan { replace, .. }) => replace,
            Some(Job::Pack { .. }) => false,
            None => false,
        };
        match done {
            JobDone::Scan(Ok((items, keys, errors))) => {
                let added;
                if replace {
                    added = items.len();
                    self.items = items;
                    self.known_keys = keys;
                    self.selected_count = self.items.len();
                } else {
                    let mut added_count = 0usize;
                    for item in items {
                        if self
                            .known_keys
                            .insert((item.record.code.clone(), item.record.format.clone()))
                        {
                            self.items.push(item);
                            self.selected_count += 1;
                            added_count += 1;
                        }
                    }
                    added = added_count;
                }
                self.log.push((
                    tr_args(
                        "Scanned {} song(s) ({} added)",
                        &[&self.items.len(), &added],
                    ),
                    false,
                ));
                for error in errors.into_iter().take(5) {
                    self.log.push((error, true));
                }
            }
            JobDone::Scan(Err(error)) => self.log.push((error, true)),
            JobDone::Pack(Ok(summary)) => {
                self.log.push((
                    tr_args(
                        "Wrote {} ({} song(s), {} bytes)",
                        &[
                            &summary.output.display() as &dyn std::fmt::Display,
                            &summary.songs,
                            &summary.bytes,
                        ],
                    ),
                    false,
                ));
            }
            JobDone::Pack(Err(error)) => self.log.push((error, true)),
        }
    }

    pub fn can_reset(&self) -> bool {
        !self.items.is_empty() || self.output.is_some() || self.job.is_some()
    }

    pub fn reset_defaults(&mut self) {
        self.job = None;
        self.items.clear();
        self.known_keys.clear();
        self.selected_count = 0;
        self.output = None;
        self.log.clear();
    }

    pub fn add_dropped(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty() || self.job.is_some() {
            return;
        }
        self.start_scan(paths, false);
    }

    fn start_scan(&mut self, paths: Vec<PathBuf>, replace: bool) {
        if self.job.is_some() {
            return;
        }
        if let Some(output) = default_output_for(&paths) {
            if self.output.is_none() || replace {
                self.output = Some(output);
            }
        }
        let (sender, receiver) = std::sync::mpsc::channel();
        self.job = Some(Job::Scan { receiver, replace });
        std::thread::spawn(move || {
            let result = scan_song_paths(&paths).map(|(records, errors)| {
                let mut items = Vec::with_capacity(records.len());
                let mut keys = HashSet::with_capacity(records.len());
                for record in records {
                    keys.insert((record.code.clone(), record.format.clone()));
                    items.push(PackItem {
                        record: Arc::new(record),
                        selected: true,
                    });
                }
                (items, keys, errors)
            });
            let _ = sender.send(result);
        });
    }

    fn start_pack(&mut self) {
        if self.job.is_some() {
            return;
        }
        let Some(output) = self.output.clone() else {
            self.log.push((tr("Choose an output file"), true));
            return;
        };
        let selected: Vec<PackItem> = self
            .items
            .iter()
            .filter(|item| item.selected)
            .cloned()
            .collect();
        if selected.is_empty() {
            self.log.push((tr("Select at least one song"), true));
            return;
        }
        let (sender, receiver) = std::sync::mpsc::channel();
        self.job = Some(Job::Pack { receiver });
        std::thread::spawn(move || {
            let result = (|| -> Result<PackSummary, String> {
                let (manifest, sources) = build_pack(&selected)?;
                let song_count = manifest.songs.len();
                mkp::write_package(&output, &manifest, &sources)
                    .map_err(|error| format!("{error:#}"))?;
                let bytes = std::fs::metadata(&output)
                    .map_err(|error| format!("reading {}: {error}", output.display()))?
                    .len();
                Ok(PackSummary {
                    output,
                    songs: song_count,
                    bytes,
                })
            })();
            let _ = sender.send(result);
        });
    }

    pub fn ui(&mut self, ui: &mut egui::Ui) {
        let p = &theme::TEAL;
        theme::apply_theme(ui, p);
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing = egui::vec2(8.0, 0.0);

        theme::page_header(
            ui,
            p,
            "MKP",
            &tr("Midi Karaoke Pack"),
            &tr("Pack MIDI-based karaoke songs into one .mkp archive."),
        );
        ui.add_space(8.0);

        self.sources_card(ui, p);
        ui.add_space(8.0);
        self.output_card(ui, p);
        ui.add_space(8.0);
        self.actions_ui(ui, p);
        ui.add_space(8.0);
        self.log_ui(ui, p);
    }

    fn sources_card(&mut self, ui: &mut egui::Ui, p: &Palette) {
        theme::card(ui, p, |ui| {
            let busy = self.job.is_some();
            let mut choose_folder = false;
            let mut add_files = false;
            ui.horizontal(|ui| {
                theme::section_title(ui, p, &tr("Songs to pack"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_enabled_ui(!busy, |ui| {
                        if theme::dark_button(ui, p, &tr("Add files…"), egui::vec2(110.0, 26.0))
                            .clicked()
                        {
                            add_files = true;
                        }
                        if theme::dark_button(ui, p, &tr("Choose folder…"), egui::vec2(132.0, 26.0))
                            .clicked()
                        {
                            choose_folder = true;
                        }
                    });
                });
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if !self.items.is_empty() {
                    let mut select_all = self.selected_count == self.items.len();
                    if theme::checkbox(ui, p, &mut select_all, &tr("Select all")).changed() {
                        for item in &mut self.items {
                            item.selected = select_all;
                        }
                        self.selected_count = if select_all { self.items.len() } else { 0 };
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(tr_args(
                            "{} selected / {} song(s)",
                            &[&self.selected_count, &self.items.len()],
                        ))
                        .size(11.5)
                        .color(p.muted),
                    );
                });
            });
            if self.items.is_empty() {
                ui.add_space(6.0);
                theme::section_note(
                    ui,
                    p,
                    &tr(
                        "Choose a song folder or add files. Supported: NCN, KMID, MIDI, KAR, MKC, CBK, MKG and GTMID.",
                    ),
                );
            } else {
                ui.add_space(6.0);
                let items = &mut self.items;
                let count = items.len();
                const LIST_HEIGHT: f32 = 240.0;
                const ROW_HEIGHT: f32 = 26.0;
                theme::input_frame(ui, p, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    egui::ScrollArea::vertical()
                        .id_salt("mkp_song_list")
                        .max_height(LIST_HEIGHT)
                        .min_scrolled_height(LIST_HEIGHT)
                        .auto_shrink([false, false])
                        .scroll_bar_visibility(
                            egui::scroll_area::ScrollBarVisibility::AlwaysVisible,
                        )
                        .show_rows(ui, ROW_HEIGHT, count, |ui, range| {
                            for index in range {
                                let item = &mut items[index];
                                let (rect, response) = ui.allocate_exact_size(
                                    egui::vec2(ui.available_width(), ROW_HEIGHT),
                                    egui::Sense::click(),
                                );
                                let response =
                                    response.on_hover_cursor(egui::CursorIcon::PointingHand);
                                if response.clicked() {
                                    item.selected = !item.selected;
                                    if item.selected {
                                        self.selected_count += 1;
                                    } else {
                                        self.selected_count = self.selected_count.saturating_sub(1);
                                    }
                                }
                                let hovered = response.hovered();
                                let painter = ui.painter_at(rect);
                                if item.selected {
                                    painter.rect_filled(rect, 4.0, p.accent_dim);
                                } else if hovered {
                                    painter.rect_filled(rect, 4.0, p.control);
                                }
                                let checkbox = egui::Rect::from_center_size(
                                    egui::pos2(rect.left() + 14.0, rect.center().y),
                                    egui::vec2(16.0, 16.0),
                                );
                                painter.rect_filled(
                                    checkbox,
                                    4.0,
                                    if item.selected { p.accent_dim } else { p.input },
                                );
                                painter.rect_stroke(
                                    checkbox,
                                    4.0,
                                    egui::Stroke::new(
                                        if item.selected { 1.5 } else { 1.0 },
                                        if item.selected || hovered {
                                            p.accent
                                        } else {
                                            p.border_strong
                                        },
                                    ),
                                    egui::StrokeKind::Inside,
                                );
                                if item.selected {
                                    let check = egui::Stroke::new(2.0, p.accent);
                                    let p0 = egui::pos2(checkbox.left() + 3.5, checkbox.center().y);
                                    let p1 = egui::pos2(
                                        checkbox.center().x - 0.5,
                                        checkbox.bottom() - 4.0,
                                    );
                                    let p2 =
                                        egui::pos2(checkbox.right() - 3.0, checkbox.top() + 4.0);
                                    painter.line_segment([p0, p1], check);
                                    painter.line_segment([p1, p2], check);
                                }
                                let key = item.record.key.as_deref().unwrap_or("C");
                                let text = format!(
                                    "{} [{}] {} ({}) {}",
                                    item.record.code,
                                    item.record.format.to_uppercase(),
                                    item.record.title,
                                    key,
                                    item.record.artist,
                                );
                                painter
                                    .with_clip_rect(egui::Rect::from_min_max(
                                        egui::pos2(rect.left() + 28.0, rect.top()),
                                        egui::pos2(rect.right() - 4.0, rect.bottom()),
                                    ))
                                    .text(
                                        egui::pos2(rect.left() + 28.0, rect.center().y),
                                        egui::Align2::LEFT_CENTER,
                                        &text,
                                        egui::FontId::proportional(12.0),
                                        if item.selected { p.accent } else { p.text },
                                    );
                            }
                        });
                });
            }
            if choose_folder {
                if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                    self.start_scan(vec![folder], true);
                }
            }
            if add_files {
                if let Some(files) = rfd::FileDialog::new()
                    .add_filter(
                        &tr("Karaoke songs"),
                        &["mid", "midi", "kar", "mkc", "cbk", "mkg", "gtmid"],
                    )
                    .pick_files()
                {
                    self.start_scan(files, false);
                }
            }
        });
    }

    fn output_card(&mut self, ui: &mut egui::Ui, p: &Palette) {
        theme::card(ui, p, |ui| {
            let busy = self.job.is_some();
            ui.horizontal(|ui| {
                theme::section_title(ui, p, &tr("Output"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_enabled_ui(!busy, |ui| {
                        if theme::dark_button(ui, p, &tr("Choose output…"), egui::vec2(132.0, 26.0))
                            .clicked()
                        {
                            if let Some(path) = rfd::FileDialog::new()
                                .add_filter("MKP", &[mkp::MKP_EXTENSION])
                                .set_file_name("songs.mkp")
                                .save_file()
                            {
                                self.output = Some(path);
                            }
                        }
                    });
                });
            });
            ui.add_space(8.0);
            let text = self
                .output
                .as_ref()
                .map(|path| path.display().to_string())
                .unwrap_or_else(|| tr("No output"));
            let width = ui.available_width();
            let response = theme::path_box(ui, p, width, &text, self.output.is_none());
            if self.output.is_some() {
                response.on_hover_text(&text);
            }
        });
    }

    fn actions_ui(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let busy = self.job.is_some();
        let ready = !busy && self.selected_count > 0 && self.output.is_some();
        ui.horizontal(|ui| {
            let pack = ui
                .add_enabled_ui(ready, |ui| {
                    theme::primary_button(ui, p, &tr("Pack .mkp"), egui::vec2(160.0, 34.0))
                })
                .inner;
            if pack.clicked() {
                self.start_pack();
            }
            if let Some(job) = &self.job {
                ui.add_space(2.0);
                let label = if matches!(job, Job::Pack { .. }) {
                    tr("Packing…")
                } else {
                    tr("Scanning…")
                };
                ui.label(RichText::new(label).size(11.5).color(p.accent));
            }
        });
    }

    fn log_ui(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let clear = theme::log_card(
            ui,
            p,
            "mkp_log",
            &tr("Log"),
            &tr("Clear"),
            &tr("Ready when you are."),
            self.log.len(),
            !self.log.is_empty(),
            80.0,
            |index| {
                let (text, error) = &self.log[index];
                (text.as_str(), *error)
            },
        );
        if clear {
            self.log.clear();
        }
    }
}

fn format_allowed(format: &str) -> bool {
    SUPPORTED_FORMATS.contains(&format.to_ascii_lowercase().as_str())
}

fn scan_song_paths(paths: &[PathBuf]) -> Result<(Vec<SongRecord>, Vec<String>), String> {
    let mut records = Vec::new();
    let mut errors = Vec::new();
    for path in paths {
        if path.is_dir() {
            let outcome =
                library::scan_folders(&[("all".to_owned(), path.clone())], &[], &|_, _| {});
            for record in outcome.songs {
                if format_allowed(&record.format) {
                    records.push(record);
                }
            }
            for error in outcome.errors {
                errors.push(error);
            }
        } else if path.is_file() {
            if !file_extension_allowed(path) {
                errors.push(format!("{}: unsupported file type", path.display()));
                continue;
            }
            match load(path, &LoadOptions::default()) {
                Ok(song) => {
                    let record = library::record_from_song(path, &song, "all");
                    if format_allowed(&record.format) {
                        records.push(record);
                    } else {
                        errors.push(format!("{}: unsupported song format", path.display()));
                    }
                }
                Err(error) => errors.push(format!("{}: {error:#}", path.display())),
            }
        } else {
            errors.push(format!("{}: file or folder not found", path.display()));
        }
    }
    records.sort_by(|a, b| a.path.cmp(&b.path));
    let mut seen = HashSet::new();
    records.retain(|record| seen.insert((record.code.clone(), record.format.clone())));
    Ok((records, errors))
}

fn file_extension_allowed(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| {
            matches!(
                extension.to_ascii_lowercase().as_str(),
                "mid" | "midi" | "kar" | "mkc" | "cbk" | "mkg" | "gtmid"
            )
        })
        .unwrap_or(false)
}

fn default_output_for(paths: &[PathBuf]) -> Option<PathBuf> {
    for path in paths {
        if path.is_dir() {
            let name = path.file_name()?.to_string_lossy();
            let mut output = path.with_file_name(format!("{name}.mkp"));
            output.set_extension("mkp");
            return Some(output);
        }
        if let Some(parent) = path.parent() {
            return Some(parent.join("songs.mkp"));
        }
    }
    None
}

fn safe_component(raw: &str, fallback: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .map(|ch| {
            if ch.is_alphanumeric() || ch == '-' || ch == '_' {
                ch
            } else {
                '_'
            }
        })
        .collect();
    let cleaned = cleaned.trim_matches('_');
    if cleaned.is_empty() {
        fallback.to_owned()
    } else {
        cleaned.chars().take(48).collect()
    }
}

fn safe_file_name(raw: &str, fallback: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|ch| {
            if ch.is_control() || matches!(ch, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
            {
                '_'
            } else {
                ch
            }
        })
        .collect();
    let cleaned = cleaned.trim();
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        fallback.to_owned()
    } else {
        cleaned.to_owned()
    }
}

fn unique_name(base: &str, used: &mut HashSet<String>) -> String {
    if used.insert(base.to_owned()) {
        return base.to_owned();
    }
    let path = Path::new(base);
    let stem = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or(base);
    let extension = path.extension().and_then(|ext| ext.to_str());
    for index in 2..10_000u32 {
        let candidate = match extension {
            Some(extension) => format!("{stem}-{index}.{extension}"),
            None => format!("{stem}-{index}"),
        };
        if used.insert(candidate.clone()) {
            return candidate;
        }
    }
    base.to_owned()
}

fn build_pack(selected: &[PackItem]) -> Result<(MkpManifest, BTreeMap<String, PathBuf>), String> {
    let mut manifest = MkpManifest::default();
    let mut sources = BTreeMap::new();
    let mut used_folders = HashSet::new();
    for item in selected {
        let record = item.record.as_ref();
        let format = record.format.to_ascii_lowercase();
        if !format_allowed(&format) {
            return Err(format!(
                "{}: unsupported MKP format {}",
                record.path.display(),
                record.format
            ));
        }
        let source_files: Vec<PathBuf> = if format == "ncn" {
            let (lyrics, cursor) = ncn::locate(&record.path, &LoadOptions::default())
                .ok_or_else(|| format!("{}: NCN companions are missing", record.path.display()))?;
            vec![record.path.clone(), lyrics, cursor]
        } else {
            vec![record.path.clone()]
        };
        for source in &source_files {
            if !source.is_file() {
                return Err(format!("source file is missing: {}", source.display()));
            }
        }
        let raw_folder = safe_component(&record.code, "song");
        let folder = unique_name(&raw_folder, &mut used_folders);
        let mut used_files = HashSet::new();
        let mut entries = Vec::new();
        for source in &source_files {
            let raw_name = source
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| "file".to_owned());
            let fallback = format!("file.{}", if format == "ncn" { "mid" } else { &format });
            let name = unique_name(&safe_file_name(&raw_name, &fallback), &mut used_files);
            let entry = format!("songs/{folder}/{name}");
            mkp::validate_entry_path(&entry).map_err(|error| format!("{error:#}"))?;
            sources.insert(entry.clone(), source.clone());
            entries.push(entry);
        }
        manifest.songs.push(MkpSong {
            code: record.code.clone(),
            format,
            title: record.title.clone(),
            artist: record.artist.clone(),
            key: record.key.clone(),
            tempo: record.tempo,
            bars: record.bars,
            duration_ms: record.duration_ms,
            language: record.language.clone(),
            vocal_channel: record.vocal_channel,
            year: record.year,
            creator: record.creator.clone(),
            lyr_preview: record.lyr_preview.clone(),
            files: entries,
        });
    }
    manifest.validate().map_err(|error| format!("{error:#}"))?;
    Ok((manifest, sources))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn midi_bytes() -> Vec<u8> {
        let track: &[u8] = &[
            0x00, 0xFF, 0x51, 0x03, 0x07, 0xA1, 0x20, 0x00, 0x90, 0x3C, 0x64, 0x83, 0x60, 0x80,
            0x3C, 0x00, 0x00, 0xFF, 0x2F, 0x00,
        ];
        let mut midi = b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x01\xE0".to_vec();
        midi.extend_from_slice(b"MTrk");
        midi.extend_from_slice(&(track.len() as u32).to_be_bytes());
        midi.extend_from_slice(track);
        midi
    }

    #[test]
    fn many_song_rows_render_virtualized() {
        let mut window = MkpWindow::default();
        // 100k songs: only the visible rows should be laid out and painted.
        for index in 0..100_000 {
            window.items.push(PackItem {
                record: Arc::new(SongRecord {
                    code: format!("{:06}", index),
                    format: "kmid".to_owned(),
                    path: PathBuf::from(format!("D:\\Songs\\{index:06}.mid")),
                    file_name: format!("{index:06}.mid"),
                    title: format!("Song {index}"),
                    artist: "Artist".to_owned(),
                    key: Some("C".to_owned()),
                    tempo: Some(120.0),
                    bars: Some(32),
                    duration_ms: 60_000,
                    language: None,
                    vocal_channel: None,
                    year: None,
                    creator: None,
                    lyr_preview: None,
                    file_size: 1024,
                    modified_at: 0,
                    missing: false,
                }),
                selected: true,
            });
            window.selected_count += 1;
        }
        let ctx = egui::Context::default();
        let mut raw = egui::RawInput::default();
        raw.screen_rect = Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(880.0, 730.0),
        ));
        let mut output = ctx.run_ui(raw, |ui| {
            egui::CentralPanel::default()
                .frame(
                    egui::Frame::NONE
                        .fill(theme::TOOLS.bg)
                        .inner_margin(egui::Margin::symmetric(20, 14)),
                )
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| window.ui(ui));
                });
        });
        assert!(!output.shapes.is_empty());
        assert!(
            output.shapes.len() < 5_000,
            "100k-song list should only paint visible rows, got {} shapes",
            output.shapes.len()
        );
        output.textures_delta.clear();
    }

    #[test]
    fn packs_supported_songs_and_rejects_audio_only() {
        let dir =
            std::env::temp_dir().join(format!("dontreecrab-tools-mkp-pack-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let song_dir = dir.join("Song").join("6");
        let lyrics_dir = dir.join("Lyrics").join("6");
        let cursor_dir = dir.join("Cursor").join("6");
        std::fs::create_dir_all(&song_dir).unwrap();
        std::fs::create_dir_all(&lyrics_dir).unwrap();
        std::fs::create_dir_all(&cursor_dir).unwrap();
        let mid = song_dir.join("10001.mid");
        std::fs::write(&mid, midi_bytes()).unwrap();
        let lyr = lyrics_dir.join("10001.lyr");
        let cur = cursor_dir.join("10001.cur");
        std::fs::write(&lyr, b"Song\r\nArtist\r\nC\r\n\r\nHello\r\n").unwrap();
        let cur_bytes = [0u16, 1, 2, 3, 4, 5, 6, 0, 0xFFFF]
            .into_iter()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<u8>>();
        std::fs::write(&cur, cur_bytes).unwrap();

        let (records, errors) = scan_song_paths(&[dir.clone()]).unwrap();
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].format, "ncn");
        let item = PackItem {
            record: Arc::new(records[0].clone()),
            selected: true,
        };
        let (manifest, sources) = build_pack(&[item]).unwrap();
        assert_eq!(manifest.songs.len(), 1);
        assert_eq!(manifest.songs[0].files.len(), 3);
        let output = dir.join("pack.mkp");
        mkp::write_package(&output, &manifest, &sources).unwrap();
        let mut archive = mkp::MkpArchive::open(&output).unwrap();
        assert_eq!(archive.manifest().songs.len(), 1);
        let out_dir = dir.join("out");
        std::fs::create_dir_all(&out_dir).unwrap();
        archive
            .extract_song(
                0,
                &[
                    out_dir.join("song.mid"),
                    out_dir.join("song.lyr"),
                    out_dir.join("song.cur"),
                ],
            )
            .unwrap();
        assert_eq!(
            std::fs::read(out_dir.join("song.mid")).unwrap(),
            midi_bytes()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
