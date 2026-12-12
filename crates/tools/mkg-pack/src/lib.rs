//! Graphical MKG (Midi Karaoke OGG) packer.
//!
//! The GUI lives in a library so both the standalone `mkg-pack-gui` binary
//! and the `mkg-pack gui` developer command share the same window.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Result, bail};
use eframe::egui::{self, Color32, RichText};
use karaoke_player::i18n::{self, tr, tr_args};
use karaoke_player::{LoadOptions, mkg};

pub const DRUM_CHANNEL: u8 = 10;
const ACCENT: Color32 = Color32::from_rgb(245, 200, 66);
const DIM: Color32 = Color32::from_gray(145);
const BG_CARD: Color32 = Color32::from_rgb(17, 17, 21);

/// Check the container, manifest and audio. The returned text is suitable for
/// both the CLI and the GUI status line; nothing is printed here.
pub fn validate(file: &Path) -> Result<String> {
    let package = mkg::read_package(file)?;
    let manifest = package.manifest()?;
    manifest.validate()?;
    let audio = package.audio()?;
    let info = mkg::probe_ogg(audio)?;
    if info.sample_rate != 44_100 {
        bail!("audio is {} Hz, expected 44100 Hz", info.sample_rate);
    }
    if info.channels != 2 {
        bail!("audio has {} channels, expected stereo", info.channels);
    }
    let mut status = format!(
        "OK: {} ({} bytes, {} Hz, {} ch, {:.0} kbps, {} ms, {} replaced channels)",
        file.display(),
        audio.len(),
        info.sample_rate,
        info.channels,
        info.bitrate_kbps(audio.len()),
        manifest.duration_ms,
        manifest.audio.replaced_channels.len()
    );
    let kbps = info.bitrate_kbps(audio.len());
    if kbps > 0.0 && !(40.0..=96.0).contains(&kbps) {
        status.push_str(&format!(
            "\nnote: audio is about {kbps:.0} kbps; MKG recommends 64 kbps"
        ));
    }
    if manifest.duration_ms > 0 && info.duration_ms > 0 {
        let diff = manifest.duration_ms.abs_diff(info.duration_ms);
        if diff > 20 {
            status.push_str(&format!(
                "\nnote: audio is {} ms, MIDI timeline is {} ms ({diff} ms apart); the player uses the audio end",
                info.duration_ms, manifest.duration_ms
            ));
        }
    }
    Ok(status)
}

pub fn run_gui(source: Option<PathBuf>) -> Result<()> {
    i18n::init();
    let language = karaoke_player::settings::Settings::load().language;
    i18n::set_language(&language);
    let title = tr("MKG Pack");
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title(title.clone())
            .with_inner_size([760.0, 640.0])
            .with_min_inner_size([760.0, 640.0])
            .with_max_inner_size([760.0, 640.0])
            .with_resizable(false)
            .with_maximize_button(false)
            .with_icon(Arc::new(load_icon())),
        ..Default::default()
    };
    eframe::run_native(
        &title,
        options,
        Box::new(move |cc| {
            install_fonts(&cc.egui_ctx);
            install_style(&cc.egui_ctx);
            Ok(Box::new(MkgWindow::new(source)))
        }),
    )
    .map_err(|error| anyhow::anyhow!("{error}"))
}

