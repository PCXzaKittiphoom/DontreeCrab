//! Live MIDI state shared between the audio thread and the controller UI.
//!
//! The audio callback writes with relaxed atomics; the UI reads a snapshot at
//! its own pace. Nothing here locks, so the render callback never waits.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicI16, AtomicU8, AtomicU16, AtomicU64, Ordering};
use std::time::Instant;

pub const CHANNELS: usize = 16;
pub const NOTES: usize = 128;

/// Recent note events kept for the real-time drum/bass visualizers.
const LIVE_NOTE_CAPACITY: usize = 2048;

/// One actual note-on/note-off played by a stream, stamped on the monotonic
/// live-visualizer clock. The key is already mapped/transposed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LiveNoteEvent {
    pub at_us: u64,
    pub channel: u8,
    pub note: u8,
    pub velocity: u8,
    pub program: u8,
    pub on: bool,
}

/// Reader position in a [`MidiMonitor`]'s live note-event ring.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoteEventCursor {
    epoch: u64,
    next: u64,
    started: bool,
}

struct NoteEventSlot {
    at_us: AtomicU64,
    data: AtomicU64,
}

impl Default for NoteEventSlot {
    fn default() -> Self {
        Self {
            at_us: AtomicU64::new(0),
            data: AtomicU64::new(0),
        }
    }
}

/// Monotonic microsecond clock shared by audio producers and visualizer UI.
pub fn live_note_time_us() -> u64 {
    static ORIGIN: OnceLock<Instant> = OnceLock::new();
    let origin = ORIGIN.get_or_init(Instant::now);
    origin.elapsed().as_micros().min(u64::MAX as u128) as u64
}

/// Per-channel state shown by the MIDI Controller.
pub struct MidiMonitor {
    volume: [AtomicU8; CHANNELS],
    program: [AtomicU8; CHANNELS],
    bank: [AtomicU8; CHANNELS],
    pan: [AtomicU8; CHANNELS],
    reverb: [AtomicU8; CHANNELS],
    chorus: [AtomicU8; CHANNELS],
    bend: [AtomicI16; CHANNELS],
    modulation: [AtomicU8; CHANNELS],
    velocity: [AtomicU8; CHANNELS],
    muted: AtomicU16,
    /// For each note, a bitmask of the channels currently sounding it.
    notes: [AtomicU16; NOTES],
    /// Lock-free ring of recent note-ons/offs for real-time visualizers.
    note_events: [NoteEventSlot; LIVE_NOTE_CAPACITY],
    note_event_write: AtomicU64,
    note_event_epoch: AtomicU64,
    note_event_start: AtomicU64,
}

impl Default for MidiMonitor {
    fn default() -> Self {
        Self {
            volume: std::array::from_fn(|_| AtomicU8::new(100)),
            program: std::array::from_fn(|_| AtomicU8::new(0)),
            bank: std::array::from_fn(|_| AtomicU8::new(0)),
            pan: std::array::from_fn(|_| AtomicU8::new(64)),
            reverb: std::array::from_fn(|_| AtomicU8::new(40)),
            chorus: std::array::from_fn(|_| AtomicU8::new(0)),
            bend: std::array::from_fn(|_| AtomicI16::new(0)),
            modulation: std::array::from_fn(|_| AtomicU8::new(0)),
            velocity: std::array::from_fn(|_| AtomicU8::new(0)),
            muted: AtomicU16::new(0),
            notes: std::array::from_fn(|_| AtomicU16::new(0)),
            note_events: std::array::from_fn(|_| NoteEventSlot::default()),
            note_event_write: AtomicU64::new(0),
            note_event_epoch: AtomicU64::new(0),
            note_event_start: AtomicU64::new(0),
        }
    }
}

/// A copy of the monitor for one UI frame.
#[derive(Clone)]
pub struct MidiMonitorSnapshot {
    pub volume: [u8; CHANNELS],
    pub program: [u8; CHANNELS],
    pub bank: [u8; CHANNELS],
    pub pan: [u8; CHANNELS],
    pub reverb: [u8; CHANNELS],
    pub chorus: [u8; CHANNELS],
    pub bend: [i16; CHANNELS],
    pub modulation: [u8; CHANNELS],
    pub velocity: [u8; CHANNELS],
    pub muted: u16,
    pub notes: [u16; NOTES],
}

impl Default for MidiMonitorSnapshot {
    fn default() -> Self {
        Self {
            volume: [100; CHANNELS],
            program: [0; CHANNELS],
            bank: [0; CHANNELS],
            pan: [64; CHANNELS],
            reverb: [40; CHANNELS],
            chorus: [0; CHANNELS],
            bend: [0; CHANNELS],
            modulation: [0; CHANNELS],
            velocity: [0; CHANNELS],
            muted: 0,
            notes: [0; NOTES],
        }
    }
}

