use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, OnceLock};

/// Callback diagnostics are formatted in the audio thread but printed by a
/// helper thread; writing to stderr from a real-time callback can block long
/// enough to glitch the stream.
fn diag_sender() -> &'static Sender<String> {
    static SENDER: OnceLock<Sender<String>> = OnceLock::new();
    SENDER.get_or_init(|| {
        let (sender, receiver) = mpsc::channel::<String>();
        std::thread::spawn(move || {
            for line in receiver {
                eprintln!("{line}");
            }
        });
        sender
    })
}

use anyhow::{Context, Result, bail};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, SupportedStreamConfig};

use super::player::{Command, Player, SongLoad};

pub struct AudioHandle {
    /// Dropping this stops the audio stream.
    _stream: cpal::Stream,
    /// Commands for the audio thread.
    pub commands: Sender<Command>,
    /// Songs to load into this running stream (see [`SongLoad`]).
    pub loads: Sender<SongLoad>,
    pub sample_rate: u32,
    pub channels: u16,
    pub sample_format: SampleFormat,
    /// Fixed buffer size in frames that the device accepted (`None` means the
    /// driver default, which is also what `buffer_frames == 0` requests).
    pub buffer_frames: Option<u32>,
    /// Name of the device that was opened.
    pub device_name: String,
    /// Host that provided it (e.g. `WASAPI`).
    pub host_name: String,
    /// Extra hardware output devices opened for direct channel routing.
    _line_streams: Vec<cpal::Stream>,
    /// Device ids of the direct line buses, in synth line order.
    pub line_devices: Vec<String>,
    /// Lines that could not be opened; their audio stays on master.
    pub line_errors: Vec<String>,
    /// The saved device was missing and the system default was used instead.
    pub device_fallback: bool,
}

/// Output device found on the default host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioDevice {
    /// Stable id from `DeviceTrait::id`, used by the settings file.
    pub id: String,
    /// Human-readable name for the settings page.
    pub name: String,
    /// Host that provides it (e.g. `WASAPI`).
    pub host: String,
    /// This is the system default output device.
    pub default: bool,
}

fn device_id(device: &cpal::Device) -> Option<String> {
    device.id().ok().map(|id| id.to_string())
}

fn device_display_name(device: &cpal::Device) -> String {
    device
        .description()
        .map(|description| description.name().to_owned())
        .unwrap_or_else(|_| "Audio device".to_owned())
}

/// What to open. The defaults keep the previous behaviour (system device,
/// 44.1 kHz when available, driver buffer).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OutputOptions {
    /// Device name from [`output_devices`]; `None` = system default.
    pub device: Option<String>,
    /// Requested sample rate; 0 = prefer 44.1 kHz (or the device default).
    pub sample_rate: u32,
    /// Requested buffer in frames; 0 = driver default.
    pub buffer_frames: u32,
    /// Requested buffer in milliseconds; when non-zero this wins over
    /// `buffer_frames` and is converted at the rate the device accepted.
    pub buffer_ms: u32,
    /// Extra output device ids used by direct channel routing.
    pub line_devices: Vec<String>,
    /// Index in `line_devices` that belongs to the main output device.
    pub main_line: Option<usize>,
}

/// Resolved per-row output routing: the device list plus the line index and
/// mono/stereo placement for every mixer row.
#[derive(Debug, Clone, Default)]
pub struct OutputLinePlan {
    /// Device ids in synth line order (line indices are 1-based).
    pub devices: Vec<String>,
    /// Endpoint the renderer should open. When no row targets Master this is
    /// the first used line device, so a single line does not need a second
    /// idle stream on the main device.
    pub render_device: Option<String>,
    /// Index in `devices` that is the main output device.
    pub main_line: Option<usize>,
    pub strip_lines: Vec<u8>,
    pub strip_modes: Vec<u8>,
    pub bus_lines: Vec<u8>,
    pub bus_modes: Vec<u8>,
    pub send_lines: Vec<u8>,
    pub send_modes: Vec<u8>,
}

impl OutputLinePlan {
    pub fn line_count(&self) -> usize {
        self.devices.len()
    }
}

/// Output devices on the default host (WASAPI on Windows), sorted by name.
pub fn output_devices() -> Vec<AudioDevice> {
    let host = cpal::default_host();
    let host_name = host.id().name().to_owned();
    let default_id = host
        .default_output_device()
        .and_then(|device| device_id(&device));
    let mut devices = Vec::new();
    if let Ok(list) = host.output_devices() {
        for device in list {
            let Some(id) = device_id(&device) else {
                continue;
            };
            if devices.iter().any(|known: &AudioDevice| known.id == id) {
                continue;
            }
            devices.push(AudioDevice {
                default: default_id.as_deref() == Some(id.as_str()),
                name: device_display_name(&device),
                host: host_name.clone(),
                id,
            });
        }
    }
    devices.sort_by(|a, b| a.name.cmp(&b.name));
    devices
}

