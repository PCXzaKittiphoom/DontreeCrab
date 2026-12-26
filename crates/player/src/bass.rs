//! Floating bass-guitar visualizer popup.
//!
//! Shows a vector 5-string bass guitar (body left, headstock right). Bass
//! notes are detected from the song's MIDI events on channels whose active GM
//! program is an acoustic/electric bass (programs 33-38, excluding Synth Bass
//! 39-40). Playing notes vibrate the corresponding string between the bridge
//! and fret wire and light a glowing dot at the fret; no song/paused/unsupported
//! material leaves the guitar still.

use std::collections::HashMap;

use eframe::egui::{Color32, Painter, Pos2, Rect, Shape, Stroke};
use karaoke_player::model::{EventKind, Song};

pub const STRING_COUNT: usize = 5;
/// Standard 5-string bass tuning shown top to bottom: B0, E1, A1, D2, G2.
const OPEN_NOTES: [u8; STRING_COUNT] = [23, 28, 33, 38, 43];
const FRET_COUNT: u8 = 15;
const VIBRATION_TAIL_US: u64 = 220_000;

const ACCENT: Color32 = Color32::from_rgb(100, 255, 130);
const STRING_COLOR: Color32 = Color32::from_rgb(205, 206, 196);
const STRING_SHADOW: Color32 = Color32::from_rgb(28, 24, 20);
const PANEL_BORDER: Color32 = Color32::from_rgb(44, 65, 121);
const PASTEL_BLUE: Color32 = Color32::from_rgb(146, 202, 240);
const PASTEL_BLUE_DARK: Color32 = Color32::from_rgb(82, 140, 186);
const ROASTED_MAPLE: Color32 = Color32::from_rgb(194, 140, 86);
const ROASTED_MAPLE_DARK: Color32 = Color32::from_rgb(124, 80, 43);
const ROASTED_MAPLE_EDGE: Color32 = Color32::from_rgb(154, 101, 56);
const DOT: Color32 = Color32::from_rgb(238, 227, 186);
const DOT_EDGE: Color32 = Color32::from_rgb(128, 92, 56);

/// Per-string animation pose.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BassStringPose {
    pub fret: u8,
    /// Fret-dot glow 0.0..=1.0 (while the note is held).
    pub glow: f32,
    /// String vibration amplitude 0.0..=1.0.
    pub pluck: f32,
    /// Playback time in seconds used to animate the string wave.
    pub phase: f32,
}

/// Snapshot rendered by the popup.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BassScene {
    pub strings: [BassStringPose; STRING_COUNT],
}