impl MidiMonitor {
    pub fn note_on(&self, channel: u8, note: u8, velocity: u8) {
        if channel < CHANNELS as u8 && note < NOTES as u8 {
            self.notes[note as usize].fetch_or(1 << channel, Ordering::Relaxed);
            self.velocity[channel as usize].store(velocity.min(127), Ordering::Relaxed);
            let program = self.program[channel as usize].load(Ordering::Relaxed);
            self.push_live_note(channel, note, velocity.min(127), program, true);
        }
    }

    pub fn note_off(&self, channel: u8, note: u8) {
        if channel < CHANNELS as u8 && note < NOTES as u8 {
            self.notes[note as usize].fetch_and(!(1 << channel), Ordering::Relaxed);
            let program = self.program[channel as usize].load(Ordering::Relaxed);
            self.push_live_note(channel, note, 0, program, false);
        }
    }

    /// Record a played/mixed note for visualizers without changing the
    /// controller's active-note state (used for MKG Live audio channels).
    pub fn visual_note_event(&self, channel: u8, note: u8, velocity: u8, program: u8, on: bool) {
        self.push_live_note(channel, note, velocity, program, on);
    }

    fn push_live_note(&self, channel: u8, note: u8, velocity: u8, program: u8, on: bool) {
        if channel >= CHANNELS as u8 || note >= NOTES as u8 {
            return;
        }
        let seq = self.note_event_write.load(Ordering::Relaxed);
        let index = (seq as usize) % LIVE_NOTE_CAPACITY;
        let data = u64::from(channel)
            | (u64::from(note) << 8)
            | (u64::from(velocity.min(127)) << 16)
            | (u64::from(program.min(127)) << 24)
            | (u64::from(on) << 63);
        let slot = &self.note_events[index];
        slot.data.store(data, Ordering::Relaxed);
        slot.at_us.store(live_note_time_us(), Ordering::Relaxed);
        self.note_event_write
            .store(seq.wrapping_add(1), Ordering::Release);
    }

    pub fn set_volume(&self, channel: u8, value: u8) {
        if channel < CHANNELS as u8 {
            self.volume[channel as usize].store(value.min(127), Ordering::Relaxed);
        }
    }

    pub fn set_program(&self, channel: u8, program: u8) {
        if channel < CHANNELS as u8 {
            self.program[channel as usize].store(program.min(127), Ordering::Relaxed);
        }
    }

    pub fn set_bank(&self, channel: u8, value: u8) {
        if channel < CHANNELS as u8 {
            self.bank[channel as usize].store(value.min(127), Ordering::Relaxed);
        }
    }

    pub fn set_pan(&self, channel: u8, value: u8) {
        if channel < CHANNELS as u8 {
            self.pan[channel as usize].store(value.min(127), Ordering::Relaxed);
        }
    }

    pub fn set_reverb(&self, channel: u8, value: u8) {
        if channel < CHANNELS as u8 {
            self.reverb[channel as usize].store(value.min(127), Ordering::Relaxed);
        }
    }

    pub fn set_chorus(&self, channel: u8, value: u8) {
        if channel < CHANNELS as u8 {
            self.chorus[channel as usize].store(value.min(127), Ordering::Relaxed);
        }
    }

    pub fn set_bend(&self, channel: u8, value: i16) {
        if channel < CHANNELS as u8 {
            self.bend[channel as usize].store(value.clamp(-8192, 8191), Ordering::Relaxed);
        }
    }

    pub fn set_modulation(&self, channel: u8, value: u8) {
        if channel < CHANNELS as u8 {
            self.modulation[channel as usize].store(value.min(127), Ordering::Relaxed);
        }
    }

    pub fn set_muted_mask(&self, mask: u16) {
        self.muted.store(mask, Ordering::Relaxed);
    }

    /// Clear one channel's sounding notes and velocity.
    pub fn clear_channel(&self, channel: u8) {
        if channel >= CHANNELS as u8 {
            return;
        }
        let bit = 1u16 << channel;
        let program = self.program[channel as usize].load(Ordering::Relaxed);
        for (note, value) in self.notes.iter().enumerate() {
            if value.fetch_and(!bit, Ordering::Relaxed) & bit != 0 {
                self.push_live_note(channel, note as u8, 0, program, false);
            }
        }
        self.velocity[channel as usize].store(0, Ordering::Relaxed);
    }

