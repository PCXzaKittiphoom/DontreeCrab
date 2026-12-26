//! DontreeCrab MP4 Metadata Editor.
//!
//! Opens an `.mp4` file, plays its audio/video preview, edits the
//! audio metadata (title, artist, key, BPM, language, year, creator and
//! channel mode) and writes the metadata atoms back without re-encoding.

// Release builds are GUI programs: no console window appears when launched.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[allow(dead_code)]
mod theme;
mod video;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use eframe::egui::{self, Align, Color32, FontFamily, FontId, Layout, Pos2, Rect, RichText, Sense};
use karaoke_player::audio::{self, AudioHandle, Command, OutputOptions, Player};
use karaoke_player::i18n::{self, tr, tr_args};
use karaoke_player::mp4::{self, Mp4AudioMode, Mp4Info, Mp4Metadata};
use karaoke_player::settings::Settings;
use karaoke_player::soundfont;

use crate::video::VideoPreview;

const KEY_OPTIONS: &[&str] = &[
    "C", "Cm", "C#", "C#m", "D", "Dm", "Eb", "Ebm", "E", "Em", "F", "Fm", "F#", "F#m", "G", "Gm",
    "Ab", "Abm", "A", "Am", "Bb", "Bbm", "B", "Bm",
];
const LANGUAGE_OPTIONS: &[&str] = &[
    "DEFAULT",
    "THAI",
    "ENGLISH",
    "JAPANESE",
    "CHINESE",
    "KOREAN",
    "LAO",
    "VIETNAMESE",
    "INDONESIAN",
    "MALAY",
];

fn main() -> eframe::Result<()> {
    i18n::init();
    i18n::set_language(&Settings::load().language);
    let file = std::env::args().nth(1);
    let title = tr("MP4 Metadata Editor");
    let icon = eframe::icon_data::from_png_bytes(include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../logo/MP4METADATA_LOGO.png"
    )))
    .expect("valid MP4 Metadata Editor icon");
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_icon(icon)
            .with_title(title)
            .with_inner_size([960.0, 560.0])
            .with_min_inner_size([760.0, 460.0])
            .with_resizable(true),
        ..Default::default()
    };
    eframe::run_native(
        "MP4 Metadata Editor",
        options,
        Box::new(move |cc| {
            install_fonts(&cc.egui_ctx);
            theme::install_style(&cc.egui_ctx);
            let mut app = Mp4MetadataEditor::default();
            if let Some(file) = file {
                app.open_path(PathBuf::from(file));
            }
            Ok(Box::new(app))
        }),
    )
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
    fonts.font_data.insert(
        "sarabun_bold".to_owned(),
        Arc::new(egui::FontData::from_static(include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/fonts/Sarabun-Bold.ttf"
        )))),
    );
    fonts.font_data.insert(
        "lucide".to_owned(),
        Arc::new(egui::FontData::from_static(include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/fonts/lucide.ttf"
        )))),
    );
    for family in [FontFamily::Proportional, FontFamily::Monospace] {
        fonts
            .families
            .entry(family)
            .or_default()
            .insert(0, "sarabun".to_owned());
    }
    fonts
        .families
        .insert(FontFamily::Name("icons".into()), vec!["lucide".to_owned()]);
    fonts.families.insert(
        FontFamily::Name("bold".into()),
        vec!["sarabun_bold".to_owned()],
    );
    ctx.set_fonts(fonts);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PreviewChannelMode {
    Stereo,
    Left,
    Right,
}

impl PreviewChannelMode {
    fn label(self) -> String {
        match self {
            Self::Stereo => "LR",
            Self::Left => "CH L",
            Self::Right => "CH R",
        }
        .to_owned()
    }

    fn next(self) -> Self {
        match self {
            Self::Stereo => Self::Left,
            Self::Left => Self::Right,
            Self::Right => Self::Stereo,
        }
    }

    /// `(stereo, vocal_right)` for the player.
    fn layout(self) -> (bool, bool) {
        match self {
            Self::Stereo => (true, false),
            Self::Left => (false, false),
            Self::Right => (false, true),
        }
    }

    fn from_audio_mode(mode: Mp4AudioMode) -> Self {
        match mode {
            Mp4AudioMode::DualMonoLeft => Self::Left,
            Mp4AudioMode::DualMonoRight => Self::Right,
            Mp4AudioMode::Auto | Mp4AudioMode::Stereo => Self::Stereo,
        }
    }
}

#[derive(Clone)]
struct MetadataForm {
    title: String,
    artist: String,
    key: String,
    bpm: String,
    language: String,
    year: String,
    creator: String,
    audio_mode: Mp4AudioMode,
}

impl Default for MetadataForm {
    fn default() -> Self {
        Self::from_metadata(&Mp4Metadata::default())
    }
}

impl MetadataForm {
    fn from_metadata(metadata: &Mp4Metadata) -> Self {
        let bpm = if (metadata.bpm - metadata.bpm.round()).abs() < 0.001 {
            format!("{:.0}", metadata.bpm)
        } else {
            format!("{:.2}", metadata.bpm)
                .trim_end_matches('0')
                .trim_end_matches('.')
                .to_owned()
        };
        Self {
            title: metadata.title.clone(),
            artist: metadata.artist.clone(),
            key: metadata.key.clone(),
            bpm,
            language: metadata.language.clone(),
            year: metadata
                .year
                .map(|year| year.to_string())
                .unwrap_or_default(),
            creator: metadata.creator.clone(),
            audio_mode: metadata.audio_mode,
        }
    }

