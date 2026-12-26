//! Chord symbols taken from MIDI text events and their bar/beat layout.
//!
//! Karaoke MIDI files usually carry one chord per `Text` meta event, placed on
//! the beat where the chord changes. This module validates those symbols,
//! maps their ticks to bars/beats with the song's time signatures, and builds
//! the five-box labels used by the chord display.

use std::collections::BTreeMap;

use crate::meter::MeterMap;
use crate::model::{MetaTextKind, Song};
use crate::tempo::TempoMap;
use crate::text::{EncodingChoice, decode};

/// One validated chord event from a MIDI text event.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ChordEvent {
    pub tick: u64,
    pub at_us: u64,
    /// Canonical chord symbol (`Am`, `F#m7`, `C/E`, ...).
    pub text: String,
}

/// One box of the chord display.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChordBox {
    /// 1-based bar number.
    pub bar: u32,
    /// `C`, `F|G`, `%`, or `-`.
    pub label: String,
}

/// Chords grouped by bar, with the five-box window logic.
#[derive(Debug, Clone)]
pub struct ChordSheet {
    /// Bars that contain at least one chord. Empty bars are simply absent.
    bars: BTreeMap<u32, BarChords>,
    last_bar: u32,
    meter: MeterMap,
    tempo: TempoMap,
}

#[derive(Debug, Clone)]
struct BarChords {
    /// `(0-based beat, chord)`, sorted by beat.
    chords: Vec<(u32, String)>,
    /// Numerator of the time signature active in this bar.
    beats: u32,
}

/// Extract and validate the chord symbols in a parsed MIDI document.
pub fn extract(doc: &crate::midi::MidiDoc, encoding: EncodingChoice) -> Vec<ChordEvent> {
    let mut chords = Vec::new();
    for event in &doc.text_events {
        // Chord charts use Text events; markers are accepted as well because
        // some exporters write them there. Lyrics and track names are not
        // chord sources.
        if !matches!(event.kind, MetaTextKind::Text | MetaTextKind::Marker) {
            continue;
        }
        let text = decode(&event.raw, encoding);
        let Some(text) = canonical_chord(&text) else {
            continue;
        };
        chords.push(ChordEvent {
            tick: event.tick,
            at_us: event.at_us,
            text,
        });
    }
    chords.sort_by_key(|chord| chord.tick);
    chords
}

/// True when `text` is a chord symbol such as `C`, `Am`, `F#m7`, `Bb`, `C/E`.
pub fn is_chord_symbol(text: &str) -> bool {
    parse_chord(text).is_some()
}

/// Canonical spelling of a chord symbol, or `None` when it is not a chord.
pub fn canonical_chord(text: &str) -> Option<String> {
    let parts = parse_chord(text)?;
    Some(parts.render())
}

/// Transpose a chord symbol by semitones, keeping its quality and bass.
///
/// Chords that cannot be parsed are returned unchanged.
pub fn transpose_symbol(text: &str, semitones: i32) -> String {
    let semitones = semitones.rem_euclid(12);
    if semitones == 0 {
        return text.to_owned();
    }
    let Some(mut parts) = parse_chord(text) else {
        return text.to_owned();
    };
    let prefer_flat = parts.root.accidental < 0 || text.contains('b');
    parts.root = parts.root.transposed(semitones, prefer_flat);
    if let Some(bass) = parts.bass {
        parts.bass = Some(bass.transposed(semitones, prefer_flat));
    }
    parts.render()
}

