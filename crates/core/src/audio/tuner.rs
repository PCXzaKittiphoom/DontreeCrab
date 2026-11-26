//! Drum notes shown in the separate Tuner window.
//!
//! The order is the user-facing order in the window: the high toms come first,
//! followed by the floor toms. `image` is the file number in
//! `assets/drums/<image>.png`.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DrumTunerNote {
    /// General MIDI percussion note number.
    pub note: u8,
    /// Name shown next to the note number.
    pub name: &'static str,
    /// Number of the icon in `assets/drums`.
    pub image: u8,
}

pub const DRUM_TUNER_NOTES: [DrumTunerNote; 19] = [
    DrumTunerNote {
        note: 35,
        name: "Acoustic Bass Drum",
        image: 1,
    },
    DrumTunerNote {
        note: 36,
        name: "Electric Bass Drum",
        image: 1,
    },
    DrumTunerNote {
        note: 37,
        name: "Side Stick",
        image: 14,
    },
    DrumTunerNote {
        note: 31,
        name: "Drum sticks",
        image: 2,
    },
    DrumTunerNote {
        note: 34,
        name: "Metronome Bell",
        image: 2,
    },
    DrumTunerNote {
        note: 38,
        name: "Acoustic Snare",
        image: 2,
    },
    DrumTunerNote {
        note: 40,
        name: "Electric Snare",
        image: 2,
    },
    DrumTunerNote {
        note: 56,
        name: "Cowbell",
        image: 5,
    },
    DrumTunerNote {
        note: 50,
        name: "High Tom",
        image: 3,
    },
    DrumTunerNote {
        note: 48,
        name: "High-Mid Tom",
        image: 3,
    },
    DrumTunerNote {
        note: 47,
        name: "Low-Mid Tom",
        image: 3,
    },
    DrumTunerNote {
        note: 45,
        name: "Low Tom",
        image: 3,
    },
    DrumTunerNote {
        note: 43,
        name: "High Floor Tom",
        image: 10,
    },
    DrumTunerNote {
        note: 41,
        name: "Low Floor Tom",
        image: 10,
    },
    DrumTunerNote {
        note: 60,
        name: "High Bongo",
        image: 15,
    },
    DrumTunerNote {
        note: 61,
        name: "Low Bongo",
        image: 15,
    },
    DrumTunerNote {
        note: 62,
        name: "Mute High Conga",
        image: 7,
    },
    DrumTunerNote {
        note: 63,
        name: "Open High Conga",
        image: 7,
    },
    DrumTunerNote {
        note: 64,
        name: "Low Conga",
        image: 7,
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn tuner_notes_are_unique_and_cover_the_requested_rows() {
        let mut seen = HashSet::new();
        for note in DRUM_TUNER_NOTES {
            assert!(seen.insert(note.note), "duplicate note {}", note.note);
            assert!(!note.name.is_empty());
        }
        assert_eq!(seen.len(), 19);
        assert!(seen.contains(&31));
        assert!(seen.contains(&64));
    }

    #[test]
    fn toms_use_the_requested_order() {
        let notes: Vec<u8> = DRUM_TUNER_NOTES.iter().map(|note| note.note).collect();
        let toms = &notes[8..14];
        assert_eq!(toms, &[50, 48, 47, 45, 43, 41]);
    }

    #[test]
    fn images_exist_in_the_drum_icon_set() {
        let known = [1, 2, 3, 5, 7, 10, 14, 15];
        for note in DRUM_TUNER_NOTES {
            assert!(known.contains(&note.image), "note {}", note.note);
        }
    }
}