/// Number of mono output channels the selected device offers. The list is
/// sorted and de-duplicated; an empty list means the device could not be
/// inspected.
pub fn device_output_channels(device_id: Option<&str>) -> Vec<u16> {
    let host = cpal::default_host();
    let Some(device) = select_device(&host, device_id) else {
        return Vec::new();
    };
    let mut channels = Vec::new();
    if let Ok(ranges) = device.supported_output_configs() {
        for range in ranges {
            let count = range.channels();
            if count > 0 && !channels.contains(&count) {
                channels.push(count);
            }
        }
    }
    channels.sort_unstable();
    channels
}

/// Sample rates the selected device offers for output. An empty list means the
/// device could not be inspected.
pub fn device_sample_rates(device_id: Option<&str>) -> Vec<u32> {
    let host = cpal::default_host();
    let Some(device) = select_device(&host, device_id) else {
        return Vec::new();
    };
    let mut rates = Vec::new();
    if let Ok(ranges) = device.supported_output_configs() {
        for range in ranges {
            let min = range.min_sample_rate();
            let max = range.max_sample_rate();
            for rate in [44_100u32, 48_000, 88_200, 96_000, 176_400, 192_000] {
                if rate >= min && rate <= max && !rates.contains(&rate) {
                    rates.push(rate);
                }
            }
        }
    }
    rates.sort_unstable();
    rates
}

/// Buffer size range the selected device accepts, in frames.
pub fn device_buffer_range(device_id: Option<&str>) -> Option<(u32, u32)> {
    let host = cpal::default_host();
    let device = select_device(&host, device_id)?;
    let ranges = device.supported_output_configs().ok()?;
    for range in ranges {
        if let cpal::SupportedBufferSize::Range { min, max } = range.buffer_size() {
            return Some((*min, *max));
        }
    }
    None
}

fn select_device(host: &cpal::Host, wanted: Option<&str>) -> Option<cpal::Device> {
    if let Some(wanted) = wanted
        && let Ok(devices) = host.output_devices()
    {
        for device in devices {
            if device_id(&device).as_deref() == Some(wanted) {
                return Some(device);
            }
        }
    }
    host.default_output_device()
}

/// Open the configured audio device and start pulling from `player`.
///
/// `make_player` is called with the sample rate the device actually accepted.
///
/// `options.buffer_frames` requests a fixed buffer size in frames; `0` uses
/// the driver default. If the device rejects the requested size, the stream is
/// rebuilt with the default size instead of failing.
pub fn start<F>(
    mut make_player: F,
    position: Arc<AtomicU64>,
    options: &OutputOptions,
) -> Result<AudioHandle>
where
    F: FnMut(u32, u16) -> Result<Player>,
{
    let host = cpal::default_host();
    let wanted = options.device.as_deref();
    let device = select_device(&host, wanted).context("no audio output device")?;
    let opened_id = device_id(&device);
    let device_name = device_display_name(&device);
    let device_fallback = wanted.is_some_and(|id| opened_id.as_deref() != Some(id));
    let host_name = host.id().name().to_owned();

    let config = choose_config(&device, options.sample_rate, 2)?;
    let sample_rate = config.sample_rate();
    let actual_channels = config.channels();
    // The UI offers millisecond presets, which must become frames at the rate
    // the device actually accepted. Legacy frame values still work.
    let requested_frames = if options.buffer_ms > 0 {
        (u64::from(options.buffer_ms) * u64::from(sample_rate) / 1_000).max(32) as u32
    } else {
        options.buffer_frames
    };
    eprintln!(
        "audio: {} at {} Hz, {} channels; {} direct output device(s)",
        device_name,
        sample_rate,
        actual_channels,
        options.line_devices.len()
    );

    // Direct line buses are rendered by the main stream and copied into one
    // queue per extra device. The extra devices only read their queue, so the
    // synth and every insert/VST run once.
    let line_devices = options.line_devices.clone();
    // If the GUI pointed a line at the device the main stream actually
    // opened (or the saved device fell back to the default), fold that line
    // into master instead of opening a second conflicting stream.
    let main_line = options.main_line.or_else(|| {
        opened_id
            .as_ref()
            .and_then(|id| line_devices.iter().position(|line| line == id))
    });
    let pipes = Arc::new(LinePipes::new(line_devices.len()));
    let mut line_streams = Vec::new();
    let mut line_errors = Vec::new();
    let mut failed = vec![false; line_devices.len()];
    for (index, id) in line_devices.iter().enumerate() {
        if Some(index) == main_line {
            continue;
        }
        match open_line_stream(
            &host,
            id,
            sample_rate,
            Arc::clone(&pipes),
            index,
            (requested_frames > 0).then_some(requested_frames.max(32)),
        ) {
            Ok(stream) => line_streams.push(stream),
            Err(err) => {
                failed[index] = true;
                line_errors.push(format!("{id}: {err:#}"));
            }
        }
    }
    let failed = Arc::new(failed);

    let mut build = |buffer_frames: Option<u32>| -> Result<AudioHandle> {
        let player = make_player(sample_rate, actual_channels)?;
        let (commands, receiver) = mpsc::channel();
        let (loads, load_receiver) = mpsc::channel();
        let stream = build_stream(
            &device,
            &config,
            player,
            receiver,
            load_receiver,
            position.clone(),
            buffer_frames,
            Arc::clone(&pipes),
            main_line,
            Arc::clone(&failed),
        )?;
        Ok(AudioHandle {
            _stream: stream,
            commands,
            loads,
            sample_rate,
            channels: actual_channels,
            sample_format: config.sample_format(),
            buffer_frames,
            device_name: device_name.clone(),
            host_name: host_name.clone(),
            _line_streams: std::mem::take(&mut line_streams),
            line_devices: line_devices.clone(),
            line_errors: line_errors.clone(),
            device_fallback,
        })
    };

    if requested_frames > 0 {
        let frames = requested_frames.max(32);
        match build(Some(frames)) {
            Ok(handle) => return Ok(handle),
            Err(err) => eprintln!(
                "requested audio buffer of {frames} frames was rejected ({err:#}); \
                 using the driver default"
            ),
        }
    }

    build(None)
}

