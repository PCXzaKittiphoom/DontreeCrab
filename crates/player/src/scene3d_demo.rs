//! Hidden low-poly 3D tech demo (~3k, 60–90 s loop).
//!
//! Type 3d_demo (or 3ddemo) in the song search popup to start it. A car drives
//! a closed mountain-forest -> village -> river-and-waterfall loop forever in a
//! third-person chase camera until Esc. It shares the software rasterizer of
//! scene3d_test so it works on wgpu, glow and low-end machines; all geometry is
//! low-poly and every texture is procedural and at most 64x64 pixels.

use std::f32::consts::TAU;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use eframe::egui;

use crate::scene3d_test::{
    self as test3d, Camera, DrawMode, SceneFrame, Texture, V2, V3, Vertex, add_crossed_tree,
    add_cube, add_icosahedron, add_pyramid,
};

/// Search prefix for the single continuous tech demo.
pub const DEMO_PREFIX: &str = "3d_demo";
/// Friendly alias accepted for the same demo.
pub const DEMO_ALIAS: &str = "3ddemo";
/// Code shown in the hidden search result and HUD.
pub const DEMO_ID: &str = "3d_demo";
const DEMO_PATH: &str = ".__dontreecrab_3d_demo__demo";

/// Triangle budget agreed for the tech demo.
pub const MAX_DEMO_TRIANGLES: usize = 4000;
/// Every demo texture stays tiny.
pub const MAX_DEMO_TEXTURE_SIZE: usize = 64;
/// One full time-trial style lap around the loop (seconds).
pub const LOOP_SECONDS: f32 = 72.0;

const ROAD_HALF_WIDTH: f32 = 3.6;
const ROAD_Y: f32 = 0.14;
const RIVER_PHASE: f32 = 0.735;
const VILLAGE_START: f32 = 0.38;
const VILLAGE_END: f32 = 0.62;
const RIVER_START: f32 = 0.62;
const RIVER_END: f32 = 0.86;
const CAR_SIDE: f32 = 1.05;

const TEX_GRASS: usize = 0;
const TEX_ROAD: usize = 1;
const TEX_WALL: usize = 2;
const TEX_ROOF: usize = 3;
const TEX_TREE: usize = 4;
const TEX_WATER: usize = 5;
const TEX_WATERFALL: usize = 6;
const TEX_FOAM: usize = 7;
const TEX_ROCK: usize = 8;
const TEX_WOOD: usize = 9;
const TEX_FENCE: usize = 10;

pub fn matching_query(query: &str) -> Option<bool> {
    let query = query.trim().to_ascii_lowercase();
    if query.is_empty() {
        return None;
    }
    if query == DEMO_PREFIX || query == DEMO_ALIAS {
        return Some(true);
    }
    if DEMO_PREFIX.starts_with(&query) || DEMO_ALIAS.starts_with(&query) {
        return Some(false);
    }
    None
}

pub fn demo_path() -> PathBuf {
    PathBuf::from(DEMO_PATH)
}

pub fn is_demo_path(path: &Path) -> bool {
    path.to_string_lossy() == DEMO_PATH
}

pub fn zone_key(phase: f32) -> &'static str {
    let phase = phase.rem_euclid(1.0);
    if (VILLAGE_START..VILLAGE_END).contains(&phase) {
        "Village"
    } else if (RIVER_START..RIVER_END).contains(&phase) {
        "River & waterfall"
    } else {
        "Mountain forest"
    }
}

fn hash01(seed: u32) -> f32 {
    let mut x = seed.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
    x = (x ^ (x >> 15)).wrapping_mul(2_246_822_519);
    x = (x ^ (x >> 13)).wrapping_mul(3_266_489_917);
    let value = x ^ (x >> 16);
    (value & 0xFFFF) as f32 / 65_535.0
}

fn tex_hash(x: usize, y: usize) -> u32 {
    let mut value = (x as u32)
        .wrapping_mul(374_761_393)
        .wrapping_add((y as u32).wrapping_mul(668_265_263));
    value = (value ^ (value >> 13)).wrapping_mul(1_274_126_177);
    value ^ (value >> 16)
}

fn rgba(color: [u8; 3]) -> [u8; 4] {
    [color[0], color[1], color[2], 255]
}

fn shade(color: [u8; 3], factor: f32) -> [u8; 3] {
    [
        (color[0] as f32 * factor).clamp(0.0, 255.0) as u8,
        (color[1] as f32 * factor).clamp(0.0, 255.0) as u8,
        (color[2] as f32 * factor).clamp(0.0, 255.0) as u8,
    ]
}

fn road_texture(size: usize) -> Texture {
    let mut pixels = Vec::with_capacity(size * size);
    for y in 0..size {
        for x in 0..size {
            let noise = (tex_hash(x, y) % 19) as i32 - 9;
            let base = [62 + noise, 64 + noise, 68 + noise];
            let color = if x == 2 || x == 3 || x + 3 >= size || x + 4 >= size {
                [228, 224, 204]
            } else if (x == size / 2 || x == size / 2 - 1) && (y / 8) % 2 == 0 {
                [242, 204, 86]
            } else {
                [
                    base[0].clamp(0, 255) as u8,
                    base[1].clamp(0, 255) as u8,
                    base[2].clamp(0, 255) as u8,
                ]
            };
            pixels.push(rgba(color));
        }
    }
    Texture { size, pixels }
}

fn village_wall_texture(size: usize) -> Texture {
    let base = [236, 222, 194];
    let timber = [98, 68, 44];
    let glass = [102, 156, 182];
    let mut pixels = Vec::with_capacity(size * size);
    for y in 0..size {
        for x in 0..size {
            let noise = 0.94 + (tex_hash(x, y) % 71) as f32 / 650.0;
            let mut color = shade(base, noise);
            let beam = x < 2
                || x + 2 >= size
                || y < 2
                || y + 2 >= size
                || (y * 2 == size + 2 && (x < size * 3 / 10 || x > size * 7 / 10));
            if beam {
                color = timber;
            }
            let wx0 = size * 9 / 32;
            let wx1 = size * 22 / 32;
            let wy0 = size * 5 / 32;
            let wy1 = size * 15 / 32;
            if (wx0..=wx1).contains(&x) && (wy0..=wy1).contains(&y) {
                if x == wx0
                    || x == wx1
                    || y == wy0
                    || y == wy1
                    || x == (wx0 + wx1) / 2
                    || x == (wx0 + wx1) / 2 + 1
                    || y == (wy0 + wy1) / 2
                {
                    color = [238, 234, 220];
                } else {
                    color = shade(glass, 0.86 + (tex_hash(x, y) % 40) as f32 / 300.0);
                }
            }
            pixels.push(rgba(color));
        }
    }
    Texture { size, pixels }
}

