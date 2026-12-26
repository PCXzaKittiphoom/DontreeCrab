//! Reusable MKC / CBK converter window.
//!
//! The standalone `mkc-converter` binary and the unified tools app share this
//! UI and engine.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};

use eframe::egui;
use egui::{Align, Layout, RichText};
use karaoke_player::i18n::{self, tr, tr_args};
use karaoke_player::native_dialog::dialog_on_top;
use karaoke_player::text::EncodingChoice;
use karaoke_player::{LoadOptions, cbk, mkc};

/// Shared dark converter theme; MKC / CBK uses the blue accent.
pub mod theme;

/// Encodings offered for the source lyrics, in menu order.
const ENCODINGS: &[EncodingChoice] = &[
    EncodingChoice::Auto,
    EncodingChoice::Utf8,
    EncodingChoice::Cp874,
    EncodingChoice::ShiftJis,
    EncodingChoice::Gb18030,
    EncodingChoice::Big5,
    EncodingChoice::EucKr,
    EncodingChoice::Cp1258,
    EncodingChoice::Cp1251,
    EncodingChoice::Latin1,
];

/// Output container used by the batch page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ConvertTarget {
    #[default]
    Mkc,
    Cbk,
}

impl ConvertTarget {
    pub fn label(self) -> &'static str {
        match self {
            Self::Mkc => "MKC",
            Self::Cbk => "CBK",
        }
    }

    fn output_path(self, source: &Path, root: &Path) -> PathBuf {
        match self {
            Self::Mkc => mkc::output_path(source, root),
            Self::Cbk => cbk::output_path(source, root),
        }
    }
}

pub struct MkcWindow {
    pub input: Option<PathBuf>,
    pub output: Option<PathBuf>,
    pub recursive: bool,
    pub overwrite: bool,
    pub encoding: EncodingChoice,
    pub target: ConvertTarget,
    pub busy: bool,
    pub progress: f32,
    pub done: usize,
    pub total: usize,
    pub status: Option<String>,
    pub error: Option<String>,
    pub log: Vec<LogLine>,
    pub intents: Vec<MkcIntent>,
    job: Option<Receiver<MkcMessage>>,
}

#[derive(Clone)]
pub struct LogLine {
    pub text: String,
    pub error: bool,
}

pub enum MkcIntent {
    PickInputFile,
    PickInputFolder,
    PickOutputFolder,
}

enum MkcMessage {
    /// The folder walk found `found` songs so far.
    Scanning(usize),
    /// The walk finished and conversion is about to start.
    Start {
        total: usize,
    },
    /// The folder could not be read.
    ScanFailed(String),
    Progress {
        done: usize,
        total: usize,
    },
    Line {
        text: String,
        error: bool,
    },
    Done {
        converted: usize,
        failed: usize,
        skipped: usize,
    },
}

impl Default for MkcWindow {
    fn default() -> Self {
        Self {
            input: None,
            output: None,
            recursive: true,
            overwrite: false,
            encoding: EncodingChoice::Auto,
            target: ConvertTarget::Mkc,
            busy: false,
            progress: 0.0,
            done: 0,
            total: 0,
            status: None,
            error: None,
            log: Vec::new(),
            intents: Vec::new(),
            job: None,
        }
    }
}

impl MkcWindow {
    pub fn set_input(&mut self, path: PathBuf) {
        self.error = None;
        self.status = None;
        self.input = Some(path.clone());
        if self.output.is_none() {
            self.output = Some(mkc::default_output_root(&path));
        }
    }

    pub fn set_output(&mut self, path: PathBuf) {
        self.error = None;
        self.output = Some(path);
    }

