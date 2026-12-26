//! Video preview for the MP4 metadata editor.
//!
//! FFmpeg (the bundled LGPL sidecar) decodes the chosen MP4 video stream
//! into raw RGBA frames on a worker thread. The UI thread converts the latest
//! frame into an egui texture. Audio is played separately by the core player.

use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use eframe::egui;
use karaoke_player::i18n::{tr, tr_args};

const MAX_PREVIEW_WIDTH: usize = 640;
const MAX_PREVIEW_HEIGHT: usize = 360;

struct VideoFrame {
    width: usize,
    height: usize,
    pixels: Vec<u8>,
}

#[derive(Default)]
pub struct VideoPreview {
    stop: Arc<AtomicBool>,
    frame: Arc<Mutex<Option<VideoFrame>>>,
    recycle: Arc<Mutex<Option<Vec<u8>>>>,
    child: Arc<Mutex<Option<Child>>>,
    error: Arc<Mutex<Option<String>>>,
    thread: Option<JoinHandle<()>>,
    texture: Option<egui::TextureHandle>,
    error_text: Option<String>,
}

impl Drop for VideoPreview {
    fn drop(&mut self) {
        self.stop();
    }
}

impl VideoPreview {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Ok(mut slot) = self.child.lock()
            && let Some(mut child) = slot.take()
        {
            let _ = child.kill();
            let _ = child.wait();
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        self.stop.store(false, Ordering::Relaxed);
        if let Ok(mut frame) = self.frame.lock() {
            *frame = None;
        }
    }

    /// Stop playback and clear the displayed frame (used when opening a file).
    pub fn clear(&mut self) {
        self.stop();
        self.texture = None;
        self.error_text = None;
        if let Ok(mut error) = self.error.lock() {
            *error = None;
        }
        if let Ok(mut recycle) = self.recycle.lock() {
            *recycle = None;
        }
    }

    /// Decode from `start_us`; a single frame when `single_frame` is true.
    /// When `clock` is provided, frame presentation follows that audio
    /// playhead (microseconds) instead of sleeping at a fixed rate.
    pub fn start(
        &mut self,
        path: &Path,
        start_us: u64,
        single_frame: bool,
        clock: Option<Arc<AtomicU64>>,
    ) {
        self.stop();
        self.error_text = None;
        if let Ok(mut error) = self.error.lock() {
            *error = None;
        }
        let ffmpeg = ffmpeg_executable();
        let (source_width, source_height) = match probe_video(&ffmpeg, path) {
            Ok(size) => size,
            Err(error) => {
                self.error_text = Some(error);
                return;
            }
        };
        let (width, height) = preview_dimensions(source_width, source_height);
        self.stop = Arc::new(AtomicBool::new(false));
        self.frame = Arc::new(Mutex::new(None));
        self.recycle = Arc::new(Mutex::new(None));
        self.child = Arc::new(Mutex::new(None));
        self.error = Arc::new(Mutex::new(None));
        let stop = Arc::clone(&self.stop);
        let frame = Arc::clone(&self.frame);
        let recycle = Arc::clone(&self.recycle);
        let child = Arc::clone(&self.child);
        let error = Arc::clone(&self.error);
        let path = path.to_path_buf();
        if single_frame {
            self.texture = None;
        }
        self.thread = Some(std::thread::spawn(move || {
            if let Some(clock) = clock.filter(|_| !single_frame) {
                run_synced_worker(
                    ffmpeg, path, start_us, width, height, clock, stop, frame, recycle, child,
                    error,
                );
            } else {
                run_worker(
                    ffmpeg,
                    path,
                    start_us,
                    width,
                    height,
                    single_frame,
                    stop,
                    frame,
                    recycle,
                    child,
                    error,
                );
            }
        }));
    }

    /// Pull the latest frame and error state into the egui texture.
    pub fn update(&mut self, ctx: &egui::Context) {
        let newest = self.frame.lock().ok().and_then(|mut slot| slot.take());
        if let Some(frame) = newest {
            let image = egui::ColorImage::from_rgba_unmultiplied(
                [frame.width, frame.height],
                &frame.pixels,
            );
            if let Ok(mut recycle) = self.recycle.lock() {
                *recycle = Some(frame.pixels);
            }
            match &mut self.texture {
                Some(texture) => texture.set(image, egui::TextureOptions::LINEAR),
                None => {
                    self.texture = Some(ctx.load_texture(
                        "mp4-editor-preview",
                        image,
                        egui::TextureOptions::LINEAR,
                    ));
                }
            }
        }
        if let Ok(error) = self.error.lock()
            && let Some(message) = error.as_ref()
        {
            self.error_text = Some(message.clone());
        }
    }

