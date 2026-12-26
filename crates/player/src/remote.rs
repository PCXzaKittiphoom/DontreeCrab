//! LAN remote control: small HTTP server, live state snapshot and command queue.
//!
//! The server binds `0.0.0.0:<port>` only while remote control is enabled from
//! the main window's right-click menu. The browser gets one self-contained
//! page (Thai/English follows the player language) and talks JSON over HTTP.
//! Polling keeps the page in sync; commands are queued and applied on the UI
//! thread, so the server never touches the audio engine directly.

use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const DEFAULT_PORT: u16 = 3939;
const HTML: &str = include_str!("remote.html");
const MAX_REQUEST: usize = 16 * 1024;
/// A browser that stops polling for this long is no longer counted as connected.
const CLIENT_TIMEOUT: Duration = Duration::from_secs(5);

/// One song shown in the playlist or search results on the remote page.
#[derive(Clone, Default, Serialize)]
pub struct RemoteTrack {
    pub path: String,
    pub code: String,
    pub title: String,
    pub artist: String,
    /// Lower-case source format key (`kar`, `ncn`, `midi`, `mp3`, ...).
    pub format: String,
}

/// One of the 16 MIDI controller channels shown on the remote page.
#[derive(Clone, Default, Serialize)]
pub struct RemoteChannel {
    /// Zero-based MIDI channel (the page shows it as `index + 1`).
    pub index: usize,
    pub used: bool,
    pub muted: bool,
    pub soloed: bool,
    pub locked: bool,
    pub key_offset: i32,
    pub program: u8,
    pub bank: u8,
    pub program_name: String,
    pub volume: u8,
    pub pan: u8,
    pub reverb: u8,
    pub chorus: u8,
    /// Notes currently sounding on this channel (MIDI note numbers).
    pub notes: Vec<u8>,
}

/// One mixer strip exposed to the remote page.
#[derive(Clone, Default, Serialize)]
pub struct RemoteMixerStrip {
    pub index: usize,
    pub name: String,
    pub volume: f32,
    pub mute: bool,
    pub solo: bool,
    /// True when the strip belongs to the loaded song (or an active utility).
    pub active: bool,
}

/// One of the MIDI controller's eight one-shot sound-effect slots.
#[derive(Clone, Default, Serialize)]
pub struct RemoteSfxSlot {
    /// One-based slot number shown on the page (1..=8).
    pub slot: u8,
    /// File stem of the loaded effect; empty when the slot is empty.
    pub name: String,
    pub available: bool,
    /// True while this effect is currently sounding.
    pub active: bool,
}

/// A translated choice (used for the Multi SoundFont preset list).
#[derive(Clone, Default, Serialize)]
pub struct RemoteChoice {
    pub key: String,
    pub label: String,
}

/// One box of the remote chord display.
#[derive(Clone, Default, Serialize)]
pub struct RemoteChordBox {
    /// 1-based bar number.
    pub bar: u32,
    pub label: String,
    /// True for the bar currently playing.
    pub current: bool,
}

/// Snapshot of the player state sent to the browser.
#[derive(Clone, Default, Serialize)]
pub struct RemoteState {
    pub lang: String,
    pub playing: bool,
    pub paused: bool,
    pub has_song: bool,
    pub position_ms: u64,
    pub duration_ms: u64,
    pub code: String,
    pub title: String,
    pub artist: String,
    /// Lower-case source format key of the loaded song (`kar`, `ncn`, ...).
    pub format: String,
    pub volume: i32,
    pub transpose: i32,
    pub bpm: i32,
    pub bpm_adjust: i32,
    pub melody_on: bool,
    pub repeat: bool,
    pub playlist: Vec<RemoteTrack>,
    pub current_path: Option<String>,
    /// The song that will play next (playlist order / repeat), if any.
    pub next_track: Option<RemoteTrack>,
    pub search_query: String,
    pub search_field: String,
    pub search_results: Vec<RemoteTrack>,
    pub clients: usize,
    /// True when the request carries a valid controller session.
    pub controller: bool,
    /// True when the player has configured a controller PIN.
    pub controller_pin_set: bool,
    /// Lyric lines of the loaded song (in display order).
    pub lyric_lines: Vec<String>,
    /// Zero-based index of the line the MIDI cursor is currently on, or -1.
    pub lyric_line: i32,
    /// Lyric cursor style: "modern_upper" or "legacy_cursor".
    pub lyric_cursor: String,
    /// Chord display windows for desktop (5 boxes), tablet (4) and mobile (2).
    pub chord_boxes_5: Vec<RemoteChordBox>,
    pub chord_boxes_4: Vec<RemoteChordBox>,
    pub chord_boxes_2: Vec<RemoteChordBox>,
    /// Selected MIDI controller channel (0..15).
    pub controller_channel: usize,
    /// State of every MIDI controller channel.
    pub controller_channels: Vec<RemoteChannel>,
    pub metronome: bool,
    pub multi_soundfont_preset: String,
    pub multi_soundfont_presets: Vec<RemoteChoice>,
    pub message_text: String,
    pub message_playing: bool,
    /// Mixer strips (instrument/drum groups and utility strips).
    pub mixer_strips: Vec<RemoteMixerStrip>,
    /// Insert bus strips (0..MIXER_BUSES-1).
    pub mixer_buses: Vec<RemoteMixerStrip>,
    /// Effect send return strips (0..MIXER_SENDS-1).
    pub mixer_sends: Vec<RemoteMixerStrip>,
    /// MIDI controller sound-effect slots (1..=8).
    pub sfx_slots: Vec<RemoteSfxSlot>,
}