fn rock_texture(size: usize) -> Texture {
    let palette = [
        [104, 102, 96],
        [128, 120, 108],
        [146, 136, 120],
        [86, 88, 84],
        [160, 148, 126],
    ];
    let mut pixels = Vec::with_capacity(size * size);
    for y in 0..size {
        for x in 0..size {
            let hash = tex_hash(x, y);
            let mut color = palette[(hash as usize) % palette.len()];
            if (x + y) % 11 == 0 || hash % 47 == 0 {
                color = shade(color, 0.72);
            }
            pixels.push(rgba(color));
        }
    }
    Texture { size, pixels }
}

fn waterfall_texture(size: usize) -> Texture {
    let base: [u8; 3] = [102, 180, 230];
    let foam: [u8; 3] = [238, 252, 255];
    let mut pixels = Vec::with_capacity(size * size);
    for y in 0..size {
        for x in 0..size {
            let column = ((x as f32 * 0.55).sin() * 0.5 + 0.5).powf(1.7);
            let ripple = ((y as f32 * 0.85 + x as f32 * 0.35).sin() * 0.5 + 0.5) * 0.35;
            let mix = (0.2 + column * 0.55 + ripple).clamp(0.0, 1.0);
            let color = [
                (f32::from(base[0]) + (f32::from(foam[0]) - f32::from(base[0])) * mix) as u8,
                (f32::from(base[1]) + (f32::from(foam[1]) - f32::from(base[1])) * mix) as u8,
                (f32::from(base[2]) + (f32::from(foam[2]) - f32::from(base[2])) * mix) as u8,
                (188.0 + column * 58.0) as u8,
            ];
            pixels.push(color);
        }
    }
    Texture { size, pixels }
}

fn foam_texture(size: usize) -> Texture {
    let center = (size as f32 - 1.0) * 0.5;
    let max_radius = (size as f32 * 0.5).max(1.0);
    let mut pixels = Vec::with_capacity(size * size);
    for y in 0..size {
        for x in 0..size {
            let dx = x as f32 - center;
            let dy = y as f32 - center;
            let radius = (dx * dx + dy * dy).sqrt() / max_radius;
            let alpha = ((1.0 - radius).clamp(0.0, 1.0).powi(2) * 255.0) as u8;
            pixels.push([242, 252, 255, alpha]);
        }
    }
    Texture { size, pixels }
}

fn fence_texture(size: usize) -> Texture {
    let wood = [146, 108, 66];
    let dark = [104, 74, 44];
    let mut pixels = vec![[0, 0, 0, 0]; size * size];
    for y in 0..size {
        for x in 0..size {
            let post = (x == 2 || x == 3 || x + 3 == size || x + 2 == size) && y >= 2;
            let rail = (y == 5 || y == 6 || y == 10 || y == 11) && (1..size - 1).contains(&x);
            if post || rail {
                let color = if (x + y) % 5 == 0 { dark } else { wood };
                pixels[y * size + x] = rgba(color);
            }
        }
    }
    Texture { size, pixels }
}

/// Procedural textures for the demo, cached once. All are <=64x64.
pub(crate) fn demo_textures() -> &'static [Texture] {
    static CACHE: OnceLock<Vec<Texture>> = OnceLock::new();
    CACHE.get_or_init(|| {
        vec![
            test3d::grass_texture(32),
            road_texture(64),
            village_wall_texture(32),
            test3d::roof_texture(32),
            test3d::tree_texture(32),
            test3d::water_texture(32),
            waterfall_texture(32),
            foam_texture(32),
            rock_texture(32),
            test3d::crate_texture(16),
            fence_texture(16),
        ]
    })
}

// ---------------------------------------------------------------------------
// Closed-loop road and landscape helpers
// ---------------------------------------------------------------------------

fn loop_radius(angle: f32) -> f32 {
    95.0 + 7.0 * (2.0 * angle + 0.35).sin() + 2.5 * (3.0 * angle - 0.6).sin()
}

fn centerline(phase: f32) -> V3 {
    let angle = phase * TAU;
    let radius = loop_radius(angle);
    V3::new(radius * angle.cos(), 0.0, radius * angle.sin())
}

#[derive(Clone, Copy)]
struct PathFrame {
    center: V3,
    tangent: V3,
    right: V3,
    yaw: f32,
}

fn path_frame(phase: f32) -> PathFrame {
    let center = centerline(phase);
    let ahead = centerline(phase + 0.0008);
    let mut tangent = ahead.sub(center);
    tangent.y = 0.0;
    let tangent = tangent.normalise();
    let right = tangent.cross(V3::new(0.0, 1.0, 0.0)).normalise();
    let yaw = (-tangent.z).atan2(tangent.x);
    PathFrame {
        center,
        tangent,
        right,
        yaw,
    }
}

fn point_at(frame: &PathFrame, side: f32, y: f32) -> V3 {
    frame
        .center
        .add(frame.right.scale(side))
        .add(V3::new(0.0, y, 0.0))
}

fn loop_length() -> f32 {
    static LENGTH: OnceLock<f32> = OnceLock::new();
    *LENGTH.get_or_init(|| {
        const N: usize = 240;
        let mut sum = 0.0;
        let mut previous = centerline(0.0);
        for step in 1..=N {
            let current = centerline(step as f32 / N as f32);
            sum += current.sub(previous).length();
            previous = current;
        }
        sum
    })
}

fn loop_distance(a: f32, b: f32) -> f32 {
    let diff = (a.rem_euclid(1.0) - b.rem_euclid(1.0)).abs();
    diff.min(1.0 - diff)
}

fn terrain_height(phase: f32, side: f32) -> f32 {
    let distance = (side.abs() - 24.0).max(0.0);
    if distance <= 0.0 {
        return 0.0;
    }
    let angle = phase * TAU;
    let rolling =
        0.55 * (angle * 3.0 + side * 0.045).sin() + 0.35 * (angle * 5.0 - side * 0.06).cos();
    let base = if side >= 0.0 {
        distance * 0.125
    } else {
        distance * 0.145
    };
    (base + rolling * (distance / 12.0).min(1.0) * 1.2).max(0.0)
}