    fn to_metadata(&self) -> Result<Mp4Metadata, String> {
        let bpm: f64 = self
            .bpm
            .trim()
            .parse()
            .map_err(|_| tr("BPM must be a number"))?;
        let year = if self.year.trim().is_empty() {
            None
        } else {
            Some(
                self.year
                    .trim()
                    .parse::<i32>()
                    .map_err(|_| tr("Year must be a number"))?,
            )
        };
        let raw_language = self.language.trim();
        let language = if raw_language.is_empty() || raw_language.eq_ignore_ascii_case("DEFAULT") {
            String::new()
        } else if let Some(option) = LANGUAGE_OPTIONS
            .iter()
            .find(|option| option.eq_ignore_ascii_case(raw_language))
        {
            (*option).to_owned()
        } else {
            raw_language.to_owned()
        };
        let mut metadata = Mp4Metadata {
            title: self.title.clone(),
            artist: self.artist.clone(),
            key: self.key.clone(),
            bpm,
            language,
            year,
            creator: self.creator.clone(),
            audio_mode: self.audio_mode,
        };
        metadata.sanitise();
        Ok(metadata)
    }
}

struct PreviewPlayback {
    handle: AudioHandle,
    position: Arc<AtomicU64>,
}

struct StatusMessage {
    text: String,
    error: bool,
}

struct Mp4MetadataEditor {
    path: Option<PathBuf>,
    info: Option<Mp4Info>,
    song: Option<karaoke_player::Song>,
    form: MetadataForm,
    video: VideoPreview,
    preview_mode: PreviewChannelMode,
    playback: Option<PreviewPlayback>,
    playing: bool,
    paused: bool,
    position_us: u64,
    status: Option<StatusMessage>,
}

impl Default for Mp4MetadataEditor {
    fn default() -> Self {
        Self {
            path: None,
            info: None,
            song: None,
            form: MetadataForm::default(),
            video: VideoPreview::new(),
            preview_mode: PreviewChannelMode::Stereo,
            playback: None,
            playing: false,
            paused: false,
            position_us: 0,
            status: None,
        }
    }
}

impl Mp4MetadataEditor {
    fn duration_us(&self) -> u64 {
        self.info.as_ref().map(|info| info.duration_us).unwrap_or(0)
    }

    fn track_details(&self) -> Option<String> {
        let info = self.info.as_ref()?;
        Some(if info.has_video {
            tr_args(
                "{} audio track(s), {} video track(s) · no lyrics",
                &[
                    &info.audio_tracks as &dyn std::fmt::Display,
                    &info.video_tracks as &dyn std::fmt::Display,
                ],
            )
        } else {
            tr_args(
                "{} audio track(s) · audio only · no lyrics",
                &[&info.audio_tracks as &dyn std::fmt::Display],
            )
        })
    }