/// Puts the calling audio thread into the Windows "Pro Audio" class (MMCSS).
/// cpal does not do this itself, so without it the callback competes with the
/// UI thread for CPU and misses its deadline, which heard as stutter.
/// Runs once per stream on the first callback; failure is ignored.
#[cfg(windows)]
fn promote_audio_thread_once() {
    use std::cell::Cell;
    thread_local! {
        static PROMOTED: Cell<bool> = const { Cell::new(false) };
    }
    PROMOTED.with(|promoted| {
        if promoted.replace(true) {
            return;
        }
        let name: Vec<u16> = "Pro Audio\0".encode_utf16().collect();
        let mut task = 0u32;
        // SAFETY: `name` is a valid NUL-terminated wide string that lives for
        // the call, and `task` is a valid out-pointer.
        unsafe {
            windows_sys::Win32::System::Threading::AvSetMmThreadCharacteristicsW(
                name.as_ptr(),
                &mut task,
            );
        }
    });
}

#[cfg(not(windows))]
fn promote_audio_thread_once() {}

/// Per-device queues produced by the main stream and consumed by the extra
/// output streams. Values are interleaved stereo frames.
///
/// Each queue has exactly one producer (the main callback) and one consumer
/// (the line callback). The mutexes protect the `rtrb` ends only from being
/// shared across threads; they are never contended, so a stalled line stream
/// cannot block the main audio callback (the old shared `VecDeque` mutex
/// could, which produced regular dropouts).
struct LinePipes {
    producers: Vec<Mutex<rtrb::Producer<f32>>>,
    consumers: Vec<Mutex<rtrb::Consumer<f32>>>,
    /// Callback activity counter per line; the main stream uses it to detect a
    /// device whose stream is not consuming audio.
    popped: Vec<AtomicU64>,
    /// Frames the extra device had to pad because the queue ran dry.
    underruns: Vec<AtomicU64>,
}

/// Fractional reader used to follow a line device's clock. A tiny rate
/// correction keeps the queue near its target depth. It keeps one frame of
/// look-ahead so interpolation never has to read ahead in the queue.
#[derive(Default)]
struct LineReader {
    frac: f64,
    step: f64,
    current: Option<(f32, f32)>,
    next: Option<(f32, f32)>,
    /// Last output frame, held and faded when the queue runs dry so a late
    /// main callback is a short dip instead of a hard click.
    last_left: f32,
    last_right: f32,
}

impl LinePipes {
    fn new(lines: usize) -> Self {
        // Leave room for about 370 ms, and enough prefill for three missed
        // 10 ms callbacks. Two streams on the same interface can starve each
        // other for ~30 ms; a shallower queue turns that into dropouts.
        const PREFILL: usize = 3_072;
        let mut producers = Vec::with_capacity(lines);
        let mut consumers = Vec::with_capacity(lines);
        for _ in 0..lines {
            let (mut producer, consumer) = rtrb::RingBuffer::new(32_768);
            for _ in 0..PREFILL {
                let _ = producer.push(0.0);
                let _ = producer.push(0.0);
            }
            producers.push(Mutex::new(producer));
            consumers.push(Mutex::new(consumer));
        }
        Self {
            producers,
            consumers,
            popped: (0..lines).map(|_| AtomicU64::new(0)).collect(),
            underruns: (0..lines).map(|_| AtomicU64::new(0)).collect(),
        }
    }