    pub fn texture(&self) -> Option<&egui::TextureHandle> {
        self.texture.as_ref()
    }

    pub fn error(&self) -> Option<&str> {
        self.error_text.as_deref()
    }
}

pub fn ffmpeg_executable() -> String {
    if let Some(value) = std::env::var_os("DONTREECRAB_FFMPEG")
        && !value.is_empty()
    {
        return PathBuf::from(value).to_string_lossy().into_owned();
    }
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        candidates.push(dir.join("ffmpeg.exe"));
        candidates.push(dir.join("tools").join("ffmpeg").join("ffmpeg.exe"));
        if let Some(parent) = dir.parent() {
            candidates.push(parent.join("ffmpeg.exe"));
            candidates.push(parent.join("tools").join("ffmpeg").join("ffmpeg.exe"));
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("ffmpeg.exe"));
        candidates.push(cwd.join("tools").join("ffmpeg").join("ffmpeg.exe"));
    }
    for candidate in candidates {
        if candidate.is_file() {
            return candidate.to_string_lossy().into_owned();
        }
    }
    "ffmpeg".to_owned()
}

fn hidden_command(program: &str) -> Command {
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    command
}

fn preview_dimensions(width: usize, height: usize) -> (usize, usize) {
    let width = width.max(2);
    let height = height.max(2);
    let scale = (MAX_PREVIEW_WIDTH as f32 / width as f32)
        .min(MAX_PREVIEW_HEIGHT as f32 / height as f32)
        .min(1.0);
    let scaled_width = ((width as f32 * scale).round() as usize).max(2) & !1;
    let scaled_height = ((height as f32 * scale).round() as usize).max(2) & !1;
    (scaled_width, scaled_height)
}

fn probe_video(ffmpeg: &str, path: &Path) -> Result<(usize, usize), String> {
    let output = hidden_command(ffmpeg)
        .args(["-hide_banner", "-i"])
        .arg(path)
        .stdin(Stdio::null())
        .output()
        .map_err(|error| {
            tr_args(
                "Could not start FFmpeg: {}",
                &[&error as &dyn std::fmt::Display],
            )
        })?;
    let stderr = String::from_utf8_lossy(&output.stderr);
    let video_line = stderr
        .lines()
        .find(|line| line.contains("Video:"))
        .ok_or_else(|| tr("The selected file has no video stream.").to_owned())?;
    parse_video_resolution(video_line)
        .ok_or_else(|| tr("Could not read the video resolution.").to_owned())
}

