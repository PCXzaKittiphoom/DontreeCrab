//! Rhythms: drum patterns read from MIDI files, used to replace a song's
//! channel-10 drums while the Rhythms mode is on.
//!
//! A rhythm file is an ordinary Standard MIDI File in 4/4 with two fixed
//! drum bars on channel 10:
//!
//! * **Bar 1** (ticks `0 .. 4×PPQN`) is the fill-in pattern (`Fill In`).
//! * **Bar 2** (ticks `4×PPQN .. 8×PPQN`) is the main groove (`Main`).
//!
//! Marker meta events and marker names (`Main A`, `Fill In AA`, …) are not
//! used; only the channel-10 drum notes in those two bars matter.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::midi;
use crate::model::{EventKind, Song, TimeSignatureChange};
use crate::text::EncodingChoice;

/// One drum hit inside a bar-long pattern.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RhythmHit {
    /// Offset from the start of the bar as a fraction of the bar (0.0..1.0).
    pub offset: f64,
    /// GM percussion key (channel 10 note number).
    pub key: u8,
    pub velocity: u8,
    /// Note length as a fraction of the bar (clamped to the bar end).
    pub duration: f64,
}

/// One fixed bar of drum hits (bar 1 = Fill In, bar 2 = Main).
#[derive(Debug, Clone, Default)]
pub struct RhythmPattern {
    pub hits: Vec<RhythmHit>,
}

/// A parsed rhythm file.
#[derive(Debug, Clone)]
pub struct Rhythm {
    pub path: PathBuf,
    /// Display name (the file stem).
    pub name: String,
    /// Tempo written in the rhythm file, shown for information only.
    pub bpm: f64,
    /// Bar 2: main loop pattern.
    pub main: RhythmPattern,
    /// Bar 1: fill-in pattern.
    pub fill: RhythmPattern,
}

/// Whether a set of MIDI time signatures stays in 4/4 for the whole song.
/// An empty list means the file never changes the default 4/4.
pub fn is_four_four(time_signatures: &[TimeSignatureChange]) -> bool {
    time_signatures
        .iter()
        .all(|change| change.numerator == 4 && change.denominator == 4)
}

/// Whether `song` can run under the Rhythms mode: MIDI-based (not decoded
/// MP3/MP4 audio) and 4/4 throughout.
pub fn song_supports_rhythm(song: &Song) -> bool {
    !song.format.is_decoded_audio() && is_four_four(&song.time_signatures)
}

/// Folder holding `rhythms/*.mid`.
///
/// Release builds ship the folder next to the executable; a debug build also
/// checks the workspace root so running from `target/debug` finds it.
pub fn rhythms_dir() -> PathBuf {
    if let Ok(exe) = std::env::current_exe()
        && let Some(parent) = exe.parent()
    {
        let next_to_exe = parent.join("rhythms");
        if next_to_exe.is_dir() {
            return next_to_exe;
        }
    }
    #[cfg(debug_assertions)]
    if let Some(root) = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
    {
        let workspace = root.join("rhythms");
        if workspace.is_dir() {
            return workspace;
        }
    }
    let cwd = PathBuf::from("rhythms");
    if cwd.is_dir() {
        return cwd;
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(parent) = exe.parent()
    {
        return parent.join("rhythms");
    }
    cwd
}

/// Sorted `.mid` / `.midi` files in `dir` (non-recursive).
pub fn rhythm_files(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_file())
        .filter(|path| {
            path.extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| {
                    ext.eq_ignore_ascii_case("mid") || ext.eq_ignore_ascii_case("midi")
                })
        })
        .collect();
    files.sort_by_key(|path| {
        path.file_name()
            .map(|name| name.to_string_lossy().to_lowercase())
            .unwrap_or_default()
    });
    files
}