    /// Poll the background conversion job. Returns true when a repaint is due.
    pub fn poll(&mut self) -> bool {
        let Some(receiver) = self.job.as_ref() else {
            return false;
        };
        let mut messages = Vec::new();
        let mut disconnected = false;
        loop {
            match receiver.try_recv() {
                Ok(message) => messages.push(message),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    disconnected = true;
                    break;
                }
            }
        }
        let mut finished = false;
        let mut scan_failed = false;
        for message in messages {
            match message {
                MkcMessage::Scanning(found) => {
                    self.status = Some(tr_args(
                        "Scanning… {} song(s) found",
                        &[&found as &dyn std::fmt::Display],
                    ));
                }
                MkcMessage::Start { total } => {
                    self.total = total;
                    self.done = 0;
                    self.progress = 0.0;
                    self.status = Some(tr("Converting…"));
                }
                MkcMessage::ScanFailed(error) => {
                    finished = true;
                    scan_failed = true;
                    self.error = Some(error);
                    self.status = None;
                }
                MkcMessage::Progress { done, total } => {
                    self.done = done;
                    self.total = total;
                    self.progress = if total == 0 {
                        0.0
                    } else {
                        done as f32 / total as f32
                    };
                }
                MkcMessage::Line { text, error } => {
                    self.log.push(LogLine { text, error });
                }
                MkcMessage::Done {
                    converted,
                    failed,
                    skipped,
                } => {
                    finished = true;
                    self.busy = false;
                    self.progress = 1.0;
                    self.status = if failed == 0 && skipped == 0 {
                        Some(tr_args(
                            "Converted {} song(s)",
                            &[&converted as &dyn std::fmt::Display],
                        ))
                    } else if skipped == 0 {
                        Some(tr_args(
                            "Converted {} song(s), {} failed",
                            &[
                                &converted as &dyn std::fmt::Display,
                                &failed as &dyn std::fmt::Display,
                            ],
                        ))
                    } else {
                        Some(tr_args(
                            "Converted {} song(s), {} failed, {} skipped",
                            &[
                                &converted as &dyn std::fmt::Display,
                                &failed as &dyn std::fmt::Display,
                                &skipped as &dyn std::fmt::Display,
                            ],
                        ))
                    };
                }
            }
        }
        if finished || disconnected {
            self.job = None;
            self.busy = false;
            if disconnected && self.status.is_none() && !scan_failed {
                self.status = Some(tr("Conversion stopped unexpectedly"));
            }
        }
        true
    }

    pub fn start(&mut self) {
        if self.busy {
            return;
        }
        let Some(input) = self.input.clone() else {
            self.error = Some(tr("Choose a karaoke file or folder first"));
            return;
        };
        let Some(output) = self.output.clone() else {
            self.error = Some(tr("Choose an output base folder first"));
            return;
        };
        let (sender, receiver) = std::sync::mpsc::channel();
        self.job = Some(receiver);
        self.busy = true;
        self.total = 0;
        self.done = 0;
        self.progress = 0.0;
        self.log.clear();
        self.error = None;
        // The folder walk also runs on the worker thread: a library can hold
        // thousands of songs and must never block the window.
        self.status = Some(tr("Looking for karaoke songs…"));
        let overwrite = self.overwrite;
        let recursive = self.recursive;
        let target = self.target;
        let options = LoadOptions {
            encoding: self.encoding,
            ..Default::default()
        };
        std::thread::spawn(move || {
            let songs = match mkc::find_karaoke_songs_with_report(&input, recursive, &mut |found| {
                let _ = sender.send(MkcMessage::Scanning(found));
            }) {
                Ok(songs) => songs,
                Err(error) => {
                    let _ = sender.send(MkcMessage::ScanFailed(format!("{error:#}")));
                    return;
                }
            };
            let _ = sender.send(MkcMessage::Start { total: songs.len() });
            if let Err(error) = std::fs::create_dir_all(&output) {
                let _ = sender.send(MkcMessage::Line {
                    text: format!("{}: {error}", output.display()),
                    error: true,
                });
            }
            let mut converted = 0usize;
            let mut failed = 0usize;
            let mut skipped = 0usize;
            for (index, song) in songs.iter().enumerate() {
                if target == ConvertTarget::Cbk
                    && song
                        .extension()
                        .is_some_and(|extension| extension.eq_ignore_ascii_case("mp3"))
                {
                    skipped += 1;
                    let _ = sender.send(MkcMessage::Line {
                        text: tr_args(
                            "{}: MP3 sources cannot become CBK (no MIDI)",
                            &[&file_label(song) as &dyn std::fmt::Display],
                        ),
                        error: false,
                    });
                    let _ = sender.send(MkcMessage::Progress {
                        done: index + 1,
                        total: songs.len(),
                    });
                    continue;
                }
                let target_path = target.output_path(song, &output);
                let packed = match target {
                    ConvertTarget::Mkc => {
                        mkc::pack_song_with(song, &target_path, overwrite, &options)
                            .map(|result| (result.output, result.bytes))
                    }
                    ConvertTarget::Cbk => {
                        cbk::pack_supported(song, &target_path, overwrite, &options)
                            .map(|result| (result.output, result.bytes))
                    }
                };
                match packed {
                    Ok((path, bytes)) => {
                        converted += 1;
                        let _ = sender.send(MkcMessage::Line {
                            text: tr_args(
                                "{}  →  {} ({} bytes)",
                                &[
                                    &file_label(song) as &dyn std::fmt::Display,
                                    &file_label(&path) as &dyn std::fmt::Display,
                                    &bytes,
                                ],
                            ),
                            error: false,
                        });
                    }
                    Err(error) => {
                        failed += 1;
                        let _ = sender.send(MkcMessage::Line {
                            text: format!("{}: {error:#}", file_label(song)),
                            error: true,
                        });
                    }
                }
                let _ = sender.send(MkcMessage::Progress {
                    done: index + 1,
                    total: songs.len(),
                });
            }
            let _ = sender.send(MkcMessage::Done {
                converted,
                failed,
                skipped,
            });
        });
    }
}