    /// Clear sounding notes and their velocities (seek, stop, new song).
    pub fn clear_notes(&self) {
        for note in &self.notes {
            note.store(0, Ordering::Relaxed);
        }
        for velocity in &self.velocity {
            velocity.store(0, Ordering::Relaxed);
        }
        // Start a fresh live-note epoch so visualizers drop stale states.
        let write = self.note_event_write.load(Ordering::Relaxed);
        self.note_event_start.store(write, Ordering::Relaxed);
        self.note_event_epoch.fetch_add(1, Ordering::Release);
    }

    /// Read new live note events into `out`. Returns `true` when the stream
    /// reset (seek/stop/new song), meaning the caller should also clear its
    /// visualizer state.
    pub fn drain_live_notes(
        &self,
        cursor: &mut NoteEventCursor,
        out: &mut Vec<LiveNoteEvent>,
    ) -> bool {
        let epoch = self.note_event_epoch.load(Ordering::Acquire);
        let write = self.note_event_write.load(Ordering::Acquire);
        let mut reset = false;
        if !cursor.started || cursor.epoch != epoch {
            cursor.started = true;
            cursor.epoch = epoch;
            cursor.next = self.note_event_start.load(Ordering::Relaxed);
            reset = true;
        }
        if write.wrapping_sub(cursor.next) > LIVE_NOTE_CAPACITY as u64 {
            cursor.next = write.wrapping_sub(LIVE_NOTE_CAPACITY as u64);
        }
        while cursor.next != write {
            let seq = cursor.next;
            let index = (seq as usize) % LIVE_NOTE_CAPACITY;
            let slot = &self.note_events[index];
            let data = slot.data.load(Ordering::Relaxed);
            let at_us = slot.at_us.load(Ordering::Relaxed);
            out.push(LiveNoteEvent {
                at_us,
                channel: (data & 0xFF) as u8,
                note: ((data >> 8) & 0xFF) as u8,
                velocity: ((data >> 16) & 0xFF) as u8,
                program: ((data >> 24) & 0xFF) as u8,
                on: (data >> 63) != 0,
            });
            cursor.next = seq.wrapping_add(1);
        }
        reset
    }

    /// Reset the channel state for a fresh song.
    pub fn reset(&self) {
        self.clear_notes();
        for volume in &self.volume {
            volume.store(100, Ordering::Relaxed);
        }
        for program in &self.program {
            program.store(0, Ordering::Relaxed);
        }
        for bank in &self.bank {
            bank.store(0, Ordering::Relaxed);
        }
        for pan in &self.pan {
            pan.store(64, Ordering::Relaxed);
        }
        for reverb in &self.reverb {
            reverb.store(40, Ordering::Relaxed);
        }
        for chorus in &self.chorus {
            chorus.store(0, Ordering::Relaxed);
        }
        for bend in &self.bend {
            bend.store(0, Ordering::Relaxed);
        }
        for modulation in &self.modulation {
            modulation.store(0, Ordering::Relaxed);
        }
    }

