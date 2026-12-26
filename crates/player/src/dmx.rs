//! DMX stage-light background visualizer.
//!
//! The background is a dark stage top with a truss and eight lights: four on
//! the left and four on the right. Brightness follows the song's bar or
//! half-bar energy (MIDI note energy when the song has MIDI notes, otherwise
//! the live output RMS) and a chasing highlight sweeps across the fixtures.

use eframe::egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, StrokeKind};
use karaoke_player::meter::MeterMap;
use karaoke_player::model::{EventKind, Song};
use karaoke_player::settings::{DmxColorMode, DmxFixtureStyle, DmxStep, Settings};

pub const FIXTURE_COUNT: usize = 8;
const FIXTURE_X: [f32; FIXTURE_COUNT] = [0.07, 0.17, 0.27, 0.37, 0.63, 0.73, 0.83, 0.93];
const MAX_BARS: usize = 100_000;
const CHASE_REACH: f32 = 2.8;

/// One frame of visualizer state shared by the main window, the secondary
/// display and the Settings preview.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DmxScene {
    /// Song energy for the current brightness step, 0.0..=1.0.
    pub energy: f32,
    /// Position inside the current bar/half-bar step, 0.0..=1.0.
    pub chase_progress: f32,
    /// Zero-based bar number used by the per-bar colour mode.
    pub bar_index: u32,
    /// Blend from the previous bar colour to the current one, 0.0..=1.0.
    pub color_fade: f32,
    /// No song is playing: all fixtures stand still in white until playback.
    pub idle: bool,
}

impl Default for DmxScene {
    fn default() -> Self {
        Self {
            energy: 0.0,
            chase_progress: 0.0,
            bar_index: 0,
            color_fade: 1.0,
            idle: false,
        }
    }
}

/// Render settings copied from the persisted settings file.
#[derive(Clone, Copy, Debug)]
pub struct DmxConfig {
    pub fixture: DmxFixtureStyle,
    pub color_mode: DmxColorMode,
    pub primary: Color32,
    pub secondary: Color32,
    pub brightness: f32,
    pub base_glow: f32,
    pub sensitivity: f32,
}

impl Default for DmxConfig {
    fn default() -> Self {
        Self {
            fixture: DmxFixtureStyle::MovingHead,
            color_mode: DmxColorMode::Gradient,
            primary: Color32::from_rgb(0xB4, 0xFF, 0x46),
            secondary: Color32::from_rgb(0xFF, 0x8C, 0x42),
            brightness: 1.0,
            base_glow: 0.15,
            sensitivity: 1.0,
        }
    }
}

impl DmxConfig {
    pub fn from_settings(settings: &Settings) -> Self {
        Self {
            fixture: settings.dmx_fixture_style,
            color_mode: settings.dmx_color_mode,
            primary: parse_hex(&settings.dmx_primary_color, [0xB4, 0xFF, 0x46]),
            secondary: parse_hex(&settings.dmx_secondary_color, [0xFF, 0x8C, 0x42]),
            brightness: settings.dmx_brightness.min(100) as f32 / 100.0,
            base_glow: settings.dmx_base_glow.min(100) as f32 / 100.0,
            sensitivity: settings.dmx_sensitivity.clamp(25, 200) as f32 / 100.0,
        }
    }
}

/// One brightness step segment of a song. `energy` is `None` for songs
/// without MIDI notes (MP3/MP4), which use the live audio fallback.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DmxSegment {
    pub start_us: u64,
    pub end_us: u64,
    pub bar_index: u32,
    pub energy: Option<f32>,
}

/// Precomputed bar and half-bar timeline for the loaded song.
#[derive(Clone, Debug, Default)]
pub struct DmxTimeline {
    bars: Vec<DmxSegment>,
    halves: Vec<DmxSegment>,
    midi: bool,
}