fn add_terrain(scene: &mut SceneFrame) {
    const SEGMENTS: usize = 40;
    let phases: Vec<f32> = (0..=SEGMENTS)
        .map(|index| index as f32 / SEGMENTS as f32)
        .collect();
    let frames: Vec<PathFrame> = phases.iter().map(|phase| path_frame(*phase)).collect();
    let outer = [-66.0_f32, -46.0, -26.0, -2.8];
    let inner = [2.8_f32, 22.0, 42.0, 60.0, 74.0];
    for sides in [&outer[..], &inner[..]] {
        for pair in sides.windows(2) {
            let (side0, side1) = (pair[0], pair[1]);
            for index in 0..SEGMENTS {
                let phase0 = phases[index];
                let phase1 = phases[index + 1];
                let frame0 = &frames[index];
                let frame1 = &frames[index + 1];
                let v00 = point_at(frame0, side0, terrain_height(phase0, side0));
                let v01 = point_at(frame0, side1, terrain_height(phase0, side1));
                let v11 = point_at(frame1, side1, terrain_height(phase1, side1));
                let v10 = point_at(frame1, side0, terrain_height(phase1, side0));
                let uv = |point: V3| V2::new(point.x * 0.075, point.z * 0.075);
                scene.push_quad(
                    Some(TEX_GRASS),
                    [255, 255, 255],
                    [v00, v01, v11, v10],
                    [uv(v00), uv(v01), uv(v11), uv(v10)],
                );
            }
        }
    }
    // Central low hill cap closes the inner ring.
    let side = 74.0_f32;
    let center = V3::new(0.0, 9.2, 0.0);
    let center_uv = V2::new(center.x * 0.075, center.z * 0.075);
    for index in 0..SEGMENTS {
        let phase0 = phases[index];
        let phase1 = phases[index + 1];
        let v0 = point_at(&frames[index], side, terrain_height(phase0, side));
        let v1 = point_at(&frames[index + 1], side, terrain_height(phase1, side));
        scene.push_triangle(
            Some(TEX_GRASS),
            [255, 255, 255],
            [
                Vertex {
                    pos: center,
                    uv: center_uv,
                },
                Vertex {
                    pos: v1,
                    uv: V2::new(v1.x * 0.075, v1.z * 0.075),
                },
                Vertex {
                    pos: v0,
                    uv: V2::new(v0.x * 0.075, v0.z * 0.075),
                },
            ],
        );
    }
}

fn add_road(scene: &mut SceneFrame) {
    const SEGMENTS: usize = 96;
    const REPEATS: f32 = 30.0;
    for index in 0..SEGMENTS {
        let phase0 = index as f32 / SEGMENTS as f32;
        let phase1 = (index + 1) as f32 / SEGMENTS as f32;
        let frame0 = path_frame(phase0);
        let frame1 = path_frame(phase1);
        let a = point_at(&frame0, -ROAD_HALF_WIDTH, ROAD_Y);
        let b = point_at(&frame0, ROAD_HALF_WIDTH, ROAD_Y);
        let c = point_at(&frame1, ROAD_HALF_WIDTH, ROAD_Y);
        let d = point_at(&frame1, -ROAD_HALF_WIDTH, ROAD_Y);
        let v0 = index as f32 / SEGMENTS as f32 * REPEATS;
        let v1 = (index + 1) as f32 / SEGMENTS as f32 * REPEATS;
        scene.push_quad(
            Some(TEX_ROAD),
            [255, 255, 255],
            [a, b, c, d],
            [
                V2::new(0.0, v0),
                V2::new(1.0, v0),
                V2::new(1.0, v1),
                V2::new(0.0, v1),
            ],
        );
    }
}

// ---------------------------------------------------------------------------
// Mountains, forest and rocks
// ---------------------------------------------------------------------------

fn add_mountain(
    scene: &mut SceneFrame,
    base: V3,
    radius: f32,
    height: f32,
    sides: usize,
    rotation: f32,
    color: [u8; 3],
    snow: bool,
) {
    let sides = sides.max(3);
    let mid_y = base.y + height * 0.58;
    let mid_radius = radius * 0.46;
    let apex = V3::new(base.x, base.y + height, base.z);
    let snow_color = [238, 244, 250];
    for index in 0..sides {
        let angle0 = rotation + TAU * index as f32 / sides as f32;
        let angle1 = rotation + TAU * (index + 1) as f32 / sides as f32;
        let base0 = V3::new(
            base.x + radius * angle0.cos(),
            base.y,
            base.z + radius * angle0.sin(),
        );
        let base1 = V3::new(
            base.x + radius * angle1.cos(),
            base.y,
            base.z + radius * angle1.sin(),
        );
        let mid0 = V3::new(
            base.x + mid_radius * angle0.cos(),
            mid_y,
            base.z + mid_radius * angle0.sin(),
        );
        let mid1 = V3::new(
            base.x + mid_radius * angle1.cos(),
            mid_y,
            base.z + mid_radius * angle1.sin(),
        );
        let zero = V2::new(0.0, 0.0);
        let make = |position: V3| Vertex {
            pos: position,
            uv: zero,
        };
        scene.push_triangle(None, color, [make(base0), make(mid0), make(mid1)]);
        scene.push_triangle(None, color, [make(base0), make(mid1), make(base1)]);
        let top_color = if snow { snow_color } else { color };
        scene.push_triangle(None, top_color, [make(mid0), make(apex), make(mid1)]);
    }
}

fn add_mountains(scene: &mut SceneFrame) {
    let outer_count = 30;
    for index in 0..outer_count {
        let seed = index as u32;
        let phase = (index as f32 + 0.37) / outer_count as f32;
        let mut side = -(52.0 + hash01(seed * 7 + 1) * 22.0);
        if loop_distance(phase, RIVER_PHASE) < 0.055 {
            side -= 12.0;
        }
        let radius = 13.0 + hash01(seed * 7 + 2) * 10.0;
        let height = 22.0 + hash01(seed * 7 + 3) * 18.0;
        let frame = path_frame(phase);
        let base = point_at(&frame, side, terrain_height(phase, side) - 0.5);
        let snow = height > 28.0;
        let color = if snow {
            [108, 116, 112]
        } else if index % 3 == 0 {
            [82, 112, 88]
        } else {
            [106, 104, 92]
        };
        add_mountain(
            scene,
            base,
            radius,
            height,
            5,
            hash01(seed * 7 + 4) * TAU,
            color,
            snow,
        );
    }
    for index in 0..6 {
        let seed = index as u32;
        let phase = (index as f32 * 0.17 + 0.07).rem_euclid(1.0);
        let side = 52.0 + hash01(seed * 5 + 1) * 16.0;
        let radius = 10.0 + hash01(seed * 5 + 2) * 6.0;
        let height = 11.0 + hash01(seed * 5 + 3) * 9.0;
        let frame = path_frame(phase);
        let base = point_at(&frame, side, terrain_height(phase, side) - 0.3);
        add_mountain(
            scene,
            base,
            radius,
            height,
            5,
            hash01(seed * 5 + 4) * TAU,
            [88, 106, 86],
            false,
        );
    }
}