impl ChordSheet {
    pub fn new(song: &Song) -> Self {
        let meter = MeterMap::new(song.ticks_per_quarter, song.time_signatures.clone());
        let end_tick = song.tempo_map.us_to_tick(song.duration_us);
        let last_bar = if song.duration_us == 0 {
            1
        } else {
            meter
                .position_at_tick(end_tick.saturating_sub(1))
                .bar
                .max(1)
        };

        let mut bars: BTreeMap<u32, BarChords> = BTreeMap::new();
        for chord in &song.chords {
            let position = snap_to_beat(&meter, chord.tick);
            if position.bar > last_bar {
                continue;
            }
            let entry = bars.entry(position.bar).or_insert_with(|| BarChords {
                chords: Vec::new(),
                beats: position.beats_per_bar.max(1),
            });
            entry.beats = position.beats_per_bar.max(1);
            // Later events at the same beat win.
            match entry
                .chords
                .binary_search_by_key(&position.beat, |(beat, _)| *beat)
            {
                Ok(index) => entry.chords[index].1 = chord.text.clone(),
                Err(index) => entry
                    .chords
                    .insert(index, (position.beat, chord.text.clone())),
            }
        }

        Self {
            bars,
            last_bar,
            meter,
            tempo: song.tempo_map.clone(),
        }
    }

    /// Last bar of the song.
    pub fn last_bar(&self) -> u32 {
        self.last_bar
    }

    /// Whether the song contains any chord events.
    pub fn is_empty(&self) -> bool {
        self.bars.is_empty()
    }

    /// Bar number at a playback position.
    pub fn bar_at_us(&self, at_us: u64) -> u32 {
        let tick = self.tempo.us_to_tick(at_us);
        self.meter.position_at_tick(tick).bar
    }

    /// The five bars shown for `current_bar`, in display order.
    ///
    /// The fifth box is the end of the current five-bar block. While the
    /// playhead sits on that box the first four boxes preview the next block,
    /// as in the reference chord display.
    pub fn window(&self, current_bar: u32, transpose: i32) -> [ChordBox; 5] {
        let current = current_bar.clamp(1, self.last_bar.max(1));
        let block = (current - 1) / 5;
        let anchor = (block + 1) * 5;
        let first = anchor.saturating_sub(4);
        let bars = if current == anchor {
            [anchor + 1, anchor + 2, anchor + 3, anchor + 4, anchor]
        } else {
            [first, first + 1, first + 2, first + 3, anchor]
        };

        std::array::from_fn(|index| {
            let bar = bars[index];
            ChordBox {
                bar,
                label: self.bar_label(bar, transpose, index == 0),
            }
        })
    }

    /// Four-box variant of [`Self::window`], grouped in blocks of four bars.
    ///
    /// While playing bars 1..3 the boxes show 1..4; on bar 4 they preview the
    /// next block and keep bar 4 at the end (`6,7,8,4` style -> for 4 boxes:
    /// `5,6,7,4`), then bar 5 shows `5,6,7,8`, and so on. As in the five-box
    /// window, the first box always shows a literal chord (never `%`) so the
    /// user can always tell what chord is playing.
    pub fn window4(&self, current_bar: u32, transpose: i32) -> [ChordBox; 4] {
        let current = current_bar.clamp(1, self.last_bar.max(1));
        let block = (current - 1) / 4;
        let anchor = (block + 1) * 4;
        let first = anchor.saturating_sub(3);
        let bars = if current == anchor {
            [anchor + 1, anchor + 2, anchor + 3, anchor]
        } else {
            [first, first + 1, first + 2, anchor]
        };
        std::array::from_fn(|index| {
            let bar = bars[index];
            ChordBox {
                bar,
                label: self.bar_label(bar, transpose, index == 0),
            }
        })
    }

    /// Two-box variant of [`Self::window`], grouped in blocks of two bars.
    ///
    /// While playing the first bar of a block the boxes show the pair; on the
    /// second bar they preview the next block and keep the current bar at the
    /// end (`3,2` style), then bar 3 shows `3,4`, and so on. The first box
    /// always shows a literal chord (never `%`).
    pub fn window2(&self, current_bar: u32, transpose: i32) -> [ChordBox; 2] {
        let current = current_bar.clamp(1, self.last_bar.max(1));
        let block = (current - 1) / 2;
        let anchor = (block + 1) * 2;
        let first = anchor.saturating_sub(1);
        let bars = if current == anchor {
            [anchor + 1, anchor]
        } else {
            [first, anchor]
        };
        std::array::from_fn(|index| {
            let bar = bars[index];
            ChordBox {
                bar,
                label: self.bar_label(bar, transpose, index == 0),
            }
        })
    }

