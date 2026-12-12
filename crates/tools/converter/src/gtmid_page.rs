//! GTMID page: one MIDI source plus 1–3 live guitar Ogg tracks.

use std::path::{Path, PathBuf};

use eframe::egui::{self, Color32, RichText};
use karaoke_player::i18n::{tr, tr_args};
use karaoke_player::{LoadOptions, gtmid};

const ACCENT: Color32 = Color32::from_rgb(255, 150, 64);
const DIM: Color32 = Color32::from_gray(145);
const BG_CARD: Color32 = Color32::from_rgb(17, 17, 21);

const GUITAR_NAMES: [&str; 8] = [
    "25 Acoustic Guitar (nylon)",
    "26 Acoustic Guitar (steel)",
    "27 Electric Guitar (jazz)",
    "28 Electric Guitar (clean)",
    "29 Electric Guitar (muted)",
    "30 Overdriven Guitar",
    "31 Distortion Guitar",
    "32 Guitar Harmonics",
];

pub struct GtmidWindow {
    source: Option<PathBuf>,
    audio: [Option<PathBuf>; 3],
    output: Option<PathBuf>,
    log: Vec<(String, bool)>,
}

impl Default for GtmidWindow {
    fn default() -> Self {
        Self {
            source: None,
            audio: [None, None, None],
            output: None,
            log: Vec::new(),
        }
    }
}

impl GtmidWindow {
    pub fn set_source(&mut self, path: PathBuf) {
        self.output = Some(path.with_extension(gtmid::GTMID_EXTENSION));
        self.source = Some(path.clone());
        self.log.clear();
        self.log.push((
            tr_args("Source: {}", &[&path.display() as &dyn std::fmt::Display]),
            false,
        ));
    }

    pub fn set_audio(&mut self, slot: usize, path: PathBuf) {
        if slot >= self.audio.len() {
            return;
        }
        self.audio[slot] = Some(path.clone());
        self.log.push((
            tr_args(
                "Audio {}: {}",
                &[
                    &(slot + 1) as &dyn std::fmt::Display,
                    &path.display() as &dyn std::fmt::Display,
                ],
            ),
            false,
        ));
    }

    /// Clear every song-specific field on the GTMID page.
    pub fn reset_defaults(&mut self) {
        self.source = None;
        self.audio = [None, None, None];
        self.output = None;
        self.log.clear();
    }

    pub fn next_empty_audio(&self) -> Option<usize> {
        self.audio.iter().position(Option::is_none)
    }

    fn push_log(&mut self, text: String, error: bool) {
        self.log.push((text, error));
        if self.log.len() > 200 {
            self.log.remove(0);
        }
    }

    fn run_pack(&mut self) {
        let Some(source) = self.source.clone() else {
            self.push_log(tr("Choose a MIDI/MKC/CBK source"), true);
            return;
        };
        let Some(output) = self.output.clone() else {
            self.push_log(tr("Choose an output file"), true);
            return;
        };
        if self.audio.iter().all(Option::is_none) {
            self.push_log(tr("Choose at least one guitar Ogg file"), true);
            return;
        }
        match gtmid::pack_song_slots(&source, &self.audio, &output, true, &LoadOptions::default()) {
            Ok(result) => {
                let message = tr_args(
                    "Wrote {} ({} bytes, {} audio track(s), {} lyric lines)",
                    &[
                        &result.output.display() as &dyn std::fmt::Display,
                        &result.bytes as &dyn std::fmt::Display,
                        &result.manifest.audio_slots.len() as &dyn std::fmt::Display,
                        &result.lyric_lines as &dyn std::fmt::Display,
                    ],
                );
                self.push_log(message, false);
            }
            Err(error) => self.push_log(format!("{error:#}"), true),
        }
    }

