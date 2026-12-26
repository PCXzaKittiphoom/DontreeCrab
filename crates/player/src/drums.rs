//! Drum kit background visualizer.
//!
//! A warm studio room with a wooden floor and a centred vector drum kit. The
//! kit follows the MIDI drum notes (GM channel 10 / zero-based channel 9):
//! kicks, snares, toms, hi-hat and cymbals bounce and glow from their velocity
//! and decay over time. Songs without drum notes show a still studio kit.

use eframe::egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, StrokeKind};
use karaoke_player::model::{EventKind, Song};

pub const PIECE_COUNT: usize = 28;

const KICK_LEFT: usize = 0;
const KICK_RIGHT: usize = 1;
const SNARE: usize = 2;
const HI_HAT: usize = 3;
const TOM_HIGH: usize = 4;
const TOM_HI_MID: usize = 5;
const TOM_LOW_MID: usize = 6;
const TOM_LOW: usize = 7;
const FLOOR_TOM_HIGH: usize = 8;
const FLOOR_TOM_LOW: usize = 9;
const CRASH_1: usize = 10;
const SPLASH: usize = 11;
const RIDE: usize = 12;
const CRASH_2: usize = 13;
const CHINA: usize = 14;
const COWBELL: usize = 15;
const BONGO_HIGH: usize = 16;
const BONGO_LOW: usize = 17;
const CONGA_HIGH: usize = 18;
const CONGA_LOW: usize = 19;
const TIMBALE_HIGH: usize = 20;
const TIMBALE_LOW: usize = 21;
const TAMBOURINE: usize = 22;
const BAR_CHIMES: usize = 23;
const CHING_CLOSED: usize = 24;
const CHING_OPEN: usize = 25;
const CHAB_CLOSED: usize = 26;
const CHAB_OPEN: usize = 27;

const HIT_DURATION_US: [u64; PIECE_COUNT] = [
    380_000, // kick left
    380_000, // kick right
    300_000, // snare
    220_000, // hi-hat
    320_000, // high tom
    320_000, // hi-mid tom
    320_000, // low-mid tom
    320_000, // low tom
    360_000, // high floor tom
    360_000, // low floor tom
    800_000, // crash 1
    650_000, // splash
    650_000, // ride
    800_000, // crash 2
    800_000, // china
    220_000, // cowbell
    260_000, // high bongo
    260_000, // low bongo
    340_000, // high conga
    380_000, // low conga
    480_000, // high timbale
    520_000, // low timbale
    360_000, // tambourine
    900_000, // bar chimes
    180_000, // closed ching
    520_000, // open ching
    220_000, // closed chab
    780_000, // open chab
];
const HI_HAT_OPEN_DURATION_US: u64 = 360_000;

const SHELL: Color32 = Color32::from_rgb(91, 47, 39);
const SHELL_DARK: Color32 = Color32::from_rgb(55, 29, 25);
const HEAD: Color32 = Color32::from_rgb(221, 207, 183);
const CHROME: Color32 = Color32::from_rgb(158, 165, 176);
const STAND: Color32 = Color32::from_rgb(64, 68, 78);
const BRASS_DARK: Color32 = Color32::from_rgb(112, 80, 34);
const BRASS: Color32 = Color32::from_rgb(196, 150, 70);
const BRASS_LIGHT: Color32 = Color32::from_rgb(244, 214, 146);

/// Animation pose of one kit piece.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DrumPose {
    /// Hit envelope 0.0..=1.0 (velocity-scaled, decays after the note).
    pub hit: f32,
    /// Seconds since the triggering note.
    pub phase: f32,
    /// Open hi-hat amount 0.0..=1.0 (only used by the hi-hat).
    pub open: f32,
}

/// Shared snapshot rendered by the main window, secondary display and preview.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DrumScene {
    pub pieces: [DrumPose; PIECE_COUNT],
}