    fn open_path(&mut self, path: PathBuf) {
        let is_mp4 = path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| extension.eq_ignore_ascii_case("mp4"));
        if !is_mp4 {
            self.stop_playback(false);
            self.video.clear();
            self.path = None;
            self.info = None;
            self.song = None;
            self.form = MetadataForm::default();
            self.position_us = 0;
            self.playing = false;
            self.paused = false;
            self.status = Some(StatusMessage {
                text: tr("Open an MP4 file first"),
                error: true,
            });
            return;
        }
        self.stop_playback(false);
        self.video.clear();
        match open_file(&path) {
            Ok((info, song)) => {
                self.preview_mode = PreviewChannelMode::from_audio_mode(info.metadata.audio_mode);
                self.form = MetadataForm::from_metadata(&info.metadata);
                self.path = Some(path.clone());
                self.position_us = 0;
                self.info = Some(info);
                self.song = Some(song);
                self.playing = false;
                self.paused = false;
                if self.info.as_ref().is_some_and(|info| info.has_video) {
                    self.video.start(&path, 0, true, None);
                }
                self.status = Some(StatusMessage {
                    text: tr("File opened"),
                    error: false,
                });
            }
            Err(error) => {
                self.path = None;
                self.info = None;
                self.song = None;
                self.form = MetadataForm::default();
                self.position_us = 0;
                self.playing = false;
                self.paused = false;
                self.status = Some(StatusMessage {
                    text: format!("{error:#}"),
                    error: true,
                });
            }
        }
    }

    fn open_dialog(&mut self) {
        let picked = rfd::FileDialog::new()
            .add_filter(tr("MP4 video/audio").as_str(), &["mp4"])
            .add_filter(tr("All files").as_str(), &["*"])
            .pick_file();
        if let Some(path) = picked {
            self.open_path(path);
        }
    }

    fn save(&mut self) {
        let Some(path) = self.path.clone() else {
            self.status = Some(StatusMessage {
                text: tr("Open an MP4 file first"),
                error: true,
            });
            return;
        };
        let metadata = match self.form.to_metadata() {
            Ok(metadata) => metadata,
            Err(message) => {
                self.status = Some(StatusMessage {
                    text: message,
                    error: true,
                });
                return;
            }
        };
        match mp4::save_metadata(&path, &metadata) {
            Ok(()) => {
                if let Some(info) = &mut self.info {
                    info.metadata = metadata.clone();
                }
                self.form = MetadataForm::from_metadata(&metadata);
                self.status = Some(StatusMessage {
                    text: tr("Metadata saved"),
                    error: false,
                });
            }
            Err(error) => {
                self.status = Some(StatusMessage {
                    text: format!("{error:#}"),
                    error: true,
                });
            }
        }
    }

    fn cycle_preview_mode(&mut self) {
        self.preview_mode = self.preview_mode.next();
        if let Some(playback) = &self.playback {
            let (stereo, vocal_right) = self.preview_mode.layout();
            let _ = playback.handle.commands.send(Command::SetMediaLayout {
                stereo,
                vocal_right,
                auto: false,
            });
        }
    }

    fn start_playback(&mut self) {
        if self.playing {
            return;
        }
        if self.paused
            && self.playback.is_some()
            && let Some(path) = self.path.clone()
        {
            if let Some(playback) = &self.playback {
                let _ = playback.handle.commands.send(Command::Play);
            }
            if self.info.as_ref().is_some_and(|info| info.has_video) {
                let clock = self
                    .playback
                    .as_ref()
                    .map(|playback| Arc::clone(&playback.position));
                self.video.start(&path, self.position_us, false, clock);
            }
            self.playing = true;
            self.paused = false;
            return;
        }
        let Some(path) = self.path.clone() else {
            self.status = Some(StatusMessage {
                text: tr("Open an MP4 file first"),
                error: true,
            });
            return;
        };
        let Some(song) = self.song.clone() else {
            return;
        };
        let duration = self.duration_us();
        if duration > 0 && self.position_us >= duration {
            self.position_us = 0;
        }
        let start_us = self.position_us;
        let mode = self.preview_mode;
        let (stereo, vocal_right) = mode.layout();
        let position = Arc::new(AtomicU64::new(0));
        let position_for_audio = Arc::clone(&position);
        let media_path = path.clone();
        let speed_song = song.clone();
        let handle = match audio::start(
            move |rate, _channels| {
                let font = soundfont::silent()?;
                let mut player = Player::new(&speed_song, font, rate, 0)?;
                player.set_midi_options(audio::MidiOptions {
                    metronome: false,
                    metronome_hihat: false,
                    ..Default::default()
                });
                player.set_vocal_auto(false);
                player.open_media(&media_path)?;
                player.set_media_stereo(stereo);
                player.set_vocal_right(vocal_right);
                Ok(player)
            },
            position_for_audio,
            &OutputOptions::default(),
        ) {
            Ok(handle) => handle,
            Err(error) => {
                self.status = Some(StatusMessage {
                    text: tr_args("audio: {}", &[&format!("{error:#}")]),
                    error: true,
                });
                return;
            }
        };
        let commands = handle.commands.clone();
        let _ = commands.send(Command::SetEffectSends {
            midi_effects: false,
            rev_inst: 0.0,
            cho_inst: 0.0,
            rev_drum: 0.0,
            cho_drum: 0.0,
        });
        // Seek starts playback at the chosen position. Seek(0) also enters the
        // playing state, so one command covers both start and resume.
        let _ = commands.send(Command::Seek(start_us));
        let _ = commands.send(Command::Play);
        if self.info.as_ref().is_some_and(|info| info.has_video) {
            self.video
                .start(&path, start_us, false, Some(Arc::clone(&position)));
        }
        self.playback = Some(PreviewPlayback { handle, position });
        self.playing = true;
        self.paused = false;
    }

    fn pause_playback(&mut self) {
        if !self.playing {
            return;
        }
        if let Some(playback) = &self.playback {
            let _ = playback.handle.commands.send(Command::Pause);
        }
        self.video.stop();
        self.playing = false;
        self.paused = true;
    }

    fn toggle_play_pause(&mut self) {
        if self.playing {
            self.pause_playback();
        } else {
            self.start_playback();
        }
    }

    /// Stop decoded audio and the video decoder. `reset` rewinds to 00:00.
    fn stop_playback(&mut self, reset: bool) {
        if let Some(playback) = self.playback.take() {
            let _ = playback.handle.commands.send(Command::Stop);
        }
        self.playing = false;
        self.paused = false;
        if reset {
            self.position_us = 0;
            self.video.stop();
            if let Some(path) = self.path.clone()
                && self.info.as_ref().is_some_and(|info| info.has_video)
            {
                self.video.start(&path, 0, true, None);
            }
        } else {
            self.video.stop();
        }
    }

    fn refresh_still_image(&mut self) {
        if self.playing {
            return;
        }
        let Some(path) = self.path.clone() else {
            return;
        };
        if self.info.as_ref().is_some_and(|info| info.has_video) {
            self.video.start(&path, self.position_us, true, None);
        }
    }

    fn update_playback(&mut self, ctx: &egui::Context) {
        let duration = self.duration_us();
        if self.playing
            && let Some(playback) = &self.playback
        {
            let position = playback.position.load(Ordering::Relaxed);
            self.position_us = if duration > 0 {
                position.min(duration)
            } else {
                position
            };
        }
        if self.playing && duration > 0 && self.position_us >= duration {
            self.stop_playback(false);
            self.position_us = duration;
        }
        self.video.update(ctx);
        if self.playing {
            ctx.request_repaint_after(Duration::from_millis(16));
        }
    }

    fn draw_toolbar(&mut self, ui: &mut egui::Ui) {
        let p = &theme::ORANGE;
        egui::Panel::top("mp4_metadata_toolbar")
            .show_separator_line(false)
            .frame(
                egui::Frame::NONE
                    .fill(p.sidebar)
                    .inner_margin(egui::Margin::symmetric(14, 9)),
            )
            .show(ui, |ui| {
                theme::apply_theme(ui, p);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let title = tr("MP4 Metadata Editor");
                    let title_galley = ui.painter().layout_no_wrap(
                        title,
                        FontId::new(15.5, FontFamily::Name("bold".into())),
                        p.accent,
                    );
                    let (title_rect, _) = ui.allocate_exact_size(
                        egui::vec2(title_galley.size().x, 30.0),
                        Sense::hover(),
                    );
                    ui.painter().galley(
                        Pos2::new(
                            title_rect.left(),
                            title_rect.center().y - title_galley.size().y * 0.5 + 4.0,
                        ),
                        title_galley,
                        p.accent,
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        if theme::primary_button(ui, p, &tr("Save"), egui::vec2(84.0, 30.0))
                            .clicked()
                        {
                            self.save();
                        }
                        if theme::dark_button(ui, p, &tr("Open"), egui::vec2(78.0, 30.0)).clicked()
                        {
                            self.open_dialog();
                        }
                        let mode_label = self.preview_mode.label();
                        if theme::toggle_button(
                            ui,
                            p,
                            &mode_label,
                            self.preview_mode != PreviewChannelMode::Stereo,
                            egui::vec2(66.0, 30.0),
                        )
                        .on_hover_text(tr("Preview channel mode"))
                        .clicked()
                        {
                            self.cycle_preview_mode();
                        }
                    });
                });
                ui.add_space(6.0);
                let path_text = self
                    .path
                    .as_ref()
                    .map(|path| path.display().to_string())
                    .unwrap_or_else(|| tr("Open an MP4 file to edit its metadata."));
                let width = ui.available_width();
                let response = theme::path_box(ui, p, width, &path_text, self.path.is_none());
                if self.path.is_some() {
                    let _ = response.on_hover_text(path_text);
                }
                let rect = ui.max_rect();
                ui.painter().hline(
                    rect.x_range(),
                    rect.bottom() + 8.0,
                    egui::Stroke::new(1.0, p.border),
                );
            });
    }

    fn draw_preview_panel(&mut self, ui: &mut egui::Ui) {
        let p = &theme::ORANGE;
        egui::Panel::left("mp4_metadata_preview")
            .resizable(true)
            .default_size(500.0)
            .min_size(340.0)
            .max_size(680.0)
            .show_separator_line(false)
            .frame(
                egui::Frame::NONE
                    .fill(p.bg)
                    .inner_margin(egui::Margin::symmetric(12, 12)),
            )
            .show(ui, |ui| {
                theme::apply_theme(ui, p);
                let outer_width = ui.available_width();
                let outer_height = ui.available_height();
                let card_width = (outer_width - 22.0).max(120.0);
                let card_height = (outer_height - 22.0).max(120.0);
                egui::Frame::NONE
                    .fill(p.card)
                    .stroke(egui::Stroke::new(1.0, p.border))
                    .corner_radius(10.0)
                    .inner_margin(egui::Margin::same(10))
                    .show(ui, |ui| {
                        ui.set_min_size(egui::vec2(card_width, card_height));
                        ui.set_max_width(card_width);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(tr("Video preview"))
                                    .size(12.0)
                                    .strong()
                                    .color(p.accent),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(RichText::new("MP4").size(10.5).strong().color(p.muted));
                            });
                        });
                        ui.add_space(6.0);
                        let preview_height = (card_height - 78.0).max(100.0);
                        let (rect, _) = ui.allocate_exact_size(
                            egui::vec2(ui.available_width(), preview_height),
                            Sense::hover(),
                        );
                        let painter = ui.painter_at(rect);
                        painter.rect_filled(rect, 8.0, Color32::BLACK);
                        painter.rect_stroke(
                            rect,
                            8.0,
                            egui::Stroke::new(1.0, p.border),
                            egui::StrokeKind::Inside,
                        );
                        if let Some(texture) = self.video.texture() {
                            let size = texture.size_vec2();
                            let inner = rect.shrink(2.0);
                            if size.x > 0.0
                                && size.y > 0.0
                                && inner.width() > 0.0
                                && inner.height() > 0.0
                            {
                                let scale = (inner.width() / size.x).min(inner.height() / size.y);
                                let target = Rect::from_center_size(inner.center(), size * scale);
                                painter.image(
                                    texture.id(),
                                    target,
                                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                    Color32::WHITE,
                                );
                            }
                        } else {
                            let (glyph, text, icon_color) = if self.path.is_none() {
                                ("\u{e13c}", tr("Video preview"), p.muted)
                            } else if self.info.as_ref().is_some_and(|info| info.has_video) {
                                ("\u{e13c}", tr("Video preview"), p.muted)
                            } else {
                                ("\u{e122}", tr("Audio-only file"), p.muted)
                            };
                            let icon_center = Pos2::new(rect.center().x, rect.center().y - 14.0);
                            painter.circle_filled(icon_center, 18.0, p.control);
                            painter.circle_stroke(
                                icon_center,
                                18.0,
                                egui::Stroke::new(1.0, p.border_strong),
                            );
                            let galley = painter.layout_no_wrap(
                                glyph.to_owned(),
                                FontId::new(16.0, FontFamily::Name("icons".into())),
                                icon_color,
                            );
                            painter.galley(icon_center - galley.size() * 0.5, galley, icon_color);
                            painter.text(
                                Pos2::new(rect.center().x, rect.center().y + 20.0),
                                egui::Align2::CENTER_CENTER,
                                text,
                                FontId::proportional(13.0),
                                p.muted,
                            );
                        }
                        if let Some(error) = self.video.error() {
                            let error_rect = Rect::from_min_size(
                                Pos2::new(rect.left() + 10.0, rect.bottom() - 26.0),
                                egui::vec2(rect.width() - 20.0, 20.0),
                            );
                            let painter = ui.painter_at(error_rect);
                            painter.rect_filled(
                                error_rect,
                                4.0,
                                Color32::from_rgba_unmultiplied(0, 0, 0, 190),
                            );
                            painter.text(
                                error_rect.center(),
                                egui::Align2::CENTER_CENTER,
                                error,
                                FontId::proportional(11.0),
                                p.error,
                            );
                        }
                        ui.add_space(8.0);
                        egui::Frame::NONE
                            .fill(p.input)
                            .stroke(egui::Stroke::new(1.0, p.border))
                            .corner_radius(8.0)
                            .inner_margin(egui::Margin::symmetric(8, 6))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    let has_file = self.path.is_some();
                                    let (glyph, tip) = if self.playing {
                                        ("\u{e12e}", tr("Pause"))
                                    } else {
                                        ("\u{e13c}", tr("Play"))
                                    };
                                    if icon_button(
                                        ui,
                                        p,
                                        glyph,
                                        egui::vec2(40.0, 32.0),
                                        has_file,
                                        true,
                                    )
                                    .on_hover_text(tip)
                                    .clicked()
                                    {
                                        self.toggle_play_pause();
                                    }
                                    if icon_button(
                                        ui,
                                        p,
                                        "\u{e167}",
                                        egui::vec2(38.0, 32.0),
                                        has_file,
                                        false,
                                    )
                                    .on_hover_text(tr("Stop"))
                                    .clicked()
                                    {
                                        self.stop_playback(true);
                                    }
                                    timecode_box(ui, p, self.position_us);
                                    let duration = self.duration_us() as f64 / 1_000_000.0;
                                    let mut seconds = self.position_us as f64 / 1_000_000.0;
                                    let duration_label_width = 40.0;
                                    let slider_width =
                                        (ui.available_width() - duration_label_width - 6.0)
                                            .max(60.0);
                                    let enabled = has_file && duration > 0.0;
                                    let response = time_slider(
                                        ui,
                                        p,
                                        &mut seconds,
                                        duration,
                                        slider_width,
                                        enabled,
                                    );
                                    if response.changed() {
                                        self.position_us =
                                            (seconds.max(0.0) * 1_000_000.0).round() as u64;
                                        if self.playing || self.paused {
                                            self.stop_playback(false);
                                        }
                                        self.refresh_still_image();
                                    }
                                    ui.label(
                                        RichText::new(format_time(self.duration_us()))
                                            .size(11.0)
                                            .color(p.muted),
                                    );
                                });
                            });
                    });
            });
    }

    fn draw_metadata_panel(&mut self, ui: &mut egui::Ui) {
        let p = &theme::ORANGE;
        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(p.bg)
                    .inner_margin(egui::Margin::symmetric(12, 12)),
            )
            .show(ui, |ui| {
                theme::apply_theme(ui, p);
                let outer_width = ui.available_width();
                let outer_height = ui.available_height();
                let inner_width = (outer_width - 30.0).max(120.0);
                let inner_height = (outer_height - 26.0).max(120.0);
                egui::Frame::NONE
                    .fill(p.card)
                    .stroke(egui::Stroke::new(1.0, p.border))
                    .corner_radius(10.0)
                    .inner_margin(egui::Margin::symmetric(14, 12))
                    .show(ui, |ui| {
                        ui.set_min_size(egui::vec2(inner_width, inner_height));
                        ui.set_max_width(inner_width);
                        ui.label(
                            RichText::new(tr("Video metadata"))
                                .size(14.5)
                                .strong()
                                .color(p.accent),
                        );
                        ui.add_space(4.0);
                        ui.separator();
                        ui.add_space(4.0);
                        let has_file = self.path.is_some();
                        if !has_file {
                            ui.label(
                                RichText::new(tr("Open an MP4 file to edit its metadata."))
                                    .size(11.5)
                                    .color(p.muted),
                            );
                            ui.add_space(4.0);
                        }
                        let scroll_height = ui.available_height().max(80.0);
                        egui::ScrollArea::vertical()
                            .id_salt("mp4_metadata_fields_scroll")
                            .auto_shrink([false, false])
                            .max_height(scroll_height)
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.spacing_mut().interact_size.y = 30.0;
                                ui.spacing_mut().button_padding = egui::vec2(8.0, 5.0);
                                ui.add_enabled_ui(has_file, |ui| {
                                    let width = ui.available_width();
                                    let gap = 10.0;
                                    let half = ((width - gap) / 2.0).max(80.0);
                                    text_field(ui, p, &tr("Title"), &mut self.form.title, width);
                                    ui.add_space(8.0);
                                    text_field(ui, p, &tr("Artist"), &mut self.form.artist, width);
                                    ui.add_space(8.0);
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = gap;
                                        key_field(ui, p, &tr("Key"), &mut self.form.key, half);
                                        text_field(ui, p, &tr("BPM"), &mut self.form.bpm, half);
                                    });
                                    ui.add_space(8.0);
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = gap;
                                        language_field(
                                            ui,
                                            p,
                                            &tr("Language"),
                                            &mut self.form.language,
                                            half,
                                        );
                                        text_field(ui, p, &tr("Year"), &mut self.form.year, half);
                                    });
                                    ui.add_space(8.0);
                                    text_field(
                                        ui,
                                        p,
                                        &tr("Creator"),
                                        &mut self.form.creator,
                                        width,
                                    );
                                    ui.add_space(8.0);
                                    ui.vertical(|ui| {
                                        ui.spacing_mut().item_spacing.y = 3.0;
                                        field_label(ui, p, &tr("Audio mode"), width);
                                        ui.spacing_mut().combo_height = 180.0;
                                        egui::ComboBox::from_id_salt("mp4_audio_mode")
                                            .width(width)
                                            .selected_text(tr(self.form.audio_mode.label()))
                                            .show_ui(ui, |ui| {
                                                for mode in Mp4AudioMode::ALL {
                                                    ui.selectable_value(
                                                        &mut self.form.audio_mode,
                                                        mode,
                                                        tr(mode.label()),
                                                    );
                                                }
                                            });
                                    });
                                });
                            });
                    });
            });
    }

    fn draw_status_bar(&mut self, ui: &mut egui::Ui) {
        let p = &theme::ORANGE;
        let details = self.track_details();
        let status = self
            .status
            .as_ref()
            .map(|status| (status.text.clone(), status.error));
        egui::Panel::bottom("mp4_metadata_status")
            .show_separator_line(false)
            .frame(
                egui::Frame::NONE
                    .fill(p.sidebar)
                    .inner_margin(egui::Margin::symmetric(14, 7)),
            )
            .show(ui, |ui| {
                theme::apply_theme(ui, p);
                let width = ui.available_width();
                let left_width = (width * 0.56).max(120.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.allocate_ui_with_layout(
                        egui::vec2(left_width, 18.0),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            ui.set_width(left_width);
                            if let Some((text, error)) = &status {
                                let (dot, _) =
                                    ui.allocate_exact_size(egui::vec2(8.0, 16.0), Sense::hover());
                                ui.painter().circle_filled(
                                    dot.center(),
                                    3.5,
                                    if *error { p.error } else { p.success },
                                );
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(text).size(11.5).color(if *error {
                                            p.error
                                        } else {
                                            p.success
                                        }),
                                    )
                                    .truncate(),
                                );
                            }
                        },
                    );
                    let right_width = ui.available_width().max(80.0);
                    ui.allocate_ui_with_layout(
                        egui::vec2(right_width, 18.0),
                        Layout::right_to_left(Align::Center),
                        |ui| {
                            ui.set_width(right_width);
                            if let Some(details) = &details {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(details).size(10.5).color(p.muted),
                                    )
                                    .truncate(),
                                );
                            }
                        },
                    );
                });
            });
    }
}