    /// Label for one bar. `first_box` forces the literal chord (never `%`) so
    /// the first box of the window always tells the user what is playing.
    fn bar_label(&self, bar: u32, transpose: i32, first_box: bool) -> String {
        if bar == 0 || bar > self.last_bar {
            return "-".to_owned();
        }
        let Some(chords) = self.bars.get(&bar) else {
            return "-".to_owned();
        };
        if chords.chords.is_empty() {
            return "-".to_owned();
        }

        if chords.chords.len() == 1 {
            let chord = &chords.chords[0].1;
            if !first_box
                && self
                    .previous_chord(bar)
                    .is_some_and(|prev| prev == chord.as_str())
            {
                return "%".to_owned();
            }
            return transpose_symbol(chord, transpose);
        }

        // One slot per beat when the last chord lands on the last beat; dashes
        // show the empty beats. Otherwise the chords are listed compactly.
        let last_beat = chords.chords.last().map(|(beat, _)| *beat).unwrap_or(0);
        let beats = chords.beats.max(1);
        let fill = last_beat + 1 >= beats;
        let slot_count = if fill {
            beats as usize
        } else {
            chords.chords.len()
        };

        let mut slots: Vec<Option<&str>> = vec![None; slot_count];
        if fill {
            for (beat, chord) in &chords.chords {
                if let Some(slot) = slots.get_mut(*beat as usize) {
                    *slot = Some(chord.as_str());
                }
            }
        } else {
            for (index, (_, chord)) in chords.chords.iter().enumerate() {
                slots[index] = Some(chord.as_str());
            }
        }

        let mut previous: Option<&str> = None;
        let mut out = Vec::with_capacity(slots.len());
        for slot in slots {
            match slot {
                None => out.push("-".to_owned()),
                Some(chord) => {
                    if previous.is_some_and(|prev| prev == chord) {
                        out.push("%".to_owned());
                    } else {
                        out.push(transpose_symbol(chord, transpose));
                    }
                    previous = Some(chord);
                }
            }
        }
        out.join("|")
    }

    /// Last chord of the previous bar that has chords.
    fn previous_chord(&self, bar: u32) -> Option<&str> {
        self.bars
            .range(..bar)
            .next_back()
            .and_then(|(_, chords)| chords.chords.last())
            .map(|(_, chord)| chord.as_str())
    }
}

struct Position {
    bar: u32,
    /// 0-based beat.
    beat: u32,
    beats_per_bar: u32,
}