fn file_label(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// Localised name of one source text encoding.
fn encoding_label(choice: EncodingChoice) -> String {
    match choice {
        EncodingChoice::Auto => tr("Automatic"),
        EncodingChoice::Utf8 => "UTF-8".to_owned(),
        EncodingChoice::Cp874 => tr("Thai (Windows-874)"),
        EncodingChoice::ShiftJis => tr("Japanese (Shift-JIS)"),
        EncodingChoice::Gb18030 => tr("Chinese (GB18030)"),
        EncodingChoice::Big5 => tr("Chinese (Big5)"),
        EncodingChoice::EucKr => tr("Korean (EUC-KR)"),
        EncodingChoice::Cp1258 => tr("Vietnamese (Windows-1258)"),
        EncodingChoice::Cp1251 => tr("Cyrillic (Windows-1251)"),
        EncodingChoice::Latin1 => tr("Latin-1"),
    }
}

pub fn mkc_window_ui(ui: &mut egui::Ui, w: &mut MkcWindow) {
    let p = &theme::MKC;
    theme::apply_theme(ui, p);
    ui.set_width(ui.available_width());
    ui.spacing_mut().item_spacing = egui::vec2(8.0, 0.0);

    theme::page_header(
        ui,
        p,
        "MKC / CBK",
        &tr("Karaoke to MKC or CBK"),
        &tr(
            "Batch conversion: MKC uses ZIP/Deflate; CBK packs the MIDI, lyrics and cursor into one file.",
        ),
    );
    ui.add_space(8.0);

    theme::card(ui, p, |ui| {
        ui.horizontal(|ui| {
            theme::section_title(ui, p, &tr("Output format"));
            ui.add_space(4.0);
            ui.add_enabled_ui(!w.busy, |ui| {
                if theme::radio(ui, p, w.target == ConvertTarget::Mkc, "MKC").clicked() {
                    w.target = ConvertTarget::Mkc;
                }
                if theme::radio(ui, p, w.target == ConvertTarget::Cbk, "CBK").clicked() {
                    w.target = ConvertTarget::Cbk;
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new(match w.target {
                        ConvertTarget::Mkc => "song.mid + lyrics.json",
                        ConvertTarget::Cbk => "MIDI + LYR + CUR",
                    })
                    .size(10.5)
                    .color(p.muted),
                );
            });
        });
    });
    ui.add_space(8.0);

    theme::card(ui, p, |ui| {
        ui.horizontal(|ui| {
            theme::section_title(ui, p, &tr("Source karaoke files"));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_enabled_ui(!w.busy, |ui| {
                    if theme::dark_button(ui, p, &tr("Choose folder"), egui::vec2(108.0, 26.0))
                        .clicked()
                    {
                        w.intents.push(MkcIntent::PickInputFolder);
                    }
                    if theme::dark_button(ui, p, &tr("Choose file"), egui::vec2(100.0, 26.0))
                        .clicked()
                    {
                        w.intents.push(MkcIntent::PickInputFile);
                    }
                });
            });
        });
        ui.add_space(8.0);
        path_field(
            ui,
            p,
            w.input.as_deref(),
            &tr("No karaoke file or folder selected"),
        );
        ui.add_space(8.0);
        // Legacy source files (Shift-JIS, GBK, EUC-KR, ...) need the right
        // decoder before their lyrics can be stored as UTF-8 in the package.
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr("Text encoding")).size(11.5).color(p.muted));
            ui.add_enabled_ui(!w.busy, |ui| {
                egui::ComboBox::from_id_salt("mkc_source_encoding")
                    .selected_text(RichText::new(encoding_label(w.encoding)).size(11.5))
                    .width(204.0)
                    .show_ui(ui, |ui| {
                        for choice in ENCODINGS {
                            ui.selectable_value(&mut w.encoding, *choice, encoding_label(*choice));
                        }
                    });
            })
            .response
            .on_hover_text(tr(
                "Auto tries UTF-8, then Shift-JIS, then Thai (Windows-874)",
            ));
        });
        if w.input.as_ref().is_some_and(|path| path.is_dir()) {
            ui.add_space(6.0);
            theme::checkbox(ui, p, &mut w.recursive, &tr("Include subfolders"));
        }
    });
    ui.add_space(8.0);

    theme::card(ui, p, |ui| {
        ui.horizontal(|ui| {
            theme::section_title(ui, p, &tr("Output base folder"));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_enabled_ui(!w.busy, |ui| {
                    if theme::dark_button(ui, p, &tr("Browse"), egui::vec2(88.0, 26.0)).clicked() {
                        w.intents.push(MkcIntent::PickOutputFolder);
                    }
                });
            });
        });
        ui.add_space(8.0);
        path_field(
            ui,
            p,
            w.output.as_deref(),
            &match w.target {
                ConvertTarget::Mkc => tr("Files will be created under the MKC prefix folder"),
                ConvertTarget::Cbk => tr("Files will be created under the CBK prefix folder"),
            },
        );
        ui.add_space(6.0);
        theme::checkbox(
            ui,
            p,
            &mut w.overwrite,
            &match w.target {
                ConvertTarget::Mkc => tr("Overwrite existing .mkc files"),
                ConvertTarget::Cbk => tr("Overwrite existing .cbk files"),
            },
        );
    });
    ui.add_space(8.0);

    ui.horizontal(|ui| {
        let ready = !w.busy && w.input.is_some() && w.output.is_some();
        let convert_label = match w.target {
            ConvertTarget::Mkc => tr("Convert to MKC"),
            ConvertTarget::Cbk => tr("Convert to CBK"),
        };
        let convert = ui
            .add_enabled_ui(ready, |ui| {
                theme::primary_button(ui, p, &convert_label, egui::vec2(170.0, 36.0))
            })
            .inner;
        if convert.clicked() {
            w.start();
        }
        ui.add_space(4.0);
        if w.busy {
            let width = (ui.available_width() - 8.0).max(120.0);
            theme::progress_bar(ui, p, w.progress, width);
        } else if let Some(status) = &w.status {
            ui.label(RichText::new(status).size(11.5).color(p.muted));
        }
    });

    if let Some(error) = &w.error {
        ui.add_space(6.0);
        ui.label(RichText::new(error).size(11.5).color(p.error));
    }

    ui.add_space(8.0);
    let mut clear = false;
    theme::card(ui, p, |ui| {
        ui.horizontal(|ui| {
            ui.set_min_height(24.0);
            theme::section_title(ui, p, &tr("Log"));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_enabled_ui(!w.log.is_empty() && !w.busy, |ui| {
                    if theme::dark_button(ui, p, &tr("Clear"), egui::vec2(68.0, 24.0)).clicked() {
                        clear = true;
                    }
                });
            });
        });
        ui.add_space(6.0);
        // Fixed height so the log never pushes the page around when the
        // window is resized or a long batch runs.
        let height = 80.0;
        theme::input_frame(ui, p, |ui| {
            // Virtualised rows: a 4 GB library can produce thousands of log lines,
            // and laying them all out every frame froze the window.
            let rows = w.log.len().max(1);
            egui::ScrollArea::vertical()
                .id_salt("mkc_log")
                .max_height(height)
                .min_scrolled_height(height)
                .auto_shrink([false, false])
                .stick_to_bottom(true)
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
                .show_rows(ui, 16.0, rows, |ui, range| {
                    if w.log.is_empty() {
                        ui.label(
                            RichText::new(tr("Ready when you are."))
                                .size(11.0)
                                .color(p.muted),
                        );
                        return;
                    }
                    for line in &w.log[range] {
                        ui.add(
                            egui::Label::new(
                                RichText::new(&line.text)
                                    .monospace()
                                    .size(10.5)
                                    .color(if line.error { p.error } else { p.success }),
                            )
                            .truncate(),
                        )
                        .on_hover_text(&line.text);
                    }
                });
        });
    });
    if clear {
        w.log.clear();
    }
    ui.add_space(8.0);

    ui.label(
        RichText::new(match w.target {
            ConvertTarget::Mkc => "MKC v1  ·  UTF-8 manifest  ·  song.mid + lyrics.json",
            ConvertTarget::Cbk => "CBK v1  ·  MIDI + LYR + CUR in one file",
        })
        .size(10.0)
        .color(p.muted),
    );
}

