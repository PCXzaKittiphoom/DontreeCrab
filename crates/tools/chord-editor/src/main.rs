//! Standalone MIDI chord editor.
//!
//! Reads the chord timeline from `Text` / `Marker` meta events, shows one bar
//! per row with one cell per beat, and writes the edited timeline back into the
//! MIDI file. Audio playback uses the same SoundFont engine as the player.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

use eframe::egui;
use egui::{Align, Align2, Color32, FontFamily, FontId, Layout, Pos2, Rect, RichText, Stroke};
use karaoke_player::audio::{self, AudioHandle, Command, MidiOptions, Player};
use karaoke_player::chord_detect::{self, DetectWindow};
use karaoke_player::chord_write::{self, ChordEventKind, ChordToWrite};
use karaoke_player::chords::{canonical_chord, is_chord_symbol, transpose_symbol};
use karaoke_player::i18n;
use karaoke_player::meter::MeterMap;
use karaoke_player::model::Song;
use karaoke_player::native_dialog::dialog_on_top;
use karaoke_player::settings::Settings;
use karaoke_player::soundfont;
use karaoke_player::text::EncodingChoice;
use karaoke_player::{kar, midi};
use rustysynth::SoundFont;
use serde::{Deserialize, Serialize};

mod theme;

const PLAY_ICON: &str = "\u{e13c}";
const PAUSE_ICON: &str = "\u{e12e}";
const STOP_ICON: &str = "\u{e167}";
const FILE_ICON: &str = "\u{e0cc}";
const CLOUD_ICON: &str = "\u{e088}";
const GEAR_ICON: &str = "\u{e154}";

#[derive(Debug, Clone)]
struct BarInfo {
    number: u32,
    start: u64,
    beats: u32,
    beat_ticks: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Config {
    /// Explicit Chord Editor SoundFont override (used when
    /// `follow_player_soundfont` is off).
    soundfont: Option<PathBuf>,
    /// Follow the karaoke player's selected/bundled SoundFont.
    #[serde(default = "default_true")]
    follow_player_soundfont: bool,
    /// MKG/GTMID playback: Live (Ogg audio replaces mapped channels) or
    /// MIDI (all channels from the SoundFont).
    #[serde(default = "default_true")]
    live_mode: bool,
    metronome: bool,
    event_kind: ChordEventKind,
    window: DetectWindow,
    channels: Vec<bool>,
    #[serde(default = "default_true")]
    sevenths: bool,
    /// `None` follows the player's language setting.
    #[serde(default)]
    language: Option<String>,
}

fn default_true() -> bool {
    true
}

impl Default for Config {
    fn default() -> Self {
        let mut channels = vec![true; 16];
        channels[9] = false;
        Self {
            soundfont: None,
            follow_player_soundfont: true,
            live_mode: true,
            metronome: false,
            event_kind: ChordEventKind::Text,
            window: DetectWindow::Bar,
            channels,
            sevenths: true,
            language: None,
        }
    }
}

impl Config {
    fn path() -> Option<PathBuf> {
        directories::ProjectDirs::from("", "", "DontreeCrab")
            .map(|dirs| dirs.config_dir().join("chord-editor.json"))
    }

    fn load() -> Self {
        let Some(path) = Self::path() else {
            return Self::default();
        };
        let Ok(text) = std::fs::read_to_string(path) else {
            return Self::default();
        };
        let mut config: Self = serde_json::from_str(&text).unwrap_or_default();
        // Analysis channels are per-song. Always start from every channel
        // enabled except channel 10 (drums), even if an older config saved a
        // different selection.
        config.channels = vec![true; 16];
        config.channels[9] = false;
        config
    }

    fn save(&self) {
        let Some(path) = Self::path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(text) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(path, text);
        }
    }

    fn language_code(&self) -> String {
        self.language
            .clone()
            .unwrap_or_else(|| Settings::load().language)
    }