impl Default for DrumScene {
    fn default() -> Self {
        Self {
            pieces: [DrumPose::default(); PIECE_COUNT],
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct DrumHit {
    at_us: u64,
    velocity: f32,
    open: bool,
}

/// Drum note events grouped per kit piece for one song.
#[derive(Clone, Debug, Default)]
pub struct DrumTimeline {
    hits: [Vec<DrumHit>; PIECE_COUNT],
}

impl DrumTimeline {
    #[allow(dead_code)]
    pub fn build(song: &Song) -> Self {
        let mut hits: [Vec<DrumHit>; PIECE_COUNT] = std::array::from_fn(|_| Vec::new());
        for event in &song.events {
            if let EventKind::NoteOn {
                channel,
                key,
                velocity,
            } = &event.kind
            {
                if *channel != 9 || *velocity == 0 {
                    continue;
                }
                if let Some((piece, open)) = drum_piece(*key) {
                    hits[piece].push(DrumHit {
                        at_us: event.at_us,
                        velocity: (*velocity as f32 / 127.0).clamp(0.0, 1.0),
                        open,
                    });
                }
            }
        }
        for list in &mut hits {
            list.sort_by_key(|hit| hit.at_us);
        }
        Self { hits }
    }

    /// Clear every recorded hit (seek, stop, pause or a new stream).
    pub fn clear(&mut self) {
        for hits in &mut self.hits {
            hits.clear();
        }
    }

    /// Record one live drum note (actual played channel/key/velocity) with
    /// its wall-clock timestamp on the live-visualizer clock.
    pub fn record(&mut self, channel: u8, key: u8, velocity: u8, at_us: u64) {
        if channel != 9 || velocity == 0 {
            return;
        }
        let Some((piece, open)) = drum_piece(key) else {
            return;
        };
        let hits = &mut self.hits[piece];
        hits.push(DrumHit {
            at_us,
            velocity: (velocity as f32 / 127.0).clamp(0.0, 1.0),
            open,
        });
        const KEEP_HITS: usize = 32;
        if hits.len() > KEEP_HITS {
            let drop = hits.len() - KEEP_HITS;
            hits.drain(..drop);
        }
    }

    pub fn sample(&self, position_us: u64) -> DrumScene {
        let mut pieces = [DrumPose::default(); PIECE_COUNT];
        for (piece, hits) in self.hits.iter().enumerate() {
            let end = hits.partition_point(|hit| hit.at_us <= position_us);
            let mut best = DrumPose::default();
            let mut best_hit = 0.0f32;
            for hit in hits[..end].iter().rev().take(6) {
                let elapsed_us = position_us.saturating_sub(hit.at_us);
                let duration_us = if piece == HI_HAT && hit.open {
                    HI_HAT_OPEN_DURATION_US
                } else {
                    HIT_DURATION_US[piece]
                };
                if elapsed_us >= duration_us {
                    break;
                }
                let progress = elapsed_us as f32 / duration_us as f32;
                let envelope = (1.0 - progress).powf(1.8) * hit.velocity;
                if envelope > best_hit {
                    best_hit = envelope;
                    best = DrumPose {
                        hit: envelope,
                        phase: elapsed_us as f32 / 1_000_000.0,
                        open: if hit.open {
                            (1.0 - progress).clamp(0.0, 1.0)
                        } else {
                            0.0
                        },
                    };
                }
            }
            pieces[piece] = best;
        }
        DrumScene { pieces }
    }
}

/// Map a GM percussion key to a kit piece (and whether the hi-hat is open).
fn drum_piece(key: u8) -> Option<(usize, bool)> {
    match key {
        35 => Some((KICK_LEFT, false)),  // acoustic bass drum
        36 => Some((KICK_RIGHT, false)), // bass drum 1
        // Drum Sticks (31), Metronome Bell (34), Side Stick (37), Acoustic
        // Snare (38) and Electric Snare (40) all animate the snare.
        31 | 34 | 37 | 38 | 40 => Some((SNARE, false)),
        42 | 44 => Some((HI_HAT, false)),
        46 => Some((HI_HAT, true)),
        50 => Some((TOM_HIGH, false)),
        48 => Some((TOM_HI_MID, false)),
        47 => Some((TOM_LOW_MID, false)),
        45 => Some((TOM_LOW, false)),
        43 => Some((FLOOR_TOM_HIGH, false)),
        41 => Some((FLOOR_TOM_LOW, false)),
        49 => Some((CRASH_1, false)),
        55 => Some((SPLASH, false)),
        57 => Some((CRASH_2, false)),
        52 => Some((CHINA, false)),
        51 | 53 | 59 => Some((RIDE, false)),
        56 => Some((COWBELL, false)),
        54 => Some((TAMBOURINE, false)),
        60 => Some((BONGO_HIGH, false)),
        61 => Some((BONGO_LOW, false)),
        62 | 63 => Some((CONGA_HIGH, false)),
        64 => Some((CONGA_LOW, false)),
        65 => Some((TIMBALE_HIGH, false)),
        66 => Some((TIMBALE_LOW, false)),
        80 => Some((CHING_CLOSED, false)),
        81 => Some((CHING_OPEN, false)),
        82 => Some((CHAB_CLOSED, false)),
        83 => Some((CHAB_OPEN, false)),
        84 => Some((BAR_CHIMES, false)),
        _ => None,
    }
}

/// Paint the complete studio and drum kit into rect. With show_percussion the
/// congas, bongos, timbales, bar chimes and tambourine are drawn on the right
/// side of the kit; with show_thai the Thai chab and ching cymbals are drawn
/// on a low wooden table on the left side. The kit shifts/scales to make room.
pub fn paint_drums(
    painter: &Painter,
    rect: Rect,
    scene: &DrumScene,
    show_percussion: bool,
    show_thai: bool,
) {
    if rect.width() < 2.0 || rect.height() < 2.0 {
        return;
    }
    let clip = rect.intersect(painter.clip_rect());
    let painter = painter.with_clip_rect(clip);
    let width = rect.width();
    let height = rect.height();
    let base_unit = (width.min(height * 1.6) / 1000.0).max(0.02);
    let room_cx = rect.center().x;
    // The whole canvas scales down a little when the extra percussion and/or
    // Thai cymbals are shown so both clusters fit inside 4:3 and 16:9 previews.
    let (unit, cx, px, tx) = match (show_percussion, show_thai) {
        (true, true) => {
            let unit = base_unit * 0.72;
            (
                unit,
                room_cx - 88.0 * unit,
                room_cx + 475.0 * unit,
                room_cx - 510.0 * unit,
            )
        }
        (true, false) => {
            let unit = base_unit * 0.82;
            (
                unit,
                room_cx - 152.0 * unit,
                room_cx + 405.0 * unit,
                room_cx,
            )
        }
        (false, true) => {
            let unit = base_unit * 0.88;
            (unit, room_cx + 45.0 * unit, room_cx, room_cx - 400.0 * unit)
        }
        (false, false) => {
            let unit = base_unit;
            (unit, room_cx - 10.0 * unit, room_cx, room_cx)
        }
    };
    let floor_y = rect.top() + height * 0.76;
    let horizon = rect.top() + height * 0.49;

    paint_room(&painter, rect, unit, room_cx, floor_y, horizon);
    paint_spotlights(&painter, rect, unit, room_cx, floor_y);
    paint_floor_shadows(&painter, unit, cx, floor_y);
    if show_percussion {
        paint_percussion_shadows(&painter, unit, px, floor_y);
    }
    if show_thai {
        paint_thai_shadows(&painter, unit, tx, floor_y);
    }

    let pieces = &scene.pieces;

    // Cymbals on stands behind the drums: china on the far left, crash 1
    // above the snare, small splash above the rack toms, ride low on the
    // right and crash 2 above the floor toms.
    let china = Pos2::new(cx - 296.0 * unit, floor_y - 286.0 * unit);
    let crash_1 = Pos2::new(cx - 188.0 * unit, floor_y - 300.0 * unit);
    let splash = Pos2::new(cx - 78.0 * unit, floor_y - 232.0 * unit);
    let ride = Pos2::new(cx + 132.0 * unit, floor_y - 248.0 * unit);
    let crash_2 = Pos2::new(cx + 248.0 * unit, floor_y - 298.0 * unit);
    for (center, spread) in [
        (china, 44.0 * unit),
        (crash_1, 54.0 * unit),
        (splash, 26.0 * unit),
        (ride, 52.0 * unit),
        (crash_2, 48.0 * unit),
    ] {
        paint_cymbal_stand(&painter, center, floor_y, spread, unit);
    }
    paint_cymbal(&painter, china, 44.0 * unit, -0.16, &pieces[CHINA], unit);
    paint_cymbal(
        &painter,
        crash_1,
        58.0 * unit,
        -0.11,
        &pieces[CRASH_1],
        unit,
    );
    paint_cymbal(&painter, splash, 32.0 * unit, -0.045, &pieces[SPLASH], unit);
    paint_cymbal(&painter, ride, 64.0 * unit, 0.08, &pieces[RIDE], unit);
    paint_cymbal(&painter, crash_2, 54.0 * unit, 0.13, &pieces[CRASH_2], unit);

    // Hi-hat stand, pedal and aligned pair of cymbals on the left.
    let hihat = Pos2::new(cx - 280.0 * unit, floor_y - 214.0 * unit);
    paint_cymbal_stand(&painter, hihat, floor_y, 44.0 * unit, unit);
    let pedal = Rect::from_center_size(
        Pos2::new(cx - 312.0 * unit, floor_y - 4.0 * unit),
        egui_vec(46.0 * unit, 8.0 * unit),
    );
    painter.rect_filled(pedal, 2.0 * unit, Color32::from_rgb(42, 44, 50));
    paint_hi_hat(&painter, hihat, unit, &pieces[HI_HAT]);

    // Two floor toms on the right with their shells sitting just above the
    // floor: High Floor Tom (43) and Low Floor Tom (41).
    for (top, radius, depth, piece, spread, leg_start) in [
        (
            Pos2::new(cx + 212.0 * unit, floor_y - 142.0 * unit),
            42.0 * unit,
            86.0 * unit,
            FLOOR_TOM_HIGH,
            42.0 * unit,
            0.80,
        ),
        (
            Pos2::new(cx + 310.0 * unit, floor_y - 160.0 * unit),
            49.0 * unit,
            96.0 * unit,
            FLOOR_TOM_LOW,
            48.0 * unit,
            0.78,
        ),
    ] {
        paint_drum_legs(
            &painter,
            top.x,
            top.y + depth * leg_start,
            floor_y,
            spread,
            unit,
        );
        paint_drum(&painter, top, radius, depth, unit, &pieces[piece]);
    }

    // Snare on the left.
    let snare_top = Pos2::new(cx - 198.0 * unit, floor_y - 152.0 * unit);
    paint_drum_legs(
        &painter,
        snare_top.x,
        floor_y - 116.0 * unit,
        floor_y,
        38.0 * unit,
        unit,
    );
    paint_drum(
        &painter,
        snare_top,
        42.0 * unit,
        42.0 * unit,
        unit,
        &pieces[SNARE],
    );

    // Four rack toms above the kick drums: High (50), Hi-Mid (48),
    // Low-Mid (47) and Low Tom (45), split into two per kick with a centre
    // gap for the cowbell.
    for (dx, top_y, radius, depth, piece) in [
        (-108.0, -194.0, 24.0, 34.0, TOM_HIGH),
        (-54.0, -190.0, 27.0, 36.0, TOM_HI_MID),
        (54.0, -186.0, 29.0, 38.0, TOM_LOW_MID),
        (104.0, -180.0, 32.0, 40.0, TOM_LOW),
    ] {
        let top = Pos2::new(cx + dx * unit, floor_y + top_y * unit);
        paint_tom_mount(
            &painter,
            Pos2::new(top.x, top.y + 5.0 * unit),
            Pos2::new(cx + dx * 0.5 * unit, floor_y - 136.0 * unit),
            unit,
        );
        paint_drum(
            &painter,
            top,
            radius * unit,
            depth * unit,
            unit,
            &pieces[piece],
        );
    }

    // Two kick drums in the centre front (GM 35 and 36).
    for (dx, piece) in [(-68.0, KICK_LEFT), (68.0, KICK_RIGHT)] {
        paint_kick(
            &painter,
            Pos2::new(cx + dx * unit, floor_y - 76.0 * unit),
            64.0 * unit,
            66.0 * unit,
            unit,
            &pieces[piece],
        );
    }

    // Cowbell mounted on a short post between the two kick drums.
    paint_cowbell(
        &painter,
        Pos2::new(cx, floor_y - 162.0 * unit),
        floor_y - 136.0 * unit,
        unit,
        &pieces[COWBELL],
    );

    if show_percussion {
        paint_percussion(&painter, unit, px, floor_y, pieces);
    }
    if show_thai {
        paint_thai_cymbals(&painter, unit, tx, floor_y, pieces);
    }
}

fn paint_room(painter: &Painter, rect: Rect, unit: f32, cx: f32, floor_y: f32, horizon: f32) {
    // Wall gradient.
    let wall_top = Color32::from_rgb(12, 13, 20);
    let wall_bottom = Color32::from_rgb(43, 33, 30);
    const BANDS: usize = 12;
    for band in 0..BANDS {
        let t0 = band as f32 / BANDS as f32;
        let t1 = (band + 1) as f32 / BANDS as f32;
        let strip = Rect::from_min_max(
            Pos2::new(rect.left(), rect.top() + (horizon - rect.top()) * t0),
            Pos2::new(rect.right(), rect.top() + (horizon - rect.top()) * t1 + 0.5),
        );
        painter.rect_filled(
            strip,
            0.0,
            lerp_color(wall_top, wall_bottom, (t0 + t1) * 0.5),
        );
    }

    // Vertical acoustic wood slats on the wall.
    let slats = 26;
    for index in 0..slats {
        let x = rect.left() + rect.width() * index as f32 / slats as f32;
        let line_color = if index % 2 == 0 {
            Color32::from_rgba_unmultiplied(92, 70, 56, 32)
        } else {
            Color32::from_rgba_unmultiplied(10, 10, 14, 44)
        };
        painter.rect_filled(
            Rect::from_min_max(
                Pos2::new(x, rect.top() + rect.height() * 0.06),
                Pos2::new(x + rect.width() / slats as f32 * 0.62, horizon),
            ),
            0.0,
            line_color,
        );
    }

    // Padded acoustic panels on the upper left and right walls.
    let panel_width = rect.width() * 0.17;
    let panel_height = rect.height() * 0.28;
    let panel_y = rect.top() + rect.height() * 0.09;
    for panel_x in [
        rect.left() + rect.width() * 0.035,
        rect.right() - rect.width() * 0.035 - panel_width,
    ] {
        let panel = Rect::from_min_size(
            Pos2::new(panel_x, panel_y),
            egui_vec(panel_width, panel_height),
        );
        painter.rect_filled(
            panel,
            6.0 * unit,
            Color32::from_rgba_unmultiplied(19, 18, 25, 190),
        );
        painter.rect_stroke(
            panel,
            6.0 * unit,
            Stroke::new(1.2 * unit.max(0.6), Color32::from_rgb(49, 46, 54)),
            StrokeKind::Inside,
        );
        let grid = 4;
        for cell in 1..grid {
            let gx = panel.left() + panel.width() * cell as f32 / grid as f32;
            let gy = panel.top() + panel.height() * cell as f32 / grid as f32;
            let line = Stroke::new(
                (0.9 * unit).max(0.5),
                Color32::from_rgba_unmultiplied(64, 60, 68, 130),
            );
            painter.line_segment(
                [Pos2::new(gx, panel.top()), Pos2::new(gx, panel.bottom())],
                line,
            );
            painter.line_segment(
                [Pos2::new(panel.left(), gy), Pos2::new(panel.right(), gy)],
                line,
            );
        }
    }

    // Baseboard.
    painter.rect_filled(
        Rect::from_min_max(
            Pos2::new(rect.left(), horizon - 15.0 * unit),
            Pos2::new(rect.right(), horizon + 3.0 * unit),
        ),
        0.0,
        Color32::from_rgb(31, 23, 21),
    );
    painter.line_segment(
        [
            Pos2::new(rect.left(), horizon - 15.0 * unit),
            Pos2::new(rect.right(), horizon - 15.0 * unit),
        ],
        Stroke::new(
            1.0 * unit.max(0.5),
            Color32::from_rgba_unmultiplied(116, 93, 74, 110),
        ),
    );

    // Wooden floor gradient.
    let floor_top = Color32::from_rgb(72, 49, 34);
    let floor_bottom = Color32::from_rgb(30, 19, 13);
    const FLOOR_BANDS: usize = 14;
    for band in 0..FLOOR_BANDS {
        let t0 = band as f32 / FLOOR_BANDS as f32;
        let t1 = (band + 1) as f32 / FLOOR_BANDS as f32;
        let strip = Rect::from_min_max(
            Pos2::new(rect.left(), horizon + (rect.bottom() - horizon) * t0),
            Pos2::new(rect.right(), horizon + (rect.bottom() - horizon) * t1 + 0.5),
        );
        painter.rect_filled(
            strip,
            0.0,
            lerp_color(floor_top, floor_bottom, (t0 + t1) * 0.5),
        );
    }

    // Perspective plank seams converging above the horizon.
    let vanishing = Pos2::new(cx, rect.top() + rect.height() * 0.28);
    let bottom_y = rect.bottom();
    let seam = Stroke::new(
        (1.15 * unit).max(0.5),
        Color32::from_rgba_unmultiplied(25, 15, 10, 120),
    );
    for index in -9..=9 {
        let bottom_x = cx + rect.width() * index as f32 * 0.095;
        let t = (horizon - vanishing.y) / (bottom_y - vanishing.y).max(1.0);
        let horizon_x = vanishing.x + (bottom_x - vanishing.x) * t;
        painter.line_segment(
            [Pos2::new(horizon_x, horizon), Pos2::new(bottom_x, bottom_y)],
            seam,
        );
    }
    let joint = Stroke::new(
        (1.1 * unit).max(0.5),
        Color32::from_rgba_unmultiplied(22, 13, 9, 100),
    );
    for t in [0.16f32, 0.34, 0.55, 0.76, 0.93] {
        let y = horizon + (rect.bottom() - horizon) * t;
        painter.line_segment(
            [Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)],
            joint,
        );
    }
    let floor_highlight = Color32::from_rgba_unmultiplied(255, 210, 150, 20);
    fill_ellipse(
        painter,
        Pos2::new(cx, floor_y + 16.0 * unit),
        250.0 * unit,
        42.0 * unit,
        floor_highlight,
        0.0,
    );
}

fn paint_spotlights(painter: &Painter, rect: Rect, unit: f32, cx: f32, floor_y: f32) {
    // Two soft warm cones from the studio ceiling.
    for (offset, spread, alpha) in [(-0.14f32, 0.28f32, 10u8), (0.14, 0.26, 8)] {
        let top_x = cx + rect.width() * offset;
        painter.add(Shape::convex_polygon(
            vec![
                Pos2::new(top_x - 34.0 * unit, rect.top()),
                Pos2::new(top_x + 34.0 * unit, rect.top()),
                Pos2::new(cx + rect.width() * spread, floor_y + 20.0 * unit),
                Pos2::new(cx - rect.width() * spread, floor_y + 20.0 * unit),
            ],
            Color32::from_rgba_unmultiplied(255, 215, 158, alpha),
            Stroke::NONE,
        ));
    }
    // Small ceiling lamps.
    for x in [cx - rect.width() * 0.14, cx + rect.width() * 0.14] {
        let lamp = Pos2::new(x, rect.top() + rect.height() * 0.045);
        painter.circle_filled(
            lamp,
            9.0 * unit,
            Color32::from_rgba_unmultiplied(255, 222, 174, 40),
        );
        painter.circle_filled(
            lamp,
            3.4 * unit,
            Color32::from_rgba_unmultiplied(255, 236, 202, 180),
        );
    }
}

fn paint_floor_shadows(painter: &Painter, unit: f32, cx: f32, floor_y: f32) {
    let shadow = Color32::from_rgba_unmultiplied(0, 0, 0, 135);
    fill_ellipse(
        painter,
        Pos2::new(cx + 14.0 * unit, floor_y + 6.0 * unit),
        320.0 * unit,
        36.0 * unit,
        shadow,
        0.0,
    );
    let soft = Color32::from_rgba_unmultiplied(0, 0, 0, 85);
    for (dx, radius) in [
        (-68.0f32, 68.0f32),
        (68.0, 68.0),
        (-198.0, 52.0),
        (212.0, 50.0),
        (310.0, 56.0),
    ] {
        fill_ellipse(
            painter,
            Pos2::new(cx + dx * unit, floor_y + 2.0 * unit),
            radius * unit,
            16.0 * unit,
            soft,
            0.0,
        );
    }
}

fn paint_cymbal_stand(painter: &Painter, top: Pos2, floor_y: f32, spread: f32, unit: f32) {
    let base = Pos2::new(top.x, floor_y - 5.0 * unit);
    let rod = Stroke::new((2.4 * unit).max(0.8), STAND);
    painter.line_segment([top, base], rod);
    let hub = Pos2::new(base.x, floor_y - 74.0 * unit);
    for dx in [-spread, 0.0, spread] {
        painter.line_segment(
            [hub, Pos2::new(base.x + dx, floor_y)],
            Stroke::new((1.8 * unit).max(0.6), STAND),
        );
    }
    painter.circle_filled(hub, (3.2 * unit).max(0.8), Color32::from_rgb(84, 88, 100));
}

fn paint_tom_mount(painter: &Painter, top: Pos2, bottom: Pos2, unit: f32) {
    let stroke = Stroke::new((2.6 * unit).max(0.8), STAND);
    painter.line_segment([top, bottom], stroke);
    painter.circle_filled(top, (3.4 * unit).max(0.8), Color32::from_rgb(85, 90, 103));
}

fn paint_drum_legs(painter: &Painter, x: f32, start_y: f32, floor_y: f32, spread: f32, unit: f32) {
    let stroke = Stroke::new((2.2 * unit).max(0.7), STAND);
    for dx in [-spread, 0.0, spread] {
        let top = Pos2::new(x + dx * 0.3, start_y);
        let bottom = Pos2::new(x + dx, floor_y);
        painter.line_segment([top, bottom], stroke);
    }
}

fn paint_drum(painter: &Painter, top: Pos2, radius: f32, depth: f32, unit: f32, pose: &DrumPose) {
    let hit = pose.hit.clamp(0.0, 1.0);
    let side = radius * 0.33;
    let bounce = hit * 2.4 * unit;
    let center = Pos2::new(top.x, top.y - bounce);
    let body_bottom = center.y + depth;
    let top_ry = side * (1.0 + 0.10 * hit);
    let top_rx = radius * (1.0 + 0.025 * hit);

    if hit > 0.01 {
        fill_ellipse(
            painter,
            Pos2::new(center.x, center.y - 2.0 * unit),
            radius * 1.35,
            top_ry * 1.55,
            with_alpha(HEAD, (hit * 34.0) as u8),
            0.0,
        );
    }

    // Cylinder body and bottom shadow ellipse.
    let body = Rect::from_min_max(
        Pos2::new(center.x - radius, center.y),
        Pos2::new(center.x + radius, body_bottom),
    );
    painter.rect_filled(body, radius * 0.10, SHELL);
    let sheen = Rect::from_min_max(
        Pos2::new(center.x - radius * 0.62, center.y),
        Pos2::new(center.x - radius * 0.34, body_bottom),
    );
    painter.rect_filled(
        sheen,
        0.0,
        Color32::from_rgba_unmultiplied(255, 205, 170, 22),
    );
    fill_ellipse(
        painter,
        Pos2::new(center.x, body_bottom),
        radius,
        side,
        SHELL_DARK,
        0.0,
    );
    // Lugs on both sides.
    for side_sign in [-1.0f32, 1.0] {
        let lug = Rect::from_center_size(
            Pos2::new(
                center.x + side_sign * radius * 0.92,
                center.y + depth * 0.52,
            ),
            egui_vec(5.0 * unit.max(1.2), depth * 0.28),
        );
        painter.rect_filled(lug, 1.5 * unit, CHROME);
    }

    // Top rim and drum head.
    fill_ellipse(painter, center, top_rx * 1.025, top_ry * 1.04, CHROME, 0.0);
    let head_color = lerp_color(HEAD, Color32::from_rgb(255, 250, 238), hit * 0.65);
    fill_ellipse(painter, center, top_rx, top_ry, head_color, 0.0);
    stroke_ellipse(
        painter,
        center,
        top_rx * 0.985,
        top_ry * 0.985,
        Stroke::new((1.1 * unit).max(0.5), Color32::from_rgb(160, 146, 126)),
        0.0,
    );
    // Subtle head sheen.
    fill_ellipse(
        painter,
        Pos2::new(center.x - top_rx * 0.28, center.y - top_ry * 0.25),
        top_rx * 0.30,
        top_ry * 0.26,
        Color32::from_rgba_unmultiplied(255, 250, 238, 50 + (hit * 90.0) as u8),
        0.0,
    );
    if hit > 0.02 {
        stroke_ellipse(
            painter,
            center,
            top_rx * (1.05 + 0.12 * hit),
            top_ry * (1.12 + 0.18 * hit),
            Stroke::new(
                (2.0 * unit).max(0.8),
                with_alpha(Color32::WHITE, (hit * 165.0) as u8),
            ),
            0.0,
        );
    }
}

fn paint_cowbell(painter: &Painter, center: Pos2, base_y: f32, unit: f32, pose: &DrumPose) {
    let hit = pose.hit.clamp(0.0, 1.0);
    let wobble = if hit > 0.001 {
        (pose.phase * std::f32::consts::TAU * 11.0).sin() * 0.16 * hit
    } else {
        0.0
    };
    let scale = 1.0 + 0.06 * hit;
    // Mount post rising from the junction of the two kick drums.
    painter.line_segment(
        [
            Pos2::new(center.x, base_y),
            Pos2::new(center.x, center.y + 12.0 * unit),
        ],
        Stroke::new((2.8 * unit).max(0.9), STAND),
    );
    let clamp = Rect::from_center_size(
        Pos2::new(center.x, center.y + 12.0 * unit),
        egui_vec(16.0 * unit, 5.0 * unit),
    );
    painter.rect_filled(clamp, 1.5 * unit, Color32::from_rgb(82, 86, 98));

    if hit > 0.01 {
        fill_ellipse(
            painter,
            center,
            36.0 * unit,
            22.0 * unit,
            with_alpha(BRASS_LIGHT, (hit * 42.0) as u8),
            wobble,
        );
    }
    let metal = lerp_color(
        Color32::from_rgb(140, 146, 158),
        Color32::from_rgb(232, 234, 238),
        hit * 0.65,
    );
    let dark = Color32::from_rgb(48, 52, 62);
    let outline = Color32::from_rgb(74, 79, 92);
    let local = [
        (-13.0f32, -12.0f32),
        (13.0, -12.0),
        (17.0, -3.0),
        (21.0, 11.0),
        (-21.0, 11.0),
        (-17.0, -3.0),
    ];
    let points: Vec<Pos2> = local
        .iter()
        .map(|&(x, y)| rotated_point(center, x * scale * unit, y * scale * unit, wobble))
        .collect();
    painter.add(Shape::convex_polygon(points, metal, Stroke::NONE));
    // Dark open mouth at the bottom and a highlight on the upper shell.
    let mouth = rotated_point(center, 0.0, 7.5 * scale * unit, wobble);
    fill_ellipse(
        painter,
        mouth,
        15.5 * scale * unit,
        3.6 * scale * unit,
        dark,
        wobble,
    );
    stroke_ellipse(
        painter,
        mouth,
        15.5 * scale * unit,
        3.6 * scale * unit,
        Stroke::new((1.2 * unit).max(0.5), outline),
        wobble,
    );
    painter.line_segment(
        [
            rotated_point(center, -12.0 * scale * unit, -9.0 * scale * unit, wobble),
            rotated_point(center, -15.0 * scale * unit, 2.0 * scale * unit, wobble),
        ],
        Stroke::new((1.5 * unit).max(0.6), Color32::from_rgb(240, 242, 246)),
    );
    // Top bolt and hanging ring.
    let bolt = rotated_point(center, 0.0, -10.0 * scale * unit, wobble);
    painter.circle_filled(bolt, (2.6 * unit).max(0.7), outline);
    stroke_ellipse(
        painter,
        rotated_point(center, 0.0, -16.0 * scale * unit, wobble),
        4.5 * unit,
        4.5 * unit,
        Stroke::new((1.6 * unit).max(0.6), CHROME),
        wobble,
    );
    if hit > 0.02 {
        stroke_ellipse(
            painter,
            center,
            25.0 * scale * unit,
            15.0 * scale * unit,
            Stroke::new(
                (1.8 * unit).max(0.7),
                with_alpha(Color32::WHITE, (hit * 150.0) as u8),
            ),
            wobble,
        );
    }
}

fn rotated_point(center: Pos2, x: f32, y: f32, angle: f32) -> Pos2 {
    let (sin, cos) = angle.sin_cos();
    Pos2::new(center.x + x * cos - y * sin, center.y + x * sin + y * cos)
}

fn paint_kick(painter: &Painter, center: Pos2, rx: f32, ry: f32, unit: f32, pose: &DrumPose) {
    let hit = pose.hit.clamp(0.0, 1.0);
    let scale = 1.0 + 0.035 * hit;

    if hit > 0.02 {
        let progress = (pose.phase / 0.38).clamp(0.0, 1.0);
        stroke_ellipse(
            painter,
            center,
            rx * scale * (1.0 + 0.22 * progress),
            ry * scale * (1.0 + 0.22 * progress),
            Stroke::new(
                (2.4 * unit).max(0.8),
                with_alpha(HEAD, ((1.0 - progress) * hit * 130.0) as u8),
            ),
            0.0,
        );
    }

    // Wooden shell with a chrome hoop and cream front head.
    fill_ellipse(
        painter,
        center,
        rx * scale,
        ry * scale,
        Color32::from_rgb(83, 42, 34),
        0.0,
    );
    stroke_ellipse(
        painter,
        center,
        rx * scale,
        ry * scale,
        Stroke::new((3.0 * unit).max(1.0), Color32::from_rgb(35, 22, 20)),
        0.0,
    );
    fill_ellipse(
        painter,
        center,
        rx * 0.93 * scale,
        ry * 0.93 * scale,
        CHROME,
        0.0,
    );
    stroke_ellipse(
        painter,
        center,
        rx * 0.93 * scale,
        ry * 0.93 * scale,
        Stroke::new((1.2 * unit).max(0.5), Color32::from_rgb(102, 108, 120)),
        0.0,
    );
    let head = lerp_color(HEAD, Color32::from_rgb(255, 248, 232), hit * 0.60);
    fill_ellipse(
        painter,
        center,
        rx * 0.82 * scale,
        ry * 0.82 * scale,
        head,
        0.0,
    );
    stroke_ellipse(
        painter,
        center,
        rx * 0.82 * scale,
        ry * 0.82 * scale,
        Stroke::new((1.2 * unit).max(0.5), Color32::from_rgb(148, 132, 110)),
        0.0,
    );
    stroke_ellipse(
        painter,
        center,
        rx * 0.54 * scale,
        ry * 0.54 * scale,
        Stroke::new(
            (1.3 * unit).max(0.5),
            Color32::from_rgba_unmultiplied(72, 54, 42, 95),
        ),
        0.0,
    );
    if hit > 0.02 {
        stroke_ellipse(
            painter,
            center,
            rx * 0.82 * scale,
            ry * 0.82 * scale,
            Stroke::new(
                (2.4 * unit).max(0.8),
                with_alpha(Color32::WHITE, (hit * 165.0) as u8),
            ),
            0.0,
        );
    }
}

fn paint_hi_hat(painter: &Painter, center: Pos2, unit: f32, pose: &DrumPose) {
    let hit = pose.hit.clamp(0.0, 1.0);
    let open = pose.open.clamp(0.0, 1.0);
    let bounce = hit * 1.8 * unit;
    // Both cymbals share the same centre, radius and base tilt so they stay
    // aligned; the top one only lifts straight up for an open hi-hat.
    let base_tilt = 0.035;
    let bottom_center = center;
    let top_center = Pos2::new(
        center.x,
        center.y - 2.5 * unit - open * 10.5 * unit - bounce,
    );
    let wobble = if hit > 0.001 {
        (pose.phase * std::f32::consts::TAU * 9.0).sin() * 0.055 * hit
    } else {
        0.0
    };
    paint_cymbal_simple(
        painter,
        bottom_center,
        45.0 * unit,
        base_tilt,
        &DrumPose {
            hit: hit * 0.45,
            phase: pose.phase,
            open: 0.0,
        },
        unit,
    );
    paint_cymbal_simple(
        painter,
        top_center,
        45.0 * unit,
        base_tilt + wobble + open * 0.02,
        &DrumPose {
            hit,
            phase: pose.phase,
            open,
        },
        unit,
    );
    // Rod through the centre.
    painter.line_segment(
        [
            Pos2::new(center.x, top_center.y - 14.0 * unit),
            Pos2::new(center.x, center.y + 52.0 * unit),
        ],
        Stroke::new((2.2 * unit).max(0.7), CHROME),
    );
    painter.circle_filled(
        top_center,
        (4.0 * unit).max(0.8),
        Color32::from_rgb(90, 74, 42),
    );
}

fn paint_cymbal(
    painter: &Painter,
    center: Pos2,
    radius: f32,
    tilt: f32,
    pose: &DrumPose,
    unit: f32,
) {
    let hit = pose.hit.clamp(0.0, 1.0);
    let wobble = if hit > 0.001 {
        (pose.phase * std::f32::consts::TAU * 6.5).sin() * 0.16 * hit
    } else {
        0.0
    };
    let angle = tilt + wobble;
    if hit > 0.01 {
        fill_ellipse(
            painter,
            center,
            radius * (1.18 + 0.06 * hit),
            radius * 0.41,
            with_alpha(BRASS_LIGHT, (hit * 58.0) as u8),
            angle,
        );
    }
    let face = lerp_color(BRASS_DARK, BRASS, 0.35 + 0.55 * hit);
    fill_ellipse(painter, center, radius, radius * 0.29, face, angle);
    stroke_ellipse(
        painter,
        center,
        radius,
        radius * 0.29,
        Stroke::new(
            (1.7 * unit).max(0.6),
            lerp_color(BRASS, BRASS_LIGHT, 0.45 + 0.55 * hit),
        ),
        angle,
    );
    for scale in [0.80f32, 0.58, 0.38] {
        stroke_ellipse(
            painter,
            center,
            radius * scale,
            radius * 0.29 * scale,
            Stroke::new(
                (0.9 * unit).max(0.4),
                Color32::from_rgba_unmultiplied(244, 214, 146, 70),
            ),
            angle,
        );
    }
    fill_ellipse(
        painter,
        center,
        radius * 0.25,
        radius * 0.29 * 0.25,
        lerp_color(BRASS, BRASS_LIGHT, 0.55 + 0.45 * hit),
        angle,
    );
    stroke_ellipse(
        painter,
        center,
        radius * 0.25,
        radius * 0.29 * 0.25,
        Stroke::new((1.0 * unit).max(0.4), Color32::from_rgb(126, 93, 44)),
        angle,
    );
    if hit > 0.02 {
        stroke_ellipse(
            painter,
            center,
            radius * (1.05 + 0.12 * hit),
            radius * 0.29 * (1.05 + 0.12 * hit),
            Stroke::new(
                (2.0 * unit).max(0.7),
                with_alpha(Color32::WHITE, (hit * 170.0) as u8),
            ),
            angle,
        );
    }
}

fn paint_cymbal_simple(
    painter: &Painter,
    center: Pos2,
    radius: f32,
    tilt: f32,
    pose: &DrumPose,
    unit: f32,
) {
    let hit = pose.hit.clamp(0.0, 1.0);
    let angle = tilt;
    let face = lerp_color(BRASS_DARK, BRASS, 0.35 + 0.55 * hit);
    fill_ellipse(painter, center, radius, radius * 0.27, face, angle);
    stroke_ellipse(
        painter,
        center,
        radius,
        radius * 0.27,
        Stroke::new(
            (1.4 * unit).max(0.5),
            lerp_color(BRASS, BRASS_LIGHT, 0.4 + 0.5 * hit),
        ),
        angle,
    );
    fill_ellipse(
        painter,
        center,
        radius * 0.23,
        radius * 0.27 * 0.23,
        BRASS_LIGHT,
        angle,
    );
    if hit > 0.02 {
        stroke_ellipse(
            painter,
            center,
            radius * (1.04 + 0.10 * hit),
            radius * 0.27 * (1.08 + 0.12 * hit),
            Stroke::new(
                (1.8 * unit).max(0.6),
                with_alpha(Color32::WHITE, (hit * 150.0) as u8),
            ),
            angle,
        );
    }
}

fn ellipse_points(center: Pos2, rx: f32, ry: f32, rotation: f32) -> Vec<Pos2> {
    let (sin, cos) = rotation.sin_cos();
    let mut points = Vec::with_capacity(24);
    for index in 0..24 {
        let angle = std::f32::consts::TAU * index as f32 / 24.0;
        let x = angle.cos() * rx;
        let y = angle.sin() * ry;
        points.push(Pos2::new(
            center.x + x * cos - y * sin,
            center.y + x * sin + y * cos,
        ));
    }
    points
}

fn paint_wood_drum(
    painter: &Painter,
    top: Pos2,
    radius: f32,
    depth: f32,
    unit: f32,
    pose: &DrumPose,
    shell: Color32,
    shell_dark: Color32,
    highlight: Color32,
) {
    let hit = pose.hit.clamp(0.0, 1.0);
    let bounce = hit * 2.0 * unit;
    let center = Pos2::new(top.x, top.y - bounce);
    let scale = 1.0 + 0.035 * hit;
    let r = radius * scale;
    let d = depth * scale;
    let top_ry = r * 0.36;
    let bottom_rx = r * 0.80;
    let mid_rx = r * 1.06;
    let bottom = center.y + d;

    if hit > 0.01 {
        fill_ellipse(
            painter,
            Pos2::new(center.x, center.y - 3.0 * unit),
            r * 1.45,
            top_ry * 2.1,
            with_alpha(highlight, (hit * 32.0) as u8),
            0.0,
        );
    }

    let body = vec![
        Pos2::new(center.x - r, center.y),
        Pos2::new(center.x - mid_rx, center.y + d * 0.48),
        Pos2::new(center.x - bottom_rx, bottom),
        Pos2::new(center.x + bottom_rx, bottom),
        Pos2::new(center.x + mid_rx, center.y + d * 0.48),
        Pos2::new(center.x + r, center.y),
    ];
    painter.add(Shape::convex_polygon(body, shell, Stroke::NONE));

    let stripe = vec![
        Pos2::new(center.x - r * 0.72, center.y + top_ry * 0.6),
        Pos2::new(center.x - mid_rx * 0.72, center.y + d * 0.48),
        Pos2::new(center.x - bottom_rx * 0.70, bottom - top_ry * 0.4),
        Pos2::new(center.x - bottom_rx * 0.34, bottom - top_ry * 0.4),
        Pos2::new(center.x - mid_rx * 0.34, center.y + d * 0.48),
        Pos2::new(center.x - r * 0.34, center.y + top_ry * 0.6),
    ];
    painter.add(Shape::convex_polygon(
        stripe,
        with_alpha(highlight, 55),
        Stroke::NONE,
    ));

    let stave_stroke = Stroke::new((1.0 * unit).max(0.4), with_alpha(shell_dark, 85));
    for offset in [-0.42_f32, 0.0, 0.42] {
        let top_point = Pos2::new(center.x + r * offset, center.y + top_ry * 0.55);
        let mid_point = Pos2::new(center.x + mid_rx * offset, center.y + d * 0.48);
        let bottom_point = Pos2::new(center.x + bottom_rx * offset, bottom - top_ry * 0.25);
        painter.line_segment([top_point, mid_point], stave_stroke);
        painter.line_segment([mid_point, bottom_point], stave_stroke);
    }

    fill_ellipse(
        painter,
        Pos2::new(center.x, bottom),
        bottom_rx,
        bottom_rx * 0.32,
        shell_dark,
        0.0,
    );

    stroke_ellipse(
        painter,
        Pos2::new(center.x, center.y + top_ry * 0.78),
        r * 1.0,
        top_ry * 0.95,
        Stroke::new((2.1 * unit).max(0.6), CHROME),
        0.0,
    );
    let lower_y = center.y + d * 0.78;
    let lower_width = r * 0.92;
    stroke_ellipse(
        painter,
        Pos2::new(center.x, lower_y),
        lower_width,
        top_ry * 0.86,
        Stroke::new((1.7 * unit).max(0.5), with_alpha(CHROME, 205)),
        0.0,
    );

    fill_ellipse(painter, center, r * 1.03, top_ry * 1.04, CHROME, 0.0);
    let head_color = lerp_color(HEAD, Color32::WHITE, hit * 0.55);
    fill_ellipse(painter, center, r * 0.92, top_ry * 0.91, head_color, 0.0);
    stroke_ellipse(
        painter,
        center,
        r * 0.92,
        top_ry * 0.91,
        Stroke::new((1.0 * unit).max(0.45), Color32::from_rgb(150, 136, 116)),
        0.0,
    );
    fill_ellipse(
        painter,
        Pos2::new(center.x - r * 0.28, center.y - top_ry * 0.25),
        r * 0.30,
        top_ry * 0.28,
        with_alpha(Color32::WHITE, 50 + (hit * 85.0) as u8),
        0.0,
    );
    if hit > 0.02 {
        stroke_ellipse(
            painter,
            center,
            r * (1.05 + 0.12 * hit),
            top_ry * (1.12 + 0.18 * hit),
            Stroke::new(
                (2.0 * unit).max(0.8),
                with_alpha(Color32::WHITE, (hit * 150.0) as u8),
            ),
            0.0,
        );
    }
}

fn paint_timbale(
    painter: &Painter,
    top: Pos2,
    radius: f32,
    depth: f32,
    unit: f32,
    pose: &DrumPose,
) {
    let hit = pose.hit.clamp(0.0, 1.0);
    let bounce = hit * 1.8 * unit;
    let center = Pos2::new(top.x, top.y - bounce);
    let scale = 1.0 + 0.030 * hit;
    let r = radius * scale;
    let d = depth * scale;
    let body_bottom = center.y + d;
    let side = r * 0.32;
    let top_ry = side * (1.0 + 0.10 * hit);
    let top_rx = r * (1.0 + 0.025 * hit);

    if hit > 0.01 {
        fill_ellipse(
            painter,
            Pos2::new(center.x, center.y - 2.0 * unit),
            r * 1.35,
            top_ry * 1.65,
            with_alpha(BRASS_LIGHT, (hit * 38.0) as u8),
            0.0,
        );
    }

    let metal = lerp_color(Color32::from_rgb(170, 126, 58), BRASS_LIGHT, hit * 0.55);
    let dark = lerp_color(
        Color32::from_rgb(96, 64, 24),
        Color32::from_rgb(126, 88, 40),
        hit * 0.55,
    );
    painter.rect_filled(
        Rect::from_min_max(
            Pos2::new(center.x - r, center.y),
            Pos2::new(center.x + r, body_bottom),
        ),
        r * 0.10,
        metal,
    );
    painter.rect_filled(
        Rect::from_min_max(
            Pos2::new(center.x + r * 0.42, center.y),
            Pos2::new(center.x + r, body_bottom),
        ),
        0.0,
        with_alpha(Color32::from_rgb(40, 26, 10), 58),
    );
    painter.rect_filled(
        Rect::from_min_max(
            Pos2::new(center.x - r * 0.66, center.y),
            Pos2::new(center.x - r * 0.34, body_bottom),
        ),
        0.0,
        with_alpha(Color32::from_rgb(255, 236, 194), 46),
    );
    fill_ellipse(
        painter,
        Pos2::new(center.x, body_bottom),
        r,
        side,
        dark,
        0.0,
    );
    for side_sign in [-1.0_f32, 1.0] {
        let x = center.x + side_sign * r * 0.88;
        painter.line_segment(
            [
                Pos2::new(x, center.y + side * 0.85),
                Pos2::new(x, body_bottom - side * 0.55),
            ],
            Stroke::new((1.8 * unit).max(0.55), CHROME),
        );
        let lug = Rect::from_center_size(
            Pos2::new(x, center.y + d * 0.52),
            egui_vec(4.2 * unit.max(1.0), d * 0.34),
        );
        painter.rect_filled(lug, 1.2 * unit, CHROME);
    }

    fill_ellipse(painter, center, top_rx * 1.025, top_ry * 1.04, CHROME, 0.0);
    let head_color = lerp_color(HEAD, Color32::from_rgb(255, 250, 238), hit * 0.65);
    fill_ellipse(painter, center, top_rx, top_ry, head_color, 0.0);
    stroke_ellipse(
        painter,
        center,
        top_rx * 0.985,
        top_ry * 0.985,
        Stroke::new((1.1 * unit).max(0.5), Color32::from_rgb(160, 146, 126)),
        0.0,
    );
    fill_ellipse(
        painter,
        Pos2::new(center.x - top_rx * 0.28, center.y - top_ry * 0.25),
        top_rx * 0.30,
        top_ry * 0.26,
        with_alpha(Color32::from_rgb(255, 250, 238), 55 + (hit * 90.0) as u8),
        0.0,
    );
    if hit > 0.02 {
        stroke_ellipse(
            painter,
            center,
            top_rx * (1.05 + 0.12 * hit),
            top_ry * (1.14 + 0.20 * hit),
            Stroke::new(
                (2.0 * unit).max(0.8),
                with_alpha(Color32::WHITE, (hit * 165.0) as u8),
            ),
            0.0,
        );
    }
}

fn paint_tambourine(painter: &Painter, center: Pos2, radius: f32, unit: f32, pose: &DrumPose) {
    let hit = pose.hit.clamp(0.0, 1.0);
    let wobble = if hit > 0.001 {
        (pose.phase * std::f32::consts::TAU * 10.0).sin() * 0.24 * hit
    } else {
        0.0
    };
    let bounce = hit * 2.4 * unit;
    let center = Pos2::new(center.x + wobble * radius * 0.42, center.y - bounce);
    let r = radius * (1.0 + 0.035 * hit);

    if hit > 0.01 {
        fill_ellipse(
            painter,
            center,
            r * 1.30,
            r * 1.30,
            with_alpha(BRASS_LIGHT, (hit * 30.0) as u8),
            0.0,
        );
    }
    painter.circle_filled(center, r, Color32::from_rgb(88, 52, 30));
    painter.circle_filled(center, r * 0.86, Color32::from_rgb(158, 108, 60));
    let head_color = lerp_color(
        Color32::from_rgb(214, 194, 160),
        Color32::from_rgb(250, 242, 222),
        hit * 0.55,
    );
    painter.circle_filled(center, r * 0.73, head_color);
    painter.circle_stroke(
        center,
        r * 0.73,
        Stroke::new((1.2 * unit).max(0.5), Color32::from_rgb(128, 104, 80)),
    );
    painter.circle_stroke(
        center,
        r,
        Stroke::new((1.6 * unit).max(0.6), Color32::from_rgb(46, 28, 18)),
    );
    fill_ellipse(
        painter,
        Pos2::new(center.x - r * 0.16, center.y - r * 0.20),
        r * 0.28,
        r * 0.18,
        with_alpha(Color32::WHITE, 42 + (hit * 60.0) as u8),
        -0.5,
    );

    for index in 0..5 {
        let base = wobble + index as f32 * std::f32::consts::TAU / 5.0 + 0.35;
        for (offset, bright) in [(-0.09_f32, false), (0.09_f32, true)] {
            let angle = base + offset;
            let jingle_center = Pos2::new(
                center.x + angle.cos() * r * 0.88,
                center.y + angle.sin() * r * 0.88,
            );
            let jingle_radius = r
                * 0.15
                * (1.0
                    + if hit > 0.02 {
                        0.08 + 0.12
                            * (pose.phase * std::f32::consts::TAU * 19.0 + index as f32)
                                .sin()
                                .abs()
                            * hit
                    } else {
                        0.0
                    });
            let color = if bright {
                lerp_color(BRASS, BRASS_LIGHT, 0.4 + 0.5 * hit)
            } else {
                lerp_color(BRASS_DARK, BRASS, 0.4 + 0.4 * hit)
            };
            painter.circle_filled(jingle_center, jingle_radius, color);
            painter.circle_stroke(
                jingle_center,
                jingle_radius,
                Stroke::new((1.0 * unit).max(0.38), Color32::from_rgb(80, 56, 24)),
            );
            let dx = -angle.sin() * jingle_radius * 0.65;
            let dy = angle.cos() * jingle_radius * 0.65;
            painter.line_segment(
                [
                    Pos2::new(jingle_center.x - dx, jingle_center.y - dy),
                    Pos2::new(jingle_center.x + dx, jingle_center.y + dy),
                ],
                Stroke::new((1.0 * unit).max(0.4), Color32::from_rgb(72, 48, 20)),
            );
        }
    }
    if hit > 0.02 {
        painter.circle_stroke(
            center,
            r * (1.08 + 0.08 * hit),
            Stroke::new(
                (2.0 * unit).max(0.8),
                with_alpha(Color32::WHITE, (hit * 140.0) as u8),
            ),
        );
    }
}

fn paint_bar_chimes(painter: &Painter, top_center: Pos2, unit: f32, pose: &DrumPose) {
    let hit = pose.hit.clamp(0.0, 1.0);
    const TUBES: usize = 15;
    if hit > 0.01 {
        fill_ellipse(
            painter,
            Pos2::new(top_center.x, top_center.y + 32.0 * unit),
            34.0 * unit,
            38.0 * unit,
            with_alpha(BRASS_LIGHT, (hit * 22.0) as u8),
            0.0,
        );
    }
    let bar_rect = Rect::from_center_size(
        Pos2::new(top_center.x, top_center.y),
        egui_vec(64.0 * unit, 5.2 * unit),
    );
    painter.rect_filled(bar_rect, 2.0 * unit, Color32::from_rgb(92, 58, 36));
    painter.rect_stroke(
        bar_rect,
        2.0 * unit,
        Stroke::new((1.0 * unit).max(0.4), Color32::from_rgb(46, 28, 16)),
        StrokeKind::Inside,
    );
    painter.rect_filled(
        Rect::from_min_size(
            Pos2::new(bar_rect.left() + 3.0 * unit, bar_rect.top() + 1.0 * unit),
            egui_vec(
                (bar_rect.width() - 6.0 * unit).max(0.5),
                (1.2 * unit).max(0.4),
            ),
        ),
        0.0,
        with_alpha(BRASS_LIGHT, 55),
    );
    let spacing = 3.8 * unit;
    let start_x = top_center.x - spacing * (TUBES - 1) as f32 * 0.5;
    let wave = pose.phase * std::f32::consts::TAU * 5.2;
    for index in 0..TUBES {
        let fraction = index as f32 / (TUBES - 1) as f32;
        let length = (58.0 - fraction * 14.0) * unit;
        let x0 = start_x + index as f32 * spacing;
        let angle = if hit > 0.001 {
            (wave + fraction * 4.2).sin() * hit * 0.16
        } else {
            0.0
        };
        let top = Pos2::new(x0, top_center.y + 2.3 * unit);
        let bottom = Pos2::new(x0 + angle * length, top.y + length);
        let nx = length;
        let ny = -(bottom.x - top.x);
        let norm = (nx * nx + ny * ny).sqrt().max(1.0);
        let half_width = 1.2 * unit;
        let ox = nx / norm * half_width;
        let oy = ny / norm * half_width;
        let corners = vec![
            Pos2::new(top.x - ox, top.y - oy),
            Pos2::new(bottom.x - ox, bottom.y - oy),
            Pos2::new(bottom.x + ox, bottom.y + oy),
            Pos2::new(top.x + ox, top.y + oy),
        ];
        let brightness = 0.28 + 0.5 * hit + if index % 2 == 0 { 0.10 } else { 0.0 };
        let color = lerp_color(BRASS, BRASS_LIGHT, brightness);
        painter.add(Shape::convex_polygon(
            corners,
            color,
            Stroke::new((0.7 * unit).max(0.32), Color32::from_rgb(90, 62, 26)),
        ));
        let highlight_top = Pos2::new(top.x - ox * 0.45, top.y + 1.5 * unit);
        let highlight_bottom = Pos2::new(bottom.x - ox * 0.45, bottom.y - 1.5 * unit);
        painter.line_segment(
            [highlight_top, highlight_bottom],
            Stroke::new(
                (0.8 * unit).max(0.35),
                with_alpha(Color32::WHITE, 80 + (hit * 100.0) as u8),
            ),
        );
        painter.circle_filled(
            Pos2::new(top.x, top.y - 1.3 * unit),
            (0.85 * unit).max(0.35),
            BRASS_DARK,
        );
    }
}

fn paint_percussion_shadows(painter: &Painter, unit: f32, px: f32, floor_y: f32) {
    let unit = unit * 0.93;
    let soft = Color32::from_rgba_unmultiplied(0, 0, 0, 92);
    for (dx, rx, ry) in [
        (-112.0_f32, 100.0_f32, 16.0_f32),
        (68.0, 110.0, 20.0),
        (160.0, 44.0, 11.0),
        (-38.0, 38.0, 9.0),
    ] {
        fill_ellipse(
            painter,
            Pos2::new(px + dx * unit, floor_y + 4.0 * unit),
            rx * unit,
            ry * unit,
            soft,
            0.0,
        );
    }
}

fn paint_percussion(
    painter: &Painter,
    unit: f32,
    px: f32,
    floor_y: f32,
    pieces: &[DrumPose; PIECE_COUNT],
) {
    // Slightly compact percussion section on the right of the main kit:
    // timbales on the left, tall congas in front, bongos peeking out from
    // behind the congas, and the bar chimes/tambourine on shorter stands.
    let unit = unit * 0.93;
    let timbale_high = Pos2::new(px - 140.0 * unit, floor_y - 186.0 * unit);
    let timbale_low = Pos2::new(px - 85.0 * unit, floor_y - 174.0 * unit);
    let conga_high = Pos2::new(px + 35.0 * unit, floor_y - 190.0 * unit);
    let conga_low = Pos2::new(px + 100.0 * unit, floor_y - 204.0 * unit);
    // Bongos sit lower so their lower shells are hidden behind the congas.
    let bongo_high = Pos2::new(px + 30.0 * unit, floor_y - 258.0 * unit);
    let bongo_low = Pos2::new(px + 88.0 * unit, floor_y - 264.0 * unit);
    let tambourine = Pos2::new(px + 160.0 * unit, floor_y - 320.0 * unit);
    let chime_top = Pos2::new(px - 38.0 * unit, floor_y - 350.0 * unit);
    let chrome = Stroke::new((2.2 * unit).max(0.65), CHROME);

    // Short bar-chime stand on the left of the percussion cluster.
    let chime_post = px - 17.0 * unit;
    paint_cymbal_stand(
        painter,
        Pos2::new(chime_post, floor_y - 352.0 * unit),
        floor_y,
        24.0 * unit,
        unit,
    );
    painter.line_segment(
        [
            Pos2::new(chime_post, floor_y - 351.0 * unit),
            Pos2::new(chime_top.x + 31.0 * unit, chime_top.y),
        ],
        chrome,
    );

    // Short stand for the tambourine on the right edge.
    let tamb_post = px + 160.0 * unit;
    paint_cymbal_stand(
        painter,
        Pos2::new(tamb_post, floor_y - 358.0 * unit),
        floor_y,
        24.0 * unit,
        unit,
    );
    painter.line_segment(
        [
            Pos2::new(tamb_post, floor_y - 356.0 * unit),
            Pos2::new(tambourine.x, floor_y - 356.0 * unit),
        ],
        chrome,
    );
    painter.line_segment(
        [
            Pos2::new(tambourine.x, floor_y - 356.0 * unit),
            Pos2::new(tambourine.x, tambourine.y - 34.0 * unit),
        ],
        Stroke::new((1.8 * unit).max(0.6), CHROME),
    );

    // Bongo stand hidden mostly behind the congas.
    let bongo_post = px + 57.0 * unit;
    paint_cymbal_stand(
        painter,
        Pos2::new(bongo_post, floor_y - 268.0 * unit),
        floor_y,
        26.0 * unit,
        unit,
    );
    painter.line_segment(
        [
            Pos2::new(bongo_post, floor_y - 268.0 * unit),
            Pos2::new(bongo_high.x, bongo_high.y + 14.0 * unit),
        ],
        chrome,
    );
    painter.line_segment(
        [
            Pos2::new(bongo_post, floor_y - 268.0 * unit),
            Pos2::new(bongo_low.x, bongo_low.y + 14.0 * unit),
        ],
        chrome,
    );

    // Timbale stand to the left of the congas.
    let timbale_post = px - 112.0 * unit;
    paint_cymbal_stand(
        painter,
        Pos2::new(timbale_post, floor_y - 182.0 * unit),
        floor_y,
        26.0 * unit,
        unit,
    );
    painter.line_segment(
        [
            Pos2::new(timbale_post, floor_y - 182.0 * unit),
            Pos2::new(timbale_high.x, timbale_high.y + 10.0 * unit),
        ],
        chrome,
    );
    painter.line_segment(
        [
            Pos2::new(timbale_post, floor_y - 182.0 * unit),
            Pos2::new(timbale_low.x, timbale_low.y + 10.0 * unit),
        ],
        chrome,
    );

    for (top, radius, depth) in [
        (conga_high, 45.0 * unit, 160.0 * unit),
        (conga_low, 51.0 * unit, 184.0 * unit),
    ] {
        paint_drum_legs(
            painter,
            top.x,
            top.y + depth * 0.80,
            floor_y,
            radius * 0.72,
            unit,
        );
    }

    paint_bar_chimes(painter, chime_top, unit, &pieces[BAR_CHIMES]);
    paint_tambourine(painter, tambourine, 35.0 * unit, unit, &pieces[TAMBOURINE]);

    // Bongos are painted before the congas so the congas overlap them.
    let bongo_shell = Color32::from_rgb(112, 64, 36);
    let bongo_dark = Color32::from_rgb(58, 30, 16);
    let bongo_light = Color32::from_rgb(186, 120, 74);
    paint_wood_drum(
        painter,
        bongo_low,
        37.0 * unit,
        68.0 * unit,
        unit,
        &pieces[BONGO_LOW],
        bongo_shell,
        bongo_dark,
        bongo_light,
    );
    paint_wood_drum(
        painter,
        bongo_high,
        35.0 * unit,
        62.0 * unit,
        unit,
        &pieces[BONGO_HIGH],
        bongo_shell,
        bongo_dark,
        bongo_light,
    );

    paint_timbale(
        painter,
        timbale_high,
        42.0 * unit,
        68.0 * unit,
        unit,
        &pieces[TIMBALE_HIGH],
    );
    paint_timbale(
        painter,
        timbale_low,
        46.0 * unit,
        76.0 * unit,
        unit,
        &pieces[TIMBALE_LOW],
    );
    let conga_shell = Color32::from_rgb(148, 82, 42);
    let conga_dark = Color32::from_rgb(78, 38, 22);
    let conga_light = Color32::from_rgb(210, 142, 88);
    paint_wood_drum(
        painter,
        conga_low,
        51.0 * unit,
        184.0 * unit,
        unit,
        &pieces[CONGA_LOW],
        conga_shell,
        conga_dark,
        conga_light,
    );
    paint_wood_drum(
        painter,
        conga_high,
        45.0 * unit,
        160.0 * unit,
        unit,
        &pieces[CONGA_HIGH],
        conga_shell,
        conga_dark,
        conga_light,
    );
}

fn paint_thai_shadows(painter: &Painter, unit: f32, tx: f32, floor_y: f32) {
    let soft = Color32::from_rgba_unmultiplied(0, 0, 0, 88);
    let wide = Color32::from_rgba_unmultiplied(0, 0, 0, 55);
    fill_ellipse(
        painter,
        Pos2::new(tx - 20.0 * unit, floor_y + 4.0 * unit),
        112.0 * unit,
        16.0 * unit,
        wide,
        0.0,
    );
    fill_ellipse(
        painter,
        Pos2::new(tx - 20.0 * unit, floor_y + 5.0 * unit),
        86.0 * unit,
        9.0 * unit,
        soft,
        0.0,
    );
}

fn paint_table_chab_disc(
    painter: &Painter,
    center: Pos2,
    radius: f32,
    unit: f32,
    rotation: f32,
    hit: f32,
    shade: f32,
) {
    let r = radius * (1.0 + 0.04 * hit);
    let ry = r * 0.34;
    let edge = Color32::from_rgb(112, 78, 28);
    let shadow = Color32::from_rgb(158, 120, 50);
    let brass = Color32::from_rgb(201, 166, 80);
    let light = Color32::from_rgb(255, 244, 196);

    fill_ellipse(
        painter,
        Pos2::new(center.x, center.y + 1.4 * unit),
        r,
        ry,
        with_alpha(edge, 225),
        rotation,
    );
    let face = with_alpha(lerp_color(brass, light, hit * 0.30), (255.0 * shade) as u8);
    fill_ellipse(painter, center, r, ry, face, rotation);
    stroke_ellipse(
        painter,
        center,
        r,
        ry,
        Stroke::new((1.2 * unit).max(0.44), edge),
        rotation,
    );
    stroke_ellipse(
        painter,
        center,
        r * 0.90,
        ry * 0.87,
        Stroke::new(
            (2.2 * unit).max(0.7),
            with_alpha(shadow, (95.0 * shade) as u8),
        ),
        rotation,
    );
    stroke_ellipse(
        painter,
        center,
        r * 0.76,
        ry * 0.72,
        Stroke::new(
            (0.8 * unit).max(0.32),
            with_alpha(shadow, (120.0 * shade) as u8),
        ),
        rotation,
    );
    stroke_ellipse(
        painter,
        center,
        r * 0.70,
        ry * 0.66,
        Stroke::new(
            (0.7 * unit).max(0.30),
            with_alpha(light, (130.0 * shade) as u8),
        ),
        rotation,
    );
    fill_ellipse(
        painter,
        Pos2::new(center.x - r * 0.42, center.y - ry * 0.34),
        r * 0.30,
        ry * 0.22,
        with_alpha(Color32::WHITE, ((110.0 + hit * 70.0) * shade) as u8),
        rotation,
    );
    fill_ellipse(
        painter,
        Pos2::new(center.x + r * 0.46, center.y + ry * 0.30),
        r * 0.24,
        ry * 0.18,
        with_alpha(Color32::from_rgb(255, 236, 175), (65.0 * shade) as u8),
        rotation,
    );

    // Shallow raised dome on the resting disc.
    let dome_rx = r * 0.50;
    let dome_ry = ry * 0.60;
    let dome_c = Pos2::new(center.x, center.y - ry * 0.06);
    fill_ellipse(
        painter,
        Pos2::new(dome_c.x + 0.8 * unit, dome_c.y + 1.6 * unit),
        dome_rx,
        dome_ry,
        with_alpha(shadow, (185.0 * shade) as u8),
        rotation,
    );
    fill_ellipse(
        painter,
        dome_c,
        dome_rx,
        dome_ry,
        with_alpha(
            lerp_color(Color32::from_rgb(216, 184, 100), light, 0.15 + hit * 0.3),
            (250.0 * shade) as u8,
        ),
        rotation,
    );
    fill_ellipse(
        painter,
        Pos2::new(dome_c.x - dome_rx * 0.22, dome_c.y - dome_ry * 0.24),
        dome_rx * 0.58,
        dome_ry * 0.46,
        with_alpha(light, (195.0 * shade) as u8),
        rotation,
    );
    fill_ellipse(
        painter,
        Pos2::new(dome_c.x - dome_rx * 0.28, dome_c.y - dome_ry * 0.32),
        dome_rx * 0.30,
        dome_ry * 0.22,
        with_alpha(Color32::WHITE, (180.0 * shade) as u8),
        rotation,
    );
    stroke_ellipse(
        painter,
        dome_c,
        dome_rx,
        dome_ry,
        Stroke::new(
            (1.1 * unit).max(0.40),
            with_alpha(shadow, (225.0 * shade) as u8),
        ),
        rotation,
    );
    fill_ellipse(
        painter,
        dome_c,
        dome_rx * 0.30,
        dome_ry * 0.30,
        with_alpha(light, (230.0 * shade) as u8),
        rotation,
    );
    painter.circle_filled(
        dome_c,
        (2.0 * unit).max(0.6),
        with_alpha(Color32::from_rgb(150, 34, 26), (255.0 * shade) as u8),
    );
}

fn paint_thai_table_chab(
    painter: &Painter,
    center: Pos2,
    radius: f32,
    unit: f32,
    closed: &DrumPose,
    open: &DrumPose,
) {
    let (hit, phase, open_amount) = if open.hit >= closed.hit {
        (open.hit.clamp(0.0, 1.0), open.phase, 1.0)
    } else {
        (closed.hit.clamp(0.0, 1.0), closed.phase, 0.0)
    };
    let (wobble_amp, wobble_freq, squeeze_amp) = if open_amount > 0.5 {
        (0.10, 5.8, 0.20)
    } else {
        (0.07, 8.4, 0.13)
    };
    let (wobble, squeeze) = if hit > 0.002 {
        (
            (phase * std::f32::consts::TAU * wobble_freq).sin() * wobble_amp * hit,
            (((phase * std::f32::consts::TAU * wobble_freq).cos() * 0.5 + 0.5) * squeeze_amp * hit),
        )
    } else {
        (0.0, 0.0)
    };
    let bounce = hit * 3.2 * unit;
    let center = Pos2::new(center.x, center.y - bounce);
    let spread = 1.0 - squeeze;
    let back_c = Pos2::new(
        center.x - 11.0 * unit * spread,
        center.y - 2.0 * unit * spread,
    );
    let front_c = Pos2::new(
        center.x + 11.0 * unit * spread,
        center.y + 2.0 * unit * spread,
    );
    let back_rot = -0.04 - wobble * 0.8;
    let front_rot = 0.03 + wobble;

    let cord = Color32::from_rgb(190, 46, 36);
    if hit > 0.01 {
        fill_ellipse(
            painter,
            center,
            radius * 1.72,
            radius * 0.62,
            with_alpha(BRASS_LIGHT, (hit * 44.0) as u8),
            0.0,
        );
        stroke_ellipse(
            painter,
            center,
            radius * (1.44 + 0.10 * hit),
            radius * (0.50 + 0.05 * hit),
            Stroke::new(
                (2.0 * unit).max(0.65),
                with_alpha(Color32::WHITE, (hit * (140.0 + 45.0 * open_amount)) as u8),
            ),
            0.0,
        );
    }

    // Red cord loop and tassel lying on the table beside the pair.
    let loop_c = Pos2::new(
        center.x + 27.0 * unit + wobble * 14.0 * unit,
        center.y - 13.0 * unit,
    );
    stroke_ellipse(
        painter,
        loop_c,
        10.0 * unit,
        4.0 * unit,
        Stroke::new((2.1 * unit).max(0.65), cord),
        -0.12,
    );
    painter.line_segment(
        [
            Pos2::new(loop_c.x - 7.0 * unit, loop_c.y + 2.5 * unit),
            Pos2::new(loop_c.x - 15.0 * unit, loop_c.y + 4.0 * unit),
        ],
        Stroke::new((1.9 * unit).max(0.6), cord),
    );
    painter.circle_filled(
        Pos2::new(loop_c.x - 15.5 * unit, loop_c.y + 4.0 * unit),
        (1.5 * unit).max(0.5),
        cord,
    );

    paint_table_chab_disc(painter, back_c, radius, unit, back_rot, hit, 0.88);
    paint_table_chab_disc(painter, front_c, radius * 1.04, unit, front_rot, hit, 1.0);
}

fn paint_thai_ching(
    painter: &Painter,
    center: Pos2,
    radius: f32,
    unit: f32,
    closed: &DrumPose,
    open: &DrumPose,
) {
    let closed_hit = closed.hit.clamp(0.0, 1.0);
    let open_hit = open.hit.clamp(0.0, 1.0);
    let hit = closed_hit.max(open_hit);
    // Clapped pair: closed hits keep the cups pressed together, open hits
    // let them spring apart briefly before snapping back.
    let mut gap = 0.0;
    let mut wobble = 0.0;
    if closed_hit > 0.001 {
        gap += closed_hit * 2.4 * unit * (closed.phase * std::f32::consts::TAU * 11.0).sin().abs();
        wobble += (closed.phase * std::f32::consts::TAU * 8.5).sin() * 0.06 * closed_hit;
    }
    if open_hit > 0.001 {
        gap += open_hit * 7.5 * unit * (open.phase * std::f32::consts::TAU * 6.8).sin().abs();
        wobble += (open.phase * std::f32::consts::TAU * 6.2).sin() * 0.10 * open_hit;
    }
    let bounce = hit * 2.0 * unit;
    let center = Pos2::new(center.x, center.y - bounce);
    let r = radius * (1.0 + 0.05 * hit);
    let rx = r * 0.94;
    let rim_ry = r * 0.26;
    let dome_rx = r * 0.64;
    let dome_ry = r * 0.40;
    let dome_offset = r * 0.32;
    let top_plane = center.y - gap * 0.5;
    let bottom_plane = center.y + gap * 0.5;

    if hit > 0.01 {
        fill_ellipse(
            painter,
            center,
            r * 1.75,
            r * 1.15,
            with_alpha(BRASS_LIGHT, (hit * 46.0) as u8),
            0.0,
        );
        stroke_ellipse(
            painter,
            center,
            r * (1.42 + 0.18 * hit),
            r * (1.02 + 0.12 * hit),
            Stroke::new(
                (2.0 * unit).max(0.65),
                with_alpha(Color32::WHITE, (hit * 150.0) as u8),
            ),
            0.0,
        );
    }

    let edge = Color32::from_rgb(118, 84, 32);
    let mid = Color32::from_rgb(190, 156, 84);
    let light = Color32::from_rgb(248, 236, 186);
    let mid_face = lerp_color(Color32::from_rgb(206, 172, 96), light, 0.10 + hit * 0.32);

    // The ching pair is clamped rim-to-rim: two wide shallow cups married at
    // the middle, domes pointing out on both sides and the red cord on top.
    // Bottom cup (dome pointing down).
    let bottom_rim = Pos2::new(center.x - wobble * 3.0 * unit, bottom_plane);
    let bottom_dome = Pos2::new(bottom_rim.x, bottom_rim.y + dome_offset);
    fill_ellipse(
        painter,
        bottom_dome,
        dome_rx,
        dome_ry,
        lerp_color(mid, light, 0.10 + hit * 0.25),
        wobble,
    );
    fill_ellipse(
        painter,
        Pos2::new(
            bottom_dome.x - dome_rx * 0.26,
            bottom_dome.y + dome_ry * 0.14,
        ),
        dome_rx * 0.48,
        dome_ry * 0.38,
        with_alpha(light, 175),
        wobble,
    );
    stroke_ellipse(
        painter,
        bottom_dome,
        dome_rx,
        dome_ry,
        Stroke::new((1.2 * unit).max(0.42), edge),
        wobble,
    );
    fill_ellipse(painter, bottom_rim, rx, rim_ry, mid, wobble);
    stroke_ellipse(
        painter,
        bottom_rim,
        rx,
        rim_ry,
        Stroke::new((1.25 * unit).max(0.45), edge),
        wobble,
    );
    fill_ellipse(
        painter,
        Pos2::new(bottom_rim.x - rx * 0.26, bottom_rim.y - rim_ry * 0.20),
        rx * 0.46,
        rim_ry * 0.34,
        with_alpha(light, 175),
        wobble,
    );

    // Top cup (dome pointing up), drawn in front and slightly lifted when the
    // open hit makes the pair breathe apart.
    let top_rim = Pos2::new(center.x + wobble * 3.0 * unit, top_plane);
    let top_dome = Pos2::new(top_rim.x, top_rim.y - dome_offset);
    fill_ellipse(
        painter,
        Pos2::new(top_dome.x, top_dome.y + 1.2 * unit),
        dome_rx,
        dome_ry,
        with_alpha(edge, 220),
        wobble,
    );
    fill_ellipse(painter, top_dome, dome_rx, dome_ry, mid_face, wobble);
    fill_ellipse(
        painter,
        Pos2::new(top_dome.x - dome_rx * 0.20, top_dome.y - dome_ry * 0.26),
        dome_rx * 0.60,
        dome_ry * 0.52,
        with_alpha(light, 195),
        wobble,
    );
    fill_ellipse(
        painter,
        Pos2::new(top_dome.x - dome_rx * 0.30, top_dome.y - dome_ry * 0.36),
        dome_rx * 0.34,
        dome_ry * 0.28,
        with_alpha(Color32::WHITE, 185),
        wobble,
    );
    stroke_ellipse(
        painter,
        Pos2::new(top_dome.x + dome_rx * 0.05, top_dome.y + dome_ry * 0.10),
        dome_rx * 0.86,
        dome_ry * 0.80,
        Stroke::new((2.0 * unit).max(0.65), with_alpha(edge, 115)),
        wobble,
    );
    stroke_ellipse(
        painter,
        top_dome,
        dome_rx,
        dome_ry,
        Stroke::new((1.3 * unit).max(0.45), edge),
        wobble,
    );
    for k in [0.98_f32, 0.82] {
        stroke_ellipse(
            painter,
            Pos2::new(top_dome.x, top_dome.y + dome_ry * 0.20),
            dome_rx * k,
            dome_ry * k * 0.80,
            Stroke::new((0.85 * unit).max(0.32), with_alpha(edge, 105)),
            wobble,
        );
    }
    // Thick mated rim band on top.
    fill_ellipse(painter, top_rim, rx * 1.02, rim_ry * 1.05, mid, wobble);
    stroke_ellipse(
        painter,
        top_rim,
        rx * 1.02,
        rim_ry * 1.05,
        Stroke::new((1.3 * unit).max(0.45), edge),
        wobble,
    );
    fill_ellipse(
        painter,
        Pos2::new(top_rim.x - rx * 0.28, top_rim.y - rim_ry * 0.26),
        rx * 0.50,
        rim_ry * 0.36,
        with_alpha(light, 190),
        wobble,
    );

    // Red braided cord loop emerging from the apex of the top dome.
    let cord = Color32::from_rgb(190, 44, 36);
    let hole = Pos2::new(top_dome.x, top_dome.y - dome_ry * 0.80);
    painter.circle_filled(hole, (2.4 * unit).max(0.7), Color32::from_rgb(120, 30, 24));
    let loop_points = [
        hole,
        Pos2::new(hole.x + r * 0.14, hole.y - r * 0.28),
        Pos2::new(hole.x + r * 0.10, hole.y - r * 0.52),
        Pos2::new(hole.x - r * 0.06, hole.y - r * 0.54),
        Pos2::new(hole.x - r * 0.18, hole.y - r * 0.34),
        Pos2::new(hole.x - r * 0.10, hole.y - r * 0.10),
        hole,
    ];
    let cord_stroke = Stroke::new((2.3 * unit).max(0.72), cord);
    for pair in loop_points.windows(2) {
        painter.line_segment([pair[0], pair[1]], cord_stroke);
    }
    for point in loop_points {
        painter.circle_filled(point, (1.35 * unit).max(0.5), cord);
    }
    painter.circle_filled(hole, (2.5 * unit).max(0.72), Color32::from_rgb(152, 34, 26));
}

fn paint_thai_cymbals(
    painter: &Painter,
    unit: f32,
    tx: f32,
    floor_y: f32,
    pieces: &[DrumPose; PIECE_COUNT],
) {
    // A low wooden table at the far left with the paired Thai chab lying
    // together on it and the clamped ching cup pair resting beside them.
    let cx = tx - 20.0 * unit;
    let top_y = floor_y - 104.0 * unit;
    let back_y = top_y - 24.0 * unit;
    let wood_top = Color32::from_rgb(118, 72, 42);
    let wood_edge = Color32::from_rgb(74, 42, 24);
    let wood_dark = Color32::from_rgb(52, 29, 16);
    let wood_light = Color32::from_rgb(158, 104, 64);

    let fl = Pos2::new(cx - 82.0 * unit, top_y);
    let fr = Pos2::new(cx + 82.0 * unit, top_y);
    let bl = Pos2::new(cx - 68.0 * unit, back_y);
    let br = Pos2::new(cx + 68.0 * unit, back_y);

    // Back legs (darker, behind the tabletop).
    for x in [bl.x + 12.0 * unit, br.x - 12.0 * unit] {
        painter.line_segment(
            [
                Pos2::new(x, back_y + 4.0 * unit),
                Pos2::new(x, floor_y - 2.0 * unit),
            ],
            Stroke::new((6.0 * unit).max(1.5), wood_dark),
        );
    }
    // Front legs and lower stretcher.
    let front_leg_y = floor_y - 0.72 * (floor_y - top_y);
    painter.line_segment(
        [
            Pos2::new(fl.x + 11.0 * unit, front_leg_y),
            Pos2::new(fr.x - 11.0 * unit, front_leg_y),
        ],
        Stroke::new((4.0 * unit).max(1.2), wood_dark),
    );
    for x in [fl.x + 11.0 * unit, fr.x - 11.0 * unit] {
        let top = Pos2::new(x, top_y + 5.0 * unit);
        let bottom = Pos2::new(x, floor_y);
        painter.line_segment([top, bottom], Stroke::new((7.5 * unit).max(1.8), wood_edge));
        painter.line_segment(
            [
                Pos2::new(x - 2.0 * unit, top.y),
                Pos2::new(x - 2.0 * unit, bottom.y),
            ],
            Stroke::new((1.5 * unit).max(0.5), with_alpha(wood_light, 145)),
        );
    }

    // Top surface with a soft sheen and plank seams in perspective.
    painter.add(Shape::convex_polygon(
        vec![fl, fr, br, bl],
        wood_top,
        Stroke::NONE,
    ));
    let sheen = vec![
        Pos2::new(fl.x + 12.0 * unit, top_y - 2.0 * unit),
        Pos2::new(fr.x - 12.0 * unit, top_y - 2.0 * unit),
        Pos2::new(br.x - 8.0 * unit, back_y + 5.0 * unit),
        Pos2::new(bl.x + 8.0 * unit, back_y + 5.0 * unit),
    ];
    painter.add(Shape::convex_polygon(
        sheen,
        with_alpha(wood_light, 50),
        Stroke::NONE,
    ));
    for t in [0.36_f32, 0.68] {
        let l = Pos2::new(fl.x + (bl.x - fl.x) * t, fl.y + (bl.y - fl.y) * t);
        let r = Pos2::new(fr.x + (br.x - fr.x) * t, fr.y + (br.y - fr.y) * t);
        painter.line_segment(
            [l, r],
            Stroke::new((1.0 * unit).max(0.4), with_alpha(wood_dark, 95)),
        );
    }
    painter.add(Shape::convex_polygon(
        vec![fl, fr, br, bl],
        Color32::TRANSPARENT,
        Stroke::new((1.2 * unit).max(0.45), with_alpha(wood_dark, 175)),
    ));

    // Front edge fascia and lip highlight.
    let fascia = vec![
        fl,
        fr,
        Pos2::new(fr.x, fr.y + 7.0 * unit),
        Pos2::new(fl.x, fl.y + 7.0 * unit),
    ];
    painter.add(Shape::convex_polygon(fascia, wood_edge, Stroke::NONE));
    painter.line_segment([fl, fr], Stroke::new((1.4 * unit).max(0.5), wood_light));
    painter.line_segment(
        [
            Pos2::new(fl.x, fl.y + 7.0 * unit),
            Pos2::new(fr.x, fr.y + 7.0 * unit),
        ],
        Stroke::new((1.0 * unit).max(0.4), with_alpha(wood_dark, 190)),
    );

    // Soft contact shadows on the tabletop under the instruments.
    let contact = Color32::from_rgba_unmultiplied(0, 0, 0, 64);
    fill_ellipse(
        painter,
        Pos2::new(cx - 30.0 * unit, top_y - 12.0 * unit),
        45.0 * unit,
        9.0 * unit,
        contact,
        0.0,
    );
    fill_ellipse(
        painter,
        Pos2::new(tx + 32.0 * unit, top_y - 10.0 * unit),
        23.0 * unit,
        6.0 * unit,
        contact,
        0.0,
    );

    // Paired chab lying flat together on the left of the tabletop.
    paint_thai_table_chab(
        painter,
        Pos2::new(cx - 30.0 * unit, top_y - 13.0 * unit),
        30.0 * unit,
        unit,
        &pieces[CHAB_CLOSED],
        &pieces[CHAB_OPEN],
    );
    // Clamped ching pair resting upright on the right of the tabletop.
    let ching_radius = 19.0 * unit;
    paint_thai_ching(
        painter,
        Pos2::new(tx + 32.0 * unit, top_y - 11.0 * unit - 0.70 * ching_radius),
        ching_radius,
        unit,
        &pieces[CHING_CLOSED],
        &pieces[CHING_OPEN],
    );
}

fn fill_ellipse(painter: &Painter, center: Pos2, rx: f32, ry: f32, color: Color32, rotation: f32) {
    painter.add(Shape::convex_polygon(
        ellipse_points(center, rx, ry, rotation),
        color,
        Stroke::NONE,
    ));
}

fn stroke_ellipse(
    painter: &Painter,
    center: Pos2,
    rx: f32,
    ry: f32,
    stroke: Stroke,
    rotation: f32,
) {
    painter.add(Shape::convex_polygon(
        ellipse_points(center, rx, ry, rotation),
        Color32::TRANSPARENT,
        stroke,
    ));
}

fn egui_vec(x: f32, y: f32) -> eframe::egui::Vec2 {
    eframe::egui::vec2(x, y)
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| {
        (x as f32 + (y as f32 - x as f32) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Color32::from_rgb(mix(a.r(), b.r()), mix(a.g(), b.g()), mix(a.b(), b.b()))
}

fn with_alpha(color: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
}

#[cfg(test)]
mod tests {
    use super::*;
    use karaoke_player::model::{SourceFormat, TimedEvent};
    use karaoke_player::tempo::TempoMap;

    fn test_song(events: Vec<TimedEvent>) -> Song {
        Song {
            format: SourceFormat::Kmid,
            title: None,
            artist: None,
            key: None,
            language: None,
            info: Vec::new(),
            tempo_map: TempoMap::new(480),
            time_signatures: Vec::new(),
            ticks_per_quarter: 480,
            bpm: 120.0,
            duration_us: 8_000_000,
            track_count: 1,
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

    fn drum_hit(at_us: u64, key: u8, velocity: u8, channel: u8) -> TimedEvent {
        TimedEvent {
            at_us,
            tick: at_us / 500_000 * 480,
            track: 0,
            kind: EventKind::NoteOn {
                channel,
                key,
                velocity,
            },
        }
    }

    #[test]
    fn timeline_maps_all_gm_drums_and_ignores_melodic_notes() {
        let events = vec![
            drum_hit(100_000, 35, 127, 9), // kick left (acoustic bass drum)
            drum_hit(100_000, 36, 127, 9), // kick right (bass drum 1)
            drum_hit(100_000, 38, 100, 9), // snare
            drum_hit(100_000, 46, 90, 9),  // open hi-hat
            drum_hit(100_000, 50, 80, 9),  // high tom
            drum_hit(100_000, 48, 80, 9),  // hi-mid tom
            drum_hit(100_000, 47, 80, 9),  // low-mid tom
            drum_hit(100_000, 45, 80, 9),  // low tom
            drum_hit(100_000, 43, 80, 9),  // high floor tom
            drum_hit(100_000, 41, 80, 9),  // low floor tom
            drum_hit(100_000, 49, 110, 9), // crash 1
            drum_hit(100_000, 55, 110, 9), // splash
            drum_hit(100_000, 57, 110, 9), // crash 2
            drum_hit(100_000, 52, 110, 9), // china
            drum_hit(100_000, 51, 100, 9), // ride
            drum_hit(100_000, 56, 100, 9), // cowbell
            drum_hit(100_000, 38, 127, 0), // melodic channel (ignored)
        ];
        let timeline = DrumTimeline::build(&test_song(events));
        let scene = timeline.sample(100_000);
        assert!((scene.pieces[KICK_LEFT].hit - 1.0).abs() < 0.001);
        assert!((scene.pieces[KICK_RIGHT].hit - 1.0).abs() < 0.001);
        assert!((scene.pieces[SNARE].hit - 100.0 / 127.0).abs() < 0.001);
        assert!(scene.pieces[HI_HAT].hit > 0.0);
        assert!(scene.pieces[HI_HAT].open > 0.0);
        for piece in [
            TOM_HIGH,
            TOM_HI_MID,
            TOM_LOW_MID,
            TOM_LOW,
            FLOOR_TOM_HIGH,
            FLOOR_TOM_LOW,
            CRASH_1,
            SPLASH,
            CRASH_2,
            CHINA,
            RIDE,
            COWBELL,
        ] {
            assert!(
                scene.pieces[piece].hit > 0.0,
                "piece {piece} did not trigger"
            );
        }
    }

    #[test]
    fn hits_decay_and_paused_or_empty_positions_are_static() {
        let events = vec![
            drum_hit(500_000, 36, 127, 9),
            drum_hit(500_000, 42, 110, 9), // closed hi-hat
        ];
        let timeline = DrumTimeline::build(&test_song(events));
        let before = timeline.sample(400_000);
        assert_eq!(before, DrumScene::default());

        let at_hit = timeline.sample(500_000);
        assert!(at_hit.pieces[KICK_RIGHT].hit > 0.99);
        assert!(at_hit.pieces[KICK_LEFT].hit == 0.0);
        assert!(at_hit.pieces[HI_HAT].hit > 0.85);
        assert_eq!(at_hit.pieces[HI_HAT].open, 0.0);

        let later = timeline.sample(650_000);
        assert!(later.pieces[KICK_RIGHT].hit < at_hit.pieces[KICK_RIGHT].hit);
        assert!(later.pieces[KICK_RIGHT].hit > 0.0);
        assert!(later.pieces[KICK_RIGHT].phase > 0.0);

        let long_after = timeline.sample(2_000_000);
        assert_eq!(long_after, DrumScene::default());
    }

    #[test]
    fn closed_hi_hat_clears_open_state_and_velocity_scales_strength() {
        let events = vec![
            drum_hit(100_000, 46, 127, 9),
            drum_hit(300_000, 42, 127, 9),
            drum_hit(500_000, 36, 32, 9),
        ];
        let timeline = DrumTimeline::build(&test_song(events));
        let open = timeline.sample(100_000);
        assert!(open.pieces[HI_HAT].open > 0.9);
        let closed = timeline.sample(300_000);
        assert_eq!(closed.pieces[HI_HAT].open, 0.0);
        assert!(closed.pieces[HI_HAT].hit > 0.9);
        let soft = timeline.sample(500_000);
        assert!((soft.pieces[KICK_RIGHT].hit - 32.0 / 127.0).abs() < 0.001);
    }

    #[test]
    fn paints_studio_and_animated_kit() {
        let ctx = eframe::egui::Context::default();
        let mut raw = eframe::egui::RawInput::default();
        let rect = Rect::from_min_size(Pos2::ZERO, eframe::egui::vec2(640.0, 360.0));
        raw.screen_rect = Some(rect);
        let mut scene = DrumScene::default();
        for (index, pose) in scene.pieces.iter_mut().enumerate() {
            pose.hit = 0.85;
            pose.phase = 0.04 + index as f32 * 0.007;
            pose.open = if index == HI_HAT { 0.7 } else { 0.0 };
        }
        for scene in [DrumScene::default(), scene] {
            let mut output = ctx.run_ui(raw.clone(), |ui| {
                paint_drums(ui.painter(), rect, &scene, false, false);
            });
            assert!(!output.shapes.is_empty());
            output.textures_delta.clear();
        }
    }

    #[test]
    fn drum_sticks_and_metronome_bell_map_to_snare() {
        for key in [31, 34, 37, 38, 40] {
            let mut live = DrumTimeline::default();
            live.record(9, key, 100, 1_000_000);
            let scene = live.sample(1_000_000);
            assert!(
                (scene.pieces[SNARE].hit - 100.0 / 127.0).abs() < 0.001,
                "note {key} did not animate the snare"
            );
        }
    }

    #[test]
    fn live_recorded_hits_sample_in_real_time() {
        let mut live = DrumTimeline::default();
        // Wrong channel and unmapped notes are ignored.
        live.record(0, 36, 127, 1_000_000);
        live.record(9, 70, 127, 1_000_000);
        live.record(9, 36, 127, 1_000_000);
        live.record(9, 46, 90, 1_000_000);
        let now = live.sample(1_000_000);
        assert!((now.pieces[KICK_RIGHT].hit - 1.0).abs() < 0.001);
        assert!(now.pieces[HI_HAT].hit > 0.7);
        assert!(now.pieces[HI_HAT].open > 0.9);

        let later = live.sample(1_200_000);
        assert!(later.pieces[KICK_RIGHT].hit > 0.0);
        assert!(later.pieces[KICK_RIGHT].hit < now.pieces[KICK_RIGHT].hit);
        assert_eq!(live.sample(2_000_000), DrumScene::default());

        live.clear();
        assert_eq!(live.sample(1_000_000), DrumScene::default());

        // A newer closed hi-hat clears the open state.
        live.record(9, 46, 127, 3_000_000);
        live.record(9, 42, 127, 3_200_000);
        let closed = live.sample(3_200_000);
        assert_eq!(closed.pieces[HI_HAT].open, 0.0);
        assert!(closed.pieces[HI_HAT].hit > 0.9);
    }

    #[test]
    fn percussion_notes_map_to_new_pieces() {
        let events = vec![
            drum_hit(100_000, 54, 120, 9), // tambourine
            drum_hit(100_000, 60, 110, 9), // high bongo
            drum_hit(100_000, 61, 100, 9), // low bongo
            drum_hit(100_000, 62, 95, 9),  // mute high conga
            drum_hit(100_000, 64, 90, 9),  // low conga
            drum_hit(100_000, 65, 100, 9), // high timbale
            drum_hit(100_000, 66, 100, 9), // low timbale
            drum_hit(100_000, 84, 115, 9), // bar chimes / bell tree
        ];
        let timeline = DrumTimeline::build(&test_song(events));
        let scene = timeline.sample(100_000);
        for (piece, velocity) in [
            (TAMBOURINE, 120.0),
            (BONGO_HIGH, 110.0),
            (BONGO_LOW, 100.0),
            (CONGA_HIGH, 95.0),
            (CONGA_LOW, 90.0),
            (TIMBALE_HIGH, 100.0),
            (TIMBALE_LOW, 100.0),
            (BAR_CHIMES, 115.0),
        ] {
            assert!(
                (scene.pieces[piece].hit - velocity / 127.0).abs() < 0.002,
                "piece {piece} did not map: {}",
                scene.pieces[piece].hit
            );
        }
        // Both mute and open high conga strokes animate the same drum.
        let mut live = DrumTimeline::default();
        live.record(9, 63, 127, 2_000_000);
        assert!(live.sample(2_000_000).pieces[CONGA_HIGH].hit > 0.99);
        // Bar chimes ring longer than the other percussion pieces.
        let later = timeline.sample(730_000);
        assert!(later.pieces[BAR_CHIMES].hit > 0.0);
        assert_eq!(later.pieces[TAMBOURINE].hit, 0.0);
        assert_eq!(later.pieces[BONGO_HIGH].hit, 0.0);
        assert_eq!(timeline.sample(2_100_000), DrumScene::default());
    }

    #[test]
    fn paints_percussion_on_the_right_inside_the_canvas() {
        let ctx = eframe::egui::Context::default();
        let mut raw = eframe::egui::RawInput::default();
        let mut scene = DrumScene::default();
        for (index, pose) in scene.pieces.iter_mut().enumerate() {
            pose.hit = 0.8;
            pose.phase = 0.03 + index as f32 * 0.006;
        }
        for (width, height) in [(640.0f32, 360.0f32), (156.0, 117.0), (200.0, 112.5)] {
            let rect = Rect::from_min_size(Pos2::ZERO, eframe::egui::vec2(width, height));
            raw.screen_rect = Some(rect);
            let mut counts = [0usize; 2];
            for (slot, show_percussion) in [false, true].into_iter().enumerate() {
                let mut output = ctx.run_ui(raw.clone(), |ui| {
                    paint_drums(ui.painter(), rect, &scene, show_percussion, false);
                });
                counts[slot] = output.shapes.len();
                for clipped in &output.shapes {
                    let bbox = clipped.shape.visual_bounding_rect();
                    assert!(!bbox.is_finite() || bbox.is_positive() || bbox == Rect::NOTHING);
                }
                output.textures_delta.clear();
            }
            assert!(
                counts[1] > counts[0] + 30,
                "percussion did not add visible shapes at {width}x{height}: {counts:?}"
            );
        }
    }

    #[test]
    fn thai_cymbal_notes_map_to_chab_and_ching() {
        let events = vec![
            drum_hit(100_000, 80, 110, 9), // closed ching
            drum_hit(100_000, 81, 100, 9), // open ching
            drum_hit(100_000, 83, 120, 9), // open chab
            drum_hit(700_000, 82, 90, 9),  // closed chab
        ];
        let timeline = DrumTimeline::build(&test_song(events));
        let scene = timeline.sample(100_000);
        for (piece, velocity) in [
            (CHING_CLOSED, 110.0),
            (CHING_OPEN, 100.0),
            (CHAB_OPEN, 120.0),
        ] {
            assert!(
                (scene.pieces[piece].hit - velocity / 127.0).abs() < 0.002,
                "piece {piece} did not map: {}",
                scene.pieces[piece].hit
            );
        }
        assert_eq!(scene.pieces[CHAB_CLOSED].hit, 0.0);
        // Closed hits decay quickly while open hits ring longer.
        let later = timeline.sample(400_000);
        assert_eq!(later.pieces[CHING_CLOSED].hit, 0.0);
        assert!(later.pieces[CHING_OPEN].hit > 0.0);
        assert_eq!(later.pieces[CHAB_CLOSED].hit, 0.0);
        assert!(later.pieces[CHAB_OPEN].hit > 0.0);
        let closed = timeline.sample(700_000);
        assert!(closed.pieces[CHAB_CLOSED].hit > 0.6);
        assert!(timeline.sample(750_000).pieces[CHAB_CLOSED].hit > 0.0);
        // Open chab has finished by 100 ms after its hit.
        assert_eq!(timeline.sample(900_000).pieces[CHAB_OPEN].hit, 0.0);
        assert_eq!(timeline.sample(1_600_000), DrumScene::default());
    }

    #[test]
    fn paints_thai_cymbals_on_the_left_for_every_layout() {
        let ctx = eframe::egui::Context::default();
        let mut raw = eframe::egui::RawInput::default();
        let mut scene = DrumScene::default();
        for (index, pose) in scene.pieces.iter_mut().enumerate() {
            pose.hit = 0.85;
            pose.phase = 0.02 + index as f32 * 0.004;
        }
        for (width, height) in [(640.0f32, 360.0f32), (156.0, 117.0), (200.0, 112.5)] {
            let rect = Rect::from_min_size(Pos2::ZERO, eframe::egui::vec2(width, height));
            raw.screen_rect = Some(rect);
            let mut counts = [[0usize; 2]; 2];
            for (percussion, show_percussion) in [false, true].into_iter().enumerate() {
                for (slot, show_thai) in [false, true].into_iter().enumerate() {
                    let mut output = ctx.run_ui(raw.clone(), |ui| {
                        paint_drums(ui.painter(), rect, &scene, show_percussion, show_thai);
                    });
                    counts[percussion][slot] = output.shapes.len();
                    for clipped in &output.shapes {
                        let bbox = clipped.shape.visual_bounding_rect();
                        assert!(!bbox.is_finite() || bbox.is_positive() || bbox == Rect::NOTHING);
                    }
                    output.textures_delta.clear();
                }
            }
            for (percussion, pair) in counts.iter().enumerate() {
                assert!(
                    pair[1] > pair[0] + 25,
                    "thai cymbals did not add visible shapes at {width}x{height} percussion={percussion}: {counts:?}"
                );
            }
        }
    }

    #[test]
    fn paints_4_3_and_16_9_previews() {
        let ctx = eframe::egui::Context::default();
        for (width, height) in [(156.0f32, 117.0f32), (200.0, 112.5)] {
            let mut raw = eframe::egui::RawInput::default();
            let rect = Rect::from_min_size(Pos2::ZERO, eframe::egui::vec2(width, height));
            raw.screen_rect = Some(rect);
            let mut output = ctx.run_ui(raw, |ui| {
                paint_drums(ui.painter(), rect, &DrumScene::default(), false, false);
            });
            assert!(!output.shapes.is_empty());
            output.textures_delta.clear();
        }
    }
}
