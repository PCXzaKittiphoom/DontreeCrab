//! Graphical MKG (Midi Karaoke OGG) packer.
//!
//! The GUI lives in a library so both the standalone `mkg-pack-gui` binary
//! and the `mkg-pack gui` developer command share the same window.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Result, bail};
use eframe::egui::{self, RichText};
use karaoke_player::i18n::{self, tr, tr_args};
use karaoke_player::{LoadOptions, mkg};

/// Shared dark converter theme; MKG uses the yellow accent.
pub mod theme;

pub const DRUM_CHANNEL: u8 = 10;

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
    theme::install_style(ctx, &theme::MKG);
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
        let p = &theme::MKG;
        theme::apply_theme(ui, p);
        ui.painter().rect_filled(ui.max_rect(), 0.0, p.bg);

        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(p.bg)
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
        let p = &theme::MKG;
        theme::apply_theme(ui, p);
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing = egui::vec2(8.0, 0.0);

        theme::page_header(
            ui,
            p,
            "MKG",
            &tr("Midi Karaoke OGG"),
            &tr(
                "Midi Karaoke OGG: one MIDI file plus one full-mix Ogg Vorbis track. Channel 10 (drums) always stays on the MIDI side.",
            ),
        );
        ui.add_space(8.0);

        // Files
        theme::card(ui, p, |ui| {
            if file_row(
                ui,
                p,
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
            ui.add_space(6.0);
            let audio_button = if self.audio.is_some() {
                tr("Change OGG file…")
            } else {
                tr("Add OGG file…")
            };
            if file_row(
                ui,
                p,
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
            ui.add_space(6.0);
            if file_row(
                ui,
                p,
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

        ui.add_space(8.0);

        // Channels in four compact columns: 1-4, 5-8, 9-12, 13-16.
        let replace = &mut self.replace;
        theme::card(ui, p, |ui| {
            ui.horizontal(|ui| {
                theme::section_title(ui, p, &tr("Replaced MIDI channels"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if theme::dark_button(ui, p, &tr("Clear all"), egui::vec2(84.0, 24.0)).clicked()
                    {
                        *replace = [false; 16];
                    }
                });
            });
            ui.add_space(2.0);
            theme::section_note(
                ui,
                p,
                &tr(
                    "No channels are selected by default. Tick the channels the audio should replace.",
                ),
            );
            ui.add_space(8.0);
            ui.columns(4, |columns| {
                for (index, column) in columns.iter_mut().enumerate() {
                    let start = index as u8 * 4 + 1;
                    channel_column(
                        column,
                        p,
                        format!("{start}–{}", start + 3),
                        start..=start + 3,
                        replace,
                    );
                }
            });
            ui.add_space(6.0);
            let selected = replace.iter().filter(|value| **value).count();
            ui.label(
                RichText::new(tr_args(
                    "{} channels selected",
                    &[&selected as &dyn std::fmt::Display],
                ))
                .size(10.8)
                .color(p.accent),
            );
        });

        ui.add_space(8.0);
        self.buttons_ui(ui, p);
        ui.add_space(8.0);
        self.log_ui(ui, p);
    }

    fn log_ui(&mut self, ui: &mut egui::Ui, p: &theme::Palette) {
        let mut clear = false;
        // Same card metrics as the MKC/CBK log.
        theme::card(ui, p, |ui| {
            ui.horizontal(|ui| {
                ui.set_min_height(24.0);
                theme::section_title(ui, p, &tr("Log"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_enabled_ui(!self.log.is_empty(), |ui| {
                        if theme::dark_button(ui, p, &tr("Clear"), egui::vec2(68.0, 24.0)).clicked()
                        {
                            clear = true;
                        }
                    });
                });
            });
            ui.add_space(6.0);
            // Fixed height: the log must not resize the page when
            // pack/validate messages arrive.
            let height = 80.0;
            theme::input_frame(ui, p, |ui| {
                let rows = self.log.len().max(1);
                egui::ScrollArea::vertical()
                    .id_salt("mkg_log")
                    .max_height(height)
                    .min_scrolled_height(height)
                    .auto_shrink([false, false])
                    .stick_to_bottom(true)
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
                    .show_rows(ui, 16.0, rows, |ui, range| {
                        if self.log.is_empty() {
                            ui.label(
                                RichText::new(tr("Ready when you are."))
                                    .size(11.0)
                                    .color(p.muted),
                            );
                            return;
                        }
                        for line in &self.log[range] {
                            let color = if line.error { p.error } else { p.success };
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
        });
        if clear {
            self.log.clear();
        }
    }

    fn buttons_ui(&mut self, ui: &mut egui::Ui, p: &theme::Palette) {
        ui.horizontal(|ui| {
            if theme::primary_button(ui, p, &tr("Pack .mkg"), egui::vec2(160.0, 34.0)).clicked() {
                self.run_pack();
            }
            if theme::accent_button(ui, p, &tr("Validate output"), egui::vec2(145.0, 34.0))
                .clicked()
            {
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

fn file_row(
    ui: &mut egui::Ui,
    p: &theme::Palette,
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
            [label_width, theme::PATH_HEIGHT],
            egui::Label::new(RichText::new(label).size(11.5).color(p.muted)),
        );
        let text = value
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| fallback.to_owned());
        let response = theme::path_box(ui, p, path_width, &text, value.is_none());
        if value.is_some() {
            response.on_hover_text(text);
        }
        if theme::dark_button(ui, p, &button, egui::vec2(button_width, theme::PATH_HEIGHT))
            .clicked()
        {
            clicked = true;
        }
    });
    clicked
}

fn channel_column(
    ui: &mut egui::Ui,
    p: &theme::Palette,
    title: String,
    channels: std::ops::RangeInclusive<u8>,
    replace: &mut [bool; 16],
) {
    ui.label(RichText::new(title).size(10.8).color(p.muted));
    ui.add_space(4.0);
    ui.spacing_mut().item_spacing.y = 2.0;
    for channel in channels {
        let index = channel as usize - 1;
        if channel == DRUM_CHANNEL {
            ui.add_enabled_ui(false, |ui| {
                let mut off = false;
                theme::checkbox(ui, p, &mut off, &tr("Channel 10"));
            });
        } else {
            theme::checkbox(
                ui,
                p,
                &mut replace[index],
                &tr_args("Channel {}", &[&channel as &dyn std::fmt::Display]),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mkg_page_renders_with_theme() {
        let ctx = egui::Context::default();
        let mut raw = egui::RawInput::default();
        raw.screen_rect = Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(760.0, 640.0),
        ));
        let mut window = MkgWindow::new(None);
        window.set_source(PathBuf::from(r"C:\Songs\demo.mid"));
        window.replace[1] = true;
        window.replace[10] = true;
        window.push_log("demo.mid packed", false);
        let mut output = ctx.run_ui(raw, |ui| {
            egui::CentralPanel::default()
                .frame(
                    egui::Frame::NONE
                        .fill(theme::MKG.bg)
                        .inner_margin(egui::Margin::symmetric(22, 14)),
                )
                .show(ui, |ui| window.content_ui(ui));
        });
        assert!(!output.shapes.is_empty());
        for clipped in &output.shapes {
            let rect = clipped.shape.visual_bounding_rect();
            assert!(
                !rect.is_finite()
                    || (rect.left() >= -1.0 && rect.right() <= 761.0 && rect.bottom() <= 641.0),
                "MKG page overflows: {rect:?}"
            );
        }
        output.textures_delta.clear();
    }
}