    fn channels(&self) -> [bool; 16] {
        let mut channels = [true; 16];
        for (index, enabled) in self.channels.iter().take(16).enumerate() {
            channels[index] = *enabled;
        }
        channels[9] = false;
        channels
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MenuKind {
    File,
    Analysis,
    Settings,
}

/// Separate OS window for the whole-song transpose dialog.
fn transpose_viewport() -> egui::ViewportId {
    egui::ViewportId::from_hash_of("chord_editor_transpose_window")
}

/// What should happen after the user resolves unsaved chord edits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum UnsavedAction {
    #[default]
    Open,
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum UnsavedChoice {
    Save,
    Discard,
    Cancel,
}

struct EditState {
    bar: u32,
    beat: u32,
    text: String,
    original: Option<String>,
    replace_on_type: bool,
}

struct Playback {
    _handle: AudioHandle,
    commands: Sender<Command>,
    position: Arc<AtomicU64>,
}

/// Container audio attached to MKG/GTMID playback from the Chord Editor.
enum EditorAudio {
    Mkg { bytes: Arc<Vec<u8>>, replaced: u16 },
    Gtmid { tracks: Arc<[Option<Vec<u8>>; 3]> },
}

#[derive(Default)]
struct PopupState {
    save_open: bool,
    save_target: Option<PathBuf>,
    save_choice: Option<bool>,
    save_focus: bool,
    clear_open: bool,
    clear_kind: ChordEventKind,
    clear_choice: Option<bool>,
    clear_focus: bool,
    channels_open: bool,
    channels: [bool; 16],
    channels_choice: Option<bool>,
    channels_focus: bool,
    analyze_open: bool,
    analyze_choice: Option<bool>,
    analyze_focus: bool,
    unsaved_open: bool,
    unsaved_action: UnsavedAction,
    unsaved_choice: Option<UnsavedChoice>,
    unsaved_focus: bool,
}

impl PopupState {
    fn new() -> Self {
        let mut channels = [true; 16];
        channels[9] = false;
        Self {
            clear_kind: ChordEventKind::Text,
            channels,
            ..Default::default()
        }
    }
}

/// One undo step: the chord grid plus how far the MIDI notes have been
/// transposed since the file on disk was the source.
#[derive(Clone)]
struct EditorSnapshot {
    grid: Vec<Vec<Option<String>>>,
    note_transposes: Vec<(u64, u64, i32)>,
}

pub struct ChordEditor {
    path: Option<PathBuf>,
    song: Option<Song>,
    meter: MeterMap,
    bars: Vec<BarInfo>,
    grid: Vec<Vec<Option<String>>>,
    /// Note shifts still to apply when saving, as `(start_tick, end_tick,
    /// semitones)`. The grid already holds the transposed symbols; the list is
    /// reset after every save.
    note_transposes: Vec<(u64, u64, i32)>,
    /// Transpose dialog.
    transpose_open: bool,
    transpose_value: i32,
    /// The separate transpose viewport is currently shown.
    transpose_shown: bool,
    /// The dialog only moves the selected range instead of the whole song.
    transpose_selection: bool,
    /// Anchor of a shift-click range (`selected` is the other end).
    range_anchor: Option<(u32, u32)>,
    /// Copied chord block, one row per bar and one entry per beat.
    clipboard: Vec<Vec<Option<String>>>,
    /// Fill-selection dialog.
    fill_open: bool,
    fill_text: String,
    page_start: u32,
    selected: (u32, u32),
    edit: Option<EditState>,
    undo: Vec<EditorSnapshot>,
    redo: Vec<EditorSnapshot>,
    dirty: bool,
    playback: Option<Playback>,
    paused: bool,
    sound_font: Option<Arc<SoundFont>>,
    /// File currently loaded as the playback SoundFont (for the menu label).
    soundfont_path: Option<PathBuf>,
    config: Config,
    status: Option<(String, bool)>,
    menu: Option<MenuKind>,
    menu_anchor: Pos2,
    menu_rect: Rect,
    popups: Arc<Mutex<PopupState>>,
    /// Set after the user confirms closing, so the close request is not caught
    /// by the unsaved-changes guard again.
    allow_close: bool,
}

impl Default for ChordEditor {
    fn default() -> Self {
        let config = Config::load();
        i18n::init();
        i18n::set_language(&config.language_code());
        let mut editor = Self {
            path: None,
            song: None,
            meter: MeterMap::new(96, Vec::new()),
            bars: Vec::new(),
            grid: Vec::new(),
            note_transposes: Vec::new(),
            transpose_open: false,
            transpose_value: 0,
            transpose_shown: false,
            transpose_selection: false,
            range_anchor: None,
            clipboard: Vec::new(),
            fill_open: false,
            fill_text: String::new(),
            page_start: 1,
            selected: (1, 0),
            edit: None,
            undo: Vec::new(),
            redo: Vec::new(),
            dirty: false,
            playback: None,
            paused: true,
            sound_font: None,
            soundfont_path: None,
            config,
            status: None,
            menu: None,
            menu_anchor: Pos2::ZERO,
            menu_rect: Rect::NOTHING,
            popups: Arc::new(Mutex::new(PopupState::new())),
            allow_close: false,
        };
        editor.load_default_soundfont();
        editor
    }
}

struct OpenedSong {
    song: Song,
    meter: MeterMap,
    bars: Vec<BarInfo>,
    grid: Vec<Vec<Option<String>>>,
}

/// Parse a MIDI/KAR file or the embedded MIDI of an MKC/CBK/MKG/GTMID
/// package into the editor's song, meter, bars and chord grid.
fn read_opened_song(path: &std::path::Path) -> Result<OpenedSong, String> {
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .map(|value| value.to_ascii_lowercase())
        .unwrap_or_default();
    let song = if matches!(extension.as_str(), "mkg" | "gtmid") {
        // Use the full loader for MKG/GTMID so the song carries the real
        // container format and the probed Ogg duration as its transport end.
        karaoke_player::load(path, &karaoke_player::LoadOptions::default())
            .map_err(|error| format!("{error:#}"))?
    } else {
        let bytes = chord_write::read_midi_bytes(path).map_err(|error| format!("{error:#}"))?;
        let bytes = midi::repair_altered_header(&bytes).unwrap_or(bytes);
        let doc =
            midi::parse(&bytes, EncodingChoice::Auto).map_err(|error| format!("{error:#}"))?;
        kar::from_doc(doc, EncodingChoice::Auto)
    };
    let meter = MeterMap::new(song.ticks_per_quarter, song.time_signatures.clone());
    let bars = bars_for(&song, &meter);
    let chords = chord_write::read_chords(path).unwrap_or_default();
    let grid = build_grid(&meter, &bars, &chords);
    Ok(OpenedSong {
        song,
        meter,
        bars,
        grid,
    })
}

/// Load the Live-mode Ogg audio of an MKG or GTMID source, if any.
fn read_editor_audio(path: &std::path::Path) -> Result<Option<EditorAudio>, String> {
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .map(|value| value.to_ascii_lowercase())
        .unwrap_or_default();
    match extension.as_str() {
        "mkg" => {
            let package =
                karaoke_player::mkg::read_package(path).map_err(|error| format!("{error:#}"))?;
            let manifest = package.manifest().map_err(|error| format!("{error:#}"))?;
            let bytes = package
                .audio()
                .map_err(|error| format!("{error:#}"))?
                .to_vec();
            Ok(Some(EditorAudio::Mkg {
                bytes: Arc::new(bytes),
                replaced: manifest.replaced_mask(),
            }))
        }
        "gtmid" => {
            let package =
                karaoke_player::gtmid::read_package(path).map_err(|error| format!("{error:#}"))?;
            let slots = package
                .audio_slots()
                .map_err(|error| format!("{error:#}"))?;
            let mut tracks: [Option<Vec<u8>>; 3] = Default::default();
            for (slot, bytes) in slots {
                let index = slot
                    .channel_index()
                    .or_else(|| tracks.iter().position(Option::is_none));
                if let Some(index) = index {
                    tracks[index] = Some(bytes.to_vec());
                }
            }
            Ok(Some(EditorAudio::Gtmid {
                tracks: Arc::new(tracks),
            }))
        }
        _ => Ok(None),
    }
}

/// Choose the SoundFont path: following the player uses the player's selected
/// SoundFont (or the bundled one) and ignores any old Chord Editor override.
fn resolve_soundfont_path(
    follow_player: bool,
    override_path: Option<&std::path::Path>,
    player_soundfont: Option<PathBuf>,
) -> Option<PathBuf> {
    if follow_player {
        player_soundfont
            .filter(|path| path.is_file())
            .or_else(|| soundfont::resolve(None).ok())
    } else {
        override_path
            .map(PathBuf::from)
            .filter(|path| path.is_file())
            .or_else(|| soundfont::resolve(None).ok())
    }
}

impl ChordEditor {
    fn load_default_soundfont(&mut self) {
        let candidate = resolve_soundfont_path(
            self.config.follow_player_soundfont,
            self.config.soundfont.as_deref(),
            Settings::load().soundfont,
        );
        let Some(path) = candidate else {
            self.sound_font = None;
            self.soundfont_path = None;
            self.status = Some((
                i18n::tr("No SoundFont found; choose one in Settings"),
                false,
            ));
            return;
        };
        if self.sound_font.is_some() && self.soundfont_path.as_deref() == Some(path.as_path()) {
            return;
        }
        match soundfont::load(&path) {
            Ok(font) => {
                self.sound_font = Some(font);
                self.soundfont_path = Some(path.clone());
                if !self.config.follow_player_soundfont {
                    self.config.soundfont = Some(path);
                    self.config.save();
                }
            }
            Err(error) => {
                self.sound_font = None;
                self.soundfont_path = None;
                self.status = Some((format!("{error:#}"), true));
            }
        }
    }

    fn choose_soundfont(&mut self) {
        let Some(path) = dialog_on_top(|| {
            rfd::FileDialog::new()
                .add_filter("SoundFont", &["sf2", "sf3"])
                .pick_file()
        }) else {
            return;
        };
        match soundfont::load(&path) {
            Ok(font) => {
                self.sound_font = Some(font);
                self.soundfont_path = Some(path.clone());
                self.config.soundfont = Some(path);
                self.config.follow_player_soundfont = false;
                self.config.save();
                self.status = Some((i18n::tr("SoundFont loaded"), false));
                self.restart_playback();
            }
            Err(error) => self.status = Some((format!("{error:#}"), true)),
        }
    }

    fn open_dialog(&mut self) {
        if self.dirty {
            self.ask_unsaved(UnsavedAction::Open);
            return;
        }
        self.open_dialog_now();
    }

    /// The file picker itself, without the unsaved-changes guard.
    fn open_dialog_now(&mut self) {
        let Some(path) = dialog_on_top(|| {
            rfd::FileDialog::new()
                .add_filter(
                    "MIDI / Karaoke",
                    &["mid", "midi", "kar", "mkc", "cbk", "mkg", "gtmid"],
                )
                .pick_file()
        }) else {
            return;
        };
        self.open_path(path);
    }

    fn ask_unsaved(&mut self, action: UnsavedAction) {
        let mut popups = self.popups.lock().unwrap();
        popups.unsaved_open = true;
        popups.unsaved_action = action;
        popups.unsaved_choice = None;
        popups.unsaved_focus = true;
    }

    fn open_path(&mut self, path: PathBuf) {
        let opened = match read_opened_song(&path) {
            Ok(opened) => opened,
            Err(error) => {
                self.status = Some((error, true));
                return;
            }
        };
        self.stop_playback();
        self.path = Some(path);
        self.song = Some(opened.song);
        self.meter = opened.meter;
        self.bars = opened.bars;
        self.grid = opened.grid;
        self.page_start = 1;
        self.selected = (1, 0);
        self.edit = None;
        self.note_transposes.clear();
        self.transpose_open = false;
        self.range_anchor = None;
        self.clipboard.clear();
        self.fill_open = false;
        self.undo.clear();
        self.redo.clear();
        self.dirty = false;
        // Every newly opened song starts from the same analysis defaults:
        // every channel enabled except channel 10 (drums).
        self.config.channels = vec![true; 16];
        self.config.channels[9] = false;
        self.config.save();
        if let Ok(mut popups) = self.popups.lock() {
            popups.channels = [true; 16];
            popups.channels[9] = false;
        }
        self.status = Some((i18n::tr("File opened"), false));
        if self.config.follow_player_soundfont {
            self.load_default_soundfont();
        }
        self.start_playback(false);
    }

    fn stop_playback(&mut self) {
        if let Some(playback) = &self.playback {
            let _ = playback.commands.send(Command::Stop);
        }
        self.playback = None;
        self.paused = true;
    }

    fn start_playback(&mut self, play: bool) {
        self.stop_playback();
        let (Some(song), Some(font)) = (self.song.clone(), self.sound_font.clone()) else {
            if self.song.is_some() {
                self.status = Some((i18n::tr("No SoundFont loaded"), true));
            }
            return;
        };
        let position = Arc::new(AtomicU64::new(0));
        let options = MidiOptions {
            metronome: self.config.metronome,
            ..Default::default()
        };
        let container_audio = match self.path.as_deref() {
            Some(path) => match read_editor_audio(path) {
                Ok(audio) => audio,
                Err(error) => {
                    self.status = Some((error, true));
                    return;
                }
            },
            None => None,
        };
        let live = self.config.live_mode;
        let position_for_audio = Arc::clone(&position);
        let handle = match audio::start(
            move |rate, _channels| {
                let mut player = Player::new(&song, font.clone(), rate, 0)?;
                player.set_midi_options(options);
                if let Some(audio) = &container_audio {
                    match audio {
                        EditorAudio::Mkg { bytes, replaced } => {
                            player.open_mkg(bytes.as_ref().clone(), *replaced, live)?;
                        }
                        EditorAudio::Gtmid { tracks } => {
                            player.open_gtmid(tracks.as_ref().clone(), live)?;
                        }
                    }
                }
                Ok(player)
            },
            position_for_audio,
            &karaoke_player::audio::OutputOptions::default(),
        ) {
            Ok(handle) => handle,
            Err(error) => {
                self.status = Some((i18n::tr_args("audio: {}", &[&format!("{error:#}")]), true));
                return;
            }
        };
        let commands = handle.commands.clone();
        // The player deliberately adds a little reverb; the editor wants a dry,
        // clear sound for checking chords, so ignore effect sends entirely.
        let _ = commands.send(Command::SetEffectSends {
            midi_effects: false,
            rev_inst: 0.0,
            cho_inst: 0.0,
            rev_drum: 0.0,
            cho_drum: 0.0,
        });
        if play {
            let _ = commands.send(Command::Play);
            self.paused = false;
        } else {
            let _ = commands.send(Command::Pause);
            self.paused = true;
        }
        self.playback = Some(Playback {
            _handle: handle,
            commands,
            position,
        });
    }

    fn restart_playback(&mut self) {
        if self.song.is_none() {
            return;
        }
        let was_playing = !self.paused;
        self.start_playback(was_playing);
    }

    fn toggle_play(&mut self) {
        if self.playback.is_none() {
            self.start_playback(true);
            return;
        }
        let was_paused = self.paused;
        if let Some(playback) = &self.playback {
            let _ = playback.commands.send(if was_paused {
                Command::Play
            } else {
                Command::Pause
            });
        }
        self.paused = !was_paused;
        if self.paused {
            // Keep a just-typed chord before moving the cursor to the paused
            // position, then continue from the paused bar with the arrow keys.
            let _ = self.commit_edit();
            self.sync_selection_to_transport();
        }
    }

    fn sync_selection_to_transport(&mut self) {
        let (bar, beat) = self.current_position();
        if bar == 0 || self.bars.is_empty() {
            return;
        }
        let bar = bar.clamp(1, self.bars.len() as u32);
        let beats = self.bars[(bar - 1) as usize].beats;
        self.selected = (bar, beat.min(beats.saturating_sub(1)));
        self.ensure_page();
        self.begin_edit();
    }

    fn stop_transport(&mut self) {
        // `Command::Stop` rewinds on its own. Sending `Seek` afterwards would
        // set the engine back to playing, so only stop is sent.
        if let Some(playback) = &self.playback {
            let _ = playback.commands.send(Command::Stop);
        }
        self.paused = true;
        self.page_start = 1;
        self.selected = (1, 0);
        self.edit = None;
        self.status = None;
    }

    fn seek_us(&mut self, us: u64) {
        if let Some(playback) = &self.playback {
            let paused = self.paused;
            let _ = playback.commands.send(Command::Seek(us));
            // `Seek` resumes the engine; keep the transport state the user had.
            if paused {
                let _ = playback.commands.send(Command::Pause);
            }
        }
        if let Some(song) = &self.song {
            let bar = self
                .meter
                .position_at_tick(song.tempo_map.us_to_tick(us))
                .bar
                .max(1);
            self.page_start = ((bar - 1) / 16) * 16 + 1;
        }
    }

    /// Absolute tick of one grid cell.
    fn tick_at(&self, bar: u32, beat: u32) -> Option<u64> {
        let info = self.bars.iter().find(|info| info.number == bar)?;
        Some(info.start + u64::from(beat) * info.beat_ticks)
    }

    /// Move the transport to the selected cell so the audio follows the cursor.
    fn seek_to_selection(&mut self) {
        let Some(tick) = self.tick_at(self.selected.0, self.selected.1) else {
            return;
        };
        let Some(song) = &self.song else {
            return;
        };
        let us = song.tempo_map.tick_to_us(tick);
        self.seek_us(us);
    }

    fn seek_bar(&mut self, forward: bool) {
        if self.bars.is_empty() || !self.commit_edit() {
            return;
        }
        let delta = if forward { 1 } else { -1 };
        let bar = (self.selected.0 as i32 + delta).clamp(1, self.bars.len() as i32) as u32;
        self.selected.0 = bar;
        let beats = self.bars[(bar - 1) as usize].beats;
        self.selected.1 = self.selected.1.min(beats.saturating_sub(1));
        self.ensure_page();
        self.begin_edit();
        self.seek_to_selection();
    }

    fn position_us(&self) -> u64 {
        self.playback
            .as_ref()
            .map(|playback| playback.position.load(Ordering::Relaxed))
            .unwrap_or(0)
    }

    fn current_position(&self) -> (u32, u32) {
        let Some(song) = &self.song else {
            return (0, 0);
        };
        let tick = song.tempo_map.us_to_tick(self.position_us());
        let position = self.meter.position_at_tick(tick);
        (position.bar, position.beat.saturating_sub(1))
    }

    fn duration_us(&self) -> u64 {
        self.song.as_ref().map(|song| song.duration_us).unwrap_or(0)
    }

    fn select(&mut self, bar: u32, beat: u32) {
        if self.bars.is_empty() {
            return;
        }
        let bar = bar.clamp(1, self.bars.len() as u32);
        let beats = self.bars[(bar - 1) as usize].beats;
        let beat = beat.min(beats.saturating_sub(1));
        self.selected = (bar, beat);
        self.ensure_page();
        self.begin_edit();
    }

    fn ensure_page(&mut self) {
        let bar = self.selected.0;
        if bar == 0 {
            return;
        }
        if bar < self.page_start {
            self.page_start = ((bar - 1) / 16) * 16 + 1;
        } else if bar >= self.page_start + 16 {
            self.page_start = ((bar - 1) / 16) * 16 + 1;
        }
    }

    fn begin_edit(&mut self) {
        if self.bars.is_empty() {
            return;
        }
        let (bar, beat) = self.selected;
        let original = self
            .grid
            .get((bar - 1) as usize)
            .and_then(|row| row.get(beat as usize))
            .cloned()
            .flatten();
        self.edit = Some(EditState {
            bar,
            beat,
            text: original.clone().unwrap_or_default(),
            original,
            replace_on_type: true,
        });
    }

    fn commit_edit(&mut self) -> bool {
        let Some(edit) = self.edit.as_ref() else {
            return true;
        };
        let bar = edit.bar;
        let beat = edit.beat;
        let text = edit.text.trim().to_owned();
        let value = if text.is_empty() {
            None
        } else if is_chord_symbol(&text) {
            canonical_chord(&text)
        } else {
            self.status = Some((i18n::tr_args("\"{}\" is not a chord", &[&text]), true));
            return false;
        };
        let original = edit.original.clone();
        if value != original {
            self.push_undo();
            if let Some(row) = self.grid.get_mut((bar - 1) as usize)
                && let Some(cell) = row.get_mut(beat as usize)
            {
                *cell = value;
            }
            self.dirty = true;
        }
        self.edit = None;
        true
    }

    fn move_selection(&mut self, delta_bar: i32, delta_beat: i32) {
        if self.bars.is_empty() {
            return;
        }
        let mut bar = self.selected.0 as i32 + delta_bar;
        bar = bar.clamp(1, self.bars.len() as i32);
        let beats = self.bars[(bar - 1) as usize].beats as i32;
        let mut beat = self.selected.1 as i32 + delta_beat;
        if beat < 0 {
            if bar > 1 {
                bar -= 1;
                beat = self.bars[(bar - 1) as usize].beats as i32 - 1;
            } else {
                beat = 0;
            }
        } else if beat >= beats {
            if (bar as usize) < self.bars.len() {
                bar += 1;
                beat = 0;
            } else {
                beat = beats - 1;
            }
        }
        self.selected = (bar as u32, beat as u32);
        self.ensure_page();
        self.begin_edit();
        self.seek_to_selection();
    }

    /// Jump one 16-bar page up or down, keeping the current beat.
    fn jump_page(&mut self, forward: bool) {
        if self.bars.is_empty() || !self.commit_edit() {
            return;
        }
        let delta = if forward { 16 } else { -16 };
        let bar = (self.selected.0 as i32 + delta).clamp(1, self.bars.len() as i32) as u32;
        self.selected.0 = bar;
        let beats = self.bars[(bar - 1) as usize].beats;
        self.selected.1 = self.selected.1.min(beats.saturating_sub(1));
        self.ensure_page();
        self.begin_edit();
        self.seek_to_selection();
    }

    fn jump_edge(&mut self, end: bool) {
        if self.bars.is_empty() || !self.commit_edit() {
            return;
        }
        let bar = if end { self.bars.len() as u32 } else { 1 };
        self.selected.0 = bar;
        let beats = self.bars[(bar - 1) as usize].beats;
        self.selected.1 = self.selected.1.min(beats.saturating_sub(1));
        self.ensure_page();
        self.begin_edit();
        self.seek_to_selection();
    }

    fn push_undo(&mut self) {
        self.undo.push(EditorSnapshot {
            grid: self.grid.clone(),
            note_transposes: self.note_transposes.clone(),
        });
        if self.undo.len() > 50 {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    fn current_snapshot(&mut self, replacement: EditorSnapshot) -> EditorSnapshot {
        EditorSnapshot {
            grid: std::mem::replace(&mut self.grid, replacement.grid),
            note_transposes: std::mem::replace(
                &mut self.note_transposes,
                replacement.note_transposes,
            ),
        }
    }

    fn undo(&mut self) {
        if let Some(previous) = self.undo.pop() {
            let current = self.current_snapshot(previous);
            self.redo.push(current);
            self.dirty = true;
            self.edit = None;
        }
    }

    fn redo(&mut self) {
        if let Some(next) = self.redo.pop() {
            let current = self.current_snapshot(next);
            self.undo.push(current);
            self.dirty = true;
            self.edit = None;
        }
    }

    /// Normalised range: `(first bar, first beat, last bar, last beat)`.
    /// Without a shift-click anchor this is the single selected cell.
    fn range_bounds(&self) -> (u32, u32, u32, u32) {
        let (bar, beat) = self.selected;
        match self.range_anchor {
            Some((anchor_bar, anchor_beat)) if (anchor_bar, anchor_beat) <= (bar, beat) => {
                (anchor_bar, anchor_beat, bar, beat)
            }
            Some((anchor_bar, anchor_beat)) => (bar, beat, anchor_bar, anchor_beat),
            None => (bar, beat, bar, beat),
        }
    }

    fn has_range(&self) -> bool {
        let (bar0, beat0, bar1, beat1) = self.range_bounds();
        bar0 != bar1 || beat0 != beat1
    }

    /// Ticks covered by the selected cells (the last cell's full beat).
    fn range_ticks(&self) -> Option<(u64, u64)> {
        let (bar0, beat0, bar1, beat1) = self.range_bounds();
        let start = self.tick_at(bar0, beat0)?;
        let info = self.bars.iter().find(|info| info.number == bar1)?;
        let end = self.tick_at(bar1, beat1)? + info.beat_ticks;
        Some((start, end))
    }

    /// Walks the grid cells of the current selection: `(bar, beat)` pairs.
    fn range_cells(&self) -> Vec<(u32, u32)> {
        let (bar0, beat0, bar1, beat1) = self.range_bounds();
        let mut cells = Vec::new();
        for bar in bar0..=bar1 {
            let Some(info) = self.bars.iter().find(|info| info.number == bar) else {
                continue;
            };
            let beats = info.beats.max(1);
            let first = if bar == bar0 { beat0 } else { 0 };
            let last = if bar == bar1 { beat1 } else { beats - 1 };
            for beat in first..=last.min(beats - 1) {
                cells.push((bar, beat));
            }
        }
        cells
    }

    /// Chord shown in the selected cell, for prefilling the fill dialog.
    fn selected_chord(&self) -> String {
        let (bar, beat) = self.selected;
        self.grid
            .get((bar.saturating_sub(1)) as usize)
            .and_then(|row| row.get(beat as usize))
            .cloned()
            .flatten()
            .unwrap_or_default()
    }

    /// Selects every bar so the batch actions cover the whole song.
    fn select_whole_song(&mut self) {
        let Some(last) = self.bars.last() else {
            return;
        };
        self.range_anchor = Some((1, 0));
        self.selected = (last.number, last.beats.saturating_sub(1));
        self.ensure_page();
    }

    fn copy_selection(&mut self) {
        if !self.commit_edit() {
            return;
        }
        let (bar0, beat0, bar1, beat1) = self.range_bounds();
        let mut block = Vec::new();
        for bar in bar0..=bar1 {
            let Some(info) = self.bars.iter().find(|info| info.number == bar) else {
                continue;
            };
            let beats = info.beats.max(1);
            let first = if bar == bar0 { beat0 } else { 0 };
            let last = if bar == bar1 { beat1 } else { beats - 1 };
            let mut row = Vec::new();
            for beat in first..=last.min(beats - 1) {
                row.push(
                    self.grid
                        .get((bar - 1) as usize)
                        .and_then(|row| row.get(beat as usize))
                        .cloned()
                        .flatten(),
                );
            }
            block.push(row);
        }
        let count = block
            .iter()
            .flatten()
            .filter(|chord| chord.is_some())
            .count();
        self.clipboard = block;
        self.status = Some((
            i18n::tr_args("Copied {} chord(s)", &[&count as &dyn std::fmt::Display]),
            false,
        ));
    }

    fn paste_selection(&mut self) {
        if self.clipboard.is_empty() || !self.commit_edit() {
            return;
        }
        let clipboard = std::mem::take(&mut self.clipboard);
        self.push_undo();
        let mut bar = self.selected.0;
        let mut beat = self.selected.1;
        'rows: for row in &clipboard {
            for value in row {
                loop {
                    let Some(info) = self.bars.iter().find(|info| info.number == bar) else {
                        break 'rows;
                    };
                    if beat < info.beats.max(1) {
                        break;
                    }
                    beat = 0;
                    bar += 1;
                }
                if let Some(slot) = self
                    .grid
                    .get_mut((bar - 1) as usize)
                    .and_then(|row| row.get_mut(beat as usize))
                {
                    *slot = value.clone();
                }
                beat += 1;
            }
        }
        self.clipboard = clipboard;
        self.dirty = true;
        self.status = Some((i18n::tr("Pasted chords"), false));
    }

    fn clear_selection(&mut self) {
        if !self.commit_edit() {
            return;
        }
        self.push_undo();
        let cells = self.range_cells();
        for (bar, beat) in &cells {
            if let Some(slot) = self
                .grid
                .get_mut((bar - 1) as usize)
                .and_then(|row| row.get_mut(*beat as usize))
            {
                *slot = None;
            }
        }
        self.dirty = true;
        self.status = Some((
            i18n::tr_args(
                "Cleared {} cell(s)",
                &[&cells.len() as &dyn std::fmt::Display],
            ),
            false,
        ));
    }

    /// Places the typed chord at the first cell of the selection and clears the
    /// rest, so the chord holds through the selected range.
    fn apply_fill(&mut self) {
        if !self.commit_edit() {
            return;
        }
        let text = self.fill_text.trim().to_owned();
        let value = if text.is_empty() {
            None
        } else if is_chord_symbol(&text) {
            canonical_chord(&text)
        } else {
            self.status = Some((i18n::tr_args("\"{}\" is not a chord", &[&text]), true));
            return;
        };
        self.push_undo();
        let cells = self.range_cells();
        for (index, (bar, beat)) in cells.iter().enumerate() {
            if let Some(slot) = self
                .grid
                .get_mut((bar - 1) as usize)
                .and_then(|row| row.get_mut(*beat as usize))
            {
                *slot = if index == 0 { value.clone() } else { None };
            }
        }
        self.dirty = true;
        self.status = Some((i18n::tr("Filled the selection"), false));
    }

    fn fill_window(&mut self, ctx: &egui::Context) {
        if !self.fill_open {
            return;
        }
        let p = &theme::ORANGE;
        let mut text = self.fill_text.clone();
        let mut apply = false;
        let mut close = false;
        egui::Window::new(i18n::tr("Fill selection"))
            .collapsible(false)
            .resizable(false)
            .pivot(Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .frame(
                egui::Frame::NONE
                    .fill(p.card)
                    .stroke(Stroke::new(1.0, p.border_strong))
                    .corner_radius(10.0)
                    .inner_margin(egui::Margin::symmetric(16, 12)),
            )
            .show(ctx, |ui| {
                theme::apply_theme(ui, p);
                ui.set_width(240.0);
                ui.spacing_mut().item_spacing = egui::vec2(8.0, 0.0);
                ui.label(RichText::new(i18n::tr("Chord")).size(11.5).color(p.muted));
                ui.add_space(5.0);
                ui.add(
                    egui::TextEdit::singleline(&mut text)
                        .desired_width(f32::INFINITY)
                        .font(FontId::proportional(13.0)),
                );
                ui.add_space(12.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if theme::primary_button(ui, p, &i18n::tr("Apply"), egui::vec2(84.0, 30.0))
                        .clicked()
                    {
                        apply = true;
                    }
                    if theme::dark_button(ui, p, &i18n::tr("Cancel"), egui::vec2(84.0, 30.0))
                        .clicked()
                    {
                        close = true;
                    }
                });
            });
        self.fill_text = text;
        if apply {
            self.apply_fill();
            close = true;
        }
        if close {
            self.fill_open = false;
        }
    }

    /// Shifts the selected cells' chord symbols (or the whole song) and
    /// records the same shift for the MIDI notes; one undo step.
    fn apply_transpose(&mut self, semitones: i32, only_selection: bool) {
        if semitones == 0 {
            return;
        }
        let cells = if only_selection && self.has_range() {
            self.range_cells()
        } else {
            let mut cells = Vec::new();
            for (index, row) in self.grid.iter().enumerate() {
                for beat in 0..row.len() {
                    cells.push(((index + 1) as u32, beat as u32));
                }
            }
            cells
        };
        let ticks = if only_selection && self.has_range() {
            self.range_ticks()
        } else {
            Some((0, u64::MAX))
        };
        self.push_undo();
        for (bar, beat) in cells {
            if let Some(slot) = self
                .grid
                .get_mut((bar - 1) as usize)
                .and_then(|row| row.get_mut(beat as usize))
                && let Some(chord) = slot
            {
                *chord = transpose_symbol(chord, semitones);
            }
        }
        if let Some((start, end)) = ticks {
            self.note_transposes.push((start, end, semitones));
        }
        self.dirty = true;
        self.status = Some((
            i18n::tr_args(
                "Transposed by {} semitone(s)",
                &[&semitones as &dyn std::fmt::Display],
            ),
            false,
        ));
    }

    /// Whole-song transpose dialog (chords and the MIDI notes on save).
    fn transpose_window(&mut self, ctx: &egui::Context) {
        let id = transpose_viewport();
        if !self.transpose_open {
            if self.transpose_shown {
                self.transpose_shown = false;
                ctx.send_viewport_cmd_to(id, egui::ViewportCommand::Visible(false));
                ctx.request_repaint();
            }
            return;
        }
        if !self.transpose_shown {
            self.transpose_shown = true;
            ctx.send_viewport_cmd_to(id, egui::ViewportCommand::Visible(true));
        }
        let mut value = self.transpose_value;
        let mut only_selection = self.transpose_selection;
        let mut apply = false;
        let mut close = false;
        let range = self.has_range();
        let mut builder = egui::ViewportBuilder::default()
            .with_title(i18n::tr("Transpose chords and notes"))
            .with_inner_size([320.0, 150.0])
            .with_min_inner_size([320.0, 110.0])
            .with_max_inner_size([320.0, 220.0])
            .with_resizable(false)
            .with_minimize_button(false)
            .with_maximize_button(false)
            .with_always_on_top();
        if let Some(rect) = ctx.input(|i| i.viewport().outer_rect) {
            builder = builder.with_position([rect.center().x - 160.0, rect.center().y - 75.0]);
        }
        ctx.show_viewport_immediate(id, builder, |ui, _class| {
            let p = &theme::ORANGE;
            theme::apply_theme(ui, p);
            let viewport_ctx = ui.ctx().clone();
            if viewport_ctx.input(|i| i.viewport().close_requested())
                || viewport_ctx.input(|i| i.key_pressed(egui::Key::Escape))
            {
                close = true;
            }
            let mut content_height = 0.0f32;
            egui::CentralPanel::default()
                .frame(
                    egui::Frame::NONE
                        .fill(p.bg)
                        .inner_margin(egui::Margin::symmetric(16, 14)),
                )
                .show(ui, |ui| {
                    theme::apply_theme(ui, p);
                    ui.spacing_mut().item_spacing = egui::vec2(8.0, 0.0);
                    let content = ui.scope(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(i18n::tr("Semitones"))
                                    .size(12.0)
                                    .color(p.muted),
                            );
                            ui.add_sized(
                                [84.0, 26.0],
                                egui::DragValue::new(&mut value).range(-24..=24),
                            );
                        });
                        ui.add_space(8.0);
                        if range {
                            theme::checkbox(
                                ui,
                                p,
                                &mut only_selection,
                                &i18n::tr("Selected range only"),
                            );
                            ui.add_space(8.0);
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if theme::primary_button(
                                ui,
                                p,
                                &i18n::tr("Apply"),
                                egui::vec2(84.0, 30.0),
                            )
                            .clicked()
                            {
                                apply = true;
                            }
                            if theme::dark_button(
                                ui,
                                p,
                                &i18n::tr("Cancel"),
                                egui::vec2(84.0, 30.0),
                            )
                            .clicked()
                            {
                                close = true;
                            }
                        });
                    });
                    content_height = content.response.rect.height();
                });
            // Match the window height to the controls so no empty strip is
            // left under Apply/Cancel.
            if content_height > 0.0 {
                let wanted = content_height + 28.0 + 2.0;
                if let Some(rect) = viewport_ctx.input(|i| i.viewport().inner_rect)
                    && (rect.height() - wanted).abs() > 1.0
                {
                    let size = egui::vec2(rect.width(), wanted);
                    viewport_ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
                    viewport_ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(size));
                }
            }
        });
        self.transpose_value = value;
        self.transpose_selection = only_selection && range;
        if apply {
            self.commit_edit();
            self.apply_transpose(value, self.transpose_selection);
            close = true;
        }
        if close {
            self.transpose_open = false;
            self.transpose_shown = false;
            ctx.send_viewport_cmd_to(id, egui::ViewportCommand::Visible(false));
            ctx.request_repaint();
        }
    }

    fn grid_chords(&self) -> Vec<ChordToWrite> {
        let mut chords = Vec::new();
        for (bar_index, row) in self.grid.iter().enumerate() {
            let Some(bar) = self.bars.get(bar_index) else {
                continue;
            };
            for (beat, chord) in row.iter().enumerate() {
                let Some(chord) = chord else { continue };
                let tick = bar.start + beat as u64 * bar.beat_ticks;
                chords.push(ChordToWrite {
                    tick,
                    text: chord.clone(),
                });
            }
        }
        chords.sort_by_key(|chord| chord.tick);
        chords
    }

    fn request_save(&mut self) {
        // Saving never overwrites the opened song: every save is a Save As, so
        // the original file (and the player's copy) stays intact.
        self.save_as();
    }

    fn save_as(&mut self) {
        let Some(source) = self.path.clone() else {
            return;
        };
        let stem = source
            .file_stem()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "song".to_owned());
        let extension = source
            .extension()
            .map(|ext| ext.to_string_lossy().into_owned())
            .unwrap_or_else(|| "mid".to_owned());
        let file_name = format!("{stem} - chords.{extension}");
        let mut dialog = rfd::FileDialog::new().set_file_name(file_name);
        if let Some(folder) = source.parent() {
            dialog = dialog.set_directory(folder);
        }
        let Some(mut target) = dialog_on_top(|| dialog.save_file()) else {
            return;
        };
        ensure_save_extension(&source, &mut target);
        if target.exists() && target != source {
            let mut popups = self.popups.lock().unwrap();
            popups.save_target = Some(target);
            popups.save_open = true;
            popups.save_choice = None;
            popups.save_focus = true;
        } else {
            let _ = self.perform_save(target);
        }
    }

    fn perform_save(&mut self, target: PathBuf) -> bool {
        let Some(source) = self.path.clone() else {
            return false;
        };
        let chords = self.grid_chords();
        match chord_write::write_chords_with_transposes(
            &source,
            &target,
            &chords,
            self.config.event_kind,
            true,
            &self.note_transposes,
        ) {
            Ok(()) => {
                // The saved file is now the source: future saves start from it
                // and the note shift has already been written.
                self.path = Some(target.clone());
                self.note_transposes.clear();
                self.dirty = false;
                // The saved file is the new baseline; undoing past it would
                // restore chord symbols whose notes are already transposed on
                // disk.
                self.undo.clear();
                self.redo.clear();
                // Tell a running player to reload this file immediately.
                let signal = std::env::temp_dir().join("DontreeCrab-chord-save.txt");
                let _ = std::fs::write(&signal, target.to_string_lossy().as_bytes());
                self.status = Some((
                    i18n::tr_args(
                        "Saved {} chord(s) to {}",
                        &[
                            &chords.len(),
                            &target
                                .file_name()
                                .map(|name| name.to_string_lossy().into_owned())
                                .unwrap_or_else(|| target.display().to_string()),
                        ],
                    ),
                    false,
                ));
                true
            }
            Err(error) => {
                self.status = Some((format!("{error:#}"), true));
                false
            }
        }
    }

    fn request_clear(&mut self) {
        let mut popups = self.popups.lock().unwrap();
        popups.clear_open = true;
        popups.clear_kind = self.config.event_kind;
        popups.clear_choice = None;
        popups.clear_focus = true;
    }

    fn perform_clear(&mut self, kind: ChordEventKind) {
        let Some(path) = self.path.clone() else {
            return;
        };
        match chord_write::clear_chords(&path, &path, kind, true) {
            Ok(()) => {
                if let Ok(chords) = chord_write::read_chords(&path) {
                    self.grid = build_grid(&self.meter, &self.bars, &chords);
                }
                self.dirty = false;
                self.status = Some((i18n::tr("Chords cleared"), false));
            }
            Err(error) => self.status = Some((format!("{error:#}"), true)),
        }
    }

    fn analyze(&mut self) {
        let Some(song) = &self.song else {
            return;
        };
        let channels = self.config.channels();
        let found = chord_detect::detect(song, self.config.window, &channels, self.config.sevenths);
        // Half-bar and beat analysis produce a guess for every window, but a
        // chord change only belongs at the first window that has it. Repeats
        // inside the same bar are left empty.
        let compress = matches!(
            self.config.window,
            DetectWindow::HalfBar | DetectWindow::Beat
        );
        self.push_undo();
        place_analysis(&mut self.grid, &found, compress);
        self.dirty = true;
        self.status = Some((i18n::tr("Automatic chord analysis finished"), false));
    }

    fn process_popups(&mut self, ctx: &egui::Context) {
        let mut save = None;
        let mut clear = None;
        let mut channels = None;
        let mut analyze = false;
        let mut unsaved = None;
        {
            let mut popups = self.popups.lock().unwrap();
            if let Some(choice) = popups.save_choice.take() {
                popups.save_open = false;
                if choice {
                    save = popups.save_target.clone();
                }
            }
            if let Some(choice) = popups.clear_choice.take() {
                popups.clear_open = false;
                if choice {
                    clear = Some(popups.clear_kind);
                }
            }
            if let Some(choice) = popups.channels_choice.take() {
                popups.channels_open = false;
                if choice {
                    channels = Some(popups.channels);
                }
            }
            if let Some(choice) = popups.analyze_choice.take() {
                popups.analyze_open = false;
                analyze = choice;
            }
            if let Some(choice) = popups.unsaved_choice.take() {
                popups.unsaved_open = false;
                unsaved = Some((choice, popups.unsaved_action));
            }
        }
        if let Some(target) = save {
            let _ = self.perform_save(target);
        }
        if let Some(kind) = clear {
            self.perform_clear(kind);
        }
        if let Some(channels) = channels {
            self.config.channels = channels.to_vec();
            self.config.channels[9] = false;
            self.config.save();
        }
        if analyze {
            self.analyze();
        }
        if let Some((choice, action)) = unsaved {
            match choice {
                UnsavedChoice::Cancel => {}
                UnsavedChoice::Discard => self.proceed_after_unsaved(ctx, action),
                UnsavedChoice::Save => {
                    let target = self.path.clone();
                    let saved = target.is_some_and(|target| self.perform_save(target));
                    if saved {
                        self.proceed_after_unsaved(ctx, action);
                    }
                }
            }
        }
    }

    fn proceed_after_unsaved(&mut self, ctx: &egui::Context, action: UnsavedAction) {
        match action {
            UnsavedAction::Open => self.open_dialog_now(),
            UnsavedAction::Close => {
                self.allow_close = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    /// Stop the window from closing while the grid has unsaved changes.
    fn guard_close_request(&mut self, ctx: &egui::Context) {
        if self.allow_close || !ctx.input(|i| i.viewport().close_requested()) {
            return;
        }
        if self.dirty {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            let already_open = self.popups.lock().unwrap().unsaved_open;
            if !already_open {
                self.ask_unsaved(UnsavedAction::Close);
            }
        }
    }

    fn keyboard(&mut self, ctx: &egui::Context) {
        if self.menu.is_some() {
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.menu = None;
            }
            return;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::F5)) {
            self.toggle_play();
        }
        if ctx.input(|i| i.key_pressed(egui::Key::F6)) {
            self.stop_transport();
        }
        if ctx.input(|i| i.key_pressed(egui::Key::F7)) {
            self.seek_bar(false);
        }
        if ctx.input(|i| i.key_pressed(egui::Key::F8)) {
            self.seek_bar(true);
        }
        if ctx.input(|i| i.key_pressed(egui::Key::PageUp)) {
            self.jump_page(false);
        }
        if ctx.input(|i| i.key_pressed(egui::Key::PageDown)) {
            self.jump_page(true);
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Home)) {
            self.jump_edge(false);
        }
        if ctx.input(|i| i.key_pressed(egui::Key::End)) {
            self.jump_edge(true);
        }
        if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::S)) {
            if ctx.input(|i| i.modifiers.shift) {
                self.save_as();
            } else {
                self.request_save();
            }
        }
        if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::O)) {
            self.open_dialog();
        }
        if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Z)) {
            self.undo();
        }
        if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Y)) {
            self.redo();
        }

        let events = ctx.input(|i| i.events.clone());
        for event in events {
            match event {
                egui::Event::Text(text) => {
                    if text.is_empty() {
                        continue;
                    }
                    if self.edit.is_none() {
                        self.begin_edit();
                    }
                    if let Some(edit) = &mut self.edit {
                        if edit.replace_on_type {
                            edit.text.clear();
                            edit.replace_on_type = false;
                        }
                        for ch in text.chars() {
                            if !ch.is_control() {
                                edit.text.push(ch);
                            }
                        }
                    }
                }
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } => match key {
                    egui::Key::Enter => {
                        if self.commit_edit() {
                            self.move_selection(0, 1);
                        }
                    }
                    egui::Key::Escape => {
                        self.edit = None;
                    }
                    egui::Key::Backspace => {
                        if self.edit.is_none() {
                            self.begin_edit();
                        }
                        if let Some(edit) = &mut self.edit {
                            if edit.replace_on_type {
                                edit.text.clear();
                                edit.replace_on_type = false;
                            } else {
                                edit.text.pop();
                            }
                        }
                    }
                    egui::Key::ArrowLeft if !modifiers.command => {
                        if self.commit_edit() {
                            self.move_selection(0, -1);
                        }
                    }
                    egui::Key::ArrowRight if !modifiers.command => {
                        if self.commit_edit() {
                            self.move_selection(0, 1);
                        }
                    }
                    egui::Key::ArrowUp => {
                        if self.commit_edit() {
                            self.move_selection(-1, 0);
                        }
                    }
                    egui::Key::ArrowDown => {
                        if self.commit_edit() {
                            self.move_selection(1, 0);
                        }
                    }
                    _ => {}
                },
                _ => {}
            }
        }
    }

    fn toolbar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let p = &theme::ORANGE;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            // Show the action that a click performs, like the main player:
            // pause bars while the song is running, play when it is paused.
            let (glyph, tip) = if self.paused {
                (PLAY_ICON, i18n::tr("Play (F5)"))
            } else {
                (PAUSE_ICON, i18n::tr("Pause (F5)"))
            };
            if icon_button(
                ui,
                p,
                glyph,
                &tip,
                egui::vec2(42.0, 32.0),
                IconButtonStyle::Primary,
            )
            .clicked()
            {
                self.toggle_play();
            }
            if icon_button(
                ui,
                p,
                STOP_ICON,
                &i18n::tr("Stop (F6)"),
                egui::vec2(42.0, 32.0),
                IconButtonStyle::Dark,
            )
            .clicked()
            {
                self.stop_transport();
            }
            let duration = self.duration_us().max(1) as f64 / 1_000_000.0;
            let mut value = self.position_us() as f64 / 1_000_000.0;
            let right_width = 3.0 * 36.0 + 2.0 * 6.0;
            let width = (ui.available_width() - right_width - 10.0).max(120.0);
            if time_slider(ui, &mut value, duration, width).changed() {
                let us = (value * 1_000_000.0) as u64;
                self.seek_us(us);
                self.status = Some((
                    format!("{} / {}", format_time(us), format_time(self.duration_us())),
                    false,
                ));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                self.menu_button(
                    ui,
                    ctx,
                    MenuKind::Settings,
                    GEAR_ICON,
                    &i18n::tr("Settings"),
                );
                self.menu_button(
                    ui,
                    ctx,
                    MenuKind::Analysis,
                    CLOUD_ICON,
                    &i18n::tr("Analyse chords"),
                );
                self.menu_button(
                    ui,
                    ctx,
                    MenuKind::File,
                    FILE_ICON,
                    &i18n::tr("Save / clear"),
                );
            });
        });
    }

    fn menu_button(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        kind: MenuKind,
        glyph: &str,
        tooltip: &str,
    ) {
        let p = &theme::ORANGE;
        let active = self.menu == Some(kind);
        let response = icon_button(
            ui,
            p,
            glyph,
            tooltip,
            egui::vec2(36.0, 32.0),
            IconButtonStyle::Menu(active),
        );
        if response.clicked() {
            if active {
                self.menu = None;
            } else {
                self.menu = Some(kind);
                self.menu_anchor = response.rect.left_bottom() + egui::vec2(-170.0, 6.0);
                self.menu_rect = Rect::NOTHING;
            }
            ctx.request_repaint();
        }
    }

    fn menus(&mut self, ctx: &egui::Context) {
        let Some(kind) = self.menu else {
            return;
        };
        let p = &theme::ORANGE;
        let before = (
            self.config.event_kind,
            self.config.window,
            self.config.sevenths,
        );
        let screen = ctx.content_rect();
        let width = 236.0;
        let pos = Pos2::new(
            self.menu_anchor
                .x
                .min(screen.right() - width - 4.0)
                .max(screen.left() + 4.0),
            self.menu_anchor.y,
        );
        let mut close = false;
        let mut open_file = false;
        let mut save = false;
        let mut save_as = false;
        let mut clear = false;
        let mut analyze = false;
        let mut transpose = false;
        let mut select_all = false;
        let mut copy = false;
        let mut paste = false;
        let mut fill = false;
        let mut clear_selection = false;
        let mut channels = false;
        let mut choose_font = false;
        let mut reload_font = false;
        let mut mode_change: Option<bool> = None;
        let mut language_change: Option<Option<String>> = None;
        let area = egui::Area::new(egui::Id::unique("chord_menu"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .show(ctx, |ui| {
                egui::Frame::NONE
                    .fill(p.card)
                    .stroke(Stroke::new(1.0, p.border_strong))
                    .corner_radius(10.0)
                    .inner_margin(egui::Margin::symmetric(6, 6))
                    .show(ui, |ui| {
                        theme::apply_menu_theme(ui, p);
                        ui.set_width(width - 12.0);
                        ui.spacing_mut().item_spacing = egui::vec2(4.0, 2.0);
                        ui.spacing_mut().button_padding = egui::vec2(8.0, 5.0);
                        match kind {
                            MenuKind::File => {
                                if ui.button(i18n::tr("Open…")).clicked() {
                                    open_file = true;
                                    close = true;
                                }
                                ui.separator();
                                if ui.button(i18n::tr("Save")).clicked() {
                                    save = true;
                                    close = true;
                                }
                                if ui.button(i18n::tr("Save As…")).clicked() {
                                    save_as = true;
                                    close = true;
                                }
                                if ui.button(i18n::tr("Clear chords…")).clicked() {
                                    clear = true;
                                    close = true;
                                }
                                if ui.button(i18n::tr("Transpose chords and notes…")).clicked() {
                                    transpose = true;
                                    close = true;
                                }
                                ui.separator();
                                ui.menu_button(
                                    format!("{}  ›", i18n::tr("Save events as")),
                                    |ui| {
                                        theme::apply_menu_theme(ui, p);
                                        ui.spacing_mut().item_spacing.y = 2.0;
                                        if theme::radio(
                                            ui,
                                            p,
                                            self.config.event_kind == ChordEventKind::Text,
                                            &i18n::tr("Text Event"),
                                        )
                                        .clicked()
                                        {
                                            self.config.event_kind = ChordEventKind::Text;
                                        }
                                        if theme::radio(
                                            ui,
                                            p,
                                            self.config.event_kind == ChordEventKind::Marker,
                                            &i18n::tr("Marker"),
                                        )
                                        .clicked()
                                        {
                                            self.config.event_kind = ChordEventKind::Marker;
                                        }
                                        if theme::radio(
                                            ui,
                                            p,
                                            self.config.event_kind == ChordEventKind::Both,
                                            &i18n::tr("Both"),
                                        )
                                        .clicked()
                                        {
                                            self.config.event_kind = ChordEventKind::Both;
                                        }
                                    },
                                );
                                ui.menu_button(format!("{}  ›", i18n::tr("Selection")), |ui| {
                                    theme::apply_menu_theme(ui, p);
                                    ui.spacing_mut().item_spacing.y = 2.0;
                                    ui.spacing_mut().button_padding = egui::vec2(8.0, 5.0);
                                    ui.label(
                                        RichText::new(i18n::tr("Selection (shift-click)"))
                                            .size(11.0)
                                            .color(p.muted),
                                    );
                                    if ui.button(i18n::tr("Select whole song")).clicked() {
                                        select_all = true;
                                        close = true;
                                    }
                                    if ui.button(i18n::tr("Copy selection")).clicked() {
                                        copy = true;
                                        close = true;
                                    }
                                    if ui.button(i18n::tr("Paste at selection")).clicked() {
                                        paste = true;
                                        close = true;
                                    }
                                    if ui.button(i18n::tr("Fill selection…")).clicked() {
                                        fill = true;
                                        close = true;
                                    }
                                    if ui.button(i18n::tr("Clear selection")).clicked() {
                                        clear_selection = true;
                                        close = true;
                                    }
                                });
                            }
                            MenuKind::Analysis => {
                                ui.label(
                                    RichText::new(i18n::tr("Analyse by"))
                                        .size(11.0)
                                        .color(p.muted),
                                );
                                if theme::radio(
                                    ui,
                                    p,
                                    self.config.window == DetectWindow::Bar,
                                    &i18n::tr("Whole bar"),
                                )
                                .clicked()
                                {
                                    self.config.window = DetectWindow::Bar;
                                }
                                if theme::radio(
                                    ui,
                                    p,
                                    self.config.window == DetectWindow::HalfBar,
                                    &i18n::tr("Half bar"),
                                )
                                .clicked()
                                {
                                    self.config.window = DetectWindow::HalfBar;
                                }
                                if theme::radio(
                                    ui,
                                    p,
                                    self.config.window == DetectWindow::Beat,
                                    &i18n::tr("Each beat"),
                                )
                                .clicked()
                                {
                                    self.config.window = DetectWindow::Beat;
                                }
                                ui.separator();
                                let mut sevenths = self.config.sevenths;
                                if theme::checkbox(
                                    ui,
                                    p,
                                    &mut sevenths,
                                    &i18n::tr("Include 7th chords"),
                                )
                                .changed()
                                {
                                    self.config.sevenths = sevenths;
                                }
                                ui.separator();
                                if ui.button(i18n::tr("Channels…")).clicked() {
                                    channels = true;
                                    close = true;
                                }
                                if ui.button(i18n::tr("Analyse song…")).clicked() {
                                    analyze = true;
                                    close = true;
                                }
                            }
                            MenuKind::Settings => {
                                ui.label(
                                    RichText::new(i18n::tr("SoundFont"))
                                        .size(11.0)
                                        .color(p.muted),
                                );
                                let name = self
                                    .soundfont_path
                                    .as_deref()
                                    .map(|path| {
                                        path.file_name()
                                            .map(|name| name.to_string_lossy().into_owned())
                                            .unwrap_or_else(|| path.display().to_string())
                                    })
                                    .unwrap_or_else(|| i18n::tr("No SoundFont"));
                                ui.add(
                                    egui::Label::new(RichText::new(name).size(11.5).color(p.text))
                                        .truncate(),
                                );
                                if ui.button(i18n::tr("Choose SoundFont…")).clicked() {
                                    choose_font = true;
                                    close = true;
                                }
                                let mut follow_soundfont = self.config.follow_player_soundfont;
                                if theme::checkbox(
                                    ui,
                                    p,
                                    &mut follow_soundfont,
                                    &i18n::tr("Follow player"),
                                )
                                .changed()
                                {
                                    self.config.follow_player_soundfont = follow_soundfont;
                                    self.config.save();
                                    reload_font = true;
                                }
                                ui.separator();
                                let mut metronome = self.config.metronome;
                                if theme::checkbox(ui, p, &mut metronome, &i18n::tr("Metronome"))
                                    .changed()
                                {
                                    self.config.metronome = metronome;
                                    self.config.save();
                                    if let Some(playback) = &self.playback {
                                        let _ = playback.commands.send(Command::SetMidiOptions(
                                            MidiOptions {
                                                metronome,
                                                ..Default::default()
                                            },
                                        ));
                                    }
                                }
                                ui.separator();
                                let live = self.config.live_mode;
                                if theme::radio(ui, p, live, &i18n::tr("Live mode")).clicked()
                                    && !live
                                {
                                    self.config.live_mode = true;
                                    self.config.save();
                                    mode_change = Some(true);
                                }
                                if theme::radio(ui, p, !live, &i18n::tr("MIDI mode")).clicked()
                                    && live
                                {
                                    self.config.live_mode = false;
                                    self.config.save();
                                    mode_change = Some(false);
                                }
                                ui.separator();
                                ui.label(
                                    RichText::new(i18n::tr("Language"))
                                        .size(11.0)
                                        .color(p.muted),
                                );
                                let languages = i18n::available_languages();
                                let selected_text = self
                                    .config
                                    .language
                                    .as_deref()
                                    .map(|code| {
                                        languages
                                            .iter()
                                            .find(|language| {
                                                language.code.eq_ignore_ascii_case(code)
                                            })
                                            .map(|language| language.name.clone())
                                            .unwrap_or_else(|| code.to_owned())
                                    })
                                    .unwrap_or_else(|| i18n::tr("Follow player"));
                                let mut language_choice = self.config.language.clone();
                                ui.scope(|ui| {
                                    theme::apply_theme(ui, p);
                                    ui.spacing_mut().combo_height = 280.0;
                                    egui::ComboBox::from_id_salt("chord_editor_language")
                                        .width(ui.available_width().max(120.0))
                                        .selected_text(
                                            RichText::new(selected_text).size(11.5).color(p.text),
                                        )
                                        .show_ui(ui, |ui| {
                                            ui.selectable_value(
                                                &mut language_choice,
                                                None,
                                                i18n::tr("Follow player"),
                                            );
                                            for language in &languages {
                                                ui.selectable_value(
                                                    &mut language_choice,
                                                    Some(language.code.clone()),
                                                    language.name.clone(),
                                                );
                                            }
                                        });
                                });
                                if language_choice != self.config.language {
                                    language_change = Some(language_choice);
                                }
                            }
                        }
                    });
            });
        self.menu_rect = area.response.rect;
        if let Some(language) = language_change {
            self.config.language = language;
            i18n::set_language(&self.config.language_code());
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(i18n::tr("Chord Editor")));
            self.config.save();
            close = true;
        }
        if close {
            self.menu = None;
        }
        if open_file {
            self.open_dialog();
        }
        if save {
            self.request_save();
        }
        if save_as {
            self.save_as();
        }
        if clear {
            self.request_clear();
        }
        if transpose {
            self.transpose_value = 0;
            self.transpose_selection = self.has_range();
            self.transpose_open = true;
        }
        if select_all {
            self.commit_edit();
            self.select_whole_song();
        }
        if copy {
            self.copy_selection();
        }
        if paste {
            self.paste_selection();
        }
        if fill {
            if self.commit_edit() {
                self.fill_text = self.selected_chord();
                self.fill_open = true;
            }
        }
        if clear_selection {
            self.clear_selection();
        }
        if analyze {
            let mut popups = self.popups.lock().unwrap();
            popups.analyze_open = true;
            popups.analyze_choice = None;
            popups.analyze_focus = true;
        }
        if channels {
            let mut popups = self.popups.lock().unwrap();
            popups.channels = self.config.channels();
            popups.channels_open = true;
            popups.channels_choice = None;
            popups.channels_focus = true;
        }
        if choose_font {
            self.choose_soundfont();
        }
        if reload_font {
            self.load_default_soundfont();
            self.restart_playback();
        }
        if let Some(live) = mode_change {
            if let Some(playback) = &self.playback {
                let _ = playback.commands.send(Command::SetMkgLive(live));
            }
        }
        if before
            != (
                self.config.event_kind,
                self.config.window,
                self.config.sevenths,
            )
        {
            self.config.save();
        }
        if self.menu.is_some()
            && ctx.input(|i| i.pointer.any_click())
            && ctx
                .input(|i| i.pointer.interact_pos())
                .is_some_and(|pos| !self.menu_rect.contains(pos))
            && !self.menu_anchor_contains(ctx)
        {
            self.menu = None;
        }
    }
    fn menu_anchor_contains(&self, ctx: &egui::Context) -> bool {
        // The menu buttons are drawn in the toolbar; a click on one is handled
        // by the button itself, so simply keep the menu open for the top strip.
        ctx.input(|i| i.pointer.interact_pos())
            .is_some_and(|pos| pos.y < 58.0)
    }

    fn grid_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let p = &theme::ORANGE;
        let (rect, response) = ui.allocate_exact_size(ui.available_size(), egui::Sense::click());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, p.card);

        let (current_bar, current_beat) = self.current_position();
        // Follow the playback position while the song is playing, but never
        // override a page the user picked while paused.
        if !self.paused
            && current_bar > 0
            && (current_bar < self.page_start || current_bar >= self.page_start + 16)
        {
            self.page_start = ((current_bar - 1) / 16) * 16 + 1;
        }

        let margin = 6.0;
        let gap = 6.0;
        let footer = 14.0;
        let area = Rect::from_min_max(
            rect.min + egui::vec2(margin, margin),
            Pos2::new(rect.right() - margin, rect.bottom() - footer),
        );
        let row_height = area.height() / 8.0;
        let bar_width = ((area.width() - gap) / 2.0).max(20.0);
        let mut clicked: Option<(u32, u32)> = None;
        let bounds = self.range_bounds();

        for row in 0..8usize {
            for side in 0..2usize {
                let bar_number = self.page_start + (row * 2 + side) as u32;
                let left = area.left() + side as f32 * (bar_width + gap);
                let top = area.top() + row as f32 * row_height;
                let bar_rect = Rect::from_min_size(
                    Pos2::new(left, top),
                    egui::vec2(bar_width, row_height - 2.0),
                );
                let Some(bar) = self
                    .bars
                    .iter()
                    .find(|bar| bar.number == bar_number)
                    .cloned()
                else {
                    painter.rect_filled(bar_rect, 0.0, p.input);
                    painter.rect_stroke(
                        bar_rect,
                        0.0,
                        Stroke::new(1.0, p.border),
                        egui::StrokeKind::Inside,
                    );
                    continue;
                };
                let beats = bar.beats.max(1);
                let cell_width = bar_rect.width() / beats as f32;
                painter.rect_filled(bar_rect, 0.0, p.input);
                for beat in 0..beats {
                    let cell = Rect::from_min_size(
                        Pos2::new(bar_rect.left() + beat as f32 * cell_width, bar_rect.top()),
                        egui::vec2(cell_width, bar_rect.height()),
                    );
                    let active = bar_number == current_bar && beat == current_beat;
                    let selected = self.selected == (bar_number, beat);
                    let in_range = cell_in_bounds(bounds, bar_number, beat);
                    let fill = if selected {
                        p.accent_dim
                    } else if in_range {
                        p.accent_wash
                    } else if active {
                        p.control_hover
                    } else {
                        p.input
                    };
                    painter.rect_filled(cell, 0.0, fill);
                    let stroke = if selected {
                        Stroke::new(1.5, p.accent)
                    } else if active {
                        Stroke::new(1.0, p.accent_soft)
                    } else {
                        Stroke::new(1.0, p.border)
                    };
                    painter.rect_stroke(cell, 0.0, stroke, egui::StrokeKind::Inside);

                    let text = if let Some(edit) = &self.edit
                        && edit.bar == bar_number
                        && edit.beat == beat
                    {
                        Some(edit.text.clone())
                    } else {
                        self.grid
                            .get((bar_number - 1) as usize)
                            .and_then(|row| row.get(beat as usize))
                            .cloned()
                            .flatten()
                    };
                    if let Some(text) = text
                        && !text.is_empty()
                    {
                        let color = if active { p.accent } else { p.text };
                        let font_size =
                            (cell.width() / (text.len().max(1) as f32 * 0.62)).clamp(10.0, 18.0);
                        let galley =
                            painter.layout_no_wrap(text, FontId::proportional(font_size), color);
                        let pos = cell.center() - galley.size() * 0.5;
                        painter.galley_with_override_text_color(pos, galley, color);
                    }
                }
                if bar_number == current_bar {
                    painter.rect_stroke(
                        bar_rect,
                        0.0,
                        Stroke::new(2.0, p.accent),
                        egui::StrokeKind::Inside,
                    );
                }
                if response.clicked()
                    && let Some(pos) = response.interact_pointer_pos()
                    && bar_rect.contains(pos)
                {
                    let beat = ((pos.x - bar_rect.left()) / cell_width)
                        .floor()
                        .clamp(0.0, (beats - 1) as f32) as u32;
                    clicked = Some((bar_number, beat));
                }
            }
        }

        if let Some((bar, beat)) = clicked {
            if self.commit_edit() {
                let extend = ctx.input(|i| i.modifiers.shift);
                self.select(bar, beat);
                if !extend {
                    self.range_anchor = Some(self.selected);
                }
            }
        }

        if !self.bars.is_empty() {
            let page_end = (self.page_start + 15).min(self.bars.len() as u32);
            painter.text(
                Pos2::new(rect.right() - 6.0, rect.bottom() - 2.0),
                Align2::RIGHT_BOTTOM,
                i18n::tr_args("Bars {}-{}", &[&self.page_start, &page_end]),
                FontId::proportional(10.5),
                p.muted,
            );
        }

        if let Some(status) = &self.status {
            let color = if status.1 { p.error } else { p.muted };
            painter.text(
                Pos2::new(rect.left() + 6.0, rect.bottom() - 2.0),
                Align2::LEFT_BOTTOM,
                &status.0,
                FontId::proportional(10.5),
                color,
            );
        }
        let _ = ctx;
    }
}

