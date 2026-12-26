//! VST3 insert hosting.
//!
//! VST3 plug-ins are hosted through the `vst3-host` crate, which contains the
//! COM/vtable plumbing. Each instance runs in a `vst3-host-helper` child
//! process when that binary is next to the player (the release layout) or in
//! the cargo target directory, so a crashing plug-in cannot take the player
//! with it; otherwise the module falls back to in-process hosting. The editor
//! still embeds into a host window owned by the player: the helper attaches the
//! plug-in's view to the handle passed across the process boundary.
//!
//! This module adapts a `vst3_host::Plugin` to the mixer's
//! [`rustysynth::InsertPlugin`] trait: stereo block processing, latency
//! reporting for plug-in delay compensation, parameter save/restore and the
//! native editor window.
#![cfg(windows)]

use std::ffi::c_void;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, Once};

use vst3_host::WindowHandle;
use vst3_host::audio::{AudioBuffers, BusDirection, MediaType};
use vst3_host::plugin::Plugin as HostPlugin;

use rustysynth::InsertPlugin;

pub use vst3_host::discovery::AudioClassInfo;

/// Lists the audio classes exported by a VST3 module without loading any of
/// them. Shells such as `WaveShell1-VST3` return one entry per sub-plug-in.
pub fn classes(path: &Path) -> Result<Vec<AudioClassInfo>, String> {
    vst3_host::discovery::list_audio_classes(path)
        .map_err(|error| format!("reading {}: {error}", path.display()))
}

/// Checks a bundle's `moduleinfo.json` for an audio class id. `None` means the
/// bundle has no metadata (a shell such as WaveShell) and must be loaded to
/// know its classes.
pub fn module_has_class(path: &Path, class_id: &str) -> Option<bool> {
    let info = vst3_host::discovery::read_module_info(path)
        .ok()
        .flatten()?;
    Some(
        info.classes
            .iter()
            .any(|class| class.class_id.eq_ignore_ascii_case(class_id)),
    )
}

/// Ensures the main stereo input/output buses are active.
///
/// Some VST3 plug-ins (for example ValhallaRoom) ship with their main buses
/// deactivated; without this the host feeds and reads silent buffers.
fn activate_main_buses(plugin: &mut HostPlugin) {
    let Ok(layout) = plugin.audio_bus_layout() else {
        return;
    };
    if layout.inputs.first().is_some_and(|bus| !bus.active) {
        let _ = plugin.set_bus_active(MediaType::Audio, BusDirection::Input, 0, true);
    }
    if layout.outputs.first().is_some_and(|bus| !bus.active) {
        let _ = plugin.set_bus_active(MediaType::Audio, BusDirection::Output, 0, true);
    }
}

/// Channel counts of the main audio buses (stereo when unknown).
fn main_bus_channels(plugin: &HostPlugin) -> (usize, usize) {
    plugin
        .audio_bus_layout()
        .ok()
        .map(|layout| {
            (
                layout
                    .inputs
                    .first()
                    .map(|bus| bus.channel_count)
                    .unwrap_or(2)
                    .max(1),
                layout
                    .outputs
                    .first()
                    .map(|bus| bus.channel_count)
                    .unwrap_or(2)
                    .max(1),
            )
        })
        .unwrap_or((2, 2))
}

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::UpdateWindow;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect, MSG,
    PM_REMOVE, PeekMessageW, RegisterClassW, SW_SHOW, SWP_NOZORDER, SetWindowPos, ShowWindow,
    TranslateMessage, WNDCLASSW, WS_CHILD, WS_CLIPCHILDREN, WS_CLIPSIBLINGS, WS_POPUP, WS_VISIBLE,
};

/// Registers the plain child window used to host a VST3 editor view.
fn editor_child_class() -> &'static [u16] {
    static CLASS: Once = Once::new();
    static NAME: std::sync::OnceLock<Vec<u16>> = std::sync::OnceLock::new();
    let name = NAME.get_or_init(|| "DontreeCrabVst3Editor\0".encode_utf16().collect());
    CLASS.call_once(|| unsafe {
        let class = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(editor_child_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: GetModuleHandleW(std::ptr::null()),
            hIcon: std::ptr::null_mut(),
            hCursor: std::ptr::null_mut(),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: name.as_ptr(),
        };
        RegisterClassW(&class);
    });
    name
}

unsafe extern "system" fn editor_child_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}