fn path_field(ui: &mut egui::Ui, p: &theme::Palette, path: Option<&Path>, placeholder: &str) {
    let (text, is_placeholder) = match path {
        Some(path) => (path.display().to_string(), false),
        None => (placeholder.to_owned(), true),
    };
    let width = ui.available_width();
    let response = theme::path_box(ui, p, width, &text, is_placeholder);
    if !is_placeholder {
        response.on_hover_text(text);
    }
}
struct MkcApp {
    window: MkcWindow,
}

impl Default for MkcApp {
    fn default() -> Self {
        Self {
            window: MkcWindow::default(),
        }
    }
}

impl eframe::App for MkcApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.window.poll();
        let p = &theme::MKC;
        theme::apply_theme(ui, p);
        ui.painter().rect_filled(ui.max_rect(), 0.0, p.bg);
        egui::Frame::NONE
            .inner_margin(egui::Margin::symmetric(20, 18))
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| mkc_window_ui(ui, &mut self.window));
            });
        self.window.handle_intents(&ctx);
        if self.window.busy {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
    }
}

impl MkcWindow {
    /// Handle the file/folder dialogs requested by the page. The unified tools
    /// app calls this from its own eframe loop.
    pub fn handle_intents(&mut self, _ctx: &egui::Context) {
        for intent in std::mem::take(&mut self.intents) {
            match intent {
                MkcIntent::PickInputFile => {
                    if let Some(path) = dialog_on_top(|| {
                        rfd::FileDialog::new()
                            .set_title(tr("Choose a karaoke file"))
                            .add_filter("Karaoke", &["kar", "mid", "midi", "cbk", "mkc", "mkg"])
                            .pick_file()
                    }) {
                        self.set_input(path);
                    }
                }
                MkcIntent::PickInputFolder => {
                    if let Some(path) = dialog_on_top(|| {
                        rfd::FileDialog::new()
                            .set_title(tr("Choose folder"))
                            .pick_folder()
                    }) {
                        self.set_input(path);
                    }
                }
                MkcIntent::PickOutputFolder => {
                    if let Some(path) = dialog_on_top(|| {
                        rfd::FileDialog::new()
                            .set_title(tr("Choose output base folder"))
                            .pick_folder()
                    }) {
                        self.set_output(path);
                    }
                }
            }
        }
    }
}