/// Each popup window is a separate egui viewport with its own fonts and style,
/// so install them once when the window first appears.
fn ensure_popup_style(ctx: &egui::Context, key: &str) {
    let id = egui::Id::unique(("chord_popup_style", key));
    let first = ctx.data_mut(|data| {
        if data.get_temp::<bool>(id).is_some() {
            false
        } else {
            data.insert_temp(id, true);
            true
        }
    });
    if first {
        install_fonts(ctx);
        theme::install_style(ctx);
    }
}

/// Centre a popup over the main window, in screen points.
fn popup_position(ctx: &egui::Context, size: [f32; 2]) -> Option<[f32; 2]> {
    let outer = ctx.input(|i| i.viewport().outer_rect)?;
    Some([
        outer.center().x - size[0] / 2.0,
        outer.center().y - size[1] / 2.0,
    ])
}

#[derive(Clone, Copy)]
enum IconButtonStyle {
    Primary,
    Dark,
    Menu(bool),
}

fn icon_button(
    ui: &mut egui::Ui,
    p: &theme::Palette,
    glyph: &str,
    tooltip: &str,
    size: egui::Vec2,
    style: IconButtonStyle,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let hovered = response.hovered();
    let (fill, stroke, color, stroke_width) = match style {
        IconButtonStyle::Primary => (
            p.accent,
            if hovered { Color32::WHITE } else { p.accent },
            p.accent_ink,
            if hovered { 1.5 } else { 1.0 },
        ),
        IconButtonStyle::Dark => {
            if hovered {
                (p.control_hover, p.accent_soft, p.text, 1.0)
            } else {
                (p.control, p.border, p.text, 1.0)
            }
        }
        IconButtonStyle::Menu(active) => {
            if active {
                (p.accent_dim, p.accent, p.accent, 1.5)
            } else if hovered {
                (p.control_hover, p.accent_soft, p.text, 1.0)
            } else {
                (p.control, p.border, p.muted, 1.0)
            }
        }
    };
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 7.0, fill);
    painter.rect_stroke(
        rect,
        7.0,
        Stroke::new(stroke_width, stroke),
        egui::StrokeKind::Inside,
    );
    let galley = painter.layout_no_wrap(
        glyph.to_owned(),
        FontId::new(18.0, FontFamily::Name("icons".into())),
        color,
    );
    painter.galley(rect.center() - galley.size() * 0.5, galley, color);
    response.on_hover_text(tooltip)
}

