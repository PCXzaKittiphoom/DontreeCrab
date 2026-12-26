use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, OnceLock};

/// Flush-to-zero / denormals-are-zero guard for the audio callback.
///
/// A biquad, compressor or reverb tail decaying toward silence can spend many
/// blocks in the denormal range, where x86 floating-point arithmetic slows down
/// by orders of magnitude. Soloing or muting many strips at once leaves their
/// EQ/compressor/filter states running on silence and triggers exactly that
/// audio-thread stall. The guard enables FTZ and DAZ for the current callback
/// and restores the previous FPU state when it ends.
mod denormal {
    #[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
    mod imp {
        #![allow(deprecated)]

        #[cfg(target_arch = "x86")]
        use core::arch::x86::{_mm_getcsr, _mm_setcsr};
        #[cfg(target_arch = "x86_64")]
        use core::arch::x86_64::{_mm_getcsr, _mm_setcsr};

        const FTZ: u32 = 1 << 15;
        const DAZ: u32 = 1 << 6;

        pub(crate) struct Guard {
            previous: u32,
        }

        impl Guard {
            #[inline]
            pub(crate) fn new() -> Self {
                #[allow(deprecated)]
                let previous = unsafe { _mm_getcsr() };
                #[allow(deprecated)]
                unsafe {
                    _mm_setcsr(previous | FTZ | DAZ);
                }
                Guard { previous }
            }
        }

        impl Drop for Guard {
            #[inline]
            fn drop(&mut self) {
                #[allow(deprecated)]
                unsafe {
                    _mm_setcsr(self.previous);
                }
            }
        }
    }

    #[cfg(target_arch = "aarch64")]
    mod imp {
        const FZ: u64 = 1 << 24;

        pub(crate) struct Guard {
            previous: u64,
        }

        impl Guard {
            #[inline]
            pub(crate) fn new() -> Self {
                let previous: u64;
                unsafe {
                    core::arch::asm!("mrs {}, fpcr", out(reg) previous, options(nomem, nostack));
                    core::arch::asm!("msr fpcr, {}", in(reg) previous | FZ, options(nomem, nostack));
                }
                Guard { previous }
            }
        }

        impl Drop for Guard {
            #[inline]
            fn drop(&mut self) {
                unsafe {
                    core::arch::asm!("msr fpcr, {}", in(reg) self.previous, options(nomem, nostack));
                }
            }
        }
    }

    #[cfg(not(any(target_arch = "x86_64", target_arch = "x86", target_arch = "aarch64")))]
    mod imp {
        pub(crate) struct Guard;

        impl Guard {
            #[inline]
            pub(crate) fn new() -> Self {
                Guard
            }
        }
    }

    pub(crate) use imp::Guard as DenormalGuard;
}

use denormal::DenormalGuard;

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

use super::MIXER_OUTPUT_CHANNELS;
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
    /// Output channels the main stream should open (8 for a 7.1 device).
    pub main_channels: u16,
    /// Output channels each direct line device should open (8 for 7.1).
    pub line_channels: Vec<u16>,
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
    /// Whether the main stream must open 8 channels for a surround line.
    pub main_channels: u16,
    /// Channel count each line device needs in `devices` order.
    pub line_channels: Vec<u16>,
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

    let config = choose_config(&device, options.sample_rate, options.main_channels)?;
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
    let requested_main_channels = options.main_channels.max(2);
    if requested_main_channels > 2 && actual_channels < requested_main_channels {
        line_errors.push(format!(
            "{device_name}: does not support {requested_main_channels}-channel (7.1) output at {sample_rate} Hz; using stereo"
        ));
    }
    let mut failed = vec![false; line_devices.len()];
    for (index, id) in line_devices.iter().enumerate() {
        if Some(index) == main_line {
            continue;
        }
        let required_channels = options.line_channels.get(index).copied().unwrap_or(2);
        match open_line_stream(
            &host,
            id,
            sample_rate,
            Arc::clone(&pipes),
            index,
            required_channels,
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
        let handle = unsafe {
            windows_sys::Win32::System::Threading::AvSetMmThreadCharacteristicsW(
                name.as_ptr(),
                &mut task,
            )
        };
        if handle.is_null() {
            // MMCSS can be unavailable (disabled service, restricted VM,
            // some audio drivers). Fall back to a high thread priority so the
            // callback still beats GUI work.
            unsafe {
                windows_sys::Win32::System::Threading::SetThreadPriority(
                    windows_sys::Win32::System::Threading::GetCurrentThread(),
                    windows_sys::Win32::System::Threading::THREAD_PRIORITY_TIME_CRITICAL,
                );
            }
        } else {
            // Pro Audio class alone is not enough: explicitly raise the
            // priority so a busy UI thread cannot delay the callback.
            unsafe {
                windows_sys::Win32::System::Threading::AvSetMmThreadPriority(
                    handle,
                    windows_sys::Win32::System::Threading::AVRT_PRIORITY_CRITICAL,
                );
            }
        }
    });
}