/// A command sent from the remote page; applied on the UI thread.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum RemoteCommand {
    PlayPause,
    Stop,
    Next,
    Prev,
    Seek { position_ms: u64 },
    Volume { percent: f32 },
    Transpose { delta: i32 },
    TransposeReset,
    Bpm { delta: i32 },
    BpmReset,
    ToggleMelody,
    ToggleRepeat,
    PlayPath { path: String },
    AddPath { path: String },
    RemovePath { path: String },
    Search { query: String, field: String },
    ControllerChannel { channel: u8 },
    NoteOn { channel: u8, key: u8, velocity: u8 },
    NoteOff { channel: u8, key: u8 },
    StopNotes,
    ControllerMute { channel: u8 },
    ControllerSolo { channel: u8 },
    ControllerTranspose { channel: u8, semitones: i32 },
    ControllerProgram { channel: u8, program: u8 },
    ControllerBank { channel: u8, bank: u8 },
    ControllerLock { channel: u8, locked: bool },
    ControllerVolume { channel: u8, value: u8 },
    ControllerPan { channel: u8, value: u8 },
    ControllerReverb { channel: u8, value: u8 },
    ControllerChorus { channel: u8, value: u8 },
    ToggleMetronome,
    SendMessage { text: String },
    StopMessage,
    SetMultiSoundfontPreset { preset: String },
    MixerVolume { strip: u8, volume: f32 },
    MixerMute { strip: u8 },
    MixerSolo { strip: u8 },
    MixerBusVolume { bus: u8, volume: f32 },
    MixerBusMute { bus: u8 },
    MixerBusSolo { bus: u8 },
    MixerSendVolume { send: u8, volume: f32 },
    MixerSendMute { send: u8 },
    MixerSendSolo { send: u8 },
    PlaySoundEffect { slot: u8 },
    StopSoundEffect,
}

impl RemoteCommand {
    /// True for commands that require a logged-in controller session.
    /// Playback and Search/Playlist commands stay available to every device
    /// that has the QR/URL token.
    pub fn requires_controller(&self) -> bool {
        !matches!(
            self,
            Self::PlayPause
                | Self::Stop
                | Self::Next
                | Self::Prev
                | Self::Seek { .. }
                | Self::Volume { .. }
                | Self::Transpose { .. }
                | Self::TransposeReset
                | Self::Bpm { .. }
                | Self::BpmReset
                | Self::ToggleMelody
                | Self::ToggleRepeat
                | Self::PlayPath { .. }
                | Self::AddPath { .. }
                | Self::RemovePath { .. }
                | Self::Search { .. }
        )
    }
}

/// A controller session held in memory by the server.
#[derive(Clone, Debug)]
pub struct RemoteSession {
    pub token: String,
    pub ip: String,
    pub device: String,
    pub created: Instant,
    pub last_seen: Instant,
}

/// Session summary shown in the player's Controller settings window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteSessionInfo {
    pub id: String,
    pub ip: String,
    pub device: String,
    pub connected_secs: u64,
    pub idle_secs: u64,
}

const PIN_HASH_ITERATIONS: u32 = 10_000;
const LOGIN_MAX_FAILURES: u32 = 5;
const LOGIN_WINDOW: Duration = Duration::from_secs(60);

/// Valid controller PIN format: exactly 6 ASCII digits.
pub fn valid_pin(pin: &str) -> bool {
    pin.len() == 6 && pin.chars().all(|ch| ch.is_ascii_digit())
}

/// Random hex salt for a controller PIN.
pub fn generate_pin_salt() -> String {
    generate_token()
}

/// Iterated salted SHA-256 hash of a controller PIN (hex).
pub fn pin_hash(salt: &str, pin: &str) -> String {
    let mut digest = Sha256::new();
    digest.update(salt.as_bytes());
    digest.update(pin.as_bytes());
    let mut hash = digest.finalize();
    for _ in 1..PIN_HASH_ITERATIONS {
        let mut round = Sha256::new();
        round.update(hash);
        round.update(salt.as_bytes());
        hash = round.finalize();
    }
    hash.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut diff = 0u8;
    for (a, b) in left.iter().zip(right) {
        diff |= a ^ b;
    }
    diff == 0
}

#[derive(Deserialize)]
struct LoginRequest {
    pin: String,
    #[serde(default)]
    device: String,
}

#[derive(Deserialize)]
struct LogoutRequest {
    #[serde(default)]
    session: String,
}

/// State shared between the UI thread and the server thread.
pub struct RemoteShared {
    pub state: RemoteState,
    pub commands: VecDeque<RemoteCommand>,
    pub clients: HashMap<String, Instant>,
    pub sessions: HashMap<String, RemoteSession>,
    pub controller_pin_salt: String,
    pub controller_pin_hash: String,
    pub login_failures: HashMap<String, (u32, Instant)>,
    pub running: bool,
    pub error: Option<String>,
    pub url: String,
    pub port: u16,
    pub token: String,
    pub repaint: Option<eframe::egui::Context>,
}

impl Default for RemoteShared {
    fn default() -> Self {
        Self {
            state: RemoteState::default(),
            commands: VecDeque::new(),
            clients: HashMap::new(),
            sessions: HashMap::new(),
            controller_pin_salt: String::new(),
            controller_pin_hash: String::new(),
            login_failures: HashMap::new(),
            running: false,
            error: None,
            url: String::new(),
            port: DEFAULT_PORT,
            token: String::new(),
            repaint: None,
        }
    }
}