/// Is a grid cell inside a `(bar0, beat0, bar1, beat1)` range?
fn cell_in_bounds(bounds: (u32, u32, u32, u32), bar: u32, beat: u32) -> bool {
    let (bar0, beat0, bar1, beat1) = bounds;
    if bar < bar0 || bar > bar1 {
        return false;
    }
    if bar == bar0 && beat < beat0 {
        return false;
    }
    if bar == bar1 && beat > beat1 {
        return false;
    }
    true
}

/// Transport slider: a dark rail with an orange progress fill and grip.
fn time_slider(ui: &mut egui::Ui, value: &mut f64, duration: f64, width: f32) -> egui::Response {
    let p = &theme::ORANGE;
    let (rect, mut response) =
        ui.allocate_exact_size(egui::vec2(width, 24.0), egui::Sense::click_and_drag());
    let rail = Rect::from_min_max(
        Pos2::new(rect.left() + 4.0, rect.center().y - 3.0),
        Pos2::new(rect.right() - 4.0, rect.center().y + 3.0),
    );
    let painter = ui.painter();
    painter.rect_filled(rail, 3.0, p.input);
    painter.rect_stroke(
        rail,
        3.0,
        Stroke::new(1.0, p.border),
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
        painter.rect_filled(lit, 3.0, p.accent_soft);
    }
    let lit = response.hovered() || response.dragged();
    let handle = Rect::from_center_size(Pos2::new(x, rect.center().y), egui::vec2(8.0, 18.0));
    painter.rect_filled(handle, 4.0, if lit { p.accent } else { p.text });
    painter.rect_stroke(
        handle,
        4.0,
        Stroke::new(1.0, if lit { Color32::WHITE } else { p.border_strong }),
        egui::StrokeKind::Inside,
    );
    if (response.clicked() || response.dragged())
        && let Some(pos) = response.interact_pointer_pos()
    {
        let next = ((pos.x - rail.left()) / rail.width()).clamp(0.0, 1.0);
        *value = duration * f64::from(next);
        response.mark_changed();
    }
    response.on_hover_text(i18n::tr_args(
        "Seek - {}",
        &[&format_time((*value * 1_000_000.0) as u64)],
    ))
}