fn open_file(path: &Path) -> anyhow::Result<(Mp4Info, karaoke_player::Song)> {
    let bytes = std::fs::read(path)?;
    let info = mp4::read_info(&bytes)?;
    let song = mp4::load_song(path)?;
    Ok((info, song))
}

fn field_label(ui: &mut egui::Ui, p: &theme::Palette, label: &str, width: f32) {
    ui.add_sized(
        [width, 16.0],
        egui::Label::new(RichText::new(label).size(11.5).color(p.muted)),
    );
}

fn text_field(ui: &mut egui::Ui, p: &theme::Palette, label: &str, value: &mut String, width: f32) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 3.0;
        field_label(ui, p, label, width);
        let enabled = ui.is_enabled();
        ui.add_sized(
            [width, 30.0],
            egui::TextEdit::singleline(value)
                .text_color(if enabled { p.text } else { p.muted })
                .background_color(p.input)
                .margin(egui::Margin::symmetric(8, 5)),
        );
    });
}

fn language_field(
    ui: &mut egui::Ui,
    p: &theme::Palette,
    label: &str,
    value: &mut String,
    width: f32,
) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 3.0;
        field_label(ui, p, label, width);
        let current = value.trim().to_owned();
        let mut options: Vec<String> = LANGUAGE_OPTIONS
            .iter()
            .map(|option| (*option).to_owned())
            .collect();
        if !current.is_empty()
            && !options
                .iter()
                .any(|option| option.eq_ignore_ascii_case(&current))
        {
            options.insert(0, current.clone());
        }
        let initial = if current.is_empty() {
            "DEFAULT".to_owned()
        } else if let Some(option) = options
            .iter()
            .find(|option| option.eq_ignore_ascii_case(&current))
        {
            option.clone()
        } else {
            current
        };
        let mut selected = initial.clone();
        ui.spacing_mut().combo_height = 260.0;
        egui::ComboBox::from_id_salt("mp4_language")
            .width(width)
            .selected_text(selected.clone())
            .show_ui(ui, |ui| {
                for option in &options {
                    ui.selectable_value(&mut selected, option.clone(), option.as_str());
                }
            });
        if selected != initial {
            *value = if selected == "DEFAULT" {
                String::new()
            } else {
                selected
            };
        }
    });
}

