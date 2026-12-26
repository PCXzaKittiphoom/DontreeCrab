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
use midly::{MetaMessage, MidiMessage, Smf, TrackEvent, TrackEventKind, num::u7};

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

/// Incremental edit of one chord cell: replace `old` with `new` at `tick`.
/// `None` means empty/new/deleted; untouched cells are not passed here so
/// existing event kinds and events elsewhere are preserved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChordChange {
    pub tick: u64,
    pub old: Option<String>,
    pub new: Option<String>,
}

fn normalize_chord_match(text: &str) -> String {
    let trimmed = text.trim();
    crate::chords::canonical_chord(trimmed)
        .unwrap_or_else(|| trimmed.to_owned())
        .to_ascii_lowercase()
}

/// Name of the dedicated track that carries the chord timeline. The editor
/// finds this name on later saves so it replaces the track instead of adding
/// duplicate copies.
pub const CHORD_TRACK_NAME: &str = "Chords made with DontreeCrab Chord Editor";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ContainerKind {
    Raw,
    Mkc,
    Cbk,
    Mkg,
    Gtmid,
}

fn container_kind(path: &Path) -> ContainerKind {
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .map(|value| value.to_ascii_lowercase());
    match extension.as_deref() {
        Some("mkc") => ContainerKind::Mkc,
        Some("cbk") => ContainerKind::Cbk,
        Some("mkg") => ContainerKind::Mkg,
        Some("gtmid") => ContainerKind::Gtmid,
        _ => ContainerKind::Raw,
    }
}

fn container_name(kind: ContainerKind) -> Option<&'static str> {
    match kind {
        ContainerKind::Raw => None,
        ContainerKind::Mkc => Some("MKC (.mkc)"),
        ContainerKind::Cbk => Some("CBK (.cbk)"),
        ContainerKind::Mkg => Some("MKG (.mkg)"),
        ContainerKind::Gtmid => Some("GTMID (.gtmid)"),
    }
}

/// True when `path` is a karaoke container that embeds a MIDI timeline.
pub fn is_container(path: &Path) -> bool {
    container_kind(path) != ContainerKind::Raw
}

/// Read the Standard MIDI File bytes of `path`.
///
/// MKC, CBK, MKG and GTMID packages contribute their embedded MIDI entry;
/// raw MIDI/KAR files are read directly. The container itself is not changed.
pub fn read_midi_bytes(path: &Path) -> Result<Vec<u8>> {
    match container_kind(path) {
        ContainerKind::Raw => {
            std::fs::read(path).with_context(|| format!("reading {}", path.display()))
        }
        ContainerKind::Mkc => Ok(crate::mkc::read_package(path)?.midi()?.to_vec()),
        ContainerKind::Cbk => Ok(crate::cbk::unpack(path)?.mid),
        ContainerKind::Mkg => Ok(crate::mkg::read_package(path)?.midi()?.to_vec()),
        ContainerKind::Gtmid => Ok(crate::gtmid::read_package(path)?.midi()?.to_vec()),
    }
}

/// Write new MIDI bytes to `target` in the same format as `source`.
///
/// Raw MIDI/KAR files stay raw MIDI. For MKC, CBK, MKG and GTMID sources only
/// the embedded MIDI entry changes: metadata, lyrics, cursor streams, audio
/// and any custom package entries are preserved.
pub fn write_midi_bytes(source: &Path, target: &Path, midi: &[u8], overwrite: bool) -> Result<()> {
    let source_kind = container_kind(source);
    let target_kind = container_kind(target);
    if source_kind != target_kind {
        match (container_name(source_kind), container_name(target_kind)) {
            (Some(name), _) => bail!(
                "{} is a {} package and must be saved as the same container format",
                source.display(),
                name
            ),
            (None, Some(name)) => bail!(
                "{} is a MIDI/KAR file; save it as MIDI/KAR, not as a {} package",
                source.display(),
                name
            ),
            (None, None) => {}
        }
    }
    guard_target(source, target, overwrite)?;
    match source_kind {
        ContainerKind::Raw => crate::midi_write::write_atomic(target, midi),
        ContainerKind::Mkc => crate::mkc::rewrite_midi(source, target, midi, None, overwrite),
        ContainerKind::Cbk => {
            let bundle = crate::cbk::unpack(source)?;
            crate::cbk::pack(target, &bundle.metadata, midi, &bundle.lyr, &bundle.cur)
        }
        ContainerKind::Mkg => crate::mkg::rewrite_midi(source, target, midi, overwrite),
        ContainerKind::Gtmid => crate::gtmid::rewrite_midi(source, target, midi, overwrite),
    }
}