    fn len(&self) -> usize {
        self.consumers.len()
    }

    fn queued(&self, line: usize) -> usize {
        self.consumers
            .get(line)
            .and_then(|queue| queue.try_lock().ok())
            .map(|queue| queue.slots() / 2)
            .unwrap_or(0)
    }

    fn popped(&self, line: usize) -> u64 {
        self.popped
            .get(line)
            .map(|value| value.load(Ordering::Relaxed))
            .unwrap_or(0)
    }

    fn underruns(&self, line: usize) -> u64 {
        self.underruns
            .get(line)
            .map(|value| value.load(Ordering::Relaxed))
            .unwrap_or(0)
    }

    fn clear(&self, line: usize) {
        // Only the consumer side is drained, and only when its callback is
        // not using it. Skipping is fine: a stalled line is folded into the
        // master anyway.
        if let Some(queue) = self.consumers.get(line)
            && let Ok(mut queue) = queue.try_lock()
        {
            while queue.pop().is_ok() {}
        }
    }

    fn push(&self, line: usize, left: &[f32], right: &[f32], frames: usize) {
        let Some(queue) = self.producers.get(line) else {
            return;
        };
        let Ok(mut queue) = queue.lock() else {
            return;
        };
        let available = queue.slots() / 2;
        for index in 0..frames.min(available) {
            let _ = queue.push(left.get(index).copied().unwrap_or(0.0));
            let _ = queue.push(right.get(index).copied().unwrap_or(0.0));
        }
    }

    fn read(
        &self,
        line: usize,
        left: &mut [f32],
        right: &mut [f32],
        frames: usize,
        reader: &mut LineReader,
    ) {
        let Some(queue) = self.consumers.get(line) else {
            left[..frames].fill(0.0);
            right[..frames].fill(0.0);
            return;
        };
        let Ok(mut queue) = queue.lock() else {
            left[..frames].fill(0.0);
            right[..frames].fill(0.0);
            return;
        };
        let target = 3_072.0_f64;
        let depth = (queue.slots() / 2) as f64;
        let error = depth - target;
        let step = (1.0 + (error * 0.00002).clamp(-0.002, 0.002)).clamp(0.998, 1.002);
        reader.step = step;
        let mut underrun = 0u64;
        for index in 0..frames {
            if reader.current.is_none() {
                reader.current = pop_frame(&mut queue);
            }
            if reader.current.is_none() {
                underrun += 1;
                hold_last(reader, &mut left[index], &mut right[index]);
                continue;
            }
            if reader.next.is_none() {
                reader.next = pop_frame(&mut queue);
            }
            let Some((left0, right0)) = reader.current else {
                underrun += 1;
                hold_last(reader, &mut left[index], &mut right[index]);
                continue;
            };
            let Some((left1, right1)) = reader.next else {
                // A single frame is not enough to interpolate; wait for the
                // next main callback instead of reusing stale audio.
                reader.current = None;
                reader.frac = 0.0;
                underrun += 1;
                hold_last(reader, &mut left[index], &mut right[index]);
                continue;
            };
            let t = reader.frac as f32;
            left[index] = left0 + (left1 - left0) * t;
            right[index] = right0 + (right1 - right0) * t;
            reader.last_left = left[index];
            reader.last_right = right[index];
            reader.frac += step;
            if reader.frac >= 1.0 {
                reader.current = reader.next.take();
                reader.frac -= 1.0;
            }
        }
        if let Some(counter) = self.popped.get(line) {
            counter.fetch_add(frames as u64, Ordering::Relaxed);
        }
        if underrun > 0
            && let Some(counter) = self.underruns.get(line)
        {
            counter.fetch_add(underrun, Ordering::Relaxed);
        }
    }
}

/// Pop one interleaved stereo frame from a line queue.
fn pop_frame(queue: &mut rtrb::Consumer<f32>) -> Option<(f32, f32)> {
    let left = queue.pop().ok()?;
    let right = queue.pop().unwrap_or(left);
    Some((left, right))
}

/// Hold the last frame with a short decay instead of dropping straight to
/// zero, so a missed callback sounds like a tiny dip rather than a click.
fn hold_last(reader: &mut LineReader, left: &mut f32, right: &mut f32) {
    reader.last_left *= 0.9995;
    reader.last_right *= 0.9995;
    if reader.last_left.abs() < 1e-5 {
        reader.last_left = 0.0;
    }
    if reader.last_right.abs() < 1e-5 {
        reader.last_right = 0.0;
    }
    *left = reader.last_left;
    *right = reader.last_right;
}
fn select_exact_device(host: &cpal::Host, wanted: &str) -> Option<cpal::Device> {
    let devices = host.output_devices().ok()?;
    for device in devices {
        if device_id(&device).as_deref() == Some(wanted) {
            return Some(device);
        }
    }
    None
}