fn key_field(ui: &mut egui::Ui, p: &theme::Palette, label: &str, value: &mut String, width: f32) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 3.0;
        field_label(ui, p, label, width);
        let initial = value.trim().to_owned();
        let mut options: Vec<String> = KEY_OPTIONS
            .iter()
            .map(|option| (*option).to_owned())
            .collect();
        if !initial.is_empty()
            && !options
                .iter()
                .any(|option| option.eq_ignore_ascii_case(&initial))
        {
            options.insert(0, initial.clone());
        }
        let mut selected = initial.clone();
        let display = if selected.is_empty() {
            "-".to_owned()
        } else {
            selected.clone()
        };
        ui.spacing_mut().combo_height = 260.0;
        egui::ComboBox::from_id_salt("mp4_key")
            .width(width)
            .selected_text(display)
            .show_ui(ui, |ui| {
                for option in &options {
                    ui.selectable_value(&mut selected, option.clone(), option.as_str());
                }
            });
        if selected != initial {
            *value = selected;
        }
    });
}

fn timecode_box(ui: &mut egui::Ui, p: &theme::Palette, us: u64) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(58.0, 30.0), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 6.0, p.sidebar);
    painter.rect_stroke(
        rect,
        6.0,
        egui::Stroke::new(1.0, p.border_strong),
        egui::StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        format_time(us),
        FontId::new(12.5, FontFamily::Monospace),
        p.text,
    );
}