    fn run_validate(&mut self) {
        let Some(output) = self.output.clone() else {
            self.push_log(tr("Choose an output file"), true);
            return;
        };
        let result = (|| -> anyhow::Result<String> {
            let package = gtmid::read_package(&output)?;
            let manifest = package.manifest()?;
            manifest.validate()?;
            let slots = package.audio_slots()?;
            if slots.is_empty() || slots.len() > 3 {
                anyhow::bail!("GTMID needs 1–3 audio slots");
            }
            for (slot, bytes) in slots {
                let info = karaoke_player::mkg::probe_ogg(bytes)?;
                if !info.codec.eq_ignore_ascii_case("vorbis")
                    || info.sample_rate != 44_100
                    || info.channels != 2
                {
                    anyhow::bail!("{} must be 44100 Hz stereo Ogg Vorbis", slot.entry);
                }
            }
            Ok(tr_args(
                "OK: {} ({} bytes, {} audio track(s), guitar programs 25–32)",
                &[
                    &output.display() as &dyn std::fmt::Display,
                    &std::fs::metadata(&output)?.len() as &dyn std::fmt::Display,
                    &manifest.audio_slots.len() as &dyn std::fmt::Display,
                ],
            ))
        })();
        match result {
            Ok(message) => self.push_log(message, false),
            Err(error) => self.push_log(format!("{error:#}"), true),
        }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui) {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("GTMID").size(28.0).strong().color(ACCENT));
            ui.add_space(2.0);
            ui.vertical(|ui| {
                ui.label(RichText::new(tr("Guitar MIDI")).size(16.0).strong());
                ui.label(
                    RichText::new(tr(
                        "One MIDI source plus 1–3 guitar Ogg tracks; programs 25–32 are replaced automatically.",
                    ))
                    .size(10.5)
                    .color(DIM),
                );
            });
        });
        ui.add_space(4.0);

        self.file_card(ui);
        self.programs_card(ui);
        self.buttons(ui);
        self.log_ui(ui);
    }

    fn file_card(&mut self, ui: &mut egui::Ui) {
        card(ui, |ui| {
            let source = self.source.clone();
            file_row(
                ui,
                tr("Source"),
                source.as_deref(),
                &tr("No source"),
                tr("Choose source…"),
                |this| {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("Karaoke", &["mid", "midi", "kar", "mkc", "cbk"])
                        .pick_file()
                    {
                        this.set_source(path);
                    }
                },
                self,
            );
            for slot in 0..3 {
                let label = tr_args("Audio {}", &[&(slot + 1) as &dyn std::fmt::Display]);
                let current = self.audio[slot].clone();
                let button = if current.is_some() {
                    tr("Change OGG file…")
                } else {
                    tr("Add OGG file…")
                };
                file_row(
                    ui,
                    label,
                    current.as_deref(),
                    &tr("No guitar audio"),
                    button,
                    |this| {
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter("Ogg Vorbis", &["ogg"])
                            .pick_file()
                        {
                            this.set_audio(slot, path);
                        }
                    },
                    self,
                );
            }
            let output_path = self.output.clone();
            file_row(
                ui,
                tr("Output"),
                output_path.as_deref(),
                &tr("No output"),
                tr("Choose output…"),
                |this| {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("GTMID", &[gtmid::GTMID_EXTENSION])
                        .set_file_name("song.gtmid")
                        .save_file()
                    {
                        this.output = Some(path);
                    }
                },
                self,
            );
        });
    }

    fn programs_card(&self, ui: &mut egui::Ui) {
        card(ui, |ui| {
            ui.label(
                RichText::new(tr("Replaced GM guitar programs (fixed)"))
                    .size(12.5)
                    .strong(),
            );
            ui.label(
                RichText::new(tr(
                    "No MIDI channel selection is needed; notes are filtered by program change.",
                ))
                .size(10.5)
                .color(DIM),
            );
            ui.add_space(2.0);
            ui.columns(2, |columns| {
                for (index, name) in GUITAR_NAMES.iter().enumerate() {
                    let column = &mut columns[index % 2];
                    column.label(RichText::new(*name).size(11.0).color(DIM));
                }
            });
        });
    }

    fn buttons(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let pack = egui::Button::new(
                RichText::new(tr("Pack .gtmid"))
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
            let validate = egui::Button::new(RichText::new(tr("Validate output")).size(12.5))
                .fill(Color32::from_gray(30))
                .stroke(egui::Stroke::new(1.0, Color32::from_gray(60)))
                .min_size(egui::vec2(145.0, 34.0));
            if ui.add(validate).clicked() {
                self.run_validate();
            }
        });
    }

    fn log_ui(&mut self, ui: &mut egui::Ui) {
        let mut clear = false;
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
                let height = 88.0;
                let rows = self.log.len().max(1);
                egui::ScrollArea::vertical()
                    .id_salt("gtmid_log")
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
                        for (text, error) in &self.log[range] {
                            let color = if *error {
                                Color32::from_rgb(255, 120, 120)
                            } else {
                                Color32::from_rgb(128, 210, 158)
                            };
                            ui.add(
                                egui::Label::new(
                                    RichText::new(text).monospace().size(10.5).color(color),
                                )
                                .truncate(),
                            )
                            .on_hover_text(text);
                        }
                    });
            });
        if clear {
            self.log.clear();
        }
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
            add(ui);
        });
}

#[allow(clippy::too_many_arguments)]
fn file_row(
    ui: &mut egui::Ui,
    label: String,
    path: Option<&Path>,
    fallback: &str,
    button: String,
    mut choose: impl FnMut(&mut GtmidWindow),
    window: &mut GtmidWindow,
) {
    ui.horizontal(|ui| {
        ui.add_sized(
            [64.0, 24.0],
            egui::Label::new(RichText::new(label).size(11.5).color(DIM)),
        );
        let text = path
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| fallback.to_owned());
        let color = if path.is_some() {
            Color32::from_gray(225)
        } else {
            Color32::from_gray(115)
        };
        let width = (ui.available_width() - 150.0).max(80.0);
        ui.add_sized(
            [width, 24.0],
            egui::Label::new(RichText::new(text).size(11.5).color(color)).truncate(),
        );
        if ui
            .add_sized(
                [136.0, 26.0],
                egui::Button::new(RichText::new(button).size(11.5))
                    .fill(Color32::from_gray(30))
                    .stroke(egui::Stroke::new(1.0, Color32::from_gray(58))),
            )
            .clicked()
        {
            choose(window);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reset_defaults_clears_the_page() {
        let mut window = GtmidWindow::default();
        window.set_source(PathBuf::from(r"C:\Songs\song.mid"));
        window.set_audio(0, PathBuf::from(r"C:\Audio\guitar1.ogg"));
        window.set_audio(2, PathBuf::from(r"C:\Audio\guitar3.ogg"));
        window.output = Some(PathBuf::from(r"C:\Out\song.gtmid"));
        assert!(!window.log.is_empty());

        window.reset_defaults();
        assert!(window.source.is_none());
        assert_eq!(window.audio, [None, None, None]);
        assert!(window.output.is_none());
        assert!(window.log.is_empty());
    }
}