fn parse_video_resolution(line: &str) -> Option<(usize, usize)> {
    for token in line.split(|character: char| character.is_whitespace() || character == ',') {
        let Some((width, height)) = token.split_once('x') else {
            continue;
        };
        if width.is_empty()
            || height.is_empty()
            || !width.chars().all(|character| character.is_ascii_digit())
            || !height.chars().all(|character| character.is_ascii_digit())
        {
            continue;
        }
        let width: usize = width.parse().ok()?;
        let height: usize = height.parse().ok()?;
        if width >= 16 && height >= 16 {
            return Some((width, height));
        }
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn run_worker(
    ffmpeg: String,
    path: PathBuf,
    start_us: u64,
    width: usize,
    height: usize,
    single_frame: bool,
    stop: Arc<AtomicBool>,
    frame: Arc<Mutex<Option<VideoFrame>>>,
    recycle: Arc<Mutex<Option<Vec<u8>>>>,
    child_slot: Arc<Mutex<Option<Child>>>,
    error_slot: Arc<Mutex<Option<String>>>,
) {
    let mut command = hidden_command(&ffmpeg);
    command
        .arg("-hide_banner")
        .arg("-loglevel")
        .arg("error")
        .arg("-nostdin");
    let seconds = start_us as f64 / 1_000_000.0;
    command.arg("-ss").arg(format!("{seconds:.3}"));
    command.arg("-i").arg(&path);
    if single_frame {
        command.args(["-frames:v", "1"]);
    }
    command
        .args(["-an", "-sn", "-dn"])
        .arg("-vf")
        .arg(if single_frame {
            format!("scale={width}:{height}:flags=bilinear")
        } else {
            format!("fps=30,scale={width}:{height}:flags=bilinear")
        })
        .args(["-pix_fmt", "rgba", "-f", "rawvideo", "pipe:1"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            if let Ok(mut slot) = error_slot.lock() {
                *slot = Some(tr_args(
                    "Could not start FFmpeg: {}",
                    &[&error as &dyn std::fmt::Display],
                ));
            }
            return;
        }
    };
    let Some(stdout) = child.stdout.take() else {
        if let Ok(mut slot) = error_slot.lock() {
            *slot = Some(tr("FFmpeg did not provide an output stream.").to_owned());
        }
        let _ = child.kill();
        let _ = child.wait();
        return;
    };
    if let Ok(mut slot) = child_slot.lock() {
        *slot = Some(child);
    }
    let mut reader = BufReader::new(stdout);
    let frame_size = width * height * 4;
    let mut buffer = recycle
        .lock()
        .ok()
        .and_then(|mut slot| slot.take())
        .unwrap_or_else(|| vec![0u8; frame_size]);
    if buffer.len() != frame_size {
        buffer.resize(frame_size, 0);
    }
    loop {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        match reader.read_exact(&mut buffer) {
            Ok(()) => {
                let old = if let Ok(mut slot) = frame.lock() {
                    slot.replace(VideoFrame {
                        width,
                        height,
                        pixels: buffer,
                    })
                } else {
                    None
                };
                buffer = old
                    .map(|frame| frame.pixels)
                    .or_else(|| recycle.lock().ok().and_then(|mut slot| slot.take()))
                    .unwrap_or_else(|| vec![0u8; frame_size]);
                if buffer.len() != frame_size {
                    buffer.resize(frame_size, 0);
                }
                if single_frame {
                    // Give the UI a moment to take the thumbnail before exit.
                    std::thread::sleep(Duration::from_millis(20));
                    break;
                }
                // Pace the preview at 30 fps; FFmpeg can decode far faster and
                // the UI should display the frames at the original speed.
                std::thread::sleep(Duration::from_millis(33));
            }
            Err(error) => {
                if !stop.load(Ordering::Relaxed)
                    && error.kind() != std::io::ErrorKind::UnexpectedEof
                    && let Ok(mut slot) = error_slot.lock()
                {
                    *slot = Some(tr_args(
                        "Video playback stopped: {}",
                        &[&error as &dyn std::fmt::Display],
                    ));
                }
                break;
            }
        }
    }
    if let Ok(mut slot) = child_slot.lock()
        && let Some(mut child) = slot.take()
    {
        let _ = child.kill();
        let _ = child.wait();
    }
}

/// Plays the preview video against the decoded audio playhead. FFmpeg decodes
/// without `-readrate`; `showinfo` supplies each frame's timestamp and expired
/// frames are dropped so the picture cannot drift behind the sound.
#[allow(clippy::too_many_arguments)]
fn run_synced_worker(
    ffmpeg: String,
    path: PathBuf,
    start_us: u64,
    width: usize,
    height: usize,
    clock: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
    frame: Arc<Mutex<Option<VideoFrame>>>,
    recycle: Arc<Mutex<Option<Vec<u8>>>>,
    child_slot: Arc<Mutex<Option<Child>>>,
    error_slot: Arc<Mutex<Option<String>>>,
) {
    let default_duration_us = 33_333u64;
    let seek_us = start_us.saturating_sub(500_000);
    let mut command = hidden_command(&ffmpeg);
    command
        .args(["-hide_banner", "-loglevel", "info", "-nostdin", "-copyts"])
        .arg("-ss")
        .arg(format!("{:.3}", seek_us as f64 / 1_000_000.0))
        .arg("-i")
        .arg(&path)
        .args(["-an", "-sn", "-dn"])
        .arg("-vf")
        .arg(format!("showinfo,scale={width}:{height}:flags=bilinear"))
        .args(["-pix_fmt", "rgba", "-f", "rawvideo", "pipe:1"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            if let Ok(mut slot) = error_slot.lock() {
                *slot = Some(tr_args(
                    "Could not start FFmpeg: {}",
                    &[&error as &dyn std::fmt::Display],
                ));
            }
            return;
        }
    };
    let Some(stdout) = child.stdout.take() else {
        if let Ok(mut slot) = error_slot.lock() {
            *slot = Some(tr("FFmpeg did not provide an output stream.").to_owned());
        }
        let _ = child.kill();
        let _ = child.wait();
        return;
    };
    let stderr = child.stderr.take();
    if let Ok(mut slot) = child_slot.lock() {
        *slot = Some(child);
    }
    let (pts_tx, pts_rx) = std::sync::mpsc::channel::<(u64, u64)>();
    let stderr_stop = Arc::clone(&stop);
    let stderr_thread = stderr.map(|stderr| {
        std::thread::spawn(move || {
            for line in BufReader::new(stderr).lines() {
                if stderr_stop.load(Ordering::Relaxed) {
                    break;
                }
                let Ok(line) = line else {
                    break;
                };
                if let Some(timing) = parse_showinfo_timing(&line, default_duration_us)
                    && pts_tx.send(timing).is_err()
                {
                    break;
                }
            }
        })
    });

    let frame_size = width * height * 4;
    let mut reader = BufReader::new(stdout);
    let mut buffer = recycle
        .lock()
        .ok()
        .and_then(|mut slot| slot.take())
        .unwrap_or_else(|| vec![0u8; frame_size]);
    if buffer.len() != frame_size {
        buffer.resize(frame_size, 0);
    }
    let mut fallback_pts_us = seek_us;
    'worker: loop {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        match reader.read_exact(&mut buffer) {
            Ok(()) => {
                let (pts_us, duration_us) =
                    next_frame_timing(&pts_rx, &stop, fallback_pts_us, default_duration_us);
                fallback_pts_us = pts_us.saturating_add(duration_us);
                let frame_end = pts_us.saturating_add(duration_us.max(1));
                loop {
                    if stop.load(Ordering::Relaxed) {
                        break 'worker;
                    }
                    let target = clock.load(Ordering::Relaxed);
                    if target >= frame_end {
                        break;
                    }
                    if pts_us > target {
                        std::thread::sleep(Duration::from_millis(4));
                        continue;
                    }
                    let old = if let Ok(mut slot) = frame.lock() {
                        slot.replace(VideoFrame {
                            width,
                            height,
                            pixels: std::mem::take(&mut buffer),
                        })
                    } else {
                        None
                    };
                    buffer = old
                        .map(|frame| frame.pixels)
                        .or_else(|| recycle.lock().ok().and_then(|mut slot| slot.take()))
                        .unwrap_or_else(|| vec![0u8; frame_size]);
                    if buffer.len() != frame_size {
                        buffer.resize(frame_size, 0);
                    }
                    break;
                }
            }
            Err(error) => {
                if !stop.load(Ordering::Relaxed)
                    && error.kind() != std::io::ErrorKind::UnexpectedEof
                    && let Ok(mut slot) = error_slot.lock()
                {
                    *slot = Some(tr_args(
                        "Video playback stopped: {}",
                        &[&error as &dyn std::fmt::Display],
                    ));
                }
                break;
            }
        }
    }
    if let Ok(mut slot) = child_slot.lock()
        && let Some(mut child) = slot.take()
    {
        let _ = child.kill();
        let _ = child.wait();
    }
    if let Some(thread) = stderr_thread {
        let _ = thread.join();
    }
}