    pub fn snapshot(&self) -> MidiMonitorSnapshot {
        let mut snapshot = MidiMonitorSnapshot {
            volume: [100; CHANNELS],
            program: [0; CHANNELS],
            bank: [0; CHANNELS],
            pan: [64; CHANNELS],
            reverb: [40; CHANNELS],
            chorus: [0; CHANNELS],
            bend: [0; CHANNELS],
            modulation: [0; CHANNELS],
            velocity: [0; CHANNELS],
            muted: self.muted.load(Ordering::Relaxed),
            notes: [0; NOTES],
        };
        for channel in 0..CHANNELS {
            snapshot.volume[channel] = self.volume[channel].load(Ordering::Relaxed);
            snapshot.program[channel] = self.program[channel].load(Ordering::Relaxed);
            snapshot.bank[channel] = self.bank[channel].load(Ordering::Relaxed);
            snapshot.pan[channel] = self.pan[channel].load(Ordering::Relaxed);
            snapshot.reverb[channel] = self.reverb[channel].load(Ordering::Relaxed);
            snapshot.chorus[channel] = self.chorus[channel].load(Ordering::Relaxed);
            snapshot.bend[channel] = self.bend[channel].load(Ordering::Relaxed);
            snapshot.modulation[channel] = self.modulation[channel].load(Ordering::Relaxed);
            snapshot.velocity[channel] = self.velocity[channel].load(Ordering::Relaxed);
        }
        for (note, value) in snapshot.notes.iter_mut().enumerate() {
            *value = self.notes[note].load(Ordering::Relaxed);
        }
        snapshot
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_are_tracked_per_channel() {
        let monitor = MidiMonitor::default();
        monitor.note_on(0, 60, 100);
        monitor.note_on(2, 60, 80);
        let snapshot = monitor.snapshot();
        assert_eq!(snapshot.notes[60] & 0b101, 0b101);
        assert_eq!(snapshot.velocity[0], 100);
        assert_eq!(snapshot.velocity[2], 80);

        monitor.note_off(0, 60);
        let snapshot = monitor.snapshot();
        assert_eq!(snapshot.notes[60] & 0b101, 0b100);
    }

    #[test]
    fn volume_program_bend_and_modulation_round_trip() {
        let monitor = MidiMonitor::default();
        monitor.set_volume(1, 42);
        monitor.set_program(1, 33);
        monitor.set_bank(1, 5);
        monitor.set_pan(1, 96);
        monitor.set_reverb(1, 80);
        monitor.set_chorus(1, 12);
        monitor.set_bend(1, -2048);
        monitor.set_modulation(1, 64);
        let snapshot = monitor.snapshot();
        assert_eq!(snapshot.volume[1], 42);
        assert_eq!(snapshot.program[1], 33);
        assert_eq!(snapshot.bank[1], 5);
        assert_eq!(snapshot.pan[1], 96);
        assert_eq!(snapshot.reverb[1], 80);
        assert_eq!(snapshot.chorus[1], 12);
        assert_eq!(snapshot.bend[1], -2048);
        assert_eq!(snapshot.modulation[1], 64);
    }

    #[test]
    fn reset_restores_the_channel_detail_defaults() {
        let monitor = MidiMonitor::default();
        monitor.set_volume(2, 10);
        monitor.set_program(2, 40);
        monitor.set_bank(2, 9);
        monitor.set_pan(2, 5);
        monitor.set_reverb(2, 100);
        monitor.set_chorus(2, 100);
        monitor.reset();
        let snapshot = monitor.snapshot();
        assert_eq!(snapshot.volume[2], 100);
        assert_eq!(snapshot.program[2], 0);
        assert_eq!(snapshot.bank[2], 0);
        assert_eq!(snapshot.pan[2], 64);
        assert_eq!(snapshot.reverb[2], 40);
        assert_eq!(snapshot.chorus[2], 0);
    }

    #[test]
    fn clearing_notes_keeps_the_channel_settings() {
        let monitor = MidiMonitor::default();
        monitor.set_volume(3, 90);
        monitor.note_on(3, 64, 110);
        monitor.clear_notes();
        let snapshot = monitor.snapshot();
        assert_eq!(snapshot.notes[64], 0);
        assert_eq!(snapshot.velocity[3], 0);
        assert_eq!(snapshot.volume[3], 90);
    }

    #[test]
    fn live_events_carry_mapped_notes_velocity_and_program() {
        let monitor = MidiMonitor::default();
        let mut cursor = NoteEventCursor::default();
        let mut events = Vec::new();
        monitor.set_program(2, 33);
        monitor.note_on(2, 31, 100);
        monitor.note_off(2, 31);
        assert!(monitor.drain_live_notes(&mut cursor, &mut events));
        assert_eq!(events.len(), 2);
        assert!(events[0].on);
        assert_eq!(events[0].channel, 2);
        assert_eq!(events[0].note, 31);
        assert_eq!(events[0].velocity, 100);
        assert_eq!(events[0].program, 33);
        assert!(!events[1].on);
        assert_eq!(events[1].note, 31);
        assert!(events[0].at_us <= events[1].at_us);

        events.clear();
        assert!(!monitor.drain_live_notes(&mut cursor, &mut events));
        assert!(events.is_empty());
    }

    #[test]
    fn live_events_reset_on_clear_and_release_muted_notes() {
        let monitor = MidiMonitor::default();
        let mut cursor = NoteEventCursor::default();
        let mut events = Vec::new();
        monitor.note_on(0, 60, 90);
        monitor.note_on(1, 62, 80);
        monitor.drain_live_notes(&mut cursor, &mut events);

        events.clear();
        monitor.clear_channel(0);
        assert!(!monitor.drain_live_notes(&mut cursor, &mut events));
        assert_eq!(events.len(), 1);
        assert!(!events[0].on);
        assert_eq!(events[0].channel, 0);
        assert_eq!(events[0].note, 60);
        assert_eq!(monitor.snapshot().notes[60], 0);

        events.clear();
        monitor.clear_notes();
        assert!(monitor.drain_live_notes(&mut cursor, &mut events));
        assert!(events.is_empty(), "pre-reset events must be dropped");
        monitor.note_on(2, 31, 120);
        assert!(!monitor.drain_live_notes(&mut cursor, &mut events));
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].channel, 2);
    }
}