/// Pick a stereo (or, failing that, mono) config at the main stream's rate.
fn choose_line_config(device: &cpal::Device, sample_rate: u32) -> Option<SupportedStreamConfig> {
    choose_config_for(device, sample_rate, 2).or_else(|| choose_config_for(device, sample_rate, 1))
}

fn open_line_stream(
    host: &cpal::Host,
    device_id: &str,
    sample_rate: u32,
    pipes: Arc<LinePipes>,
    line: usize,
    buffer_frames: Option<u32>,
) -> Result<cpal::Stream> {
    let device = select_exact_device(host, device_id)
        .with_context(|| format!("output device {device_id} was not found"))?;
    let config = choose_line_config(&device, sample_rate)
        .with_context(|| format!("output device {device_id} does not support {sample_rate} Hz"))?;
    if std::env::var_os("DONTREECRAB_AUDIO_TIMING").is_some() {
        eprintln!(
            "audio: line {} opened at {} Hz, {} channel(s), buffer {:?}",
            line + 1,
            config.sample_rate(),
            config.channels(),
            buffer_frames
        );
    }
    match build_line_stream(&device, &config, Arc::clone(&pipes), line, buffer_frames) {
        Ok(stream) => Ok(stream),
        Err(err) if buffer_frames.is_some() => {
            // The device may reject the fixed buffer; retry with its default.
            build_line_stream(&device, &config, pipes, line, None).map_err(|_| err)
        }
        Err(err) => Err(err),
    }
}

/// Pick a config with at least `required_channels` mono output channels,
/// preferring float samples and the smallest channel count that fits.
fn choose_config(
    device: &cpal::Device,
    requested_rate: u32,
    required_channels: u16,
) -> Result<SupportedStreamConfig> {
    let required = required_channels.max(2);
    if let Some(config) = choose_config_for(device, requested_rate, required) {
        return Ok(config);
    }
    if requested_rate > 0
        && let Some(config) = choose_config_for(device, 0, required)
    {
        return Ok(config);
    }
    if required > 2 {
        // The device cannot provide master plus lines: open stereo and let the
        // caller keep everything on master instead of losing audio.
        return choose_config(device, requested_rate, 2);
    }
    device
        .default_output_config()
        .context("no supported audio output configuration")
        .and_then(|config| {
            if config.sample_rate() < 16_000 {
                bail!("no supported output configuration at 16 kHz or above")
            } else {
                Ok(config)
            }
        })
}

fn choose_config_for(
    device: &cpal::Device,
    requested_rate: u32,
    required_channels: u16,
) -> Option<SupportedStreamConfig> {
    let mut best: Option<(u8, u8, u16, SupportedStreamConfig)> = None;

    if let Ok(ranges) = device.supported_output_configs() {
        for range in ranges {
            if range.channels() < required_channels {
                continue;
            }
            let Some(rate) = choose_rate(
                range.min_sample_rate(),
                range.max_sample_rate(),
                requested_rate,
            ) else {
                continue;
            };
            let rate_score = match rate {
                44_100 => 6,
                48_000 => 5,
                96_000 => 4,
                88_200 => 3,
                176_400 => 2,
                192_000 => 1,
                _ => 0,
            };
            let format_score = match range.sample_format() {
                SampleFormat::F32 => 4,
                SampleFormat::I16 => 3,
                SampleFormat::U16 => 2,
                SampleFormat::I32 => 1,
                _ => 0,
            };
            let better = match &best {
                None => true,
                Some((best_rate, best_format, best_channels, _)) => {
                    rate_score > *best_rate
                        || (rate_score == *best_rate
                            && (format_score > *best_format
                                || (format_score == *best_format
                                    && range.channels() < *best_channels)))
                }
            };
            if better {
                best = Some((
                    rate_score,
                    format_score,
                    range.channels(),
                    range.with_sample_rate(rate),
                ));
            }
        }
    }

    best.map(|(_, _, _, config)| config)
}

/// Pick a supported rate for a device range. The synthesizer rejects rates
/// below 16 kHz, so those ranges are skipped instead of producing a broken
/// stream at 8 kHz.
fn choose_rate(min: u32, max: u32, requested: u32) -> Option<u32> {
    let requested = if (16_000..=192_000).contains(&requested) {
        requested
    } else {
        0
    };
    if requested > 0 {
        return (requested >= min && requested <= max).then_some(requested);
    }
    let preferred = [44_100u32, 48_000, 96_000, 88_200, 176_400, 192_000];
    if let Some(rate) = preferred
        .iter()
        .copied()
        .find(|rate| *rate >= min && *rate <= max)
    {
        return Some(rate);
    }
    let low = min.max(16_000);
    let high = max.min(192_000);
    (low <= high).then_some(low)
}

