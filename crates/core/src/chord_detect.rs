//! Guess chords from the notes in a MIDI song.
//!
//! The editor analyses one bar, half a bar or one beat at a time. Notes on the
//! selected channels are weighted by how long they sound inside the window,
//! then matched against common chord templates. Drums (channel 10) are never
//! included by the caller.

use std::collections::HashMap;

use crate::meter::MeterMap;
use crate::model::{EventKind, Song};

/// How much of the timeline one guess covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DetectWindow {
    Bar,
    HalfBar,
    Beat,
}

/// One analysed window.
#[derive(Debug, Clone, PartialEq)]
pub struct DetectedChord {
    pub bar: u32,
    /// 0-based first beat covered by the guess.
    pub start_beat: u32,
    /// Number of beats covered.
    pub beats: u32,
    /// `None` when the window has too little pitched material.
    pub chord: Option<String>,
}

/// Note spans used by the analyser, in absolute ticks.
struct Span {
    key: u8,
    start: u64,
    end: u64,
}

struct Bar {
    number: u32,
    start: u64,
    end: u64,
    beats: u32,
    beat_ticks: u64,
}

/// Root names use flats for the black keys, which is the common chord spelling.
const ROOTS: [&str; 12] = [
    "C", "Db", "D", "Eb", "E", "F", "Gb", "G", "Ab", "A", "Bb", "B",
];

const QUALITIES: &[(&str, &[u8])] = &[
    ("", &[0, 4, 7]),
    ("m", &[0, 3, 7]),
    ("dim", &[0, 3, 6]),
    ("aug", &[0, 4, 8]),
    ("sus2", &[0, 2, 7]),
    ("sus4", &[0, 5, 7]),
    ("7", &[0, 4, 7, 10]),
    ("maj7", &[0, 4, 7, 11]),
    ("m7", &[0, 3, 7, 10]),
    ("dim7", &[0, 3, 6, 9]),
    ("m7b5", &[0, 3, 6, 10]),
];

pub fn detect(
    song: &Song,
    window: DetectWindow,
    channels: &[bool; 16],
    include_sevenths: bool,
) -> Vec<DetectedChord> {
    let meter = MeterMap::new(song.ticks_per_quarter, song.time_signatures.clone());
    let bars = bars(song, &meter);
    let spans = note_spans(song, channels);
    let mut out = Vec::new();

    for bar in &bars {
        match window {
            DetectWindow::Bar => out.push(DetectedChord {
                bar: bar.number,
                start_beat: 0,
                beats: bar.beats,
                chord: guess(&spans, bar.start, bar.end, include_sevenths),
            }),
            DetectWindow::Beat => {
                for beat in 0..bar.beats {
                    let start = bar.start + u64::from(beat) * bar.beat_ticks;
                    let end = (start + bar.beat_ticks).min(bar.end);
                    out.push(DetectedChord {
                        bar: bar.number,
                        start_beat: beat,
                        beats: 1,
                        chord: guess(&spans, start, end, include_sevenths),
                    });
                }
            }
            DetectWindow::HalfBar => {
                let mid = bar.start + (bar.end - bar.start) / 2;
                let split = ((mid - bar.start) / bar.beat_ticks).max(1) as u32;
                if split >= bar.beats {
                    out.push(DetectedChord {
                        bar: bar.number,
                        start_beat: 0,
                        beats: bar.beats,
                        chord: guess(&spans, bar.start, bar.end, include_sevenths),
                    });
                    continue;
                }
                out.push(DetectedChord {
                    bar: bar.number,
                    start_beat: 0,
                    beats: split,
                    chord: guess(&spans, bar.start, mid, include_sevenths),
                });
                out.push(DetectedChord {
                    bar: bar.number,
                    start_beat: split,
                    beats: bar.beats - split,
                    chord: guess(&spans, mid, bar.end, include_sevenths),
                });
            }
        }
    }
    out
}

fn bars(song: &Song, meter: &MeterMap) -> Vec<Bar> {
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
        let end = meter.next_bar_tick(start).max(start + 1);
        bars.push(Bar {
            number,
            start,
            end,
            beats,
            beat_ticks,
        });
        start = end;
    }
    bars
}

fn note_spans(song: &Song, channels: &[bool; 16]) -> Vec<Span> {
    let mut open: HashMap<(u8, u8), u64> = HashMap::new();
    let mut spans = Vec::new();
    let end = song.tempo_map.us_to_tick(song.duration_us);
    for event in &song.events {
        match event.kind {
            EventKind::NoteOn {
                channel,
                key,
                velocity,
            } => {
                if !channels.get(channel as usize).copied().unwrap_or(false) {
                    continue;
                }
                if velocity == 0 {
                    if let Some(start) = open.remove(&(channel, key)) {
                        spans.push(Span {
                            key,
                            start,
                            end: event.tick.max(start + 1),
                        });
                    }
                } else {
                    open.insert((channel, key), event.tick);
                }
            }
            EventKind::NoteOff {
                channel,
                key,
                velocity: _,
            } => {
                if let Some(start) = open.remove(&(channel, key)) {
                    spans.push(Span {
                        key,
                        start,
                        end: event.tick.max(start + 1),
                    });
                }
            }
            _ => {}
        }
    }
    for ((_channel, key), start) in open {
        spans.push(Span {
            key,
            start,
            end: end.max(start + 1),
        });
    }
    spans.sort_by_key(|span| span.start);
    spans
}