fn create_editor_child(parent: HWND, width: i32, height: i32) -> HWND {
    unsafe {
        CreateWindowExW(
            0,
            editor_child_class().as_ptr(),
            std::ptr::null(),
            WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
            0,
            0,
            width.max(1),
            height.max(1),
            parent,
            std::ptr::null_mut(),
            GetModuleHandleW(std::ptr::null()),
            std::ptr::null_mut(),
        )
    }
}

/// Hidden popup window used only to warm up an instrument at load time.
fn warm_up_window() -> HWND {
    unsafe {
        CreateWindowExW(
            0,
            editor_child_class().as_ptr(),
            std::ptr::null(),
            WS_POPUP,
            0,
            0,
            480,
            360,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            GetModuleHandleW(std::ptr::null()),
            std::ptr::null_mut(),
        )
    }
}

/// Services the Win32 message queue while a plug-in warms up.
///
/// Windows already delivers messages synchronously (`SendMessage`) at any
/// point, so dispatching the queued ones from the UI thread is safe for the
/// window procedure the player uses.
fn pump_messages() {
    unsafe {
        let mut message: MSG = std::mem::zeroed();
        while PeekMessageW(&mut message, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}

/// True when the instrument renders sound for a few common notes.
///
/// Used only to decide whether the off-screen editor warm-up is needed; a
/// silent result is not an error. The probe is deliberately tiny: a large note
/// burst can leave some instruments (Addictive Drums 2) stuck or fire all at
/// once when their engine finally starts.
fn instrument_produces_audio(plugin: &mut HostPlugin, buffers: &mut AudioBuffers) -> bool {
    const NOTES: [(u8, u8); 3] = [(0, 60), (0, 64), (9, 38)];
    for (channel, key) in NOTES {
        if let Some(event) =
            vst3_host::midi::MidiEvent::from_midi_bytes(&[0x90 | channel, key, 100])
        {
            let _ = plugin.send_midi_event(event);
        }
    }
    let mut peak = 0.0_f32;
    for _ in 0..6 {
        buffers.clear();
        if plugin.process_audio(buffers).is_err() {
            break;
        }
        for values in &buffers.outputs {
            for value in values {
                peak = peak.max(value.abs());
            }
        }
    }
    for (channel, key) in NOTES {
        if let Some(event) = vst3_host::midi::MidiEvent::from_midi_bytes(&[0x80 | channel, key, 0])
        {
            let _ = plugin.send_midi_event(event);
        }
    }
    silence_instrument(plugin);
    for _ in 0..4 {
        buffers.clear();
        let _ = plugin.process_audio(buffers);
    }
    peak > 1.0e-4
}

/// Stops every note and controller on an instrument.
///
/// The warm-up probe must never leave a voice (or a queued note) behind for the
/// first real playback block.
fn silence_instrument(plugin: &mut HostPlugin) {
    for channel in 0..16_u8 {
        for controller in [120_u8, 123] {
            if let Some(event) =
                vst3_host::midi::MidiEvent::from_midi_bytes(&[0xB0 | channel, controller, 0])
            {
                let _ = plugin.send_midi_event(event);
            }
        }
    }
}

/// Attaches the instrument's editor to an off-screen window once and renders a
/// few silent blocks before detaching it.
///
/// Some instruments (Addictive Drums 2, for example) only start their audio
/// engine when the editor view is attached for the first time. Without this
/// warm-up their slot stays silent until the user opens the editor; afterwards
/// they keep rendering even though the view is gone.
fn warm_up_instrument(plugin: &mut HostPlugin, buffers: &mut AudioBuffers) {
    if !plugin.info().has_gui {
        return;
    }
    let window = warm_up_window();
    if window.is_null() {
        return;
    }
    // SAFETY: `window` is a live hidden window that outlives the attach below.
    let handle = unsafe { WindowHandle::from_hwnd(window as *mut c_void) };
    // Clear anything the probe left behind before the engine starts.
    silence_instrument(plugin);
    buffers.clear();
    let _ = plugin.process_audio(buffers);
    if plugin.open_editor(handle).is_ok() {
        // Some instruments (Addictive Drums 2) post work to the UI thread
        // during their first attached render, so the warm-up pumps messages and
        // renders a few silent blocks before detaching.
        for _ in 0..16 {
            buffers.clear();
            let _ = plugin.process_audio(buffers);
            pump_messages();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let _ = plugin.close_editor();
    }
    unsafe {
        DestroyWindow(window);
    }
    pump_messages();
}

struct Vst3State {
    /// `None` only while the editor attaches: the long plug-in call runs
    /// without the state lock so the audio thread keeps rendering (dry).
    plugin: Option<HostPlugin>,
    buffers: AudioBuffers,
    sample_rate: f32,
    block_size: usize,
    input_channels: usize,
    output_channels: usize,
    /// HWND of the child window hosting the editor view.
    editor_child: isize,
    /// Dry copy of the current block, used to crossfade around editor opens.
    dry_left: Vec<f32>,
    dry_right: Vec<f32>,
    /// Wet share of the output (0 = dry, 1 = fully processed).
    wet_gain: f32,
}

/// How a VST3 module is hosted: as an insert effect or as a VSTi instrument.
#[derive(Clone, Copy, PartialEq, Eq)]
enum PluginRole {
    Effect,
    Instrument,
}

/// A VST3 insert that can sit in a mixer strip's plug-in chain.
pub struct Vst3Insert {
    name: String,
    vendor: String,
    /// Audio processor class id (VST3 `PluginInfo.uid`).
    uid: String,
    /// Size learned at load time; the live editor reports its own size later.
    editor_size: (i32, i32),
    /// Cached at load time so opening an editor never creates a throwaway
    /// probe view just to ask whether it can resize (Waves' WaveShell is
    /// fragile about repeated create/release of views).
    editor_can_resize: bool,
    has_editor: bool,
    /// True for a VSTi instrument (no audio input, MIDI-driven).
    instrument: bool,
    /// True when the plug-in runs in its own `vst3-host-helper` process.
    isolated: bool,
    /// Latency cached for the audio thread: polling an isolated helper from every
    /// render block would put IPC on the real-time path.
    latency_samples: AtomicUsize,
    /// Set when the helper stopped answering; the UI thread calls `recover`.
    crashed: AtomicBool,
    /// The editor is about to attach; the audio thread ramps to dry and stops
    /// calling the plug-in so the attach cannot stall the render callback.
    bypass: AtomicBool,
    /// The audio thread finished ramping to dry and is not inside the plug-in.
    audio_idle: AtomicBool,
    /// Parameter ids in the order reported by the plug-in.
    parameter_ids: Vec<u32>,
    state: Mutex<Vst3State>,
    editor_open: AtomicBool,
}

impl std::fmt::Debug for Vst3Insert {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Vst3Insert")
            .field("name", &self.name)
            .field("vendor", &self.vendor)
            .finish()
    }
}

impl Vst3Insert {
    /// Loads a VST3 plug-in for a stereo insert chain.
    ///
    /// `path` may point at a `.vst3` bundle directory or at the module file
    /// inside it; the `vst3-host` loader accepts both.
    pub fn load(path: &Path, sample_rate: f32, block_size: usize) -> Result<Arc<Self>, String> {
        Self::load_with_role(path, None, PluginRole::Effect, sample_rate, block_size)
    }

    /// Loads one specific audio class from a module that exports several
    /// plug-ins (Waves' WaveShell and other shells). `class_id` is the
    /// canonical 32-hex id returned by [`classes`].
    pub fn load_class(
        path: &Path,
        class_id: &str,
        sample_rate: f32,
        block_size: usize,
    ) -> Result<Arc<Self>, String> {
        Self::load_with_role(
            path,
            Some(class_id),
            PluginRole::Effect,
            sample_rate,
            block_size,
        )
    }

    /// Loads a VST3 instrument (no audio input, stereo MIDI-driven output).
    pub fn load_instrument(
        path: &Path,
        sample_rate: f32,
        block_size: usize,
    ) -> Result<Arc<Self>, String> {
        Self::load_with_role(path, None, PluginRole::Instrument, sample_rate, block_size)
    }

    /// Loads one instrument class from a multi-class VST3 module.
    pub fn load_instrument_class(
        path: &Path,
        class_id: &str,
        sample_rate: f32,
        block_size: usize,
    ) -> Result<Arc<Self>, String> {
        Self::load_with_role(
            path,
            Some(class_id),
            PluginRole::Instrument,
            sample_rate,
            block_size,
        )
    }

    fn load_with_role(
        path: &Path,
        class_id: Option<&str>,
        role: PluginRole,
        sample_rate: f32,
        block_size: usize,
    ) -> Result<Arc<Self>, String> {
        let block_size = block_size.clamp(8, 4096);
        // VST3 always runs inside the player. The out-of-process host had a
        // synchronous IPC bridge that could not keep up with the mixer's insert
        // blocks on real machines (constant dropouts), so the app does not use
        // it at all; the `vst3-host-helper` binary stays available as an
        // experiment only.
        let isolated = false;
        let input_channels = match role {
            PluginRole::Effect => 2,
            PluginRole::Instrument => 0,
        };
        let mut host = vst3_host::Vst3Host::builder()
            .sample_rate(sample_rate as f64)
            .block_size(block_size)
            .input_channels(input_channels)
            .output_channels(2)
            .build()
            .map_err(|error| format!("creating the VST3 host: {error}"))?;
        let loaded = match class_id {
            Some(class_id) => host.load_plugin_class(path, class_id),
            None => host.load_plugin(path),
        };
        let mut plugin = loaded.map_err(|error| format!("loading {}: {error}", path.display()))?;
        match role {
            PluginRole::Effect => {
                if plugin.info().audio_inputs == 0 || plugin.info().audio_outputs == 0 {
                    return Err(format!(
                        "{} is an instrument (no audio input), not an insert effect",
                        path.display()
                    ));
                }
            }
            PluginRole::Instrument => {
                if plugin.info().audio_outputs == 0 {
                    return Err(format!(
                        "{} has no audio output and cannot be used as a VSTi",
                        path.display()
                    ));
                }
                if plugin.info().audio_inputs > 0 {
                    return Err(format!(
                        "{} has an audio input and is not a VSTi instrument",
                        path.display()
                    ));
                }
            }
        }
        activate_main_buses(&mut plugin);
        plugin
            .start_processing()
            .map_err(|error| format!("starting {}: {error}", path.display()))?;
        let info = plugin.info().clone();
        // Instruments carry their whole state in the VST3 state blob; skipping
        // the parameter enumeration keeps heavy synths from delaying the load.
        let parameter_ids = if role == PluginRole::Instrument {
            Vec::new()
        } else {
            plugin
                .get_parameters()
                .unwrap_or_default()
                .into_iter()
                .map(|parameter| parameter.id)
                .collect()
        };
        let editor_size = plugin.get_editor_size().unwrap_or((480, 360));
        let editor_can_resize = plugin.editor_can_resize();
        let latency_samples = plugin.latency_samples() as usize;
        let (input_channels, output_channels) = main_bus_channels(&plugin);
        let buffers = AudioBuffers::new(
            input_channels,
            output_channels,
            block_size,
            sample_rate as f64,
        );
        Ok(Arc::new(Self {
            name: info.name,
            vendor: info.vendor,
            uid: info.uid,
            editor_size,
            editor_can_resize,
            has_editor: info.has_gui,
            instrument: role == PluginRole::Instrument,
            isolated,
            latency_samples: AtomicUsize::new(latency_samples),
            crashed: AtomicBool::new(false),
            bypass: AtomicBool::new(false),
            audio_idle: AtomicBool::new(false),
            parameter_ids,
            state: Mutex::new(Vst3State {
                plugin: Some(plugin),
                buffers,
                sample_rate,
                block_size,
                input_channels,
                output_channels,
                editor_child: 0,
                dry_left: Vec::new(),
                dry_right: Vec::new(),
                wet_gain: 1.0,
            }),
            editor_open: AtomicBool::new(false),
        }))
    }

    /// Warm-up for an instrument slot; see [`InsertPlugin::warm_up`].
    ///
    /// Renders a short probe with notes spread over the melodic and drum ranges.
    /// A silent instrument then gets one off-screen editor attach, which is what
    /// starts the engine of a few plug-ins (Addictive Drums 2). Audio-capable
    /// instruments never attach a view here, so their editors are untouched.
    pub fn warm_up(&self) {
        if !self.instrument {
            return;
        }
        let mut state = self.lock();
        if !state
            .plugin
            .as_ref()
            .is_some_and(|plugin| plugin.info().has_gui)
        {
            return;
        }
        // Keep the plug-in out of the shared state while probing and attaching:
        // the audio thread then renders dry silence instead of waiting for the
        // editor attach, which can take a moment on a heavy instrument.
        let Some(mut plugin) = state.plugin.take() else {
            return;
        };
        if !instrument_produces_audio(&mut plugin, &mut state.buffers) {
            warm_up_instrument(&mut plugin, &mut state.buffers);
        }
        state.plugin = Some(plugin);
    }

    /// Refreshes the cached latency outside the audio thread.
    fn refresh_latency(&self) {
        if !self.isolated {
            return;
        }
        let state = self.lock();
        if let Some(plugin) = state.plugin.as_ref() {
            let latency = plugin.latency_samples() as usize;
            self.latency_samples.store(latency, Ordering::Relaxed);
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vst3State> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn try_lock(&self) -> Option<std::sync::MutexGuard<'_, Vst3State>> {
        self.state.try_lock().ok()
    }

    pub fn vendor(&self) -> &str {
        &self.vendor
    }

    /// VST3 audio processor class id.
    pub fn uid(&self) -> &str {
        &self.uid
    }

    /// Serializes the plug-in state for the mixer config.
    pub fn state_blob(&self) -> Option<Vec<u8>> {
        let state = self.lock();
        state
            .plugin
            .as_ref()
            .and_then(|plugin| plugin.save_state().ok())
    }

    /// Restores a state blob from [`Self::state_blob`].
    pub fn restore_state_blob(&self, data: &[u8]) -> bool {
        let mut state = self.lock();
        state
            .plugin
            .as_mut()
            .is_some_and(|plugin| plugin.load_state(data).is_ok())
    }

    /// Writes the plug-in state as a Steinberg `.vstpreset` file.
    pub fn save_preset(&self, path: &Path) -> Result<(), String> {
        let state = self.lock();
        let plugin = state
            .plugin
            .as_ref()
            .ok_or_else(|| "the plug-in is busy opening its editor".to_owned())?;
        plugin
            .save_vstpreset(path)
            .map_err(|error| format!("writing {}: {error}", path.display()))
    }

    /// Applies a Steinberg `.vstpreset` file to the running plug-in.
    pub fn load_preset(&self, path: &Path) -> Result<(), String> {
        let result = {
            let mut state = self.lock();
            let plugin = state
                .plugin
                .as_mut()
                .ok_or_else(|| "the plug-in is busy opening its editor".to_owned())?;
            plugin
                .load_vstpreset(path)
                .map_err(|error| format!("reading {}: {error}", path.display()))
        };
        if result.is_ok() {
            // A preset can switch oversampling (and so the reported latency).
            self.refresh_latency();
        }
        result
    }
}

impl InsertPlugin for Vst3Insert {
    fn name(&self) -> &str {
        if self.name.is_empty() {
            "VST3"
        } else {
            &self.name
        }
    }

    fn vendor(&self) -> &str {
        Vst3Insert::vendor(self)
    }

    fn uid(&self) -> Option<String> {
        Some(Vst3Insert::uid(self).to_owned())
    }

    fn state_blob(&self) -> Option<Vec<u8>> {
        Vst3Insert::state_blob(self)
    }

    fn restore_state_blob(&self, data: &[u8]) -> bool {
        Vst3Insert::restore_state_blob(self, data)
    }

    fn prepare(&self, sample_rate: f32, block_size: usize) {
        let block_size = block_size.clamp(8, 4096);
        let mut state = self.lock();
        if (state.sample_rate - sample_rate).abs() < 0.5 && state.block_size == block_size {
            return;
        }
        let Vst3State {
            plugin,
            buffers,
            sample_rate: current_rate,
            block_size: current_block,
            input_channels,
            output_channels,
            ..
        } = &mut *state;
        let Some(plugin) = plugin.as_mut() else {
            return;
        };
        let _ = plugin.stop_processing();
        if plugin.reconfigure(sample_rate as f64, block_size).is_ok() {
            *current_rate = sample_rate;
            *current_block = block_size;
            activate_main_buses(plugin);
            let (inputs, outputs) = main_bus_channels(plugin);
            *input_channels = inputs;
            *output_channels = outputs;
            *buffers = AudioBuffers::new(inputs, outputs, block_size, sample_rate as f64);
            let _ = plugin.start_processing();
        } else {
            // Keep the old configuration rather than leaving the plug-in
            // stopped; an old block size still processes the first frames.
            let _ = plugin.start_processing();
        }
        self.latency_samples
            .store(plugin.latency_samples() as usize, Ordering::Relaxed);
    }

    fn latency(&self) -> usize {
        // The cached value keeps IPC off the render path; it is refreshed by the
        // UI-thread calls below and whenever the plug-in reconfigures.
        self.latency_samples.load(Ordering::Relaxed)
    }

    /// VST3 editors run on the loader/editor thread that owns their host
    /// window, so opening one never attaches the view on the UI thread.
    fn needs_main_thread_editor(&self) -> bool {
        false
    }

    fn set_editor_bounds(&self, width: i32, height: i32) {
        let width = width.max(1);
        let height = height.max(1);
        let mut state = self.lock();
        if state.editor_child != 0 {
            unsafe {
                SetWindowPos(
                    state.editor_child as HWND,
                    std::ptr::null_mut(),
                    0,
                    0,
                    width,
                    height,
                    SWP_NOZORDER,
                );
            }
        }
        if let Some(plugin) = state.plugin.as_mut() {
            let _ = plugin.resize_editor(width, height);
        }
    }

    fn take_editor_resize_request(&self) -> Option<(i32, i32)> {
        let request = {
            let state = self.lock();
            state
                .plugin
                .as_ref()
                .and_then(|plugin| plugin.take_editor_resize_request())
        };
        if request.is_some() {
            // An editor resize (oversampling/look-ahead) can change latency.
            self.refresh_latency();
        }
        request
    }

    fn save_preset(&self, path: &Path) -> Result<(), String> {
        Vst3Insert::save_preset(self, path)
    }

    fn load_preset(&self, path: &Path) -> Result<(), String> {
        Vst3Insert::load_preset(self, path)
    }

    fn editor_can_resize(&self) -> bool {
        let state = self.lock();
        if let Some(plugin) = state.plugin.as_ref() {
            if let Some(resizable) = plugin.attached_editor_can_resize() {
                return resizable;
            }
        }
        // Never ask the plug-in to create a temporary view just to answer
        // this: the load-time answer is cached instead.
        self.editor_can_resize
    }

    fn process(&self, left: &mut [f32], right: &mut [f32]) {
        let frames = left.len().min(right.len());
        if frames == 0 {
            return;
        }
        let mut state = self.lock();
        let bypass = self.bypass.load(Ordering::Relaxed);
        let instrument = self.instrument;
        let sample_rate = state.sample_rate.max(8_000.0) as f32;
        // About 10 ms between dry and wet: long enough to hide the switch,
        // short enough that opening an editor does not mute the strip for long.
        let step = 1.0 / (sample_rate * 0.010).max(1.0);
        let Vst3State {
            plugin,
            buffers,
            block_size,
            input_channels,
            output_channels,
            dry_left,
            dry_right,
            wet_gain,
            ..
        } = &mut *state;
        let block = *block_size;
        let input_channels = *input_channels;
        let output_channels = *output_channels;
        let mut offset = 0;
        while offset < frames {
            let count = (frames - offset).min(block);
            if dry_left.len() < count {
                dry_left.resize(count, 0.0);
                dry_right.resize(count, 0.0);
            }
            if instrument {
                dry_left[..count].fill(0.0);
                dry_right[..count].fill(0.0);
            } else {
                dry_left[..count].copy_from_slice(&left[offset..offset + count]);
                dry_right[..count].copy_from_slice(&right[offset..offset + count]);
            }

            let target = if bypass { 0.0 } else { 1.0 };
            let mut processed = false;
            if let Some(plugin) = plugin.as_mut() {
                if *wet_gain > 0.0 || target > 0.0 {
                    if buffers.block_size < count
                        || buffers.inputs.len() != input_channels
                        || buffers.outputs.len() != output_channels
                    {
                        *buffers = AudioBuffers::new(
                            input_channels,
                            output_channels,
                            block,
                            sample_rate as f64,
                        );
                    }
                    if input_channels == 1 {
                        for index in 0..count {
                            buffers.inputs[0][index] =
                                (left[offset + index] + right[offset + index]) * 0.5;
                        }
                    } else if input_channels >= 2 {
                        buffers.inputs[0][..count].copy_from_slice(&left[offset..offset + count]);
                        buffers.inputs[1][..count].copy_from_slice(&right[offset..offset + count]);
                        for channel in 2..input_channels {
                            buffers.inputs[channel][..count].fill(0.0);
                        }
                    }
                    for channel in 0..input_channels {
                        buffers.inputs[channel][count..].fill(0.0);
                    }
                    if plugin.process_audio(buffers).is_ok() {
                        processed = true;
                    } else if self.isolated {
                        // Leave the dry input in place and let the UI thread
                        // respawn the helper; blocking here would stall every
                        // strip.
                        self.crashed.store(true, Ordering::Relaxed);
                    }
                }
            }
            for index in 0..count {
                if processed {
                    let (wet_left, wet_right) = if output_channels == 1 {
                        let sample = buffers.outputs[0][index];
                        (sample, sample)
                    } else if output_channels >= 2 {
                        (buffers.outputs[0][index], buffers.outputs[1][index])
                    } else {
                        (dry_left[index], dry_right[index])
                    };
                    let gain = *wet_gain;
                    left[offset + index] = wet_left * gain + dry_left[index] * (1.0 - gain);
                    right[offset + index] = wet_right * gain + dry_right[index] * (1.0 - gain);
                }
                // Without a processed block the dry input stays untouched.
                *wet_gain = (*wet_gain + if bypass { -step } else { step }).clamp(0.0, 1.0);
            }
            offset += count;
        }
        // Once the ramp reached dry the audio thread is clear of the plug-in,
        // so the UI may take it for a long editor attach.
        self.audio_idle
            .store(bypass && *wet_gain <= 0.0, Ordering::Relaxed);
    }

    fn is_instrument(&self) -> bool {
        self.instrument
    }

    fn warm_up(&self) {
        Vst3Insert::warm_up(self)
    }

    fn send_midi(&self, message: &[u8]) {
        let Some(event) = vst3_host::midi::MidiEvent::from_midi_bytes(message) else {
            return;
        };
        let mut state = self.lock();
        if let Some(plugin) = state.plugin.as_mut() {
            let _ = plugin.send_midi_event(event);
        }
    }

    fn has_editor(&self) -> bool {
        self.has_editor
    }

    fn editor_size(&self) -> (i32, i32) {
        let state = self.lock();
        let Some(plugin) = state.plugin.as_ref() else {
            return self.editor_size;
        };
        // An attached editor reports its live size. Without one, return the
        // size learned at load time instead of asking the controller for a
        // throwaway probe view (repeated view create/release crashes some
        // WaveShell versions when the editor is reopened).
        plugin
            .attached_editor_size()
            .ok()
            .flatten()
            .unwrap_or(self.editor_size)
    }

    fn open_editor(&self, parent: isize) -> bool {
        if !self.has_editor {
            return false;
        }
        {
            let state = self.lock();
            if state.editor_child != 0 {
                return true;
            }
        }
        let mut rect = RECT::default();
        // SAFETY: `parent` is the HWND of the host window created by
        // `vst_editor`; it stays alive while this editor is open.
        let ok = unsafe { GetClientRect(parent as HWND, &mut rect) };
        if ok == 0 {
            return false;
        }
        let width = (rect.right - rect.left).max(1);
        let height = (rect.bottom - rect.top).max(1);
        let child = create_editor_child(parent as HWND, width, height);
        if child.is_null() {
            return false;
        }
        // Show the frame before attaching: plug-ins create their view window
        // hidden and only show it when the parent is already visible. A parent
        // shown after the fact does not notify a cross-process child, which is
        // what the out-of-process host creates.
        unsafe {
            ShowWindow(child, SW_SHOW);
            UpdateWindow(child);
        }

        // Attaching an editor can take hundreds of milliseconds (Pro-R 2 loads
        // its whole UI). Ramp the audio thread to dry first, then take the
        // plug-in out of the shared state so that call cannot stall the render
        // callback. Audio continues through the dry signal and blends back in
        // when the editor is up.
        self.bypass.store(true, Ordering::SeqCst);
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(60);
        while !self.audio_idle.load(Ordering::SeqCst) && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let plugin = self.lock().plugin.take();
        let Some(mut plugin) = plugin else {
            self.bypass.store(false, Ordering::SeqCst);
            self.audio_idle.store(false, Ordering::SeqCst);
            unsafe {
                DestroyWindow(child);
            }
            return false;
        };
        let handle = unsafe { WindowHandle::from_hwnd(child as *mut c_void) };
        let result = plugin.open_editor(handle);
        {
            let mut state = self.lock();
            if result.is_ok() && !self.isolated {
                // Forward the real host size; `open_editor` attaches with a
                // default view rect and some editors stay blank without this.
                // An isolated view has already reported its own size (the
                // editor frame is fitted to it below), so leave it alone.
                let _ = plugin.resize_editor(width, height);
            }
            if result.is_ok() {
                state.editor_child = child as isize;
            }
            state.plugin = Some(plugin);
        }
        self.bypass.store(false, Ordering::SeqCst);
        self.audio_idle.store(false, Ordering::SeqCst);
        match result {
            Ok(()) => {
                unsafe {
                    ShowWindow(child, SW_SHOW);
                    UpdateWindow(child);
                }
                self.editor_open.store(true, Ordering::Relaxed);
                true
            }
            Err(_) => {
                unsafe {
                    DestroyWindow(child);
                }
                false
            }
        }
    }

    fn close_editor(&self) {
        // Detaching a heavy view can take a moment too; keep it off the audio
        // thread by ramping to dry and taking the plug-in out, like opening.
        self.bypass.store(true, Ordering::SeqCst);
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(60);
        while !self.audio_idle.load(Ordering::SeqCst) && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let plugin = self.lock().plugin.take();
        if let Some(mut plugin) = plugin {
            let _ = plugin.close_editor();
            self.lock().plugin = Some(plugin);
        }
        self.bypass.store(false, Ordering::SeqCst);
        self.audio_idle.store(false, Ordering::SeqCst);
        let mut state = self.lock();
        if state.editor_child != 0 {
            unsafe {
                DestroyWindow(state.editor_child as HWND);
            }
            state.editor_child = 0;
        }
        self.editor_open.store(false, Ordering::Relaxed);
    }

    fn editor_idle(&self) {
        if !self.editor_open.load(Ordering::Relaxed) {
            return;
        }
        if self.isolated {
            // The helper owns the editor's timers, meter feedback, host
            // requests and resize handling on its own UI thread. Sending a
            // command per UI frame here made the player wait whenever the
            // plug-in's UI thread was busy (dragging a knob), which felt like
            // the app hanging.
            return;
        }
        // Skip this tick when the audio callback owns the plug-in; never make
        // the render thread wait for editor servicing.
        let Some(mut state) = self.try_lock() else {
            return;
        };
        let Some(plugin) = state.plugin.as_mut() else {
            return;
        };
        // Deliver the messages the processor queued from the audio thread
        // (meters, spectrum analysers, gain reduction) to the edit controller.
        plugin.service_run_loop();
        // In-process: the processor reports its own moving values (gain
        // reduction, an LFO driving a knob) through `outputParameterChanges`.
        // The edit controller only shows them when the host feeds the points
        // back with `setParamNormalized`, so without this a compressor's GR
        // meter stays frozen while audio is clearly running.
        for (id, value) in plugin.get_parameter_changes() {
            let _ = plugin.set_parameter(id, value.clamp(0.0, 1.0));
        }
        // Honour pending routing/size requests from the plug-in.
        let _ = plugin.service_host_requests();
    }

    fn needs_recovery(&self) -> bool {
        self.crashed.load(Ordering::Relaxed)
    }

    fn recover(&self) {
        if !self.isolated {
            return;
        }
        let mut state = self.lock();
        let Some(plugin) = state.plugin.as_mut() else {
            return;
        };
        if plugin.recover().is_ok() {
            // The helper comes back stopped; resume on the same buses.
            activate_main_buses(plugin);
            let _ = plugin.start_processing();
            let latency = plugin.latency_samples() as usize;
            self.latency_samples.store(latency, Ordering::Relaxed);
        }
        self.crashed.store(false, Ordering::Relaxed);
    }

    fn parameter_count(&self) -> usize {
        self.parameter_ids.len()
    }

    fn parameters(&self) -> Vec<f32> {
        // The periodic UI snapshot must not block the audio thread; skip this
        // round when the render callback is inside the plug-in.
        let Some(state) = self.try_lock() else {
            return Vec::new();
        };
        let Some(plugin) = state.plugin.as_ref() else {
            return Vec::new();
        };
        let Ok(parameters) = plugin.get_parameters() else {
            return Vec::new();
        };
        if self.isolated {
            // Editors change oversampling (and with it the look-ahead) rarely;
            // the periodic snapshot is a good place to pick that up.
            self.latency_samples
                .store(plugin.latency_samples() as usize, Ordering::Relaxed);
        }
        parameters
            .into_iter()
            .map(|parameter| parameter.value as f32)
            .collect()
    }

    fn set_parameters(&self, values: &[f32]) {
        let mut state = self.lock();
        let Some(plugin) = state.plugin.as_mut() else {
            return;
        };
        for (index, value) in values.iter().enumerate() {
            let Some(id) = self.parameter_ids.get(index) else {
                break;
            };
            if value.is_finite() {
                let _ = plugin.set_parameter(*id, (*value as f64).clamp(0.0, 1.0));
            }
        }
    }
}