impl Default for BassScene {
    fn default() -> Self {
        Self {
            strings: [BassStringPose::default(); STRING_COUNT],
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct BassNote {
    channel: u8,
    start_us: u64,
    end_us: u64,
    midi: u8,
    velocity: f32,
}

/// Bass notes extracted from one song or recorded from the live note feed.
#[derive(Clone, Debug, Default)]
pub struct BassTimeline {
    notes: Vec<BassNote>,
    /// Indexes into `notes` for bass notes still held down.
    active: HashMap<(u8, u8), usize>,
}

impl BassTimeline {
    #[allow(dead_code)]
    pub fn build(song: &Song) -> Self {
        let mut programs = [0u8; 16];
        let mut active: HashMap<(u8, u8), (u64, f32)> = HashMap::new();
        let mut notes = Vec::new();
        for event in &song.events {
            match &event.kind {
                EventKind::ProgramChange { channel, program } if *channel < 16 => {
                    programs[*channel as usize] = *program;
                }
                EventKind::NoteOn {
                    channel,
                    key,
                    velocity,
                } => {
                    if *velocity == 0 {
                        close_note(&mut active, &mut notes, *channel, *key, event.at_us);
                        continue;
                    }
                    if *channel < 16
                        && *channel != 9
                        && is_gm_bass_program(programs[*channel as usize])
                    {
                        active.insert(
                            (*channel, *key),
                            (event.at_us, (*velocity as f32 / 127.0).clamp(0.0, 1.0)),
                        );
                    }
                }
                EventKind::NoteOff { channel, key, .. } => {
                    close_note(&mut active, &mut notes, *channel, *key, event.at_us);
                }
                _ => {}
            }
        }
        let fallback_end = song
            .duration_us
            .max(song.events.last().map(|event| event.at_us).unwrap_or(0));
        for ((channel, midi), (start_us, velocity)) in active {
            notes.push(BassNote {
                channel,
                start_us,
                end_us: fallback_end.max(start_us.saturating_add(120_000)),
                midi,
                velocity,
            });
        }
        notes.sort_by(|a, b| a.start_us.cmp(&b.start_us).then(a.midi.cmp(&b.midi)));
        Self {
            notes,
            active: HashMap::new(),
        }
    }

    /// Clear all live note state (seek, stop, pause or a new stream).
    pub fn clear(&mut self) {
        self.notes.clear();
        self.active.clear();
    }

    /// Record an actual played note-on from the live feed. Only notes whose
    /// actual sounding program is a GM bass are kept.
    pub fn note_on(&mut self, channel: u8, midi: u8, velocity: u8, program: u8, at_us: u64) {
        if channel >= 16 || channel == 9 || velocity == 0 || !is_gm_bass_program(program) {
            return;
        }
        if let Some(index) = self.active.remove(&(channel, midi))
            && let Some(old) = self.notes.get_mut(index)
        {
            old.end_us = at_us.max(old.start_us.saturating_add(1));
        }
        let index = self.notes.len();
        self.notes.push(BassNote {
            channel,
            start_us: at_us,
            end_us: u64::MAX,
            midi,
            velocity: (velocity as f32 / 127.0).clamp(0.0, 1.0),
        });
        self.active.insert((channel, midi), index);
    }

    /// Release an active live bass note at its actual note-off time.
    pub fn note_off(&mut self, channel: u8, midi: u8, at_us: u64) {
        if let Some(index) = self.active.remove(&(channel, midi))
            && let Some(note) = self.notes.get_mut(index)
        {
            note.end_us = at_us.max(note.start_us.saturating_add(1));
        }
    }

    /// Drop expired history once it grows large, keeping held notes active.
    pub fn prune(&mut self, now_us: u64) {
        if self.notes.len() < 4096 {
            return;
        }
        let cutoff = now_us.saturating_sub(8_000_000);
        let old = std::mem::take(&mut self.notes);
        self.active.clear();
        for note in old {
            if note.end_us == u64::MAX || note.start_us >= cutoff {
                if note.end_us == u64::MAX {
                    let index = self.notes.len();
                    self.active.insert((note.channel, note.midi), index);
                }
                self.notes.push(note);
            }
        }
    }

    pub fn sample(&self, position_us: u64) -> BassScene {
        let mut scene = BassScene::default();
        if self.notes.is_empty() {
            return scene;
        }
        let end = self
            .notes
            .partition_point(|note| note.start_us <= position_us);
        let mut checked = 0usize;
        for note in self.notes[..end].iter().rev() {
            checked += 1;
            if checked > 64 || position_us.saturating_sub(note.start_us) > 8_000_000 {
                break;
            }
            if position_us >= note.end_us.saturating_add(VIBRATION_TAIL_US) {
                continue;
            }
            let Some((string, fret)) = string_fret(note.midi) else {
                continue;
            };
            let elapsed_us = position_us.saturating_sub(note.start_us);
            let elapsed = elapsed_us as f32 / 1_000_000.0;
            let active = position_us < note.end_us;
            let pluck = if active {
                note.velocity * ((-elapsed * 2.6).exp()).max(0.20)
            } else {
                let held = (note.end_us.saturating_sub(note.start_us)) as f32 / 1_000_000.0;
                let at_off = note.velocity * ((-held * 2.6).exp()).max(0.20);
                let since_off =
                    position_us.saturating_sub(note.end_us) as f32 / VIBRATION_TAIL_US as f32;
                at_off * (1.0 - since_off).clamp(0.0, 1.0)
            };
            let glow = if active {
                note.velocity * (0.62 + 0.38 * (-elapsed * 5.0).exp())
            } else {
                0.0
            };
            let pose = &mut scene.strings[string];
            // Newer notes win the fret position; overlapping hits keep the
            // stronger vibration/glow.
            if pose.glow <= 0.0 && pose.pluck <= 0.0 {
                pose.fret = fret;
            }
            if pluck > pose.pluck {
                pose.pluck = pluck;
            }
            if glow > pose.glow {
                pose.glow = glow;
                pose.fret = fret;
            }
            pose.phase = position_us as f32 / 1_000_000.0;
        }
        scene
    }
}

#[allow(dead_code)]
fn close_note(
    active: &mut HashMap<(u8, u8), (u64, f32)>,
    notes: &mut Vec<BassNote>,
    channel: u8,
    key: u8,
    at_us: u64,
) {
    if let Some((start_us, velocity)) = active.remove(&(channel, key)) {
        notes.push(BassNote {
            channel,
            start_us,
            end_us: at_us.max(start_us.saturating_add(1)),
            midi: key,
            velocity,
        });
    }
}

/// GM bass programs 33-38 (zero-based 32..=37), excluding Synth Bass 39/40.
fn is_gm_bass_program(program: u8) -> bool {
    (32..=37).contains(&program)
}

fn string_fret(midi: u8) -> Option<(usize, u8)> {
    let mut best: Option<(usize, u8)> = None;
    for (index, &open) in OPEN_NOTES.iter().enumerate() {
        if midi < open {
            continue;
        }
        let fret = midi - open;
        if fret > FRET_COUNT {
            continue;
        }
        match best {
            Some((_, best_fret)) if best_fret <= fret => {}
            _ => best = Some((index, fret)),
        }
    }
    if best.is_none() && midi > OPEN_NOTES[STRING_COUNT - 1].saturating_add(FRET_COUNT) {
        // Keep very high bass notes on the last visible fret instead of
        // dropping them.
        return Some((STRING_COUNT - 1, FRET_COUNT));
    }
    best
}

/// Paint the compact 5-string bass fretboard panel inside `rect`.
pub fn paint_bass(painter: &Painter, rect: Rect, scene: &BassScene) {
    if rect.width() < 40.0 || rect.height() < 12.0 {
        return;
    }
    let clip = rect.intersect(painter.clip_rect());
    let painter = painter.with_clip_rect(clip);
    let w = rect.width();
    let h = rect.height();
    let x = |t: f32| rect.left() + w * t;
    let y = |t: f32| rect.top() + h * t;

    let board_left = x(0.010);
    let nut_x = x(0.866);
    let nut_width = h * 0.032;
    let nut_right = nut_x + nut_width;
    let board_top = y(0.416);
    let board_bottom = y(0.838);
    let cy = y(0.627);
    let board_height = board_bottom - board_top;
    let string_spacing = board_height * 0.197;

    // Pastel-blue bass body on the left, reaching slightly under the neck.
    let body_points: Vec<Pos2> = [
        (0.010, 0.085),
        (0.020, 0.050),
        (0.050, 0.035),
        (0.085, 0.030),
        (0.115, 0.050),
        (0.140, 0.090),
        (0.158, 0.140),
        (0.170, 0.200),
        (0.172, 0.260),
        (0.170, 0.320),
        (0.156, 0.375),
        (0.130, 0.412),
        (0.095, 0.428),
        (0.050, 0.430),
        (0.020, 0.415),
        (0.008, 0.360),
    ]
    .into_iter()
    .map(|(px, py)| Pos2::new(x(px), y(py)))
    .collect();
    painter.add(Shape::convex_polygon(
        body_points.clone(),
        PASTEL_BLUE,
        Stroke::new((h * 0.012).max(0.6), PASTEL_BLUE_DARK),
    ));
    // Pale diagonal highlight on the pastel-blue horn.
    painter.line_segment(
        [Pos2::new(x(0.070), y(0.112)), Pos2::new(x(0.116), y(0.125))],
        Stroke::new((h * 0.028).max(1.0), Color32::from_rgb(234, 246, 255)),
    );

    // Roasted-maple headstock on the right, filling the panel beside the nut.
    let head_points: Vec<Pos2> = [
        (0.872, 0.420),
        (0.885, 0.360),
        (0.905, 0.325),
        (0.940, 0.305),
        (0.978, 0.305),
        (0.995, 0.320),
        (0.995, 0.895),
        (0.978, 0.935),
        (0.945, 0.952),
        (0.915, 0.935),
        (0.893, 0.895),
        (0.880, 0.840),
        (0.872, 0.760),
    ]
    .into_iter()
    .map(|(px, py)| Pos2::new(x(px), y(py)))
    .collect();
    painter.add(Shape::convex_polygon(
        head_points.clone(),
        ROASTED_MAPLE,
        Stroke::new((h * 0.012).max(0.6), ROASTED_MAPLE_DARK),
    ));
    // Subtle roasted-maple grain on the headstock.
    for (gx0, gy0, gx1, gy1) in [
        (0.892, 0.380, 0.966, 0.350),
        (0.888, 0.510, 0.972, 0.470),
        (0.890, 0.680, 0.974, 0.640),
        (0.896, 0.840, 0.960, 0.805),
    ] {
        painter.line_segment(
            [Pos2::new(x(gx0), y(gy0)), Pos2::new(x(gx1), y(gy1))],
            Stroke::new(
                (h * 0.012).max(0.5),
                Color32::from_rgba_unmultiplied(112, 69, 34, 72),
            ),
        );
    }

    // Roasted-maple fretboard gradient with darker wood edge strips.
    const BOARD_BANDS: usize = 8;
    let top_rgb = (198.0f32, 145.0, 92.0);
    let bottom_rgb = (154.0f32, 105.0, 61.0);
    for band in 0..BOARD_BANDS {
        let t0 = band as f32 / BOARD_BANDS as f32;
        let t1 = (band + 1) as f32 / BOARD_BANDS as f32;
        let mix = (t0 + t1) * 0.5;
        let color = Color32::from_rgb(
            (top_rgb.0 + (bottom_rgb.0 - top_rgb.0) * mix).round() as u8,
            (top_rgb.1 + (bottom_rgb.1 - top_rgb.1) * mix).round() as u8,
            (top_rgb.2 + (bottom_rgb.2 - top_rgb.2) * mix).round() as u8,
        );
        let strip = Rect::from_min_max(
            Pos2::new(board_left, board_top + board_height * t0),
            Pos2::new(nut_x, board_top + board_height * t1 + 0.5),
        );
        painter.rect_filled(strip, 0.0, color);
    }
    // Roasted-maple grain streaks along the neck.
    for (gy, alpha) in [(0.24f32, 54u8), (0.47, 42), (0.71, 50)] {
        let y_line = board_top + board_height * gy;
        painter.line_segment(
            [
                Pos2::new(board_left, y_line),
                Pos2::new(nut_x, y_line + h * 0.012),
            ],
            Stroke::new(
                (h * 0.010).max(0.4),
                Color32::from_rgba_unmultiplied(110, 66, 30, alpha),
            ),
        );
    }
    let board_edge = Stroke::new((h * 0.015).max(0.8), ROASTED_MAPLE_EDGE);
    painter.line_segment(
        [
            Pos2::new(board_left, board_top),
            Pos2::new(nut_x, board_top),
        ],
        board_edge,
    );
    painter.line_segment(
        [
            Pos2::new(board_left, board_bottom),
            Pos2::new(nut_x, board_bottom),
        ],
        board_edge,
    );

    // 15 frets with real logarithmic spacing (wider at the nut on the right).
    let fret_span = nut_x - board_left;
    let denom = 1.0 - 2.0f32.powf(-(FRET_COUNT as f32) / 12.0);
    let fret_x = |fret: u8| -> f32 {
        let frac = (1.0 - 2.0f32.powf(-(fret as f32) / 12.0)) / denom;
        nut_x - frac * fret_span
    };
    let fret_stroke = Stroke::new(
        (h * 0.018).clamp(1.2, 2.8),
        Color32::from_rgb(210, 215, 223),
    );
    for fret in 1..=FRET_COUNT {
        let fx = fret_x(fret);
        painter.line_segment(
            [Pos2::new(fx, board_top), Pos2::new(fx, board_bottom)],
            fret_stroke,
        );
    }

    // Cream dot inlays matching the reference spacing.
    let dot_steps: [(f32, bool); 6] = [
        (0.0236, false),
        (0.1767, true),
        (0.3520, false),
        (0.4840, false),
        (0.6270, false),
        (0.7850, false),
    ];
    for (fraction, double) in dot_steps {
        let dx = board_left + fret_span * fraction;
        if double {
            for offset in [-0.1025f32, 0.1025] {
                let dot = Pos2::new(dx, cy + h * offset);
                let radius = (h * 0.028).max(1.0);
                painter.circle_filled(dot, radius, DOT);
                painter.circle_stroke(dot, radius, Stroke::new((h * 0.006).max(0.4), DOT_EDGE));
            }
        } else {
            let dot = Pos2::new(dx, cy);
            let radius = (h * 0.028).max(1.0);
            painter.circle_filled(dot, radius, DOT);
            painter.circle_stroke(dot, radius, Stroke::new((h * 0.006).max(0.4), DOT_EDGE));
        }
    }

    // Cream-white nut bar at the right end of the fretboard.
    let nut_rect = Rect::from_min_max(
        Pos2::new(nut_x, board_top - h * 0.004),
        Pos2::new(nut_right, board_bottom + h * 0.004),
    );
    painter.rect_filled(nut_rect, h * 0.008, Color32::from_rgb(232, 229, 216));
    painter.rect_stroke(
        nut_rect,
        h * 0.008,
        Stroke::new((h * 0.008).max(0.4), Color32::from_rgb(132, 136, 132)),
        eframe::egui::StrokeKind::Inside,
    );

    // Five white strings (thickest low B on top down to G at the bottom).
    let left_x = board_left;
    let head_right = x(0.992);
    for string in 0..STRING_COUNT {
        let pose = scene.strings[string];
        let sy = cy + (string as f32 - 2.0) * string_spacing;
        let thickness = (h * (0.0255 - string as f32 * 0.0032)).max(0.9);
        // Headstock portion continues straight to the right edge like the
        // reference strip.
        painter.line_segment(
            [Pos2::new(nut_right, sy), Pos2::new(head_right, sy)],
            Stroke::new(thickness, STRING_COLOR),
        );
        if pose.pluck > 0.01 {
            let vibrate_end = if pose.fret == 0 {
                nut_x
            } else {
                fret_x(pose.fret)
            };
            if pose.fret != 0 {
                painter.line_segment(
                    [Pos2::new(vibrate_end, sy), Pos2::new(nut_x, sy)],
                    Stroke::new(thickness, STRING_COLOR),
                );
            }
            let amplitude = h * 0.040 * pose.pluck.clamp(0.0, 1.0);
            let steps = 30;
            let phase = pose.phase * std::f32::consts::TAU * 7.0;
            let mut points = Vec::with_capacity(steps + 1);
            for step in 0..=steps {
                let t = step as f32 / steps as f32;
                let px = left_x + (vibrate_end - left_x) * t;
                let envelope = (std::f32::consts::PI * t).sin();
                let wave = (t * std::f32::consts::TAU * 2.2 + phase).sin();
                points.push(Pos2::new(px, sy + wave * amplitude * envelope));
            }
            painter.add(Shape::line(points, Stroke::new(thickness, STRING_COLOR)));
        } else {
            painter.line_segment(
                [Pos2::new(left_x, sy), Pos2::new(nut_x, sy)],
                Stroke::new(thickness + (h * 0.005).max(0.4), STRING_SHADOW),
            );
            painter.line_segment(
                [Pos2::new(left_x, sy), Pos2::new(nut_x, sy)],
                Stroke::new(thickness, STRING_COLOR),
            );
        }
    }

    // White/grey tuning keys around the roasted-maple headstock (two partly cropped
    // at the right edge like the reference strip).
    let pegs: [(f32, f32, f32, bool); STRING_COUNT] = [
        (0.930, 0.245, 0.066, false),
        (0.912, 0.405, 0.064, true),
        (0.997, 0.610, 0.066, false),
        (1.018, 0.465, 0.052, false),
        (1.008, 0.760, 0.054, false),
    ];
    for &(px, py, r, slotted) in &pegs {
        let center = Pos2::new(x(px), y(py));
        let radius = h * r;
        painter.circle_filled(center, radius, Color32::from_rgb(206, 212, 215));
        painter.circle_stroke(
            center,
            radius,
            Stroke::new((h * 0.012).max(0.5), Color32::from_rgb(126, 136, 145)),
        );
        if slotted {
            painter.circle_filled(center, radius * 0.42, Color32::from_rgb(132, 141, 150));
            painter.line_segment(
                [
                    Pos2::new(center.x, center.y - radius * 0.34),
                    Pos2::new(center.x, center.y + radius * 0.34),
                ],
                Stroke::new((h * 0.014).max(0.5), Color32::from_rgb(90, 98, 106)),
            );
        } else {
            painter.circle_filled(
                Pos2::new(center.x - radius * 0.22, center.y - radius * 0.22),
                radius * 0.24,
                Color32::from_rgb(238, 242, 242),
            );
        }
    }

    // Glowing fret dots (clean: vibration plus the fret point only).
    for string in 0..STRING_COUNT {
        let pose = scene.strings[string];
        if pose.glow <= 0.01 {
            continue;
        }
        let glow = pose.glow.clamp(0.0, 1.0);
        let sy = cy + (string as f32 - 2.0) * string_spacing;
        let gx = if pose.fret == 0 {
            nut_x - h * 0.045
        } else {
            fret_x(pose.fret)
        };
        let center = Pos2::new(gx, sy);
        for (radius, alpha) in [(h * 0.125, 26.0f32), (h * 0.085, 82.0), (h * 0.050, 175.0)] {
            painter.circle_filled(
                center,
                radius.max(1.0),
                Color32::from_rgba_unmultiplied(
                    ACCENT.r(),
                    ACCENT.g(),
                    ACCENT.b(),
                    (alpha * glow).round().clamp(0.0, 255.0) as u8,
                ),
            );
        }
        // Small fingertip pad with fingerprint-like ridge rings around the
        // glowing fret point.
        painter.circle_filled(
            center,
            h * 0.060,
            Color32::from_rgba_unmultiplied(236, 255, 222, (54.0 * glow).round() as u8),
        );
        for (rx, ry, rotation, start_angle, end_angle) in [
            (0.052f32, 0.060f32, -0.18f32, 0.35f32, 6.05f32),
            (0.040, 0.049, 0.22, 0.75, 6.20),
            (0.028, 0.037, -0.30, 0.20, 5.85),
            (0.016, 0.024, 0.35, 0.95, 5.70),
        ] {
            let points = arc_points(center, h * rx, h * ry, rotation, start_angle, end_angle, 18);
            painter.add(Shape::line(
                points,
                Stroke::new(
                    (h * 0.008).max(0.65),
                    Color32::from_rgba_unmultiplied(
                        240,
                        255,
                        228,
                        (222.0 * glow).round().clamp(0.0, 255.0) as u8,
                    ),
                ),
            ));
        }
        painter.circle_filled(
            center,
            (h * 0.011).max(0.5),
            Color32::from_rgba_unmultiplied(
                248,
                255,
                240,
                (235.0 * glow).round().clamp(0.0, 255.0) as u8,
            ),
        );
    }

    // Outlined rounded frame only (the interior stays transparent).
    painter.rect_stroke(
        rect,
        h * 0.075,
        Stroke::new((h * 0.015).max(1.0), PANEL_BORDER),
        eframe::egui::StrokeKind::Inside,
    );
}

fn arc_points(
    center: Pos2,
    rx: f32,
    ry: f32,
    rotation: f32,
    start_angle: f32,
    end_angle: f32,
    segments: usize,
) -> Vec<Pos2> {
    let (sin, cos) = rotation.sin_cos();
    let mut points = Vec::with_capacity(segments + 1);
    for index in 0..=segments {
        let angle = start_angle + (end_angle - start_angle) * index as f32 / segments as f32;
        let ex = angle.cos() * rx;
        let ey = angle.sin() * ry;
        points.push(Pos2::new(
            center.x + ex * cos - ey * sin,
            center.y + ex * sin + ey * cos,
        ));
    }
    points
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

    fn program_change(at_us: u64, channel: u8, program: u8) -> TimedEvent {
        TimedEvent {
            at_us,
            tick: at_us / 500_000 * 480,
            track: 0,
            kind: EventKind::ProgramChange { channel, program },
        }
    }

    fn note_on(at_us: u64, channel: u8, key: u8, velocity: u8) -> TimedEvent {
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

    fn note_off(at_us: u64, channel: u8, key: u8) -> TimedEvent {
        TimedEvent {
            at_us,
            tick: at_us / 500_000 * 480,
            track: 0,
            kind: EventKind::NoteOff {
                channel,
                key,
                velocity: 0,
            },
        }
    }

    #[test]
    fn detects_bass_programs_except_synth_bass() {
        let events = vec![
            program_change(0, 2, 32), // GM 33 Acoustic Bass
            note_on(100_000, 2, 28, 120),
            note_off(400_000, 2, 28),
            program_change(500_000, 2, 38), // GM 39 Synth Bass 1 -> ignored
            note_on(600_000, 2, 30, 120),
            note_off(800_000, 2, 30),
            program_change(900_000, 3, 37), // GM 38 Slap Bass 2 -> included
            note_on(1_000_000, 3, 33, 90),
            note_off(1_300_000, 3, 33),
            note_on(1_400_000, 0, 31, 120), // channel 0 still piano
            note_off(1_500_000, 0, 31),
        ];
        let timeline = BassTimeline::build(&test_song(events));
        assert_eq!(timeline.notes.len(), 2);
        let first = timeline.sample(200_000);
        assert!(first.strings[1].glow > 0.0); // E1 open on E string
        assert_eq!(first.strings[1].fret, 0);
        let synth = timeline.sample(700_000);
        assert_eq!(synth, BassScene::default());
        let slap = timeline.sample(1_100_000);
        assert!(slap.strings[2].glow > 0.0); // A1 open on A string
        assert_eq!(slap.strings[2].fret, 0);
    }

    #[test]
    fn maps_five_string_tuning_and_chooses_lowest_fret() {
        assert_eq!(string_fret(23), Some((0, 0))); // B0
        assert_eq!(string_fret(28), Some((1, 0))); // E1
        assert_eq!(string_fret(33), Some((2, 0))); // A1
        assert_eq!(string_fret(38), Some((3, 0))); // D2
        assert_eq!(string_fret(43), Some((4, 0))); // G2
        assert_eq!(string_fret(24), Some((0, 1))); // C1 -> B string fret 1
        assert_eq!(string_fret(36), Some((2, 3))); // C2 -> A string fret 3
        assert_eq!(string_fret(40), Some((3, 2))); // E2 -> D string fret 2
        assert_eq!(string_fret(58), Some((4, 15))); // last visible fret on G
        assert_eq!(string_fret(67), Some((4, 15))); // high notes clamp to it
        assert_eq!(string_fret(22), None);
    }

    #[test]
    fn string_vibrates_while_held_and_fades_after_note_off() {
        let events = vec![
            program_change(0, 2, 33),     // GM 34 Electric Bass finger
            note_on(100_000, 2, 31, 127), // G1 -> E string fret 3
            note_off(600_000, 2, 31),
        ];
        let timeline = BassTimeline::build(&test_song(events));
        let early = timeline.sample(150_000);
        assert!(early.strings[1].glow > 0.9);
        assert_eq!(early.strings[1].fret, 3);
        assert!(early.strings[1].pluck > 0.5);
        let held_late = timeline.sample(550_000);
        assert!(held_late.strings[1].glow > 0.4);
        assert!(held_late.strings[1].pluck > 0.1);
        let tail = timeline.sample(700_000);
        assert_eq!(tail.strings[1].glow, 0.0);
        assert!(tail.strings[1].pluck > 0.0);
        assert!(tail.strings[1].pluck < held_late.strings[1].pluck);
        let after = timeline.sample(900_000);
        assert_eq!(after, BassScene::default());
        assert_eq!(timeline.sample(50_000), BassScene::default());
    }

    #[test]
    fn live_feed_notes_trigger_hold_and_release_in_real_time() {
        let mut live = BassTimeline::default();
        // Non-bass programs, drums and empty velocities are ignored.
        live.note_on(0, 31, 120, 0, 100_000);
        live.note_on(9, 36, 120, 33, 100_000);
        live.note_on(2, 31, 0, 33, 100_000);
        assert_eq!(live.sample(150_000), BassScene::default());

        live.note_on(2, 31, 127, 33, 100_000); // G1 on E string fret 3
        let early = live.sample(150_000);
        assert!(early.strings[1].glow > 0.9);
        assert_eq!(early.strings[1].fret, 3);
        assert!(early.strings[1].pluck > 0.5);

        let held = live.sample(550_000);
        assert!(held.strings[1].glow > 0.4);
        assert!(held.strings[1].pluck > 0.1);

        live.note_off(2, 31, 600_000);
        let tail = live.sample(700_000);
        assert_eq!(tail.strings[1].glow, 0.0);
        assert!(tail.strings[1].pluck > 0.0);
        assert!(tail.strings[1].pluck < held.strings[1].pluck);
        assert_eq!(live.sample(900_000), BassScene::default());

        live.clear();
        assert_eq!(live.sample(150_000), BassScene::default());
    }

    #[test]
    fn paints_five_string_bass_with_and_without_animation() {
        let ctx = eframe::egui::Context::default();
        let mut raw = eframe::egui::RawInput::default();
        let rect = Rect::from_min_size(Pos2::ZERO, eframe::egui::vec2(880.0, 174.0));
        raw.screen_rect = Some(rect);
        let mut scene = BassScene::default();
        for (index, pose) in scene.strings.iter_mut().enumerate() {
            pose.fret = (index * 3) as u8;
            pose.glow = 0.8;
            pose.pluck = 0.75;
            pose.phase = 0.12 + index as f32 * 0.03;
        }
        for scene in [BassScene::default(), scene] {
            let mut output = ctx.run_ui(raw.clone(), |ui| {
                paint_bass(ui.painter(), rect, &scene);
            });
            assert!(!output.shapes.is_empty());
            output.textures_delta.clear();
        }
    }
}
