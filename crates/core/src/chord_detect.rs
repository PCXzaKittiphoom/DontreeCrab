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
    channel: u8,
    key: u8,
    /// Velocity factor in 0.25..=1.0 applied to overlap weighting.
    velocity: f32,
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
    // Automatic vocal/melody suppression: when an explicit vocal channel is
    // known use it, otherwise infer a mostly monophonic high-register channel.
    // The melody is dropped only when other pitched channels remain, so a
    // single-channel file is still analysed.
    let mut channel_weight = [1.0f32; 16];
    if let Some(melody) = detect_melody_channel(song.vocal_channel, &spans) {
        channel_weight[melody as usize] = 0.0;
    }
    let mut out = Vec::new();

    for bar in &bars {
        match window {
            DetectWindow::Bar => out.push(DetectedChord {
                bar: bar.number,
                start_beat: 0,
                beats: bar.beats,
                chord: guess(
                    &spans,
                    bar.start,
                    bar.end,
                    include_sevenths,
                    &channel_weight,
                ),
            }),
            DetectWindow::Beat => {
                for beat in 0..bar.beats {
                    let start = bar.start + u64::from(beat) * bar.beat_ticks;
                    let end = (start + bar.beat_ticks).min(bar.end);
                    out.push(DetectedChord {
                        bar: bar.number,
                        start_beat: beat,
                        beats: 1,
                        chord: guess(&spans, start, end, include_sevenths, &channel_weight),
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
                        chord: guess(
                            &spans,
                            bar.start,
                            bar.end,
                            include_sevenths,
                            &channel_weight,
                        ),
                    });
                    continue;
                }
                out.push(DetectedChord {
                    bar: bar.number,
                    start_beat: 0,
                    beats: split,
                    chord: guess(&spans, bar.start, mid, include_sevenths, &channel_weight),
                });
                out.push(DetectedChord {
                    bar: bar.number,
                    start_beat: split,
                    beats: bar.beats - split,
                    chord: guess(&spans, mid, bar.end, include_sevenths, &channel_weight),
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
    // (start tick, velocity factor)
    let mut open: HashMap<(u8, u8), (u64, f32)> = HashMap::new();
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
                    if let Some((start, factor)) = open.remove(&(channel, key)) {
                        spans.push(Span {
                            channel,
                            key,
                            velocity: factor,
                            start,
                            end: event.tick.max(start + 1),
                        });
                    }
                } else {
                    let factor = 0.25 + 0.75 * (f32::from(velocity.min(127)) / 127.0);
                    open.insert((channel, key), (event.tick, factor));
                }
            }
            EventKind::NoteOff {
                channel,
                key,
                velocity: _,
            } => {
                if let Some((start, factor)) = open.remove(&(channel, key)) {
                    spans.push(Span {
                        channel,
                        key,
                        velocity: factor,
                        start,
                        end: event.tick.max(start + 1),
                    });
                }
            }
            _ => {}
        }
    }
    for ((channel, key), (start, factor)) in open {
        spans.push(Span {
            channel,
            key,
            velocity: factor,
            start,
            end: end.max(start + 1),
        });
    }
    spans.sort_by_key(|span| span.start);
    spans
}

