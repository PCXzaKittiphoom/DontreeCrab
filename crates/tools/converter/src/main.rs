//! DontreeCrab Tools: one window for the MKC/CBK batch converter, the
//! single-file MKG packer, the GTMID packer and the KMID/MIDI info viewer.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::{self, RichText};
use karaoke_player::i18n::{self, tr};
use mkc_gui::MkcWindow;

mod gtmid_page;
mod kmid_page;
mod mkp_page;
mod notice;
mod theme;
use gtmid_page::GtmidWindow;
use kmid_page::KmidWindow;
use mkp_page::MkpWindow;
use notice::{StartupNotice, ToolsPrefs};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    MkcCbk,
    Mkg,
    Gtmid,
    Mkp,
    KmidInfo,
}

/// Per-page palette so each converter tab has its own identity.
fn tab_palette(tab: Tab) -> &'static theme::Palette {
    match tab {
        Tab::MkcCbk => &theme::BLUE,
        Tab::Mkg => &theme::YELLOW,
        Tab::Gtmid => &theme::ORANGE,
        Tab::Mkp => &theme::TEAL,
        Tab::KmidInfo => &theme::PURPLE,
    }
}

struct ToolsApp {
    tab: Tab,
    mkc: MkcWindow,
    mkg: mkg_pack::MkgWindow,
    gtmid: GtmidWindow,
    mkp: MkpWindow,
    kmid: KmidWindow,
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
            mkp: MkpWindow::default(),
            kmid: KmidWindow::default(),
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
        theme::apply_theme(ui, &theme::TOOLS);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.label(
                RichText::new("DontreeCrab Tools")
                    .size(19.0)
                    .strong()
                    .color(theme::TOOLS.text),
            );
            ui.add_space(14.0);
            for (tab, label) in [
                (Tab::MkcCbk, tr("MKC / CBK")),
                (Tab::Mkg, tr("MKG")),
                (Tab::Gtmid, tr("GTMID")),
                (Tab::Mkp, tr("MKP")),
                (Tab::KmidInfo, tr("KMID Info")),
            ] {
                let palette = tab_palette(tab);
                if theme::tab_button(ui, palette, &label, self.tab == tab).clicked() {
                    self.tab = tab;
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let can_reset = match self.tab {
                    Tab::Gtmid => self.gtmid.can_reset(),
                    Tab::Mkp => self.mkp.can_reset(),
                    Tab::KmidInfo => self.kmid.can_reset(),
                    Tab::MkcCbk | Tab::Mkg => false,
                };
                ui.add_enabled_ui(can_reset, |ui| {
                    if theme::dark_button(
                        ui,
                        &theme::TOOLS,
                        &tr("Defaults"),
                        egui::vec2(108.0, 32.0),
                    )
                    .clicked()
                    {
                        match self.tab {
                            Tab::Gtmid => self.gtmid.reset_defaults(),
                            Tab::Mkp => self.mkp.reset_defaults(),
                            Tab::KmidInfo => self.kmid.reset_defaults(),
                            Tab::MkcCbk | Tab::Mkg => {}
                        }
                    }
                });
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
            Tab::Mkp => {
                self.mkp.add_dropped(dropped);
            }
            Tab::KmidInfo => {
                if let Some(path) = dropped.into_iter().next() {
                    self.kmid.set_source(path);
                }
            }
        }
    }
}

impl eframe::App for ToolsApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if self.notice.is_open() {
            ui.painter()
                .rect_filled(ui.max_rect(), 0.0, theme::TOOLS.bg);
            self.notice.show(&ctx, &mut self.prefs);
            return;
        }
        self.mkc.poll();
        self.mkp.poll(&ctx);
        self.handle_drops(&ctx);
        ui.painter()
            .rect_filled(ui.max_rect(), 0.0, theme::TOOLS.bg);
        theme::apply_theme(ui, &theme::TOOLS);

        egui::Panel::top("tools_tabs")
            .frame(
                egui::Frame::NONE
                    .fill(theme::TOOLS.sidebar)
                    .inner_margin(egui::Margin::symmetric(20, 10)),
            )
            .show(ui, |ui| self.tabs(ui));

        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(theme::TOOLS.bg)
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
                Tab::Mkp => {
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| self.mkp.ui(ui));
                }
                Tab::KmidInfo => {
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| self.kmid.ui(ui));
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

#[cfg(test)]
mod tests {
    use super::*;

