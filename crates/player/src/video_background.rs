//! Background video playback through the bundled FFmpeg sidecar.
//!
//! FFmpeg decodes MP4/WebM on a worker thread and writes raw RGBA frames to
//! stdout. The UI thread converts the latest frame into an egui texture. Video
//! audio is disabled (`-an`), playback is capped to 1920x1080, and the
//! configured background loop uses FFmpeg's `-readrate`. An MP4 song's own
//! video is instead timestamped with `showinfo` and scheduled against the
//! shared audio playhead, so startup latency and device-clock drift do not
//! leave the picture behind the sound. Pausing stops reading the pipe so
//! FFmpeg blocks on its own output instead of burning CPU while the window is
//! minimised.

use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use eframe::egui;
use karaoke_player::i18n::{tr, tr_args};

const MAX_VIDEO_WIDTH: usize = 1920;
const MAX_VIDEO_HEIGHT: usize = 1080;

struct VideoFrame {
    width: usize,
    height: usize,
    pixels: Vec<u8>,
}

#[derive(Default)]
struct VideoStatus {
    width: usize,
    height: usize,
    fps: f32,
    frames: u64,
    error: Option<String>,
    finished: bool,
}

pub struct VideoBackground {
    path: Option<PathBuf>,
    loop_enabled: bool,
    stop: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    frame: Arc<Mutex<Option<VideoFrame>>>,
    recycle: Arc<Mutex<Option<Vec<u8>>>>,
    status: Arc<Mutex<VideoStatus>>,
    child: Arc<Mutex<Option<Child>>>,
    thread: Option<JoinHandle<()>>,
    texture: Option<egui::TextureHandle>,
    error: Option<String>,
    width: usize,
    height: usize,
    fps: f32,
    /// A paused seek/speed restart still needs one more UI poll for its frame.
    awaiting_paused_frame: bool,
}

impl Default for VideoBackground {
    fn default() -> Self {
        Self {
            path: None,
            loop_enabled: true,
            stop: Arc::new(AtomicBool::new(false)),
            paused: Arc::new(AtomicBool::new(false)),
            frame: Arc::new(Mutex::new(None)),
            recycle: Arc::new(Mutex::new(None)),
            status: Arc::new(Mutex::new(VideoStatus::default())),
            child: Arc::new(Mutex::new(None)),
            thread: None,
            texture: None,
            error: None,
            width: 0,
            height: 0,
            fps: 0.0,
            awaiting_paused_frame: false,
        }
    }
}

impl Drop for VideoBackground {
    fn drop(&mut self) {
        self.stop();
    }
}

impl VideoBackground {
    pub fn new() -> Self {
        Self::default()
    }

    fn stop(&mut self) {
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
        self.path = None;
        self.texture = None;
        self.error = None;
        self.width = 0;
        self.height = 0;
        self.fps = 0.0;
        self.awaiting_paused_frame = false;
        if let Ok(mut slot) = self.frame.lock() {
            *slot = None;
        }
        if let Ok(mut slot) = self.recycle.lock() {
            *slot = None;
        }
        if let Ok(mut status) = self.status.lock() {
            *status = VideoStatus::default();
        }
    }

    /// Stops playback and releases the decoded texture.
    pub fn clear(&mut self) {
        if self.path.is_none() && self.thread.is_none() && self.texture.is_none() {
            return;
        }
        self.stop();
    }