#[cfg(not(windows))]
fn promote_audio_thread_once() {}

/// Per-device queues produced by the main stream and consumed by the extra
/// output streams. Values are interleaved 8-channel (7.1) frames.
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

/// Target queue depth in frames. Sized for three missed 10 ms callbacks:
/// two streams on the same interface can starve each other for ~30 ms, and a
/// shallower queue turns that into dropouts.
const LINE_PREFILL_FRAMES: usize = 3_072;
/// Ring capacity in f32 samples: same 16 384-frame depth as the earlier stereo
/// queue, expanded to 8 channels per frame.
const LINE_QUEUE_SAMPLES: usize = 16_384 * MIXER_OUTPUT_CHANNELS;

/// Fractional reader used to follow a line device's clock. A tiny rate
/// correction keeps the queue near its target depth. It keeps one frame of
/// look-ahead so interpolation never has to read ahead in the queue.
#[derive(Default)]
struct LineReader {
    frac: f64,
    step: f64,
    current: Option<[f32; MIXER_OUTPUT_CHANNELS]>,
    next: Option<[f32; MIXER_OUTPUT_CHANNELS]>,
    /// Last output frame, held and faded when the queue runs dry so a late
    /// main callback is a short dip instead of a hard click.
    last: [f32; MIXER_OUTPUT_CHANNELS],
}