impl DmxTimeline {
    pub fn build(song: &Song) -> Self {
        let end_us = song
            .duration_us
            .max(
                song.events
                    .last()
                    .map(|event| event.at_us.saturating_add(1))
                    .unwrap_or(1),
            )
            .max(1);
        let meter = MeterMap::new(song.ticks_per_quarter, song.time_signatures.clone());
        let mut bar_ranges: Vec<(u32, u64, u64)> = Vec::new();
        let mut tick = 0u64;
        while bar_ranges.len() < MAX_BARS {
            let start_tick = meter.bar_start_tick(tick);
            let end_tick = meter.next_bar_tick(start_tick);
            if end_tick <= start_tick {
                break;
            }
            let start_us = song.tempo_map.tick_to_us(start_tick);
            if start_us >= end_us && !bar_ranges.is_empty() {
                break;
            }
            let end_us_bar = song.tempo_map.tick_to_us(end_tick);
            bar_ranges.push((bar_ranges.len() as u32, start_tick, end_tick));
            if start_us >= end_us {
                break;
            }
            if end_us_bar <= start_us && start_tick == 0 {
                // Degenerate tempo map; still keep one bar so the scene works.
                break;
            }
            tick = end_tick;
        }

        let mut half_ranges: Vec<(u32, u64, u64)> = Vec::with_capacity(bar_ranges.len() * 2);
        for &(bar_index, start_tick, end_tick) in &bar_ranges {
            let mid_tick = start_tick + (end_tick - start_tick) / 2;
            let start_us = song.tempo_map.tick_to_us(start_tick);
            let mid_us = song.tempo_map.tick_to_us(mid_tick);
            let end_us_step = song.tempo_map.tick_to_us(end_tick);
            half_ranges.push((bar_index, start_us, mid_us));
            half_ranges.push((bar_index, mid_us, end_us_step));
        }

        let mut notes: Vec<(u64, f64)> = song
            .events
            .iter()
            .filter_map(|event| match &event.kind {
                EventKind::NoteOn {
                    channel, velocity, ..
                } if *velocity > 0 => {
                    let weight = if *channel == 9 { 0.45 } else { 1.0 };
                    let value = *velocity as f64 / 127.0;
                    Some((event.at_us, weight * value * value))
                }
                _ => None,
            })
            .collect();
        notes.sort_by_key(|note| note.0);
        let midi = !notes.is_empty();

        let mut half_raw = vec![0.0f64; half_ranges.len()];
        if midi {
            let mut cursor = 0usize;
            for (index, &(_, start, end)) in half_ranges.iter().enumerate() {
                while cursor < notes.len() && notes[cursor].0 < start {
                    cursor += 1;
                }
                let mut sum = 0.0;
                let mut next = cursor;
                while next < notes.len() && notes[next].0 < end {
                    sum += notes[next].1;
                    next += 1;
                }
                half_raw[index] = sum;
                cursor = next;
            }
        }
        let mut bar_raw = Vec::with_capacity(bar_ranges.len());
        for pair in half_raw.chunks_exact(2) {
            bar_raw.push((pair[0] + pair[1]) * 0.5);
        }
        let half_energy = normalise_energy(&half_raw, midi);
        let bar_energy = normalise_energy(&bar_raw, midi);
        let halves = half_ranges
            .into_iter()
            .zip(half_energy)
            .map(|((bar_index, start_us, end_us), energy)| DmxSegment {
                start_us,
                end_us,
                bar_index,
                energy,
            })
            .collect();
        let bars = bar_ranges
            .into_iter()
            .zip(bar_energy)
            .map(|((bar_index, start_tick, end_tick), energy)| DmxSegment {
                start_us: song.tempo_map.tick_to_us(start_tick),
                end_us: song.tempo_map.tick_to_us(end_tick),
                bar_index,
                energy,
            })
            .collect();
        Self { bars, halves, midi }
    }

    pub fn has_midi_energy(&self) -> bool {
        self.midi
    }

    pub fn segments(&self, step: DmxStep) -> &[DmxSegment] {
        match step {
            DmxStep::Bar => &self.bars,
            DmxStep::HalfBar => &self.halves,
        }
    }

    /// Segment containing `position_us`, clamped to the first/last segment.
    pub fn locate(&self, position_us: u64, step: DmxStep) -> Option<(usize, DmxSegment)> {
        let segments = self.segments(step);
        if segments.is_empty() {
            return None;
        }
        let next = segments.partition_point(|segment| segment.start_us <= position_us);
        let index = next.saturating_sub(1).min(segments.len() - 1);
        Some((index, segments[index]))
    }

    /// Energy of the previous step, if there is one.
    pub fn previous_energy(&self, index: usize, step: DmxStep) -> Option<f32> {
        if index == 0 {
            return None;
        }
        self.segments(step).get(index - 1)?.energy
    }
}