fn bars_for(song: &Song, meter: &MeterMap) -> Vec<BarInfo> {
    let end_tick = song.tempo_map.us_to_tick(song.duration_us);
    let last_bar = if song.duration_us == 0 {
        1
    } else {
        meter
            .position_at_tick(end_tick.saturating_sub(1))
            .bar
            .max(1)
    };
    let mut bars = Vec::with_capacity(last_bar as usize);
    let mut start = 0u64;
    for number in 1..=last_bar {
        let beats = meter.beats_per_bar_at(start).max(1) as u32;
        let beat_ticks = meter.beat_ticks_at(start).max(1);
        bars.push(BarInfo {
            number,
            start,
            beats,
            beat_ticks,
        });
        start = meter.next_bar_tick(start).max(start + 1);
    }
    bars
}

/// Apply detection windows to the grid. With `compress`, a chord repeated in
/// consecutive windows of the same bar is only written at the first one.
fn place_analysis(
    grid: &mut [Vec<Option<String>>],
    found: &[chord_detect::DetectedChord],
    compress: bool,
) {
    let mut previous: Option<String> = None;
    let mut previous_bar = 0u32;
    for window in found {
        if window.bar != previous_bar {
            previous_bar = window.bar;
            previous = None;
        }
        let duplicate = compress && window.chord.is_some() && previous == window.chord;
        if let Some(row) = grid.get_mut((window.bar - 1) as usize) {
            for beat in window.start_beat..window.start_beat + window.beats {
                if let Some(cell) = row.get_mut(beat as usize) {
                    *cell = if beat == window.start_beat && !duplicate {
                        window.chord.clone()
                    } else {
                        None
                    };
                }
            }
        }
        previous = window.chord.clone();
    }
}