fn build_stream(
    device: &cpal::Device,
    config: &SupportedStreamConfig,
    player: Player,
    commands: Receiver<Command>,
    loads: Receiver<SongLoad>,
    position: Arc<AtomicU64>,
    buffer_frames: Option<u32>,
    pipes: Arc<LinePipes>,
    main_line: Option<usize>,
    failed: Arc<Vec<bool>>,
) -> Result<cpal::Stream> {
    let mut stream_config = config.config();
    if let Some(frames) = buffer_frames {
        stream_config.buffer_size = cpal::BufferSize::Fixed(frames);
    }
    let channels = stream_config.channels as usize;

    let stream = match config.sample_format() {
        SampleFormat::F32 => make_stream::<f32, _>(
            device,
            stream_config,
            channels,
            player,
            commands,
            loads,
            position,
            pipes,
            main_line,
            failed,
            |sample| sample,
        )?,
        SampleFormat::I16 => make_stream::<i16, _>(
            device,
            stream_config,
            channels,
            player,
            commands,
            loads,
            position,
            pipes,
            main_line,
            failed,
            |sample| (sample.clamp(-1.0, 1.0) * i16::MAX as f32) as i16,
        )?,
        SampleFormat::U16 => make_stream::<u16, _>(
            device,
            stream_config,
            channels,
            player,
            commands,
            loads,
            position,
            pipes,
            main_line,
            failed,
            |sample| ((sample.clamp(-1.0, 1.0) * 0.5 + 0.5) * u16::MAX as f32) as u16,
        )?,
        SampleFormat::I32 => make_stream::<i32, _>(
            device,
            stream_config,
            channels,
            player,
            commands,
            loads,
            position,
            pipes,
            main_line,
            failed,
            |sample| (sample.clamp(-1.0, 1.0) * i32::MAX as f32) as i32,
        )?,
        SampleFormat::U8 => make_stream::<u8, _>(
            device,
            stream_config,
            channels,
            player,
            commands,
            loads,
            position,
            pipes,
            main_line,
            failed,
            |sample| ((sample.clamp(-1.0, 1.0) * 0.5 + 0.5) * u8::MAX as f32) as u8,
        )?,
        other => bail!("unsupported output sample format: {other:?}"),
    };

    Ok(stream)
}