/// Read and parse one rhythm MIDI file. Bar 1 is the fill, bar 2 is Main.
pub fn load_rhythm(path: &Path) -> Result<Rhythm> {
    let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    let doc = midi::parse(&bytes, EncodingChoice::Auto)
        .with_context(|| format!("parsing rhythm {}", path.display()))?;

    if !is_four_four(&doc.time_signatures) {
        bail!("{} is not 4/4; rhythms must be 4/4", path.display());
    }
    let bar_ticks = u64::from(doc.ticks_per_quarter.max(1)) * 4;

    // Match every drum NoteOn with its next NoteOff on the same key.
    let mut offs: HashMap<u8, VecDeque<u64>> = HashMap::new();
    let mut ons: Vec<(u64, u8, u8)> = Vec::new();
    for event in &doc.events {
        match event.kind {
            EventKind::NoteOff {
                channel: 9, key, ..
            } => {
                offs.entry(key).or_default().push_back(event.tick);
            }
            EventKind::NoteOn {
                channel: 9,
                key,
                velocity,
            } if velocity > 0 => ons.push((event.tick, key, velocity)),
            _ => {}
        }
    }

    let mut drum_notes: Vec<(u64, u64, u8, u8)> = Vec::new();
    for (tick, key, velocity) in ons {
        let queue = offs.entry(key).or_default();
        while queue.front().is_some_and(|off| *off < tick) {
            queue.pop_front();
        }
        let end = queue.pop_front().unwrap_or(tick + bar_ticks);
        drum_notes.push((tick, end.max(tick), key, velocity));
    }

    let fill = extract_bar(path, 0, "Fill In", bar_ticks, &drum_notes)?;
    let main = extract_bar(path, 1, "Main", bar_ticks, &drum_notes)?;

    let name = path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string());
    Ok(Rhythm {
        path: path.to_path_buf(),
        name,
        bpm: doc.bpm(),
        main,
        fill,
    })
}