fn load_icon() -> egui::IconData {
    let bytes = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../logo/MKG_LOGO.ico"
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
    ctx.all_styles_mut(|style| {
        style.visuals = egui::Visuals::dark();
        style.visuals.panel_fill = egui::Color32::from_rgb(8, 8, 8);
        style.visuals.window_fill = egui::Color32::from_rgb(12, 12, 12);
        style.visuals.faint_bg_color = egui::Color32::from_gray(22);
        style.visuals.extreme_bg_color = egui::Color32::from_gray(8);
        style.visuals.widgets.inactive.bg_fill = egui::Color32::from_gray(26);
        style.visuals.widgets.inactive.weak_bg_fill = egui::Color32::from_gray(26);
        style.visuals.widgets.hovered.bg_fill = egui::Color32::from_gray(42);
        style.visuals.widgets.hovered.weak_bg_fill = egui::Color32::from_gray(42);
        style.visuals.widgets.active.bg_fill = egui::Color32::from_gray(54);
        style.visuals.widgets.active.weak_bg_fill = egui::Color32::from_gray(54);
        style.visuals.selection.bg_fill = egui::Color32::from_rgba_unmultiplied(64, 148, 255, 96);
        style.visuals.selection.stroke = egui::Stroke::new(1.0, ACCENT);
        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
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

#[derive(Clone, Default)]
pub struct MkgLogLine {
    pub text: String,
    pub error: bool,
}

pub struct MkgWindow {
    source: Option<PathBuf>,
    audio: Option<PathBuf>,
    output: Option<PathBuf>,
    replace: [bool; 16],
    log: Vec<MkgLogLine>,
}

impl MkgWindow {
    pub fn new(source: Option<PathBuf>) -> Self {
        let mut app = Self {
            source: None,
            audio: None,
            output: None,
            // Nothing is replaced until the user ticks a channel.
            replace: [false; 16],
            log: Vec::new(),
        };
        if let Some(source) = source {
            app.set_source(source);
        }
        app
    }

    /// Append one line to the page log, keeping the newest 200 entries.
    fn push_log(&mut self, text: impl Into<String>, error: bool) {
        self.log.push(MkgLogLine {
            text: text.into(),
            error,
        });
        if self.log.len() > 200 {
            self.log.remove(0);
        }
    }

    /// Load a new source song and clear all song-specific state, including the
    /// channel checkboxes, so the next song cannot inherit the previous mix.
    pub fn set_source(&mut self, path: PathBuf) {
        self.output = Some(path.with_extension("mkg"));
        self.source = Some(path.clone());
        self.audio = None;
        self.replace = [false; 16];
        self.log.clear();
        self.push_log(
            tr_args("Source: {}", &[&path.display() as &dyn std::fmt::Display]),
            false,
        );
    }

    pub fn set_audio(&mut self, path: PathBuf) {
        let info = std::fs::read(&path).ok().and_then(|bytes| {
            let len = bytes.len();
            mkg::probe_ogg(&bytes).ok().map(|info| {
                let kbps = info.bitrate_kbps(len);
                let kbps_text = if kbps > 0.0 {
                    format!("{kbps:.0}")
                } else {
                    "?".to_owned()
                };
                tr_args(
                    "{} · {} Hz · {} ch · {} kbps · {} s",
                    &[
                        &info.codec as &dyn std::fmt::Display,
                        &info.sample_rate as &dyn std::fmt::Display,
                        &info.channels as &dyn std::fmt::Display,
                        &kbps_text as &dyn std::fmt::Display,
                        &format!("{:.2}", info.duration_ms as f64 / 1000.0)
                            as &dyn std::fmt::Display,
                    ],
                )
            })
        });
        self.audio = Some(path.clone());
        self.push_log(
            tr_args("Audio: {}", &[&path.display() as &dyn std::fmt::Display]),
            false,
        );
        if let Some(info) = info {
            self.push_log(info, false);
        }
    }

    fn run_pack(&mut self) {
        let Some(source) = self.source.clone() else {
            let message = tr("Choose a MIDI/MKC/CBK source");
            self.push_log(message, true);
            return;
        };
        let Some(audio) = self.audio.clone() else {
            let message = tr("Choose an Ogg Vorbis file");
            self.push_log(message, true);
            return;
        };
        let Some(output) = self.output.clone() else {
            let message = tr("Choose an output file");
            self.push_log(message, true);
            return;
        };
        let channels: Vec<u8> = (0..16)
            .filter(|index| *index != 9 && self.replace[*index])
            .map(|index| index as u8 + 1)
            .collect();
        match mkg::pack_song(
            &source,
            &audio,
            &output,
            Some(&channels),
            true,
            &LoadOptions::default(),
        ) {
            Ok(result) => {
                let message = tr_args(
                    "Wrote {} ({} bytes, {} lyric lines)",
                    &[
                        &result.output.display() as &dyn std::fmt::Display,
                        &result.bytes as &dyn std::fmt::Display,
                        &result.lyric_lines as &dyn std::fmt::Display,
                    ],
                );
                self.push_log(message, false);
            }
            Err(error) => {
                self.push_log(format!("{error:#}"), true);
            }
        }
    }
}

impl eframe::App for MkgWindow {
    fn ui(&mut self, ui: &mut eframe::egui::Ui, _frame: &mut eframe::Frame) {
        let bg = Color32::from_rgb(9, 9, 11);
        ui.painter().rect_filled(ui.max_rect(), 0.0, bg);

        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(bg)
                    .inner_margin(egui::Margin::symmetric(22, 14)),
            )
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        self.content_ui(ui);
                    });
            });
    }
}