impl LinePipes {
    fn new(lines: usize) -> Self {
        let mut producers = Vec::with_capacity(lines);
        let mut consumers = Vec::with_capacity(lines);
        for _ in 0..lines {
            let (mut producer, consumer) = rtrb::RingBuffer::new(LINE_QUEUE_SAMPLES);
            for _ in 0..LINE_PREFILL_FRAMES * MIXER_OUTPUT_CHANNELS {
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
            .map(|queue| queue.slots() / MIXER_OUTPUT_CHANNELS)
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

    /// Publishes planar 8-channel frames for one line to its device stream.
    fn push(&self, line: usize, channels: &[&[f32]; MIXER_OUTPUT_CHANNELS], frames: usize) {
        let Some(queue) = self.producers.get(line) else {
            return;
        };
        let Ok(mut queue) = queue.lock() else {
            return;
        };
        let available = queue.slots() / MIXER_OUTPUT_CHANNELS;
        for index in 0..frames.min(available) {
            for source in channels {
                let _ = queue.push(source.get(index).copied().unwrap_or(0.0));
            }
        }
    }

    fn read(
        &self,
        line: usize,
        out: &mut [[f32; MIXER_OUTPUT_CHANNELS]],
        frames: usize,
        reader: &mut LineReader,
    ) {
        let Some(queue) = self.consumers.get(line) else {
            out[..frames].fill([0.0; MIXER_OUTPUT_CHANNELS]);
            return;
        };
        let Ok(mut queue) = queue.lock() else {
            out[..frames].fill([0.0; MIXER_OUTPUT_CHANNELS]);
            return;
        };
        let target = LINE_PREFILL_FRAMES as f64;
        let depth = (queue.slots() / MIXER_OUTPUT_CHANNELS) as f64;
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
                hold_last(reader, &mut out[index]);
                continue;
            }
            if reader.next.is_none() {
                reader.next = pop_frame(&mut queue);
            }
            let Some(current) = reader.current else {
                underrun += 1;
                hold_last(reader, &mut out[index]);
                continue;
            };
            let Some(next) = reader.next else {
                // A single frame is not enough to interpolate; wait for the
                // next main callback instead of reusing stale audio.
                reader.current = None;
                reader.frac = 0.0;
                underrun += 1;
                hold_last(reader, &mut out[index]);
                continue;
            };
            let t = reader.frac as f32;
            let mut frame = [0.0_f32; MIXER_OUTPUT_CHANNELS];
            for channel in 0..MIXER_OUTPUT_CHANNELS {
                frame[channel] = current[channel] + (next[channel] - current[channel]) * t;
            }
            out[index] = frame;
            reader.last = frame;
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

/// Pop one interleaved 8-channel frame from a line queue.
fn pop_frame(queue: &mut rtrb::Consumer<f32>) -> Option<[f32; MIXER_OUTPUT_CHANNELS]> {
    let mut frame = [0.0_f32; MIXER_OUTPUT_CHANNELS];
    for sample in &mut frame {
        *sample = queue.pop().ok()?;
    }
    Some(frame)
}

/// Hold the last frame with a short decay instead of dropping straight to
/// zero, so a missed callback sounds like a tiny dip rather than a click.
fn hold_last(reader: &mut LineReader, out: &mut [f32; MIXER_OUTPUT_CHANNELS]) {
    for sample in &mut reader.last {
        *sample *= 0.9995;
        if sample.abs() < 1e-5 {
            *sample = 0.0;
        }
    }
    *out = reader.last;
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

/// Pick a supported config at the main stream's rate: 8 channels for a line
/// that uses 7.1 surround placements, otherwise stereo (or, failing that,
/// mono).
fn choose_line_config(
    device: &cpal::Device,
    sample_rate: u32,
    required_channels: u16,
) -> Option<SupportedStreamConfig> {
    if required_channels > 2 {
        choose_config_for(device, sample_rate, required_channels)
    } else {
        choose_config_for(device, sample_rate, 2)
            .or_else(|| choose_config_for(device, sample_rate, 1))
    }
}

fn open_line_stream(
    host: &cpal::Host,
    device_id: &str,
    sample_rate: u32,
    pipes: Arc<LinePipes>,
    line: usize,
    required_channels: u16,
    buffer_frames: Option<u32>,
) -> Result<cpal::Stream> {
    let device = select_exact_device(host, device_id)
        .with_context(|| format!("output device {device_id} was not found"))?;
    let config = choose_line_config(&device, sample_rate, required_channels)
        .with_context(|| {
            if required_channels > 2 {
                format!(
                    "output device {device_id} does not support {required_channels}-channel (7.1) output at {sample_rate} Hz"
                )
            } else {
                format!("output device {device_id} does not support {sample_rate} Hz")
            }
        })?;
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

/// Maps one 7.1 line frame to a stream with `channels` channels. Streams with
/// 8 or more channels receive the standard order FL, FR, FC, SW, RL, RR, SL,
/// SR. A stereo or mono stream folds the surround channels to the front pair
/// so audio is not lost on a device without 7.1 support.
fn downmix_output_frame(
    source: &[f32; MIXER_OUTPUT_CHANNELS],
    channels: usize,
) -> [f32; MIXER_OUTPUT_CHANNELS] {
    if channels >= MIXER_OUTPUT_CHANNELS {
        return *source;
    }
    let mut out = [0.0_f32; MIXER_OUTPUT_CHANNELS];
    if channels <= 1 {
        out[0] = 0.5 * (source[0] + source[1])
            + 0.25 * (source[2] + source[3] + source[4] + source[5] + source[6] + source[7]);
    } else {
        out[0] = source[0] + source[2] + source[3] + source[4] + source[6];
        out[1] = source[1] + source[2] + source[3] + source[5] + source[7];
    }
    out
}

fn write_output_frame<T, F>(frame: &mut [T], source: &[f32; MIXER_OUTPUT_CHANNELS], convert: &F)
where
    T: cpal::SizedSample,
    F: Fn(f32) -> T,
{
    let channels = frame.len();
    if channels == 0 {
        return;
    }
    let mixed = downmix_output_frame(source, channels);
    if channels == 1 {
        frame[0] = convert(mixed[0]);
        return;
    }
    frame[0] = convert(mixed[0]);
    frame[1] = convert(mixed[1]);
    if channels >= MIXER_OUTPUT_CHANNELS {
        for (channel, sample) in mixed.iter().enumerate().skip(2) {
            frame[channel] = convert(*sample);
        }
        for sample in &mut frame[MIXER_OUTPUT_CHANNELS..] {
            *sample = convert(0.0);
        }
    } else {
        for sample in &mut frame[2..] {
            *sample = convert(0.0);
        }
    }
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
    let mut mix = vec![[0.0f32; MIXER_OUTPUT_CHANNELS]; 4096];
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
            let _denormals = DenormalGuard::new();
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
            if mix.len() < frames {
                mix.resize(frames, [0.0; MIXER_OUTPUT_CHANNELS]);
            }
            player.fill(&mut left[..frames], &mut right[..frames]);
            position.store(player.position_us(), Ordering::Relaxed);

            // Start with the master stereo mix on the front pair, then fold in
            // the direct lines that this stream owns or has to fall back to.
            for index in 0..frames {
                mix[index] = [0.0; MIXER_OUTPUT_CHANNELS];
                mix[index][0] = left[index];
                mix[index][1] = right[index];
            }

            // Direct buses stay in this stream (on their mapped 7.1 channels)
            // when they belong to the main device, failed to open, or stalled.
            // All other buses are published to their extra device stream.
            let (line_count, _line_frames, line_data) = player.direct_outputs();
            let stride = frames;
            let lines = line_count.min(pipes.len());
            for line in 0..lines {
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
                    for channel in 0..MIXER_OUTPUT_CHANNELS {
                        let start = (line * MIXER_OUTPUT_CHANNELS + channel) * stride;
                        if let Some(source) = line_data.get(start..start + frames) {
                            for index in 0..frames {
                                mix[index][channel] += source[index];
                            }
                        }
                    }
                } else {
                    let channel_slices: [&[f32]; MIXER_OUTPUT_CHANNELS] =
                        std::array::from_fn(|channel| {
                            let start = (line * MIXER_OUTPUT_CHANNELS + channel) * stride;
                            line_data.get(start..start + frames).unwrap_or(&[])
                        });
                    pipes.push(line, &channel_slices, frames);
                }
            }

            if let Some(started) = callback_started {
                max_callback = max_callback.max(started.elapsed());
                if report_at.elapsed() >= std::time::Duration::from_secs(5) {
                    report_at = std::time::Instant::now();
                    let peak = mix[..frames]
                        .iter()
                        .flatten()
                        .fold(0.0_f32, |peak, sample| peak.max(sample.abs()));
                    let line_peaks: Vec<f32> = (0..pipes.len())
                        .map(|line| {
                            let mut peak = 0.0_f32;
                            for channel in 0..MIXER_OUTPUT_CHANNELS {
                                let start =
                                    (line * MIXER_OUTPUT_CHANNELS + channel) * stride;
                                if let Some(source) = line_data.get(start..start + frames) {
                                    peak = source.iter().fold(peak, |peak, sample| {
                                        peak.max(sample.abs())
                                    });
                                }
                            }
                            peak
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
                write_output_frame(frame, &mix[index], &convert);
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
    let mut frames_out = vec![[0.0f32; MIXER_OUTPUT_CHANNELS]; 4096];
    let mut reader = LineReader::default();
    let stream = device.build_output_stream(
        config,
        move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
            let _denormals = DenormalGuard::new();
            promote_audio_thread_once();
            let frames = data.len() / channels;
            if frames_out.len() < frames {
                frames_out.resize(frames, [0.0; MIXER_OUTPUT_CHANNELS]);
            }
            pipes.read(line, &mut frames_out[..frames], frames, &mut reader);
            for (index, frame) in data.chunks_exact_mut(channels).enumerate() {
                write_output_frame(frame, &frames_out[index], &convert);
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

    #[cfg(any(target_arch = "x86_64", target_arch = "x86", target_arch = "aarch64"))]
    #[test]
    fn denormal_guard_flushes_and_restores_fpu_state() {
        use std::hint::black_box;
        let make = || black_box(f32::MIN_POSITIVE) * black_box(0.01_f32);
        let without = make();
        assert!(without > 0.0 && without < f32::MIN_POSITIVE);
        let with = {
            let _guard = DenormalGuard::new();
            make()
        };
        assert_eq!(with, 0.0, "FTZ/DAZ did not flush the denormal");
        let after = make();
        assert!(
            after > 0.0 && after < f32::MIN_POSITIVE,
            "FPU state was not restored"
        );
    }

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
    fn output_frames_map_seven_point_one_and_fold_stereo() {
        let source = [1.0_f32, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0];
        let mut frame = [0.0_f32; 8];
        write_output_frame(&mut frame, &source, &|sample| sample);
        assert_eq!(frame, source);
        let mut stereo = [0.0_f32; 2];
        write_output_frame(&mut stereo, &source, &|sample| sample);
        assert_eq!(stereo, [20.0, 23.0]);
        let mut mono = [0.0_f32; 1];
        write_output_frame(&mut mono, &source, &|sample| sample);
        assert!((mono[0] - 9.75).abs() < 1e-6);
        let front = [1.0_f32, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        let mut front_stereo = [7.0_f32; 6];
        write_output_frame(&mut front_stereo, &front, &|sample| sample);
        assert_eq!(front_stereo, [1.0, 2.0, 0.0, 0.0, 0.0, 0.0]);
    }

    #[test]
    fn line_pipes_pass_frames_and_prefill_silence() {
        let pipes = LinePipes::new(1);
        let channels = [
            [0.1_f32, 0.2, 0.3, 0.4],
            [-0.1, -0.2, -0.3, -0.4],
            [0.2, 0.3, 0.4, 0.5],
            [-0.2, -0.3, -0.4, -0.5],
            [0.3, 0.4, 0.5, 0.6],
            [-0.3, -0.4, -0.5, -0.6],
            [0.4, 0.5, 0.6, 0.7],
            [-0.4, -0.5, -0.6, -0.7],
        ];
        let channel_slices: [&[f32]; MIXER_OUTPUT_CHANNELS] =
            std::array::from_fn(|channel| &channels[channel][..]);
        pipes.push(0, &channel_slices, 4);

        let mut warm = vec![[0.0f32; MIXER_OUTPUT_CHANNELS]; LINE_PREFILL_FRAMES];
        let mut reader = LineReader::default();
        pipes.read(0, &mut warm, LINE_PREFILL_FRAMES, &mut reader);
        assert!(
            warm[..LINE_PREFILL_FRAMES - 8]
                .iter()
                .flatten()
                .all(|sample| *sample == 0.0),
            "the prefill should be silent"
        );

        // The reader may stop on a fractional frame; line up with the pushed
        // block and check that the frames come through with only interpolation
        // error.
        reader.frac = 0.0;
        let mut out = [[0.0f32; MIXER_OUTPUT_CHANNELS]; 3];
        pipes.read(0, &mut out, 3, &mut reader);
        for channel in 0..MIXER_OUTPUT_CHANNELS {
            for frame in 0..3 {
                let got = out[frame][channel];
                let want = channels[channel][frame];
                assert!(
                    (got - want).abs() < 0.001,
                    "channel {channel} frame {frame}: {got} != {want}"
                );
            }
        }
    }
}