fn normalise_energy(raw: &[f64], midi: bool) -> Vec<Option<f32>> {
    if !midi {
        return vec![None; raw.len()];
    }
    let max = raw.iter().copied().fold(0.0f64, f64::max);
    if max <= 0.0 {
        return vec![Some(0.0); raw.len()];
    }
    let mut sorted = raw.to_vec();
    sorted.sort_by(f64::total_cmp);
    let p95_index = (((sorted.len().saturating_sub(1)) as f64) * 0.95).round() as usize;
    let p95 = sorted[p95_index.min(sorted.len() - 1)];
    // A mostly silent song must not make one stray note peg the whole show.
    let scale = p95.max(max * 0.25).max(1e-9);
    raw.iter()
        .map(|value| Some((value / scale).clamp(0.0, 1.0) as f32))
        .collect()
}

/// Convert a line-level RMS value to a 0..=1 visual energy value.
pub fn audio_energy_from_rms(rms: f32) -> f32 {
    if !rms.is_finite() || rms <= 0.0 {
        return 0.0;
    }
    let db = 20.0 * rms.max(1e-5).log10();
    ((db + 42.0) / 34.0).clamp(0.0, 1.0)
}

/// Smoothstep colour/energy transition fraction over `fade_ms`.
pub fn transition_fade(elapsed_us: u64, fade_ms: u32) -> f32 {
    let fade_us = u64::from(fade_ms) * 1000;
    if fade_us == 0 {
        return 1.0;
    }
    let t = (elapsed_us as f32 / fade_us as f32).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Smooth step interpolation for the brightness fade between steps.
pub fn fade_energy(
    previous: f32,
    current: f32,
    elapsed_us: u64,
    step_span_us: u64,
    fade_ms: u32,
) -> f32 {
    let fade_us = u64::from(fade_ms) * 1000;
    if fade_us == 0 || elapsed_us >= fade_us {
        return current;
    }
    let span = step_span_us.max(1);
    let elapsed = elapsed_us.min(span);
    let t = transition_fade(elapsed, fade_ms);
    previous + (current - previous) * t
}

pub fn fixture_color(index: usize, scene: &DmxScene, config: &DmxConfig) -> Color32 {
    if scene.idle {
        return Color32::WHITE;
    }
    match config.color_mode {
        DmxColorMode::Solid => config.primary,
        DmxColorMode::PerBar => {
            let current = if scene.bar_index % 2 == 0 {
                config.primary
            } else {
                config.secondary
            };
            if scene.bar_index == 0 {
                return current;
            }
            let previous = if scene.bar_index % 2 == 0 {
                config.secondary
            } else {
                config.primary
            };
            lerp_color(previous, current, scene.color_fade.clamp(0.0, 1.0))
        }
        DmxColorMode::Gradient => {
            let t = index as f32 / (FIXTURE_COUNT.saturating_sub(1).max(1)) as f32;
            lerp_color(config.primary, config.secondary, t)
        }
    }
}

/// Final brightness of fixture `index`, 0.0..=1.0.
pub fn fixture_level(index: usize, scene: &DmxScene, config: &DmxConfig) -> f32 {
    if scene.idle {
        // No song is playing: all eight fixtures glow steadily in white.
        return (config.brightness.clamp(0.0, 1.0) * 0.72).clamp(0.0, 1.0);
    }
    let response = (scene.energy.clamp(0.0, 1.0) * config.sensitivity.max(0.0)).clamp(0.0, 1.0);
    let base = config.base_glow.clamp(0.0, 1.0);
    let overall = (base + (1.0 - base) * response) * config.brightness.clamp(0.0, 1.0);
    let progress = scene.chase_progress.clamp(0.0, 1.0);
    // Each side chases inward together: leftmost -> inner right (fixture 0
    // to 3) and rightmost -> inner left (fixture 7 to 4). The head moves
    // around a circular local track so after the inner fixture it wraps
    // smoothly back to the outer one (both ends crossfade, no hard cut).
    let half = (FIXTURE_COUNT / 2) as f32;
    let head = (0.5 + progress * half).rem_euclid(half);
    let local_index = if index < FIXTURE_COUNT / 2 {
        index
    } else {
        FIXTURE_COUNT - 1 - index
    };
    let local_position = local_index as f32 + 0.5;
    let raw = (local_position - head).rem_euclid(half);
    let distance = raw.min(half - raw);
    let halo = (1.0 - distance / CHASE_REACH).clamp(0.0, 1.0).powf(1.7);
    let weight = 0.22 + 0.78 * halo;
    (overall * weight).clamp(0.0, 1.0)
}

/// Paint the complete DMX stage background into `rect`.
pub fn paint_dmx(painter: &Painter, rect: Rect, config: &DmxConfig, scene: DmxScene) {
    if rect.width() < 2.0 || rect.height() < 2.0 {
        return;
    }
    let clip = rect.intersect(painter.clip_rect());
    let painter = painter.with_clip_rect(clip);

    // Dark stage backdrop, banded so no mesh/API dependency is needed.
    let top = Color32::from_rgb(11, 14, 23);
    let bottom = Color32::from_rgb(2, 3, 8);
    const BANDS: usize = 12;
    for index in 0..BANDS {
        let t0 = index as f32 / BANDS as f32;
        let t1 = (index + 1) as f32 / BANDS as f32;
        let band = Rect::from_min_max(
            Pos2::new(rect.left(), rect.top() + rect.height() * t0),
            Pos2::new(rect.right(), rect.top() + rect.height() * t1 + 0.5),
        );
        painter.rect_filled(band, 0.0, lerp_color(top, bottom, (t0 + t1) * 0.5));
    }

    let truss_height = (rect.height() * 0.05).clamp(4.0, 32.0);
    let truss_top = rect.top() + rect.height() * 0.055;
    let truss = Rect::from_min_max(
        Pos2::new(rect.left() + rect.width() * 0.035, truss_top),
        Pos2::new(
            rect.right() - rect.width() * 0.035,
            truss_top + truss_height,
        ),
    );
    let truss_radius = (truss_height * 0.12).max(1.0);
    painter.rect_filled(truss, truss_radius, Color32::from_rgb(24, 28, 38));
    painter.rect_stroke(
        truss,
        truss_radius,
        Stroke::new(1.0, Color32::from_rgb(66, 74, 92)),
        StrokeKind::Inside,
    );
    let brace_stroke = Stroke::new(
        (truss_height * 0.07).clamp(0.5, 1.4),
        Color32::from_rgba_unmultiplied(92, 102, 124, 120),
    );
    for cell in 0..16 {
        let x0 = truss.left() + truss.width() * (cell as f32 / 16.0);
        let x1 = truss.left() + truss.width() * ((cell + 1) as f32 / 16.0);
        painter.line_segment(
            [Pos2::new(x0, truss.bottom()), Pos2::new(x1, truss.top())],
            brace_stroke,
        );
        painter.line_segment(
            [Pos2::new(x0, truss.top()), Pos2::new(x1, truss.bottom())],
            brace_stroke,
        );
    }
    painter.line_segment(
        [
            Pos2::new(truss.left(), truss.top() + 0.5),
            Pos2::new(truss.right(), truss.top() + 0.5),
        ],
        Stroke::new(1.2, Color32::from_rgb(82, 92, 114)),
    );

    let body_width = (rect.width() * 0.032).clamp(5.0, 44.0);
    let body_height = (body_width * 1.15).max(6.0);
    let fixture_y = truss.bottom() + body_height * 0.85;

    // Beams first so the physical fixtures sit on top of them.
    for index in 0..FIXTURE_COUNT {
        let level = fixture_level(index, &scene, config);
        if level <= 0.005 {
            continue;
        }
        let color = fixture_color(index, &scene, config);
        let origin = Pos2::new(
            rect.left() + rect.width() * FIXTURE_X[index],
            fixture_y + body_height * 0.10,
        );
        match config.fixture {
            DmxFixtureStyle::MovingHead => {
                paint_moving_beam(&painter, rect, origin, color, level, index, &scene)
            }
            DmxFixtureStyle::ParCan => paint_par_beam(&painter, rect, origin, color, level, index),
        }
    }

    for index in 0..FIXTURE_COUNT {
        let level = fixture_level(index, &scene, config);
        let color = fixture_color(index, &scene, config);
        let x = rect.left() + rect.width() * FIXTURE_X[index];
        let center = Pos2::new(x, fixture_y);
        match config.fixture {
            DmxFixtureStyle::MovingHead => {
                paint_moving_head(&painter, center, body_width, body_height, color, level)
            }
            DmxFixtureStyle::ParCan => {
                paint_par_can(&painter, center, body_width, body_height, color, level)
            }
        }
    }
}

fn paint_moving_beam(
    painter: &Painter,
    rect: Rect,
    origin: Pos2,
    color: Color32,
    level: f32,
    index: usize,
    scene: &DmxScene,
) {
    let side_angle = (3.5 - index as f32) / 3.5 * 0.42;
    let sway = if scene.idle {
        0.0
    } else {
        ((scene.chase_progress * std::f32::consts::TAU + index as f32 * 0.55).sin()) * 0.11
    };
    let angle = side_angle + sway;
    let length = rect.height() * 0.74;
    let alpha = (level * 46.0).round().clamp(0.0, 255.0) as u8;
    if alpha == 0 {
        return;
    }
    for (spread, length_scale, alpha_scale) in [
        (1.8f32, 1.0f32, 0.34f32),
        (1.0, 0.96, 0.58),
        (0.42, 0.88, 0.95),
    ] {
        let half = 0.105 * spread;
        let beam_color = with_alpha(color, (alpha as f32 * alpha_scale).round() as u8);
        painter.add(Shape::convex_polygon(
            vec![
                origin,
                beam_end(origin, angle - half, length * length_scale),
                beam_end(origin, angle + half, length * length_scale),
            ],
            beam_color,
            Stroke::NONE,
        ));
    }
}

fn paint_par_beam(
    painter: &Painter,
    rect: Rect,
    origin: Pos2,
    color: Color32,
    level: f32,
    index: usize,
) {
    let angle = if index < 4 { 0.06 } else { -0.06 };
    let length = rect.height() * 0.54;
    let alpha = (level * 34.0).round().clamp(0.0, 255.0) as u8;
    if alpha == 0 {
        return;
    }
    for (spread, length_scale, alpha_scale) in [
        (1.55f32, 1.0f32, 0.24f32),
        (1.0, 0.9, 0.46),
        (0.48, 0.78, 0.85),
    ] {
        let half = 0.30 * spread;
        let beam_color = with_alpha(color, (alpha as f32 * alpha_scale).round() as u8);
        painter.add(Shape::convex_polygon(
            vec![
                origin,
                beam_end(origin, angle - half, length * length_scale),
                beam_end(origin, angle + half, length * length_scale),
            ],
            beam_color,
            Stroke::NONE,
        ));
    }
    // Soft halo under the can.
    let halo_base = (rect.width() * 0.032).clamp(5.0, 44.0) * 0.62;
    for (radius_scale, alpha_scale) in [(1.8f32, 0.10f32), (1.25, 0.14), (0.75, 0.18)] {
        painter.circle_filled(
            origin,
            halo_base * radius_scale,
            with_alpha(
                color,
                (alpha as f32 * alpha_scale * 3.0).clamp(0.0, 90.0) as u8,
            ),
        );
    }
}

fn beam_end(origin: Pos2, angle: f32, length: f32) -> Pos2 {
    Pos2::new(
        origin.x + angle.sin() * length,
        origin.y + angle.cos() * length,
    )
}

fn paint_moving_head(
    painter: &Painter,
    center: Pos2,
    body_width: f32,
    body_height: f32,
    color: Color32,
    level: f32,
) {
    let radius = (body_width * 0.38).max(2.5);
    // Hanger and yoke.
    let clamp_rect = Rect::from_center_size(
        Pos2::new(center.x, center.y - body_height * 0.82),
        egui_vec(body_width * 0.24, body_height * 0.54),
    );
    painter.rect_filled(clamp_rect, 1.0, Color32::from_rgb(45, 50, 62));
    let yoke = Stroke::new(
        (body_width * 0.11).clamp(1.0, 3.0),
        Color32::from_rgb(54, 60, 74),
    );
    painter.line_segment(
        [
            Pos2::new(center.x - radius * 1.08, center.y - body_height * 0.55),
            Pos2::new(center.x - radius * 1.08, center.y),
        ],
        yoke,
    );
    painter.line_segment(
        [
            Pos2::new(center.x + radius * 1.08, center.y - body_height * 0.55),
            Pos2::new(center.x + radius * 1.08, center.y),
        ],
        yoke,
    );
    // Glow behind the lens.
    if level > 0.005 {
        for (scale, alpha) in [(2.15f32, 14u8), (1.55, 26), (1.05, 46)] {
            painter.circle_filled(
                center,
                radius * scale,
                with_alpha(color, ((alpha as f32) * level).round() as u8),
            );
        }
    }
    // Head body.
    painter.circle_filled(center, radius, Color32::from_rgb(26, 30, 40));
    painter.circle_stroke(
        center,
        radius,
        Stroke::new(1.0, Color32::from_rgb(82, 90, 108)),
    );
    let lens_radius = radius * 0.62;
    let lens = lerp_color(
        Color32::from_rgb(22, 26, 34),
        color,
        (0.15 + 0.85 * level.clamp(0.0, 1.0)).clamp(0.0, 1.0),
    );
    painter.circle_filled(center, lens_radius, lens);
    if level > 0.015 {
        painter.circle_filled(
            center,
            lens_radius * 0.52,
            with_alpha(
                lerp_color(color, Color32::WHITE, 0.45),
                (level * 220.0) as u8,
            ),
        );
    }
}

fn paint_par_can(
    painter: &Painter,
    center: Pos2,
    body_width: f32,
    body_height: f32,
    color: Color32,
    level: f32,
) {
    let housing = Rect::from_center_size(center, egui_vec(body_width * 0.82, body_height * 0.92));
    let clamp = Rect::from_center_size(
        Pos2::new(center.x, center.y - body_height * 0.74),
        egui_vec(body_width * 0.22, body_height * 0.46),
    );
    painter.rect_filled(clamp, 1.0, Color32::from_rgb(45, 50, 62));
    let lens_center = Pos2::new(center.x, center.y + body_height * 0.10);
    let radius = (body_width * 0.27).max(2.0);
    if level > 0.005 {
        for (scale, alpha) in [(3.0f32, 10u8), (2.0, 18), (1.3, 32)] {
            painter.circle_filled(
                lens_center,
                body_width * scale * 0.62,
                with_alpha(color, ((alpha as f32) * level).round() as u8),
            );
        }
    }
    painter.rect_filled(
        housing,
        (body_width * 0.14).max(1.0),
        Color32::from_rgb(26, 30, 40),
    );
    painter.rect_stroke(
        housing,
        (body_width * 0.14).max(1.0),
        Stroke::new(1.0, Color32::from_rgb(82, 90, 108)),
        StrokeKind::Inside,
    );
    let lens = lerp_color(
        Color32::from_rgb(22, 26, 34),
        color,
        (0.15 + 0.85 * level.clamp(0.0, 1.0)).clamp(0.0, 1.0),
    );
    painter.circle_filled(lens_center, radius, lens);
    if level > 0.015 {
        painter.circle_filled(
            lens_center,
            radius * 0.5,
            with_alpha(
                lerp_color(color, Color32::WHITE, 0.45),
                (level * 220.0) as u8,
            ),
        );
    }
}

fn egui_vec(x: f32, y: f32) -> eframe::egui::Vec2 {
    eframe::egui::vec2(x, y)
}

fn parse_hex(value: &str, fallback: [u8; 3]) -> Color32 {
    let trimmed = value.trim();
    if trimmed.len() == 7
        && trimmed.starts_with('#')
        && trimmed[1..].chars().all(|ch| ch.is_ascii_hexdigit())
    {
        let r = u8::from_str_radix(&trimmed[1..3], 16).unwrap_or(fallback[0]);
        let g = u8::from_str_radix(&trimmed[3..5], 16).unwrap_or(fallback[1]);
        let b = u8::from_str_radix(&trimmed[5..7], 16).unwrap_or(fallback[2]);
        Color32::from_rgb(r, g, b)
    } else {
        Color32::from_rgb(fallback[0], fallback[1], fallback[2])
    }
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

    fn test_song(events: Vec<TimedEvent>, duration_us: u64) -> Song {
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
            duration_us,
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

    fn note(at_us: u64, velocity: u8) -> TimedEvent {
        TimedEvent {
            at_us,
            tick: at_us / 500_000 * 480,
            track: 0,
            kind: EventKind::NoteOn {
                channel: 0,
                key: 60,
                velocity,
            },
        }
    }

    #[test]
    fn timeline_splits_bars_and_half_bars_and_normalises_energy() {
        // 4/4 at 120 BPM: one bar = 2 s. Bar 0 is quiet, bar 1 is loud.
        let mut events = Vec::new();
        for step in 0..4 {
            events.push(note(step * 500_000, 25));
        }
        for step in 4..8 {
            events.push(note(step * 500_000, 120));
        }
        let song = test_song(events, 8_000_000);
        let timeline = DmxTimeline::build(&song);
        assert!(timeline.has_midi_energy());
        assert_eq!(timeline.segments(DmxStep::Bar).len(), 4);
        assert_eq!(timeline.segments(DmxStep::HalfBar).len(), 8);
        let bars = timeline.segments(DmxStep::Bar);
        let halves = timeline.segments(DmxStep::HalfBar);
        assert_eq!(bars[0].start_us, 0);
        assert_eq!(bars[0].end_us, 2_000_000);
        assert_eq!(bars[1].start_us, 2_000_000);
        assert!(bars[1].energy.unwrap() > bars[0].energy.unwrap());
        assert!(bars[3].energy.unwrap() >= bars[2].energy.unwrap());
        assert_eq!(halves[0].bar_index, 0);
        assert_eq!(halves[1].bar_index, 0);
        assert_eq!(halves[2].bar_index, 1);
        assert_eq!(halves[0].end_us, 1_000_000);
        assert!(halves[2].energy.unwrap() > halves[0].energy.unwrap());
        let (index, segment) = timeline.locate(2_500_000, DmxStep::Bar).unwrap();
        assert_eq!(index, 1);
        assert_eq!(segment.bar_index, 1);
        assert_eq!(
            timeline.previous_energy(index, DmxStep::Bar),
            Some(bars[0].energy.unwrap())
        );
        // Locating beyond the end clamps to the last bar.
        let (last, _) = timeline.locate(99_000_000, DmxStep::Bar).unwrap();
        assert_eq!(last, 3);
    }

    #[test]
    fn timeline_without_midi_uses_audio_fallback_markers() {
        let song = test_song(Vec::new(), 4_000_000);
        let timeline = DmxTimeline::build(&song);
        assert!(!timeline.has_midi_energy());
        assert!(
            timeline
                .segments(DmxStep::Bar)
                .iter()
                .all(|segment| segment.energy.is_none())
        );
        assert!(
            timeline
                .segments(DmxStep::HalfBar)
                .iter()
                .all(|segment| segment.energy.is_none())
        );
        assert_eq!(timeline.segments(DmxStep::Bar).len(), 2);
        assert_eq!(timeline.segments(DmxStep::HalfBar).len(), 4);
    }

    #[test]
    fn audio_energy_is_monotonic_and_clamped() {
        assert_eq!(audio_energy_from_rms(0.0), 0.0);
        assert_eq!(audio_energy_from_rms(f32::NAN), 0.0);
        let quiet = audio_energy_from_rms(0.01);
        let medium = audio_energy_from_rms(0.1);
        let loud = audio_energy_from_rms(0.8);
        assert!(quiet < medium);
        assert!(medium < loud);
        assert_eq!(audio_energy_from_rms(10.0), 1.0);
        assert!((0.0..=1.0).contains(&quiet));
    }

    #[test]
    fn brightness_follows_energy_and_chase() {
        let config = DmxConfig {
            brightness: 1.0,
            base_glow: 0.0,
            sensitivity: 1.0,
            ..DmxConfig::default()
        };
        let dark = DmxScene {
            energy: 0.0,
            ..DmxScene::default()
        };
        let bright = DmxScene {
            energy: 1.0,
            ..DmxScene::default()
        };
        assert!(fixture_level(0, &bright, &config) > fixture_level(0, &dark, &config));
        // Both sides chase inward together: left outer -> inner (0 -> 3)
        // and right outer -> inner (7 -> 4), wrapping smoothly at the end.
        assert!(fixture_level(0, &bright, &config) > fixture_level(3, &bright, &config));
        assert!(fixture_level(7, &bright, &config) > fixture_level(4, &bright, &config));
        let quarter = DmxScene {
            chase_progress: 0.25,
            ..bright
        };
        assert!(fixture_level(1, &quarter, &config) > fixture_level(0, &quarter, &config));
        assert!(fixture_level(6, &quarter, &config) > fixture_level(7, &quarter, &config));
        // Mirrored positions stay equal on both sides.
        assert!(
            (fixture_level(1, &quarter, &config) - fixture_level(6, &quarter, &config)).abs()
                < 1e-6
        );
        let mid = DmxScene {
            chase_progress: 0.5,
            ..bright
        };
        assert!(fixture_level(2, &mid, &config) > fixture_level(1, &mid, &config));
        assert!(fixture_level(5, &mid, &config) > fixture_level(6, &mid, &config));
        let three_quarters = DmxScene {
            chase_progress: 0.75,
            ..bright
        };
        assert!(
            fixture_level(3, &three_quarters, &config) > fixture_level(2, &three_quarters, &config)
        );
        assert!(
            fixture_level(4, &three_quarters, &config) > fixture_level(5, &three_quarters, &config)
        );
        // Crossing from the end of one step to the start of the next is
        // continuous (inner fades while the outer lights rise smoothly).
        let end = DmxScene {
            chase_progress: 0.999,
            ..bright
        };
        let start = DmxScene {
            chase_progress: 0.0,
            ..bright
        };
        for index in 0..FIXTURE_COUNT {
            let a = fixture_level(index, &end, &config);
            let b = fixture_level(index, &start, &config);
            assert!((a - b).abs() < 0.02, "fixture {index}: {a} vs {b}");
        }
        // Master brightness scales everything to zero.
        let off = DmxConfig {
            brightness: 0.0,
            ..config
        };
        assert!(fixture_level(0, &bright, &off) <= f32::EPSILON);
    }

    #[test]
    fn colours_follow_mode_and_fade_is_bounded() {
        let config = DmxConfig::default();
        let scene = DmxScene {
            energy: 0.5,
            ..DmxScene::default()
        };
        let first = fixture_color(0, &scene, &config);
        let last = fixture_color(7, &scene, &config);
        assert_eq!(
            fixture_color(
                7,
                &scene,
                &DmxConfig {
                    color_mode: DmxColorMode::Solid,
                    ..config
                }
            ),
            config.primary
        );
        assert_eq!(first, config.primary);
        assert_eq!(last, config.secondary);
        let per_bar = DmxConfig {
            color_mode: DmxColorMode::PerBar,
            ..config
        };
        assert_eq!(fixture_color(0, &scene, &per_bar), config.primary);
        // At a bar boundary the colour fades from the previous bar colour
        // instead of cutting straight to the next one.
        assert_eq!(
            fixture_color(
                0,
                &DmxScene {
                    bar_index: 1,
                    color_fade: 0.0,
                    ..scene
                },
                &per_bar,
            ),
            config.primary
        );
        let midway = fixture_color(
            0,
            &DmxScene {
                bar_index: 1,
                color_fade: 0.5,
                ..scene
            },
            &per_bar,
        );
        assert_ne!(midway, config.primary);
        assert_ne!(midway, config.secondary);
        assert_eq!(
            fixture_color(
                0,
                &DmxScene {
                    bar_index: 1,
                    color_fade: 1.0,
                    ..scene
                },
                &per_bar,
            ),
            config.secondary
        );
        assert!(transition_fade(0, 180) == 0.0);
        assert!(transition_fade(90_000, 180) > 0.0);
        assert!(transition_fade(180_000, 180) == 1.0);

        assert_eq!(fade_energy(0.0, 1.0, 0, 2_000_000, 0), 1.0);
        assert_eq!(fade_energy(0.0, 1.0, 500_000, 2_000_000, 180), 1.0);
        let early = fade_energy(0.0, 1.0, 90_000, 2_000_000, 180);
        assert!(early > 0.0 && early < 1.0);
        assert!((fade_energy(0.25, 0.75, 0, 2_000_000, 180) - 0.25).abs() < 0.001);
    }

    #[test]
    fn idle_scene_is_static_white_on_all_fixtures() {
        let config = DmxConfig {
            brightness: 1.0,
            color_mode: DmxColorMode::PerBar,
            ..DmxConfig::default()
        };
        let idle = DmxScene {
            idle: true,
            bar_index: 1,
            color_fade: 0.0,
            ..DmxScene::default()
        };
        for index in 0..FIXTURE_COUNT {
            assert_eq!(fixture_color(index, &idle, &config), Color32::WHITE);
        }
        let first_level = fixture_level(0, &idle, &config);
        assert!(first_level > 0.5);
        for index in 0..FIXTURE_COUNT {
            assert_eq!(fixture_level(index, &idle, &config), first_level);
        }
        // Changing the chase progress must not move an idle scene.
        let moved = DmxScene {
            chase_progress: 0.42,
            ..idle
        };
        for index in 0..FIXTURE_COUNT {
            assert_eq!(fixture_level(index, &moved, &config), first_level);
        }
        // Master brightness still scales the idle white glow.
        let off = DmxConfig {
            brightness: 0.0,
            ..config
        };
        assert_eq!(fixture_level(0, &idle, &off), 0.0);
    }

    #[test]
    fn paints_both_fixture_styles() {
        let ctx = eframe::egui::Context::default();
        let mut raw = eframe::egui::RawInput::default();
        raw.screen_rect = Some(Rect::from_min_size(
            Pos2::ZERO,
            eframe::egui::vec2(640.0, 360.0),
        ));
        let config = DmxConfig::default();
        let scene = DmxScene {
            energy: 0.8,
            chase_progress: 0.35,
            bar_index: 2,
            color_fade: 1.0,
            idle: false,
        };
        for fixture in [DmxFixtureStyle::MovingHead, DmxFixtureStyle::ParCan] {
            let config = DmxConfig { fixture, ..config };
            let mut output = ctx.run_ui(raw.clone(), |ui| {
                paint_dmx(
                    ui.painter(),
                    Rect::from_min_size(Pos2::ZERO, eframe::egui::vec2(640.0, 360.0)),
                    &config,
                    scene,
                );
            });
            assert!(!output.shapes.is_empty());
            output.textures_delta.clear();
        }
    }
}
