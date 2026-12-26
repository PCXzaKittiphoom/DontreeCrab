//! Startup notice shown before the converter tools can be used.
//!
//! The "don't show again" preference lives in its own `tools.json` so it
//! cannot overwrite the player's `settings.json` when both run at once.

use std::path::{Path, PathBuf};

use eframe::egui::{self, RichText};
use karaoke_player::i18n::tr;
use serde::{Deserialize, Serialize};

use crate::theme;

/// English source text; the Thai translation lives in `locales/th.po`.
pub const NOTICE_TEXT: &str = "DontreeCrab Tools: MKG (Midi Karaoke OGG) and GTMID (Guitar MIDI) may only be used with works you created yourself or are otherwise entitled to use.\n\nWe do not support or accept any use of this program's audio files or recordings for improper purposes, including copying or importing audio or recordings from other programs without permission, such as XMK (eXtreme Karaoke), SIBKL (SIBSIB Karaoke) and SOG (Sonic Karaoke), or any program used to distribute or produce content without the copyright owner's permission.\n\nAnyone who uses it in such a way, or modifies it for those purposes, is solely responsible for their own actions; the developers and contributors accept no liability.";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ToolsPrefs {
    /// Show the startup notice on the next launch.
    pub show_startup_notice: bool,
}

impl Default for ToolsPrefs {
    fn default() -> Self {
        Self {
            show_startup_notice: true,
        }
    }
}

impl ToolsPrefs {
    pub fn load() -> Self {
        let Some(path) = Self::config_path() else {
            return Self::default();
        };
        Self::load_from(&path)
    }

    fn load_from(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> anyhow::Result<()> {
        let Some(path) = Self::config_path() else {
            return Ok(());
        };
        self.save_to(&path)
    }

    fn save_to(&self, path: &Path) -> anyhow::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let text = serde_json::to_string_pretty(self)?;
        std::fs::write(path, text)?;
        Ok(())
    }

    fn config_path() -> Option<PathBuf> {
        karaoke_player::settings::Settings::config_dir().map(|dir| dir.join("tools.json"))
    }
}

/// Modal shown once before the converter is usable.
pub struct StartupNotice {
    open: bool,
    dont_show: bool,
}

impl StartupNotice {
    pub fn new(show: bool) -> Self {
        Self {
            open: show,
            dont_show: false,
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Draw the modal. Pressing the confirm button closes it and persists the
    /// checkbox choice.
    pub fn show(&mut self, ctx: &egui::Context, prefs: &mut ToolsPrefs) {
        if !self.open {
            return;
        }
        let mut accepted = false;
        let p = &theme::BLUE;
        let frame = egui::Frame::NONE
            .fill(p.card)
            .stroke(egui::Stroke::new(1.0, p.border_strong))
            .corner_radius(10.0)
            .inner_margin(egui::Margin::symmetric(18, 14));
        egui::Modal::new(egui::Id::unique("tools_startup_notice"))
            .frame(frame)
            .show(ctx, |ui| {
                theme::apply_theme(ui, p);
                ui.set_width(700.0);
                ui.label(
                    RichText::new(tr("Important notice"))
                        .size(18.0)
                        .strong()
                        .color(theme::WARNING),
                );
                ui.add_space(8.0);
                let (line, _) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), 1.0),
                    egui::Sense::hover(),
                );
                ui.painter().rect_filled(line, 0.0, p.border);
                ui.add_space(8.0);
                theme::input_frame(ui, p, |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("tools_notice_body")
                        .max_height(160.0)
                        .min_scrolled_height(160.0)
                        .auto_shrink([false, false])
                        .scroll_bar_visibility(
                            egui::scroll_area::ScrollBarVisibility::AlwaysVisible,
                        )
                        .show(ui, |ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(tr(NOTICE_TEXT)).size(11.5).color(p.text),
                                )
                                .wrap(),
                            );
                        });
                });
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    theme::checkbox(ui, p, &mut self.dont_show, &tr("Don't show this again"));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if theme::primary_button(
                            ui,
                            p,
                            &tr("I understand"),
                            egui::vec2(118.0, 32.0),
                        )
                        .clicked()
                        {
                            accepted = true;
                        }
                    });
                });
            });
        if accepted {
            self.open = false;
            prefs.show_startup_notice = !self.dont_show;
            let _ = prefs.save();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_path(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "dontreecrab-tools-{name}-{}.json",
            std::process::id()
        ))
    }

    #[test]
    fn preferences_round_trip() {
        let path = temp_path("prefs");
        let prefs = ToolsPrefs {
            show_startup_notice: false,
        };
        prefs.save_to(&path).unwrap();
        assert!(!ToolsPrefs::load_from(&path).show_startup_notice);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn a_missing_or_corrupt_file_shows_the_notice() {
        let path = temp_path("corrupt");
        let _ = std::fs::remove_file(&path);
        assert!(ToolsPrefs::load_from(&path).show_startup_notice);
        std::fs::write(&path, "{ not json").unwrap();
        assert!(ToolsPrefs::load_from(&path).show_startup_notice);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn hidden_notice_stays_closed() {
        let prefs = ToolsPrefs {
            show_startup_notice: false,
        };
        assert!(!StartupNotice::new(prefs.show_startup_notice).is_open());
    }
}
