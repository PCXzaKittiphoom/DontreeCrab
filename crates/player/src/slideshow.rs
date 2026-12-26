//! Background slideshow engine shared by the main window, the secondary
//! display and the Settings preview.
//!
//! Images are decoded on a worker thread, the next slide is preloaded while
//! the current one is shown, and crossfades are drawn with an alpha-blended
//! second texture.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Duration;

use eframe::egui::{self, Color32, Painter, Rect};
use karaoke_player::i18n::{tr, tr_args};
use karaoke_player::settings::Settings;

pub const SLIDESHOW_IMAGE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "webp", "bmp"];
const MAX_SLIDE_SIDE: u32 = 2560;

pub fn is_supported_image(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| {
            SLIDESHOW_IMAGE_EXTENSIONS
                .iter()
                .any(|supported| ext.eq_ignore_ascii_case(supported))
        })
        .unwrap_or(false)
}

/// Sorted image files directly inside `folder` (non-recursive).
pub fn images_in_folder(folder: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut images: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| path.is_file() && is_supported_image(path))
        .collect();
    images.sort_by(|left, right| {
        left.file_name()
            .map(|name| name.to_string_lossy().to_lowercase())
            .cmp(
                &right
                    .file_name()
                    .map(|name| name.to_string_lossy().to_lowercase()),
            )
    });
    images
}

/// Appends a path to a slideshow list, ignoring duplicates.
pub fn add_unique_path(list: &mut Vec<PathBuf>, path: PathBuf) -> bool {
    if list.iter().any(|existing| existing == &path) {
        return false;
    }
    list.push(path);
    true
}

#[derive(Clone, Debug, PartialEq)]
pub struct SlideshowConfig {
    pub paths: Vec<PathBuf>,
    pub interval_secs: u32,
    pub shuffle: bool,
    pub crossfade: bool,
    pub crossfade_secs: f32,
}

impl SlideshowConfig {
    pub fn from_settings(settings: &Settings) -> Self {
        Self {
            paths: settings.background_slideshow.clone(),
            interval_secs: settings.background_slideshow_interval.clamp(3, 600),
            shuffle: settings.background_slideshow_shuffle,
            crossfade: settings.background_slideshow_crossfade,
            crossfade_secs: settings
                .background_slideshow_crossfade_seconds
                .clamp(0.2, 3.0),
        }
    }
}

/// Textures for one rendered slideshow frame. `previous` is drawn first and
/// `current` is drawn over it with `alpha` during a crossfade.
#[derive(Clone, Default)]
pub struct SlideshowFrame {
    pub previous: Option<egui::TextureHandle>,
    pub current: Option<egui::TextureHandle>,
    pub alpha: f32,
}

struct LoadedSlide {
    #[allow(dead_code)]
    path: PathBuf,
    texture: egui::TextureHandle,
}

struct PendingLoad {
    pos: usize,
    path: PathBuf,
    receiver: Receiver<Result<egui::ColorImage, String>>,
    generation: u64,
}

pub struct Slideshow {
    config: SlideshowConfig,
    initialized: bool,
    order: Vec<usize>,
    current: Option<LoadedSlide>,
    current_pos: usize,
    previous: Option<LoadedSlide>,
    current_started: f64,
    next_at: f64,
    next_ready: Option<(usize, LoadedSlide)>,
    preload_pos: usize,
    pending: Option<PendingLoad>,
    failures: usize,
    retry_at: Option<f64>,
    error: Option<String>,
    generation: u64,
    texture_counter: u64,
}

impl Default for Slideshow {
    fn default() -> Self {
        Self {
            config: SlideshowConfig {
                paths: Vec::new(),
                interval_secs: 15,
                shuffle: true,
                crossfade: true,
                crossfade_secs: 0.8,
            },
            initialized: false,
            order: Vec::new(),
            current: None,
            current_pos: 0,
            previous: None,
            current_started: 0.0,
            next_at: 0.0,
            next_ready: None,
            preload_pos: 0,
            pending: None,
            failures: 0,
            retry_at: None,
            error: None,
            generation: 0,
            texture_counter: 0,
        }
    }
}