#[allow(clippy::too_many_arguments)]
fn make_stream<T, F>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    channels: usize,
    mut player: Player,
    commands: Receiver<Command>,
    loads: Receiver<SongLoad>,
    position: Arc<AtomicU64>,
    pipes: Arc<LinePipes>,
    main_line: Option<usize>,
    failed: Arc<Vec<bool>>,
    convert: F,
) -> Result<cpal::Stream>
where
    T: cpal::SizedSample,
    F: Fn(f32) -> T + Send + 'static,
{
    let mut left = vec![0.0f32; 4096];
    let mut right = vec![0.0f32; 4096];
    // Detect a line device whose stream is not consuming audio. If it stays
    // silent for about a second, its bus is folded into master and the queue
    // is dropped so the tail cannot appear as a burst when playback stops.
    let mut last_popped = vec![0u64; pipes.len()];
    let mut idle_callbacks = vec![0u32; pipes.len()];
    let mut stalled = vec![false; pipes.len()];
    let mut stall_reported = vec![false; pipes.len()];
    // Optional support diagnostic (`DONTREECRAB_AUDIO_TIMING=1`): reports the
    // worst callback duration and gap every five seconds on stderr.
    let timing = std::env::var_os("DONTREECRAB_AUDIO_TIMING").is_some();
    let mut last_callback = std::time::Instant::now();
    let mut max_callback = std::time::Duration::ZERO;
    let mut max_gap = std::time::Duration::ZERO;
    let mut report_at = std::time::Instant::now();
    let mut quiet_callbacks = 0u32;
    let mut max_jump = 0.0_f32;
    let mut last_sample = (0.0_f32, 0.0_f32);
    let mut jump_callbacks = 0u32;
    let mut jump_report_at = std::time::Instant::now();

    let stream = device.build_output_stream(
        config,
        move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
            promote_audio_thread_once();
            let callback_started = timing.then(std::time::Instant::now);
            if let Some(started) = callback_started {
                max_gap = max_gap.max(started.duration_since(last_callback));
                last_callback = started;
            }
            // Commands are drained without blocking; the callback never waits.
            while let Ok(load) = loads.try_recv() {
                player.queue_load(load);
            }
            while let Ok(command) = commands.try_recv() {
                player.apply(command);
            }

            let frames = data.len() / channels;
            if left.len() < frames {
                left.resize(frames, 0.0);
                right.resize(frames, 0.0);
            }
            player.fill(&mut left[..frames], &mut right[..frames]);
            position.store(player.position_us(), Ordering::Relaxed);

            // Direct buses are mixed into this stream when they belong to the
            // main device or when their device could not be opened. All other
            // buses are published to their extra device stream.
            let (line_count, line_left, line_right) = player.direct_outputs();
            let lines = line_count.min(pipes.len());
            for line in 0..lines {
                let start = line * frames;
                let end = start + frames;
                let failed_line = failed.get(line).copied().unwrap_or(false);
                let has_stream = !failed_line && main_line != Some(line);
                if has_stream {
                    let popped = pipes.popped(line);
                    if popped == last_popped[line] {
                        idle_callbacks[line] = idle_callbacks[line].saturating_add(1);
                    } else {
                        last_popped[line] = popped;
                        idle_callbacks[line] = 0;
                        stalled[line] = false;
                    }
                    if idle_callbacks[line] > 50 && !stalled[line] {
                        stalled[line] = true;
                        pipes.clear(line);
                        if !stall_reported[line] {
                            stall_reported[line] = true;
                            let _ = diag_sender().send(format!(
                                "audio: direct output {} is not consuming audio; \
                                 routing it to master",
                                line + 1
                            ));
                        }
                    }
                }
                if failed_line || main_line == Some(line) || stalled[line] {
                    for index in 0..frames {
                        left[index] += line_left.get(start + index).copied().unwrap_or(0.0);
                        right[index] += line_right.get(start + index).copied().unwrap_or(0.0);
                    }
                } else if let (Some(line_l), Some(line_r)) =
                    (line_left.get(start..end), line_right.get(start..end))
                {
                    pipes.push(line, line_l, line_r, frames);
                }
            }

            if let Some(started) = callback_started {
                max_callback = max_callback.max(started.elapsed());
                if report_at.elapsed() >= std::time::Duration::from_secs(5) {
                    report_at = std::time::Instant::now();
                    let peak = left[..frames]
                        .iter()
                        .chain(&right[..frames])
                        .fold(0.0_f32, |peak, sample| peak.max(sample.abs()));
                    let line_peaks: Vec<f32> = (0..pipes.len())
                        .map(|line| {
                            let start = line * frames;
                            let end = start + frames;
                            match (line_left.get(start..end), line_right.get(start..end)) {
                                (Some(line_left), Some(line_right)) => line_left
                                    .iter()
                                    .chain(line_right)
                                    .fold(0.0_f32, |peak, sample| peak.max(sample.abs())),
                                _ => 0.0,
                            }
                        })
                        .collect();
                    let pipes_len: Vec<usize> =
                        (0..pipes.len()).map(|line| pipes.queued(line)).collect();
                    let underruns: Vec<u64> =
                        (0..pipes.len()).map(|line| pipes.underruns(line)).collect();
                    let _ = diag_sender().send(format!(
                        "audio timing: buffer {frames} frames, peak {peak:.4}, lines {lines}, \
                         line peaks {line_peaks:?}, queues {pipes_len:?}, underruns {underruns:?}, \
                         max callback {:?}, max gap {:?}",
                        max_callback, max_gap
                    ));
                    max_callback = std::time::Duration::ZERO;
                    max_gap = std::time::Duration::ZERO;
                }
            }

            if timing {
                let mut peak = 0.0_f32;
                for index in 0..frames {
                    let (l, r) = (left[index], right[index]);
                    peak = peak.max(l.abs()).max(r.abs());
                    let jump = (l - last_sample.0).abs().max((r - last_sample.1).abs());
                    max_jump = max_jump.max(jump);
                    last_sample = (l, r);
                }
                if peak == 0.0 {
                    quiet_callbacks += 1;
                }
                if max_jump > 0.5 {
                    jump_callbacks += 1;
                }
                if jump_report_at.elapsed() >= std::time::Duration::from_secs(5) {
                    jump_report_at = std::time::Instant::now();
                    let _ = diag_sender().send(format!(
                        "audio output: quiet callbacks {quiet_callbacks}, callbacks with jump > 0.5 {jump_callbacks}, max sample jump {max_jump:.3}"
                    ));
                    quiet_callbacks = 0;
                    jump_callbacks = 0;
                    max_jump = 0.0;
                }
            }

            for (index, frame) in data.chunks_exact_mut(channels).enumerate() {
                if channels == 1 {
                    frame[0] = convert(0.5 * (left[index] + right[index]));
                } else {
                    frame[0] = convert(left[index]);
                    frame[1] = convert(right[index]);
                    for sample in &mut frame[2..] {
                        *sample = convert(0.0);
                    }
                }
            }
        },
        |error| eprintln!("audio output error: {error}"),
        None,
    )?;

    stream.play()?;
    Ok(stream)
}