fn add_pine(scene: &mut SceneFrame, phase: f32, side: f32, height: f32, seed: u32) {
    let frame = path_frame(phase);
    let base = point_at(&frame, side, terrain_height(phase, side));
    let yaw = hash01(seed) * TAU;
    add_cube(
        scene,
        V3::new(base.x, base.y + 0.55, base.z),
        V3::new(0.38, 1.1, 0.38),
        (0.0, yaw, 0.0),
        Some(TEX_WOOD),
        [176, 140, 96],
    );
    let lower_h = height * 0.54;
    let upper_h = height * 0.40;
    let half_width = height * 0.25;
    add_pyramid(
        scene,
        V3::new(base.x, base.y + 0.9 + lower_h * 0.5, base.z),
        half_width,
        lower_h,
        yaw,
        None,
        [40, 108, 58],
    );
    add_pyramid(
        scene,
        V3::new(
            base.x,
            base.y + 0.9 + lower_h * 0.66 + upper_h * 0.5,
            base.z,
        ),
        half_width * 0.70,
        upper_h,
        yaw + 0.5,
        None,
        [50, 124, 66],
    );
}

fn add_forest(scene: &mut SceneFrame) {
    let count = 116u32;
    for index in 0..count {
        let seed = index * 3;
        let phase = (index as f32 + hash01(seed + 1)) / count as f32;
        let inward = hash01(seed + 2) > 0.5;
        let side_mag = 7.2 + hash01(seed + 3) * 16.8;
        let side = if inward { side_mag } else { -side_mag };
        if phase > VILLAGE_START && phase < VILLAGE_END && side.abs() < 18.0 {
            continue;
        }
        if loop_distance(phase, RIVER_PHASE) < 0.032 {
            continue;
        }
        let frame = path_frame(phase);
        let base = point_at(&frame, side, terrain_height(phase, side));
        let height = 3.0 + hash01(seed + 4) * 3.2;
        let width = 1.8 + hash01(seed + 5) * 1.4;
        let tint = 222 + (hash01(seed + 6) * 33.0) as u8;
        add_crossed_tree(scene, base, width, height, TEX_TREE, [tint, 255, tint]);
    }

    let pines = [
        (0.055, -14.0, 5.0),
        (0.13, 16.0, 5.6),
        (0.22, -16.0, 4.8),
        (0.30, 15.0, 5.4),
        (0.355, -15.0, 5.0),
        (0.645, 16.0, 4.8),
        (0.88, -17.0, 5.2),
        (0.935, 15.0, 5.8),
        (0.985, -14.0, 5.1),
    ];
    for (index, (phase, side, height)) in pines.into_iter().enumerate() {
        add_pine(scene, phase, side, height, index as u32 + 7);
    }
}

fn add_rocks(scene: &mut SceneFrame) {
    let spots = [
        (0.045, -8.0, 0.85),
        (0.11, 9.5, 1.0),
        (0.18, -10.0, 0.7),
        (0.27, 11.5, 0.9),
        (0.33, -8.5, 0.65),
        (0.36, 8.0, 0.75),
        (0.64, -11.0, 0.8),
        (0.67, 10.5, 0.7),
        (0.86, -9.0, 0.9),
        (0.92, 12.0, 1.1),
        (0.97, -11.5, 0.8),
    ];
    for (index, (phase, side, radius)) in spots.into_iter().enumerate() {
        let frame = path_frame(phase);
        let y = terrain_height(phase, side) + radius * 0.55;
        add_icosahedron(
            scene,
            point_at(&frame, side, y),
            radius,
            (
                hash01(index as u32 * 3 + 1) * 2.0,
                hash01(index as u32 * 3 + 2) * TAU,
                hash01(index as u32 * 3 + 3) * 2.0,
            ),
            Some(TEX_ROCK),
            [232, 226, 210],
        );
    }
}

// ---------------------------------------------------------------------------
// Village, river and waterfall
// ---------------------------------------------------------------------------

fn add_fence_panel(scene: &mut SceneFrame, phase: f32, side: f32) {
    let frame = path_frame(phase);
    let center = point_at(&frame, side, 0.50);
    let half_width = 1.12;
    let half_height = 0.48;
    let left = center.sub(frame.tangent.scale(half_width));
    let right = center.add(frame.tangent.scale(half_width));
    let down = V3::new(0.0, half_height, 0.0);
    let bottom_left = left.sub(down);
    let bottom_right = right.sub(down);
    let top_right = right.add(down);
    let top_left = left.add(down);
    scene.push_quad_with(
        Some(TEX_FENCE),
        [255, 250, 240],
        [bottom_left, bottom_right, top_right, top_left],
        [
            V2::new(0.0, 1.0),
            V2::new(1.0, 1.0),
            V2::new(1.0, 0.0),
            V2::new(0.0, 0.0),
        ],
        DrawMode::Cutout,
        1.0,
        false,
    );
}