fn guess(spans: &[Span], start: u64, end: u64, include_sevenths: bool) -> Option<String> {
    let mut weights = [0f32; 12];
    let mut lowest_key = u8::MAX;
    let mut total = 0f32;
    for span in spans {
        let overlap = span.end.min(end).saturating_sub(span.start.max(start));
        if overlap == 0 {
            continue;
        }
        weights[(span.key % 12) as usize] += overlap as f32;
        lowest_key = lowest_key.min(span.key);
        total += overlap as f32;
    }
    if total <= 0.0 || lowest_key == u8::MAX {
        return None;
    }
    let distinct = weights.iter().filter(|weight| **weight > 0.0).count();
    if distinct < 2 {
        return None;
    }

    let bass = (lowest_key % 12) as usize;
    let mut best: Option<(f32, usize, usize)> = None;
    for (quality_index, (_, intervals)) in QUALITIES.iter().enumerate() {
        if !include_sevenths && intervals.len() > 3 {
            continue;
        }
        for root in 0..12usize {
            let mut covered = 0f32;
            for interval in intervals.iter() {
                covered += weights[(root + *interval as usize) % 12];
            }
            let mut score = covered / total;
            if root == bass {
                score += 0.02;
            }
            if best.is_none_or(|(best_score, _, _)| score > best_score) {
                best = Some((score, root, quality_index));
            }
        }
    }

    let (score, root, quality) = best?;
    if score < 0.55 {
        return None;
    }
    let (suffix, _) = QUALITIES[quality];
    Some(format!("{}{}", ROOTS[root], suffix))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chords::is_chord_symbol;
    use crate::model::{SourceFormat, TimedEvent};
    use crate::tempo::TempoMap;

    fn song_with(notes: &[(u8, u8, u64, u64)], end_tick: u64) -> Song {
        let division = 96u16;
        let tempo = TempoMap::new(division);
        let mut events = Vec::new();
        for (channel, key, start, end) in notes {
            events.push(TimedEvent {
                at_us: tempo.tick_to_us(*start),
                tick: *start,
                track: 1,
                kind: EventKind::NoteOn {
                    channel: *channel,
                    key: *key,
                    velocity: 100,
                },
            });
            events.push(TimedEvent {
                at_us: tempo.tick_to_us(*end),
                tick: *end,
                track: 1,
                kind: EventKind::NoteOff {
                    channel: *channel,
                    key: *key,
                    velocity: 0,
                },
            });
        }
        events.sort_by_key(|event| event.tick);
        Song {
            format: SourceFormat::Midi,
            title: None,
            artist: None,
            key: None,
            language: None,
            info: Vec::new(),
            tempo_map: tempo,
            time_signatures: Vec::new(),
            ticks_per_quarter: division,
            bpm: 120.0,
            duration_us: TempoMap::new(division).tick_to_us(end_tick),
            track_count: 2,
            events,
            lyric_lines: Vec::new(),
            chords: Vec::new(),
            vocal_channel: None,
            vocal_right: false,
            media_stereo: false,
            vocal_auto: false,
            year: None,
            creator: None,
        }
    }

    #[test]
    fn detects_common_triads() {
        let mut channels = [true; 16];
        channels[9] = false;
        // C major (C4 E4 G4), then A minor (A3 C4 E4).
        let song = song_with(
            &[
                (0, 60, 0, 384),
                (0, 64, 0, 384),
                (0, 67, 0, 384),
                (0, 57, 384, 768),
                (0, 60, 384, 768),
                (0, 64, 384, 768),
            ],
            768,
        );
        let found = detect(&song, DetectWindow::Bar, &channels, true);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].chord.as_deref(), Some("C"));
        assert_eq!(found[1].chord.as_deref(), Some("Am"));
        assert!(found.iter().all(|item| item.chord.is_some()));
    }

    #[test]
    fn detects_dominant_sevenths() {
        let channels = [true; 16];
        // G7: G4 B4 D5 F5.
        let song = song_with(
            &[
                (0, 67, 0, 384),
                (0, 71, 0, 384),
                (0, 74, 0, 384),
                (0, 77, 0, 384),
            ],
            384,
        );
        let found = detect(&song, DetectWindow::Bar, &channels, true);
        assert_eq!(found[0].chord.as_deref(), Some("G7"));
        assert!(is_chord_symbol(found[0].chord.as_deref().unwrap()));
    }

    #[test]
    fn beat_mode_reports_one_guess_per_beat() {
        let channels = [true; 16];
        let song = song_with(
            &[
                (0, 60, 0, 96),
                (0, 64, 0, 96),
                (0, 67, 0, 96),
                (0, 62, 96, 192),
                (0, 65, 96, 192),
                (0, 69, 96, 192),
            ],
            192,
        );
        let found = detect(&song, DetectWindow::Beat, &channels, true);
        // The bar still has four beats; the last two contain no notes.
        assert_eq!(found.len(), 4);
        assert_eq!(found[0].start_beat, 0);
        assert_eq!(found[0].chord.as_deref(), Some("C"));
        assert_eq!(found[1].start_beat, 1);
        assert_eq!(found[1].chord.as_deref(), Some("Dm"));
        assert_eq!(found[2].chord, None);
    }

    #[test]
    fn sevenths_can_be_ignored() {
        let channels = [true; 16];
        let song = song_with(
            &[
                (0, 67, 0, 384),
                (0, 71, 0, 384),
                (0, 74, 0, 384),
                (0, 77, 0, 384),
            ],
            384,
        );
        let found = detect(&song, DetectWindow::Bar, &channels, false);
        assert_eq!(found[0].chord.as_deref(), Some("G"));
    }

    #[test]
    fn empty_windows_return_no_chord() {
        let channels = [true; 16];
        let song = song_with(&[], 384);
        let found = detect(&song, DetectWindow::Bar, &channels, true);
        assert!(found.iter().all(|item| item.chord.is_none()));
    }
}
