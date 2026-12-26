//! GTMID page: one MIDI source plus 1–3 live guitar Ogg tracks.

use std::path::{Path, PathBuf};

use eframe::egui::{self, RichText};
use karaoke_player::i18n::{tr, tr_args};
use karaoke_player::{LoadOptions, gtmid};

use crate::theme::{self, Palette};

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

    /// True when a source or guitar audio file is on the page.
    pub fn can_reset(&self) -> bool {
        self.source.is_some() || self.audio.iter().any(Option::is_some)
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
        let p = &theme::ORANGE;
        theme::apply_theme(ui, p);
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing = egui::vec2(8.0, 0.0);

        theme::page_header(
            ui,
            p,
            "GTMID",
            &tr("Guitar MIDI"),
            &tr(
                "One MIDI source plus 1–3 guitar Ogg tracks; programs 25–32 are replaced automatically.",
            ),
        );
        ui.add_space(8.0);

        self.file_card(ui, p);
        ui.add_space(8.0);
        self.programs_card(ui, p);
        ui.add_space(8.0);
        self.buttons(ui, p);
        ui.add_space(8.0);
        self.log_ui(ui, p);
    }

    fn file_card(&mut self, ui: &mut egui::Ui, p: &Palette) {
        theme::card(ui, p, |ui| {
            let source = self.source.clone();
            file_row(
                ui,
                p,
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
            ui.add_space(6.0);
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
                    p,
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
                ui.add_space(6.0);
            }
            let output_path = self.output.clone();
            file_row(
                ui,
                p,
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

    fn programs_card(&self, ui: &mut egui::Ui, p: &Palette) {
        theme::card(ui, p, |ui| {
            theme::section_title(ui, p, &tr("Replaced GM guitar programs (fixed)"));
            ui.add_space(2.0);
            theme::section_note(
                ui,
                p,
                &tr("No MIDI channel selection is needed; notes are filtered by program change."),
            );
            ui.add_space(8.0);
            ui.columns(4, |columns| {
                for (index, name) in GUITAR_NAMES.iter().enumerate() {
                    let column = &mut columns[index % 4];
                    if index >= 4 {
                        column.add_space(5.0);
                    }
                    let cell_width = (column.available_width() - 18.0).max(60.0);
                    egui::Frame::NONE
                        .fill(p.control)
                        .stroke(egui::Stroke::new(1.0, p.border))
                        .corner_radius(5.0)
                        .inner_margin(egui::Margin::symmetric(8, 4))
                        .show(column, |ui| {
                            ui.set_min_width(cell_width);
                            ui.add(
                                egui::Label::new(RichText::new(*name).size(10.5).color(p.text))
                                    .truncate(),
                            );
                        });
                }
            });
        });
    }

    fn buttons(&mut self, ui: &mut egui::Ui, p: &Palette) {
        ui.horizontal(|ui| {
            if theme::primary_button(ui, p, &tr("Pack .gtmid"), egui::vec2(160.0, 34.0)).clicked() {
                self.run_pack();
            }
            if theme::accent_button(ui, p, &tr("Validate output"), egui::vec2(145.0, 34.0))
                .clicked()
            {
                self.run_validate();
            }
        });
    }

    fn log_ui(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let clear = theme::log_card(
            ui,
            p,
            "gtmid_log",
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

#[allow(clippy::too_many_arguments)]
fn file_row(
    ui: &mut egui::Ui,
    p: &Palette,
    label: String,
    path: Option<&Path>,
    fallback: &str,
    button: String,
    mut choose: impl FnMut(&mut GtmidWindow),
    window: &mut GtmidWindow,
) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.add_sized(
            [72.0, theme::PATH_HEIGHT],
            egui::Label::new(RichText::new(label).size(11.5).color(p.muted)),
        );
        let text = path
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| fallback.to_owned());
        let width = (ui.available_width() - 140.0 - 8.0).max(80.0);
        let response = theme::path_box(ui, p, width, &text, path.is_none());
        if path.is_some() {
            response.on_hover_text(&text);
        }
        if theme::dark_button(ui, p, &button, egui::vec2(140.0, theme::PATH_HEIGHT)).clicked() {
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
        assert!(!window.can_reset());
        window.set_source(PathBuf::from(r"C:\Songs\song.mid"));
        assert!(window.can_reset());
        window.set_audio(0, PathBuf::from(r"C:\Audio\guitar1.ogg"));
        window.set_audio(2, PathBuf::from(r"C:\Audio\guitar3.ogg"));
        window.output = Some(PathBuf::from(r"C:\Out\song.gtmid"));
        assert!(!window.log.is_empty());

        window.reset_defaults();
        assert!(!window.can_reset());
        assert!(window.source.is_none());
        assert_eq!(window.audio, [None, None, None]);
        assert!(window.output.is_none());
        assert!(window.log.is_empty());
    }
}