fn add_village(scene: &mut SceneFrame) {
    let phases = [0.405_f32, 0.447, 0.489, 0.531, 0.573];
    let wall_tints = [
        [255, 250, 238],
        [255, 243, 224],
        [240, 248, 255],
        [255, 240, 214],
        [247, 255, 242],
    ];
    for (index, base_phase) in phases.into_iter().enumerate() {
        for (side, row) in [(-11.2_f32, 0usize), (11.2_f32, 1usize)] {
            let seed = (index * 2 + row) as u32;
            let phase = base_phase + if row == 1 { 0.007 } else { 0.0 };
            let frame = path_frame(phase);
            let base = point_at(&frame, side, 0.0);
            let width = 3.7 + hash01(seed * 5 + 1) * 0.6;
            let depth = 3.1 + hash01(seed * 5 + 2) * 0.5;
            let height = 2.5 + hash01(seed * 5 + 3) * 0.5;
            let tint = wall_tints[(index * 2 + row) % wall_tints.len()];
            add_cube(
                scene,
                V3::new(base.x, height * 0.5, base.z),
                V3::new(width, height, depth),
                (0.0, frame.yaw, 0.0),
                Some(TEX_WALL),
                tint,
            );
            let roof_height = 1.25 + hash01(seed * 5 + 4) * 0.35;
            let roof_half = width.max(depth) * 0.5 + 0.42;
            add_pyramid(
                scene,
                V3::new(base.x, height + roof_height * 0.5, base.z),
                roof_half,
                roof_height,
                frame.yaw,
                Some(TEX_ROOF),
                [255, 252, 246],
            );
            // Door on the road-facing wall.
            let toward_road = if side > 0.0 { -1.0 } else { 1.0 };
            let face = base
                .add(frame.right.scale(toward_road * (depth * 0.5 + 0.03)))
                .add(V3::new(0.0, 0.93, 0.0));
            let half_w = 0.44;
            let half_h = 0.88;
            let down = V3::new(0.0, half_h, 0.0);
            let left = face.sub(frame.tangent.scale(half_w));
            let right = face.add(frame.tangent.scale(half_w));
            scene.push_quad_with(
                Some(TEX_WOOD),
                [236, 214, 180],
                [
                    left.sub(down),
                    right.sub(down),
                    right.add(down),
                    left.add(down),
                ],
                [
                    V2::new(0.0, 1.0),
                    V2::new(1.0, 1.0),
                    V2::new(1.0, 0.0),
                    V2::new(0.0, 0.0),
                ],
                DrawMode::Opaque,
                1.0,
                false,
            );
            if (index + row) % 2 == 0 {
                let offset = frame
                    .tangent
                    .scale(-width * 0.24)
                    .add(frame.right.scale(-toward_road * depth * 0.18))
                    .add(V3::new(0.0, height + roof_height * 0.45 + 0.25, 0.0));
                add_cube(
                    scene,
                    base.add(offset),
                    V3::new(0.48, 1.35, 0.48),
                    (0.0, frame.yaw, 0.0),
                    Some(TEX_ROCK),
                    [192, 182, 166],
                );
            }
        }
    }
    // Short wooden fence runs at the village entrance and exit.
    for side in [-4.9_f32, 4.9] {
        for phase in [0.381_f32, 0.386, 0.391, 0.576, 0.581, 0.586, 0.591] {
            add_fence_panel(scene, phase, side);
        }
    }
}

fn add_river_and_waterfall(scene: &mut SceneFrame, time: f32) {
    let frame = path_frame(RIVER_PHASE);
    let local = |side: f32, along: f32, y: f32| {
        frame
            .center
            .add(frame.right.scale(side))
            .add(frame.tangent.scale(along))
            .add(V3::new(0.0, y, 0.0))
    };
    let scroll = time * 0.55;

    // River flows from the pool beside the cliff out through the bridge.
    let s0 = -46.0_f32;
    let s1 = 5.4_f32;
    let half = 3.2_f32;
    let y = 0.046_f32;
    scene.push_quad_with(
        Some(TEX_WATER),
        [236, 248, 255],
        [
            local(s0, -half, y),
            local(s1, -half, y),
            local(s1, half, y),
            local(s0, half, y),
        ],
        [
            V2::new(0.0, s0 * 0.11 - scroll),
            V2::new(0.0, s1 * 0.11 - scroll),
            V2::new(1.0, s1 * 0.11 - scroll),
            V2::new(1.0, s0 * 0.11 - scroll),
        ],
        DrawMode::Blend,
        0.92,
        false,
    );

    // Wider pool under the waterfall, close enough to see from the road.
    let pool_s0 = 5.0_f32;
    let pool_s1 = 15.2_f32;
    let pool_half = 7.4_f32;
    let pool_y = 0.054_f32;
    scene.push_quad_with(
        Some(TEX_WATER),
        [236, 248, 255],
        [
            local(pool_s0, -pool_half, pool_y),
            local(pool_s1, -pool_half, pool_y),
            local(pool_s1, pool_half, pool_y),
            local(pool_s0, pool_half, pool_y),
        ],
        [
            V2::new(0.0, pool_s0 * 0.10 - scroll),
            V2::new(0.0, pool_s1 * 0.10 - scroll),
            V2::new(2.0, pool_s1 * 0.10 - scroll),
            V2::new(2.0, pool_s0 * 0.10 - scroll),
        ],
        DrawMode::Blend,
        0.92,
        false,
    );

    // Bridge railings and posts where the road crosses the river.
    for rail_side in [-4.1_f32, 4.1] {
        for segment in [-1.0_f32, 0.0, 1.0] {
            add_cube(
                scene,
                local(rail_side, segment * 2.55, 0.63),
                V3::new(2.42, 0.50, 0.25),
                (0.0, frame.yaw, 0.0),
                Some(TEX_WOOD),
                [255, 240, 214],
            );
        }
        for post_along in [-3.85_f32, 3.85] {
            add_cube(
                scene,
                local(rail_side, post_along, 0.55),
                V3::new(0.34, 1.05, 0.34),
                (0.0, frame.yaw, 0.0),
                Some(TEX_WOOD),
                [226, 198, 158],
            );
        }
    }

    // Low-poly stacked rock cliff with a waterfall sheet on its road-facing face.
    let cliff_blocks = [
        (18.5_f32, 3.5_f32, 22.0_f32, 7.0_f32, 7.0_f32),
        (18.8, 9.5, 16.0, 5.0, 7.0),
        (19.2, 14.0, 10.5, 4.0, 7.0),
    ];
    for (block_side, center_y, width, height, depth) in cliff_blocks {
        add_cube(
            scene,
            local(block_side, 0.0, center_y),
            V3::new(width, height, depth),
            (0.0, frame.yaw, 0.0),
            Some(TEX_ROCK),
            [224, 216, 198],
        );
    }
    // Top plateau is the top surface of the upper block; a small grass lip
    // and three trees sit on the cliff edge.
    add_cube(
        scene,
        local(19.2, 0.0, 16.08),
        V3::new(10.7, 0.16, 6.6),
        (0.0, frame.yaw, 0.0),
        Some(TEX_GRASS),
        [236, 250, 220],
    );
    for (along, height) in [(-3.5_f32, 3.9_f32), (-0.3, 4.3), (3.2, 3.7)] {
        add_crossed_tree(
            scene,
            local(19.2, along, 16.15),
            2.2,
            height,
            TEX_TREE,
            [236, 255, 236],
        );
    }
    // Boulders at the foot of the cliff.
    for (index, (side, along, radius)) in [
        (14.7_f32, -6.6_f32, 1.05_f32),
        (14.2, 6.9, 0.92),
        (15.1, -5.1, 1.30),
        (15.3, 5.5, 1.15),
        (13.7, 8.1, 0.65),
    ]
    .into_iter()
    .enumerate()
    {
        add_icosahedron(
            scene,
            local(side, along, radius * 0.58),
            radius,
            (
                hash01(index as u32 * 3 + 1) * 1.5,
                hash01(index as u32 * 3 + 2) * TAU,
                hash01(index as u32 * 3 + 3) * 1.5,
            ),
            Some(TEX_ROCK),
            [226, 220, 204],
        );
    }

    // Animated waterfall plane in front of the cliff face.
    let fall_side = 14.86_f32;
    let fall_half = 2.2_f32;
    let fall_bottom = 0.18_f32;
    let fall_top = 15.25_f32;
    let fall_scroll = time * 1.9;
    scene.push_quad_with(
        Some(TEX_WATERFALL),
        [255, 255, 255],
        [
            local(fall_side, -fall_half, fall_bottom),
            local(fall_side, fall_half, fall_bottom),
            local(fall_side, fall_half, fall_top),
            local(fall_side, -fall_half, fall_top),
        ],
        [
            V2::new(0.0, fall_scroll + 4.0),
            V2::new(1.0, fall_scroll + 4.0),
            V2::new(1.0, fall_scroll),
            V2::new(0.0, fall_scroll),
        ],
        DrawMode::Blend,
        0.96,
        true,
    );

    // Foam patches on the pool surface and a soft spray sheet at the base.
    for (index, (along, width, depth)) in [
        (-3.4_f32, 4.6_f32, 2.8_f32),
        (0.0, 5.6, 3.2),
        (3.5, 4.2, 2.6),
    ]
    .into_iter()
    .enumerate()
    {
        let side0 = 11.2_f32 + hash01(index as u32 + 19) * 0.45;
        let side1 = side0 + depth;
        scene.push_quad_with(
            Some(TEX_FOAM),
            [255, 255, 255],
            [
                local(side0, along - width * 0.5, 0.078),
                local(side0, along + width * 0.5, 0.078),
                local(side1, along + width * 0.5, 0.078),
                local(side1, along - width * 0.5, 0.078),
            ],
            [
                V2::new(0.0, 0.0),
                V2::new(1.0, 0.0),
                V2::new(1.0, 1.0),
                V2::new(0.0, 1.0),
            ],
            DrawMode::Blend,
            0.82,
            true,
        );
    }
    let spray_alpha = 0.48 + 0.16 * ((time * 3.4).sin() * 0.5 + 0.5);
    scene.push_quad_with(
        Some(TEX_FOAM),
        [245, 252, 255],
        [
            local(13.6, -3.6, 0.20),
            local(13.6, 3.6, 0.20),
            local(13.6, 3.6, 2.30),
            local(13.6, -3.6, 2.30),
        ],
        [
            V2::new(0.0, 1.0),
            V2::new(1.0, 1.0),
            V2::new(1.0, 0.0),
            V2::new(0.0, 0.0),
        ],
        DrawMode::Blend,
        spray_alpha,
        true,
    );
}