/// Channel whose notes are the sung melody, when it can be identified.
///
/// An explicit 1-based `song.vocal_channel` wins. Otherwise a channel needs
/// to be essentially monophonic (max two overlapping notes), carry at least
/// two notes, and sit above the overall register average. The highest such
/// channel is treated as melody; the bass line and polyphonic chord channels
/// are therefore left alone.
fn detect_melody_channel(vocal_channel: Option<u8>, spans: &[Span]) -> Option<u8> {
    let mut channels: Vec<u8> = Vec::new();
    for span in spans {
        if !channels.contains(&span.channel) {
            channels.push(span.channel);
        }
    }
    if channels.len() < 2 {
        return None;
    }
    if let Some(vocal) = vocal_channel
        && (1..=16).contains(&vocal)
    {
        let channel = vocal - 1;
        if channels.contains(&channel) {
            return Some(channel);
        }
    }

    let mut stats: Vec<(u8, u32, f32, f32, u32)> = Vec::new();
    // (channel, note count, duration-weighted avg key, weight, max polyphony)
    let mut overall_key = 0.0f32;
    let mut overall_weight = 0.0f32;
    for channel in &channels {
        let mut weighted_key = 0.0f32;
        let mut weight_sum = 0.0f32;
        let mut count = 0u32;
        let mut events: Vec<(u64, i32)> = Vec::new();
        for span in spans.iter().filter(|span| span.channel == *channel) {
            let duration = span.end.saturating_sub(span.start).max(1) as f32;
            let weight = duration * span.velocity;
            weighted_key += f32::from(span.key) * weight;
            weight_sum += weight;
            count += 1;
            events.push((span.start, 1));
            events.push((span.end, -1));
        }
        if weight_sum <= 0.0 || count == 0 {
            continue;
        }
        events.sort_by_key(|(tick, delta)| (*tick, *delta));
        let mut active = 0i32;
        let mut max_poly = 0u32;
        for (_, delta) in events {
            active += delta;
            max_poly = max_poly.max(active.max(0) as u32);
        }
        let avg_key = weighted_key / weight_sum;
        overall_key += avg_key * weight_sum;
        overall_weight += weight_sum;
        stats.push((*channel, count, avg_key, weight_sum, max_poly));
    }
    if stats.len() < 2 || overall_weight <= 0.0 {
        return None;
    }
    let overall_avg = overall_key / overall_weight;
    let mut best: Option<(u8, f32)> = None;
    for (channel, count, avg_key, _, max_poly) in stats {
        if count < 2 || max_poly > 2 {
            continue;
        }
        if avg_key < overall_avg + 2.0 {
            continue;
        }
        if best.is_none_or(|(_, best_key)| avg_key > best_key) {
            best = Some((channel, avg_key));
        }
    }
    best.map(|(channel, _)| channel)
}