/// Replace the chord timeline in `source` and write it to `target`.
pub fn write_chords(
    source: &Path,
    target: &Path,
    chords: &[ChordToWrite],
    kind: ChordEventKind,
    overwrite: bool,
) -> Result<()> {
    write_chords_with_transposes(source, target, chords, kind, overwrite, &[])
}

/// Like [`write_chords`], but also shifts every MIDI note by `note_transpose`
/// semitones (drums on channel 10 stay put, and notes that would leave the
/// 0..127 range keep their pitch). The chord symbols in `chords` must already
/// be transposed by the caller.
pub fn write_chords_transposed(
    source: &Path,
    target: &Path,
    chords: &[ChordToWrite],
    kind: ChordEventKind,
    overwrite: bool,
    note_transpose: i32,
) -> Result<()> {
    if note_transpose == 0 {
        return write_chords(source, target, chords, kind, overwrite);
    }
    write_chords_with_transposes(
        source,
        target,
        chords,
        kind,
        overwrite,
        &[(0, u64::MAX, note_transpose)],
    )
}

/// Like [`write_chords`], but shifts the notes inside each `(start_tick,
/// end_tick, semitones)` range. Overlapping ranges add up, so a whole-song
/// transpose and a selection transpose can be saved together.
pub fn write_chords_with_transposes(
    source: &Path,
    target: &Path,
    chords: &[ChordToWrite],
    kind: ChordEventKind,
    overwrite: bool,
    transposes: &[(u64, u64, i32)],
) -> Result<()> {
    let bytes = read_midi_bytes(source)?;
    let rewritten = write_bytes(&bytes, Some(chords), kind, transposes)?;
    write_midi_bytes(source, target, &rewritten, overwrite)
}