fn extract_bar(
    path: &Path,
    bar_index: u64,
    label: &str,
    bar_ticks: u64,
    drum_notes: &[(u64, u64, u8, u8)],
) -> Result<RhythmPattern> {
    let start_tick = bar_index.saturating_mul(bar_ticks);
    let end_tick = start_tick.saturating_add(bar_ticks);
    let mut hits: Vec<RhythmHit> = drum_notes
        .iter()
        .filter(|(tick, _, _, _)| *tick >= start_tick && *tick < end_tick)
        .map(|(tick, off, key, velocity)| {
            let offset = (tick - start_tick) as f64 / bar_ticks as f64;
            let length = off.saturating_sub(*tick).min(end_tick - *tick);
            RhythmHit {
                offset: offset.clamp(0.0, 1.0),
                key: *key,
                velocity: *velocity,
                duration: (length as f64 / bar_ticks as f64).clamp(0.0, 1.0 - offset),
            }
        })
        .collect();
    if hits.is_empty() {
        bail!(
            "{}: bar {} ({}) has no channel-10 drum notes",
            path.display(),
            bar_index + 1,
            label
        );
    }
    hits.sort_by(|a, b| {
        a.offset
            .total_cmp(&b.offset)
            .then_with(|| a.key.cmp(&b.key))
    });
    Ok(RhythmPattern { hits })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn var_len(mut value: u32, out: &mut Vec<u8>) {
        let mut bytes = vec![(value & 0x7F) as u8];
        value >>= 7;
        while value > 0 {
            bytes.push(((value & 0x7F) as u8) | 0x80);
            value >>= 7;
        }
        bytes.reverse();
        out.extend(bytes);
    }

    fn track(events: &[(u32, Vec<u8>)]) -> Vec<u8> {
        let mut ordered: Vec<(u32, &Vec<u8>)> =
            events.iter().map(|(tick, bytes)| (*tick, bytes)).collect();
        ordered.sort_by_key(|(tick, _)| *tick);
        let mut body = Vec::new();
        let mut last = 0u32;
        for (tick, bytes) in ordered {
            var_len(tick.saturating_sub(last), &mut body);
            last = tick;
            body.extend_from_slice(bytes);
        }
        // End of track.
        body.extend_from_slice(&[0x00, 0xFF, 0x2F, 0x00]);
        let mut out = b"MTrk".to_vec();
        out.extend_from_slice(&(body.len() as u32).to_be_bytes());
        out.extend(body);
        out
    }

    fn smf(tracks: &[Vec<u8>], division: u16) -> Vec<u8> {
        let mut out = b"MThd".to_vec();
        out.extend_from_slice(&6u32.to_be_bytes());
        out.extend_from_slice(&1u16.to_be_bytes());
        out.extend_from_slice(&(tracks.len() as u16).to_be_bytes());
        out.extend_from_slice(&division.to_be_bytes());
        for track in tracks {
            out.extend_from_slice(track);
        }
        out
    }

    fn meta_text(kind: u8, text: &str) -> Vec<u8> {
        let mut out = vec![0xFF, kind];
        var_len(text.len() as u32, &mut out);
        out.extend_from_slice(text.as_bytes());
        out
    }

    fn note_on(channel: u8, key: u8, vel: u8) -> Vec<u8> {
        vec![0x90 | channel, key, vel]
    }

    fn note_off(channel: u8, key: u8) -> Vec<u8> {
        vec![0x80 | channel, key, 0]
    }

    fn sample_rhythm() -> Vec<u8> {
        // 96 ppq, 4/4 -> 384 ticks per bar. Bar 1 = Fill, bar 2 = Main.
        // Markers with misleading names are present only to prove they are
        // ignored.
        let conductor = track(&[
            (0, vec![0xFF, 0x58, 0x04, 4, 2, 24, 8]),
            (0, vec![0xFF, 0x51, 0x03, 0x07, 0xA1, 0x20]), // 120 BPM
            (0, meta_text(0x06, "Main Z")),
            (384, meta_text(0x06, "Fill In ZZ")),
        ]);
        let drums = track(&[
            // Bar 1 (ticks 0..384): Fill In -> kick + snare.
            (0, note_on(9, 36, 100)),
            (24, note_off(9, 36)),
            (192, note_on(9, 38, 110)),
            (216, note_off(9, 38)),
            // Bar 2 (ticks 384..768): Main -> hi-hat on the beat, kick on 1.
            (384, note_on(9, 36, 105)),
            (408, note_off(9, 36)),
            (384, note_on(9, 42, 80)),
            (408, note_off(9, 42)),
            (576, note_on(9, 42, 70)),
            (600, note_off(9, 42)),
            // Other channels and notes outside the two bars are ignored.
            (384, note_on(0, 60, 90)),
            (408, note_off(0, 60)),
            (768, note_on(9, 36, 100)),
            (792, note_off(9, 36)),
        ]);
        smf(&[conductor, drums], 96)
    }

    #[test]
    fn uses_fixed_bar_one_fill_and_bar_two_main() {
        let dir =
            std::env::temp_dir().join(format!("dontreecrab-rhythm-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("SAMPLE.mid");
        std::fs::write(&path, sample_rhythm()).unwrap();

        let rhythm = load_rhythm(&path).unwrap();
        assert_eq!(rhythm.name, "SAMPLE");
        assert!((rhythm.bpm - 120.0).abs() < 0.01);

        // Bar 1 is the fill even though the file contains a "Main Z" marker.
        assert_eq!(rhythm.fill.hits.len(), 2);
        assert!((rhythm.fill.hits[0].offset - 0.0).abs() < 1e-9);
        assert_eq!(rhythm.fill.hits[0].key, 36);
        assert!((rhythm.fill.hits[1].offset - 0.5).abs() < 1e-9);
        assert_eq!(rhythm.fill.hits[1].key, 38);
        assert!((rhythm.fill.hits[0].duration - 24.0 / 384.0).abs() < 1e-9);

        // Bar 2 is Main even though its marker says "Fill In ZZ".
        assert_eq!(rhythm.main.hits.len(), 3);
        assert!((rhythm.main.hits[0].offset - 0.0).abs() < 1e-9);
        assert_eq!(rhythm.main.hits[0].key, 36);
        assert_eq!(rhythm.main.hits[1].key, 42);
        assert!((rhythm.main.hits[2].offset - 0.5).abs() < 1e-9);
        assert_eq!(rhythm.main.hits[2].key, 42);

        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_dir(&dir);
    }

    #[test]
    fn ignores_all_marker_meta_events() {
        // No markers at all: still valid because bars 1 and 2 have drums.
        let conductor = track(&[(0, vec![0xFF, 0x58, 0x04, 4, 2, 24, 8])]);
        let drums = track(&[(0, note_on(9, 36, 100)), (384, note_on(9, 42, 90))]);
        let path = std::env::temp_dir().join(format!(
            "dontreecrab-rhythm-no-marker-{}.mid",
            std::process::id()
        ));
        std::fs::write(&path, smf(&[conductor, drums], 96)).unwrap();
        let rhythm = load_rhythm(&path).unwrap();
        assert_eq!(rhythm.fill.hits[0].key, 36);
        assert_eq!(rhythm.main.hits[0].key, 42);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn rejects_missing_fill_or_main_bar() {
        let conductor = track(&[(0, vec![0xFF, 0x58, 0x04, 4, 2, 24, 8])]);
        let only_main = track(&[
            (384, note_on(9, 42, 90)), // bar 2 only: no bar 1 fill
        ]);
        let path = std::env::temp_dir().join(format!(
            "dontreecrab-rhythm-missing-fill-{}.mid",
            std::process::id()
        ));
        std::fs::write(&path, smf(&[conductor.clone(), only_main], 96)).unwrap();
        let err = load_rhythm(&path).unwrap_err().to_string();
        assert!(err.contains("bar 1") && err.contains("Fill In"), "{err}");
        let _ = std::fs::remove_file(&path);

        let only_fill = track(&[(0, note_on(9, 36, 100))]); // no bar 2 main
        let path = std::env::temp_dir().join(format!(
            "dontreecrab-rhythm-missing-main-{}.mid",
            std::process::id()
        ));
        std::fs::write(&path, smf(&[conductor, only_fill], 96)).unwrap();
        let err = load_rhythm(&path).unwrap_err().to_string();
        assert!(err.contains("bar 2") && err.contains("Main"), "{err}");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn rejects_non_four_four_rhythms() {
        let conductor = track(&[(0, vec![0xFF, 0x58, 0x04, 3, 2, 24, 8])]);
        let drums = track(&[(0, note_on(9, 36, 100))]);
        let path =
            std::env::temp_dir().join(format!("dontreecrab-rhythm-34-{}.mid", std::process::id()));
        std::fs::write(&path, smf(&[conductor, drums], 96)).unwrap();
        let err = load_rhythm(&path).unwrap_err().to_string();
        assert!(err.contains("4/4"), "{err}");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn loads_workspace_sample_rhythms_when_present() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../rhythms");
        for name in ["CHACHACHA.mid", "LUMPHLOEN.mid", "MORLAM.mid", "SOUL.mid"] {
            let path = dir.join(name);
            if !path.is_file() {
                continue;
            }
            let rhythm = load_rhythm(&path).unwrap_or_else(|err| panic!("{name}: {err:#}"));
            assert!(!rhythm.main.hits.is_empty(), "{name} main");
            assert!(!rhythm.fill.hits.is_empty(), "{name} fill");
        }
    }

    #[test]
    fn checks_four_four_songs() {
        let change = |numerator, denominator| TimeSignatureChange {
            tick: 0,
            numerator,
            denominator,
        };
        assert!(is_four_four(&[]));
        assert!(is_four_four(&[change(4, 4)]));
        assert!(!is_four_four(&[change(3, 4)]));
        assert!(!is_four_four(&[change(4, 4), change(6, 8)]));
    }
}
