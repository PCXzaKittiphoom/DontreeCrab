//! DontreeCrab Tools: one window for the MKC/CBK batch converter and the
//! single-file MKG packer.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::{self, Color32, RichText};
use karaoke_player::i18n::{self, tr};
use mkc_gui::MkcWindow;

mod gtmid_page;
mod notice;
use gtmid_page::GtmidWindow;
use notice::{StartupNotice, ToolsPrefs};

const ACCENT: Color32 = Color32::from_rgb(64, 148, 255);
const MKG_ACCENT: Color32 = Color32::from_rgb(245, 200, 66);
const GTMID_ACCENT: Color32 = Color32::from_rgb(255, 150, 64);
const BG: Color32 = Color32::from_rgb(8, 8, 9);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    MkcCbk,
    Mkg,
    Gtmid,
}

/// Per-page accent so each converter tab has its own identity.
fn tab_accent(tab: Tab) -> Color32 {
    match tab {
        Tab::MkcCbk => ACCENT,
        Tab::Mkg => MKG_ACCENT,
        Tab::Gtmid => GTMID_ACCENT,
    }
}

struct ToolsApp {
    tab: Tab,
    mkc: MkcWindow,
    mkg: mkg_pack::MkgWindow,
    gtmid: GtmidWindow,
    prefs: ToolsPrefs,
    notice: StartupNotice,
}

impl ToolsApp {
    fn new(initial: Option<PathBuf>) -> Self {
        let prefs = ToolsPrefs::load();
        let mut app = Self {
            tab: Tab::MkcCbk,
            mkc: MkcWindow::default(),
            mkg: mkg_pack::MkgWindow::new(None),
            gtmid: GtmidWindow::default(),
            notice: StartupNotice::new(prefs.show_startup_notice),
            prefs,
        };
        if let Some(path) = initial {
            if path
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("ogg"))
            {
                app.tab = Tab::Mkg;
                app.mkg.set_audio(path);
            } else {
                app.mkc.set_input(path);
            }
        }
        app
    }

    fn tabs(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("DontreeCrab Tools").size(22.0).strong());
            ui.add_space(18.0);
            for (tab, label) in [
                (Tab::MkcCbk, tr("MKC / CBK")),
                (Tab::Mkg, tr("MKG")),
                (Tab::Gtmid, tr("GTMID")),
            ] {
                let selected = self.tab == tab;
                let accent = tab_accent(tab);
                let button = egui::Button::new(RichText::new(label).size(13.5).strong().color(
                    if selected {
                        Color32::WHITE
                    } else {
                        Color32::from_gray(150)
                    },
                ))
                .fill(if selected {
                    Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 54)
                } else {
                    Color32::TRANSPARENT
                })
                .stroke(if selected {
                    egui::Stroke::new(1.0, accent)
                } else {
                    egui::Stroke::NONE
                })
                .corner_radius(7)
                .min_size(egui::vec2(132.0, 30.0));
                if ui.add(button).clicked() {
                    self.tab = tab;
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let defaults = egui::Button::new(RichText::new(tr("Defaults")).size(13.0))
                    .fill(Color32::from_gray(24))
                    .stroke(egui::Stroke::new(1.0, Color32::from_gray(70)))
                    .corner_radius(7)
                    .min_size(egui::vec2(108.0, 30.0));
                if ui.add(defaults).clicked() {
                    self.gtmid.reset_defaults();
                }
            });
        });
    }

    fn handle_drops(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx.input(|input| {
            input
                .raw
                .dropped_files
                .iter()
                .map(|file| file.path().to_path_buf())
                .collect()
        });
        if dropped.is_empty() {
            return;
        }
        // Dropping an Ogg file from anywhere opens the MKG page: that is the
        // only page that needs an audio track.
        if self.tab == Tab::MkcCbk
            && dropped.iter().any(|path| {
                path.extension()
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("ogg"))
            })
        {
            self.tab = Tab::Mkg;
        }
        match self.tab {
            Tab::MkcCbk => {
                if let Some(path) = dropped.into_iter().next() {
                    self.mkc.set_input(path);
                }
            }
            Tab::Mkg => {
                for path in dropped {
                    let extension = path
                        .extension()
                        .map(|extension| extension.to_string_lossy().to_ascii_lowercase())
                        .unwrap_or_default();
                    match extension.as_str() {
                        "ogg" => self.mkg.set_audio(path),
                        "mid" | "midi" | "mkc" | "cbk" => self.mkg.set_source(path),
                        _ => {}
                    }
                }
            }
            Tab::Gtmid => {
                for path in dropped {
                    let extension = path
                        .extension()
                        .map(|extension| extension.to_string_lossy().to_ascii_lowercase())
                        .unwrap_or_default();
                    match extension.as_str() {
                        "mid" | "midi" | "kar" | "mkc" | "cbk" => self.gtmid.set_source(path),
                        "ogg" => {
                            let slot = self.gtmid.next_empty_audio().unwrap_or(0);
                            self.gtmid.set_audio(slot, path);
                        }
                        _ => {}
                    }
                }
            }
        }
    }
}

impl eframe::App for ToolsApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if self.notice.is_open() {
            ui.painter().rect_filled(ui.max_rect(), 0.0, BG);
            self.notice.show(&ctx, &mut self.prefs);
            return;
        }
        self.mkc.poll();
        self.handle_drops(&ctx);
        ui.painter().rect_filled(ui.max_rect(), 0.0, BG);

        egui::Panel::top("tools_tabs")
            .frame(
                egui::Frame::NONE
                    .fill(Color32::from_rgb(13, 13, 15))
                    .inner_margin(egui::Margin::symmetric(20, 10)),
            )
            .show(ui, |ui| self.tabs(ui));

        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(BG)
                    .inner_margin(egui::Margin::symmetric(20, 14)),
            )
            .show(ui, |ui| match self.tab {
                Tab::MkcCbk => {
                    self.mkc.handle_intents(&ctx);
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| mkc_gui::mkc_window_ui(ui, &mut self.mkc));
                }
                Tab::Mkg => {
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| self.mkg.content_ui(ui));
                }
                Tab::Gtmid => {
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| self.gtmid.ui(ui));
                }
            });

        if self.mkc.busy {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
    }
}

fn load_icon() -> egui::IconData {
    let bytes = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../logo/DontreeCrabConverter_LOGO.ico"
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
        rgba: [0, 0, 0, 0].repeat(16 * 16),
        width: 16,
        height: 16,
    }
}

fn main() -> eframe::Result<()> {
    i18n::init();
    let language = karaoke_player::settings::Settings::load().language;
    i18n::set_language(&language);
    let initial = std::env::args().nth(1).map(PathBuf::from);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(tr("DontreeCrab Tools"))
            .with_inner_size([880.0, 730.0])
            .with_min_inner_size([880.0, 730.0])
            .with_max_inner_size([880.0, 730.0])
            .with_resizable(false)
            .with_maximize_button(false)
            .with_icon(Arc::new(load_icon())),
        ..Default::default()
    };
    eframe::run_native(
        "DontreeCrab Tools",
        options,
        Box::new(|cc| {
            mkc_gui::install_theme(&cc.egui_ctx);
            Ok(Box::new(ToolsApp::new(initial)))
        }),
    )
}