fn guess(
    spans: &[Span],
    start: u64,
    end: u64,
    include_sevenths: bool,
    channel_weight: &[f32; 16],
) -> Option<String> {
    let mut weights = [0f32; 12];
    let mut total = 0f32;
    let mut max_note = 0f32;
    for span in spans {
        let channel = channel_weight
            .get(span.channel as usize)
            .copied()
            .unwrap_or(0.0);
        if channel <= 0.0 {
            continue;
        }
        let overlap = span.end.min(end).saturating_sub(span.start.max(start));
        if overlap == 0 {
            continue;
        }
        let weight = overlap as f32 * channel * span.velocity;
        weights[(span.key % 12) as usize] += weight;
        total += weight;
        max_note = max_note.max(weight);
    }
    if total <= 0.0 {
        return None;
    }

    // The bass note is the lowest pitch that is actually sustained enough to
    // matter (a short passing note below the chord must not rename it).
    let significant = (max_note * 0.20).max(1e-6);
    let mut bass_key: Option<u8> = None;
    for span in spans {
        let channel = channel_weight
            .get(span.channel as usize)
            .copied()
            .unwrap_or(0.0);
        if channel <= 0.0 {
            continue;
        }
        let overlap = span.end.min(end).saturating_sub(span.start.max(start));
        if overlap == 0 {
            continue;
        }
        let weight = overlap as f32 * channel * span.velocity;
        if weight < significant {
            continue;
        }
        bass_key = Some(match bass_key {
            Some(current) => current.min(span.key),
            None => span.key,
        });
    }
    let bass = bass_key.map(|key| (key % 12) as usize);

    let mut best: Option<(f32, usize, usize)> = None;
    for (quality_index, (_, intervals)) in QUALITIES.iter().enumerate() {
        if !include_sevenths && intervals.len() >= 4 {
            continue;
        }
        for root in 0..12usize {
            let mut covered = 0f32;
            for interval in intervals.iter() {
                covered += weights[(root + *interval as usize) % 12];
            }
            let coverage = covered / total;
            let outside = (total - covered).max(0.0) / total;
            // Root and the third/sus colour tone (plus the seventh for
            // seventh chords) are essential; an optional fifth may be absent.
            let essential: Vec<u8> = if intervals.len() >= 4 {
                vec![0, intervals[1], intervals[3]]
            } else {
                vec![0, intervals[1]]
            };
            let mut presence = 0f32;
            for interval in &essential {
                let weight = weights[(root + *interval as usize) % 12];
                presence += (weight / (total * 0.20)).min(1.0);
            }
            presence /= essential.len() as f32;
            let missing_penalty = 0.28 * (1.0 - presence);
            let mut score = coverage - 0.35 * outside - missing_penalty;
            if let Some(bass) = bass {
                if bass == root {
                    score += 0.04;
                } else if intervals
                    .iter()
                    .any(|interval| (root + *interval as usize) % 12 == bass)
                {
                    score += 0.01;
                } else {
                    score -= 0.03;
                }
            }
            if best.is_none_or(|(best_score, _, _)| score > best_score) {
                best = Some((score, root, quality_index));
            }
        }
    }

    // The user asked for a guess in every window that contains notes: keep
    // the best candidate even when its confidence is low. Only silent windows
    // return `None`.
    let (_, root, quality) = best?;
    let (suffix, intervals) = QUALITIES[quality];
    let mut symbol = format!("{}{}", ROOTS[root], suffix);
    if let Some(bass) = bass
        && bass != root
        && intervals
            .iter()
            .any(|interval| (root + *interval as usize) % 12 == bass)
    {
        symbol.push('/');
        symbol.push_str(ROOTS[bass]);
    }
    Some(symbol)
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
            has_video: false,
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

    #[test]
    fn sparse_windows_always_produce_a_guess() {
        let channels = [true; 16];
        // A single C note is still guessed as C major rather than left blank.
        let song = song_with(&[(0, 60, 0, 384)], 384);
        let found = detect(&song, DetectWindow::Bar, &channels, true);
        assert_eq!(found[0].chord.as_deref(), Some("C"));

        // Two non-chord tones still produce the best-scoring candidate.
        let song = song_with(&[(0, 61, 0, 384), (0, 66, 0, 384)], 384);
        let found = detect(&song, DetectWindow::Bar, &channels, true);
        assert!(found[0].chord.is_some());
    }

    #[test]
    fn inversions_are_written_as_slash_chords() {
        let channels = [true; 16];
        // C major first inversion: E3 G3 C4.
        let song = song_with(&[(0, 52, 0, 384), (0, 55, 0, 384), (0, 60, 0, 384)], 384);
        let found = detect(&song, DetectWindow::Bar, &channels, true);
        assert_eq!(found[0].chord.as_deref(), Some("C/E"));

        // G major first inversion: B3 D4 G4.
        let song = song_with(&[(0, 59, 0, 384), (0, 62, 0, 384), (0, 67, 0, 384)], 384);
        let found = detect(&song, DetectWindow::Bar, &channels, true);
        assert_eq!(found[0].chord.as_deref(), Some("G/B"));
    }

    #[test]
    fn melody_channel_is_detected_and_suppressed() {
        let channels = [true; 16];
        // Channel 1: C major chord (polyphonic). Channel 2: monophonic high
        // melody with non-chord tones.
        let song = song_with(
            &[
                (0, 60, 0, 384),
                (0, 64, 0, 384),
                (0, 67, 0, 384),
                (1, 74, 0, 192),
                (1, 78, 192, 384),
            ],
            384,
        );
        let spans = note_spans(&song, &channels);
        assert_eq!(detect_melody_channel(None, &spans), Some(1));
        let found = detect(&song, DetectWindow::Bar, &channels, true);
        assert_eq!(found[0].chord.as_deref(), Some("C"));

        // Explicit 1-based vocal channel wins even if its register is low.
        let song = song_with(
            &[
                (0, 60, 0, 384),
                (0, 64, 0, 384),
                (0, 67, 0, 384),
                (1, 50, 0, 192),
                (1, 53, 192, 384),
            ],
            384,
        );
        let spans = note_spans(&song, &channels);
        assert_eq!(detect_melody_channel(None, &spans), None);
        assert_eq!(detect_melody_channel(Some(2), &spans), Some(1));
    }

    #[test]
    fn chord_only_channel_is_not_mistaken_for_melody() {
        let channels = [true; 16];
        let song = song_with(
            &[
                (0, 60, 0, 384),
                (0, 64, 0, 384),
                (0, 67, 0, 384),
                (1, 48, 0, 384),
            ],
            384,
        );
        let spans = note_spans(&song, &channels);
        assert_eq!(detect_melody_channel(None, &spans), None);
    }
}