fn next_frame_timing(
    receiver: &std::sync::mpsc::Receiver<(u64, u64)>,
    stop: &AtomicBool,
    fallback_pts_us: u64,
    fallback_duration_us: u64,
) -> (u64, u64) {
    let deadline = std::time::Instant::now() + Duration::from_millis(500);
    loop {
        if stop.load(Ordering::Relaxed) {
            return (fallback_pts_us, fallback_duration_us);
        }
        match receiver.recv_timeout(Duration::from_millis(25)) {
            Ok(timing) => return timing,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                if std::time::Instant::now() >= deadline {
                    return (fallback_pts_us, fallback_duration_us);
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                return (fallback_pts_us, fallback_duration_us);
            }
        }
    }
}

fn parse_showinfo_timing(line: &str, fallback_duration_us: u64) -> Option<(u64, u64)> {
    if !line.contains("Parsed_showinfo") || !line.contains("pts_time:") {
        return None;
    }
    let pts = parse_time_field(line, "pts_time:")?;
    if !pts.is_finite() {
        return None;
    }
    let duration = parse_time_field(line, "duration_time:")
        .filter(|value| value.is_finite() && *value > 0.0)
        .unwrap_or(fallback_duration_us as f64 / 1_000_000.0);
    let pts_us = (pts.max(0.0) * 1_000_000.0).round() as u64;
    let duration_us = (duration * 1_000_000.0).round().max(1.0) as u64;
    Some((pts_us, duration_us))
}

fn parse_time_field(line: &str, key: &str) -> Option<f64> {
    let start = line.find(key)? + key.len();
    let rest = &line[start..];
    let end = rest
        .find(|character: char| character.is_whitespace())
        .unwrap_or(rest.len());
    rest[..end].parse::<f64>().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_showinfo_timestamps() {
        let line = "[Parsed_showinfo_1 @ 0] n: 4 pts: 12288 pts_time:1.2 duration: 1024 duration_time:0.1 fmt:yuv420p";
        assert_eq!(
            parse_showinfo_timing(line, 33_333),
            Some((1_200_000, 100_000))
        );
        assert_eq!(parse_showinfo_timing("no timestamp", 33_333), None);
    }
}