impl MkgWindow {
    pub fn content_ui(&mut self, ui: &mut egui::Ui) {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("MKG").size(28.0).strong().color(ACCENT));
            ui.add_space(2.0);
            ui.vertical(|ui| {
                ui.label(RichText::new(tr("Midi Karaoke OGG")).size(16.0).strong());
                ui.label(
                    RichText::new(tr(
                        "Midi Karaoke OGG: one MIDI file plus one full-mix Ogg Vorbis track. Channel 10 (drums) always stays on the MIDI side.",
                    ))
                    .size(10.5)
                    .color(DIM),
                );
            });
        });
        ui.add_space(4.0);

        // Files
        card(ui, |ui| {
            if file_row(
                ui,
                tr("Source"),
                self.source.as_deref(),
                &tr("No source"),
                tr("Choose source…"),
            ) {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter(&tr("Karaoke"), &["mid", "midi", "mkc", "cbk"])
                    .pick_file()
                {
                    self.set_source(path);
                }
            }
            let audio_button = if self.audio.is_some() {
                tr("Change OGG file…")
            } else {
                tr("Add OGG file…")
            };
            if file_row(
                ui,
                tr("Audio"),
                self.audio.as_deref(),
                &tr("No audio"),
                audio_button,
            ) {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter(&tr("Ogg Vorbis"), &["ogg"])
                    .pick_file()
                {
                    self.set_audio(path);
                }
            }
            if file_row(
                ui,
                tr("Output"),
                self.output.as_deref(),
                &tr("No output"),
                tr("Choose output…"),
            ) {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("MKG", &["mkg"])
                    .set_file_name("song.mkg")
                    .save_file()
                {
                    self.output = Some(path);
                }
            }
        });

        ui.add_space(10.0);

        // Channels in two compact columns: 1-8 left, 9-16 right.
        let replace = &mut self.replace;
        card(ui, |ui| {
            ui.label(
                RichText::new(tr("Replaced MIDI channels"))
                    .size(12.5)
                    .strong(),
            );
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(tr(
                        "No channels are selected by default. Tick the channels the audio should replace.",
                    ))
                    .size(10.8)
                    .color(DIM),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button(tr("Clear all")).clicked() {
                        *replace = [false; 16];
                    }
                });
            });
            ui.add_space(6.0);
            ui.columns(4, |columns| {
                for (index, column) in columns.iter_mut().enumerate() {
                    let start = index as u8 * 4 + 1;
                    channel_column(
                        column,
                        format!("{start}–{}", start + 3),
                        start..=start + 3,
                        replace,
                    );
                }
            });
            let selected = replace.iter().filter(|value| **value).count();
            ui.add_space(2.0);
            ui.label(
                RichText::new(tr_args(
                    "{} channels selected",
                    &[&selected as &dyn std::fmt::Display],
                ))
                .size(10.5)
                .color(ACCENT),
            );
        });

        ui.add_space(10.0);
        self.buttons_ui(ui);
        ui.add_space(10.0);
        self.log_ui(ui);
    }

    fn log_ui(&mut self, ui: &mut egui::Ui) {
        let mut clear = false;
        // Same card metrics as the MKC/CBK log.
        egui::Frame::NONE
            .fill(BG_CARD)
            .stroke(egui::Stroke::new(1.0, Color32::from_gray(52)))
            .corner_radius(egui::CornerRadius::same(10))
            .inner_margin(egui::Margin::symmetric(14, 12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.set_min_height(20.0);
                    ui.label(RichText::new(tr("Log")).size(12.5).strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add_enabled(!self.log.is_empty(), egui::Button::new(tr("Clear")))
                            .clicked()
                        {
                            clear = true;
                        }
                    });
                });

                // Fixed height: the log must not resize the page when
                // pack/validate messages arrive.
                let height = 88.0;
                let rows = self.log.len().max(1);
                egui::ScrollArea::vertical()
                    .id_salt("mkg_log")
                    .max_height(height)
                    .min_scrolled_height(height)
                    .auto_shrink([false, false])
                    .stick_to_bottom(true)
                    .show_rows(ui, 16.0, rows, |ui, range| {
                        if self.log.is_empty() {
                            ui.label(
                                RichText::new(tr("Ready when you are."))
                                    .size(11.0)
                                    .color(DIM),
                            );
                            return;
                        }
                        for line in &self.log[range] {
                            let color = if line.error {
                                Color32::from_rgb(255, 120, 120)
                            } else {
                                Color32::from_rgb(128, 210, 158)
                            };
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&line.text)
                                        .monospace()
                                        .size(10.5)
                                        .color(color),
                                )
                                .truncate(),
                            )
                            .on_hover_text(&line.text);
                        }
                    });
            });
        if clear {
            self.log.clear();
        }
    }

    fn buttons_ui(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let pack = egui::Button::new(
                RichText::new(tr("Pack .mkg"))
                    .size(13.5)
                    .strong()
                    .color(Color32::from_gray(12)),
            )
            .fill(ACCENT)
            .corner_radius(8)
            .min_size(egui::vec2(160.0, 34.0));
            if ui.add(pack).clicked() {
                self.run_pack();
            }
            let validate_button =
                egui::Button::new(RichText::new(tr("Validate output")).size(12.5))
                    .fill(Color32::from_gray(30))
                    .stroke(egui::Stroke::new(1.0, Color32::from_gray(60)))
                    .min_size(egui::vec2(145.0, 34.0));
            if ui.add(validate_button).clicked() {
                let Some(output) = self.output.clone() else {
                    self.push_log(tr("Choose an output file"), true);
                    return;
                };
                let result = validate(&output);
                let error = result.is_err();
                let message = match result {
                    Ok(status) => status,
                    Err(error) => format!("{error:#}"),
                };
                self.push_log(message, error);
            }
        });
    }
}