    /// Starts, pauses or polls playback for `path`. Call once per frame while
    /// Video is the active background mode (or while the preview is visible).
    pub fn update(
        &mut self,
        ctx: &egui::Context,
        path: Option<&Path>,
        loop_enabled: bool,
        paused: bool,
    ) {
        let Some(path) = path else {
            if self.path.is_some() || self.thread.is_some() {
                self.stop();
            }
            return;
        };
        if self.path.as_deref() != Some(path) || self.loop_enabled != loop_enabled {
            self.stop();
            self.path = Some(path.to_path_buf());
            self.loop_enabled = loop_enabled;
            self.start_worker(path.to_path_buf(), loop_enabled, 0, 1.0, None);
        }
        self.paused.store(paused, Ordering::Relaxed);

        let frame = self.frame.lock().ok().and_then(|mut slot| slot.take());
        if let Some(frame) = frame {
            let image = egui::ColorImage::from_rgba_unmultiplied(
                [frame.width, frame.height],
                &frame.pixels,
            );
            let width = frame.width;
            let height = frame.height;
            if let Some(texture) = &mut self.texture {
                texture.set(image, egui::TextureOptions::LINEAR);
            } else {
                self.texture =
                    Some(ctx.load_texture("background_video", image, egui::TextureOptions::LINEAR));
            }
            self.width = width;
            self.height = height;
            self.awaiting_paused_frame = false;
            if let Ok(mut recycle) = self.recycle.lock() {
                *recycle = Some(frame.pixels);
            }
        }
        let mut finished = false;
        if let Ok(status) = self.status.lock() {
            if status.width > 0 {
                self.width = status.width;
                self.height = status.height;
            }
            if status.fps > 0.0 {
                self.fps = status.fps;
            }
            self.error = status.error.clone();
            finished = status.finished;
        }
        if self.awaiting_paused_frame {
            if paused && self.error.is_none() && !finished {
                ctx.request_repaint_after(Duration::from_millis(50));
            } else if !paused {
                // The normal frame pacing below keeps the UI polling.
            } else {
                self.awaiting_paused_frame = false;
            }
        }
        if paused || self.error.is_some() || finished {
            return;
        }
        let delay = if self.fps > 0.0 {
            Duration::from_secs_f64(1.0 / f64::from(self.fps.clamp(1.0, 60.0)))
        } else {
            Duration::from_millis(50)
        };
        ctx.request_repaint_after(delay.min(Duration::from_millis(100)));
    }

    /// Restart decoding at `start_us` without waiting for a path change.
    /// Used while an MP4 song's own video follows the song position and
    /// playback speed. `clock` is the audio playhead in microseconds; the
    /// worker presents the frame whose timestamp covers that position instead
    /// of relying on FFmpeg's read-rate pacing, which starts late. A restart of
    /// the same file keeps its last frame on screen until the current frame is
    /// ready.
    pub fn restart_at(
        &mut self,
        path: &Path,
        loop_enabled: bool,
        paused: bool,
        start_us: u64,
        speed: f64,
        clock: Arc<AtomicU64>,
    ) {
        let same_path = self.path.as_deref() == Some(path);
        let kept_texture = if same_path { self.texture.take() } else { None };
        self.stop();
        self.texture = kept_texture;
        self.path = Some(path.to_path_buf());
        self.loop_enabled = loop_enabled;
        self.start_worker(
            path.to_path_buf(),
            loop_enabled,
            start_us,
            speed,
            Some(clock),
        );
        self.paused.store(paused, Ordering::Relaxed);
        self.awaiting_paused_frame = paused;
    }

    fn start_worker(
        &mut self,
        path: PathBuf,
        loop_enabled: bool,
        start_us: u64,
        speed: f64,
        clock: Option<Arc<AtomicU64>>,
    ) {
        let stop = Arc::new(AtomicBool::new(false));
        let paused = Arc::new(AtomicBool::new(false));
        let frame = Arc::new(Mutex::new(None));
        let recycle = Arc::new(Mutex::new(None));
        let status = Arc::new(Mutex::new(VideoStatus::default()));
        let child_slot: Arc<Mutex<Option<Child>>> = Arc::new(Mutex::new(None));
        self.stop = Arc::clone(&stop);
        self.paused = Arc::clone(&paused);
        self.frame = Arc::clone(&frame);
        self.recycle = Arc::clone(&recycle);
        self.status = Arc::clone(&status);
        self.child = Arc::clone(&child_slot);
        let worker_stop = Arc::clone(&stop);
        let worker_paused = Arc::clone(&paused);
        let worker_status = Arc::clone(&status);
        let worker_frame = Arc::clone(&frame);
        let worker_recycle = Arc::clone(&recycle);
        let speed = if speed.is_finite() {
            speed.clamp(0.1, 10.0)
        } else {
            1.0
        };
        self.thread = Some(std::thread::spawn(move || {
            if let Some(clock) = clock {
                run_synced_worker(
                    path,
                    start_us,
                    worker_stop,
                    worker_paused,
                    clock,
                    worker_status,
                    worker_frame,
                    worker_recycle,
                    child_slot,
                );
            } else {
                run_worker(
                    path,
                    loop_enabled,
                    start_us,
                    speed,
                    worker_stop,
                    worker_paused,
                    worker_status,
                    worker_frame,
                    worker_recycle,
                    child_slot,
                );
            }
        }));
    }