fn build_grid(
    meter: &MeterMap,
    bars: &[BarInfo],
    chords: &[ChordToWrite],
) -> Vec<Vec<Option<String>>> {
    let mut events: std::collections::BTreeMap<(usize, u32), String> = Default::default();
    for chord in chords {
        let Some((bar, beat)) = bar_beat_for(meter, bars, chord.tick) else {
            continue;
        };
        events.insert((bar, beat), chord.text.clone());
    }
    let mut grid = vec![Vec::new(); bars.len()];
    for (index, bar) in bars.iter().enumerate() {
        let mut row = vec![None; bar.beats as usize];
        for beat in 0..bar.beats {
            // Only real chord changes are stored. A chord that lasts several
            // beats leaves the following cells empty, just like a chord chart.
            if let Some(chord) = events.get(&(index, beat)) {
                row[beat as usize] = Some(chord.clone());
            }
        }
        grid[index] = row;
    }
    grid
}

fn bar_beat_for(meter: &MeterMap, bars: &[BarInfo], tick: u64) -> Option<(usize, u32)> {
    let mut position = meter.position_at_tick(tick);
    if position.beat_fraction >= 0.875 {
        if position.beat < position.beats_per_bar {
            position.beat += 1;
        } else {
            position = meter.position_at_tick(meter.next_bar_tick(tick));
        }
    }
    let index = bars.iter().position(|bar| bar.number == position.bar)?;
    Some((index, position.beat.saturating_sub(1)))
}

fn format_time(us: u64) -> String {
    let total = us / 1_000_000;
    let minutes = total / 60;
    let seconds = total % 60;
    let millis = (us / 1_000) % 1_000;
    format!("{minutes:02}:{seconds:02}.{millis:03}")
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
        "icons".to_owned(),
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
        .insert(FontFamily::Name("icons".into()), vec!["icons".to_owned()]);
    ctx.set_fonts(fonts);
}

fn install_style(ctx: &egui::Context) {
    theme::install_style(ctx);
}

impl ChordEditor {
    fn show_popups(&mut self, ctx: &egui::Context) {
        let (save_open, clear_open, channels_open, analyze_open, unsaved_open, unsaved_action) = {
            let popups = self.popups.lock().unwrap();
            (
                popups.save_open,
                popups.clear_open,
                popups.channels_open,
                popups.analyze_open,
                popups.unsaved_open,
                popups.unsaved_action,
            )
        };

        if save_open {
            let state = Arc::clone(&self.popups);
            let size = [400.0, 122.0];
            let mut builder = egui::ViewportBuilder::default()
                .with_title(i18n::tr("Save MIDI"))
                .with_inner_size(size)
                .with_resizable(false)
                .with_minimize_button(false)
                .with_maximize_button(false)
                .with_always_on_top();
            if let Some(pos) = popup_position(ctx, size) {
                builder = builder.with_position(pos);
            }
            ctx.show_viewport_deferred(
                egui::ViewportId::from_hash_of("chord_save_confirm"),
                builder,
                move |ctx, _| {
                    ensure_popup_style(ctx, "save");
                    let mut popups = state.lock().unwrap();
                    if popups.save_focus {
                        popups.save_focus = false;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    }
                    let target = popups
                        .save_target
                        .as_deref()
                        .map(|path| path.display().to_string())
                        .unwrap_or_default();
                    let p = &theme::ORANGE;
                    let mut choice = None;
                    egui::CentralPanel::default()
                        .frame(
                            egui::Frame::NONE
                                .fill(p.bg)
                                .inner_margin(egui::Margin::symmetric(16, 12)),
                        )
                        .show(ctx, |ui| {
                            theme::apply_theme(ui, p);
                            ui.spacing_mut().item_spacing = egui::vec2(8.0, 0.0);
                            ui.label(
                                RichText::new(i18n::tr("Save over this file?"))
                                    .size(15.0)
                                    .strong()
                                    .color(p.accent),
                            );
                            ui.add_space(6.0);
                            let response = theme::path_box(
                                ui,
                                p,
                                ui.available_width(),
                                &target,
                                target.is_empty(),
                            );
                            response.on_hover_text(&target);
                            ui.add_space(12.0);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if theme::primary_button(
                                    ui,
                                    p,
                                    &i18n::tr("Save"),
                                    egui::vec2(84.0, 30.0),
                                )
                                .clicked()
                                {
                                    choice = Some(true);
                                }
                                if theme::dark_button(
                                    ui,
                                    p,
                                    &i18n::tr("Cancel"),
                                    egui::vec2(84.0, 30.0),
                                )
                                .clicked()
                                {
                                    choice = Some(false);
                                }
                            });
                        });
                    if ctx.input(|i| i.key_pressed(egui::Key::Enter)) {
                        choice = Some(true);
                    }
                    if ctx.input(|i| i.key_pressed(egui::Key::Escape))
                        || ctx.input(|i| i.viewport().close_requested())
                    {
                        choice = Some(false);
                    }
                    if let Some(choice) = choice {
                        popups.save_choice = Some(choice);
                        popups.save_open = false;
                        ctx.request_repaint_of(egui::ViewportId::ROOT);
                    }
                },
            );
        }

        if clear_open {
            let state = Arc::clone(&self.popups);
            let size = [400.0, 206.0];
            let mut builder = egui::ViewportBuilder::default()
                .with_title(i18n::tr("Clear chords"))
                .with_inner_size(size)
                .with_resizable(false)
                .with_minimize_button(false)
                .with_maximize_button(false)
                .with_always_on_top();
            if let Some(pos) = popup_position(ctx, size) {
                builder = builder.with_position(pos);
            }
            ctx.show_viewport_deferred(
                egui::ViewportId::from_hash_of("chord_clear"),
                builder,
                move |ctx, _| {
                    ensure_popup_style(ctx, "clear");
                    let mut popups = state.lock().unwrap();
                    if popups.clear_focus {
                        popups.clear_focus = false;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    }
                    let p = &theme::ORANGE;
                    let mut choice = None;
                    egui::CentralPanel::default()
                        .frame(
                            egui::Frame::NONE
                                .fill(p.bg)
                                .inner_margin(egui::Margin::symmetric(16, 12)),
                        )
                        .show(ctx, |ui| {
                            theme::apply_theme(ui, p);
                            ui.spacing_mut().item_spacing = egui::vec2(8.0, 0.0);
                            ui.label(
                                RichText::new(i18n::tr("Clear which chord events?"))
                                    .size(15.0)
                                    .strong()
                                    .color(p.accent),
                            );
                            ui.add_space(2.0);
                            ui.label(
                                RichText::new(i18n::tr(
                                    "Only real chord symbols are removed; lyrics and other text stay.",
                                ))
                                .size(11.5)
                                .color(p.muted),
                            );
                            ui.add_space(8.0);
                            if theme::radio(
                                ui,
                                p,
                                popups.clear_kind == ChordEventKind::Text,
                                &i18n::tr("Text Event"),
                            )
                            .clicked()
                            {
                                popups.clear_kind = ChordEventKind::Text;
                            }
                            ui.add_space(3.0);
                            if theme::radio(
                                ui,
                                p,
                                popups.clear_kind == ChordEventKind::Marker,
                                &i18n::tr("Marker"),
                            )
                            .clicked()
                            {
                                popups.clear_kind = ChordEventKind::Marker;
                            }
                            ui.add_space(3.0);
                            if theme::radio(
                                ui,
                                p,
                                popups.clear_kind == ChordEventKind::Both,
                                &i18n::tr("Both"),
                            )
                            .clicked()
                            {
                                popups.clear_kind = ChordEventKind::Both;
                            }
                            ui.add_space(12.0);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if theme::danger_button(
                                    ui,
                                    p,
                                    &i18n::tr("Clear"),
                                    egui::vec2(84.0, 30.0),
                                )
                                .clicked()
                                {
                                    choice = Some(true);
                                }
                                if theme::dark_button(
                                    ui,
                                    p,
                                    &i18n::tr("Cancel"),
                                    egui::vec2(84.0, 30.0),
                                )
                                .clicked()
                                {
                                    choice = Some(false);
                                }
                            });
                        });
                    if ctx.input(|i| i.viewport().close_requested()) {
                        choice = Some(false);
                    }
                    if let Some(choice) = choice {
                        popups.clear_choice = Some(choice);
                        popups.clear_open = false;
                        ctx.request_repaint_of(egui::ViewportId::ROOT);
                    }
                },
            );
        }

        if analyze_open {
            let state = Arc::clone(&self.popups);
            let size = [430.0, 126.0];
            let mut builder = egui::ViewportBuilder::default()
                .with_title(i18n::tr("Automatic chord analysis"))
                .with_inner_size(size)
                .with_resizable(false)
                .with_minimize_button(false)
                .with_maximize_button(false)
                .with_always_on_top();
            if let Some(pos) = popup_position(ctx, size) {
                builder = builder.with_position(pos);
            }
            let window = match self.config.window {
                DetectWindow::Bar => i18n::tr("one chord per bar"),
                DetectWindow::HalfBar => i18n::tr("two chords per bar"),
                DetectWindow::Beat => i18n::tr("one chord per beat"),
            };
            ctx.show_viewport_deferred(
                egui::ViewportId::from_hash_of("chord_analyze"),
                builder,
                move |ctx, _| {
                    ensure_popup_style(ctx, "analyze");
                    let mut popups = state.lock().unwrap();
                    if popups.analyze_focus {
                        popups.analyze_focus = false;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    }
                    let p = &theme::ORANGE;
                    let mut choice = None;
                    egui::CentralPanel::default()
                        .frame(
                            egui::Frame::NONE
                                .fill(p.bg)
                                .inner_margin(egui::Margin::symmetric(16, 12)),
                        )
                        .show(ctx, |ui| {
                            theme::apply_theme(ui, p);
                            ui.spacing_mut().item_spacing = egui::vec2(8.0, 0.0);
                            ui.label(
                                RichText::new(i18n::tr("Overwrite the chord grid?"))
                                    .size(15.0)
                                    .strong()
                                    .color(p.accent),
                            );
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(i18n::tr_args(
                                    "Overwrites the grid with {}.",
                                    &[&window],
                                ))
                                .size(11.5)
                                .color(p.muted),
                            );
                            ui.add_space(12.0);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if theme::primary_button(
                                    ui,
                                    p,
                                    &i18n::tr("Analyse"),
                                    egui::vec2(84.0, 30.0),
                                )
                                .clicked()
                                {
                                    choice = Some(true);
                                }
                                if theme::dark_button(
                                    ui,
                                    p,
                                    &i18n::tr("Cancel"),
                                    egui::vec2(84.0, 30.0),
                                )
                                .clicked()
                                {
                                    choice = Some(false);
                                }
                            });
                        });
                    if ctx.input(|i| i.key_pressed(egui::Key::Escape))
                        || ctx.input(|i| i.viewport().close_requested())
                    {
                        choice = Some(false);
                    }
                    if let Some(choice) = choice {
                        popups.analyze_choice = Some(choice);
                        popups.analyze_open = false;
                        ctx.request_repaint_of(egui::ViewportId::ROOT);
                    }
                },
            );
        }

        if channels_open {
            let state = Arc::clone(&self.popups);
            let size = [400.0, 224.0];
            let mut builder = egui::ViewportBuilder::default()
                .with_title(i18n::tr("Channels for chord analysis"))
                .with_inner_size(size)
                .with_resizable(false)
                .with_minimize_button(false)
                .with_maximize_button(false)
                .with_always_on_top();
            if let Some(pos) = popup_position(ctx, size) {
                builder = builder.with_position(pos);
            }
            ctx.show_viewport_deferred(
                egui::ViewportId::from_hash_of("chord_channels"),
                builder,
                move |ctx, _| {
                    ensure_popup_style(ctx, "channels");
                    let mut popups = state.lock().unwrap();
                    if popups.channels_focus {
                        popups.channels_focus = false;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    }
                    let p = &theme::ORANGE;
                    let mut choice = None;
                    egui::CentralPanel::default()
                        .frame(
                            egui::Frame::NONE
                                .fill(p.bg)
                                .inner_margin(egui::Margin::symmetric(16, 12)),
                        )
                        .show(ctx, |ui| {
                            theme::apply_theme(ui, p);
                            ui.spacing_mut().item_spacing = egui::vec2(8.0, 0.0);
                            ui.label(
                                RichText::new(i18n::tr("Channels used to guess chords"))
                                    .size(15.0)
                                    .strong()
                                    .color(p.accent),
                            );
                            ui.add_space(2.0);
                            ui.label(
                                RichText::new(i18n::tr(
                                    "Channel 10 is drums and is always excluded.",
                                ))
                                .size(11.5)
                                .color(p.muted),
                            );
                            ui.add_space(8.0);
                            for row in 0..4 {
                                if row > 0 {
                                    ui.add_space(4.0);
                                }
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 8.0;
                                    for column in 0..4 {
                                        let index = row * 4 + column;
                                        let label = format!("CH {}", index + 1);
                                        if index == 9 {
                                            let mut enabled = false;
                                            ui.add_enabled_ui(false, |ui| {
                                                theme::checkbox(ui, p, &mut enabled, &label);
                                            });
                                        } else {
                                            theme::checkbox(
                                                ui,
                                                p,
                                                &mut popups.channels[index],
                                                &label,
                                            );
                                        }
                                    }
                                });
                            }
                            ui.add_space(10.0);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if theme::primary_button(
                                    ui,
                                    p,
                                    &i18n::tr("OK"),
                                    egui::vec2(84.0, 30.0),
                                )
                                .clicked()
                                {
                                    choice = Some(true);
                                }
                                if theme::dark_button(
                                    ui,
                                    p,
                                    &i18n::tr("Cancel"),
                                    egui::vec2(84.0, 30.0),
                                )
                                .clicked()
                                {
                                    choice = Some(false);
                                }
                            });
                        });
                    if ctx.input(|i| i.key_pressed(egui::Key::Escape))
                        || ctx.input(|i| i.viewport().close_requested())
                    {
                        choice = Some(false);
                    }
                    if let Some(choice) = choice {
                        popups.channels_choice = Some(choice);
                        popups.channels_open = false;
                        ctx.request_repaint_of(egui::ViewportId::ROOT);
                    }
                },
            );
        }

        if unsaved_open {
            let state = Arc::clone(&self.popups);
            let size = [470.0, 144.0];
            let mut builder = egui::ViewportBuilder::default()
                .with_title(i18n::tr("Unsaved chord changes"))
                .with_inner_size(size)
                .with_resizable(false)
                .with_minimize_button(false)
                .with_maximize_button(false)
                .with_always_on_top();
            if let Some(pos) = popup_position(ctx, size) {
                builder = builder.with_position(pos);
            }
            let message = match unsaved_action {
                UnsavedAction::Open => i18n::tr(
                    "The chord grid has unsaved changes. If you open another file, they will be lost.",
                ),
                UnsavedAction::Close => {
                    i18n::tr("The chord grid has unsaved changes. Close the program anyway?")
                }
            };
            ctx.show_viewport_deferred(
                egui::ViewportId::from_hash_of("chord_unsaved"),
                builder,
                move |ctx, _| {
                    ensure_popup_style(ctx, "unsaved");
                    let mut popups = state.lock().unwrap();
                    if popups.unsaved_focus {
                        popups.unsaved_focus = false;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    }
                    let p = &theme::ORANGE;
                    let mut choice = None;
                    egui::CentralPanel::default()
                        .frame(
                            egui::Frame::NONE
                                .fill(p.bg)
                                .inner_margin(egui::Margin::symmetric(16, 12)),
                        )
                        .show(ctx, |ui| {
                            theme::apply_theme(ui, p);
                            ui.spacing_mut().item_spacing = egui::vec2(8.0, 0.0);
                            ui.label(
                                RichText::new(i18n::tr("Unsaved chord changes"))
                                    .size(15.0)
                                    .strong()
                                    .color(p.accent),
                            );
                            ui.add_space(6.0);
                            ui.label(RichText::new(&message).size(11.5).color(p.muted));
                            ui.add_space(12.0);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if theme::primary_button(
                                    ui,
                                    p,
                                    &i18n::tr("Save"),
                                    egui::vec2(84.0, 30.0),
                                )
                                .clicked()
                                {
                                    choice = Some(UnsavedChoice::Save);
                                }
                                if theme::danger_button(
                                    ui,
                                    p,
                                    &i18n::tr("Discard"),
                                    egui::vec2(84.0, 30.0),
                                )
                                .clicked()
                                {
                                    choice = Some(UnsavedChoice::Discard);
                                }
                                if theme::dark_button(
                                    ui,
                                    p,
                                    &i18n::tr("Cancel"),
                                    egui::vec2(84.0, 30.0),
                                )
                                .clicked()
                                {
                                    choice = Some(UnsavedChoice::Cancel);
                                }
                            });
                        });
                    if ctx.input(|i| i.key_pressed(egui::Key::Escape))
                        || ctx.input(|i| i.viewport().close_requested())
                    {
                        choice = Some(UnsavedChoice::Cancel);
                    }
                    if let Some(choice) = choice {
                        popups.unsaved_choice = Some(choice);
                        popups.unsaved_open = false;
                        ctx.request_repaint_of(egui::ViewportId::ROOT);
                    }
                },
            );
        }
    }
}