/// Transport slider: a dark rail with an orange progress fill and grip.
fn time_slider(
    ui: &mut egui::Ui,
    p: &theme::Palette,
    value: &mut f64,
    duration: f64,
    width: f32,
    enabled: bool,
) -> egui::Response {
    let sense = if enabled {
        Sense::click_and_drag()
    } else {
        Sense::hover()
    };
    let (rect, mut response) = ui.allocate_exact_size(egui::vec2(width, 24.0), sense);
    if enabled {
        response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    let rail = Rect::from_min_max(
        Pos2::new(rect.left() + 4.0, rect.center().y - 3.0),
        Pos2::new(rect.right() - 4.0, rect.center().y + 3.0),
    );
    let painter = ui.painter();
    painter.rect_filled(rail, 3.0, p.input);
    painter.rect_stroke(
        rail,
        3.0,
        egui::Stroke::new(1.0, p.border),
        egui::StrokeKind::Inside,
    );
    let fraction = if duration > 0.0 {
        (*value / duration).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let x = rail.left() + rail.width() * fraction as f32;
    if fraction > 0.0 {
        let lit = Rect::from_min_max(rail.min, Pos2::new(x, rail.max.y));
        painter.rect_filled(lit, 3.0, if enabled { p.accent_soft } else { p.border });
    }
    let lit = enabled && (response.hovered() || response.dragged());
    let handle = Rect::from_center_size(Pos2::new(x, rect.center().y), egui::vec2(8.0, 18.0));
    let handle_fill = if !enabled {
        p.border
    } else if lit {
        p.accent
    } else {
        p.text
    };
    painter.rect_filled(handle, 4.0, handle_fill);
    painter.rect_stroke(
        handle,
        4.0,
        egui::Stroke::new(
            1.0,
            if !enabled {
                p.border
            } else if lit {
                Color32::WHITE
            } else {
                p.border_strong
            },
        ),
        egui::StrokeKind::Inside,
    );
    if enabled
        && (response.clicked() || response.dragged())
        && let Some(pos) = response.interact_pointer_pos()
    {
        let next = ((pos.x - rail.left()) / rail.width()).clamp(0.0, 1.0);
        *value = duration * f64::from(next);
        response.mark_changed();
    }
    response
}

fn icon_button(
    ui: &mut egui::Ui,
    p: &theme::Palette,
    glyph: &str,
    size: egui::Vec2,
    enabled: bool,
    primary: bool,
) -> egui::Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };
    let hovered = response.hovered() && enabled;
    let (fill, stroke, color, stroke_width) = if !enabled {
        (p.input, p.border, p.muted, 1.0)
    } else if primary {
        (
            p.accent,
            if hovered { Color32::WHITE } else { p.accent },
            p.accent_ink,
            if hovered { 1.5 } else { 1.0 },
        )
    } else if hovered {
        (p.control_hover, p.accent_soft, p.text, 1.0)
    } else {
        (p.control, p.border_strong, p.text, 1.0)
    };
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 7.0, fill);
    painter.rect_stroke(
        rect,
        7.0,
        egui::Stroke::new(stroke_width, stroke),
        egui::StrokeKind::Inside,
    );
    let galley = painter.layout_no_wrap(
        glyph.to_owned(),
        FontId::new(17.0, FontFamily::Name("icons".into())),
        color,
    );
    painter.galley(rect.center() - galley.size() * 0.5, galley, color);
    response
}

