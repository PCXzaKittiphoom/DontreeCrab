//! Core library for reading MIDI karaoke songs.
//!
//! The karaoke container formats are:
//!
//! * [`SourceFormat::Kar`] - a Standard MIDI File (`.kar`) where the lyric
//!   syllables are stored as `Lyric` (0x05) meta events.
//! * [`SourceFormat::Ncn`] - Nick Karaoke's three-file layout
//!   (`.mid` + `.lyr` + `.cur`).
//! * [`SourceFormat::Cbk`] - a CarbonKaraoke Bundle (`.cbk`) that embeds the
//!   same NCN trio in one compressed file.
//! * [`SourceFormat::Kmid`] - a plain `.mid` with an embedded `LyrHdr`
//!   Base64/zlib XML lyric document.
//! * [`SourceFormat::Mkg`] - a Midi Karaoke OGG package: a Standard MIDI File
//!   plus one full-mix Ogg Vorbis track that replaces selected MIDI channels.
//!
//! [`SourceFormat::Midi`] covers an ordinary MIDI file that carries none of
//! those markers; it still plays, but the UI labels it `MIDI Common`.
//!
//! All are normalised into the same [`Song`] model so the playback and UI
//! layers never need to know which format a song came from.

pub mod audio;
pub mod cbk;
pub mod channel_preset;
pub mod chord_detect;
pub mod chord_write;
pub mod chords;
pub mod gtmid;
pub mod i18n;
pub mod kar;
pub mod kmid;
pub mod library;
pub mod loader;
pub mod lyrics;
pub mod meter;
pub mod midi;
pub mod midi_write;
pub mod mkc;
pub mod mkg;
pub mod mkp;
pub mod model;
pub mod mp3;
pub mod mp4;
pub mod native_dialog;
pub mod ncn;
pub mod playlist;
#[cfg(windows)]
pub mod plugin_scan;
pub mod rhythm;
pub mod script;
pub mod settings;
pub mod soundfont;
pub mod tempo;
pub mod text;

pub use chords::{ChordBox, ChordEvent, ChordSheet};
pub use loader::{LoadOptions, load};
pub use model::{EventKind, LyricLine, MetaTextKind, Song, SourceFormat, Syllable, TimedEvent};