// ---------------------------------------------------------------------------
// Low-poly car and third-person chase camera
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn add_wheel(
    scene: &mut SceneFrame,
    center: V3,
    tangent: V3,
    right: V3,
    outward: f32,
    spin: f32,
    radius: f32,
    width: f32,
) {
    const SIDES: usize = 8;
    let up = V3::new(0.0, 1.0, 0.0);
    let half = width * 0.5;
    let tire = [30, 32, 36];
    let rim = [166, 170, 176];
    let face = center.add(right.scale(outward * half));
    let rim_face = face.add(right.scale(outward * 0.012));
    for index in 0..SIDES {
        let j = (index + 1) % SIDES;
        let a0 = spin + TAU * index as f32 / SIDES as f32;
        let a1 = spin + TAU * j as f32 / SIDES as f32;
        let radial0 = tangent.scale(a0.cos()).add(up.scale(a0.sin()));
        let radial1 = tangent.scale(a1.cos()).add(up.scale(a1.sin()));
        let o0 = face.add(radial0.scale(radius));
        let o1 = face.add(radial1.scale(radius));
        let i0 = center
            .sub(right.scale(outward * half))
            .add(radial0.scale(radius));
        let i1 = center
            .sub(right.scale(outward * half))
            .add(radial1.scale(radius));
        let uv = V2::new(0.0, 0.0);
        let v = |pos: V3| Vertex { pos, uv };
        scene.push_quad_material(
            None,
            tire,
            [o0, o1, i1, i0],
            [uv, uv, uv, uv],
            DrawMode::Opaque,
            1.0,
            false,
            true,
            true,
        );
        scene.push_triangle_material(
            None,
            tire,
            [v(face), v(o0), v(o1)],
            DrawMode::Opaque,
            1.0,
            false,
            true,
            true,
        );
        let r0 = rim_face.add(radial0.scale(radius * 0.46));
        let r1 = rim_face.add(radial1.scale(radius * 0.46));
        scene.push_triangle_material(
            None,
            rim,
            [v(rim_face), v(r0), v(r1)],
            DrawMode::Opaque,
            1.0,
            false,
            true,
            true,
        );
    }
}