/// Owns the running server thread and its shared state.
pub struct RemoteControl {
    shared: Arc<Mutex<RemoteShared>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    running_port: Option<u16>,
    running_token: Option<String>,
    /// Last bind failure, so `ensure` does not retry every frame.
    failed: Option<(u16, String, String)>,
}

impl Default for RemoteControl {
    fn default() -> Self {
        Self::new()
    }
}

impl RemoteControl {
    pub fn new() -> Self {
        Self {
            shared: Arc::new(Mutex::new(RemoteShared::default())),
            stop: Arc::new(AtomicBool::new(false)),
            thread: None,
            running_port: None,
            running_token: None,
            failed: None,
        }
    }

    pub fn shared(&self) -> Arc<Mutex<RemoteShared>> {
        Arc::clone(&self.shared)
    }

    /// Stop the server thread (if any) and clear the live URL.
    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
        self.running_port = None;
        self.running_token = None;
        self.failed = None;
        if let Ok(mut shared) = self.shared.lock() {
            shared.running = false;
            shared.url.clear();
            shared.clients.clear();
            shared.sessions.clear();
            shared.login_failures.clear();
            shared.error = None;
        }
    }

    /// Update the controller PIN hash used by the login endpoint. Changing the
    /// PIN logs out every existing controller session.
    pub fn set_controller_pin(&self, salt: &str, hash: &str) {
        if let Ok(mut shared) = self.shared.lock() {
            if shared.controller_pin_salt != salt || shared.controller_pin_hash != hash {
                shared.controller_pin_salt = salt.to_owned();
                shared.controller_pin_hash = hash.to_owned();
                shared.sessions.clear();
                shared.login_failures.clear();
            }
        }
    }

    /// Snapshot of currently logged-in controller sessions for the player UI.
    pub fn sessions(&self) -> Vec<RemoteSessionInfo> {
        let Ok(shared) = self.shared.lock() else {
            return Vec::new();
        };
        let now = Instant::now();
        let mut list: Vec<RemoteSessionInfo> = shared
            .sessions
            .values()
            .map(|session| RemoteSessionInfo {
                id: session.token.clone(),
                ip: session.ip.clone(),
                device: session.device.clone(),
                connected_secs: now.duration_since(session.created).as_secs(),
                idle_secs: now.duration_since(session.last_seen).as_secs(),
            })
            .collect();
        list.sort_by(|a, b| a.idle_secs.cmp(&b.idle_secs));
        list
    }

    pub fn revoke_session(&self, id: &str) {
        if let Ok(mut shared) = self.shared.lock() {
            shared.sessions.remove(id);
        }
    }

    pub fn revoke_all_sessions(&self) {
        if let Ok(mut shared) = self.shared.lock() {
            shared.sessions.clear();
        }
    }

    /// Start the server on `port` with `token`, or keep it running when the
    /// same port and token are already active. Bind errors are remembered
    /// until the port or token changes.
    pub fn ensure(&mut self, port: u16, token: &str, ctx: &eframe::egui::Context) {
        if self.running_port == Some(port) && self.running_token.as_deref() == Some(token) {
            if let Ok(mut shared) = self.shared.lock() {
                shared.repaint = Some(ctx.clone());
            }
            return;
        }
        if let Some((failed_port, failed_token, _)) = &self.failed
            && *failed_port == port
            && failed_token == token
        {
            return;
        }
        self.stop();
        self.failed = None;
        let listener = match TcpListener::bind(("0.0.0.0", port)) {
            Ok(listener) => listener,
            Err(err) => {
                let message = format!("port {port}: {err}");
                self.failed = Some((port, token.to_owned(), message.clone()));
                if let Ok(mut shared) = self.shared.lock() {
                    shared.running = false;
                    shared.error = Some(message);
                    shared.url.clear();
                    shared.port = port;
                    shared.token = token.to_owned();
                    shared.repaint = Some(ctx.clone());
                }
                return;
            }
        };
        if let Err(err) = listener.set_nonblocking(true) {
            let message = format!("port {port}: {err}");
            self.failed = Some((port, token.to_owned(), message.clone()));
            if let Ok(mut shared) = self.shared.lock() {
                shared.running = false;
                shared.error = Some(message);
            }
            return;
        }
        let ip = lan_ip().unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST));
        let url = format!("http://{ip}:{port}/?t={token}");
        let stop = Arc::new(AtomicBool::new(false));
        {
            let mut shared = self.shared.lock().unwrap();
            shared.running = true;
            shared.error = None;
            shared.url = url;
            shared.port = port;
            shared.token = token.to_owned();
            shared.clients.clear();
            shared.state.clients = 0;
            shared.repaint = Some(ctx.clone());
        }
        let thread_shared = Arc::clone(&self.shared);
        let thread_stop = Arc::clone(&stop);
        match std::thread::Builder::new()
            .name("dontreecrab-remote".to_owned())
            .spawn(move || serve(listener, thread_shared, thread_stop))
        {
            Ok(handle) => {
                self.stop = stop;
                self.thread = Some(handle);
                self.running_port = Some(port);
                self.running_token = Some(token.to_owned());
            }
            Err(err) => {
                let message = format!("remote thread: {err}");
                self.failed = Some((port, token.to_owned(), message.clone()));
                if let Ok(mut shared) = self.shared.lock() {
                    shared.running = false;
                    shared.error = Some(message);
                    shared.url.clear();
                }
            }
        }
    }

    /// Replace the state snapshot read by the server.
    pub fn update_state(&self, state: RemoteState) {
        if let Ok(mut shared) = self.shared.lock() {
            shared.state = state;
        }
    }
}