fn build_line_stream(
    device: &cpal::Device,
    config: &SupportedStreamConfig,
    pipes: Arc<LinePipes>,
    line: usize,
    buffer_frames: Option<u32>,
) -> Result<cpal::Stream> {
    let mut stream_config = config.config();
    if let Some(frames) = buffer_frames {
        stream_config.buffer_size = cpal::BufferSize::Fixed(frames);
    }
    let channels = stream_config.channels as usize;

    let stream = match config.sample_format() {
        SampleFormat::F32 => {
            make_line_stream::<f32, _>(device, stream_config, channels, pipes, line, |sample| {
                sample
            })?
        }
        SampleFormat::I16 => {
            make_line_stream::<i16, _>(device, stream_config, channels, pipes, line, |sample| {
                (sample.clamp(-1.0, 1.0) * i16::MAX as f32) as i16
            })?
        }
        SampleFormat::U16 => {
            make_line_stream::<u16, _>(device, stream_config, channels, pipes, line, |sample| {
                ((sample.clamp(-1.0, 1.0) * 0.5 + 0.5) * u16::MAX as f32) as u16
            })?
        }
        SampleFormat::I32 => {
            make_line_stream::<i32, _>(device, stream_config, channels, pipes, line, |sample| {
                (sample.clamp(-1.0, 1.0) * i32::MAX as f32) as i32
            })?
        }
        SampleFormat::U8 => {
            make_line_stream::<u8, _>(device, stream_config, channels, pipes, line, |sample| {
                ((sample.clamp(-1.0, 1.0) * 0.5 + 0.5) * u8::MAX as f32) as u8
            })?
        }
        other => bail!("unsupported output sample format: {other:?}"),
    };

    Ok(stream)
}

fn make_line_stream<T, F>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    channels: usize,
    pipes: Arc<LinePipes>,
    line: usize,
    convert: F,
) -> Result<cpal::Stream>
where
    T: cpal::SizedSample,
    F: Fn(f32) -> T + Send + 'static,
{
    let mut left = vec![0.0f32; 4096];
    let mut right = vec![0.0f32; 4096];
    let mut reader = LineReader::default();
    let stream = device.build_output_stream(
        config,
        move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
            promote_audio_thread_once();
            let frames = data.len() / channels;
            if left.len() < frames {
                left.resize(frames, 0.0);
                right.resize(frames, 0.0);
            }
            pipes.read(
                line,
                &mut left[..frames],
                &mut right[..frames],
                frames,
                &mut reader,
            );
            for (index, frame) in data.chunks_exact_mut(channels).enumerate() {
                if channels == 1 {
                    frame[0] = convert(0.5 * (left[index] + right[index]));
                } else {
                    frame[0] = convert(left[index]);
                    frame[1] = convert(right[index]);
                    for sample in &mut frame[2..] {
                        *sample = convert(0.0);
                    }
                }
            }
        },
        |error| eprintln!("line output error: {error}"),
        None,
    )?;
    stream.play()?;
    Ok(stream)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_rate_never_falls_below_16khz() {
        assert_eq!(choose_rate(8_000, 8_000, 0), None);
        assert_eq!(choose_rate(8_000, 8_000, 8_000), None);
        assert_eq!(choose_rate(8_000, 96_000, 0), Some(44_100));
        assert_eq!(choose_rate(48_000, 192_000, 0), Some(48_000));
        assert_eq!(choose_rate(8_000, 96_000, 8_000), Some(44_100));
        assert_eq!(choose_rate(8_000, 96_000, 48_000), Some(48_000));
        assert_eq!(choose_rate(96_000, 192_000, 44_100), None);
    }

    #[test]
    fn line_pipes_pass_frames_and_prefill_silence() {
        let pipes = LinePipes::new(1);
        let left = [0.1, 0.2, 0.3, 0.4];
        let right = [-0.1, -0.2, -0.3, -0.4];
        pipes.push(0, &left, &right, 4);

        let mut warm_left = vec![0.0; 3_072];
        let mut warm_right = vec![0.0; 3_072];
        let mut reader = LineReader::default();
        pipes.read(0, &mut warm_left, &mut warm_right, 3_072, &mut reader);
        assert!(
            warm_left[..3_064].iter().all(|sample| *sample == 0.0),
            "the prefill should be silent"
        );

        // The reader may stop on a fractional frame; line up with the pushed
        // block and check that the frames come through with only interpolation
        // error.
        reader.frac = 0.0;
        let mut out_left = [0.0; 4];
        let mut out_right = [0.0; 4];
        pipes.read(0, &mut out_left, &mut out_right, 3, &mut reader);
        for (got, want) in out_left[..3].iter().zip(left.iter()) {
            assert!((got - want).abs() < 0.001, "{got} != {want}");
        }
        for (got, want) in out_right[..3].iter().zip(right.iter()) {
            assert!((got - want).abs() < 0.001, "{got} != {want}");
        }
    }
}