    pub fn texture(&self) -> Option<&egui::TextureHandle> {
        self.texture.as_ref()
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
}

/// Locates the FFmpeg sidecar: env override, next to the executable, the
/// workspace tools folder during development, then PATH.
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

fn run_worker(
    path: PathBuf,
    loop_enabled: bool,
    start_us: u64,
    speed: f64,
    stop: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    status: Arc<Mutex<VideoStatus>>,
    frame: Arc<Mutex<Option<VideoFrame>>>,
    recycle: Arc<Mutex<Option<Vec<u8>>>>,
    child_slot: Arc<Mutex<Option<Child>>>,
) {
    let ffmpeg = ffmpeg_executable();
    let (source_width, source_height, fps) = match probe_video(&ffmpeg, &path) {
        Ok(info) => info,
        Err(error) => {
            if let Ok(mut status) = status.lock() {
                status.error = Some(error);
            }
            return;
        }
    };
    if stop.load(Ordering::Relaxed) {
        return;
    }
    let (width, height) = capped_dimensions(source_width, source_height);
    if let Ok(mut status) = status.lock() {
        status.width = width;
        status.height = height;
        status.fps = fps;
    }
    let mut command = hidden_command(&ffmpeg);
    command
        .arg("-hide_banner")
        .arg("-loglevel")
        .arg("error")
        .arg("-nostdin");
    if loop_enabled {
        command.args(["-stream_loop", "-1"]);
    }
    if start_us > 0 {
        command
            .arg("-ss")
            .arg(format!("{:.3}", start_us as f64 / 1_000_000.0));
    }
    if (speed - 1.0).abs() < 0.0001 {
        command.arg("-re");
    } else {
        command.arg("-readrate").arg(format!("{:.6}", speed));
    }
    command
        .arg("-i")
        .arg(&path)
        .args(["-an", "-sn", "-dn"])
        .arg("-vf")
        .arg(format!("scale={width}:{height}:flags=bilinear"))
        .args(["-pix_fmt", "rgba", "-f", "rawvideo", "pipe:1"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            if let Ok(mut status) = status.lock() {
                status.error = Some(tr_args(
                    "Could not start FFmpeg: {}",
                    &[&error as &dyn std::fmt::Display],
                ));
            }
            return;
        }
    };
    let Some(stdout) = child.stdout.take() else {
        if let Ok(mut status) = status.lock() {
            status.error = Some(tr("FFmpeg did not provide an output stream.").to_owned());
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
    let mut delivered = false;
    loop {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        // Wait until the first frame has been decoded even while paused, so a
        // seek or a paused MP4 song still shows its current video frame.
        if paused.load(Ordering::Relaxed) && delivered {
            std::thread::sleep(Duration::from_millis(40));
            continue;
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
                if let Ok(mut status) = status.lock() {
                    status.frames = status.frames.saturating_add(1);
                    status.error = None;
                }
                delivered = true;
                buffer = old
                    .map(|frame| frame.pixels)
                    .or_else(|| recycle.lock().ok().and_then(|mut slot| slot.take()))
                    .unwrap_or_else(|| vec![0u8; frame_size]);
                if buffer.len() != frame_size {
                    buffer.resize(frame_size, 0);
                }
            }
            Err(error) => {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                if error.kind() == std::io::ErrorKind::UnexpectedEof {
                    if let Ok(mut status) = status.lock() {
                        if status.frames == 0 {
                            status.error = Some(tr("Could not decode the video file.").to_owned());
                        } else {
                            status.finished = true;
                        }
                    }
                } else if let Ok(mut status) = status.lock() {
                    status.error = Some(tr_args(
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

/// Reads the frame timestamps emitted by `showinfo` and presents frames
/// against the audio playhead (`clock` in microseconds). Decoding is not paced
/// by FFmpeg's `-readrate`, whose startup delay made video lag audio; instead
/// expired frames are dropped and future frames wait until their timestamp is
/// reached.
#[allow(clippy::too_many_arguments)]
fn run_synced_worker(
    path: PathBuf,
    start_us: u64,
    stop: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    clock: Arc<AtomicU64>,
    status: Arc<Mutex<VideoStatus>>,
    frame: Arc<Mutex<Option<VideoFrame>>>,
    recycle: Arc<Mutex<Option<Vec<u8>>>>,
    child_slot: Arc<Mutex<Option<Child>>>,
) {
    let ffmpeg = ffmpeg_executable();
    let (source_width, source_height, fps) = match probe_video(&ffmpeg, &path) {
        Ok(info) => info,
        Err(error) => {
            if let Ok(mut status) = status.lock() {
                status.error = Some(error);
            }
            return;
        }
    };
    if stop.load(Ordering::Relaxed) {
        return;
    }
    let (width, height) = capped_dimensions(source_width, source_height);
    if let Ok(mut status) = status.lock() {
        status.width = width;
        status.height = height;
        status.fps = fps;
    }
    let default_duration_us = (1_000_000.0 / f64::from(fps.clamp(1.0, 120.0)))
        .round()
        .max(1.0) as u64;
    // Pre-roll half a second so the frame covering the target position is
    // always decoded, even when the requested start is not on a keyframe.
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
            if let Ok(mut status) = status.lock() {
                status.error = Some(tr_args(
                    "Could not start FFmpeg: {}",
                    &[&error as &dyn std::fmt::Display],
                ));
            }
            return;
        }
    };
    let Some(stdout) = child.stdout.take() else {
        if let Ok(mut status) = status.lock() {
            status.error = Some(tr("FFmpeg did not provide an output stream.").to_owned());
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
    let mut read_any = false;
    let mut delivered = false;
    'worker: loop {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        if delivered && paused.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(10));
            continue;
        }
        match reader.read_exact(&mut buffer) {
            Ok(()) => {
                read_any = true;
                let (pts_us, duration_us) =
                    next_frame_timing(&pts_rx, &stop, fallback_pts_us, default_duration_us);
                fallback_pts_us = pts_us.saturating_add(duration_us);
                let frame_end = pts_us.saturating_add(duration_us.max(1));
                loop {
                    if stop.load(Ordering::Relaxed) {
                        break 'worker;
                    }
                    let is_paused = paused.load(Ordering::Relaxed);
                    if delivered && is_paused {
                        std::thread::sleep(Duration::from_millis(15));
                        continue;
                    }
                    let target = clock.load(Ordering::Relaxed);
                    if target >= frame_end {
                        // This frame is already in the past; drop it and
                        // decode forward to the current position.
                        break;
                    }
                    if pts_us > target {
                        // While paused there may be no playback clock yet;
                        // still show the first decoded frame near the target.
                        let show_first =
                            is_paused && !delivered && pts_us <= target.saturating_add(1_000_000);
                        if !show_first {
                            std::thread::sleep(Duration::from_millis(if is_paused {
                                15
                            } else {
                                4
                            }));
                            continue;
                        }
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
                    if let Ok(mut status) = status.lock() {
                        status.frames = status.frames.saturating_add(1);
                        status.error = None;
                    }
                    delivered = true;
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
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                if error.kind() == std::io::ErrorKind::UnexpectedEof {
                    if let Ok(mut status) = status.lock() {
                        if !read_any {
                            status.error = Some(tr("Could not decode the video file.").to_owned());
                        } else {
                            status.finished = true;
                        }
                    }
                } else if let Ok(mut status) = status.lock() {
                    status.error = Some(tr_args(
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

fn capped_dimensions(width: usize, height: usize) -> (usize, usize) {
    let width = width.max(2);
    let height = height.max(2);
    let scale = (MAX_VIDEO_WIDTH as f32 / width as f32)
        .min(MAX_VIDEO_HEIGHT as f32 / height as f32)
        .min(1.0);
    let scaled_width = ((width as f32 * scale).round() as usize).max(2) & !1;
    let scaled_height = ((height as f32 * scale).round() as usize).max(2) & !1;
    (scaled_width, scaled_height)
}

fn probe_video(ffmpeg: &str, path: &Path) -> Result<(usize, usize, f32), String> {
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
    let (width, height) = parse_video_resolution(video_line)
        .ok_or_else(|| tr("Could not read the video resolution.").to_owned())?;
    let fps = parse_video_fps(video_line)
        .unwrap_or(30.0)
        .clamp(1.0, 120.0);
    Ok((width, height, fps))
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

fn parse_video_fps(line: &str) -> Option<f32> {
    let tokens: Vec<&str> = line.split_whitespace().collect();
    let mut fallback = None;
    for window in tokens.windows(2) {
        let marker = window[1].trim_matches(',');
        if marker == "fps" || marker == "tbr" {
            let value = window[0]
                .trim_matches(|character: char| !character.is_ascii_digit() && character != '.');
            if let Ok(fps) = value.parse::<f32>()
                && fps.is_finite()
                && fps > 0.0
            {
                if marker == "fps" {
                    return Some(fps);
                }
                fallback = Some(fps);
            }
        }
    }
    fallback
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ffmpeg_video_lines() {
        let line = "  Stream #0:0[0x1](und): Video: h264 (High), yuv420p(tv), 1920x1080 [SAR 1:1 DAR 16:9], 29.97 fps, 30 tbr, 90k tbn";
        assert_eq!(parse_video_resolution(line), Some((1920, 1080)));
        let fps = parse_video_fps(line).unwrap();
        assert!((fps - 29.97).abs() < 0.01);
    }

    #[test]
    fn ffmpeg_sidecar_decodes_mp4_and_webm() {
        let ffmpeg = ffmpeg_executable();
        let available = Path::new(&ffmpeg).is_file() || ffmpeg == "ffmpeg";
        if !available {
            return;
        }
        let dir =
            std::env::temp_dir().join(format!("dontreecrab-video-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let ctx = egui::Context::default();
        for (ext, codec_args) in [
            ("mp4", vec!["-c:v", "libopenh264"]),
            ("webm", vec!["-c:v", "libvpx-vp9", "-b:v", "200k"]),
        ] {
            let path = dir.join(format!("sample.{ext}"));
            let mut command = Command::new(&ffmpeg);
            command
                .args([
                    "-hide_banner",
                    "-loglevel",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "testsrc=size=320x240:rate=10",
                    "-t",
                    "0.4",
                    "-pix_fmt",
                    "yuv420p",
                ])
                .args(&codec_args)
                .arg("-y")
                .arg(&path);
            let generated = command
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .map(|status| status.success())
                .unwrap_or(false);
            if !generated {
                continue;
            }
            let mut video = VideoBackground::new();
            let mut got_frame = false;
            for _ in 0..100 {
                video.update(&ctx, Some(&path), true, false);
                if video.texture().is_some() {
                    got_frame = true;
                    break;
                }
                if video.error().is_some() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(30));
            }
            assert!(got_frame, "{ext} decode failed: {:?}", video.error());
            video.clear();
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn restart_at_decodes_at_a_new_speed() {
        let ffmpeg = ffmpeg_executable();
        let available = Path::new(&ffmpeg).is_file() || ffmpeg == "ffmpeg";
        if !available {
            return;
        }
        let dir = std::env::temp_dir().join(format!(
            "dontreecrab-video-speed-test-{}",
            std::process::id()
        ));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("speed.mp4");
        let generated = Command::new(&ffmpeg)
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc=size=320x240:rate=10",
                "-t",
                "0.6",
                "-pix_fmt",
                "yuv420p",
                "-c:v",
                "libopenh264",
                "-y",
            ])
            .arg(&path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|status| status.success())
            .unwrap_or(false);
        if !generated {
            let _ = std::fs::remove_dir_all(&dir);
            return;
        }
        let ctx = egui::Context::default();
        let mut video = VideoBackground::new();
        let mut first_frame = false;
        for _ in 0..100 {
            video.update(&ctx, Some(&path), false, false);
            if video.width > 0 && video.texture().is_some() {
                first_frame = true;
                break;
            }
            if video.error().is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(first_frame, "video did not start: {:?}", video.error());
        let clock = Arc::new(AtomicU64::new(100_000));
        video.restart_at(&path, false, false, 100_000, 2.0, Arc::clone(&clock));
        assert!(
            video.texture().is_some(),
            "same-file restart should keep the previous frame while decoding"
        );
        let mut restarted = false;
        for _ in 0..100 {
            video.update(&ctx, Some(&path), false, false);
            if video.width > 0 && video.texture().is_some() {
                restarted = true;
                break;
            }
            if video.error().is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(
            restarted,
            "video did not decode after speed restart: {:?}",
            video.error()
        );
        video.clear();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_showinfo_timestamps() {
        let line = "[Parsed_showinfo_1 @ 000000] n:   2 pts:  22528 pts_time:2.2 duration: 1024 duration_time:0.1 fmt:yuv420p";
        assert_eq!(
            parse_showinfo_timing(line, 33_333),
            Some((2_200_000, 100_000))
        );
        let fallback = "[Parsed_showinfo_1 @ 000000] n:   0 pts: 0 pts_time:0";
        assert_eq!(parse_showinfo_timing(fallback, 33_333), Some((0, 33_333)));
        assert_eq!(parse_showinfo_timing("unrelated output", 33_333), None);
    }

    #[test]
    fn synced_video_follows_the_audio_clock() {
        let ffmpeg = ffmpeg_executable();
        let available = Path::new(&ffmpeg).is_file() || ffmpeg == "ffmpeg";
        if !available {
            return;
        }
        let dir = std::env::temp_dir().join(format!(
            "dontreecrab-video-sync-test-{}",
            std::process::id()
        ));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("sync.mp4");
        let generated = Command::new(&ffmpeg)
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc=size=320x240:rate=10",
                "-t",
                "3",
                "-pix_fmt",
                "yuv420p",
                "-c:v",
                "libopenh264",
                "-y",
            ])
            .arg(&path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|status| status.success())
            .unwrap_or(false);
        if !generated {
            let _ = std::fs::remove_dir_all(&dir);
            return;
        }
        let ctx = egui::Context::default();
        let mut video = VideoBackground::new();
        let clock = Arc::new(AtomicU64::new(1_000_000));
        video.restart_at(&path, false, true, 1_000_000, 1.0, Arc::clone(&clock));
        let mut published = 0u64;
        for _ in 0..150 {
            video.update(&ctx, Some(&path), false, true);
            if let Ok(status) = video.status.lock() {
                published = status.frames;
            }
            if published > 0 {
                break;
            }
            if video.error().is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(
            published > 0,
            "synced video did not show its paused frame: {:?}",
            video.error()
        );
        // While the clock is held at 1 s, the decoder must not run ahead.
        let before = published;
        for _ in 0..8 {
            video.update(&ctx, Some(&path), false, true);
            std::thread::sleep(Duration::from_millis(20));
        }
        let held = video.status.lock().map(|status| status.frames).unwrap_or(0);
        assert_eq!(
            held, before,
            "video advanced while the audio clock was paused"
        );
        // Jumping the playhead forward must skip decoded frames and show the
        // frame at the new position, not play the intervening frames.
        clock.store(2_000_000, Ordering::Relaxed);
        let mut advanced = false;
        for _ in 0..100 {
            video.update(&ctx, Some(&path), false, false);
            let frames = video.status.lock().map(|status| status.frames).unwrap_or(0);
            if frames > held {
                advanced = true;
                break;
            }
            if video.error().is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(
            advanced,
            "synced video did not catch up to a forward seek: {:?}",
            video.error()
        );
        let after = video.status.lock().map(|status| status.frames).unwrap_or(0);
        assert!(
            after <= held + 2,
            "a forward seek should drop old frames, not publish them (published {after}, before {held})"
        );
        video.clear();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn caps_video_dimensions_to_1080p() {
        assert_eq!(capped_dimensions(3840, 2160), (1920, 1080));
        assert_eq!(capped_dimensions(1280, 720), (1280, 720));
        assert_eq!(capped_dimensions(1080, 1920), (608, 1080));
    }
}