impl Drop for RemoteControl {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Best guess for the LAN IPv4 address of this machine.
///
/// Connecting a UDP socket does not send any packet; it only asks the routing
/// table which local address would reach the target network.
pub fn lan_ip() -> Option<IpAddr> {
    for target in ["8.8.8.8:80", "1.1.1.1:80", "192.168.1.1:80", "10.0.0.1:80"] {
        let Ok(socket) = UdpSocket::bind("0.0.0.0:0") else {
            continue;
        };
        if socket.connect(target).is_err() {
            continue;
        }
        if let Ok(addr) = socket.local_addr()
            && !addr.ip().is_loopback()
            && !addr.ip().is_unspecified()
        {
            return Some(addr.ip());
        }
    }
    None
}

/// Random-looking access token (20 hex characters) mixed from time and pid.
pub fn generate_token() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let mut hasher = Sha256::new();
    hasher.update(now.as_nanos().to_le_bytes());
    hasher.update(std::process::id().to_le_bytes());
    let stack = &now as *const _ as usize;
    hasher.update(stack.to_le_bytes());
    let later = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    hasher.update(later.as_nanos().to_le_bytes());
    let digest = hasher.finalize();
    digest
        .iter()
        .take(10)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// QR matrix for `text` (true = dark module), or `None` when too long.
pub fn qr_matrix(text: &str) -> Option<Vec<Vec<bool>>> {
    let code = qrcodegen::QrCode::encode_text(text, qrcodegen::QrCodeEcc::Medium).ok()?;
    let size = code.size();
    let mut rows = Vec::with_capacity(size as usize);
    for y in 0..size {
        let mut row = Vec::with_capacity(size as usize);
        for x in 0..size {
            row.push(code.get_module(x, y));
        }
        rows.push(row);
    }
    Some(rows)
}

fn serve(listener: TcpListener, shared: Arc<Mutex<RemoteShared>>, stop: Arc<AtomicBool>) {
    while !stop.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((stream, addr)) => {
                let shared = Arc::clone(&shared);
                let _ = std::thread::Builder::new()
                    .name("dontreecrab-remote-req".to_owned())
                    .spawn(move || handle_connection(stream, addr, shared));
            }
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(15));
            }
            Err(_) => std::thread::sleep(Duration::from_millis(50)),
        }
    }
}