fn snap_to_beat(meter: &MeterMap, tick: u64) -> Position {
    let mut position = meter.position_at_tick(tick);
    // Chord text is sometimes written a tick or two before the beat.
    if position.beat_fraction >= 0.875 {
        if position.beat < position.beats_per_bar {
            position.beat += 1;
        } else {
            let next = meter.next_bar_tick(tick);
            position = meter.position_at_tick(next);
        }
    }
    Position {
        bar: position.bar,
        beat: position.beat.saturating_sub(1),
        beats_per_bar: position.beats_per_bar,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Note {
    /// `A`..`G`, upper-case.
    letter: char,
    /// -1 flat, 0 natural, +1 sharp.
    accidental: i8,
}

impl Note {
    fn transposed(self, semitones: i32, prefer_flat: bool) -> Self {
        const SHARP: [&str; 12] = [
            "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
        ];
        const FLAT: [&str; 12] = [
            "C", "Db", "D", "Eb", "E", "F", "Gb", "G", "Ab", "A", "Bb", "B",
        ];
        let index = note_index(self.letter, self.accidental).unwrap_or(0);
        let value = (index + semitones).rem_euclid(12) as usize;
        let name = if prefer_flat {
            FLAT[value]
        } else {
            SHARP[value]
        };
        parse_note(name).unwrap().0
    }
}

#[derive(Debug, Clone)]
struct ChordParts {
    root: Note,
    suffix: String,
    bass: Option<Note>,
}

impl ChordParts {
    fn render(&self) -> String {
        let mut out = String::new();
        out.push(self.root.letter);
        match self.root.accidental {
            -1 => out.push('b'),
            1 => out.push('#'),
            _ => {}
        }
        out.push_str(&self.suffix);
        if let Some(bass) = self.bass {
            out.push('/');
            out.push(bass.letter);
            match bass.accidental {
                -1 => out.push('b'),
                1 => out.push('#'),
                _ => {}
            }
        }
        out
    }
}

fn parse_chord(text: &str) -> Option<ChordParts> {
    let text = text
        .trim()
        .replace('\u{266f}', "#")
        .replace('\u{266d}', "b");
    if text.is_empty() || text.len() > 16 {
        return None;
    }
    if text.chars().any(|ch| ch.is_whitespace() || ch.is_control()) {
        return None;
    }
    let chars: Vec<char> = text.chars().collect();
    let (root, index) = parse_note_at(&chars, 0)?;

    // A slash followed by a note at the very end is a bass note; anything else
    // (for example `6/9`) stays part of the quality suffix.
    let mut bass = None;
    let mut suffix_end = chars.len();
    let mut probe = index;
    while probe < chars.len() {
        if chars[probe] == '/' {
            if let Some((note, end)) = parse_note_at(&chars, probe + 1)
                && end == chars.len()
            {
                bass = Some(note);
                suffix_end = probe;
                break;
            }
        }
        probe += 1;
    }
    let suffix: String = chars[index..suffix_end].iter().collect();
    if !valid_suffix(&suffix) {
        return None;
    }

    Some(ChordParts { root, suffix, bass })
}

fn parse_note_at(chars: &[char], index: usize) -> Option<(Note, usize)> {
    let letter = *chars.get(index)?;
    let letter = letter.to_ascii_uppercase();
    if !matches!(letter, 'A'..='G') {
        return None;
    }
    let mut accidental = 0i8;
    let mut end = index + 1;
    if let Some(next) = chars.get(end) {
        match next {
            '#' => {
                accidental = 1;
                end += 1;
            }
            'b' => {
                accidental = -1;
                end += 1;
            }
            _ => {}
        }
    }
    Some((Note { letter, accidental }, end))
}

fn parse_note(text: &str) -> Option<(Note, usize)> {
    let chars: Vec<char> = text.chars().collect();
    parse_note_at(&chars, 0)
}

fn note_index(letter: char, accidental: i8) -> Option<i32> {
    let base = match letter {
        'C' => 0,
        'D' => 2,
        'E' => 4,
        'F' => 5,
        'G' => 7,
        'A' => 9,
        'B' => 11,
        _ => return None,
    };
    Some((base + i32::from(accidental)).rem_euclid(12))
}

/// Quality suffixes used by chord charts.
///
/// Only these tokens are accepted so ordinary text events (lyrics, comments,
/// track names) are not mistaken for chords.
fn valid_suffix(mut rest: &str) -> bool {
    const TOKENS: &[&str] = &[
        "maj", "min", "dim", "aug", "sus", "add", "omit", "no", "m", "M", "\u{00b0}", "\u{00f8}",
    ];
    while !rest.is_empty() {
        if let Some(token) = TOKENS.iter().find(|token| rest.starts_with(**token)) {
            rest = &rest[token.len()..];
            continue;
        }
        let Some(ch) = rest.chars().next() else {
            return false;
        };
        if ch.is_ascii_digit() || matches!(ch, '#' | 'b' | '+' | '-' | '(' | ')' | '/' | '.') {
            rest = &rest[ch.len_utf8()..];
        } else {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::SourceFormat;

    fn song(division: u16, duration_us: u64, chords: &[(u64, &str)]) -> Song {
        Song {
            format: SourceFormat::Midi,
            title: None,
            artist: None,
            key: None,
            language: None,
            info: Vec::new(),
            tempo_map: TempoMap::new(division),
            time_signatures: Vec::new(),
            ticks_per_quarter: division,
            bpm: 120.0,
            duration_us,
            track_count: 1,
            has_video: false,
            events: Vec::new(),
            lyric_lines: Vec::new(),
            chords: chords
                .iter()
                .map(|(tick, text)| ChordEvent {
                    tick: *tick,
                    at_us: 0,
                    text: (*text).to_owned(),
                })
                .collect(),
            vocal_channel: None,
            vocal_right: false,
            media_stereo: false,
            vocal_auto: false,
            year: None,
            creator: None,
        }
    }

    #[test]
    fn accepts_chord_symbols_and_rejects_text() {
        for symbol in ["C", "Am", "F#m7", "Bb", "G/B", "Cadd9", "Dsus4", "Em7b5"] {
            assert!(is_chord_symbol(symbol), "{symbol}");
        }
        for text in [
            "Hello",
            "Chorus",
            "LyrHdr1payload",
            "C major",
            "track 1",
            "N.C.",
            "@T",
        ] {
            assert!(!is_chord_symbol(text), "{text}");
        }
    }

    #[test]
    fn transposes_roots_and_bass_notes() {
        assert_eq!(transpose_symbol("C", 2), "D");
        assert_eq!(transpose_symbol("Am", 2), "Bm");
        assert_eq!(transpose_symbol("F#m7", 1), "Gm7");
        assert_eq!(transpose_symbol("Bb", 2), "C");
        assert_eq!(transpose_symbol("G/B", 2), "A/C#");
        assert_eq!(transpose_symbol("C/E", 2), "D/F#");
        assert_eq!(transpose_symbol("Am", 12), "Am");
    }

    #[test]
    fn maps_chords_to_bars_and_beats() {
        // 96 PPQN, 4/4: 384 ticks per bar, 96 per beat.
        let sheet = ChordSheet::new(&song(
            96,
            14 * 384 * 500_000 / 96,
            &[(0, "C"), (1728, "Bm"), (4799, "G")],
        ));
        let first = sheet.window(1, 0);
        assert_eq!(first[0].label, "C");
        // Bar 5 has only Bm, so its box shows the literal chord.
        assert_eq!(first[4].bar, 5);
        assert_eq!(first[4].label, "Bm");

        // 4799 is one tick before beat 2 of bar 13; it snaps to that beat.
        let block = sheet.window(13, 0);
        assert_eq!(block[2].bar, 13);
        assert_eq!(block[2].label, "G");
    }

    #[test]
    fn lists_multiple_chords_and_uses_percent_for_repeats() {
        let sheet = ChordSheet::new(&song(
            96,
            8 * 384 * 500_000 / 96,
            &[
                (0, "C"),
                (384, "Am"),
                (768, "F"),
                (864, "G"),
                (1152, "G"),
                (1536, "G"),
            ],
        ));
        let window = sheet.window(1, 0);
        assert_eq!(window[0].label, "C");
        assert_eq!(window[1].label, "Am");
        assert_eq!(window[2].label, "F|G");
        assert_eq!(window[3].label, "%");
        assert_eq!(window[4].label, "%");
    }

    #[test]
    fn beat_four_expands_to_full_columns() {
        let sheet = ChordSheet::new(&song(96, 4 * 384 * 500_000 / 96, &[(0, "F"), (288, "C")]));
        assert_eq!(sheet.window(1, 0)[0].label, "F|-|-|C");
    }

    #[test]
    fn beats_within_a_bar_repeat_with_percent() {
        let sheet = ChordSheet::new(&song(
            96,
            4 * 384 * 500_000 / 96,
            &[(0, "F"), (96, "F"), (192, "F"), (288, "C")],
        ));
        assert_eq!(sheet.window(1, 0)[0].label, "F|%|%|C");
    }

    #[test]
    fn empty_bars_are_dashes_and_do_not_break_percent() {
        let sheet = ChordSheet::new(&song(
            96,
            6 * 384 * 500_000 / 96,
            &[(0, "C"), (2 * 384, "C")],
        ));
        let window = sheet.window(1, 0);
        assert_eq!(window[0].label, "C");
        assert_eq!(window[1].label, "-");
        assert_eq!(window[2].label, "%");
    }

    #[test]
    fn the_window_previews_the_next_block_on_the_fifth_bar() {
        let sheet = ChordSheet::new(&song(96, 20 * 384 * 500_000 / 96, &[(0, "C")]));
        let window = sheet.window(5, 0);
        assert_eq!(
            window.iter().map(|item| item.bar).collect::<Vec<_>>(),
            vec![6, 7, 8, 9, 5]
        );
        let window = sheet.window(6, 0);
        assert_eq!(
            window.iter().map(|item| item.bar).collect::<Vec<_>>(),
            vec![6, 7, 8, 9, 10]
        );
    }

    #[test]
    fn the_four_box_window_previews_the_next_block_on_the_fourth_bar() {
        let chords: Vec<(u64, &str)> = (0..20).map(|bar| (bar * 384, "C")).collect();
        let sheet = ChordSheet::new(&song(96, 20 * 384 * 500_000 / 96, &chords));
        let bars = |bar: u32| {
            sheet
                .window4(bar, 0)
                .iter()
                .map(|item| item.bar)
                .collect::<Vec<_>>()
        };
        assert_eq!(bars(1), vec![1, 2, 3, 4]);
        assert_eq!(bars(3), vec![1, 2, 3, 4]);
        assert_eq!(bars(4), vec![5, 6, 7, 4]);
        assert_eq!(bars(5), vec![5, 6, 7, 8]);
        assert_eq!(bars(8), vec![9, 10, 11, 8]);
        assert_eq!(bars(9), vec![9, 10, 11, 12]);

        // At the block boundary the first box shows the literal chord, not
        // `%`, so the user always sees which chord is playing.
        let wrap = sheet.window4(4, 0);
        assert_eq!(
            wrap.iter()
                .map(|item| item.label.as_str())
                .collect::<Vec<_>>(),
            vec!["C", "%", "%", "%"]
        );
        let next = sheet.window4(5, 0);
        assert_eq!(
            next.iter()
                .map(|item| item.label.as_str())
                .collect::<Vec<_>>(),
            vec!["C", "%", "%", "%"]
        );
    }

    #[test]
    fn the_two_box_window_previews_the_next_block_on_the_second_bar() {
        let chords: Vec<(u64, &str)> = (0..10).map(|bar| (bar * 384, "C")).collect();
        let sheet = ChordSheet::new(&song(96, 10 * 384 * 500_000 / 96, &chords));
        let bars = |bar: u32| {
            sheet
                .window2(bar, 0)
                .iter()
                .map(|item| item.bar)
                .collect::<Vec<_>>()
        };
        assert_eq!(bars(1), vec![1, 2]);
        assert_eq!(bars(2), vec![3, 2]);
        assert_eq!(bars(3), vec![3, 4]);
        assert_eq!(bars(4), vec![5, 4]);
        assert_eq!(bars(5), vec![5, 6]);
        let wrap = sheet.window2(2, 0);
        assert_eq!(
            wrap.iter()
                .map(|item| item.label.as_str())
                .collect::<Vec<_>>(),
            vec!["C", "%"]
        );
    }

    #[test]
    fn bars_past_the_song_end_are_dashes() {
        let sheet = ChordSheet::new(&song(96, 2 * 384 * 500_000 / 96, &[(0, "C")]));
        let window = sheet.window(6, 0);
        assert!(window[2..].iter().all(|item| item.label == "-"));
    }
}