fn format_time(us: u64) -> String {
    let seconds = us / 1_000_000;
    format!("{:02}:{:02}", seconds / 60, seconds % 60)
}

impl Mp4MetadataEditor {
    fn draw(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let p = &theme::ORANGE;
        theme::apply_theme(ui, p);
        ui.painter().rect_filled(ui.max_rect(), 0.0, p.bg);
        self.update_playback(&ctx);
        self.draw_toolbar(ui);
        self.draw_status_bar(ui);
        self.draw_preview_panel(ui);
        self.draw_metadata_panel(ui);
    }
}

impl eframe::App for Mp4MetadataEditor {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.draw(ui);
        if self.playing {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn form_round_trips_metadata_and_validates_numbers() {
        let metadata = Mp4Metadata {
            title: "  Title  ".to_owned(),
            artist: "Artist".to_owned(),
            key: "Am".to_owned(),
            bpm: 128.0,
            language: "th".to_owned(),
            year: Some(2026),
            creator: "Creator".to_owned(),
            audio_mode: Mp4AudioMode::DualMonoRight,
        };
        let form = MetadataForm::from_metadata(&metadata);
        assert_eq!(form.bpm, "128");
        assert_eq!(form.year, "2026");
        let saved = form.to_metadata().unwrap();
        assert_eq!(saved.title, "Title");
        assert_eq!(saved.artist, "Artist");
        assert_eq!(saved.key, "Am");
        assert_eq!(saved.bpm, 128.0);
        assert_eq!(saved.year, Some(2026));
        assert_eq!(saved.audio_mode, Mp4AudioMode::DualMonoRight);

        let mut default_language = form.clone();
        default_language.language = "DEFAULT".to_owned();
        assert_eq!(default_language.to_metadata().unwrap().language, "");
        default_language.language = "thai".to_owned();
        assert_eq!(default_language.to_metadata().unwrap().language, "THAI");
        default_language.language = "th".to_owned();
        assert_eq!(default_language.to_metadata().unwrap().language, "th");

        let mut bad = form.clone();
        bad.bpm = "fast".to_owned();
        assert!(bad.to_metadata().is_err());
        bad = form.clone();
        bad.year = "soon".to_owned();
        assert!(bad.to_metadata().is_err());

        let mut defaults = MetadataForm::default();
        defaults.bpm = "9999".to_owned();
        assert_eq!(defaults.to_metadata().unwrap().bpm, 300.0);
        assert_eq!(format_time(65_900_000), "01:05");
    }

    #[test]
    fn key_options_match_the_lyrics_editor() {
        assert_eq!(KEY_OPTIONS.len(), 24);
        for key in [
            "C", "Cm", "C#", "C#m", "D", "Dm", "Eb", "Ebm", "E", "Em", "F", "Fm", "F#", "F#m", "G",
            "Gm", "Ab", "Abm", "A", "Am", "Bb", "Bbm", "B", "Bm",
        ] {
            assert!(KEY_OPTIONS.contains(&key), "missing key option {key}");
        }
    }

    #[test]
    fn rejects_non_mp4_files() {
        let mut app = Mp4MetadataEditor::default();
        app.open_path(PathBuf::from("song.m4a"));
        assert!(app.info.is_none());
        assert!(app.path.is_none());
        assert!(app.status.as_ref().is_some_and(|status| status.error));
    }

    #[test]
    fn open_mp4_shows_a_video_preview_frame() {
        let ffmpeg = PathBuf::from(video::ffmpeg_executable());
        if !ffmpeg.is_file() {
            return;
        }
        let dir =
            std::env::temp_dir().join(format!("dontreecrab-mp4-editor-ui-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("preview.mp4");
        let generated = std::process::Command::new(&ffmpeg)
            .args([
                "-y",
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc=size=320x240:rate=10",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=0.6",
                "-t",
                "0.6",
                "-c:v",
                "libopenh264",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
                "-b:a",
                "64k",
                "-shortest",
            ])
            .arg(&path)
            .status()
            .map(|status| status.success())
            .unwrap_or(false);
        if !generated {
            let _ = std::fs::remove_dir_all(&dir);
            return;
        }
        let mut app = Mp4MetadataEditor::default();
        app.open_path(path.clone());
        assert!(app.info.as_ref().is_some_and(|info| info.has_video));
        assert_eq!(app.form.bpm, "120");
        let ctx = egui::Context::default();
        let mut raw = egui::RawInput::default();
        raw.screen_rect = Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(960.0, 560.0)));
        for step in 0..60 {
            raw.time = Some(step as f64 * 0.03);
            let mut output = ctx.run_ui(raw.clone(), |ui| {
                ui.set_min_size(egui::vec2(960.0, 560.0));
                app.draw(ui);
            });
            output.textures_delta.clear();
            if app.video.texture().is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        assert!(
            app.video.texture().is_some(),
            "video preview did not render: {:?}",
            app.video.error()
        );
        app.stop_playback(true);
        app.video.clear();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn editor_layout_renders_without_a_file() {
        let ctx = egui::Context::default();
        let mut raw = egui::RawInput::default();
        raw.screen_rect = Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(960.0, 560.0)));
        raw.time = Some(0.0);
        let mut app = Mp4MetadataEditor::default();
        for time in [0.0, 0.1] {
            raw.time = Some(time);
            let mut output = ctx.run_ui(raw.clone(), |ui| {
                ui.set_min_size(egui::vec2(960.0, 560.0));
                app.draw(ui);
            });
            for clipped in &output.shapes {
                let rect = clipped.shape.visual_bounding_rect();
                if rect.is_finite() {
                    assert!(
                        rect.left() >= -1.0
                            && rect.right() <= 961.0
                            && rect.top() >= -1.0
                            && rect.bottom() <= 561.0,
                        "MP4 editor overflows: {rect:?}"
                    );
                }
            }
            output.textures_delta.clear();
        }
    }

    #[test]
    fn editor_layout_renders_with_a_file_open() {
        let ctx = egui::Context::default();
        let mut raw = egui::RawInput::default();
        raw.screen_rect = Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(960.0, 560.0)));
        let mut app = Mp4MetadataEditor::default();
        app.path = Some(PathBuf::from(
            r"D:\Videos\A long karaoke video name for the preview.mp4",
        ));
        let metadata = Mp4Metadata {
            title: "Sample song".to_owned(),
            artist: "Sample artist".to_owned(),
            key: "C".to_owned(),
            bpm: 120.0,
            language: "THAI".to_owned(),
            year: Some(2026),
            creator: "Sample creator".to_owned(),
            audio_mode: Mp4AudioMode::DualMonoLeft,
        };
        app.info = Some(Mp4Info {
            metadata: metadata.clone(),
            duration_us: 65_000_000,
            has_video: true,
            audio_tracks: 1,
            video_tracks: 1,
        });
        app.form = MetadataForm::from_metadata(&metadata);
        app.status = Some(StatusMessage {
            text: tr("Metadata saved"),
            error: false,
        });
        for time in [0.0, 0.1] {
            raw.time = Some(time);
            let mut output = ctx.run_ui(raw.clone(), |ui| {
                ui.set_min_size(egui::vec2(960.0, 560.0));
                app.draw(ui);
            });
            for clipped in &output.shapes {
                let rect = clipped.shape.visual_bounding_rect();
                if rect.is_finite() {
                    assert!(
                        rect.left() >= -1.0
                            && rect.right() <= 961.0
                            && rect.top() >= -1.0
                            && rect.bottom() <= 561.0,
                        "MP4 editor overflows with a file open: {rect:?}"
                    );
                }
            }
            output.textures_delta.clear();
        }
    }
}