fn handle_connection(mut stream: TcpStream, addr: SocketAddr, shared: Arc<Mutex<RemoteShared>>) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    let mut buffer = Vec::with_capacity(1024);
    let mut temp = [0u8; 1024];
    let header_end = loop {
        match stream.read(&mut temp) {
            Ok(0) => break None,
            Ok(read) => {
                buffer.extend_from_slice(&temp[..read]);
                if let Some(position) = buffer.windows(4).position(|w| w == b"\r\n\r\n") {
                    break Some(position + 4);
                }
                if buffer.len() > MAX_REQUEST {
                    break None;
                }
            }
            Err(_) => break None,
        }
    };
    let Some(header_end) = header_end else {
        write_response(
            &mut stream,
            400,
            "text/plain; charset=utf-8",
            b"Bad request",
        );
        return;
    };
    let header_text = String::from_utf8_lossy(&buffer[..header_end]).into_owned();
    let mut lines = header_text.split("\r\n");
    let Some(request_line) = lines.next() else {
        return;
    };
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("");
    let mut content_length = 0usize;
    for line in lines {
        if let Some((name, value)) = line.split_once(':')
            && name.trim().eq_ignore_ascii_case("content-length")
        {
            content_length = value.trim().parse().unwrap_or(0);
        }
    }
    if content_length > MAX_REQUEST {
        write_response(&mut stream, 400, "text/plain; charset=utf-8", b"Too large");
        return;
    }
    while buffer.len() < header_end + content_length {
        match stream.read(&mut temp) {
            Ok(0) | Err(_) => break,
            Ok(read) => buffer.extend_from_slice(&temp[..read]),
        }
    }
    let body_end = (header_end + content_length).min(buffer.len());
    let body = &buffer[header_end..body_end];
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let token = query_param(query, "t").unwrap_or_default();
    let session = query_param(query, "s").unwrap_or_default();

    let (expected_token, running) = {
        let shared = shared.lock().unwrap();
        (shared.token.clone(), shared.running)
    };
    if !running {
        write_response(
            &mut stream,
            503,
            "text/plain; charset=utf-8",
            b"Remote control is off",
        );
        return;
    }
    if token != expected_token {
        write_response(
            &mut stream,
            403,
            "text/plain; charset=utf-8",
            b"Invalid token",
        );
        return;
    }

    match path {
        "/" | "/index.html" => {
            write_response(
                &mut stream,
                200,
                "text/html; charset=utf-8",
                HTML.as_bytes(),
            );
        }
        "/favicon.ico" => {
            write_response(&mut stream, 204, "image/x-icon", b"");
        }
        "/api/login" => {
            if method != "POST" {
                write_response(
                    &mut stream,
                    405,
                    "application/json; charset=utf-8",
                    b"{\"ok\":false}",
                );
                return;
            }
            let request: LoginRequest = match serde_json::from_slice(body) {
                Ok(request) => request,
                Err(_) => {
                    write_response(
                        &mut stream,
                        400,
                        "application/json; charset=utf-8",
                        b"{\"ok\":false,\"error\":\"bad_request\"}",
                    );
                    return;
                }
            };
            let (status, response) = {
                let mut shared = shared.lock().unwrap();
                if shared.controller_pin_hash.is_empty() || shared.controller_pin_salt.is_empty() {
                    (
                        403,
                        "{\"ok\":false,\"error\":\"not_configured\"}".to_owned(),
                    )
                } else {
                    let now = Instant::now();
                    let ip = addr.ip().to_string();
                    let blocked = shared
                        .login_failures
                        .get(&ip)
                        .is_some_and(|(count, since)| {
                            *count >= LOGIN_MAX_FAILURES
                                && now.duration_since(*since) < LOGIN_WINDOW
                        });
                    if blocked {
                        (
                            429,
                            "{\"ok\":false,\"error\":\"too_many_attempts\"}".to_owned(),
                        )
                    } else {
                        let salt = shared.controller_pin_salt.clone();
                        let expected = shared.controller_pin_hash.clone();
                        let actual = pin_hash(&salt, &request.pin);
                        if !constant_time_eq(actual.as_bytes(), expected.as_bytes()) {
                            let entry = shared.login_failures.entry(ip).or_insert((0, now));
                            if now.duration_since(entry.1) >= LOGIN_WINDOW {
                                *entry = (0, now);
                            }
                            entry.0 = entry.0.saturating_add(1);
                            (403, "{\"ok\":false,\"error\":\"invalid_pin\"}".to_owned())
                        } else {
                            shared.login_failures.remove(&ip);
                            let mut token = generate_token();
                            while shared.sessions.contains_key(&token) {
                                token = generate_token();
                            }
                            let device = sanitize_device(&request.device);
                            shared.sessions.insert(
                                token.clone(),
                                RemoteSession {
                                    token: token.clone(),
                                    ip,
                                    device,
                                    created: now,
                                    last_seen: now,
                                },
                            );
                            (200, format!("{{\"ok\":true,\"session\":\"{token}\"}}"))
                        }
                    }
                }
            };
            write_response(
                &mut stream,
                status,
                "application/json; charset=utf-8",
                response.as_bytes(),
            );
        }
        "/api/logout" => {
            if method != "POST" {
                write_response(
                    &mut stream,
                    405,
                    "application/json; charset=utf-8",
                    b"{\"ok\":false}",
                );
                return;
            }
            let request: LogoutRequest = serde_json::from_slice(body).unwrap_or(LogoutRequest {
                session: String::new(),
            });
            let id = if request.session.is_empty() {
                session.clone()
            } else {
                request.session
            };
            if let Ok(mut shared) = shared.lock() {
                shared.sessions.remove(&id);
            }
            write_response(
                &mut stream,
                200,
                "application/json; charset=utf-8",
                b"{\"ok\":true}",
            );
        }
        "/api/state" => {
            let state = {
                let mut shared = shared.lock().unwrap();
                let now = Instant::now();
                shared.clients.insert(addr.ip().to_string(), now);
                shared
                    .clients
                    .retain(|_, seen| now.duration_since(*seen) <= CLIENT_TIMEOUT);
                let controller = if session.is_empty() {
                    false
                } else if let Some(entry) = shared.sessions.get_mut(&session) {
                    entry.last_seen = now;
                    true
                } else {
                    false
                };
                let count = shared.clients.len();
                let pin_set = !shared.controller_pin_hash.is_empty()
                    && !shared.controller_pin_salt.is_empty();
                let mut state = shared.state.clone();
                state.clients = count;
                state.controller = controller;
                state.controller_pin_set = pin_set;
                state
            };
            let json = serde_json::to_vec(&state).unwrap_or_else(|_| b"{}".to_vec());
            write_response(&mut stream, 200, "application/json; charset=utf-8", &json);
        }
        "/api/command" => {
            if method != "POST" {
                write_response(
                    &mut stream,
                    405,
                    "application/json; charset=utf-8",
                    b"{\"ok\":false}",
                );
                return;
            }
            match serde_json::from_slice::<RemoteCommand>(body) {
                Ok(command) => {
                    if command.requires_controller() {
                        let allowed = {
                            let mut shared = shared.lock().unwrap();
                            if session.is_empty() {
                                false
                            } else if let Some(entry) = shared.sessions.get_mut(&session) {
                                entry.last_seen = Instant::now();
                                true
                            } else {
                                false
                            }
                        };
                        if !allowed {
                            write_response(
                                &mut stream,
                                403,
                                "application/json; charset=utf-8",
                                b"{\"ok\":false,\"error\":\"controller_required\"}",
                            );
                            return;
                        }
                    }
                    let repaint = {
                        let mut shared = shared.lock().unwrap();
                        shared.commands.push_back(command);
                        shared.repaint.clone()
                    };
                    if let Some(ctx) = repaint {
                        ctx.request_repaint();
                    }
                    write_response(
                        &mut stream,
                        200,
                        "application/json; charset=utf-8",
                        b"{\"ok\":true}",
                    );
                }
                Err(_) => {
                    write_response(
                        &mut stream,
                        400,
                        "application/json; charset=utf-8",
                        b"{\"ok\":false}",
                    );
                }
            }
        }
        _ => {
            write_response(&mut stream, 404, "text/plain; charset=utf-8", b"Not found");
        }
    }
}