fn add_car(scene: &mut SceneFrame, phase: f32, time: f32) {
    let frame = path_frame(phase);
    let base = point_at(&frame, CAR_SIDE, ROAD_Y);
    let tangent = frame.tangent;
    let right = frame.right;
    let yaw = frame.yaw;
    let local = |along: f32, side: f32, y: f32| {
        base.add(tangent.scale(along))
            .add(right.scale(side))
            .add(V3::new(0.0, y, 0.0))
    };
    let bounce = (time * 11.0).sin() * 0.012;
    let body = [232, 86, 42];
    let glass = [40, 62, 78];
    let dark = [56, 58, 62];

    add_cube(
        scene,
        local(0.0, 0.0, 0.72 + bounce),
        V3::new(4.05, 0.52, 1.70),
        (0.0, yaw, 0.0),
        None,
        body,
    );
    add_cube(
        scene,
        local(-0.24, 0.0, 1.16 + bounce),
        V3::new(1.95, 0.52, 1.48),
        (0.0, yaw, 0.0),
        None,
        glass,
    );
    add_cube(
        scene,
        local(-0.24, 0.0, 1.47 + bounce),
        V3::new(2.02, 0.12, 1.54),
        (0.0, yaw, 0.0),
        None,
        body,
    );
    add_cube(
        scene,
        local(2.09, 0.0, 0.52 + bounce),
        V3::new(0.16, 0.18, 1.72),
        (0.0, yaw, 0.0),
        None,
        dark,
    );
    add_cube(
        scene,
        local(-2.09, 0.0, 0.52 + bounce),
        V3::new(0.16, 0.18, 1.72),
        (0.0, yaw, 0.0),
        None,
        dark,
    );
    for side in [-0.58_f32, 0.58] {
        add_cube(
            scene,
            local(2.07, side, 0.78 + bounce),
            V3::new(0.06, 0.14, 0.30),
            (0.0, yaw, 0.0),
            None,
            [255, 236, 160],
        );
        add_cube(
            scene,
            local(-2.07, side, 0.78 + bounce),
            V3::new(0.06, 0.16, 0.34),
            (0.0, yaw, 0.0),
            None,
            [255, 70, 55],
        );
    }
    add_cube(
        scene,
        local(-2.14, 0.0, 0.68 + bounce),
        V3::new(0.04, 0.14, 0.50),
        (0.0, yaw, 0.0),
        None,
        [240, 238, 220],
    );
    let wheel_radius = 0.34_f32;
    let spin = -time * 13.0;
    for (axle, side) in [
        (-1.28_f32, -0.99_f32),
        (-1.28, 0.99),
        (1.24, -0.99),
        (1.24, 0.99),
    ] {
        let wheel = local(axle, side, wheel_radius);
        add_wheel(
            scene,
            wheel,
            tangent,
            right,
            side.signum(),
            spin,
            wheel_radius,
            0.24,
        );
    }
}

fn demo_camera(phase: f32) -> Camera {
    let length = loop_length();
    let camera_phase = phase - 8.4 / length;
    let target_phase = phase + 5.5 / length;
    let camera_frame = path_frame(camera_phase);
    let target_frame = path_frame(target_phase);
    let position = point_at(&camera_frame, CAR_SIDE, 3.45);
    let target = point_at(&target_frame, 0.45, 1.18);
    Camera {
        position,
        target,
        up: V3::new(0.0, 1.0, 0.0),
    }
}

/// Build one complete demo frame for the given elapsed time in seconds.
fn build_demo_frame(elapsed_seconds: f64) -> SceneFrame {
    let phase = ((elapsed_seconds / LOOP_SECONDS as f64).rem_euclid(1.0)) as f32;
    let animation_time = elapsed_seconds.rem_euclid(600.0) as f32;
    let mut scene = SceneFrame::new_with_textures(
        demo_textures(),
        demo_camera(phase),
        [54, 116, 184],
        [190, 224, 236],
    )
    .with_fog([176, 210, 224], 36.0, 185.0);
    add_terrain(&mut scene);
    add_road(&mut scene);
    add_mountains(&mut scene);
    add_forest(&mut scene);
    add_village(&mut scene);
    add_rocks(&mut scene);
    add_river_and_waterfall(&mut scene, animation_time);
    add_car(&mut scene, phase, animation_time);
    scene
}

// ---------------------------------------------------------------------------
// Live runtime: CPU rasterization, 30 FPS upload, adaptive quality
// ---------------------------------------------------------------------------

/// Live state of the hidden continuous 3D tech demo background.
pub struct Scene3dDemo {
    started_at: f64,
    last_render_at: Option<f64>,
    texture: Option<egui::TextureHandle>,
    texture_size: (usize, usize),
    pixels: Vec<u8>,
    depth: Vec<f32>,
    fps: f32,
    frame_ms: f32,
    slow_frames: u8,
    fast_frames: u8,
    hold_frames: u8,
    quality_level: usize,
    render_width: usize,
    render_height: usize,
    threads: usize,
    triangles: usize,
    max_texture: usize,
    texture_count: usize,
    zone: &'static str,
}

impl Scene3dDemo {
    pub fn new(now: f64) -> Self {
        let (render_width, render_height) = test3d::quality_resolution(0);
        Self {
            started_at: now,
            last_render_at: None,
            texture: None,
            texture_size: (0, 0),
            pixels: Vec::new(),
            depth: Vec::new(),
            fps: 0.0,
            frame_ms: 0.0,
            slow_frames: 0,
            fast_frames: 0,
            hold_frames: 2,
            quality_level: 0,
            render_width,
            render_height,
            threads: test3d::render_thread_count(),
            triangles: 0,
            max_texture: 0,
            texture_count: 0,
            zone: zone_key(0.0),
        }
    }

    pub fn fps(&self) -> f32 {
        self.fps
    }

    pub fn frame_ms(&self) -> f32 {
        self.frame_ms
    }

    pub fn triangles(&self) -> usize {
        self.triangles
    }