impl ChordEditor {
    fn draw_editor(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let p = &theme::ORANGE;
        theme::apply_theme(ui, p);
        ui.painter().rect_filled(ui.max_rect(), 0.0, p.bg);
        ui.spacing_mut().item_spacing = egui::vec2(6.0, 0.0);
        egui::Frame::NONE
            .inner_margin(egui::Margin::symmetric(8, 6))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = egui::vec2(6.0, 0.0);
                let card_width = ui.available_width();
                egui::Frame::NONE
                    .fill(p.card)
                    .stroke(Stroke::new(1.0, p.border))
                    .corner_radius(10.0)
                    .inner_margin(egui::Margin::symmetric(8, 5))
                    .show(ui, |ui| {
                        ui.set_min_width((card_width - 18.0).max(120.0));
                        self.toolbar(ui, &ctx);
                    });
                ui.add_space(6.0);
                egui::Frame::NONE
                    .fill(p.card)
                    .stroke(Stroke::new(1.0, p.border))
                    .corner_radius(10.0)
                    .inner_margin(egui::Margin::same(6))
                    .show(ui, |ui| {
                        ui.set_min_width((card_width - 14.0).max(120.0));
                        self.grid_ui(ui, &ctx);
                    });
            });
    }
}

impl eframe::App for ChordEditor {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.guard_close_request(&ctx);
        self.process_popups(&ctx);
        self.keyboard(&ctx);
        if !self.paused && self.song.is_some() {
            let duration = self.duration_us();
            if duration > 0 && self.position_us() >= duration {
                // The engine keeps running through the reverb tail; rewind and
                // show the first page as soon as the song itself is over.
                self.stop_transport();
                self.status = Some((i18n::tr("Playback finished"), false));
            } else {
                self.status = Some((
                    format!(
                        "{} / {}",
                        format_time(self.position_us()),
                        format_time(self.duration_us())
                    ),
                    false,
                ));
            }
        }

        self.draw_editor(ui);

        self.menus(&ctx);
        self.show_popups(&ctx);
        self.transpose_window(&ctx);
        self.fill_window(&ctx);

        if !self.paused {
            ctx.request_repaint_after(std::time::Duration::from_millis(33));
        } else {
            ctx.request_repaint_after(std::time::Duration::from_millis(120));
        }
    }
}

/// Keep a container's original package extension when saving (including
/// Save As), and add the source extension when the save dialog returned a
/// name without one.
fn ensure_save_extension(source: &std::path::Path, target: &mut PathBuf) {
    if target.extension().is_none()
        && let Some(extension) = source.extension()
    {
        target.set_extension(extension);
    }
    if chord_write::is_container(source) {
        let Some(extension) = source.extension() else {
            return;
        };
        let source_extension = extension.to_string_lossy().to_ascii_lowercase();
        let target_extension = target
            .extension()
            .map(|value| value.to_string_lossy().to_ascii_lowercase());
        if target_extension.as_deref() != Some(source_extension.as_str()) {
            target.set_extension(extension);
        }
    }
}