fn sanitize_device(device: &str) -> String {
    let cleaned: String = device
        .chars()
        .filter(|ch| !ch.is_control())
        .take(60)
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        "Unknown device".to_owned()
    } else {
        trimmed.to_owned()
    }
}

fn query_param(query: &str, key: &str) -> Option<String> {
    for pair in query.split('&') {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        if name == key {
            return Some(value.to_owned());
        }
    }
    None
}

fn write_response(stream: &mut TcpStream, status: u16, content_type: &str, body: &[u8]) {
    let reason = match status {
        200 => "OK",
        204 => "No Content",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        429 => "Too Many Requests",
        503 => "Service Unavailable",
        _ => "OK",
    };
    let header = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(header.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_alphanumeric_and_fresh() {
        let first = generate_token();
        let second = generate_token();
        assert_eq!(first.len(), 20);
        assert!(first.chars().all(|ch| ch.is_ascii_alphanumeric()));
        assert_ne!(first, second);
    }

    #[test]
    fn qr_matrix_has_modules_and_finder_pattern() {
        let matrix = qr_matrix("http://192.168.1.20:3939/?t=abcdef").unwrap();
        assert!(matrix.len() >= 21);
        assert_eq!(matrix.len(), matrix[0].len());
        // Top-left finder pattern: 7x7 dark border with a light ring.
        assert!(matrix[0][0]);
        assert!(matrix[0][6]);
        assert!(!matrix[1][1]);
        assert!(matrix[3][3]);
    }

    #[test]
    fn query_params_are_parsed() {
        assert_eq!(query_param("t=abc123&x=1", "t").as_deref(), Some("abc123"));
        assert_eq!(query_param("x=1", "t"), None);
    }

    #[test]
    fn remote_commands_parse_from_json() {
        let remove: RemoteCommand =
            serde_json::from_str(r#"{"cmd":"remove_path","path":"C:\\Songs\\a.mid"}"#).unwrap();
        assert_eq!(
            remove,
            RemoteCommand::RemovePath {
                path: r"C:\Songs\a.mid".to_owned()
            }
        );
        let add: RemoteCommand =
            serde_json::from_str(r#"{"cmd":"add_path","path":"C:\\Songs\\b.mid"}"#).unwrap();
        assert_eq!(
            add,
            RemoteCommand::AddPath {
                path: r"C:\Songs\b.mid".to_owned()
            }
        );
        let search: RemoteCommand =
            serde_json::from_str(r#"{"cmd":"search","query":"moon","field":"title"}"#).unwrap();
        assert_eq!(
            search,
            RemoteCommand::Search {
                query: "moon".to_owned(),
                field: "title".to_owned()
            }
        );
        let note: RemoteCommand =
            serde_json::from_str(r#"{"cmd":"note_on","channel":2,"key":60,"velocity":100}"#)
                .unwrap();
        assert_eq!(
            note,
            RemoteCommand::NoteOn {
                channel: 2,
                key: 60,
                velocity: 100
            }
        );
        let mixer: RemoteCommand =
            serde_json::from_str(r#"{"cmd":"mixer_volume","strip":5,"volume":125.5}"#).unwrap();
        assert_eq!(
            mixer,
            RemoteCommand::MixerVolume {
                strip: 5,
                volume: 125.5
            }
        );
        let message: RemoteCommand =
            serde_json::from_str(r#"{"cmd":"send_message","text":"hello"}"#).unwrap();
        assert_eq!(
            message,
            RemoteCommand::SendMessage {
                text: "hello".to_owned()
            }
        );
        let preset: RemoteCommand =
            serde_json::from_str(r#"{"cmd":"set_multi_soundfont_preset","preset":"lam_sing"}"#)
                .unwrap();
        assert_eq!(
            preset,
            RemoteCommand::SetMultiSoundfontPreset {
                preset: "lam_sing".to_owned()
            }
        );
        let solo: RemoteCommand =
            serde_json::from_str(r#"{"cmd":"controller_solo","channel":8}"#).unwrap();
        assert_eq!(solo, RemoteCommand::ControllerSolo { channel: 8 });
        let stop: RemoteCommand = serde_json::from_str(r#"{"cmd":"stop_notes"}"#).unwrap();
        assert_eq!(stop, RemoteCommand::StopNotes);
        let bus: RemoteCommand =
            serde_json::from_str(r#"{"cmd":"mixer_bus_volume","bus":3,"volume":80.0}"#).unwrap();
        assert_eq!(
            bus,
            RemoteCommand::MixerBusVolume {
                bus: 3,
                volume: 80.0
            }
        );
        let send: RemoteCommand =
            serde_json::from_str(r#"{"cmd":"mixer_send_solo","send":2}"#).unwrap();
        assert_eq!(send, RemoteCommand::MixerSendSolo { send: 2 });
        let sfx: RemoteCommand =
            serde_json::from_str(r#"{"cmd":"play_sound_effect","slot":3}"#).unwrap();
        assert_eq!(sfx, RemoteCommand::PlaySoundEffect { slot: 3 });
        let stop_sfx: RemoteCommand =
            serde_json::from_str(r#"{"cmd":"stop_sound_effect"}"#).unwrap();
        assert_eq!(stop_sfx, RemoteCommand::StopSoundEffect);
    }

    #[test]
    fn server_serves_state_and_queues_commands() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let addr = listener.local_addr().unwrap();
        listener.set_nonblocking(true).unwrap();
        let shared = Arc::new(Mutex::new(RemoteShared {
            running: true,
            token: "tok123".to_owned(),
            ..RemoteShared::default()
        }));
        shared.lock().unwrap().state.lang = "th".to_owned();
        let stop = Arc::new(AtomicBool::new(false));
        let thread_shared = Arc::clone(&shared);
        let thread_stop = Arc::clone(&stop);
        let handle = std::thread::spawn(move || serve(listener, thread_shared, thread_stop));

        let request = |raw: &str| {
            let mut stream = TcpStream::connect(addr).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            stream.write_all(raw.as_bytes()).unwrap();
            let mut response = String::new();
            let _ = stream.read_to_string(&mut response);
            response
        };

        let page = request("GET /?t=tok123 HTTP/1.1\r\nHost: x\r\n\r\n");
        assert!(page.starts_with("HTTP/1.1 200"), "{page}");
        assert!(page.contains("<!doctype html>"), "{page}");
        assert!(page.contains("sfxButtons"), "{page}");
        assert!(page.contains("play_sound_effect"), "{page}");
        let state = request("GET /api/state?t=tok123 HTTP/1.1\r\nHost: x\r\n\r\n");
        assert!(state.starts_with("HTTP/1.1 200"), "{state}");
        assert!(state.contains("\"lang\":\"th\""), "{state}");
        assert!(state.contains("\"clients\":1"), "{state}");

        let denied = request("GET /api/state?t=wrong HTTP/1.1\r\nHost: x\r\n\r\n");
        assert!(denied.starts_with("HTTP/1.1 403"), "{denied}");

        let body = r#"{"cmd":"seek","position_ms":1500}"#;
        let command = request(&format!(
            "POST /api/command?t=tok123 HTTP/1.1\r\nHost: x\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        ));
        assert!(command.starts_with("HTTP/1.1 200"), "{command}");
        assert_eq!(
            shared.lock().unwrap().commands.pop_front(),
            Some(RemoteCommand::Seek { position_ms: 1500 })
        );

        stop.store(true, Ordering::Relaxed);
        let _ = handle.join();
    }

    #[test]
    fn pin_validation_and_hashing() {
        assert!(valid_pin("123456"));
        assert!(valid_pin("000000"));
        assert!(!valid_pin("12345"));
        assert!(!valid_pin("1234567"));
        assert!(!valid_pin("12345a"));
        assert!(!valid_pin(""));
        let salt = generate_pin_salt();
        assert_eq!(salt.len(), 20);
        let hash = pin_hash(&salt, "123456");
        assert_eq!(hash.len(), 64);
        assert!(hash.chars().all(|ch| ch.is_ascii_hexdigit()));
        assert_eq!(hash, pin_hash(&salt, "123456"));
        assert_ne!(hash, pin_hash(&salt, "654321"));
        assert_ne!(hash, pin_hash("othersalt", "123456"));
        assert!(constant_time_eq(hash.as_bytes(), hash.as_bytes()));
        assert!(!constant_time_eq(hash.as_bytes(), b"short"));
    }

    #[test]
    fn controller_command_allowlist() {
        let public = [
            RemoteCommand::PlayPause,
            RemoteCommand::Stop,
            RemoteCommand::Next,
            RemoteCommand::Prev,
            RemoteCommand::Seek { position_ms: 0 },
            RemoteCommand::Volume { percent: 50.0 },
            RemoteCommand::Transpose { delta: 1 },
            RemoteCommand::TransposeReset,
            RemoteCommand::Bpm { delta: 1 },
            RemoteCommand::BpmReset,
            RemoteCommand::ToggleMelody,
            RemoteCommand::ToggleRepeat,
            RemoteCommand::PlayPath {
                path: "a.mid".to_owned(),
            },
            RemoteCommand::AddPath {
                path: "a.mid".to_owned(),
            },
            RemoteCommand::RemovePath {
                path: "a.mid".to_owned(),
            },
            RemoteCommand::Search {
                query: "x".to_owned(),
                field: "title".to_owned(),
            },
        ];
        for command in public {
            assert!(!command.requires_controller(), "{command:?}");
        }
        let restricted = [
            RemoteCommand::ControllerChannel { channel: 0 },
            RemoteCommand::NoteOn {
                channel: 0,
                key: 60,
                velocity: 100,
            },
            RemoteCommand::NoteOff {
                channel: 0,
                key: 60,
            },
            RemoteCommand::StopNotes,
            RemoteCommand::ControllerMute { channel: 0 },
            RemoteCommand::ControllerSolo { channel: 0 },
            RemoteCommand::ControllerTranspose {
                channel: 0,
                semitones: 1,
            },
            RemoteCommand::ControllerProgram {
                channel: 0,
                program: 1,
            },
            RemoteCommand::ControllerBank {
                channel: 0,
                bank: 1,
            },
            RemoteCommand::ControllerLock {
                channel: 0,
                locked: true,
            },
            RemoteCommand::ControllerVolume {
                channel: 0,
                value: 100,
            },
            RemoteCommand::ControllerPan {
                channel: 0,
                value: 64,
            },
            RemoteCommand::ControllerReverb {
                channel: 0,
                value: 64,
            },
            RemoteCommand::ControllerChorus {
                channel: 0,
                value: 64,
            },
            RemoteCommand::ToggleMetronome,
            RemoteCommand::SendMessage {
                text: "hi".to_owned(),
            },
            RemoteCommand::StopMessage,
            RemoteCommand::SetMultiSoundfontPreset {
                preset: "lam_sing".to_owned(),
            },
            RemoteCommand::MixerVolume {
                strip: 0,
                volume: 50.0,
            },
            RemoteCommand::MixerMute { strip: 0 },
            RemoteCommand::MixerSolo { strip: 0 },
            RemoteCommand::MixerBusVolume {
                bus: 0,
                volume: 50.0,
            },
            RemoteCommand::MixerBusMute { bus: 0 },
            RemoteCommand::MixerBusSolo { bus: 0 },
            RemoteCommand::MixerSendVolume {
                send: 0,
                volume: 50.0,
            },
            RemoteCommand::MixerSendMute { send: 0 },
            RemoteCommand::MixerSendSolo { send: 0 },
            RemoteCommand::PlaySoundEffect { slot: 1 },
            RemoteCommand::StopSoundEffect,
        ];
        for command in restricted {
            assert!(command.requires_controller(), "{command:?}");
        }
    }

    #[test]
    fn server_requires_controller_login_for_restricted_commands() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let addr = listener.local_addr().unwrap();
        listener.set_nonblocking(true).unwrap();
        let salt = generate_pin_salt();
        let hash = pin_hash(&salt, "246810");
        let shared = Arc::new(Mutex::new(RemoteShared {
            running: true,
            token: "tok123".to_owned(),
            controller_pin_salt: salt,
            controller_pin_hash: hash,
            ..RemoteShared::default()
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let thread_shared = Arc::clone(&shared);
        let thread_stop = Arc::clone(&stop);
        let handle = std::thread::spawn(move || serve(listener, thread_shared, thread_stop));

        let request = |method: &str, path: &str, body: &str| {
            let mut stream = TcpStream::connect(addr).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let raw = format!(
                "{method} {path} HTTP/1.1\r\nHost: x\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(raw.as_bytes()).unwrap();
            let mut response = String::new();
            let _ = stream.read_to_string(&mut response);
            response
        };
        let json_body = |response: &str| -> serde_json::Value {
            let body = response.split("\r\n\r\n").nth(1).unwrap_or("{}");
            serde_json::from_str(body).unwrap_or(serde_json::Value::Null)
        };

        let state = request("GET", "/api/state?t=tok123", "");
        assert!(state.starts_with("HTTP/1.1 200"), "{state}");
        let state_json = json_body(&state);
        assert_eq!(state_json["controller"], false);
        assert_eq!(state_json["controller_pin_set"], true);

        let public = r#"{"cmd":"seek","position_ms":10}"#;
        let response = request("POST", "/api/command?t=tok123", public);
        assert!(response.starts_with("HTTP/1.1 200"), "{response}");

        let restricted = r#"{"cmd":"controller_mute","channel":3}"#;
        let response = request("POST", "/api/command?t=tok123", restricted);
        assert!(response.starts_with("HTTP/1.1 403"), "{response}");
        assert_eq!(json_body(&response)["error"], "controller_required");
        assert_eq!(shared.lock().unwrap().commands.len(), 1);

        let wrong = request("POST", "/api/login?t=tok123", r#"{"pin":"111111"}"#);
        assert!(wrong.starts_with("HTTP/1.1 403"), "{wrong}");
        assert_eq!(json_body(&wrong)["error"], "invalid_pin");

        let login = request(
            "POST",
            "/api/login?t=tok123",
            r#"{"pin":"246810","device":"Test iPad"}"#,
        );
        assert!(login.starts_with("HTTP/1.1 200"), "{login}");
        let session = json_body(&login)["session"]
            .as_str()
            .expect("session token")
            .to_owned();
        let sessions = shared.lock().unwrap().sessions.len();
        assert_eq!(sessions, 1);

        let authed_state = request("GET", &format!("/api/state?t=tok123&s={session}"), "");
        assert_eq!(json_body(&authed_state)["controller"], true);

        let allowed = request(
            "POST",
            &format!("/api/command?t=tok123&s={session}"),
            restricted,
        );
        assert!(allowed.starts_with("HTTP/1.1 200"), "{allowed}");
        assert_eq!(
            shared.lock().unwrap().commands.pop_back(),
            Some(RemoteCommand::ControllerMute { channel: 3 })
        );

        let logout = request(
            "POST",
            &format!("/api/logout?t=tok123&s={session}"),
            &format!(r#"{{"session":"{session}"}}"#),
        );
        assert!(logout.starts_with("HTTP/1.1 200"), "{logout}");
        let denied = request(
            "POST",
            &format!("/api/command?t=tok123&s={session}"),
            restricted,
        );
        assert!(denied.starts_with("HTTP/1.1 403"), "{denied}");

        // Five bad attempts lock the IP out for the rate-limit window.
        for _ in 0..LOGIN_MAX_FAILURES {
            let bad = request("POST", "/api/login?t=tok123", r#"{"pin":"000000"}"#);
            assert!(bad.starts_with("HTTP/1.1 403"), "{bad}");
        }
        let blocked = request("POST", "/api/login?t=tok123", r#"{"pin":"246810"}"#);
        assert!(blocked.starts_with("HTTP/1.1 429"), "{blocked}");
        assert_eq!(json_body(&blocked)["error"], "too_many_attempts");

        stop.store(true, Ordering::Relaxed);
        let _ = handle.join();
    }
}