impl Slideshow {
    pub fn new() -> Self {
        Self::default()
    }

    /// Drops the loaded slides and textures (used when Slideshow is not the
    /// active background mode).
    pub fn clear(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.initialized = false;
        self.order.clear();
        self.current = None;
        self.previous = None;
        self.next_ready = None;
        self.pending = None;
        self.failures = 0;
        self.retry_at = None;
        self.error = None;
        self.config.paths.clear();
    }

    fn reset_for_config(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.order.clear();
        self.current = None;
        self.previous = None;
        self.next_ready = None;
        self.pending = None;
        self.failures = 0;
        self.retry_at = None;
        self.error = None;
        self.preload_pos = 0;
        self.current_pos = 0;
    }

    fn build_order(&mut self) {
        self.order = (0..self.config.paths.len())
            .filter(|index| {
                let path = &self.config.paths[*index];
                path.is_file() && is_supported_image(path)
            })
            .collect();
        if self.config.shuffle && self.order.len() > 1 {
            let seed = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_nanos() as u64)
                .unwrap_or(0x1234_5678)
                ^ self.generation.wrapping_mul(0x9E37_79B9);
            let mut state = seed.max(1);
            let mut next = || {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                state
            };
            let len = self.order.len();
            for index in (1..len).rev() {
                let swap = (next() as usize) % (index + 1);
                self.order.swap(index, swap);
            }
        }
    }

    fn start_load(&mut self, pos: usize) {
        if self.order.is_empty() {
            return;
        }
        let pos = pos % self.order.len();
        let path = self.config.paths[self.order[pos]].clone();
        let (sender, receiver) = mpsc::channel();
        let worker_path = path.clone();
        std::thread::spawn(move || {
            let result = load_slide_image(&worker_path);
            let _ = sender.send(result);
        });
        self.pending = Some(PendingLoad {
            pos,
            path,
            receiver,
            generation: self.generation,
        });
    }

    fn poll_pending(&mut self, ctx: &egui::Context, now: f64) {
        let Some(pending) = self.pending.take() else {
            return;
        };
        if pending.generation != self.generation {
            return;
        }
        match pending.receiver.try_recv() {
            Ok(Ok(image)) => {
                self.texture_counter = self.texture_counter.wrapping_add(1);
                let texture = ctx.load_texture(
                    format!("slideshow_{}_{}", pending.generation, self.texture_counter),
                    image,
                    egui::TextureOptions::LINEAR,
                );
                self.next_ready = Some((
                    pending.pos,
                    LoadedSlide {
                        path: pending.path,
                        texture,
                    },
                ));
                self.failures = 0;
                self.error = None;
            }
            Ok(Err(error)) => {
                self.failures = self.failures.saturating_add(1);
                self.preload_pos = (pending.pos + 1) % self.order.len().max(1);
                self.error = Some(tr_args(
                    "Could not load the slideshow image: {}",
                    &[&error as &dyn std::fmt::Display],
                ));
                if self.failures >= self.order.len().max(1) {
                    self.retry_at = Some(now + f64::from(self.config.interval_secs.max(5)));
                    self.failures = 0;
                    self.preload_pos = 0;
                }
            }
            Err(TryRecvError::Empty) => {
                self.pending = Some(pending);
            }
            Err(TryRecvError::Disconnected) => {
                self.failures = self.failures.saturating_add(1);
                self.preload_pos = (pending.pos + 1) % self.order.len().max(1);
                self.error = Some(tr("The slideshow image loader stopped.").to_owned());
                if self.failures >= self.order.len().max(1) {
                    self.retry_at = Some(now + f64::from(self.config.interval_secs.max(5)));
                    self.failures = 0;
                    self.preload_pos = 0;
                }
            }
        }
    }

    /// Advances the slideshow state and polls background image decoders.
    pub fn update(&mut self, ctx: &egui::Context, config: SlideshowConfig, now: f64) {
        let paths_changed = !self.initialized || self.config.paths != config.paths;
        let shuffle_changed = self.initialized && self.config.shuffle != config.shuffle;
        let interval_changed =
            self.initialized && self.config.interval_secs != config.interval_secs;
        self.config = config;
        if paths_changed || shuffle_changed {
            self.reset_for_config();
            self.initialized = true;
            self.build_order();
            if self.order.is_empty() {
                self.error = if self.config.paths.is_empty() {
                    None
                } else {
                    Some(tr("No slideshow images were found.").to_owned())
                };
                return;
            }
            self.current_started = now;
            self.next_at = now;
        } else if interval_changed && self.current.is_some() {
            self.next_at = self.current_started + f64::from(self.config.interval_secs);
        }
        if !self.config.crossfade {
            self.previous = None;
        }
        if self.order.is_empty() {
            return;
        }

        self.poll_pending(ctx, now);

        if let Some(retry_at) = self.retry_at {
            if now >= retry_at {
                self.retry_at = None;
                self.failures = 0;
                self.preload_pos = 0;
                self.error = None;
            }
        }

        if self.current.is_none() {
            if let Some((pos, slide)) = self.next_ready.take() {
                self.current = Some(slide);
                self.current_pos = pos;
                self.previous = None;
                self.current_started = now;
                self.next_at = now + f64::from(self.config.interval_secs);
                self.preload_pos = (pos + 1) % self.order.len();
                self.error = None;
            } else if self.pending.is_none() && self.retry_at.is_none() {
                let pos = self.preload_pos % self.order.len();
                self.start_load(pos);
            }
        } else if self.order.len() > 1 {
            if self.next_ready.is_none() && self.pending.is_none() && self.retry_at.is_none() {
                let pos = self.preload_pos % self.order.len();
                self.start_load(pos);
            }
            if now >= self.next_at
                && let Some((pos, slide)) = self.next_ready.take()
            {
                let old = self.current.take();
                if self.config.crossfade && self.config.crossfade_secs > 0.01 {
                    self.previous = old;
                } else {
                    self.previous = None;
                }
                self.current = Some(slide);
                self.current_pos = pos;
                self.current_started = now;
                self.next_at = now + f64::from(self.config.interval_secs);
                self.preload_pos = (pos + 1) % self.order.len();
            }
        }

        if self.previous.is_some() {
            let fade = f64::from(self.config.crossfade_secs.max(0.01));
            if !self.config.crossfade || now >= self.current_started + fade {
                self.previous = None;
            }
        }
    }

    /// Textures and alpha for the current frame.
    pub fn frame(&self, now: f64) -> SlideshowFrame {
        let Some(current) = &self.current else {
            return SlideshowFrame::default();
        };
        if let Some(previous) = &self.previous {
            let fade = f64::from(self.config.crossfade_secs.max(0.01));
            let alpha = ((now - self.current_started) / fade).clamp(0.0, 1.0) as f32;
            SlideshowFrame {
                previous: Some(previous.texture.clone()),
                current: Some(current.texture.clone()),
                alpha,
            }
        } else {
            SlideshowFrame {
                previous: None,
                current: Some(current.texture.clone()),
                alpha: 1.0,
            }
        }
    }

    /// How long until the next animation step or slide switch.
    pub fn repaint_after(&self, now: f64) -> Option<Duration> {
        let mut delay: Option<f64> = None;
        let mut set = |value: f64| {
            let value = value.max(0.0);
            delay = Some(match delay {
                Some(current) => current.min(value),
                None => value,
            });
        };
        if self.pending.is_some() {
            set(0.05);
        }
        if let Some(retry_at) = self.retry_at {
            set((retry_at - now).clamp(0.05, 1.0));
        }
        if self.current.is_some() {
            if self.previous.is_some() {
                set(1.0 / 60.0);
            }
            if self.order.len() > 1 {
                if self.next_ready.is_some() {
                    set((self.next_at - now).max(0.0));
                } else if self.pending.is_none() {
                    set(0.05);
                }
            }
        } else if self.next_ready.is_some() {
            set(0.0);
        }
        delay.map(Duration::from_secs_f64)
    }

    pub fn current_path(&self) -> Option<&Path> {
        self.current.as_ref().map(|slide| slide.path.as_path())
    }

    pub fn position(&self) -> Option<(usize, usize)> {
        if self.order.is_empty() {
            None
        } else {
            Some((self.current_pos + 1, self.order.len()))
        }
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
}