fn main() -> eframe::Result<()> {
    let file = std::env::args().nth(1);
    let config = Config::load();
    i18n::init();
    i18n::set_language(&config.language_code());
    let title = i18n::tr("Chord Editor");
    let icon = eframe::icon_data::from_png_bytes(include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../logo/CHORD_LOGO.png"
    )))
    .expect("valid Chord Editor icon");
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_icon(icon)
            .with_title(&title)
            .with_inner_size([760.0, 300.0])
            .with_min_inner_size([760.0, 300.0])
            .with_max_inner_size([760.0, 300.0])
            .with_resizable(false)
            .with_maximize_button(false),
        ..Default::default()
    };
    eframe::run_native(
        "Chord Editor",
        options,
        Box::new(move |cc| {
            install_fonts(&cc.egui_ctx);
            install_style(&cc.egui_ctx);
            let mut app = ChordEditor::default();
            if let Some(file) = file.clone() {
                app.open_path(PathBuf::from(file));
            }
            Ok(Box::new(app))
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editor_renders_with_theme() {
        let ctx = egui::Context::default();
        install_fonts(&ctx);
        install_style(&ctx);
        let mut editor = two_bar_editor();
        editor.grid[0][0] = Some("Am".to_owned());
        editor.grid[0][2] = Some("F".to_owned());
        editor.grid[1][0] = Some("C".to_owned());
        editor.grid[1][2] = Some("G".to_owned());
        editor.range_anchor = Some((1, 2));
        editor.selected = (1, 3);
        editor.status = Some((i18n::tr("File opened"), false));
        let mut raw = egui::RawInput::default();
        raw.screen_rect = Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(760.0, 300.0)));
        let mut output = ctx.run_ui(raw, |ui| editor.draw_editor(ui));
        assert!(!output.shapes.is_empty());
        for clipped in &output.shapes {
            let rect = clipped.shape.visual_bounding_rect();
            assert!(
                !rect.is_finite()
                    || (rect.left() >= -1.0 && rect.right() <= 761.0 && rect.bottom() <= 301.0),
                "Chord editor overflows: {rect:?}"
            );
        }
        output.textures_delta.clear();
    }

    #[test]
    fn editor_menus_fit_the_window() {
        for kind in [MenuKind::File, MenuKind::Analysis, MenuKind::Settings] {
            let ctx = egui::Context::default();
            install_fonts(&ctx);
            install_style(&ctx);
            let mut editor = two_bar_editor();
            editor.menu = Some(kind);
            editor.menu_anchor = Pos2::new(500.0, 46.0);
            let render_ctx = ctx.clone();
            let mut raw = egui::RawInput::default();
            raw.screen_rect = Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(760.0, 300.0)));
            let mut output = ctx.run_ui(raw, |ui| {
                editor.draw_editor(ui);
                editor.menus(&render_ctx);
            });
            let max_bottom = output
                .shapes
                .iter()
                .filter_map(|clipped| {
                    let rect = clipped.shape.visual_bounding_rect();
                    rect.is_finite().then_some(rect.bottom())
                })
                .fold(0.0f32, f32::max);
            assert!(
                max_bottom <= 301.0,
                "{kind:?} menu is clipped at bottom {max_bottom}"
            );
            output.textures_delta.clear();
        }
    }

    #[test]
    fn analysis_channels_default_to_all_except_drums() {
        let config = Config::default();
        let channels = config.channels();
        assert!(
            channels[..9].iter().all(|enabled| *enabled),
            "channels 1-9 must be enabled"
        );
        assert!(!channels[9], "channel 10 is the drum channel");
        assert!(
            channels[10..].iter().all(|enabled| *enabled),
            "channels 11-16 must be enabled"
        );
    }

    #[test]
    fn grid_stores_chord_changes_only() {
        let meter = MeterMap::new(96, Vec::new());
        let bars = vec![
            BarInfo {
                number: 1,
                start: 0,
                beats: 4,
                beat_ticks: 96,
            },
            BarInfo {
                number: 2,
                start: 384,
                beats: 4,
                beat_ticks: 96,
            },
        ];
        let chords = vec![
            ChordToWrite {
                tick: 0,
                text: "C".to_owned(),
            },
            ChordToWrite {
                tick: 576,
                text: "G".to_owned(),
            },
        ];
        let grid = build_grid(&meter, &bars, &chords);
        assert_eq!(grid[0][0].as_deref(), Some("C"));
        assert_eq!(grid[0][1], None);
        assert_eq!(grid[0][3], None);
        assert_eq!(grid[1][0], None);
        assert_eq!(grid[1][1], None);
        assert_eq!(grid[1][2].as_deref(), Some("G"));
    }

    #[test]
    fn analysis_skips_repeated_chords_in_a_bar() {
        let mut grid = vec![vec![None; 4]];
        let found = vec![
            chord_detect::DetectedChord {
                bar: 1,
                start_beat: 0,
                beats: 2,
                chord: Some("D".to_owned()),
            },
            chord_detect::DetectedChord {
                bar: 1,
                start_beat: 2,
                beats: 2,
                chord: Some("D".to_owned()),
            },
        ];
        place_analysis(&mut grid, &found, true);
        assert_eq!(grid[0][0].as_deref(), Some("D"));
        assert_eq!(grid[0][2], None);
    }

    #[test]
    fn analysis_keeps_real_changes() {
        let mut grid = vec![vec![None; 4]];
        let found = vec![
            chord_detect::DetectedChord {
                bar: 1,
                start_beat: 0,
                beats: 1,
                chord: Some("D".to_owned()),
            },
            chord_detect::DetectedChord {
                bar: 1,
                start_beat: 1,
                beats: 1,
                chord: Some("D".to_owned()),
            },
            chord_detect::DetectedChord {
                bar: 1,
                start_beat: 2,
                beats: 1,
                chord: None,
            },
            chord_detect::DetectedChord {
                bar: 1,
                start_beat: 3,
                beats: 1,
                chord: Some("A".to_owned()),
            },
        ];
        place_analysis(&mut grid, &found, true);
        assert_eq!(grid[0][0].as_deref(), Some("D"));
        assert_eq!(grid[0][1], None);
        assert_eq!(grid[0][2], None);
        assert_eq!(grid[0][3].as_deref(), Some("A"));
    }

    #[test]
    fn format_time_is_stable() {
        assert_eq!(format_time(0), "00:00.000");
        assert_eq!(format_time(61_500_000), "01:01.500");
    }

    fn two_bar_editor() -> ChordEditor {
        let mut editor = ChordEditor::default();
        editor.bars = vec![
            BarInfo {
                number: 1,
                start: 0,
                beats: 4,
                beat_ticks: 96,
            },
            BarInfo {
                number: 2,
                start: 384,
                beats: 4,
                beat_ticks: 96,
            },
        ];
        editor.grid = vec![vec![None; 4], vec![None; 4]];
        editor.selected = (1, 1);
        editor.range_anchor = Some((1, 1));
        editor
    }

    #[test]
    fn selection_transpose_keeps_notes_in_range() {
        let mut editor = two_bar_editor();
        editor.grid[0][1] = Some("C".to_owned());
        editor.grid[1][1] = Some("G".to_owned());
        editor.range_anchor = Some((2, 1));
        editor.apply_transpose(2, true);
        assert_eq!(editor.grid[0][1].as_deref(), Some("D"));
        assert_eq!(editor.grid[1][1].as_deref(), Some("A"));
        assert_eq!(editor.note_transposes, vec![(96, 576, 2)]);
    }

    #[test]
    fn fill_and_clear_operate_on_the_selected_range() {
        let mut editor = two_bar_editor();
        editor.range_anchor = Some((2, 2));
        editor.fill_text = "Am".to_owned();
        editor.apply_fill();
        assert_eq!(editor.grid[0][1].as_deref(), Some("Am"));
        assert!(editor.grid[0][2].is_none());
        assert!(editor.grid[1][2].is_none());

        editor.clear_selection();
        assert!(editor.grid[0][1].is_none());
    }

    #[test]
    fn copy_and_paste_moves_a_range() {
        let mut editor = two_bar_editor();
        editor.grid[0][1] = Some("C".to_owned());
        editor.grid[0][2] = Some("G".to_owned());
        editor.range_anchor = Some((1, 2));
        editor.copy_selection();
        editor.selected = (2, 0);
        editor.range_anchor = Some((2, 0));
        editor.paste_selection();
        assert_eq!(editor.grid[1][0].as_deref(), Some("C"));
        assert_eq!(editor.grid[1][1].as_deref(), Some("G"));
    }

    #[test]
    fn transpose_moves_chords_and_notes_and_undoes() {
        let mut editor = ChordEditor::default();
        editor.grid = vec![vec![Some("C".to_owned()), None, Some("Am".to_owned())]];
        editor.apply_transpose(2, false);
        assert_eq!(editor.grid[0][0].as_deref(), Some("D"));
        assert_eq!(editor.grid[0][2].as_deref(), Some("Bm"));
        assert_eq!(editor.note_transposes, vec![(0, u64::MAX, 2)]);
        editor.undo();
        assert_eq!(editor.grid[0][0].as_deref(), Some("C"));
        assert!(editor.note_transposes.is_empty());
        editor.redo();
        assert_eq!(editor.note_transposes, vec![(0, u64::MAX, 2)]);
        assert_eq!(editor.grid[0][0].as_deref(), Some("D"));
    }

    fn sample_midi() -> Vec<u8> {
        let track: &[u8] = &[
            0x00, 0xFF, 0x51, 0x03, 0x07, 0xA1, 0x20, // 120 BPM
            0x00, 0x90, 0x3C, 0x64, // C4 note on
            0x83, 0x60, 0x80, 0x3C, 0x00, // note off (480 ticks)
            0x00, 0xFF, 0x2F, 0x00, // end of track
        ];
        let mut bytes = b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x00\x60".to_vec();
        bytes.extend_from_slice(b"MTrk");
        bytes.extend_from_slice(&(track.len() as u32).to_be_bytes());
        bytes.extend_from_slice(track);
        bytes
    }

    fn synthetic_ogg() -> Vec<u8> {
        let mut packet = Vec::new();
        packet.push(1);
        packet.extend_from_slice(b"vorbis");
        packet.extend_from_slice(&0u32.to_le_bytes());
        packet.push(2);
        packet.extend_from_slice(&44_100u32.to_le_bytes());
        packet.extend_from_slice(&0i32.to_le_bytes());
        packet.extend_from_slice(&128_000i32.to_le_bytes());
        packet.extend_from_slice(&0i32.to_le_bytes());
        packet.push(0xB8);
        packet.push(1);
        let mut page = b"OggS".to_vec();
        page.push(0);
        page.push(2);
        page.extend_from_slice(&0u64.to_le_bytes());
        page.extend_from_slice(&0u32.to_le_bytes());
        page.extend_from_slice(&0u32.to_le_bytes());
        page.extend_from_slice(&1u32.to_le_bytes());
        page.push(1);
        page.push(packet.len() as u8);
        page.extend_from_slice(&packet);
        page
    }

    fn test_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "dontreecrab-chord-editor-{tag}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// One fixture per supported chord-editor input format.
    fn format_fixtures(dir: &std::path::Path) -> Vec<(&'static str, &'static str, PathBuf)> {
        let midi = sample_midi();
        let mid = dir.join("source.mid");
        std::fs::write(&mid, &midi).unwrap();
        let kar = dir.join("source.kar");
        std::fs::write(&kar, &midi).unwrap();

        let mkc = dir.join("source.mkc");
        karaoke_player::mkc::pack_song(&mid, &mkc, true).unwrap();

        let cbk = dir.join("source.cbk");
        let mut metadata = karaoke_player::cbk::CbkMetadata::default();
        metadata.code = "TEST01".to_owned();
        metadata.title = "Test Song".to_owned();
        metadata.artist = "Artist".to_owned();
        metadata.tempo_key = "C".to_owned();
        metadata.bpm = 120;
        karaoke_player::cbk::pack(
            &cbk,
            &metadata,
            &midi,
            b"Test Song\nArtist\nC\n\nHello\n",
            &[0xFF, 0xFF],
        )
        .unwrap();

        let ogg = dir.join("audio.ogg");
        std::fs::write(&ogg, synthetic_ogg()).unwrap();
        let mkg = dir.join("source.mkg");
        karaoke_player::mkg::pack_song(
            &mid,
            &ogg,
            &mkg,
            None,
            true,
            &karaoke_player::LoadOptions::default(),
        )
        .unwrap();
        let gtmid = dir.join("source.gtmid");
        karaoke_player::gtmid::pack_song_slots(
            &mid,
            &[Some(ogg.clone()), None, None],
            &gtmid,
            true,
            &karaoke_player::LoadOptions::default(),
        )
        .unwrap();

        vec![
            ("mid", "mid", mid),
            ("kar", "kar", kar),
            ("mkc", "mkc", mkc),
            ("cbk", "cbk", cbk),
            ("mkg", "mkg", mkg),
            ("gtmid", "gtmid", gtmid),
        ]
    }

    #[test]
    fn editor_reads_midi_kar_and_every_container_format() {
        let dir = test_dir("read");
        for (label, _extension, path) in format_fixtures(&dir) {
            let opened = read_opened_song(&path)
                .unwrap_or_else(|error| panic!("{label}: open failed: {error}"));
            assert!(
                opened.song.events.iter().any(|event| matches!(
                    event.kind,
                    karaoke_player::model::EventKind::NoteOn { .. }
                )),
                "{label}: no notes parsed"
            );
            assert!(!opened.bars.is_empty(), "{label}: no bars");
            assert_eq!(opened.grid.len(), opened.bars.len(), "{label}: grid");
            if label == "mkg" {
                assert_eq!(
                    opened.song.format,
                    karaoke_player::model::SourceFormat::Mkg,
                    "MKG keeps its container format for Live playback"
                );
            } else if label == "gtmid" {
                assert_eq!(
                    opened.song.format,
                    karaoke_player::model::SourceFormat::Gtmid,
                    "GTMID keeps its container format for Live playback"
                );
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn editor_reads_live_audio_from_mkg_and_gtmid_only() {
        let dir = test_dir("live-audio");
        for (label, _extension, path) in format_fixtures(&dir) {
            match label {
                "mkg" => match read_editor_audio(&path).unwrap() {
                    Some(EditorAudio::Mkg { bytes, replaced }) => {
                        assert!(!bytes.is_empty(), "MKG audio empty");
                        assert_eq!(replaced & (1 << 9), 0, "drum channel is never replaced");
                    }
                    _ => panic!("MKG did not produce MKG audio"),
                },
                "gtmid" => match read_editor_audio(&path).unwrap() {
                    Some(EditorAudio::Gtmid { tracks }) => {
                        assert_eq!(
                            tracks.iter().filter(|track| track.is_some()).count(),
                            1,
                            "GTMID should attach its single packed layer"
                        );
                    }
                    _ => panic!("GTMID did not produce GTMID audio"),
                },
                _ => assert!(
                    read_editor_audio(&path).unwrap().is_none(),
                    "{label} must not attach container audio"
                ),
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn config_defaults_follow_player_and_live_mode() {
        let config = Config::default();
        assert!(config.follow_player_soundfont);
        assert!(config.live_mode);
        let round_trip: Config =
            serde_json::from_str(&serde_json::to_string(&config).unwrap()).unwrap();
        assert!(round_trip.follow_player_soundfont);
        assert!(round_trip.live_mode);
    }

    #[test]
    fn soundfont_follow_prefers_the_player_over_a_stale_override() {
        let dir = test_dir("soundfont");
        let player = dir.join("bundled.sf2");
        let custom = dir.join("custom.sf2");
        std::fs::write(&player, b"x").unwrap();
        std::fs::write(&custom, b"x").unwrap();
        assert_eq!(
            resolve_soundfont_path(true, Some(&custom), Some(player.clone())),
            Some(player.clone())
        );
        assert_eq!(
            resolve_soundfont_path(false, Some(&custom), Some(player)),
            Some(custom)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn editor_saves_chords_into_every_source_format() {
        let dir = test_dir("save");
        let original_midi = sample_midi();
        for (label, extension, source) in format_fixtures(&dir) {
            let opened = read_opened_song(&source).unwrap();
            let mut editor = ChordEditor::default();
            editor.sound_font = None;
            editor.config.event_kind = ChordEventKind::Text;
            editor.path = Some(source.clone());
            editor.song = Some(opened.song);
            editor.meter = opened.meter;
            editor.bars = opened.bars;
            editor.grid = opened.grid;
            editor.grid[0][0] = Some("Am".to_owned());

            let target = dir.join(format!("{label} - chords.{extension}"));
            assert!(
                editor.perform_save(target.clone()),
                "{label}: save failed: {:?}",
                editor.status
            );
            assert_eq!(editor.path.as_deref(), Some(target.as_path()));
            assert_eq!(
                chord_write::read_chords(&target).unwrap(),
                vec![ChordToWrite {
                    tick: 0,
                    text: "Am".to_owned(),
                }],
                "{label}: saved chords"
            );
            assert_eq!(
                chord_write::read_midi_bytes(&source).unwrap(),
                original_midi,
                "{label}: source file was modified"
            );

            match label {
                "mkc" => {
                    let before = karaoke_player::mkc::read_package(&source).unwrap();
                    let after = karaoke_player::mkc::read_package(&target).unwrap();
                    assert_eq!(
                        serde_json::to_value(before.manifest().unwrap()).unwrap(),
                        serde_json::to_value(after.manifest().unwrap()).unwrap(),
                        "{label}: manifest"
                    );
                    assert_eq!(
                        before.entries.get("lyrics.json"),
                        after.entries.get("lyrics.json"),
                        "{label}: lyrics"
                    );
                }
                "cbk" => {
                    let before = karaoke_player::cbk::unpack(&source).unwrap();
                    let after = karaoke_player::cbk::unpack(&target).unwrap();
                    assert_eq!(before.metadata, after.metadata, "{label}: metadata");
                    assert_eq!(before.lyr, after.lyr, "{label}: lyr");
                    assert_eq!(before.cur, after.cur, "{label}: cur");
                }
                "mkg" => {
                    let before = karaoke_player::mkg::read_package(&source).unwrap();
                    let after = karaoke_player::mkg::read_package(&target).unwrap();
                    assert_eq!(
                        before.manifest().unwrap(),
                        after.manifest().unwrap(),
                        "{label}: manifest"
                    );
                    assert_eq!(
                        before.audio().unwrap(),
                        after.audio().unwrap(),
                        "{label}: audio"
                    );
                }
                "gtmid" => {
                    let before = karaoke_player::gtmid::read_package(&source).unwrap();
                    let after = karaoke_player::gtmid::read_package(&target).unwrap();
                    assert_eq!(
                        before.manifest().unwrap(),
                        after.manifest().unwrap(),
                        "{label}: manifest"
                    );
                    let before_slots = before.audio_slots().unwrap();
                    let after_slots = after.audio_slots().unwrap();
                    assert_eq!(before_slots.len(), after_slots.len(), "{label}: slots");
                    for (before, after) in before_slots.iter().zip(after_slots.iter()) {
                        assert_eq!(before.1, after.1, "{label}: audio bytes");
                    }
                }
                _ => {}
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_extension_keeps_the_container_format() {
        for extension in ["mkc", "cbk", "mkg", "gtmid"] {
            let source = PathBuf::from(format!("song.{extension}"));
            let mut target = PathBuf::from("out/chords.mid");
            ensure_save_extension(&source, &mut target);
            assert_eq!(
                target.extension().and_then(|value| value.to_str()),
                Some(extension)
            );
            assert_eq!(
                target.file_stem().and_then(|value| value.to_str()),
                Some("chords")
            );

            let mut bare = PathBuf::from("out/chords");
            ensure_save_extension(&source, &mut bare);
            assert_eq!(
                bare.extension().and_then(|value| value.to_str()),
                Some(extension)
            );
        }

        let mut target = PathBuf::from("out/chords");
        ensure_save_extension(std::path::Path::new("song.mid"), &mut target);
        assert_eq!(
            target.extension().and_then(|value| value.to_str()),
            Some("mid")
        );
        let mut target = PathBuf::from("out/chords.mid");
        ensure_save_extension(std::path::Path::new("song.kar"), &mut target);
        assert_eq!(
            target.extension().and_then(|value| value.to_str()),
            Some("mid")
        );
    }
}