fn card(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::NONE
        .fill(BG_CARD)
        .stroke(egui::Stroke::new(1.0, Color32::from_gray(52)))
        .corner_radius(egui::CornerRadius::same(10))
        .inner_margin(egui::Margin::symmetric(14, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        });
}

fn file_row(
    ui: &mut egui::Ui,
    label: String,
    value: Option<&Path>,
    fallback: &str,
    button: String,
) -> bool {
    let mut clicked = false;
    let label_width = 64.0;
    let button_width = 136.0;
    let gap = 8.0;
    let row_width = ui.available_width();
    let path_width = (row_width - label_width - button_width - gap * 2.0).max(60.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        ui.add_sized(
            [label_width, 26.0],
            egui::Label::new(RichText::new(label).size(11.5).color(DIM)),
        );
        let text = value
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| fallback.to_owned());
        let color = if value.is_some() {
            Color32::from_gray(225)
        } else {
            Color32::from_gray(115)
        };
        ui.add_sized(
            [path_width, 26.0],
            egui::Label::new(RichText::new(text).size(11.5).color(color)).truncate(),
        );
        let button = egui::Button::new(RichText::new(button).size(11.5))
            .fill(Color32::from_gray(30))
            .stroke(egui::Stroke::new(1.0, Color32::from_gray(58)));
        if ui.add_sized([button_width, 26.0], button).clicked() {
            clicked = true;
        }
    });
    clicked
}

fn channel_column(
    ui: &mut egui::Ui,
    title: String,
    channels: std::ops::RangeInclusive<u8>,
    replace: &mut [bool; 16],
) {
    ui.label(
        RichText::new(title)
            .size(10.8)
            .color(Color32::from_gray(160)),
    );
    ui.add_space(3.0);
    ui.spacing_mut().item_spacing.y = 2.0;
    for channel in channels {
        let index = channel as usize - 1;
        if channel == DRUM_CHANNEL {
            let mut off = false;
            ui.horizontal(|ui| {
                ui.add_enabled(false, egui::Checkbox::new(&mut off, tr("Channel 10")));
                ui.label(
                    RichText::new(tr("Drums (always MIDI)"))
                        .size(9.5)
                        .color(Color32::from_gray(115)),
                );
            });
        } else {
            ui.checkbox(
                &mut replace[index],
                tr_args("Channel {}", &[&channel as &dyn std::fmt::Display]),
            );
        }
    }
}