    fn input() -> egui::RawInput {
        let mut raw = egui::RawInput::default();
        raw.screen_rect = Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(880.0, 730.0),
        ));
        raw
    }

    fn assert_inside_width(output: &egui::FullOutput, width: f32, label: &str) {
        for clipped in &output.shapes {
            let rect = clipped.shape.visual_bounding_rect();
            assert!(
                !rect.is_finite() || (rect.left() >= -1.0 && rect.right() <= width + 1.0),
                "{label} overflows horizontally: {rect:?}"
            );
        }
    }

    fn assert_inside(output: &egui::FullOutput, width: f32, height: f32, label: &str) {
        for clipped in &output.shapes {
            let rect = clipped.shape.visual_bounding_rect();
            assert!(
                !rect.is_finite()
                    || (rect.left() >= -1.0
                        && rect.right() <= width + 1.0
                        && rect.bottom() <= height + 1.0),
                "{label} overflows: {rect:?}"
            );
        }
    }

    fn render_page(
        ctx: &egui::Context,
        palette: &theme::Palette,
        add: impl FnOnce(&mut egui::Ui),
    ) -> egui::FullOutput {
        let mut add = Some(add);
        ctx.run_ui(input(), |ui| {
            egui::CentralPanel::default()
                .frame(
                    egui::Frame::NONE
                        .fill(palette.bg)
                        .inner_margin(egui::Margin::symmetric(20, 14)),
                )
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            if let Some(add) = add.take() {
                                add(ui);
                            }
                        });
                });
        })
    }

    fn synthetic_midi() -> Vec<u8> {
        let track: &[u8] = &[
            0x00, 0xFF, 0x51, 0x03, 0x07, 0xA1, 0x20, 0x00, 0x90, 0x3C, 0x64, 0x83, 0x60, 0x80,
            0x3C, 0x00, 0x00, 0xFF, 0x2F, 0x00,
        ];
        let mut midi = b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x00\x60".to_vec();
        midi.extend_from_slice(b"MTrk");
        midi.extend_from_slice(&(track.len() as u32).to_be_bytes());
        midi.extend_from_slice(track);
        midi
    }

    #[test]
    fn tools_tabs_use_per_page_accents() {
        assert_eq!(tab_palette(Tab::MkcCbk).accent, theme::BLUE.accent);
        assert_eq!(tab_palette(Tab::Mkg).accent, theme::YELLOW.accent);
        assert_eq!(tab_palette(Tab::Gtmid).accent, theme::ORANGE.accent);
        assert_eq!(tab_palette(Tab::Mkp).accent, theme::TEAL.accent);
        assert_eq!(tab_palette(Tab::KmidInfo).accent, theme::PURPLE.accent);
        let ctx = egui::Context::default();
        let mut app = ToolsApp::new(None);
        let mut output = ctx.run_ui(input(), |ui| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE.fill(theme::TOOLS.bg))
                .show(ui, |ui| app.tabs(ui));
        });
        assert!(!output.shapes.is_empty());
        assert_inside(&output, 880.0, 730.0, "Tools tabs");
        output.textures_delta.clear();
    }

    #[test]
    fn converter_pages_render_with_theme() {
        let ctx = egui::Context::default();
        let mut gtmid = GtmidWindow::default();
        gtmid.set_source(PathBuf::from(r"C:\Songs\demo.mid"));
        gtmid.set_audio(0, PathBuf::from(r"C:\Songs\guitar.ogg"));
        let mut output = render_page(&ctx, &theme::ORANGE, |ui| gtmid.ui(ui));
        assert!(!output.shapes.is_empty());
        assert_inside_width(&output, 880.0, "GTMID page");
        output.textures_delta.clear();

        let path = std::env::temp_dir().join(format!(
            "dontreecrab-tools-render-{}.mid",
            std::process::id()
        ));
        std::fs::write(&path, synthetic_midi()).unwrap();
        let ctx = egui::Context::default();
        let mut kmid = KmidWindow::default();
        kmid.set_source(path.clone());
        let mut output = render_page(&ctx, &theme::PURPLE, |ui| kmid.ui(ui));
        assert!(!output.shapes.is_empty());
        assert_inside_width(&output, 880.0, "KMID page");
        output.textures_delta.clear();
        let _ = std::fs::remove_file(path);

        let mut mkp = MkpWindow::default();
        let mut output = render_page(&ctx, &theme::TEAL, |ui| mkp.ui(ui));
        assert!(!output.shapes.is_empty());
        assert_inside_width(&output, 880.0, "MKP page");
        output.textures_delta.clear();
    }

    #[test]
    fn startup_notice_renders_with_theme() {
        let ctx = egui::Context::default();
        let mut prefs = ToolsPrefs::default();
        let mut notice = StartupNotice::new(true);
        let mut output = ctx.run_ui(input(), |ui| {
            let ctx = ui.ctx().clone();
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE.fill(theme::TOOLS.bg))
                .show(ui, |ui| {
                    ui.painter()
                        .rect_filled(ui.max_rect(), 0.0, theme::TOOLS.bg);
                    notice.show(&ctx, &mut prefs);
                });
        });
        assert!(!output.shapes.is_empty());
        assert_inside(&output, 880.0, 730.0, "Startup notice");
        output.textures_delta.clear();
    }
}