/// Install the shared dark style and Thai-capable fonts.
pub fn install_theme(ctx: &egui::Context) {
    install_fonts(ctx);
    install_style(ctx);
}

pub fn run_gui() -> eframe::Result<()> {
    i18n::init();
    let language = karaoke_player::settings::Settings::load().language;
    i18n::set_language(&language);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(tr("MKC / CBK Converter"))
            .with_inner_size([800.0, 640.0])
            .with_min_inner_size([760.0, 600.0])
            .with_resizable(true)
            .with_maximize_button(true)
            .with_icon(Arc::new(load_icon())),
        ..Default::default()
    };
    eframe::run_native(
        "MKC / CBK Converter",
        options,
        Box::new(|cc| {
            install_fonts(&cc.egui_ctx);
            install_style(&cc.egui_ctx);
            Ok(Box::new(MkcApp::default()))
        }),
    )
}

fn load_icon() -> egui::IconData {
    let bytes = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../logo/MKC_LOGO.ico"
    ));
    if let Ok(image) = image::load_from_memory_with_format(bytes, image::ImageFormat::Ico) {
        let image = image.into_rgba8();
        return egui::IconData {
            rgba: image.as_raw().clone(),
            width: image.width(),
            height: image.height(),
        };
    }
    egui::IconData {
        rgba: vec![0, 0, 0, 0].repeat(16 * 16),
        width: 16,
        height: 16,
    }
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
    fonts
        .families
        .entry(egui::FontFamily::Proportional)
        .or_default()
        .insert(0, "sarabun".to_owned());
    fonts
        .families
        .entry(egui::FontFamily::Monospace)
        .or_default()
        .insert(0, "sarabun".to_owned());
    ctx.set_fonts(fonts);
}

