//! Read and write chord symbols stored in MIDI `Text` / `Marker` meta events.
//!
//! The chord editor does not rebuild the MIDI file: every event that is not a
//! chord symbol is preserved byte-for-byte through the `midly` model. Only
//! recognised chord events of the requested kinds are removed, and the new
//! chord timeline is inserted into the track that already carried chords (or
//! the first note track when the file has none yet).

use std::path::Path;

use anyhow::{Context, Result, bail};
use midly::num::u28;
use midly::{MetaMessage, Smf, TrackEvent, TrackEventKind};

use crate::chords::is_chord_symbol;
use crate::text::{EncodingChoice, decode};

/// Which meta events carry the chord timeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChordEventKind {
    #[default]
    Text,
    Marker,
    Both,
}

impl ChordEventKind {
    fn wants_text(self) -> bool {
        matches!(self, Self::Text | Self::Both)
    }

    fn wants_marker(self) -> bool {
        matches!(self, Self::Marker | Self::Both)
    }

    fn matches(self, found: EventKind) -> bool {
        match found {
            EventKind::Text => self.wants_text(),
            EventKind::Marker => self.wants_marker(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EventKind {
    Text,
    Marker,
}

/// One chord at an absolute MIDI tick.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChordToWrite {
    pub tick: u64,
    pub text: String,
}

/// Name of the dedicated track that carries the chord timeline. The editor
/// finds this name on later saves so it replaces the track instead of adding
/// duplicate copies.
pub const CHORD_TRACK_NAME: &str = "Chords made with DontreeCrab Chord Editor";

/// Replace the chord timeline in `source` and write it to `target`.
pub fn write_chords(
    source: &Path,
    target: &Path,
    chords: &[ChordToWrite],
    kind: ChordEventKind,
    overwrite: bool,
) -> Result<()> {
    guard_target(source, target, overwrite)?;
    let bytes = std::fs::read(source).with_context(|| format!("reading {}", source.display()))?;
    let rewritten = write_bytes(&bytes, Some(chords), kind)?;
    crate::midi_write::write_atomic(target, &rewritten)
}

/// Remove chord events in `source` and write the result to `target`.
pub fn clear_chords(
    source: &Path,
    target: &Path,
    kind: ChordEventKind,
    overwrite: bool,
) -> Result<()> {
    guard_target(source, target, overwrite)?;
    let bytes = std::fs::read(source).with_context(|| format!("reading {}", source.display()))?;
    let rewritten = write_bytes(&bytes, None, kind)?;
    crate::midi_write::write_atomic(target, &rewritten)
}

fn guard_target(source: &Path, target: &Path, overwrite: bool) -> Result<()> {
    if target.exists() && target != source && !overwrite {
        bail!("{} already exists", target.display());
    }
    Ok(())
}

fn write_bytes(
    bytes: &[u8],
    chords: Option<&[ChordToWrite]>,
    kind: ChordEventKind,
) -> Result<Vec<u8>> {
    let repaired = crate::midi::repair_altered_header(bytes);
    let bytes = repaired.as_deref().unwrap_or(bytes);
    let smf = Smf::parse(bytes).context("parsing the MIDI file for chord editing")?;
    let Smf { mut header, tracks } = smf;
    if tracks.is_empty() {
        bail!("the MIDI file has no tracks");
    }

    // Keep the name and symbols alive while the temporary events borrow them.
    let name = CHORD_TRACK_NAME.as_bytes().to_vec();
    let mut store: Vec<Vec<u8>> = Vec::new();
    if let Some(chords) = chords {
        for chord in chords {
            store.push(chord.text.as_bytes().to_vec());
        }
    }

    let mut absolute: Vec<Vec<(u64, TrackEvent<'_>)>> = Vec::with_capacity(tracks.len() + 1);
    for track in tracks {
        // Our own chord track is rebuilt from scratch on every save, so it is
        // replaced instead of accumulating another copy.
        if is_chord_track(&track) {
            continue;
        }
        let mut events = Vec::with_capacity(track.len() + 8);
        let mut tick = 0u64;
        for event in track {
            tick += u64::from(event.delta.as_int());
            let remove = chord_kind(&event.kind).is_some_and(|found| kind.matches(found));
            if remove {
                continue;
            }
            events.push((tick, event));
        }
        events.sort_by_key(|(tick, _)| *tick);
        absolute.push(events);
    }

    if let Some(chords) = chords
        && !chords.is_empty()
    {
        let mut events: Vec<(u64, TrackEvent<'_>)> = Vec::with_capacity(chords.len() * 2 + 2);
        events.push((
            0,
            TrackEvent {
                delta: u28::new(0),
                kind: TrackEventKind::Meta(MetaMessage::TrackName(&name)),
            },
        ));
        let mut last_tick = 0u64;
        for (slot, chord) in chords.iter().enumerate() {
            last_tick = last_tick.max(chord.tick);
            let symbol = &store[slot];
            if kind.wants_text() {
                events.push((
                    chord.tick,
                    TrackEvent {
                        delta: u28::new(0),
                        kind: TrackEventKind::Meta(MetaMessage::Text(symbol)),
                    },
                ));
            }
            if kind.wants_marker() {
                events.push((
                    chord.tick,
                    TrackEvent {
                        delta: u28::new(0),
                        kind: TrackEventKind::Meta(MetaMessage::Marker(symbol)),
                    },
                ));
            }
        }
        events.sort_by_key(|(tick, _)| *tick);
        events.push((
            last_tick,
            TrackEvent {
                delta: u28::new(0),
                kind: TrackEventKind::Meta(MetaMessage::EndOfTrack),
            },
        ));
        absolute.push(events);
        if header.format == midly::Format::SingleTrack {
            header.format = midly::Format::Parallel;
        }
    }

    if absolute.is_empty() {
        bail!("the MIDI file has no tracks left");
    }

    let mut rewritten = Smf {
        header,
        tracks: Vec::with_capacity(absolute.len()),
    };
    for events in absolute {
        let mut track = Vec::with_capacity(events.len());
        let mut previous = 0u64;
        for (tick, mut event) in events {
            let delta = tick.saturating_sub(previous).min(u64::from(u32::MAX)) as u32;
            event.delta = u28::new(delta.min(0x0FFF_FFFF));
            previous = tick;
            track.push(event);
        }
        rewritten.tracks.push(track);
    }

    let mut out = Vec::new();
    rewritten
        .write_std(&mut out)
        .context("writing the chord-edited MIDI file")?;
    Ok(out)
}

/// Is this the dedicated chord track written by the editor?
fn is_chord_track(track: &[TrackEvent<'_>]) -> bool {
    let mut tick = 0u64;
    for event in track {
        tick += u64::from(event.delta.as_int());
        if let TrackEventKind::Meta(MetaMessage::TrackName(name)) = event.kind {
            return tick == 0 && name == CHORD_TRACK_NAME.as_bytes();
        }
    }
    false
}

fn chord_kind(kind: &TrackEventKind<'_>) -> Option<EventKind> {
    let (raw, found) = match kind {
        TrackEventKind::Meta(MetaMessage::Text(raw)) => (*raw, EventKind::Text),
        TrackEventKind::Meta(MetaMessage::Marker(raw)) => (*raw, EventKind::Marker),
        _ => return None,
    };
    let text = decode(raw, EncodingChoice::Auto);
    is_chord_symbol(&text).then_some(found)
}

/// Every chord event in a MIDI file, used to seed the editor grid.
pub fn read_chords(path: &Path) -> Result<Vec<ChordToWrite>> {
    let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    let repaired = crate::midi::repair_altered_header(&bytes);
    let bytes = repaired.as_deref().unwrap_or(&bytes);
    let smf = Smf::parse(bytes).context("parsing the MIDI file for chords")?;

    // If the editor wrote a dedicated chord track, that is the authoritative
    // timeline; other chord events in the file may be stale copies.
    let chord_track = smf.tracks.iter().position(|track| is_chord_track(track));
    let mut chords = Vec::new();
    for (index, track) in smf.tracks.iter().enumerate() {
        if chord_track.is_some_and(|only| only != index) {
            continue;
        }
        let mut tick = 0u64;
        for event in track {
            tick += u64::from(event.delta.as_int());
            if chord_kind(&event.kind).is_some() {
                let raw = match &event.kind {
                    TrackEventKind::Meta(MetaMessage::Text(raw))
                    | TrackEventKind::Meta(MetaMessage::Marker(raw)) => *raw,
                    _ => continue,
                };
                chords.push(ChordToWrite {
                    tick,
                    text: decode(raw, EncodingChoice::Auto).trim().to_owned(),
                });
            }
        }
    }
    chords.sort_by_key(|chord| chord.tick);
    chords.dedup_by(|next, current| next.tick == current.tick);
    Ok(chords)
}

#[cfg(test)]
mod tests {
    use super::*;
    use midly::{Format, Header, MidiMessage, Timing};
    use std::path::PathBuf;

    fn build_file() -> Vec<u8> {
        let header = Header::new(Format::Parallel, Timing::Metrical(96.into()));
        let mut tracks = Vec::new();

        let mut conductor = Vec::new();
        conductor.push(TrackEvent {
            delta: u28::new(0),
            kind: TrackEventKind::Meta(MetaMessage::Tempo(500_000.into())),
        });
        conductor.push(TrackEvent {
            delta: u28::new(0),
            kind: TrackEventKind::Meta(MetaMessage::EndOfTrack),
        });
        tracks.push(conductor);

        let mut song = Vec::new();
        song.push(TrackEvent {
            delta: u28::new(0),
            kind: TrackEventKind::Meta(MetaMessage::Text(b"C")),
        });
        song.push(TrackEvent {
            delta: u28::new(0),
            kind: TrackEventKind::Meta(MetaMessage::Marker(b"C")),
        });
        song.push(TrackEvent {
            delta: u28::new(0),
            kind: TrackEventKind::Midi {
                channel: 0.into(),
                message: MidiMessage::NoteOn {
                    key: 60.into(),
                    vel: 100.into(),
                },
            },
        });
        song.push(TrackEvent {
            delta: u28::new(96),
            kind: TrackEventKind::Meta(MetaMessage::Text("La".as_bytes())),
        });
        song.push(TrackEvent {
            delta: u28::new(0),
            kind: TrackEventKind::Midi {
                channel: 0.into(),
                message: MidiMessage::NoteOff {
                    key: 60.into(),
                    vel: 0.into(),
                },
            },
        });
        song.push(TrackEvent {
            delta: u28::new(288),
            kind: TrackEventKind::Meta(MetaMessage::Text(b"G")),
        });
        song.push(TrackEvent {
            delta: u28::new(0),
            kind: TrackEventKind::Meta(MetaMessage::Marker(b"G")),
        });
        song.push(TrackEvent {
            delta: u28::new(0),
            kind: TrackEventKind::Meta(MetaMessage::EndOfTrack),
        });
        tracks.push(song);

        let smf = Smf { header, tracks };
        let mut bytes = Vec::new();
        smf.write_std(&mut bytes).unwrap();
        bytes
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "chord-write-{tag}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn texts(bytes: &[u8]) -> Vec<(u64, String)> {
        let smf = Smf::parse(bytes).unwrap();
        let mut out = Vec::new();
        for track in &smf.tracks {
            let mut tick = 0u64;
            for event in track {
                tick += u64::from(event.delta.as_int());
                if let TrackEventKind::Meta(MetaMessage::Text(raw)) = &event.kind {
                    let text = std::str::from_utf8(raw).unwrap_or("").to_owned();
                    out.push((tick, text));
                }
            }
        }
        out.sort();
        out
    }

    fn markers(bytes: &[u8]) -> Vec<(u64, String)> {
        let smf = Smf::parse(bytes).unwrap();
        let mut out = Vec::new();
        for track in &smf.tracks {
            let mut tick = 0u64;
            for event in track {
                tick += u64::from(event.delta.as_int());
                if let TrackEventKind::Meta(MetaMessage::Marker(raw)) = &event.kind {
                    let text = std::str::from_utf8(raw).unwrap_or("").to_owned();
                    out.push((tick, text));
                }
            }
        }
        out.sort();
        out
    }

    fn track_names(bytes: &[u8]) -> Vec<String> {
        let smf = Smf::parse(bytes).unwrap();
        let mut out = Vec::new();
        for track in &smf.tracks {
            for event in track {
                if let TrackEventKind::Meta(MetaMessage::TrackName(name)) = &event.kind {
                    out.push(String::from_utf8_lossy(name).into_owned());
                }
            }
        }
        out
    }

    fn note_count(bytes: &[u8]) -> usize {
        let smf = Smf::parse(bytes).unwrap();
        smf.tracks
            .iter()
            .flatten()
            .filter(|event| matches!(event.kind, TrackEventKind::Midi { .. }))
            .count()
    }

    #[test]
    fn text_write_replaces_text_chords_and_keeps_everything_else() {
        let dir = temp_dir("text");
        let source = dir.join("source.mid");
        let target = dir.join("target.mid");
        std::fs::write(&source, build_file()).unwrap();

        write_chords(
            &source,
            &target,
            &[
                ChordToWrite {
                    tick: 0,
                    text: "Am".to_owned(),
                },
                ChordToWrite {
                    tick: 96,
                    text: "F".to_owned(),
                },
            ],
            ChordEventKind::Text,
            true,
        )
        .unwrap();

        let bytes = std::fs::read(&target).unwrap();
        let chords = texts(&bytes);
        assert!(chords.contains(&(0, "Am".to_owned())));
        assert!(chords.contains(&(96, "F".to_owned())));
        assert!(!chords.iter().any(|(_, text)| text == "C"));
        assert!(!chords.iter().any(|(_, text)| text == "G"));
        // Lyrics survive untouched.
        assert!(chords.contains(&(96, "La".to_owned())));
        // Markers are not touched when writing Text only.
        let found = markers(&bytes);
        assert!(found.contains(&(0, "C".to_owned())));
        assert!(found.contains(&(384, "G".to_owned())));
        assert_eq!(note_count(&bytes), 2);
        let round_trip = read_chords(&target).unwrap();
        // The dedicated chord track is authoritative; the old marker copies in
        // the source track are not part of the editor's timeline.
        assert_eq!(round_trip.len(), 2);
        assert!(
            round_trip
                .iter()
                .any(|chord| chord.tick == 0 && chord.text == "Am")
        );
        assert!(
            round_trip
                .iter()
                .any(|chord| chord.tick == 96 && chord.text == "F")
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn both_write_clears_old_text_and_marker_chords() {
        let dir = temp_dir("both");
        let source = dir.join("source.mid");
        std::fs::write(&source, build_file()).unwrap();

        write_chords(
            &source,
            &source,
            &[ChordToWrite {
                tick: 192,
                text: "Dmaj7".to_owned(),
            }],
            ChordEventKind::Both,
            true,
        )
        .unwrap();

        let bytes = std::fs::read(&source).unwrap();
        let found = markers(&bytes);
        assert_eq!(found, vec![(192, "Dmaj7".to_owned())]);
        let chords = texts(&bytes);
        assert!(chords.contains(&(192, "Dmaj7".to_owned())));
        assert!(chords.contains(&(96, "La".to_owned())));
        assert!(!chords.iter().any(|(_, text)| text == "C" || text == "G"));
        assert_eq!(read_chords(&source).unwrap().len(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn clear_text_keeps_marker_chords_and_lyrics() {
        let dir = temp_dir("clear");
        let source = dir.join("source.mid");
        std::fs::write(&source, build_file()).unwrap();

        clear_chords(&source, &source, ChordEventKind::Text, true).unwrap();

        let bytes = std::fs::read(&source).unwrap();
        let chords = texts(&bytes);
        assert!(!chords.iter().any(|(_, text)| text == "C" || text == "G"));
        assert!(chords.contains(&(96, "La".to_owned())));
        assert_eq!(markers(&bytes).len(), 2);
        assert_eq!(note_count(&bytes), 2);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn single_track_files_become_format_one() {
        let dir = temp_dir("fmt0");
        let source = dir.join("source.mid");
        let header = Header::new(Format::SingleTrack, Timing::Metrical(96.into()));
        let song = vec![
            TrackEvent {
                delta: u28::new(0),
                kind: TrackEventKind::Meta(MetaMessage::Tempo(500_000.into())),
            },
            TrackEvent {
                delta: u28::new(0),
                kind: TrackEventKind::Meta(MetaMessage::Text(b"C")),
            },
            TrackEvent {
                delta: u28::new(0),
                kind: TrackEventKind::Meta(MetaMessage::EndOfTrack),
            },
        ];
        let smf = Smf {
            header,
            tracks: vec![song],
        };
        let mut bytes = Vec::new();
        smf.write_std(&mut bytes).unwrap();
        std::fs::write(&source, bytes).unwrap();

        write_chords(
            &source,
            &source,
            &[ChordToWrite {
                tick: 0,
                text: "D".to_owned(),
            }],
            ChordEventKind::Text,
            true,
        )
        .unwrap();
        let out = std::fs::read(&source).unwrap();
        let smf = Smf::parse(&out).unwrap();
        assert_eq!(smf.header.format, Format::Parallel);
        assert_eq!(smf.tracks.len(), 2);
        assert!(smf.tracks.iter().any(|track| is_chord_track(track)));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn writes_one_named_chord_track() {
        let dir = temp_dir("named");
        let source = dir.join("source.mid");
        std::fs::write(&source, build_file()).unwrap();
        let chords = [ChordToWrite {
            tick: 0,
            text: "C".to_owned(),
        }];
        // Two saves must replace the track, not append another one.
        write_chords(&source, &source, &chords, ChordEventKind::Text, true).unwrap();
        write_chords(&source, &source, &chords, ChordEventKind::Text, true).unwrap();

        let bytes = std::fs::read(&source).unwrap();
        let names = track_names(&bytes);
        assert_eq!(
            names
                .iter()
                .filter(|name| name.as_str() == CHORD_TRACK_NAME)
                .count(),
            1
        );
        let smf = Smf::parse(&bytes).unwrap();
        assert!(smf.tracks.iter().any(|track| is_chord_track(track)));
        assert_eq!(
            texts(&bytes).iter().filter(|(_, text)| text == "C").count(),
            1
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn overwrite_guard_only_blocks_other_targets() {
        let dir = temp_dir("guard");
        let source = dir.join("source.mid");
        let target = dir.join("target.mid");
        std::fs::write(&source, build_file()).unwrap();
        std::fs::write(&target, b"not midi").unwrap();

        assert!(write_chords(&source, &target, &[], ChordEventKind::Text, false).is_err());
        // Overwriting the source itself is always allowed.
        assert!(write_chords(&source, &source, &[], ChordEventKind::Text, false).is_ok());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