/// Paints a slideshow frame into `rect` with cover scaling. Falls back to the
/// shipped artwork when no slide has loaded yet.
pub fn paint_frame(
    painter: &Painter,
    rect: Rect,
    frame: &SlideshowFrame,
    fallback: Option<&egui::TextureHandle>,
) {
    if let Some(previous) = &frame.previous {
        paint_cover_alpha(painter, rect, previous, 255);
    }
    if let Some(current) = &frame.current {
        if frame.previous.is_some() {
            let alpha = (frame.alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
            paint_cover_alpha(painter, rect, current, alpha);
        } else {
            paint_cover_alpha(painter, rect, current, 255);
        }
    } else if let Some(texture) = fallback {
        paint_cover_alpha(painter, rect, texture, 255);
    }
}

fn paint_cover_alpha(painter: &Painter, rect: Rect, texture: &egui::TextureHandle, alpha: u8) {
    let size = texture.size_vec2();
    if size.x <= 0.0 || size.y <= 0.0 || rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    let image_aspect = size.x / size.y;
    let rect_aspect = rect.width() / rect.height();
    let uv = if image_aspect > rect_aspect {
        let width = rect_aspect / image_aspect;
        Rect::from_min_max(
            egui::pos2(0.5 - width * 0.5, 0.0),
            egui::pos2(0.5 + width * 0.5, 1.0),
        )
    } else {
        let height = image_aspect / rect_aspect;
        Rect::from_min_max(
            egui::pos2(0.0, 0.5 - height * 0.5),
            egui::pos2(1.0, 0.5 + height * 0.5),
        )
    };
    let tint = if alpha == 255 {
        Color32::WHITE
    } else {
        Color32::from_white_alpha(alpha)
    };
    painter.image(texture.id(), rect, uv, tint);
}

fn load_slide_image(path: &Path) -> Result<egui::ColorImage, String> {
    let bytes = std::fs::read(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let decoded =
        image::load_from_memory(&bytes).map_err(|error| format!("{}: {error}", path.display()))?;
    let decoded = if decoded.width() > MAX_SLIDE_SIDE || decoded.height() > MAX_SLIDE_SIDE {
        let scale = f64::from(MAX_SLIDE_SIDE) / f64::from(decoded.width().max(decoded.height()));
        let width = ((f64::from(decoded.width()) * scale).round() as u32).max(1);
        let height = ((f64::from(decoded.height()) * scale).round() as u32).max(1);
        decoded.resize(width, height, image::imageops::FilterType::Triangle)
    } else {
        decoded
    };
    let rgba = decoded.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Ok(egui::ColorImage::from_rgba_unmultiplied(
        size,
        rgba.as_raw(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supported_extensions_are_case_insensitive() {
        assert!(is_supported_image(Path::new("a.PNG")));
        assert!(is_supported_image(Path::new("b.jpg")));
        assert!(is_supported_image(Path::new("c.JPEG")));
        assert!(is_supported_image(Path::new("d.webp")));
        assert!(is_supported_image(Path::new("e.bmp")));
        assert!(!is_supported_image(Path::new("f.gif")));
        assert!(!is_supported_image(Path::new("g.txt")));
    }

    #[test]
    fn add_unique_path_ignores_duplicates() {
        let mut list = Vec::new();
        let path = PathBuf::from("one.png");
        assert!(add_unique_path(&mut list, path.clone()));
        assert!(!add_unique_path(&mut list, path));
        assert_eq!(list.len(), 1);
    }
}