    pub fn zone_key(&self) -> &'static str {
        self.zone
    }

    fn update_adaptive_quality(&mut self) {
        if self.hold_frames > 0 {
            self.hold_frames -= 1;
            return;
        }
        if let Some(level) = test3d::next_quality_level(
            self.quality_level,
            self.frame_ms,
            &mut self.slow_frames,
            &mut self.fast_frames,
        ) {
            self.quality_level = level;
            let (width, height) = test3d::quality_resolution(level);
            self.render_width = width;
            self.render_height = height;
            self.slow_frames = 0;
            self.fast_frames = 0;
            self.hold_frames = test3d::ADAPT_HOLD_FRAMES;
        }
    }

    pub fn update_texture(
        &mut self,
        ctx: &egui::Context,
        now: f64,
    ) -> Option<&egui::TextureHandle> {
        let due = self
            .last_render_at
            .is_none_or(|last| now - last >= 1.0 / 30.0 - 0.002);
        if due {
            let started = Instant::now();
            let elapsed = (now - self.started_at).max(0.0);
            let phase = ((elapsed / LOOP_SECONDS as f64).rem_euclid(1.0)) as f32;
            let scene = build_demo_frame(elapsed);
            let stats = test3d::render_frame(
                &scene,
                &mut self.pixels,
                &mut self.depth,
                self.render_width,
                self.render_height,
                self.threads,
            );
            debug_assert!(stats.triangles <= MAX_DEMO_TRIANGLES);
            debug_assert!(stats.max_texture <= MAX_DEMO_TEXTURE_SIZE);
            let width = self.render_width;
            let height = self.render_height;
            let image = egui::ColorImage::from_rgba_unmultiplied(
                [width, height],
                &self.pixels[..width * height * 4],
            );
            if self.texture_size == (width, height) && self.texture.is_some() {
                if let Some(texture) = &mut self.texture {
                    texture.set(image, egui::TextureOptions::LINEAR);
                }
            } else {
                self.texture =
                    Some(ctx.load_texture("scene3d_demo", image, egui::TextureOptions::LINEAR));
                self.texture_size = (width, height);
            }
            if let Some(last) = self.last_render_at {
                let dt = (now - last) as f32;
                if dt > 0.001 {
                    let instant = 1.0 / dt;
                    self.fps = if self.fps <= 0.0 {
                        instant
                    } else {
                        self.fps * 0.85 + instant * 0.15
                    };
                }
            }
            self.last_render_at = Some(now);
            let frame_ms = started.elapsed().as_secs_f32() * 1000.0;
            self.frame_ms = if self.frame_ms <= 0.0 {
                frame_ms
            } else {
                self.frame_ms * 0.9 + frame_ms * 0.1
            };
            self.triangles = stats.triangles;
            self.max_texture = stats.max_texture;
            self.texture_count = stats.texture_count;
            self.zone = zone_key(phase);
            self.update_adaptive_quality();
        }
        ctx.request_repaint_after(Duration::from_millis(33));
        self.texture.as_ref()
    }

    pub fn texture_label(&self) -> String {
        if self.max_texture == 0 || self.texture_count == 0 {
            "—".to_owned()
        } else if self.texture_count > 1 {
            format!(
                "{}x{} x{}",
                self.max_texture, self.max_texture, self.texture_count
            )
        } else {
            format!("{}x{}", self.max_texture, self.max_texture)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame_difference(first: &[u8], second: &[u8]) -> usize {
        first
            .chunks_exact(4)
            .zip(second.chunks_exact(4))
            .filter(|(left, right)| left != right)
            .count()
    }

    #[test]
    fn demo_query_stays_hidden_until_complete_prefix() {
        assert_eq!(matching_query(""), None);
        assert_eq!(matching_query("3d"), Some(false));
        assert_eq!(matching_query("3d_"), Some(false));
        assert_eq!(matching_query("3d_de"), Some(false));
        assert_eq!(matching_query("3d_demo"), Some(true));
        assert_eq!(matching_query(" 3D_DEMO "), Some(true));
        assert_eq!(matching_query("3ddemo"), Some(true));
        assert_eq!(matching_query("3d_demo01"), None);
        assert!(is_demo_path(&demo_path()));
        assert!(!is_demo_path(Path::new("3d_demo")));
    }

    #[test]
    fn demo_textures_stay_small_and_are_power_of_two() {
        let textures = demo_textures();
        assert!(!textures.is_empty());
        for texture in textures {
            assert!(texture.size <= MAX_DEMO_TEXTURE_SIZE);
            assert!(texture.size.is_power_of_two());
            assert_eq!(texture.pixels.len(), texture.size * texture.size);
        }
    }

    #[test]
    fn demo_loop_visits_zones_and_stays_within_budget() {
        let start = centerline(0.0);
        let end = centerline(1.0);
        assert!(start.sub(end).length() < 0.002);
        let length = loop_length();
        assert!(length > 500.0 && length < 700.0, "length {length}");
        let mut visited = [false; 3];
        for step in 0..144 {
            let elapsed = LOOP_SECONDS as f64 * step as f64 / 144.0;
            let phase = (elapsed / LOOP_SECONDS as f64).rem_euclid(1.0) as f32;
            let zone = zone_key(phase);
            let index = match zone {
                "Mountain forest" => 0,
                "Village" => 1,
                "River & waterfall" => 2,
                _ => panic!("unknown zone"),
            };
            visited[index] = true;
            let scene = build_demo_frame(elapsed);
            assert!(
                scene.triangles.len() <= MAX_DEMO_TRIANGLES,
                "zone {zone} has {} triangles",
                scene.triangles.len()
            );
            assert!(!scene.triangles.is_empty());
            assert!(scene.textures.len() == demo_textures().len());
            assert!(scene.camera.position.x.is_finite());
            assert!(scene.camera.position.z.is_finite());
        }
        assert_eq!(visited, [true; 3]);
    }

    #[test]
    fn demo_frames_render_and_animation_stays_continuous() {
        let phases = [0.05_f32, 0.50, 0.735, 0.95];
        let mut previous: Option<Vec<u8>> = None;
        let mut pixels = Vec::new();
        let mut depth = Vec::new();
        let mut compare_pixels = Vec::new();
        let mut compare_depth = Vec::new();
        for (index, phase) in phases.into_iter().enumerate() {
            let elapsed = phase as f64 * LOOP_SECONDS as f64 * 2.0;
            let scene = build_demo_frame(elapsed);
            let stats = test3d::render_frame(&scene, &mut pixels, &mut depth, 192, 108, 2);
            assert!(stats.triangles <= MAX_DEMO_TRIANGLES);
            assert!(stats.max_texture <= MAX_DEMO_TEXTURE_SIZE);
            assert!(stats.max_texture > 0);
            assert!(stats.texture_count > 1);
            // Non-trivial frame (not an empty sky).
            let non_sky = pixels
                .chunks_exact(4)
                .filter(|p| u32::from(p[0]) + u32::from(p[1]) + u32::from(p[2]) > 30)
                .count();
            assert!(non_sky > 500, "scene {index} looks empty: {non_sky}");
            if let Some(prev) = &previous {
                assert!(frame_difference(prev, &pixels) > 200);
            }
            // One-thread and two-thread renders must be identical.
            let stats2 =
                test3d::render_frame(&scene, &mut compare_pixels, &mut compare_depth, 192, 108, 1);
            assert_eq!(stats.triangles, stats2.triangles);
            assert_eq!(pixels, compare_pixels);
            previous = Some(pixels.clone());
        }
    }
}