/// Apply only the changed chord cells to `bytes`, preserving untouched chord
/// events (in their original tracks/kinds) and every non-chord event.
pub fn apply_chord_changes(
    bytes: &[u8],
    changes: &[ChordChange],
    kind: ChordEventKind,
) -> Result<Vec<u8>> {
    let effective: Vec<&ChordChange> = changes
        .iter()
        .filter(|change| {
            let old = change.old.as_deref().map(normalize_chord_match);
            let new = change
                .new
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(normalize_chord_match);
            old != new
        })
        .collect();
    if effective.is_empty() {
        return Ok(bytes.to_vec());
    }

    let repaired = crate::midi::repair_altered_header(bytes);
    let bytes = repaired.as_deref().unwrap_or(bytes);
    let smf = Smf::parse(bytes).context("parsing the MIDI file for chord editing")?;
    let Smf { mut header, tracks } = smf;
    if tracks.is_empty() {
        bail!("the MIDI file has no tracks");
    }

    let removals: Vec<(u64, String)> = effective
        .iter()
        .filter_map(|change| {
            change
                .old
                .as_deref()
                .map(|old| (change.tick, normalize_chord_match(old)))
        })
        .collect();
    let mut additions: Vec<(u64, Vec<u8>)> = Vec::new();
    for change in &effective {
        if let Some(new) = change
            .new
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            additions.push((change.tick, new.as_bytes().to_vec()));
        }
    }
    additions.sort_by_key(|(tick, _)| *tick);

    let target_track = tracks
        .iter()
        .position(|track| is_chord_track(track))
        .or_else(|| {
            tracks.iter().position(|track| {
                let mut tick = 0u64;
                track.iter().any(|event| {
                    tick += u64::from(event.delta.as_int());
                    chord_kind(&event.kind).is_some()
                })
            })
        });

    let name = CHORD_TRACK_NAME.as_bytes().to_vec();
    let mut absolute: Vec<Vec<(u64, TrackEvent<'_>)>> = Vec::with_capacity(tracks.len() + 1);
    let mut added_track = false;
    for (track_index, track) in tracks.into_iter().enumerate() {
        let mut events = Vec::with_capacity(track.len() + additions.len() + 4);
        let mut tick = 0u64;
        for event in track {
            tick += u64::from(event.delta.as_int());
            if matches!(event.kind, TrackEventKind::Meta(MetaMessage::EndOfTrack)) {
                continue;
            }
            if let TrackEventKind::Meta(MetaMessage::Text(raw) | MetaMessage::Marker(raw)) =
                event.kind
            {
                let decoded = decode(raw, EncodingChoice::Auto);
                let normalized = normalize_chord_match(&decoded);
                if is_chord_symbol(&decoded)
                    && removals
                        .iter()
                        .any(|(remove_tick, old)| *remove_tick == tick && *old == normalized)
                {
                    continue;
                }
            }
            events.push((tick, event));
        }
        if Some(track_index) == target_track && !additions.is_empty() {
            for (tick, raw) in &additions {
                if kind.wants_text() {
                    events.push((
                        *tick,
                        TrackEvent {
                            delta: u28::new(0),
                            kind: TrackEventKind::Meta(MetaMessage::Text(raw.as_slice())),
                        },
                    ));
                }
                if kind.wants_marker() {
                    events.push((
                        *tick,
                        TrackEvent {
                            delta: u28::new(0),
                            kind: TrackEventKind::Meta(MetaMessage::Marker(raw.as_slice())),
                        },
                    ));
                }
            }
        }
        events.sort_by_key(|(tick, _)| *tick);
        absolute.push(events);
    }
    if target_track.is_none() && !additions.is_empty() {
        let mut events: Vec<(u64, TrackEvent<'_>)> = Vec::with_capacity(additions.len() * 2 + 2);
        events.push((
            0,
            TrackEvent {
                delta: u28::new(0),
                kind: TrackEventKind::Meta(MetaMessage::TrackName(&name)),
            },
        ));
        for (tick, raw) in &additions {
            if kind.wants_text() {
                events.push((
                    *tick,
                    TrackEvent {
                        delta: u28::new(0),
                        kind: TrackEventKind::Meta(MetaMessage::Text(raw.as_slice())),
                    },
                ));
            }
            if kind.wants_marker() {
                events.push((
                    *tick,
                    TrackEvent {
                        delta: u28::new(0),
                        kind: TrackEventKind::Meta(MetaMessage::Marker(raw.as_slice())),
                    },
                ));
            }
        }
        events.sort_by_key(|(tick, _)| *tick);
        absolute.push(events);
        added_track = true;
    }
    if added_track && header.format == midly::Format::SingleTrack {
        header.format = midly::Format::Parallel;
    }

    let mut rewritten = Smf {
        header,
        tracks: Vec::with_capacity(absolute.len()),
    };
    for events in absolute {
        let max_tick = events.iter().map(|(tick, _)| *tick).max().unwrap_or(0);
        let mut track = Vec::with_capacity(events.len() + 1);
        let mut previous = 0u64;
        for (tick, mut event) in events {
            let delta = tick.saturating_sub(previous).min(0x0FFF_FFFF);
            event.delta = u28::new(delta as u32);
            previous = tick;
            track.push(event);
        }
        track.push(TrackEvent {
            delta: u28::new(max_tick.saturating_sub(previous).min(0x0FFF_FFFF) as u32),
            kind: TrackEventKind::Meta(MetaMessage::EndOfTrack),
        });
        rewritten.tracks.push(track);
    }
    let mut out = Vec::new();
    rewritten
        .write_std(&mut out)
        .context("writing the chord-edited MIDI file")?;
    Ok(out)
}

/// Apply only changed chord cells to a file and write it to `target`.
pub fn write_chord_changes(
    source: &Path,
    target: &Path,
    changes: &[ChordChange],
    kind: ChordEventKind,
    overwrite: bool,
) -> Result<()> {
    let bytes = read_midi_bytes(source)?;
    let rewritten = apply_chord_changes(&bytes, changes, kind)?;
    write_midi_bytes(source, target, &rewritten, overwrite)
}

/// Remove chord events in `source` and write the result to `target`.
pub fn clear_chords(
    source: &Path,
    target: &Path,
    kind: ChordEventKind,
    overwrite: bool,
) -> Result<()> {
    let bytes = read_midi_bytes(source)?;
    let rewritten = write_bytes(&bytes, None, kind, &[])?;
    write_midi_bytes(source, target, &rewritten, overwrite)
}

fn guard_target(source: &Path, target: &Path, overwrite: bool) -> Result<()> {
    if target.exists() && target != source && !overwrite {
        bail!("{} already exists", target.display());
    }
    Ok(())
}

/// Shifts one note message, or returns `None` when the pitch would leave the
/// MIDI range or the message is not a note.
fn transposed_message(message: MidiMessage, semitones: i32) -> Option<MidiMessage> {
    let shift = |key: u7| -> Option<u7> {
        let value = key.as_int() as i32 + semitones;
        (0..=127).contains(&value).then(|| u7::new(value as u8))
    };
    match message {
        MidiMessage::NoteOff { key, vel } => {
            shift(key).map(|key| MidiMessage::NoteOff { key, vel })
        }
        MidiMessage::NoteOn { key, vel } => shift(key).map(|key| MidiMessage::NoteOn { key, vel }),
        MidiMessage::Aftertouch { key, vel } => {
            shift(key).map(|key| MidiMessage::Aftertouch { key, vel })
        }
        _ => None,
    }
}

fn write_bytes(
    bytes: &[u8],
    chords: Option<&[ChordToWrite]>,
    kind: ChordEventKind,
    transposes: &[(u64, u64, i32)],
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
    let mut split_any_track = false;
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
            // Key changes move the notes too; drums (channel 10) keep their
            // mapping. Only notes inside a requested range move.
            let shift: i32 = transposes
                .iter()
                .filter(|(start, end, _)| tick >= *start && tick < *end)
                .map(|(_, _, semitones)| *semitones)
                .sum();
            let event = if shift != 0 {
                match event.kind {
                    TrackEventKind::Midi { channel, message } if channel.as_int() != 9 => {
                        match transposed_message(message, shift) {
                            Some(message) => TrackEvent {
                                delta: event.delta,
                                kind: TrackEventKind::Midi { channel, message },
                            },
                            None => event,
                        }
                    }
                    _ => event,
                }
            } else {
                event
            };
            events.push((tick, event));
        }
        events.sort_by_key(|(tick, _)| *tick);
        let split = split_track_by_channel(events, &mut absolute);
        split_any_track |= split;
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
    if split_any_track {
        header.format = midly::Format::Parallel;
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

/// Split a track that carries several MIDI channels into one track per
/// channel, plus a conductor track for its non-channel events.
///
/// Karaoke files are often Format 0: every instrument, drum and lyric event
/// lives in one track. Saving such a file with the chord editor must keep the
/// instruments separate in a DAW instead of leaving one merged note track.
fn split_track_by_channel<'a>(
    events: Vec<(u64, TrackEvent<'a>)>,
    absolute: &mut Vec<Vec<(u64, TrackEvent<'a>)>>,
) -> bool {
    let mut channel_used = [false; 16];
    let mut channel_count = 0usize;
    let mut end_tick = 0u64;
    for (tick, event) in &events {
        end_tick = end_tick.max(*tick);
        if let TrackEventKind::Midi { channel, .. } = event.kind {
            let channel = channel.as_int() as usize;
            if !channel_used[channel] {
                channel_used[channel] = true;
                channel_count += 1;
            }
        }
    }
    if channel_count <= 1 {
        absolute.push(events);
        return false;
    }

    let mut common = Vec::new();
    let mut per_channel: [Vec<(u64, TrackEvent<'a>)>; 16] = std::array::from_fn(|_| Vec::new());
    for (tick, event) in events {
        match event.kind {
            TrackEventKind::Midi { channel, .. } => {
                per_channel[channel.as_int() as usize].push((tick, event));
            }
            TrackEventKind::Meta(MetaMessage::EndOfTrack) => {}
            _ => common.push((tick, event)),
        }
    }

    let end_of_track = || TrackEvent {
        delta: u28::new(0),
        kind: TrackEventKind::Meta(MetaMessage::EndOfTrack),
    };
    if !common.is_empty() {
        common.push((end_tick, end_of_track()));
        absolute.push(common);
    }
    for channel in 0..16 {
        if per_channel[channel].is_empty() {
            continue;
        }
        let mut track = std::mem::take(&mut per_channel[channel]);
        track.push((end_tick, end_of_track()));
        absolute.push(track);
    }
    true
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
///
/// MKC, CBK, MKG and GTMID packages are read through their embedded MIDI.
pub fn read_chords(path: &Path) -> Result<Vec<ChordToWrite>> {
    let bytes = read_midi_bytes(path)?;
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

    #[test]
    fn incremental_chord_changes_keep_untouched_events() {
        let header = Header::new(Format::Parallel, Timing::Metrical(96.into()));
        let track = vec![
            TrackEvent {
                delta: u28::new(0),
                kind: TrackEventKind::Meta(MetaMessage::Text(b"C")),
            },
            TrackEvent {
                delta: u28::new(96),
                kind: TrackEventKind::Meta(MetaMessage::Text(b"G")),
            },
            TrackEvent {
                delta: u28::new(0),
                kind: TrackEventKind::Meta(MetaMessage::Text(b"Hello")),
            },
            TrackEvent {
                delta: u28::new(0),
                kind: TrackEventKind::Midi {
                    channel: 0.into(),
                    message: MidiMessage::NoteOn {
                        key: 60.into(),
                        vel: 100.into(),
                    },
                },
            },
            TrackEvent {
                delta: u28::new(0),
                kind: TrackEventKind::Meta(MetaMessage::EndOfTrack),
            },
        ];
        let smf = Smf {
            header,
            tracks: vec![track],
        };
        let mut bytes = Vec::new();
        smf.write_std(&mut bytes).unwrap();

        let out = apply_chord_changes(
            &bytes,
            &[
                ChordChange {
                    tick: 0,
                    old: Some("C".to_owned()),
                    new: Some("Am".to_owned()),
                },
                ChordChange {
                    tick: 192,
                    old: None,
                    new: Some("F".to_owned()),
                },
            ],
            ChordEventKind::Both,
        )
        .unwrap();
        let doc = crate::midi::parse(&out, EncodingChoice::Auto).unwrap();
        let chords = crate::chords::extract(&doc, EncodingChoice::Auto);
        assert!(
            chords
                .iter()
                .any(|chord| chord.tick == 0 && chord.text == "Am"),
            "{chords:?}"
        );
        assert!(
            chords
                .iter()
                .any(|chord| chord.tick == 96 && chord.text == "G"),
            "{chords:?}"
        );
        assert!(
            chords
                .iter()
                .any(|chord| chord.tick == 192 && chord.text == "F"),
            "{chords:?}"
        );
        assert!(
            !chords
                .iter()
                .any(|chord| chord.tick == 0 && chord.text == "C")
        );
        assert!(
            doc.text_events
                .iter()
                .any(|event| event.tick == 96 && String::from_utf8_lossy(&event.raw) == "Hello")
        );
        assert!(
            doc.events
                .iter()
                .any(|event| matches!(event.kind, crate::EventKind::NoteOn { .. }))
        );

        // Deleting G removes only that chord, leaving Am and F untouched.
        let out2 = apply_chord_changes(
            &out,
            &[ChordChange {
                tick: 96,
                old: Some("G".to_owned()),
                new: None,
            }],
            ChordEventKind::Both,
        )
        .unwrap();
        let doc2 = crate::midi::parse(&out2, EncodingChoice::Auto).unwrap();
        let chords2 = crate::chords::extract(&doc2, EncodingChoice::Auto);
        assert!(!chords2.iter().any(|chord| chord.text == "G"));
        assert!(chords2.iter().any(|chord| chord.text == "Am"));
        assert!(chords2.iter().any(|chord| chord.text == "F"));
    }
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

    /// `(channel, key)` of every note-on/note-off in the file.
    fn note_keys(bytes: &[u8]) -> Vec<(u8, u8)> {
        let smf = Smf::parse(bytes).unwrap();
        let mut out = Vec::new();
        for track in &smf.tracks {
            for event in track {
                if let TrackEventKind::Midi { channel, message } = event.kind {
                    match message {
                        MidiMessage::NoteOn { key, .. } | MidiMessage::NoteOff { key, .. } => {
                            out.push((channel.as_int(), key.as_int()));
                        }
                        _ => {}
                    }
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
    fn merged_channels_are_split_into_separate_tracks() {
        let dir = temp_dir("split-channels");
        let source = dir.join("source.mid");
        let header = Header::new(Format::SingleTrack, Timing::Metrical(96.into()));
        let mut events = Vec::new();
        events.push(TrackEvent {
            delta: u28::new(0),
            kind: TrackEventKind::Meta(MetaMessage::Tempo(500_000.into())),
        });
        events.push(TrackEvent {
            delta: u28::new(0),
            kind: TrackEventKind::Meta(MetaMessage::Text(b"C")),
        });
        for (channel, key) in [(0u8, 60u8), (1, 40), (9, 36)] {
            events.push(TrackEvent {
                delta: u28::new(0),
                kind: TrackEventKind::Midi {
                    channel: channel.into(),
                    message: MidiMessage::NoteOn {
                        key: key.into(),
                        vel: 100.into(),
                    },
                },
            });
            events.push(TrackEvent {
                delta: u28::new(96),
                kind: TrackEventKind::Midi {
                    channel: channel.into(),
                    message: MidiMessage::NoteOff {
                        key: key.into(),
                        vel: 0.into(),
                    },
                },
            });
        }
        events.push(TrackEvent {
            delta: u28::new(0),
            kind: TrackEventKind::Meta(MetaMessage::EndOfTrack),
        });
        let smf = Smf {
            header,
            tracks: vec![events],
        };
        let mut bytes = Vec::new();
        smf.write_std(&mut bytes).unwrap();
        std::fs::write(&source, bytes).unwrap();

        write_chords(
            &source,
            &source,
            &[ChordToWrite {
                tick: 0,
                text: "C".to_owned(),
            }],
            ChordEventKind::Text,
            true,
        )
        .unwrap();

        let bytes = std::fs::read(&source).unwrap();
        let smf = Smf::parse(&bytes).unwrap();
        assert_eq!(smf.header.format, Format::Parallel);
        let mut note_channels = Vec::new();
        for track in &smf.tracks {
            let mut channels = std::collections::BTreeSet::new();
            for event in track {
                if let TrackEventKind::Midi { channel, .. } = event.kind {
                    channels.insert(channel.as_int());
                }
            }
            if !channels.is_empty() {
                assert_eq!(
                    channels.len(),
                    1,
                    "a track kept several channels: {channels:?}"
                );
                note_channels.extend(channels);
            }
        }
        note_channels.sort_unstable();
        note_channels.dedup();
        assert_eq!(note_channels, vec![0, 1, 9]);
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

    #[test]
    fn transposing_notes_moves_pitched_channels_only() {
        let dir = temp_dir("transpose");
        let source = dir.join("in.mid");
        let target = dir.join("out.mid");
        // Add a drum note to the fixture: channel 10 must keep its mapping.
        let fixture = build_file();
        let mut smf = Smf::parse(&fixture).unwrap();
        smf.tracks[1].insert(
            3,
            TrackEvent {
                delta: u28::new(0),
                kind: TrackEventKind::Midi {
                    channel: 9.into(),
                    message: MidiMessage::NoteOn {
                        key: 36.into(),
                        vel: 100.into(),
                    },
                },
            },
        );
        smf.tracks[1].insert(
            4,
            TrackEvent {
                delta: u28::new(96),
                kind: TrackEventKind::Midi {
                    channel: 9.into(),
                    message: MidiMessage::NoteOff {
                        key: 36.into(),
                        vel: 0.into(),
                    },
                },
            },
        );
        let mut bytes = Vec::new();
        smf.write_std(&mut bytes).unwrap();
        std::fs::write(&source, bytes).unwrap();

        chord_write_test_transpose(&source, &target);

        let out = std::fs::read(&target).unwrap();
        let keys = note_keys(&out);
        assert!(
            keys.contains(&(0, 62)),
            "the melody note did not move: {keys:?}"
        );
        assert!(
            !keys.contains(&(0, 60)),
            "the old melody note is still there"
        );
        assert!(
            keys.contains(&(9, 36)),
            "the drum note must not be transposed: {keys:?}"
        );
    }

    #[test]
    fn transposing_a_range_moves_only_notes_inside_it() {
        let dir = temp_dir("transpose-range");
        let source = dir.join("in.mid");
        let target = dir.join("out.mid");
        let fixture = build_file();
        std::fs::write(&source, &fixture).unwrap();

        // The fixture's melody starts at tick 0 and ends at tick 96.
        super::write_chords_with_transposes(
            &source,
            &target,
            &[],
            ChordEventKind::Text,
            true,
            &[(0, 48, 2)],
        )
        .unwrap();
        let keys = note_keys(&std::fs::read(&target).unwrap());
        assert!(
            keys.contains(&(0, 62)),
            "the note inside the range did not move"
        );

        // A range that starts after the note leaves it alone.
        super::write_chords_with_transposes(
            &source,
            &target,
            &[],
            ChordEventKind::Text,
            true,
            &[(48, 192, 2)],
        )
        .unwrap();
        let keys = note_keys(&std::fs::read(&target).unwrap());
        assert!(keys.contains(&(0, 60)), "the note outside the range moved");
    }

    fn chord_write_test_transpose(source: &Path, target: &Path) {
        super::write_chords_transposed(source, target, &[], ChordEventKind::Text, true, 2).unwrap();
    }

    fn synthetic_ogg_container() -> Vec<u8> {
        // Minimal Ogg Vorbis identification page accepted by the formatter
        // checks in MKG/GTMID (not a decodable stream).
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

    fn container_fixtures(dir: &Path) -> Vec<(&'static str, PathBuf)> {
        let midi = build_file();
        let mid_path = dir.join("source.mid");
        std::fs::write(&mid_path, &midi).unwrap();

        let mkc = dir.join("source.mkc");
        crate::mkc::pack_song(&mid_path, &mkc, true).unwrap();

        let cbk = dir.join("source.cbk");
        let mut metadata = crate::cbk::CbkMetadata::default();
        metadata.code = "TEST01".to_owned();
        metadata.title = "Test Song".to_owned();
        metadata.artist = "Artist".to_owned();
        metadata.tempo_key = "C".to_owned();
        metadata.bpm = 120;
        let lyr = b"Test Song\nArtist\nC\n\nHello\n".to_vec();
        let cur = vec![0xFFu8, 0xFF];
        crate::cbk::pack(&cbk, &metadata, &midi, &lyr, &cur).unwrap();

        let ogg_path = dir.join("audio.ogg");
        std::fs::write(&ogg_path, synthetic_ogg_container()).unwrap();
        let mkg = dir.join("source.mkg");
        crate::mkg::pack_song(
            &mid_path,
            &ogg_path,
            &mkg,
            None,
            true,
            &crate::LoadOptions::default(),
        )
        .unwrap();

        let gtmid = dir.join("source.gtmid");
        crate::gtmid::pack_song_slots(
            &mid_path,
            &[Some(ogg_path.clone()), None, None],
            &gtmid,
            true,
            &crate::LoadOptions::default(),
        )
        .unwrap();

        vec![("mkc", mkc), ("cbk", cbk), ("mkg", mkg), ("gtmid", gtmid)]
    }

    #[test]
    fn containers_expose_and_preserve_their_package_contents() {
        let dir = temp_dir("containers");
        let midi = build_file();
        for (name, source) in container_fixtures(&dir) {
            assert_eq!(read_midi_bytes(&source).unwrap(), midi, "{name} read");
            let target = dir.join(format!("saved.{name}"));
            write_chords(
                &source,
                &target,
                &[
                    ChordToWrite {
                        tick: 0,
                        text: "Dm".to_owned(),
                    },
                    ChordToWrite {
                        tick: 96,
                        text: "Am".to_owned(),
                    },
                ],
                ChordEventKind::Text,
                true,
            )
            .unwrap();
            let rewritten = read_midi_bytes(&target).unwrap();
            assert_ne!(rewritten, midi, "{name} MIDI was not replaced");
            let chords = read_chords(&target).unwrap();
            assert_eq!(
                chords,
                vec![
                    ChordToWrite {
                        tick: 0,
                        text: "Dm".to_owned(),
                    },
                    ChordToWrite {
                        tick: 96,
                        text: "Am".to_owned(),
                    },
                ],
                "{name} chords"
            );

            match name {
                "mkc" => {
                    let before = crate::mkc::read_package(&source).unwrap();
                    let after = crate::mkc::read_package(&target).unwrap();
                    assert_eq!(
                        serde_json::to_value(before.manifest().unwrap()).unwrap(),
                        serde_json::to_value(after.manifest().unwrap()).unwrap()
                    );
                    assert_eq!(
                        before.entries.get("lyrics.json"),
                        after.entries.get("lyrics.json")
                    );
                    assert_eq!(
                        before.entries.get("lyrics.txt"),
                        after.entries.get("lyrics.txt")
                    );
                    assert_eq!(after.midi().unwrap(), rewritten.as_slice());
                }
                "cbk" => {
                    let before = crate::cbk::unpack(&source).unwrap();
                    let after = crate::cbk::unpack(&target).unwrap();
                    assert_eq!(before.metadata, after.metadata);
                    assert_eq!(after.mid, rewritten);
                    assert_eq!(before.lyr, after.lyr);
                    assert_eq!(before.cur, after.cur);
                }
                "mkg" => {
                    let before = crate::mkg::read_package(&source).unwrap();
                    let after = crate::mkg::read_package(&target).unwrap();
                    assert_eq!(before.manifest().unwrap(), after.manifest().unwrap());
                    assert_eq!(before.audio().unwrap(), after.audio().unwrap());
                    assert_eq!(
                        before.entries.get("lyrics.json"),
                        after.entries.get("lyrics.json")
                    );
                    assert_eq!(
                        before.entries.get("lyrics.txt"),
                        after.entries.get("lyrics.txt")
                    );
                    assert_eq!(after.midi().unwrap(), rewritten.as_slice());
                }
                "gtmid" => {
                    let before = crate::gtmid::read_package(&source).unwrap();
                    let after = crate::gtmid::read_package(&target).unwrap();
                    assert_eq!(before.manifest().unwrap(), after.manifest().unwrap());
                    let before_audio: Vec<_> = before
                        .audio_slots()
                        .unwrap()
                        .into_iter()
                        .map(|(_, bytes)| bytes.to_vec())
                        .collect();
                    let after_audio: Vec<_> = after
                        .audio_slots()
                        .unwrap()
                        .into_iter()
                        .map(|(_, bytes)| bytes.to_vec())
                        .collect();
                    assert_eq!(before_audio, after_audio);
                    assert_eq!(before.lyrics_text().unwrap(), after.lyrics_text().unwrap());
                    assert_eq!(after.midi().unwrap(), rewritten.as_slice());
                }
                _ => unreachable!(),
            }
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn containers_can_be_overwritten_in_place() {
        let dir = temp_dir("containers-inplace");
        for (name, source) in container_fixtures(&dir) {
            write_chords(
                &source,
                &source,
                &[ChordToWrite {
                    tick: 0,
                    text: "Em".to_owned(),
                }],
                ChordEventKind::Text,
                false,
            )
            .unwrap_or_else(|error| panic!("{name} in-place save failed: {error:#}"));
            assert_eq!(
                read_chords(&source).unwrap(),
                vec![ChordToWrite {
                    tick: 0,
                    text: "Em".to_owned(),
                }],
                "{name}"
            );
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn container_extension_must_match_the_source() {
        let dir = temp_dir("containers-extension");
        let fixtures = container_fixtures(&dir);
        let mkg = fixtures
            .iter()
            .find(|(name, _)| *name == "mkg")
            .unwrap()
            .1
            .clone();
        let target = dir.join("wrong.mid");
        let error = write_chords(&mkg, &target, &[], ChordEventKind::Text, true).unwrap_err();
        assert!(format!("{error:#}").contains("MKG"), "{error:#}");
        assert!(!target.exists());

        // A raw MIDI/KAR source cannot be written as a container format.
        let raw = dir.join("raw.mid");
        std::fs::write(&raw, build_file()).unwrap();
        let error = write_chords(
            &raw,
            &dir.join("wrong.mkg"),
            &[],
            ChordEventKind::Text,
            true,
        )
        .unwrap_err();
        assert!(format!("{error:#}").contains("MKG"), "{error:#}");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