fn install_style(ctx: &egui::Context) {
    theme::install_style(ctx, &theme::MKC);
    ctx.all_styles_mut(|style| {
        style.text_styles.insert(
            egui::TextStyle::Body,
            egui::FontId::new(13.0, egui::FontFamily::Proportional),
        );
        style.text_styles.insert(
            egui::TextStyle::Button,
            egui::FontId::new(13.0, egui::FontFamily::Proportional),
        );
        style.text_styles.insert(
            egui::TextStyle::Small,
            egui::FontId::new(10.5, egui::FontFamily::Proportional),
        );
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encoding_menu_lists_every_choice_once() {
        assert_eq!(ENCODINGS.len(), 10);
        let mut seen: Vec<EncodingChoice> = Vec::new();
        for choice in ENCODINGS {
            assert!(!seen.contains(choice), "duplicate encoding {choice:?}");
            assert!(!encoding_label(*choice).trim().is_empty());
            seen.push(*choice);
        }
        assert_eq!(ENCODINGS[0], EncodingChoice::Auto);
        assert!(ENCODINGS.contains(&EncodingChoice::ShiftJis));
        assert!(ENCODINGS.contains(&EncodingChoice::Gb18030));
        assert!(ENCODINGS.contains(&EncodingChoice::EucKr));
        assert!(ENCODINGS.contains(&EncodingChoice::Cp1258));
    }

    #[test]
    fn the_chosen_encoding_reaches_the_converter() {
        let root = std::env::temp_dir().join(format!(
            "dontreecrab-mkc-gui-encoding-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let midi = root.join("2001.mid");
        let mut midi_bytes = b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x00\x78".to_vec();
        let track: &[u8] = &[
            0x00, 0xff, 0x51, 0x03, 0x06, 0x1a, 0x80, 0x00, 0xff, 0x2f, 0x00,
        ];
        midi_bytes.extend_from_slice(b"MTrk");
        midi_bytes.extend_from_slice(&(track.len() as u32).to_be_bytes());
        midi_bytes.extend_from_slice(track);
        std::fs::write(&midi, &midi_bytes).unwrap();

        // Windows-874 Thai header: "ทดสอบ" / "ศิลปิน" / "C".
        let mut lyr = vec![0xB7, 0xB4, 0xCA, 0xCD, 0xBA];
        lyr.extend_from_slice(b"\r\n");
        lyr.extend_from_slice(&[0xC8, 0xD4, 0xC5, 0xBB, 0xD4, 0xB9]);
        lyr.extend_from_slice(b"\r\nC\r\n\r\nHello\r\n");
        std::fs::write(root.join("2001.lyr"), &lyr).unwrap();
        let mut cursor = Vec::new();
        for value in [0u16, 10, 20, 30, 40, 50, 60] {
            cursor.extend_from_slice(&value.to_le_bytes());
        }
        cursor.extend_from_slice(&0xffffu16.to_le_bytes());
        std::fs::write(root.join("2001.cur"), cursor).unwrap();

        let output = root.join("out");
        let mut window = MkcWindow::default();
        assert_eq!(window.encoding, EncodingChoice::Auto);
        window.encoding = EncodingChoice::Cp874;
        window.set_input(midi);
        window.set_output(output.clone());
        window.start();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while window.busy && std::time::Instant::now() < deadline {
            window.poll();
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        window.poll();
        assert!(!window.busy, "conversion did not finish");
        assert!(window.error.is_none(), "{:?}", window.error);

        let package = mkc::read_package(&output.join("MKC").join("2001.mkc")).unwrap();
        let manifest = package.manifest().unwrap();
        assert_eq!(manifest.title, "ทดสอบ");
        assert_eq!(manifest.artist, "ศิลปิน");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn converts_a_synthetic_ncn_song_to_cbk() {
        let root = std::env::temp_dir().join(format!(
            "dontreecrab-cbk-gui-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let midi = root.join("1001.mid");
        let mut midi_bytes = b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x00\x78".to_vec();
        let track: &[u8] = &[
            0x00, 0xff, 0x51, 0x03, 0x06, 0x1a, 0x80, 0x00, 0xff, 0x2f, 0x00,
        ];
        midi_bytes.extend_from_slice(b"MTrk");
        midi_bytes.extend_from_slice(&(track.len() as u32).to_be_bytes());
        midi_bytes.extend_from_slice(track);
        std::fs::write(&midi, &midi_bytes).unwrap();
        let lyr = b"Test Song\r\nTest Artist\r\nC\r\n\r\nHello\r\n".to_vec();
        std::fs::write(root.join("1001.lyr"), &lyr).unwrap();
        let mut cursor = Vec::new();
        for value in [0u16, 10, 20, 30, 40, 50, 60] {
            cursor.extend_from_slice(&value.to_le_bytes());
        }
        cursor.extend_from_slice(&0xffffu16.to_le_bytes());
        std::fs::write(root.join("1001.cur"), &cursor).unwrap();

        let output = root.join("out");
        let mut window = MkcWindow::default();
        window.target = ConvertTarget::Cbk;
        window.set_input(midi);
        window.set_output(output.clone());
        window.start();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while window.busy && std::time::Instant::now() < deadline {
            window.poll();
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        window.poll();
        assert!(!window.busy, "conversion did not finish");
        let target = output.join("CBK").join("1001.cbk");
        assert!(target.is_file(), "{:?}", window.error);
        let bundle = cbk::unpack(&target).unwrap();
        assert_eq!(bundle.mid, midi_bytes);
        assert_eq!(bundle.lyr, lyr);
        assert_eq!(bundle.cur, cursor);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn converts_a_synthetic_ncn_song_in_the_background() {
        let root = std::env::temp_dir().join(format!(
            "dontreecrab-mkc-gui-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let midi = root.join("1001.mid");
        let mut midi_bytes = b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x00\x78".to_vec();
        let track: &[u8] = &[
            0x00, 0xff, 0x51, 0x03, 0x06, 0x1a, 0x80, 0x00, 0xff, 0x2f, 0x00,
        ];
        midi_bytes.extend_from_slice(b"MTrk");
        midi_bytes.extend_from_slice(&(track.len() as u32).to_be_bytes());
        midi_bytes.extend_from_slice(track);
        std::fs::write(&midi, &midi_bytes).unwrap();
        std::fs::write(
            root.join("1001.lyr"),
            b"Test Song\r\nTest Artist\r\nC\r\n\r\nHello\r\n",
        )
        .unwrap();
        let mut cursor = Vec::new();
        for value in [0u16, 10, 20, 30, 40, 50, 60] {
            cursor.extend_from_slice(&value.to_le_bytes());
        }
        cursor.extend_from_slice(&0xffffu16.to_le_bytes());
        std::fs::write(root.join("1001.cur"), cursor).unwrap();

        let output = root.join("out");
        let mut window = MkcWindow::default();
        window.set_input(midi);
        window.set_output(output.clone());
        window.start();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while window.busy && std::time::Instant::now() < deadline {
            window.poll();
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        window.poll();
        assert!(!window.busy, "conversion did not finish");
        assert!(output.join("MKC").join("1001.mkc").is_file());
        assert!(window.error.is_none(), "{:?}", window.error);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn mkc_page_renders_with_theme() {
        let ctx = egui::Context::default();
        let mut raw = egui::RawInput::default();
        raw.screen_rect = Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(800.0, 640.0),
        ));
        let dir =
            std::env::temp_dir().join(format!("dontreecrab-mkc-gui-render-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut window = MkcWindow::default();
        window.set_input(dir.clone());
        window.set_output(PathBuf::from(r"C:\Songs\out"));
        window.busy = true;
        window.progress = 0.42;
        window.log.push(LogLine {
            text: "demo.mid  →  MKC/demo.mkc (1234 bytes)".to_owned(),
            error: false,
        });
        let mut output = ctx.run_ui(raw, |ui| {
            egui::CentralPanel::default()
                .frame(
                    egui::Frame::NONE
                        .fill(theme::MKC.bg)
                        .inner_margin(egui::Margin::symmetric(20, 18)),
                )
                .show(ui, |ui| mkc_window_ui(ui, &mut window));
        });
        assert!(!output.shapes.is_empty());
        for clipped in &output.shapes {
            let rect = clipped.shape.visual_bounding_rect();
            assert!(
                !rect.is_finite()
                    || (rect.left() >= -1.0 && rect.right() <= 801.0 && rect.bottom() <= 641.0),
                "MKC page overflows: {rect:?}"
            );
        }
        output.textures_delta.clear();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
