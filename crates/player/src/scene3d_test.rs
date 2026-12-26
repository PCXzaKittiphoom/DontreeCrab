//! Hidden low-poly 3D background test mode (`3dtest`).
//!
//! The renderer is a small software rasterizer that draws a 960×540 frame
//! into a CPU buffer and uploads it as a linearly filtered egui texture. It
//! avoids shaders and heavy graphics dependencies so the test scenes work
//! with both the `wgpu` and `glow` backends on low-end machines. All meshes
//! are flat-shaded low-poly geometry and every texture is procedural and at
//! most 64×64 pixels (bilinearly filtered so tiny textures stay smooth).

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use eframe::egui;

/// Prefix typed in the song search popup to reveal the hidden 3D tests.
pub const TEST_PREFIX: &str = "3dtest";
const TEST_PATH_PREFIX: &str = ".__dontreecrab_3dtest__";
/// Internal render resolution. The frame is smoothly scaled to the background
/// rect. Debug builds use a smaller buffer so the software rasterizer stays
/// responsive while developing; release builds render at 960×540.
#[cfg(debug_assertions)]
pub const INTERNAL_WIDTH: usize = 480;
#[cfg(debug_assertions)]
pub const INTERNAL_HEIGHT: usize = 270;
#[cfg(not(debug_assertions))]
pub const INTERNAL_WIDTH: usize = 960;
#[cfg(not(debug_assertions))]
pub const INTERNAL_HEIGHT: usize = 540;
/// Hard limits kept by every test scene.
#[allow(dead_code)]
pub const MAX_TRIANGLES: usize = 2000;
#[allow(dead_code)]
pub const MAX_TEXTURE_SIZE: usize = 128;

/// One hidden 3D test scene.
pub struct Test3dInfo {
    pub id: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub triangle_count: usize,
}

pub const TESTS: [Test3dInfo; 16] = [
    Test3dInfo {
        id: "3dtest01",
        title: "Low-poly cube",
        description: "Tiny textured cube, floor grid and perspective camera.",
        triangle_count: 20,
    },
    Test3dInfo {
        id: "3dtest02",
        title: "Flat-shaded icosahedron",
        description: "20 flat-shaded faces with directional lighting.",
        triangle_count: 20,
    },
    Test3dInfo {
        id: "3dtest03",
        title: "Low-poly terrain flyover",
        description: "Height-field terrain with an orbiting low-poly camera.",
        triangle_count: 560,
    },
    Test3dInfo {
        id: "3dtest04",
        title: "Textured low-poly village",
        description: "Ground, three small textured houses and a wooden crate.",
        triangle_count: 92,
    },
    Test3dInfo {
        id: "3dtest05",
        title: "Triangle stress test",
        description: "128 spinning low-poly cubes (1,536 triangles) for FPS testing.",
        triangle_count: 1536,
    },
    Test3dInfo {
        id: "3dtest06",
        title: "Windmill valley",
        description: "Rotating windmill, animated water and cutout trees with light fog.",
        triangle_count: 238,
    },
    Test3dInfo {
        id: "3dtest07",
        title: "Low-poly night city",
        description: "Dark skyline with emissive windows, signs and distance fog.",
        triangle_count: 376,
    },
    Test3dInfo {
        id: "3dtest08",
        title: "Floating island campfire",
        description: "Bobbing island, cutout trees and additive fire sparks.",
        triangle_count: 162,
    },
    Test3dInfo {
        id: "3dtest09",
        title: "Alpha-cutout forest",
        description: "Dense cutout-tree billboards to test alpha and overdraw.",
        triangle_count: 384,
    },
    Test3dInfo {
        id: "3dtest10",
        title: "2,000-triangle asteroid field",
        description: "99 spinning low-poly rocks near the 2,000 triangle budget.",
        triangle_count: 1980,
    },
    Test3dInfo {
        id: "3dtest11",
        title: "Material & shading lab",
        description: "Lit, unlit, textured, tinted and two-sided materials with fog.",
        triangle_count: 226,
    },
    Test3dInfo {
        id: "3dtest12",
        title: "Blend, cutout & fog order",
        description: "Layered transparent panes, cutout trees, additive glow and fog.",
        triangle_count: 106,
    },
    Test3dInfo {
        id: "3dtest13",
        title: "Transform hierarchy arm",
        description: "Articulated arms, non-uniform scale and orbiting satellites.",
        triangle_count: 264,
    },
    Test3dInfo {
        id: "3dtest14",
        title: "Near-plane clip corridor",
        description: "Fly through a tunnel whose large triangles cross the near plane.",
        triangle_count: 340,
    },
    Test3dInfo {
        id: "3dtest15",
        title: "Geometry edge-case torture",
        description: "Degenerate, tiny, huge, off-screen and coplanar triangles.",
        triangle_count: 1366,
    },
    Test3dInfo {
        id: "3dtest16",
        title: "UV & precision stress",
        description: "Negative/large UV tiling, 16–64 px textures, alpha ramp and fog limits.",
        triangle_count: 196,
    },
];

pub fn tests() -> &'static [Test3dInfo] {
    &TESTS
}

pub fn test_path(index: usize) -> PathBuf {
    let id = TESTS.get(index).map(|test| test.id).unwrap_or(TEST_PREFIX);
    PathBuf::from(format!("{TEST_PATH_PREFIX}{id}"))
}

pub fn test_index_from_path(path: &Path) -> Option<usize> {
    let name = path.to_string_lossy();
    let id = name.strip_prefix(TEST_PATH_PREFIX)?;
    TESTS.iter().position(|test| test.id == id)
}

/// Returns `Some(matches)` while the query belongs to the hidden 3dtest
/// easter egg. A partial prefix such as `3dte` returns an empty list so the
/// tests stay hidden until `3dtest` is typed completely.
pub fn matching_tests(query: &str) -> Option<Vec<usize>> {
    let query = query.trim().to_ascii_lowercase();
    if query.is_empty() {
        return None;
    }
    if TEST_PREFIX.starts_with(&query) {
        if query.len() < TEST_PREFIX.len() {
            return Some(Vec::new());
        }
    }
    let rest = query.strip_prefix(TEST_PREFIX)?;
    if !rest.chars().all(|ch| ch.is_ascii_digit()) {
        return Some(Vec::new());
    }
    Some(
        TESTS
            .iter()
            .enumerate()
            .filter(|(_, test)| test.id.starts_with(&query))
            .map(|(index, _)| index)
            .collect(),
    )
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct V2 {
    pub(crate) x: f32,
    pub(crate) y: f32,
}

impl V2 {
    pub(crate) const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct V3 {
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) z: f32,
}

impl V3 {
    pub(crate) const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    pub(crate) fn add(self, other: Self) -> Self {
        Self::new(self.x + other.x, self.y + other.y, self.z + other.z)
    }

    pub(crate) fn sub(self, other: Self) -> Self {
        Self::new(self.x - other.x, self.y - other.y, self.z - other.z)
    }

    pub(crate) fn scale(self, factor: f32) -> Self {
        Self::new(self.x * factor, self.y * factor, self.z * factor)
    }

    pub(crate) fn dot(self, other: Self) -> f32 {
        self.x * other.x + self.y * other.y + self.z * other.z
    }

    pub(crate) fn cross(self, other: Self) -> Self {
        Self::new(
            self.y * other.z - self.z * other.y,
            self.z * other.x - self.x * other.z,
            self.x * other.y - self.y * other.x,
        )
    }

    pub(crate) fn length(self) -> f32 {
        self.dot(self).sqrt()
    }

    pub(crate) fn normalise(self) -> Self {
        let length = self.length();
        if length > 1e-6 {
            self.scale(1.0 / length)
        } else {
            Self::new(0.0, 1.0, 0.0)
        }
    }
}

pub(crate) fn rotate_x(point: V3, angle: f32) -> V3 {
    let (sin, cos) = angle.sin_cos();
    V3::new(
        point.x,
        point.y * cos - point.z * sin,
        point.y * sin + point.z * cos,
    )
}

pub(crate) fn rotate_y(point: V3, angle: f32) -> V3 {
    let (sin, cos) = angle.sin_cos();
    V3::new(
        point.x * cos + point.z * sin,
        point.y,
        -point.x * sin + point.z * cos,
    )
}

pub(crate) fn rotate_z(point: V3, angle: f32) -> V3 {
    let (sin, cos) = angle.sin_cos();
    V3::new(
        point.x * cos - point.y * sin,
        point.x * sin + point.y * cos,
        point.z,
    )
}

fn rotate_euler(point: V3, rotation: (f32, f32, f32)) -> V3 {
    let point = rotate_x(point, rotation.0);
    let point = rotate_y(point, rotation.1);
    rotate_z(point, rotation.2)
}

#[derive(Clone)]
pub(crate) struct Texture {
    pub(crate) size: usize,
    pub(crate) pixels: Vec<[u8; 4]>,
}

impl Texture {
    #[inline]
    fn sample(&self, u: f32, v: f32) -> [u8; 4] {
        // Bilinear filtering keeps the tiny textures smooth instead of
        // showing large pixel blocks when magnified. Procedural textures are
        // powers of two, so wrapping is a bitmask instead of four rem_euclid
        // divisions per pixel.
        let size = self.size.max(1);
        debug_assert!(size.is_power_of_two());
        let mask = size - 1;
        let size_f = size as f32;
        let u = u - u.floor();
        let v = v - v.floor();
        let x = u * size_f - 0.5;
        let y = v * size_f - 0.5;
        let x_floor = x.floor();
        let y_floor = y.floor();
        let x0 = x_floor as i32;
        let y0 = y_floor as i32;
        let tx = x - x_floor;
        let ty = y - y_floor;
        let x0i = (x0 as usize) & mask;
        let x1i = ((x0 + 1) as usize) & mask;
        let y0i = ((y0 as usize) & mask) * size;
        let y1i = (((y0 + 1) as usize) & mask) * size;
        let p00 = self.pixels[y0i + x0i];
        let p10 = self.pixels[y0i + x1i];
        let p01 = self.pixels[y1i + x0i];
        let p11 = self.pixels[y1i + x1i];
        let w00 = (1.0 - tx) * (1.0 - ty);
        let w10 = tx * (1.0 - ty);
        let w01 = (1.0 - tx) * ty;
        let w11 = tx * ty;
        let mut color = [0u8; 4];
        for channel in 0..4 {
            let value = p00[channel] as f32 * w00
                + p10[channel] as f32 * w10
                + p01[channel] as f32 * w01
                + p11[channel] as f32 * w11;
            color[channel] = value.round() as u8;
        }
        color
    }
}

fn rgba(color: [u8; 3]) -> [u8; 4] {
    [color[0], color[1], color[2], 255]
}

fn hash2(x: usize, y: usize) -> u32 {
    let mut value = (x as u32)
        .wrapping_mul(374_761_393)
        .wrapping_add((y as u32).wrapping_mul(668_265_263));
    value = (value ^ (value >> 13)).wrapping_mul(1_274_126_177);
    value ^ (value >> 16)
}

pub(crate) fn checker_texture(
    size: usize,
    first: [u8; 3],
    second: [u8; 3],
    cell: usize,
) -> Texture {
    let mut pixels = Vec::with_capacity(size * size);
    for y in 0..size {
        for x in 0..size {
            let use_first = ((x / cell) + (y / cell)) % 2 == 0;
            pixels.push(rgba(if use_first { first } else { second }));
        }
    }
    Texture { size, pixels }
}

pub(crate) fn grass_texture(size: usize) -> Texture {
    let palette = [
        [54, 126, 58],
        [70, 148, 64],
        [42, 104, 48],
        [92, 162, 72],
        [50, 112, 52],
    ];
    let mut pixels = Vec::with_capacity(size * size);
    for y in 0..size {
        for x in 0..size {
            let hash = hash2(x, y);
            let mut color = palette[(hash as usize) % palette.len()];
            if hash % 37 == 0 {
                color = [126, 118, 88];
            } else if hash % 19 == 0 {
                color = [122, 190, 92];
            }
            pixels.push(rgba(color));
        }
    }
    Texture { size, pixels }
}

pub(crate) fn brick_texture(size: usize) -> Texture {
    let mortar = [198, 190, 174];
    let base = [154, 82, 58];
    let mut pixels = Vec::with_capacity(size * size);
    for y in 0..size {
        for x in 0..size {
            let row = y / 8;
            let offset = if row % 2 == 0 { 0 } else { 8 };
            let is_mortar = y % 8 == 0 || (x + offset) % 16 == 0;
            if is_mortar {
                pixels.push(rgba(mortar));
            } else {
                let shade = 0.86 + (hash2(x, y) % 100) as f32 / 700.0;
                pixels.push(rgba([
                    (base[0] as f32 * shade) as u8,
                    (base[1] as f32 * shade) as u8,
                    (base[2] as f32 * shade) as u8,
                ]));
            }
        }
    }
    Texture { size, pixels }
}

pub(crate) fn roof_texture(size: usize) -> Texture {
    let base = [206, 92, 44];
    let dark = [146, 58, 30];
    let mut pixels = Vec::with_capacity(size * size);
    for y in 0..size {
        for x in 0..size {
            let row = y / 8;
            let offset = if row % 2 == 0 { 0 } else { 4 };
            let seam = y % 8 == 0 || (x + offset) % 8 == 0;
            let color = if seam { dark } else { base };
            let shade = 0.9 + (hash2(x, y) % 60) as f32 / 600.0;
            pixels.push(rgba([
                (color[0] as f32 * shade).min(255.0) as u8,
                (color[1] as f32 * shade).min(255.0) as u8,
                (color[2] as f32 * shade).min(255.0) as u8,
            ]));
        }
    }
    Texture { size, pixels }
}

pub(crate) fn crate_texture(size: usize) -> Texture {
    let wood = [166, 116, 60];
    let wood_light = [196, 146, 78];
    let dark = [92, 58, 28];
    let mut pixels = Vec::with_capacity(size * size);
    for y in 0..size {
        for x in 0..size {
            let border = x < 5 || y < 5 || x + 5 >= size || y + 5 >= size;
            let plank_gap = x % 16 == 0 || y % 16 == 0;
            let diagonal = (x.abs_diff(y) < 2) || (x + y + 2 >= size && x + y < size + 2);
            let color = if border || diagonal {
                wood_light
            } else if plank_gap {
                dark
            } else {
                let shade = 0.88 + (hash2(x, y) % 80) as f32 / 600.0;
                [
                    (wood[0] as f32 * shade) as u8,
                    (wood[1] as f32 * shade) as u8,
                    (wood[2] as f32 * shade) as u8,
                ]
            };
            pixels.push(rgba(color));
        }
    }
    Texture { size, pixels }
}

pub(crate) fn tree_texture(size: usize) -> Texture {
    let size = size.max(8);
    let mut pixels = vec![[44, 108, 52, 0]; size * size];
    let cx = size as f32 * 0.5;
    let trunk_half = (size as f32 / 18.0).max(1.0);
    for y in 0..size {
        for x in 0..size {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let nx = (px - cx) / (size as f32 * 0.5);
            let ny = py / size as f32;
            let trunk = (px - cx).abs() <= trunk_half && ny >= 0.56;
            let tier = |top: f32, bottom: f32, max_width: f32| {
                if ny < top || ny > bottom {
                    false
                } else {
                    let t = (ny - top) / (bottom - top);
                    nx.abs() <= max_width * t
                }
            };
            let canopy = tier(0.04, 0.32, 0.72) || tier(0.20, 0.47, 0.86) || tier(0.36, 0.63, 0.96);
            if trunk {
                let shade = 0.85 + (hash2(x, y) % 60) as f32 / 500.0;
                pixels[y * size + x] = [
                    (94.0 * shade) as u8,
                    (60.0 * shade) as u8,
                    (34.0 * shade) as u8,
                    255,
                ];
            } else if canopy {
                let hash = hash2(x, y);
                let light = 0.78 + (hash % 90) as f32 / 450.0;
                let mut color = [46.0, 126.0, 54.0];
                if hash % 17 == 0 {
                    color = [78.0, 160.0, 72.0];
                } else if hash % 23 == 0 {
                    color = [32.0, 98.0, 44.0];
                }
                pixels[y * size + x] = [
                    (color[0] * light).min(255.0) as u8,
                    (color[1] * light).min(255.0) as u8,
                    (color[2] * light).min(255.0) as u8,
                    255,
                ];
            }
        }
    }
    Texture { size, pixels }
}

pub(crate) fn water_texture(size: usize) -> Texture {
    let mut pixels = Vec::with_capacity(size * size);
    for y in 0..size {
        for x in 0..size {
            let wave = ((x as f32 * 0.34 + y as f32 * 0.52).sin() * 0.5 + 0.5).powi(2);
            let base = [42.0, 98.0, 150.0];
            let foam = [150.0, 212.0, 236.0];
            let mix = wave * 0.42;
            let color = [
                base[0] + (foam[0] - base[0]) * mix,
                base[1] + (foam[1] - base[1]) * mix,
                base[2] + (foam[2] - base[2]) * mix,
            ];
            pixels.push([color[0] as u8, color[1] as u8, color[2] as u8, 182]);
        }
    }
    Texture { size, pixels }
}

pub(crate) fn particle_texture(size: usize) -> Texture {
    let size = size.max(4);
    let center = (size as f32 - 1.0) * 0.5;
    let max_radius = (size as f32 * 0.5).max(1.0);
    let mut pixels = Vec::with_capacity(size * size);
    for y in 0..size {
        for x in 0..size {
            let dx = x as f32 - center;
            let dy = y as f32 - center;
            let radius = (dx * dx + dy * dy).sqrt() / max_radius;
            let alpha = ((1.0 - radius).clamp(0.0, 1.0).powi(2) * 255.0) as u8;
            pixels.push([255, 214, 120, alpha]);
        }
    }
    Texture { size, pixels }
}

pub(crate) fn facade_texture(size: usize) -> Texture {
    let base = [40, 46, 68];
    let mut pixels = Vec::with_capacity(size * size);
    for y in 0..size {
        for x in 0..size {
            let band = if x % 8 == 0 || y % 10 == 0 {
                [28, 32, 50]
            } else {
                let shade = 0.88 + (hash2(x, y) % 90) as f32 / 650.0;
                [
                    (base[0] as f32 * shade) as u8,
                    (base[1] as f32 * shade) as u8,
                    (base[2] as f32 * shade) as u8,
                ]
            };
            pixels.push(rgba(band));
        }
    }
    Texture { size, pixels }
}

pub(crate) fn asteroid_texture(size: usize) -> Texture {
    let palette = [
        [116, 108, 100],
        [142, 130, 118],
        [92, 84, 80],
        [162, 146, 128],
        [128, 110, 102],
    ];
    let mut pixels = Vec::with_capacity(size * size);
    for y in 0..size {
        for x in 0..size {
            let hash = hash2(x, y);
            pixels.push(rgba(palette[(hash as usize) % palette.len()]));
        }
    }
    Texture { size, pixels }
}

/// Vertical alpha bands: 0, 64, 127, 128, 160, 200, 230 and 255. With the
/// cutout threshold at 128, bands 0–127 disappear and 128–255 stay visible.
pub(crate) fn alpha_ramp_texture(size: usize) -> Texture {
    let alphas = [0u8, 64, 127, 128, 160, 200, 230, 255];
    let mut pixels = Vec::with_capacity(size * size);
    for y in 0..size {
        let t = y as f32 / size.saturating_sub(1).max(1) as f32;
        for x in 0..size {
            let band = (x * alphas.len() / size).min(alphas.len() - 1);
            pixels.push([
                (255.0 * (1.0 - t) + 40.0 * t) as u8,
                (120.0 + 110.0 * t) as u8,
                (50.0 + 190.0 * t) as u8,
                alphas[band],
            ]);
        }
    }
    Texture { size, pixels }
}

/// Procedural textures are constant for each test scene, so build them once
/// instead of regenerating every frame.
fn scene_textures(index: usize) -> &'static [Texture] {
    static CACHE: OnceLock<Vec<Vec<Texture>>> = OnceLock::new();
    let all = CACHE.get_or_init(|| {
        vec![
            vec![checker_texture(32, [50, 168, 150], [28, 74, 82], 8)],
            Vec::new(),
            vec![grass_texture(32)],
            vec![
                grass_texture(32),
                brick_texture(32),
                roof_texture(32),
                crate_texture(64),
            ],
            vec![checker_texture(16, [222, 162, 66], [104, 72, 38], 4)],
            vec![
                grass_texture(32),
                water_texture(32),
                brick_texture(32),
                roof_texture(32),
                tree_texture(32),
            ],
            vec![
                checker_texture(32, [24, 36, 54], [16, 24, 38], 4),
                facade_texture(32),
            ],
            vec![grass_texture(32), tree_texture(32), particle_texture(16)],
            vec![grass_texture(32), tree_texture(32)],
            vec![asteroid_texture(16)],
            vec![
                checker_texture(32, [44, 64, 88], [24, 32, 48], 4),
                brick_texture(32),
            ],
            vec![
                checker_texture(32, [40, 58, 54], [24, 32, 36], 4),
                water_texture(32),
                tree_texture(32),
                particle_texture(16),
            ],
            vec![
                checker_texture(32, [46, 56, 76], [26, 32, 48], 4),
                brick_texture(32),
            ],
            vec![
                checker_texture(32, [56, 44, 78], [28, 24, 46], 4),
                brick_texture(32),
            ],
            vec![
                checker_texture(32, [28, 36, 56], [16, 22, 36], 4),
                checker_texture(16, [230, 150, 58], [90, 48, 28], 4),
            ],
            vec![
                checker_texture(32, [38, 62, 66], [22, 34, 42], 4),
                checker_texture(16, [238, 198, 92], [88, 52, 120], 4),
                crate_texture(64),
                alpha_ramp_texture(32),
            ],
        ]
    });
    all.get(index).map(Vec::as_slice).unwrap_or(&[])
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum DrawMode {
    Opaque,
    Cutout,
    Blend,
    Additive,
}

#[derive(Clone, Copy)]
pub(crate) struct Vertex {
    pub(crate) pos: V3,
    pub(crate) uv: V2,
}

#[derive(Clone, Copy)]
pub(crate) struct DrawTriangle {
    vertices: [Vertex; 3],
    texture: Option<usize>,
    color: [u8; 3],
    mode: DrawMode,
    alpha: f32,
    unlit: bool,
    two_sided: bool,
    receives_fog: bool,
}

#[derive(Clone, Copy)]
pub(crate) struct Camera {
    pub(crate) position: V3,
    pub(crate) target: V3,
    pub(crate) up: V3,
}

pub(crate) struct SceneFrame {
    pub(crate) triangles: Vec<DrawTriangle>,
    pub(crate) textures: &'static [Texture],
    pub(crate) camera: Camera,
    pub(crate) sky_top: [u8; 3],
    pub(crate) sky_bottom: [u8; 3],
    pub(crate) fog_color: [u8; 3],
    pub(crate) fog_start: f32,
    pub(crate) fog_end: f32,
}

impl SceneFrame {
    fn new(index: usize, camera: Camera, sky_top: [u8; 3], sky_bottom: [u8; 3]) -> Self {
        Self {
            triangles: Vec::new(),
            textures: scene_textures(index),
            camera,
            sky_top,
            sky_bottom,
            fog_color: [0, 0, 0],
            fog_start: f32::INFINITY,
            fog_end: f32::INFINITY,
        }
    }

    pub(crate) fn new_with_textures(
        textures: &'static [Texture],
        camera: Camera,
        sky_top: [u8; 3],
        sky_bottom: [u8; 3],
    ) -> Self {
        Self {
            triangles: Vec::new(),
            textures,
            camera,
            sky_top,
            sky_bottom,
            fog_color: [0, 0, 0],
            fog_start: f32::INFINITY,
            fog_end: f32::INFINITY,
        }
    }

    pub(crate) fn with_fog(mut self, color: [u8; 3], start: f32, end: f32) -> Self {
        self.fog_color = color;
        self.fog_start = start;
        self.fog_end = end;
        self
    }

    pub(crate) fn push_triangle(
        &mut self,
        texture: Option<usize>,
        color: [u8; 3],
        vertices: [Vertex; 3],
    ) {
        self.push_triangle_material(
            texture,
            color,
            vertices,
            DrawMode::Opaque,
            1.0,
            false,
            false,
            true,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn push_triangle_material(
        &mut self,
        texture: Option<usize>,
        color: [u8; 3],
        vertices: [Vertex; 3],
        mode: DrawMode,
        alpha: f32,
        unlit: bool,
        two_sided: bool,
        receives_fog: bool,
    ) {
        self.triangles.push(DrawTriangle {
            vertices,
            texture,
            color,
            mode,
            alpha,
            unlit,
            two_sided,
            receives_fog,
        });
    }

    pub(crate) fn push_quad(
        &mut self,
        texture: Option<usize>,
        color: [u8; 3],
        positions: [V3; 4],
        uvs: [V2; 4],
    ) {
        self.push_quad_material(
            texture,
            color,
            positions,
            uvs,
            DrawMode::Opaque,
            1.0,
            false,
            false,
            true,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn push_quad_with(
        &mut self,
        texture: Option<usize>,
        color: [u8; 3],
        positions: [V3; 4],
        uvs: [V2; 4],
        mode: DrawMode,
        alpha: f32,
        unlit: bool,
    ) {
        self.push_quad_material(
            texture,
            color,
            positions,
            uvs,
            mode,
            alpha,
            unlit,
            true,
            mode != DrawMode::Additive,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn push_quad_material(
        &mut self,
        texture: Option<usize>,
        color: [u8; 3],
        positions: [V3; 4],
        uvs: [V2; 4],
        mode: DrawMode,
        alpha: f32,
        unlit: bool,
        two_sided: bool,
        receives_fog: bool,
    ) {
        for indices in [[0usize, 1, 2], [0, 2, 3]] {
            let vertices = indices.map(|index| Vertex {
                pos: positions[index],
                uv: uvs[index],
            });
            self.push_triangle_material(
                texture,
                color,
                vertices,
                mode,
                alpha,
                unlit,
                two_sided,
                receives_fog,
            );
        }
    }
}

pub(crate) fn add_cube(
    scene: &mut SceneFrame,
    center: V3,
    size: V3,
    rotation: (f32, f32, f32),
    texture: Option<usize>,
    color: [u8; 3],
) {
    add_cube_material(
        scene,
        center,
        size,
        rotation,
        texture,
        color,
        DrawMode::Opaque,
        1.0,
        false,
        false,
        true,
    );
}

#[allow(clippy::too_many_arguments)]
fn add_cube_material(
    scene: &mut SceneFrame,
    center: V3,
    size: V3,
    rotation: (f32, f32, f32),
    texture: Option<usize>,
    color: [u8; 3],
    mode: DrawMode,
    alpha: f32,
    unlit: bool,
    two_sided: bool,
    receives_fog: bool,
) {
    let hx = size.x * 0.5;
    let hy = size.y * 0.5;
    let hz = size.z * 0.5;
    let transform = |p: V3| rotate_euler(p, rotation).add(center);
    let face_uvs = [
        V2::new(0.0, 1.0),
        V2::new(1.0, 1.0),
        V2::new(1.0, 0.0),
        V2::new(0.0, 0.0),
    ];
    let faces = [
        [
            V3::new(-hx, -hy, hz),
            V3::new(hx, -hy, hz),
            V3::new(hx, hy, hz),
            V3::new(-hx, hy, hz),
        ],
        [
            V3::new(hx, -hy, -hz),
            V3::new(-hx, -hy, -hz),
            V3::new(-hx, hy, -hz),
            V3::new(hx, hy, -hz),
        ],
        [
            V3::new(hx, -hy, hz),
            V3::new(hx, -hy, -hz),
            V3::new(hx, hy, -hz),
            V3::new(hx, hy, hz),
        ],
        [
            V3::new(-hx, -hy, -hz),
            V3::new(-hx, -hy, hz),
            V3::new(-hx, hy, hz),
            V3::new(-hx, hy, -hz),
        ],
        [
            V3::new(-hx, hy, hz),
            V3::new(hx, hy, hz),
            V3::new(hx, hy, -hz),
            V3::new(-hx, hy, -hz),
        ],
        [
            V3::new(-hx, -hy, -hz),
            V3::new(hx, -hy, -hz),
            V3::new(hx, -hy, hz),
            V3::new(-hx, -hy, hz),
        ],
    ];
    for face in faces {
        let positions = face.map(transform);
        scene.push_quad_material(
            texture,
            color,
            positions,
            face_uvs,
            mode,
            alpha,
            unlit,
            two_sided,
            receives_fog,
        );
    }
}

pub(crate) fn add_pyramid(
    scene: &mut SceneFrame,
    center: V3,
    half_width: f32,
    height: f32,
    rotation_y: f32,
    texture: Option<usize>,
    color: [u8; 3],
) {
    let base_y = center.y - height * 0.5;
    let apex = rotate_y(V3::new(0.0, height * 0.5, 0.0), rotation_y).add(center);
    let corners = [
        V3::new(-half_width, 0.0, half_width),
        V3::new(half_width, 0.0, half_width),
        V3::new(half_width, 0.0, -half_width),
        V3::new(-half_width, 0.0, -half_width),
    ]
    .map(|corner| rotate_y(corner, rotation_y).add(V3::new(center.x, base_y, center.z)));
    for index in 0..4 {
        let first = corners[index];
        let second = corners[(index + 1) % 4];
        scene.push_triangle(
            texture,
            color,
            [
                Vertex {
                    pos: first,
                    uv: V2::new(0.0, 1.0),
                },
                Vertex {
                    pos: second,
                    uv: V2::new(1.0, 1.0),
                },
                Vertex {
                    pos: apex,
                    uv: V2::new(0.5, 0.0),
                },
            ],
        );
    }
}

fn add_ground_grid(
    scene: &mut SceneFrame,
    half: f32,
    columns: usize,
    rows: usize,
    height: impl Fn(f32, f32) -> f32,
    texture: Option<usize>,
    uv_scale: f32,
    color: [u8; 3],
) {
    let columns = columns.max(1);
    let rows = rows.max(1);
    for row in 0..rows {
        for column in 0..columns {
            let x0 = -half + 2.0 * half * column as f32 / columns as f32;
            let x1 = -half + 2.0 * half * (column + 1) as f32 / columns as f32;
            let z0 = -half + 2.0 * half * row as f32 / rows as f32;
            let z1 = -half + 2.0 * half * (row + 1) as f32 / rows as f32;
            // Counter-clockwise seen from above so the +Y face survives
            // backface culling; the UV corners and diagonal stay the same.
            let positions = [
                V3::new(x0, height(x0, z0), z0),
                V3::new(x0, height(x0, z1), z1),
                V3::new(x1, height(x1, z1), z1),
                V3::new(x1, height(x1, z0), z0),
            ];
            let uvs = [
                V2::new(x0 * uv_scale, z0 * uv_scale),
                V2::new(x0 * uv_scale, z1 * uv_scale),
                V2::new(x1 * uv_scale, z1 * uv_scale),
                V2::new(x1 * uv_scale, z0 * uv_scale),
            ];
            scene.push_quad(texture, color, positions, uvs);
        }
    }
}

fn scene_cube(time: f32) -> SceneFrame {
    let mut scene = SceneFrame::new(
        0,
        Camera {
            position: V3::new(0.0, 1.5, 5.2),
            target: V3::new(0.0, 0.0, 0.0),
            up: V3::new(0.0, 1.0, 0.0),
        },
        [26, 42, 72],
        [108, 164, 210],
    );
    let texture = 0usize;
    add_ground_grid(
        &mut scene,
        6.0,
        2,
        2,
        |_, _| -1.25,
        Some(texture),
        1.0,
        [255, 255, 255],
    );
    add_cube(
        &mut scene,
        V3::new(0.0, 0.0, 0.0),
        V3::new(2.0, 2.0, 2.0),
        (time * 0.35, time * 0.65, 0.0),
        Some(texture),
        [255, 255, 255],
    );
    scene
}

fn scene_icosahedron(time: f32) -> SceneFrame {
    let mut scene = SceneFrame::new(
        1,
        Camera {
            position: V3::new(0.0, 0.35, 5.8),
            target: V3::new(0.0, 0.0, 0.0),
            up: V3::new(0.0, 1.0, 0.0),
        },
        [20, 18, 40],
        [86, 62, 128],
    );
    let phi = (1.0 + 5.0_f32.sqrt()) * 0.5;
    let vertices = [
        V3::new(-1.0, phi, 0.0),
        V3::new(1.0, phi, 0.0),
        V3::new(-1.0, -phi, 0.0),
        V3::new(1.0, -phi, 0.0),
        V3::new(0.0, -1.0, phi),
        V3::new(0.0, 1.0, phi),
        V3::new(0.0, -1.0, -phi),
        V3::new(0.0, 1.0, -phi),
        V3::new(phi, 0.0, -1.0),
        V3::new(phi, 0.0, 1.0),
        V3::new(-phi, 0.0, -1.0),
        V3::new(-phi, 0.0, 1.0),
    ];
    let indices = [
        [0, 11, 5],
        [0, 5, 1],
        [0, 1, 7],
        [0, 7, 10],
        [0, 10, 11],
        [1, 5, 9],
        [5, 11, 4],
        [11, 10, 2],
        [10, 7, 6],
        [7, 1, 8],
        [3, 9, 4],
        [3, 4, 2],
        [3, 2, 6],
        [3, 6, 8],
        [3, 8, 9],
        [4, 9, 5],
        [2, 4, 11],
        [6, 2, 10],
        [8, 6, 7],
        [9, 8, 1],
    ];
    let palette = [
        [244, 162, 54],
        [86, 202, 186],
        [224, 90, 106],
        [166, 214, 72],
        [130, 150, 244],
        [242, 204, 96],
    ];
    let rotation = (time * 0.42, time * 0.68, 0.0);
    for (face, index) in indices.into_iter().enumerate() {
        let positions = index.map(|i| rotate_euler(vertices[i], rotation).scale(1.15));
        scene.push_triangle(
            None,
            palette[face % palette.len()],
            positions.map(|pos| Vertex {
                pos,
                uv: V2::new(0.0, 0.0),
            }),
        );
    }
    scene
}

fn terrain_height(x: f32, z: f32) -> f32 {
    (x * 0.42).sin() * 0.9
        + (z * 0.36).cos() * 0.75
        + ((x + z) * 0.23).sin() * 0.45
        + ((x - z) * 0.17).cos() * 0.25
}

fn scene_terrain(time: f32) -> SceneFrame {
    let angle = time * 0.22;
    let radius = 16.0;
    let mut scene = SceneFrame::new(
        2,
        Camera {
            position: V3::new(
                angle.sin() * radius,
                7.0 + (time * 0.6).sin() * 0.8,
                angle.cos() * radius,
            ),
            target: V3::new(0.0, 0.2, 0.0),
            up: V3::new(0.0, 1.0, 0.0),
        },
        [38, 78, 132],
        [166, 204, 224],
    );
    let texture = 0usize;
    add_ground_grid(
        &mut scene,
        9.0,
        20,
        14,
        terrain_height,
        Some(texture),
        0.35,
        [255, 255, 255],
    );
    scene
}

fn scene_village(time: f32) -> SceneFrame {
    let angle = time * 0.18;
    let radius = 10.5;
    let mut scene = SceneFrame::new(
        3,
        Camera {
            position: V3::new(
                angle.sin() * radius,
                4.5 + (time * 0.4).sin() * 0.35,
                angle.cos() * radius,
            ),
            target: V3::new(0.0, 0.8, 0.0),
            up: V3::new(0.0, 1.0, 0.0),
        },
        [64, 114, 168],
        [190, 214, 226],
    );
    let grass = 0usize;
    let wall = 1usize;
    let roof = 2usize;
    let crate_tex = 3usize;
    add_ground_grid(
        &mut scene,
        7.0,
        4,
        4,
        |_, _| 0.0,
        Some(grass),
        0.7,
        [255, 255, 255],
    );
    for (x, z, rotation) in [(-3.4, -2.6, 0.2), (2.8, -2.0, -0.3), (0.3, 2.6, 0.5)] {
        add_cube(
            &mut scene,
            V3::new(x, 0.7, z),
            V3::new(1.7, 1.4, 1.5),
            (0.0, rotation, 0.0),
            Some(wall),
            [255, 255, 255],
        );
        add_pyramid(
            &mut scene,
            V3::new(x, 1.95, z),
            1.15,
            1.1,
            rotation,
            Some(roof),
            [255, 255, 255],
        );
    }
    add_cube(
        &mut scene,
        V3::new(0.0, 0.75, 0.0),
        V3::new(1.1, 1.5, 1.1),
        (0.0, time * 0.7, 0.0),
        Some(crate_tex),
        [255, 255, 255],
    );
    scene
}

fn scene_stress(time: f32) -> SceneFrame {
    let angle = time * 0.16;
    let radius = 11.0;
    let mut scene = SceneFrame::new(
        4,
        Camera {
            position: V3::new(
                angle.sin() * radius,
                5.4 + (time * 0.5).sin() * 0.4,
                angle.cos() * radius,
            ),
            target: V3::new(0.0, 2.0, 0.0),
            up: V3::new(0.0, 1.0, 0.0),
        },
        [18, 20, 34],
        [62, 58, 98],
    );
    let texture = 0usize;
    let palette = [
        [255, 200, 90],
        [112, 220, 190],
        [236, 112, 132],
        [164, 226, 104],
        [142, 166, 246],
    ];
    let mut index = 0usize;
    for y in 0..4 {
        for z in 0..4 {
            for x in 0..8 {
                let phase = index as f32 * 0.37;
                let center = V3::new(
                    (x as f32 - 3.5) * 1.05,
                    0.8 + y as f32 * 0.95,
                    (z as f32 - 1.5) * 1.05,
                );
                add_cube(
                    &mut scene,
                    center,
                    V3::new(0.6, 0.6, 0.6),
                    (time * 0.5 + phase, time * 0.7 + phase * 1.3, 0.0),
                    Some(texture),
                    palette[index % palette.len()],
                );
                index += 1;
            }
        }
    }
    scene
}

fn camera_axes(camera: &Camera) -> (V3, V3) {
    let forward = camera.target.sub(camera.position).normalise();
    let right = forward.cross(camera.up).normalise();
    let up = right.cross(forward).normalise();
    (right, up)
}

#[allow(clippy::too_many_arguments)]
fn add_billboard_quad(
    scene: &mut SceneFrame,
    center: V3,
    right: V3,
    up: V3,
    half_width: f32,
    half_height: f32,
    texture: Option<usize>,
    color: [u8; 3],
    mode: DrawMode,
    alpha: f32,
    unlit: bool,
) {
    let right = right.scale(half_width);
    let up = up.scale(half_height);
    let positions = [
        center.sub(right).sub(up),
        center.add(right).sub(up),
        center.add(right).add(up),
        center.sub(right).add(up),
    ];
    let uvs = [
        V2::new(0.0, 1.0),
        V2::new(1.0, 1.0),
        V2::new(1.0, 0.0),
        V2::new(0.0, 0.0),
    ];
    scene.push_quad_with(texture, color, positions, uvs, mode, alpha, unlit);
}

pub(crate) fn add_crossed_tree(
    scene: &mut SceneFrame,
    base: V3,
    width: f32,
    height: f32,
    texture: usize,
    color: [u8; 3],
) {
    let center = V3::new(base.x, base.y + height * 0.5, base.z);
    let up = V3::new(0.0, 1.0, 0.0);
    for right in [V3::new(1.0, 0.0, 0.0), V3::new(0.0, 0.0, 1.0)] {
        add_billboard_quad(
            scene,
            center,
            right,
            up,
            width * 0.5,
            height * 0.5,
            Some(texture),
            color,
            DrawMode::Cutout,
            1.0,
            false,
        );
    }
}

pub(crate) fn add_icosahedron(
    scene: &mut SceneFrame,
    center: V3,
    radius: f32,
    rotation: (f32, f32, f32),
    texture: Option<usize>,
    color: [u8; 3],
) {
    let phi = (1.0 + 5.0_f32.sqrt()) * 0.5;
    let vertices = [
        V3::new(-1.0, phi, 0.0),
        V3::new(1.0, phi, 0.0),
        V3::new(-1.0, -phi, 0.0),
        V3::new(1.0, -phi, 0.0),
        V3::new(0.0, -1.0, phi),
        V3::new(0.0, 1.0, phi),
        V3::new(0.0, -1.0, -phi),
        V3::new(0.0, 1.0, -phi),
        V3::new(phi, 0.0, -1.0),
        V3::new(phi, 0.0, 1.0),
        V3::new(-phi, 0.0, -1.0),
        V3::new(-phi, 0.0, 1.0),
    ];
    let indices = [
        [0, 11, 5],
        [0, 5, 1],
        [0, 1, 7],
        [0, 7, 10],
        [0, 10, 11],
        [1, 5, 9],
        [5, 11, 4],
        [11, 10, 2],
        [10, 7, 6],
        [7, 1, 8],
        [3, 9, 4],
        [3, 4, 2],
        [3, 2, 6],
        [3, 6, 8],
        [3, 8, 9],
        [4, 9, 5],
        [2, 4, 11],
        [6, 2, 10],
        [8, 6, 7],
        [9, 8, 1],
    ];
    for index in indices {
        let vertices = index.map(|i| {
            let local = vertices[i];
            let pos = rotate_euler(local.scale(radius), rotation).add(center);
            let uv = V2::new(local.x / (2.0 * phi) + 0.5, local.z / (2.0 * phi) + 0.5);
            Vertex { pos, uv }
        });
        scene.push_triangle(texture, color, vertices);
    }
}

fn scene_windmill(time: f32) -> SceneFrame {
    let angle = time * 0.18;
    let radius = 13.5;
    let mut scene = SceneFrame::new(
        5,
        Camera {
            position: V3::new(
                angle.sin() * radius,
                5.5 + (time * 0.35).sin() * 0.3,
                angle.cos() * radius,
            ),
            target: V3::new(0.0, 1.2, 0.0),
            up: V3::new(0.0, 1.0, 0.0),
        },
        [62, 116, 164],
        [176, 206, 218],
    )
    .with_fog([170, 198, 210], 9.0, 28.0);
    let grass = 0usize;
    let water = 1usize;
    let brick = 2usize;
    let roof = 3usize;
    let tree = 4usize;
    let height = |x: f32, z: f32| ((x * 0.3).sin() * 0.25 + (z * 0.28).cos() * 0.2 - 0.2).max(0.0);
    add_ground_grid(
        &mut scene,
        8.0,
        8,
        8,
        height,
        Some(grass),
        0.35,
        [255, 255, 255],
    );
    let scroll = time * 0.08;
    scene.push_quad_with(
        Some(water),
        [255, 255, 255],
        [
            V3::new(-3.8, 0.28, 1.7),
            V3::new(3.8, 0.28, 1.7),
            V3::new(3.8, 0.28, 5.6),
            V3::new(-3.8, 0.28, 5.6),
        ],
        [
            V2::new(scroll, 0.0),
            V2::new(scroll + 2.0, 0.0),
            V2::new(scroll + 2.0, 1.4),
            V2::new(scroll, 1.4),
        ],
        DrawMode::Blend,
        0.9,
        false,
    );
    let wx = -0.8;
    let wz = 0.2;
    add_cube(
        &mut scene,
        V3::new(wx, 1.3, wz),
        V3::new(1.8, 2.6, 1.8),
        (0.0, 0.0, 0.0),
        Some(brick),
        [255, 255, 255],
    );
    add_pyramid(
        &mut scene,
        V3::new(wx, 3.25, wz),
        1.2,
        1.3,
        0.0,
        Some(roof),
        [255, 255, 255],
    );
    let hub = V3::new(wx, 2.1, wz + 0.98);
    add_cube(
        &mut scene,
        hub,
        V3::new(0.36, 0.36, 0.18),
        (0.0, 0.0, 0.0),
        Some(brick),
        [255, 255, 255],
    );
    let blade_angle = time * 1.2;
    for index in 0..4 {
        let blade = blade_angle + index as f32 * std::f32::consts::TAU / 4.0;
        let offset = rotate_z(V3::new(0.0, 0.85, 0.0), blade);
        add_cube(
            &mut scene,
            hub.add(offset),
            V3::new(0.24, 1.6, 0.12),
            (0.0, 0.0, blade),
            Some(brick),
            [240, 240, 230],
        );
    }
    let tree_positions = [
        (-4.8, -2.0),
        (4.6, -3.2),
        (-3.4, -4.8),
        (3.2, -5.0),
        (-5.5, 0.6),
        (5.4, -0.2),
        (-6.0, -4.8),
        (5.8, -4.6),
    ];
    for (index, (x, z)) in tree_positions.into_iter().enumerate() {
        let y = height(x, z);
        let tree_height = 2.2 + (index % 3) as f32 * 0.25;
        add_crossed_tree(
            &mut scene,
            V3::new(x, y, z),
            1.3,
            tree_height,
            tree,
            [240, 255, 240],
        );
    }
    scene
}

fn scene_city(time: f32) -> SceneFrame {
    let angle = time * 0.16;
    let radius = 16.0;
    let mut scene = SceneFrame::new(
        6,
        Camera {
            position: V3::new(angle.sin() * radius, 8.0, angle.cos() * radius),
            target: V3::new(0.0, 2.5, 0.0),
            up: V3::new(0.0, 1.0, 0.0),
        },
        [8, 10, 26],
        [36, 28, 68],
    )
    .with_fog([24, 20, 52], 12.0, 30.0);
    let ground = 0usize;
    let facade = 1usize;
    add_ground_grid(
        &mut scene,
        9.0,
        4,
        4,
        |_, _| 0.0,
        Some(ground),
        0.8,
        [255, 255, 255],
    );
    let window_colors = [
        [255, 214, 120],
        [255, 170, 90],
        [130, 220, 255],
        [255, 120, 190],
        [190, 255, 150],
    ];
    for index in 0..12 {
        let (cx, cz, height, width, depth, tint) = if index == 0 {
            (0.0, 0.0, 7.0, 2.6, 2.4, [210, 220, 255])
        } else {
            let ring_angle = (index - 1) as f32 / 11.0 * std::f32::consts::TAU + 0.3;
            let ring_radius = 4.3 + ((index * 7) % 4) as f32 * 0.5;
            let height = 3.0 + ((index * 5) % 4) as f32 * 0.7;
            let width = 1.6 + ((index * 3) % 3) as f32 * 0.35;
            let depth = 1.5 + ((index * 2) % 3) as f32 * 0.3;
            let tint_value = 180 + ((index * 11) % 50) as u8;
            (
                ring_angle.cos() * ring_radius,
                ring_angle.sin() * ring_radius,
                height,
                width,
                depth,
                [tint_value, tint_value, 235],
            )
        };
        add_cube(
            &mut scene,
            V3::new(cx, height * 0.5, cz),
            V3::new(width, height, depth),
            (0.0, 0.0, 0.0),
            Some(facade),
            tint,
        );
        for (level_index, level) in [0.36_f32, 0.68].into_iter().enumerate() {
            let y = height * level;
            let color = window_colors[(index + level_index) % window_colors.len()];
            let half_width = width * 0.22;
            let half_height = height * 0.12;
            let right = V3::new(1.0, 0.0, 0.0);
            let side = V3::new(0.0, 0.0, 1.0);
            let up = V3::new(0.0, 1.0, 0.0);
            add_billboard_quad(
                &mut scene,
                V3::new(cx, y, cz + depth * 0.5 + 0.02),
                right,
                up,
                half_width,
                half_height,
                None,
                color,
                DrawMode::Opaque,
                1.0,
                true,
            );
            add_billboard_quad(
                &mut scene,
                V3::new(cx, y, cz - depth * 0.5 - 0.02),
                right,
                up,
                half_width,
                half_height,
                None,
                color,
                DrawMode::Opaque,
                1.0,
                true,
            );
            add_billboard_quad(
                &mut scene,
                V3::new(cx + width * 0.5 + 0.02, y, cz),
                side,
                up,
                half_width,
                half_height,
                None,
                color,
                DrawMode::Opaque,
                1.0,
                true,
            );
            add_billboard_quad(
                &mut scene,
                V3::new(cx - width * 0.5 - 0.02, y, cz),
                side,
                up,
                half_width,
                half_height,
                None,
                color,
                DrawMode::Opaque,
                1.0,
                true,
            );
        }
    }
    let up = V3::new(0.0, 1.0, 0.0);
    let signs = [
        (
            V3::new(0.0, 5.7, 1.24),
            V3::new(1.0, 0.0, 0.0),
            [255, 64, 188],
        ),
        (
            V3::new(0.0, 5.7, -1.24),
            V3::new(1.0, 0.0, 0.0),
            [64, 238, 255],
        ),
        (
            V3::new(1.34, 4.8, 0.0),
            V3::new(0.0, 0.0, 1.0),
            [64, 238, 255],
        ),
        (
            V3::new(-1.34, 4.8, 0.0),
            V3::new(0.0, 0.0, 1.0),
            [255, 64, 188],
        ),
    ];
    for (center, right, color) in signs {
        add_billboard_quad(
            &mut scene,
            center,
            right,
            up,
            0.9,
            0.28,
            None,
            color,
            DrawMode::Opaque,
            1.0,
            true,
        );
    }
    scene
}

fn scene_island(time: f32) -> SceneFrame {
    let angle = time * 0.2;
    let radius = 11.5;
    let bob = (time * 0.8).sin() * 0.28;
    let mut scene = SceneFrame::new(
        7,
        Camera {
            position: V3::new(
                angle.sin() * radius,
                5.2 + (time * 0.4).sin() * 0.25,
                angle.cos() * radius,
            ),
            target: V3::new(0.0, 0.3, 0.0),
            up: V3::new(0.0, 1.0, 0.0),
        },
        [20, 16, 48],
        [98, 60, 114],
    )
    .with_fog([88, 64, 112], 9.0, 26.0);
    let grass = 0usize;
    let tree = 1usize;
    let particle = 2usize;
    let height =
        |x: f32, z: f32| bob + ((x * 0.8).sin() * 0.22 + (z * 0.7).cos() * 0.18 - 0.18).max(0.0);
    add_ground_grid(
        &mut scene,
        3.2,
        6,
        6,
        height,
        Some(grass),
        0.6,
        [255, 255, 255],
    );
    let tip = V3::new(0.0, bob - 2.4, 0.0);
    for index in 0..8 {
        let angle0 = index as f32 / 8.0 * std::f32::consts::TAU;
        let angle1 = (index + 1) as f32 / 8.0 * std::f32::consts::TAU;
        let first = V3::new(angle0.cos() * 3.0, bob - 0.05, angle0.sin() * 3.0);
        let second = V3::new(angle1.cos() * 3.0, bob - 0.05, angle1.sin() * 3.0);
        scene.push_triangle(
            None,
            [112, 98, 88],
            [
                Vertex {
                    pos: first,
                    uv: V2::new(0.0, 0.0),
                },
                Vertex {
                    pos: second,
                    uv: V2::new(1.0, 0.0),
                },
                Vertex {
                    pos: tip,
                    uv: V2::new(0.5, 1.0),
                },
            ],
        );
    }
    for (index, (x, z)) in [(-1.8, -1.0), (1.7, -1.5), (0.8, 1.8)]
        .into_iter()
        .enumerate()
    {
        let y = height(x, z);
        add_crossed_tree(
            &mut scene,
            V3::new(x, y, z),
            1.15,
            2.0 + index as f32 * 0.2,
            tree,
            [240, 255, 240],
        );
    }
    let log_center = V3::new(0.1, bob + 0.16, 0.2);
    for rotation in [0.6_f32, -0.6] {
        add_cube(
            &mut scene,
            log_center,
            V3::new(0.9, 0.16, 0.16),
            (0.0, rotation, 0.0),
            None,
            [128, 78, 40],
        );
    }
    let (camera_right, camera_up) = camera_axes(&scene.camera);
    let flame_center = V3::new(0.1, bob + 0.55, 0.2);
    for (offset, scale) in [(0.30_f32, 0.28_f32), (0.62, 0.20), (0.90, 0.14)] {
        add_billboard_quad(
            &mut scene,
            V3::new(flame_center.x, bob + offset, flame_center.z),
            camera_right,
            camera_up,
            scale,
            scale * 1.25,
            Some(particle),
            [255, 196, 90],
            DrawMode::Additive,
            0.8,
            true,
        );
    }
    for index in 0..20 {
        let phase = index as f32 / 20.0;
        let lifetime = (time * 0.55 + phase).rem_euclid(1.0);
        let spread = 0.25 * (0.4 + lifetime);
        let hash_x = (hash2(index, 3) % 100) as f32 / 100.0 - 0.5;
        let hash_z = (hash2(index, 17) % 100) as f32 / 100.0 - 0.5;
        let position = V3::new(
            0.1 + hash_x * spread,
            bob + 0.55 + lifetime * 2.0,
            0.2 + hash_z * spread,
        );
        let size = 0.11 * (1.0 - lifetime * 0.5);
        add_billboard_quad(
            &mut scene,
            position,
            camera_right,
            camera_up,
            size,
            size,
            Some(particle),
            [255, 210, 120],
            DrawMode::Additive,
            (1.0 - lifetime) * 0.85,
            true,
        );
    }
    scene
}

fn scene_forest(time: f32) -> SceneFrame {
    let angle = time * 0.15;
    let radius = 12.0;
    let mut scene = SceneFrame::new(
        8,
        Camera {
            position: V3::new(
                angle.sin() * radius,
                5.0 + (time * 0.35).sin() * 0.25,
                angle.cos() * radius,
            ),
            target: V3::new(0.0, 1.1, 0.0),
            up: V3::new(0.0, 1.0, 0.0),
        },
        [70, 118, 138],
        [190, 210, 196],
    )
    .with_fog([150, 184, 172], 8.0, 24.0);
    let grass = 0usize;
    let tree = 1usize;
    let height =
        |x: f32, z: f32| ((x * 0.33).sin() * 0.35 + (z * 0.31).cos() * 0.28 - 0.25).max(0.0);
    add_ground_grid(
        &mut scene,
        8.0,
        8,
        8,
        height,
        Some(grass),
        0.35,
        [255, 255, 255],
    );
    for grid_z in 0..8 {
        for grid_x in 0..8 {
            let hash_x = hash2(grid_x + 3, grid_z + 7);
            let hash_z = hash2(grid_x + 11, grid_z + 17);
            let jitter_x = (hash_x % 100) as f32 / 100.0;
            let jitter_z = (hash_z % 100) as f32 / 100.0;
            let x = -7.0 + (grid_x as f32 + jitter_x) * 14.0 / 8.0;
            let z = -7.0 + (grid_z as f32 + jitter_z) * 14.0 / 8.0;
            let y = height(x, z);
            let tree_height = 2.3 + ((hash_x / 97) % 3) as f32 * 0.35;
            let tint_value = 200 + (hash_z % 55) as u8;
            add_crossed_tree(
                &mut scene,
                V3::new(x, y, z),
                1.5,
                tree_height,
                tree,
                [tint_value, tint_value, tint_value],
            );
        }
    }
    scene
}

fn scene_asteroid(time: f32) -> SceneFrame {
    let angle = time * 0.14;
    let radius = 14.0;
    let mut scene = SceneFrame::new(
        9,
        Camera {
            position: V3::new(
                angle.sin() * radius,
                5.6 + (time * 0.35).sin() * 0.5,
                angle.cos() * radius,
            ),
            target: V3::new(0.0, 1.5, 0.0),
            up: V3::new(0.0, 1.0, 0.0),
        },
        [8, 10, 22],
        [38, 34, 62],
    )
    .with_fog([26, 24, 48], 10.0, 30.0);
    let texture = 0usize;
    let palette = [
        [230, 220, 205],
        [200, 188, 174],
        [180, 166, 154],
        [214, 198, 178],
    ];
    for index in 0..99 {
        let hash_angle = hash2(index, 5) % 1000;
        let hash_radius = hash2(index, 13) % 1000;
        let hash_y = hash2(index, 29) % 1000;
        let theta = hash_angle as f32 / 1000.0 * std::f32::consts::TAU;
        let ring = 1.2 + hash_radius as f32 / 1000.0 * 5.2;
        let y = 0.2 + hash_y as f32 / 1000.0 * 4.4;
        let center = V3::new(theta.cos() * ring, y, theta.sin() * ring);
        let size = 0.20 + (hash_angle as f32 / 1000.0) * 0.48;
        let speed = 0.25 + (hash_radius as f32 / 1000.0) * 0.5;
        let phase = (hash_y as f32 / 1000.0) * std::f32::consts::TAU;
        add_icosahedron(
            &mut scene,
            center,
            size,
            (time * speed + phase, time * speed * 0.7 + phase, 0.0),
            Some(texture),
            palette[index % palette.len()],
        );
    }
    scene
}

fn scene_material_lab(time: f32) -> SceneFrame {
    let angle = time * 0.18;
    let radius = 11.5;
    let mut scene = SceneFrame::new(
        10,
        Camera {
            position: V3::new(
                angle.sin() * radius,
                4.2 + (time * 0.4).sin() * 0.25,
                angle.cos() * radius,
            ),
            target: V3::new(0.0, 1.2, 0.0),
            up: V3::new(0.0, 1.0, 0.0),
        },
        [34, 50, 84],
        [126, 158, 182],
    )
    .with_fog([120, 145, 170], 9.0, 22.0);
    let ground = 0usize;
    let brick = 1usize;
    add_ground_grid(
        &mut scene,
        7.0,
        4,
        4,
        |_, _| 0.0,
        Some(ground),
        0.55,
        [255, 255, 255],
    );
    let palette = [
        [255, 255, 255],
        [242, 146, 66],
        [92, 232, 255],
        [168, 238, 176],
        [255, 220, 120],
        [255, 206, 140],
    ];
    for index in 0..6 {
        let phase = index as f32 / 6.0 * std::f32::consts::TAU + 0.3;
        let cx = phase.cos() * 3.2;
        let cz = phase.sin() * 3.2;
        add_cube(
            &mut scene,
            V3::new(cx, 0.18, cz),
            V3::new(1.15, 0.36, 1.15),
            (0.0, 0.0, 0.0),
            None,
            [92, 98, 112],
        );
        let spin = time * 0.45 + index as f32 * 0.7;
        let center = V3::new(cx, 0.98, cz);
        let size = V3::new(1.05, 1.15, 1.05);
        let rotation = (0.0, spin, 0.12 * spin.sin());
        match index {
            0 => add_cube_material(
                &mut scene,
                center,
                size,
                rotation,
                Some(brick),
                palette[0],
                DrawMode::Opaque,
                1.0,
                false,
                false,
                true,
            ),
            1 => add_cube_material(
                &mut scene,
                center,
                size,
                rotation,
                None,
                palette[1],
                DrawMode::Opaque,
                1.0,
                false,
                false,
                true,
            ),
            2 => add_cube_material(
                &mut scene,
                center,
                size,
                rotation,
                None,
                palette[2],
                DrawMode::Opaque,
                1.0,
                true,
                false,
                false,
            ),
            3 => add_cube_material(
                &mut scene,
                center,
                size,
                rotation,
                Some(brick),
                palette[3],
                DrawMode::Opaque,
                1.0,
                false,
                false,
                true,
            ),
            4 => add_cube_material(
                &mut scene,
                center,
                size,
                rotation,
                None,
                palette[4],
                DrawMode::Opaque,
                1.0,
                false,
                false,
                false,
            ),
            _ => add_cube_material(
                &mut scene,
                center,
                size,
                rotation,
                Some(brick),
                palette[5],
                DrawMode::Opaque,
                1.0,
                false,
                false,
                true,
            ),
        }
    }
    // Two-sided lit panel in the centre, rotating to show both sides.
    let panel_angle = time * 0.5;
    let right = V3::new(panel_angle.cos(), 0.0, panel_angle.sin());
    add_billboard_quad(
        &mut scene,
        V3::new(0.0, 2.6, 0.0),
        right,
        V3::new(0.0, 1.0, 0.0),
        1.25,
        1.7,
        Some(brick),
        [225, 245, 255],
        DrawMode::Opaque,
        1.0,
        false,
    );
    // Far pillars make the distance-fog gradient visible.
    for index in 0..4 {
        let phase = index as f32 * std::f32::consts::TAU / 4.0 + 0.8;
        add_cube(
            &mut scene,
            V3::new(phase.cos() * 9.0, 1.7, phase.sin() * 9.0),
            V3::new(1.1, 3.4, 1.1),
            (0.0, -phase, 0.0),
            Some(brick),
            [190, 220, 255],
        );
    }
    scene
}

fn scene_blending(time: f32) -> SceneFrame {
    let angle = time * 0.16;
    let radius = 11.0;
    let mut scene = SceneFrame::new(
        11,
        Camera {
            position: V3::new(
                angle.sin() * radius,
                4.6 + (time * 0.4).sin() * 0.25,
                angle.cos() * radius,
            ),
            target: V3::new(0.0, 1.5, 0.0),
            up: V3::new(0.0, 1.0, 0.0),
        },
        [30, 34, 64],
        [112, 98, 144],
    )
    .with_fog([120, 120, 160], 8.0, 22.0);
    let ground = 0usize;
    let water = 1usize;
    let tree = 2usize;
    let particle = 3usize;
    add_ground_grid(
        &mut scene,
        7.0,
        4,
        4,
        |_, _| 0.0,
        Some(ground),
        0.5,
        [255, 255, 255],
    );
    // Four overlapping translucent panes at different depths, sorted far to
    // near after the opaque pass.
    let pane_tints = [
        [210, 230, 255],
        [255, 220, 230],
        [220, 255, 230],
        [255, 240, 210],
    ];
    for (index, z) in [3.2_f32, 1.1, -1.0, -3.1].into_iter().enumerate() {
        add_billboard_quad(
            &mut scene,
            V3::new(0.0, 1.85, z),
            V3::new(1.0, 0.0, 0.0),
            V3::new(0.0, 1.0, 0.0),
            2.5,
            1.55,
            Some(water),
            pane_tints[index],
            DrawMode::Blend,
            0.55,
            false,
        );
    }
    // Opaque blocks in front of and behind the panes.
    add_cube(
        &mut scene,
        V3::new(-2.6, 0.65, 1.6),
        V3::new(0.9, 1.3, 0.9),
        (0.0, 0.3, 0.0),
        None,
        [230, 130, 70],
    );
    add_cube(
        &mut scene,
        V3::new(2.7, 0.55, 0.2),
        V3::new(0.9, 1.1, 0.9),
        (0.0, -0.2, 0.0),
        None,
        [80, 180, 230],
    );
    add_cube(
        &mut scene,
        V3::new(1.0, 0.6, -2.0),
        V3::new(0.9, 1.2, 0.9),
        (0.0, 0.6, 0.0),
        None,
        [180, 220, 120],
    );
    // Cutout trees in front and behind the panes.
    let tree_positions = [
        (-4.2, 1.2),
        (4.4, 1.4),
        (-4.6, -1.8),
        (4.2, -2.4),
        (-1.8, -3.4),
        (2.0, -3.8),
    ];
    for (index, (x, z)) in tree_positions.into_iter().enumerate() {
        add_crossed_tree(
            &mut scene,
            V3::new(x, 0.0, z),
            1.35,
            2.5 + index as f32 * 0.2,
            tree,
            [245, 255, 245],
        );
    }
    // Additive glows ignore fog and depth-write, sorted with the panes.
    let (camera_right, camera_up) = camera_axes(&scene.camera);
    for (x, y, z, size) in [
        (0.0_f32, 1.6_f32, 0.0_f32, 0.7_f32),
        (0.0, 2.2, 0.0, 0.45),
        (1.8, 1.4, -0.5, 0.35),
    ] {
        add_billboard_quad(
            &mut scene,
            V3::new(x, y, z),
            camera_right,
            camera_up,
            size,
            size * 1.2,
            Some(particle),
            [255, 190, 90],
            DrawMode::Additive,
            0.8,
            true,
        );
    }
    scene
}

fn scene_hierarchy(time: f32) -> SceneFrame {
    let angle = time * 0.16;
    let radius = 9.2;
    let mut scene = SceneFrame::new(
        12,
        Camera {
            position: V3::new(
                angle.sin() * radius,
                4.6 + (time * 0.35).sin() * 0.25,
                angle.cos() * radius,
            ),
            target: V3::new(0.0, 1.7, 0.0),
            up: V3::new(0.0, 1.0, 0.0),
        },
        [42, 56, 88],
        [132, 158, 184],
    )
    .with_fog([75, 95, 130], 10.0, 24.0);
    let ground = 0usize;
    let brick = 1usize;
    add_ground_grid(
        &mut scene,
        8.0,
        4,
        4,
        |_, _| 0.0,
        Some(ground),
        0.5,
        [255, 255, 255],
    );
    add_cube(
        &mut scene,
        V3::new(0.0, 0.3, 0.0),
        V3::new(3.2, 0.6, 3.2),
        (0.0, 0.0, 0.0),
        Some(brick),
        [160, 170, 190],
    );
    add_cube(
        &mut scene,
        V3::new(0.0, 1.6, 0.0),
        V3::new(0.9, 2.0, 0.9),
        (0.0, 0.0, 0.0),
        Some(brick),
        [200, 210, 230],
    );
    add_icosahedron(
        &mut scene,
        V3::new(0.0, 3.0, 0.0),
        0.55,
        (0.0, time * 0.5, 0.0),
        None,
        [245, 200, 80],
    );
    for side in [1.0_f32, -1.0] {
        let shoulder = V3::new(0.55 * side, 2.25, 0.0);
        add_icosahedron(
            &mut scene,
            shoulder,
            0.32,
            (0.0, time * 0.4, 0.0),
            None,
            [210, 220, 235],
        );
        let offset = if side > 0.0 { 0.0 } else { 1.2 };
        let theta1 = 0.55 + (time * 0.8 + offset).sin() * 0.38;
        let dir1 = V3::new(theta1.cos() * side, theta1.sin(), 0.0);
        let angle1 = if side > 0.0 {
            theta1
        } else {
            std::f32::consts::PI - theta1
        };
        let len1 = 1.55;
        add_cube(
            &mut scene,
            shoulder.add(dir1.scale(len1 * 0.5)),
            V3::new(len1, 0.38, 0.48),
            (0.0, 0.0, angle1),
            Some(brick),
            [255, 255, 255],
        );
        let end1 = shoulder.add(dir1.scale(len1));
        add_icosahedron(
            &mut scene,
            end1,
            0.28,
            (0.0, 0.0, 0.0),
            None,
            [240, 200, 110],
        );
        let theta2 = theta1 + 0.55 + (time * 1.2 + offset + 0.3).sin() * 0.32;
        let dir2 = V3::new(theta2.cos() * side, theta2.sin(), 0.0);
        let angle2 = if side > 0.0 {
            theta2
        } else {
            std::f32::consts::PI - theta2
        };
        let len2 = 1.35;
        add_cube(
            &mut scene,
            end1.add(dir2.scale(len2 * 0.5)),
            V3::new(len2, 0.32, 0.4),
            (0.0, 0.0, angle2),
            None,
            [90, 170, 225],
        );
        let end2 = end1.add(dir2.scale(len2));
        add_cube(
            &mut scene,
            end2.add(dir2.scale(0.32)),
            V3::new(0.64, 0.24, 0.3),
            (0.0, 0.0, angle2),
            None,
            [230, 120, 120],
        );
    }
    let satellite_colors = [[230, 120, 90], [110, 200, 180], [210, 180, 90]];
    for index in 0..3 {
        let phase = time * 0.7 + index as f32 * std::f32::consts::TAU / 3.0;
        let cx = phase.cos() * 2.55;
        let cz = phase.sin() * 2.55;
        let y = 1.15 + index as f32 * 0.65 + (time * 1.5 + index as f32).sin() * 0.18;
        add_cube(
            &mut scene,
            V3::new(cx, y, cz),
            V3::new(0.9, 0.32, 0.55),
            (0.15, -phase + time * 0.5, 0.25),
            None,
            satellite_colors[index],
        );
    }
    scene
}

fn scene_corridor(time: f32) -> SceneFrame {
    let cam_z = 15.0 - (time * 3.0).rem_euclid(30.0);
    let mut scene = SceneFrame::new(
        13,
        Camera {
            position: V3::new(0.0, 1.6, cam_z),
            target: V3::new(0.0, 1.6, cam_z - 8.0),
            up: V3::new(0.0, 1.0, 0.0),
        },
        [8, 10, 24],
        [34, 28, 64],
    )
    .with_fog([20, 18, 44], 10.0, 30.0);
    let floor = 0usize;
    let gate = 1usize;
    let x_axis = V3::new(1.0, 0.0, 0.0);
    let y_axis = V3::new(0.0, 1.0, 0.0);
    let z_axis = V3::new(0.0, 0.0, 1.0);
    // Ten 10-unit corridor segments; walls/floor/ceiling triangles spanning
    // the camera position cross the near plane and are clipped.
    for segment in 0..10 {
        let z0 = -65.0 + segment as f32 * 10.0;
        let mid = z0 + 5.0;
        add_billboard_quad(
            &mut scene,
            V3::new(0.0, 0.0, mid),
            x_axis,
            z_axis,
            2.7,
            5.0,
            Some(floor),
            [210, 210, 235],
            DrawMode::Opaque,
            1.0,
            false,
        );
        add_billboard_quad(
            &mut scene,
            V3::new(0.0, 3.2, mid),
            x_axis,
            z_axis,
            2.7,
            5.0,
            Some(floor),
            [150, 150, 190],
            DrawMode::Opaque,
            1.0,
            false,
        );
        add_billboard_quad(
            &mut scene,
            V3::new(-2.6, 1.6, mid),
            z_axis,
            y_axis,
            5.0,
            1.6,
            Some(floor),
            [180, 190, 220],
            DrawMode::Opaque,
            1.0,
            false,
        );
        add_billboard_quad(
            &mut scene,
            V3::new(2.6, 1.6, mid),
            z_axis,
            y_axis,
            5.0,
            1.6,
            Some(floor),
            [180, 190, 220],
            DrawMode::Opaque,
            1.0,
            false,
        );
    }
    // Ten portal frames every 10 units (repeat period matches the camera loop).
    for index in 0..10 {
        let z = -55.0 + index as f32 * 10.0;
        for x in [-2.28_f32, 2.28] {
            add_billboard_quad(
                &mut scene,
                V3::new(x, 1.6, z),
                x_axis,
                y_axis,
                0.28,
                1.6,
                Some(gate),
                [255, 220, 190],
                DrawMode::Opaque,
                1.0,
                false,
            );
        }
        add_billboard_quad(
            &mut scene,
            V3::new(0.0, 3.0, z),
            x_axis,
            y_axis,
            2.0,
            0.2,
            Some(gate),
            [255, 220, 190],
            DrawMode::Opaque,
            1.0,
            false,
        );
        add_billboard_quad(
            &mut scene,
            V3::new(0.0, 0.18, z),
            x_axis,
            y_axis,
            2.0,
            0.18,
            Some(gate),
            [255, 220, 190],
            DrawMode::Opaque,
            1.0,
            false,
        );
    }
    let offsets = [
        (1.55_f32, 1.15_f32, 0.42_f32),
        (-1.55, 2.0, 0.36),
        (1.1, 2.55, 0.3),
    ];
    let obstacle_colors = [[235, 130, 90], [100, 200, 190], [220, 190, 100]];
    for index in 0..9 {
        let (ox, oy, size) = offsets[index % 3];
        let z = -50.0 + index as f32 * 10.0;
        let spin = time * (0.8 + 0.2 * (index % 3) as f32) + (index % 3) as f32 * 1.7;
        add_icosahedron(
            &mut scene,
            V3::new(ox, oy, z),
            size,
            (spin * 0.7, spin, 0.0),
            None,
            obstacle_colors[index % 3],
        );
    }
    scene
}

fn scene_edge_cases(time: f32) -> SceneFrame {
    let angle = time * 0.2;
    let radius = 8.0;
    let mut scene = SceneFrame::new(
        14,
        Camera {
            position: V3::new(
                angle.sin() * radius,
                4.2 + (time * 0.35).sin() * 0.25,
                angle.cos() * radius,
            ),
            target: V3::new(0.0, 1.2, 0.0),
            up: V3::new(0.0, 1.0, 0.0),
        },
        [18, 16, 38],
        [72, 54, 102],
    )
    .with_fog([52, 46, 86], 12.0, 35.0);
    let floor = 0usize;
    let tiny = 1usize;
    // Huge floor triangles covering most of the screen.
    add_ground_grid(
        &mut scene,
        60.0,
        1,
        1,
        |_, _| -1.2,
        Some(floor),
        0.35,
        [255, 255, 255],
    );
    let palette = [
        [240, 130, 90],
        [100, 210, 190],
        [235, 190, 90],
        [150, 150, 250],
        [220, 110, 160],
    ];
    // Thirty cubes far above the view (frustum rejection).
    for index in 0..30 {
        let phase = index as f32 / 30.0 * std::f32::consts::TAU;
        let far = 70.0 + (index % 4) as f32 * 5.0;
        add_cube(
            &mut scene,
            V3::new(
                phase.cos() * far,
                90.0 + (index % 5) as f32 * 8.0,
                phase.sin() * far,
            ),
            V3::new(2.0, 2.0, 2.0),
            (0.3, 0.5, 0.1),
            None,
            palette[index % palette.len()],
        );
    }
    // Degenerate, zero-area triangles: must be discarded cleanly.
    for index in 0..16 {
        let sign = if index % 2 == 0 { 1.0_f32 } else { -1.0 };
        let y = 0.6 + index as f32 * 0.12;
        let p0 = V3::new(sign * -1.0, y, 1.5);
        let p1 = V3::new(sign * 1.0, y + 0.4, 1.5);
        let p2 = p0.add(p1.sub(p0).scale(2.0));
        scene.push_triangle_material(
            None,
            [255, 80, 80],
            [p0, p1, p2].map(|pos| Vertex {
                pos,
                uv: V2::new(0.0, 0.0),
            }),
            DrawMode::Opaque,
            1.0,
            true,
            true,
            true,
        );
    }
    // Eighty tiny sub-pixel cubes.
    for index in 0..80 {
        let phase = index as f32 * 2.399_963;
        let ring = 1.2 + ((index * 17) % 23) as f32 / 23.0 * 3.2;
        let x = phase.cos() * ring;
        let z = phase.sin() * ring;
        let y = 0.4 + ((index * 13) % 29) as f32 / 29.0 * 3.2;
        let size = 0.015 + ((index * 7) % 5) as f32 * 0.004;
        add_cube(
            &mut scene,
            V3::new(x, y, z),
            V3::new(size, size, size),
            (
                time * 0.6 + index as f32,
                time * 0.4 + index as f32 * 0.5,
                0.2,
            ),
            Some(tiny),
            palette[index % palette.len()],
        );
    }
    // Three exactly coplanar, overlapping quads: deterministic depth tie.
    let quad_positions = [
        V3::new(-1.3, 0.8, 0.0),
        V3::new(1.3, 0.8, 0.0),
        V3::new(1.3, 2.4, 0.0),
        V3::new(-1.3, 2.4, 0.0),
    ];
    let quad_uvs = [
        V2::new(0.0, 1.0),
        V2::new(1.0, 1.0),
        V2::new(1.0, 0.0),
        V2::new(0.0, 0.0),
    ];
    for color in [[255, 70, 190], [70, 230, 255], [255, 220, 80]] {
        scene.push_quad_material(
            None,
            color,
            quad_positions,
            quad_uvs,
            DrawMode::Opaque,
            1.0,
            true,
            true,
            true,
        );
    }
    add_cube(
        &mut scene,
        V3::new(0.0, 0.85, 1.5),
        V3::new(1.15, 1.15, 1.15),
        (0.2, time * 0.4, 0.1),
        None,
        [120, 210, 160],
    );
    // Lit two-sided panel (explicit material flag).
    let panel_angle = 0.7 + time * 0.35;
    add_billboard_quad(
        &mut scene,
        V3::new(-2.6, 1.8, 0.5),
        V3::new(panel_angle.cos(), 0.0, panel_angle.sin()),
        V3::new(0.0, 1.0, 0.0),
        1.0,
        1.0,
        Some(tiny),
        [245, 245, 255],
        DrawMode::Opaque,
        1.0,
        false,
    );
    // Eight tiny triangles far below one pixel.
    for index in 0..8 {
        let phase = index as f32 / 8.0 * std::f32::consts::TAU;
        let base = V3::new(phase.cos() * 1.8, 1.2 + phase.sin() * 1.2, 2.2);
        let size = 0.008;
        let vertices = [
            Vertex {
                pos: base,
                uv: V2::new(0.0, 0.0),
            },
            Vertex {
                pos: base.add(V3::new(size, 0.0, 0.0)),
                uv: V2::new(1.0, 0.0),
            },
            Vertex {
                pos: base.add(V3::new(0.0, size, 0.0)),
                uv: V2::new(0.0, 1.0),
            },
        ];
        scene.push_triangle_material(
            None,
            [255, 255, 255],
            vertices,
            DrawMode::Opaque,
            1.0,
            true,
            true,
            true,
        );
    }
    scene
}

fn scene_uv_stress(time: f32) -> SceneFrame {
    let angle = time * 0.16;
    let radius = 10.5;
    let mut scene = SceneFrame::new(
        15,
        Camera {
            position: V3::new(
                angle.sin() * radius,
                4.5 + (time * 0.35).sin() * 0.25,
                angle.cos() * radius,
            ),
            target: V3::new(0.0, 1.1, 0.0),
            up: V3::new(0.0, 1.0, 0.0),
        },
        [30, 24, 58],
        [112, 78, 138],
    )
    .with_fog([72, 56, 104], 7.0, 20.0);
    let ground = 0usize;
    let checker16 = 1usize;
    let crate_texture = 2usize;
    let alpha_texture = 3usize;
    // Negative, widely tiled UVs stress wrapping and bilinear precision.
    add_ground_grid(
        &mut scene,
        7.0,
        6,
        6,
        |_, _| 0.0,
        Some(ground),
        -2.5,
        [255, 255, 255],
    );
    add_cube(
        &mut scene,
        V3::new(-2.2, 0.85, 1.6),
        V3::new(1.2, 1.2, 1.2),
        (0.0, time * 0.35, 0.15),
        Some(crate_texture),
        [255, 255, 255],
    );
    add_cube(
        &mut scene,
        V3::new(2.3, 0.8, 1.8),
        V3::new(1.1, 1.1, 1.1),
        (0.0, -time * 0.3, 0.1),
        Some(crate_texture),
        [230, 240, 255],
    );
    add_pyramid(
        &mut scene,
        V3::new(-2.6, 0.7, -1.8),
        0.75,
        1.4,
        time * 0.3,
        Some(checker16),
        [255, 230, 190],
    );
    add_pyramid(
        &mut scene,
        V3::new(2.6, 0.7, -1.8),
        0.75,
        1.4,
        -time * 0.3,
        Some(checker16),
        [210, 240, 255],
    );
    add_cube(
        &mut scene,
        V3::new(-3.4, 0.55, 0.2),
        V3::new(0.9, 1.1, 0.9),
        (0.0, time * 0.25, 0.0),
        Some(ground),
        [255, 220, 180],
    );
    add_cube(
        &mut scene,
        V3::new(3.4, 0.55, 0.3),
        V3::new(0.9, 1.1, 0.9),
        (0.0, -time * 0.25, 0.0),
        Some(ground),
        [190, 230, 255],
    );
    // Custom UVs spanning negative and multi-wrap ranges.
    let panel_uvs = [
        V2::new(-3.5, -2.0),
        V2::new(4.5, -2.0),
        V2::new(4.5, 3.0),
        V2::new(-3.5, 3.0),
    ];
    for (center_x, center_y, spin) in [(-2.2_f32, 2.2_f32, time * 0.35), (2.2, 2.4, -time * 0.35)] {
        let right = V3::new(spin.cos(), 0.0, spin.sin()).scale(1.3);
        let up = V3::new(0.0, 0.9, 0.0);
        let center = V3::new(center_x, center_y, 0.0);
        let positions = [
            center.sub(right).sub(up),
            center.add(right).sub(up),
            center.add(right).add(up),
            center.sub(right).add(up),
        ];
        scene.push_quad_material(
            Some(checker16),
            [255, 255, 255],
            positions,
            panel_uvs,
            DrawMode::Opaque,
            1.0,
            false,
            true,
            true,
        );
    }
    // Cutout alpha ramp: bands 0/64/127 hidden, 128/160/200/230/255 visible.
    for (x, z) in [(-3.0_f32, -2.2_f32), (0.0, -3.2), (3.0, -2.2)] {
        add_billboard_quad(
            &mut scene,
            V3::new(x, 1.5, z),
            V3::new(1.0, 0.0, 0.0),
            V3::new(0.0, 1.0, 0.0),
            1.3,
            0.85,
            Some(alpha_texture),
            [255, 255, 255],
            DrawMode::Cutout,
            1.0,
            true,
        );
    }
    // Near-equal-depth transparent stack + one fully opaque blend quad.
    let stack_colors = [
        [255, 70, 90],
        [80, 230, 120],
        [70, 150, 255],
        [255, 210, 80],
    ];
    for (index, z) in [0.012_f32, 0.009, 0.006, 0.003].into_iter().enumerate() {
        let alpha = if index == 0 { 0.0 } else { 0.35 };
        add_billboard_quad(
            &mut scene,
            V3::new(0.0, 1.4, z),
            V3::new(1.0, 0.0, 0.0),
            V3::new(0.0, 1.0, 0.0),
            1.2,
            0.8,
            None,
            stack_colors[index],
            DrawMode::Blend,
            alpha,
            true,
        );
    }
    add_billboard_quad(
        &mut scene,
        V3::new(2.1, 2.0, 0.6),
        V3::new(1.0, 0.0, 0.0),
        V3::new(0.0, 1.0, 0.0),
        0.5,
        0.4,
        None,
        [255, 255, 255],
        DrawMode::Blend,
        1.0,
        true,
    );
    // Fog-distance markers inside/at/beyond the fog range.
    for index in 0..4 {
        let phase = index as f32 / 4.0 * std::f32::consts::TAU + 0.5;
        add_cube(
            &mut scene,
            V3::new(phase.cos() * 5.5, 1.1, phase.sin() * 5.5),
            V3::new(0.9, 2.2, 0.9),
            (0.0, -phase, 0.0),
            None,
            [220, 230, 250],
        );
    }
    scene
}
fn build_scene(index: usize, time: f32) -> SceneFrame {
    match index {
        0 => scene_cube(time),
        1 => scene_icosahedron(time),
        2 => scene_terrain(time),
        3 => scene_village(time),
        4 => scene_stress(time),
        5 => scene_windmill(time),
        6 => scene_city(time),
        7 => scene_island(time),
        8 => scene_forest(time),
        9 => scene_asteroid(time),
        10 => scene_material_lab(time),
        11 => scene_blending(time),
        12 => scene_hierarchy(time),
        13 => scene_corridor(time),
        14 => scene_edge_cases(time),
        _ => scene_uv_stress(time),
    }
}

struct View {
    position: V3,
    right: V3,
    up: V3,
    forward: V3,
    focal: f32,
    aspect: f32,
    width: usize,
    height: usize,
}

impl View {
    fn new(camera: Camera, width: usize, height: usize) -> Self {
        let forward = camera.target.sub(camera.position).normalise();
        let right = forward.cross(camera.up).normalise();
        let up = right.cross(forward).normalise();
        let fov_y = 55.0_f32.to_radians();
        let focal = 1.0 / (fov_y * 0.5).tan();
        Self {
            position: camera.position,
            right,
            up,
            forward,
            focal,
            aspect: width.max(1) as f32 / height.max(1) as f32,
            width,
            height,
        }
    }

    /// View-space coordinates: `(right, up, forward)`.
    #[inline]
    fn to_camera(&self, point: V3) -> (f32, f32, f32) {
        let relative = point.sub(self.position);
        (
            relative.dot(self.right),
            relative.dot(self.up),
            relative.dot(self.forward),
        )
    }

    /// Project a point that is already in view space (and in front of the
    /// camera) to screen coordinates.
    #[inline]
    fn project_camera(&self, vertex: CameraVertex) -> Option<ScreenVertex> {
        if vertex.z <= 0.0 {
            return None;
        }
        let inverse_z = 1.0 / vertex.z;
        let ndc_x = vertex.x * self.focal * inverse_z / self.aspect;
        let ndc_y = vertex.y * self.focal * inverse_z;
        let x = (ndc_x * 0.5 + 0.5) * self.width as f32;
        let y = (0.5 - ndc_y * 0.5) * self.height as f32;
        Some(ScreenVertex {
            x,
            y,
            inverse_z,
            uv: vertex.uv,
        })
    }
}

const NEAR_PLANE: f32 = 0.15;

#[derive(Clone, Copy)]
struct CameraVertex {
    x: f32,
    y: f32,
    z: f32,
    uv: V2,
}

#[derive(Clone, Copy)]
struct ScreenVertex {
    x: f32,
    y: f32,
    inverse_z: f32,
    uv: V2,
}

pub(crate) struct RenderStats {
    pub(crate) triangles: usize,
    pub(crate) max_texture: usize,
    pub(crate) texture_count: usize,
}

#[derive(Clone, Copy)]
struct FogParams {
    color: [f32; 3],
    start: f32,
    inv_range: f32,
    enabled: bool,
}

impl FogParams {
    fn new(scene: &SceneFrame) -> Self {
        let enabled = scene.fog_end > scene.fog_start && scene.fog_start.is_finite();
        Self {
            color: [
                scene.fog_color[0] as f32,
                scene.fog_color[1] as f32,
                scene.fog_color[2] as f32,
            ],
            start: scene.fog_start,
            inv_range: if enabled {
                1.0 / (scene.fog_end - scene.fog_start)
            } else {
                0.0
            },
            enabled,
        }
    }
}

const INV_255: f32 = 1.0 / 255.0;

/// Projected, culling-tested triangle ready for the parallel band rasterizer.
/// All per-triangle setup (projection, edges, shading, perspective factors)
/// happens once per frame instead of once per pixel/thread.
#[derive(Clone, Copy)]
struct PreparedTriangle {
    min_x: usize,
    max_x: usize,
    min_y: usize,
    max_y: usize,
    /// Signed-normalised edge values at `(min_x + 0.5, min_y + 0.5)`.
    /// Inside the triangle all three values are >= 0.
    w0: f32,
    w1: f32,
    w2: f32,
    dw0_dx: f32,
    dw1_dx: f32,
    dw2_dx: f32,
    dw0_dy: f32,
    dw1_dy: f32,
    dw2_dy: f32,
    /// Perspective-correct factors already divided by `|area|`.
    iz0: f32,
    iz1: f32,
    iz2: f32,
    uz0: f32,
    vz0: f32,
    uz1: f32,
    vz1: f32,
    uz2: f32,
    vz2: f32,
    /// Shaded colour (flat) or texture multiplier (textured).
    color: [f32; 3],
    texture: Option<&'static Texture>,
    mode: DrawMode,
    alpha: f32,
    fogged: bool,
    sort_key: f32,
}

fn fill_sky_rows(
    pixels: &mut [u8],
    width: usize,
    y_start: usize,
    y_end: usize,
    total_height: usize,
    top: [u8; 3],
    bottom: [u8; 3],
) {
    let denom = total_height.saturating_sub(1).max(1) as f32;
    let row_bytes = width * 4;
    for local_y in 0..y_end.saturating_sub(y_start) {
        let y = y_start + local_y;
        let t = y as f32 / denom;
        let color = [
            (top[0] as f32 + (bottom[0] as f32 - top[0] as f32) * t) as u8,
            (top[1] as f32 + (bottom[1] as f32 - top[1] as f32) * t) as u8,
            (top[2] as f32 + (bottom[2] as f32 - top[2] as f32) * t) as u8,
            255u8,
        ];
        let row_start = local_y * row_bytes;
        let row = &mut pixels[row_start..row_start + row_bytes];
        for pixel in row.chunks_exact_mut(4) {
            pixel.copy_from_slice(&color);
        }
    }
}

#[inline]
fn edge(a: ScreenVertex, b: ScreenVertex, x: f32, y: f32) -> f32 {
    (b.x - a.x) * (y - a.y) - (b.y - a.y) * (x - a.x)
}

/// Narrow a row's pixel range so all three normalised edge values are >= 0.
/// Each edge is linear in x, so its valid interval is computed with one
/// division per row instead of evaluating edge functions per pixel.
#[inline]
fn clip_span_edge(w: f32, dw: f32, lo: &mut i32, hi: &mut i32) -> bool {
    if dw > 0.0 {
        let bound = (-w / dw).ceil() as i32;
        if bound > *lo {
            *lo = bound;
        }
    } else if dw < 0.0 {
        let bound = (-w / dw).floor() as i32;
        if bound < *hi {
            *hi = bound;
        }
    } else if w < 0.0 {
        return false;
    }
    *lo <= *hi
}

#[allow(clippy::too_many_arguments)]
fn prepared_from_camera_triangle(
    view: &View,
    a: CameraVertex,
    b: CameraVertex,
    c: CameraVertex,
    texture: Option<&'static Texture>,
    color: [f32; 3],
    mode: DrawMode,
    alpha: f32,
    fogged: bool,
    sort_key: f32,
) -> Option<PreparedTriangle> {
    let p0 = view.project_camera(a)?;
    let p1 = view.project_camera(b)?;
    let p2 = view.project_camera(c)?;
    let width_f = view.width as f32;
    let height_f = view.height as f32;
    let min_x = p0.x.min(p1.x).min(p2.x).floor().max(0.0) as usize;
    let max_x = (p0.x.max(p1.x).max(p2.x).ceil().min(width_f - 1.0)).max(0.0) as usize;
    let min_y = p0.y.min(p1.y).min(p2.y).floor().max(0.0) as usize;
    let max_y = (p0.y.max(p1.y).max(p2.y).ceil().min(height_f - 1.0)).max(0.0) as usize;
    if min_x > max_x || min_y > max_y {
        return None;
    }
    let area = edge(p0, p1, p2.x, p2.y);
    if area.abs() < 1e-5 {
        return None;
    }
    let sign = if area > 0.0 { 1.0 } else { -1.0 };
    let inv_area = sign / area;
    let cx = min_x as f32 + 0.5;
    let cy = min_y as f32 + 0.5;
    let w0 = edge(p1, p2, cx, cy) * sign;
    let w1 = edge(p2, p0, cx, cy) * sign;
    let w2 = edge(p0, p1, cx, cy) * sign;
    let dw0_dx = (p1.y - p2.y) * sign;
    let dw1_dx = (p2.y - p0.y) * sign;
    let dw2_dx = (p0.y - p1.y) * sign;
    let dw0_dy = (p2.x - p1.x) * sign;
    let dw1_dy = (p0.x - p2.x) * sign;
    let dw2_dy = (p1.x - p0.x) * sign;

    let iz0 = p0.inverse_z * inv_area;
    let iz1 = p1.inverse_z * inv_area;
    let iz2 = p2.inverse_z * inv_area;
    let uz0 = p0.uv.x * p0.inverse_z * inv_area;
    let vz0 = p0.uv.y * p0.inverse_z * inv_area;
    let uz1 = p1.uv.x * p1.inverse_z * inv_area;
    let vz1 = p1.uv.y * p1.inverse_z * inv_area;
    let uz2 = p2.uv.x * p2.inverse_z * inv_area;
    let vz2 = p2.uv.y * p2.inverse_z * inv_area;

    Some(PreparedTriangle {
        min_x,
        max_x,
        min_y,
        max_y,
        w0,
        w1,
        w2,
        dw0_dx,
        dw1_dx,
        dw2_dx,
        dw0_dy,
        dw1_dy,
        dw2_dy,
        iz0,
        iz1,
        iz2,
        uz0,
        vz0,
        uz1,
        vz1,
        uz2,
        vz2,
        color,
        texture,
        mode,
        alpha,
        fogged,
        sort_key,
    })
}

/// Clip against the near plane and push one or two prepared triangles into
/// `out`. Triangles fully in front keep their original vertices; a triangle
/// crossing the plane is clipped into a 3–4 vertex polygon and fanned back into
/// one or two triangles.
fn prepare_triangle(
    triangle: &DrawTriangle,
    view: &View,
    scene: &SceneFrame,
    fog: &FogParams,
    light: V3,
    transparent: bool,
    out: &mut Vec<PreparedTriangle>,
) {
    let raw_normal = triangle.vertices[1]
        .pos
        .sub(triangle.vertices[0].pos)
        .cross(triangle.vertices[2].pos.sub(triangle.vertices[0].pos));
    // Explicit two-sided flag decides culling; closed meshes default to
    // one-sided, while billboards/unlit quads/transparent planes set it.
    if !triangle.two_sided && raw_normal.dot(view.position.sub(triangle.vertices[0].pos)) <= 0.0 {
        return;
    }

    let camera = triangle.vertices.map(|vertex| {
        let (x, y, z) = view.to_camera(vertex.pos);
        CameraVertex {
            x,
            y,
            z,
            uv: vertex.uv,
        }
    });
    let inside = |vertex: &CameraVertex| vertex.z >= NEAR_PLANE;
    let inside_count = camera.iter().filter(|vertex| inside(vertex)).count();
    if inside_count == 0 {
        return;
    }
    let mut polygon = [CameraVertex {
        x: 0.0,
        y: 0.0,
        z: 0.0,
        uv: V2::new(0.0, 0.0),
    }; 4];
    let mut polygon_len = 0usize;
    let mut clipped = false;
    for index in 0..3 {
        let current = camera[index];
        let next = camera[(index + 1) % 3];
        let current_inside = inside(&current);
        let next_inside = inside(&next);
        if current_inside {
            polygon[polygon_len] = current;
            polygon_len += 1;
        }
        if current_inside != next_inside {
            clipped = true;
            let t = (NEAR_PLANE - current.z) / (next.z - current.z);
            if t > 1e-5 && t < 1.0 - 1e-5 {
                polygon[polygon_len] = CameraVertex {
                    x: current.x + (next.x - current.x) * t,
                    y: current.y + (next.y - current.y) * t,
                    z: NEAR_PLANE,
                    uv: V2::new(
                        current.uv.x + (next.uv.x - current.uv.x) * t,
                        current.uv.y + (next.uv.y - current.uv.y) * t,
                    ),
                };
                polygon_len += 1;
            }
        }
    }
    let _ = clipped;

    let shade = if triangle.unlit {
        1.0
    } else {
        0.34 + 0.66 * raw_normal.normalise().dot(light).abs().min(1.0)
    };
    let texture = triangle.texture.and_then(|index| scene.textures.get(index));
    let color = if texture.is_some() {
        [
            triangle.color[0] as f32 * shade * INV_255,
            triangle.color[1] as f32 * shade * INV_255,
            triangle.color[2] as f32 * shade * INV_255,
        ]
    } else {
        [
            triangle.color[0] as f32 * shade,
            triangle.color[1] as f32 * shade,
            triangle.color[2] as f32 * shade,
        ]
    };
    let fogged = fog.enabled && triangle.receives_fog;
    let sort_key = if transparent {
        let center = triangle.vertices[0]
            .pos
            .add(triangle.vertices[1].pos)
            .add(triangle.vertices[2].pos)
            .scale(1.0 / 3.0)
            .sub(scene.camera.position);
        center.dot(center)
    } else {
        0.0
    };
    for index in 1..polygon_len.saturating_sub(1) {
        if let Some(prepared) = prepared_from_camera_triangle(
            view,
            polygon[0],
            polygon[index],
            polygon[index + 1],
            texture,
            color,
            triangle.mode,
            triangle.alpha,
            fogged,
            sort_key,
        ) {
            out.push(prepared);
        }
    }
}
fn rasterize_prepared(
    pixels: &mut [u8],
    depth: &mut [f32],
    width: usize,
    band_y0: usize,
    band_y1: usize,
    fog: &FogParams,
    tri: &PreparedTriangle,
) {
    let y_start = tri.min_y.max(band_y0);
    let y_end = tri.max_y.min(band_y1.saturating_sub(1));
    if y_start > y_end {
        return;
    }
    let x_base = tri.min_x as i32;
    let max_n = (tri.max_x - tri.min_x) as i32;
    let needs_view_z = tri.texture.is_some() || tri.fogged;
    let writes_depth = matches!(tri.mode, DrawMode::Opaque | DrawMode::Cutout);
    let is_cutout = tri.mode == DrawMode::Cutout;
    let is_blend = tri.mode == DrawMode::Blend;
    let is_additive = tri.mode == DrawMode::Additive;

    for y in y_start..=y_end {
        // Derive each row from the triangle origin rather than accumulating
        // per row so every row is identical regardless of band boundaries.
        let row_dy = (y - tri.min_y) as f32;
        let w0_row = tri.w0 + tri.dw0_dy * row_dy;
        let w1_row = tri.w1 + tri.dw1_dy * row_dy;
        let w2_row = tri.w2 + tri.dw2_dy * row_dy;
        let mut lo = 0i32;
        let mut hi = max_n;
        if !clip_span_edge(w0_row, tri.dw0_dx, &mut lo, &mut hi)
            || !clip_span_edge(w1_row, tri.dw1_dx, &mut lo, &mut hi)
            || !clip_span_edge(w2_row, tri.dw2_dx, &mut lo, &mut hi)
        {
            continue;
        }
        lo = lo.max(0);
        hi = hi.min(max_n);
        if lo > hi {
            continue;
        }
        let mut w0 = w0_row + lo as f32 * tri.dw0_dx;
        let mut w1 = w1_row + lo as f32 * tri.dw1_dx;
        let mut w2 = w2_row + lo as f32 * tri.dw2_dx;
        // Nudge boundary pixels onto the inside in rare rounding cases.
        while lo <= hi && (w0 < 0.0 || w1 < 0.0 || w2 < 0.0) {
            lo += 1;
            w0 += tri.dw0_dx;
            w1 += tri.dw1_dx;
            w2 += tri.dw2_dx;
        }
        while lo <= hi {
            let hw0 = w0_row + hi as f32 * tri.dw0_dx;
            let hw1 = w1_row + hi as f32 * tri.dw1_dx;
            let hw2 = w2_row + hi as f32 * tri.dw2_dx;
            if hw0 >= 0.0 && hw1 >= 0.0 && hw2 >= 0.0 {
                break;
            }
            hi -= 1;
        }
        if lo <= hi {
            let row = (y - band_y0) * width;
            let mut idx = row + (x_base + lo) as usize;
            let end = row + (x_base + hi) as usize;
            while idx <= end {
                let inverse_z = w0 * tri.iz0 + w1 * tri.iz1 + w2 * tri.iz2;
                if inverse_z > 0.0 && inverse_z > depth[idx] {
                    let view_z = if needs_view_z { 1.0 / inverse_z } else { 0.0 };
                    let texel = tri.texture.map(|texture| {
                        let u = (w0 * tri.uz0 + w1 * tri.uz1 + w2 * tri.uz2) * view_z;
                        let v = (w0 * tri.vz0 + w1 * tri.vz1 + w2 * tri.vz2) * view_z;
                        texture.sample(u, v)
                    });
                    if !is_cutout || texel.is_none_or(|t| t[3] >= 128) {
                        if writes_depth {
                            depth[idx] = inverse_z;
                        }
                        let (mut r, mut g, mut b, texel_alpha) = if let Some(t) = texel {
                            (
                                t[0] as f32 * tri.color[0],
                                t[1] as f32 * tri.color[1],
                                t[2] as f32 * tri.color[2],
                                t[3] as f32 * INV_255,
                            )
                        } else {
                            (tri.color[0], tri.color[1], tri.color[2], 1.0)
                        };
                        if tri.fogged {
                            let fog_f = ((view_z - fog.start) * fog.inv_range).clamp(0.0, 1.0);
                            r += (fog.color[0] - r) * fog_f;
                            g += (fog.color[1] - g) * fog_f;
                            b += (fog.color[2] - b) * fog_f;
                        }
                        let offset = idx * 4;
                        if is_blend || is_additive {
                            let alpha = (tri.alpha * texel_alpha).clamp(0.0, 1.0);
                            if is_additive {
                                pixels[offset] =
                                    (pixels[offset] as f32 + r * alpha).min(255.0) as u8;
                                pixels[offset + 1] =
                                    (pixels[offset + 1] as f32 + g * alpha).min(255.0) as u8;
                                pixels[offset + 2] =
                                    (pixels[offset + 2] as f32 + b * alpha).min(255.0) as u8;
                            } else {
                                let inv_alpha = 1.0 - alpha;
                                pixels[offset] = (r * alpha + pixels[offset] as f32 * inv_alpha)
                                    .clamp(0.0, 255.0)
                                    as u8;
                                pixels[offset + 1] = (g * alpha
                                    + pixels[offset + 1] as f32 * inv_alpha)
                                    .clamp(0.0, 255.0)
                                    as u8;
                                pixels[offset + 2] = (b * alpha
                                    + pixels[offset + 2] as f32 * inv_alpha)
                                    .clamp(0.0, 255.0)
                                    as u8;
                            }
                        } else {
                            pixels[offset] = r.clamp(0.0, 255.0) as u8;
                            pixels[offset + 1] = g.clamp(0.0, 255.0) as u8;
                            pixels[offset + 2] = b.clamp(0.0, 255.0) as u8;
                        }
                        pixels[offset + 3] = 255;
                    }
                }
                w0 += tri.dw0_dx;
                w1 += tri.dw1_dx;
                w2 += tri.dw2_dx;
                idx += 1;
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_band(
    pixels: &mut [u8],
    depth: &mut [f32],
    width: usize,
    height: usize,
    y0: usize,
    y1: usize,
    sky_top: [u8; 3],
    sky_bottom: [u8; 3],
    opaque: &[PreparedTriangle],
    transparent: &[PreparedTriangle],
    fog: &FogParams,
) {
    depth.fill(0.0);
    fill_sky_rows(pixels, width, y0, y1, height, sky_top, sky_bottom);
    for tri in opaque {
        rasterize_prepared(pixels, depth, width, y0, y1, fog, tri);
    }
    for tri in transparent {
        rasterize_prepared(pixels, depth, width, y0, y1, fog, tri);
    }
}

/// Render one scene at an explicit resolution and worker count. Bands write
/// disjoint row slices, so opaque depth testing and sorted transparency are
/// identical no matter how many threads draw the frame.
fn render_scene_at(
    index: usize,
    time: f32,
    pixels: &mut Vec<u8>,
    depth: &mut Vec<f32>,
    width: usize,
    height: usize,
    threads: usize,
) -> RenderStats {
    let scene = build_scene(index, time);
    render_frame(&scene, pixels, depth, width, height, threads)
}

/// Render any low-poly scene frame into the CPU pixel/depth buffers.
pub(crate) fn render_frame(
    scene: &SceneFrame,
    pixels: &mut Vec<u8>,
    depth: &mut Vec<f32>,
    width: usize,
    height: usize,
    threads: usize,
) -> RenderStats {
    let width = width.max(1);
    let height = height.max(1);
    let stats = RenderStats {
        triangles: scene.triangles.len(),
        max_texture: scene
            .textures
            .iter()
            .map(|texture| texture.size)
            .max()
            .unwrap_or(0),
        texture_count: scene.textures.len(),
    };
    pixels.resize(width * height * 4, 0);
    depth.resize(width * height, 0.0);
    let view = View::new(scene.camera, width, height);
    let fog = FogParams::new(&scene);
    let light = V3::new(0.42, 0.82, 0.38).normalise();
    let mut opaque = Vec::with_capacity(scene.triangles.len());
    let mut transparent = Vec::with_capacity(16);
    for triangle in &scene.triangles {
        let is_transparent = matches!(triangle.mode, DrawMode::Blend | DrawMode::Additive);
        if is_transparent {
            prepare_triangle(triangle, &view, &scene, &fog, light, true, &mut transparent);
        } else {
            prepare_triangle(triangle, &view, &scene, &fog, light, false, &mut opaque);
        }
    }
    transparent.sort_by(|left, right| {
        right
            .sort_key
            .partial_cmp(&left.sort_key)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let workers = threads.max(1).min(height);
    if workers <= 1 {
        render_band(
            pixels,
            depth,
            width,
            height,
            0,
            height,
            scene.sky_top,
            scene.sky_bottom,
            &opaque,
            &transparent,
            &fog,
        );
    } else {
        let mut bands = Vec::with_capacity(workers);
        let mut remaining_pixels = pixels.as_mut_slice();
        let mut remaining_depth = depth.as_mut_slice();
        let base_rows = height / workers;
        let extra_rows = height % workers;
        let mut y0 = 0usize;
        for worker in 0..workers {
            let rows = base_rows + usize::from(worker < extra_rows);
            let (band_pixels, pixel_tail) = remaining_pixels.split_at_mut(rows * width * 4);
            let (band_depth, depth_tail) = remaining_depth.split_at_mut(rows * width);
            let y1 = y0 + rows;
            bands.push((band_pixels, band_depth, y0, y1));
            remaining_pixels = pixel_tail;
            remaining_depth = depth_tail;
            y0 = y1;
        }
        let opaque_ref = opaque.as_slice();
        let transparent_ref = transparent.as_slice();
        let sky_top = scene.sky_top;
        let sky_bottom = scene.sky_bottom;
        std::thread::scope(|scope| {
            for (band_pixels, band_depth, y0, y1) in bands {
                scope.spawn(move || {
                    render_band(
                        band_pixels,
                        band_depth,
                        width,
                        height,
                        y0,
                        y1,
                        sky_top,
                        sky_bottom,
                        opaque_ref,
                        transparent_ref,
                        &fog,
                    );
                });
            }
        });
    }
    stats
}

/// Internal render resolutions tried by the adaptive quality fallback.
/// Level 0 is always the full 960x540 release / 480x270 debug frame.
const QUALITY_SCALES: [f32; 4] = [1.0, 5.0 / 6.0, 0.7, 2.0 / 3.0];
const MAX_RENDER_THREADS: usize = 4;
const ADAPT_DOWN_MS: f32 = 26.0;
const ADAPT_UP_MS: f32 = 9.0;
const ADAPT_DOWN_FRAMES: u8 = 24;
const ADAPT_UP_FRAMES: u8 = 180;
pub(crate) const ADAPT_HOLD_FRAMES: u8 = 5;

pub(crate) fn quality_resolution(level: usize) -> (usize, usize) {
    let scale = QUALITY_SCALES[level.min(QUALITY_SCALES.len() - 1)];
    let width = (((INTERNAL_WIDTH as f32) * scale).round() as usize).max(1);
    // Derive the height from the width so every level keeps the exact 16:9
    // aspect of the default frame (no paint_cover crop/jump when adapting).
    let height = ((width as f32) * INTERNAL_HEIGHT as f32 / INTERNAL_WIDTH as f32)
        .round()
        .max(1.0) as usize;
    (width, height)
}

pub(crate) fn render_thread_count() -> usize {
    std::thread::available_parallelism()
        .map(|count| count.get())
        .unwrap_or(1)
        .min(MAX_RENDER_THREADS)
}

pub(crate) fn next_quality_level(
    level: usize,
    cpu_ms: f32,
    slow_frames: &mut u8,
    fast_frames: &mut u8,
) -> Option<usize> {
    let max_level = QUALITY_SCALES.len() - 1;
    if level < max_level && cpu_ms > ADAPT_DOWN_MS {
        *slow_frames = slow_frames.saturating_add(1);
        *fast_frames = 0;
        if *slow_frames >= ADAPT_DOWN_FRAMES {
            *slow_frames = 0;
            return Some(level + 1);
        }
    } else if level > 0 && cpu_ms < ADAPT_UP_MS {
        *fast_frames = fast_frames.saturating_add(1);
        *slow_frames = 0;
        if *fast_frames >= ADAPT_UP_FRAMES {
            *fast_frames = 0;
            return Some(level - 1);
        }
    } else {
        *slow_frames = 0;
        *fast_frames = 0;
    }
    None
}

#[cfg(test)]
fn render_scene(
    index: usize,
    time: f32,
    pixels: &mut Vec<u8>,
    depth: &mut Vec<f32>,
) -> RenderStats {
    render_scene_at(
        index,
        time,
        pixels,
        depth,
        INTERNAL_WIDTH,
        INTERNAL_HEIGHT,
        render_thread_count(),
    )
}

/// Live state of one active hidden 3D test background.
pub struct Scene3dTest {
    index: usize,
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
}

impl Scene3dTest {
    pub fn new(index: usize, now: f64) -> Option<Self> {
        if index >= TESTS.len() {
            return None;
        }
        let (render_width, render_height) = quality_resolution(0);
        Some(Self {
            index,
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
            threads: render_thread_count(),
            triangles: TESTS[index].triangle_count,
            max_texture: 0,
            texture_count: 0,
        })
    }

    pub fn info(&self) -> &'static Test3dInfo {
        &TESTS[self.index]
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

    #[cfg(test)]
    pub fn quality_level(&self) -> usize {
        self.quality_level
    }

    #[cfg(test)]
    pub fn render_resolution(&self) -> (usize, usize) {
        (self.render_width, self.render_height)
    }

    fn update_adaptive_quality(&mut self) {
        if self.hold_frames > 0 {
            self.hold_frames -= 1;
            return;
        }
        if let Some(level) = next_quality_level(
            self.quality_level,
            self.frame_ms,
            &mut self.slow_frames,
            &mut self.fast_frames,
        ) {
            self.quality_level = level;
            let (width, height) = quality_resolution(level);
            self.render_width = width;
            self.render_height = height;
            self.slow_frames = 0;
            self.fast_frames = 0;
            self.hold_frames = ADAPT_HOLD_FRAMES;
        }
    }

    /// Renders the current frame when due (at most ~30 FPS) and uploads it to
    /// an egui texture. Keeps repainting while the test background is active.
    /// If CPU rendering stays slow, the internal resolution steps down
    /// (still LINEAR-filtered and smooth) and steps back up once it recovers.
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
            let width = self.render_width;
            let height = self.render_height;
            let stats = render_scene_at(
                self.index,
                (now - self.started_at) as f32,
                &mut self.pixels,
                &mut self.depth,
                width,
                height,
                self.threads,
            );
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
                    Some(ctx.load_texture("scene3d_test", image, egui::TextureOptions::LINEAR));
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
    fn scenes_stay_within_low_poly_and_small_texture_limits() {
        assert_eq!(TESTS.len(), 16);
        for (index, info) in TESTS.iter().enumerate() {
            let scene = build_scene(index, 0.0);
            assert_eq!(scene.triangles.len(), info.triangle_count, "{}", info.id);
            assert!(
                scene.triangles.len() <= MAX_TRIANGLES,
                "{} has too many triangles",
                info.id
            );
            assert!(
                !scene.textures.is_empty() || index == 1,
                "{} needs a texture",
                info.id
            );
            for texture in scene.textures {
                assert!(
                    texture.size <= MAX_TEXTURE_SIZE,
                    "{} texture is too large",
                    info.id
                );
                assert_eq!(texture.pixels.len(), texture.size * texture.size);
            }
            let stats = render_scene(index, 0.0, &mut Vec::new(), &mut Vec::new());
            assert_eq!(stats.triangles, info.triangle_count);
            assert!(stats.max_texture <= MAX_TEXTURE_SIZE);
        }
    }

    #[test]
    fn renderer_draws_animated_frames_for_every_test() {
        for index in 0..TESTS.len() {
            let mut first_pixels = Vec::new();
            let mut first_depth = Vec::new();
            let stats = render_scene(index, 0.0, &mut first_pixels, &mut first_depth);
            assert_eq!(first_pixels.len(), INTERNAL_WIDTH * INTERNAL_HEIGHT * 4);
            assert!(first_pixels.chunks_exact(4).all(|pixel| pixel[3] == 255));
            assert!(first_depth.iter().any(|depth| *depth > 0.0));
            let unique = first_pixels[0..3].to_vec();
            let mut pixels = Vec::new();
            let mut depth = Vec::new();
            render_scene(index, 1.4, &mut pixels, &mut depth);
            assert!(
                frame_difference(&first_pixels, &pixels) > 200,
                "{} did not animate",
                TESTS[index].id
            );
            assert_eq!(stats.triangles, TESTS[index].triangle_count);
            let _ = unique;
        }
    }

    #[test]
    fn easter_egg_query_requires_complete_prefix() {
        for partial in ["3", "3d", "3dt", "3dte", "3dtes", " 3dte "] {
            assert_eq!(matching_tests(partial), Some(Vec::new()), "{partial}");
        }
        assert_eq!(matching_tests("3dtest"), Some((0..16).collect()));
        assert_eq!(matching_tests("3dtest02"), Some(vec![1]));
        assert_eq!(matching_tests("3dtest10"), Some(vec![9]));
        assert_eq!(matching_tests("3dtest11"), Some(vec![10]));
        assert_eq!(matching_tests("3dtest16"), Some(vec![15]));
        assert_eq!(
            matching_tests("3dtest1"),
            Some(vec![9, 10, 11, 12, 13, 14, 15])
        );
        assert_eq!(
            matching_tests("3dtest0"),
            Some(vec![0, 1, 2, 3, 4, 5, 6, 7, 8])
        );
        assert_eq!(matching_tests("3dtest99"), Some(Vec::new()));
        assert_eq!(matching_tests("song"), None);
        assert_eq!(matching_tests(""), None);
        for index in 0..TESTS.len() {
            let path = test_path(index);
            assert_eq!(test_index_from_path(&path), Some(index));
        }
        assert_eq!(test_index_from_path(Path::new("not-a-test")), None);
    }

    #[test]
    fn threaded_render_matches_single_thread() {
        for index in 0..TESTS.len() {
            let mut single_pixels = Vec::new();
            let mut single_depth = Vec::new();
            let mut threaded_pixels = Vec::new();
            let mut threaded_depth = Vec::new();
            render_scene_at(
                index,
                2.3,
                &mut single_pixels,
                &mut single_depth,
                INTERNAL_WIDTH,
                INTERNAL_HEIGHT,
                1,
            );
            render_scene_at(
                index,
                2.3,
                &mut threaded_pixels,
                &mut threaded_depth,
                INTERNAL_WIDTH,
                INTERNAL_HEIGHT,
                MAX_RENDER_THREADS,
            );
            if single_pixels != threaded_pixels {
                let byte = single_pixels
                    .iter()
                    .zip(&threaded_pixels)
                    .position(|(a, b)| a != b)
                    .unwrap_or(0);
                let pixel = byte / 4;
                let x = pixel % INTERNAL_WIDTH;
                let y = pixel / INTERNAL_WIDTH;
                panic!(
                    "{} pixels differ at byte {byte} (x {x}, y {y}): single {:?}, threaded {:?}",
                    TESTS[index].id,
                    &single_pixels[byte..(byte + 4).min(single_pixels.len())],
                    &threaded_pixels[byte..(byte + 4).min(threaded_pixels.len())]
                );
            }
            assert_eq!(
                single_depth, threaded_depth,
                "{} depth differs between 1 and {} threads",
                TESTS[index].id, MAX_RENDER_THREADS
            );
        }
    }

    #[test]
    fn near_plane_clipping_and_material_flags_work() {
        let camera = Camera {
            position: V3::new(0.0, 0.0, 0.0),
            target: V3::new(0.0, 0.0, -1.0),
            up: V3::new(0.0, 1.0, 0.0),
        };
        let view = View::new(camera, 100, 100);
        let scene =
            SceneFrame::new(0, camera, [0, 0, 0], [0, 0, 0]).with_fog([100, 110, 120], 0.5, 4.0);
        let fog = FogParams::new(&scene);
        let light = V3::new(0.42, 0.82, 0.38).normalise();
        let make_triangle =
            |positions: [V3; 3], two_sided: bool, receives_fog: bool| DrawTriangle {
                vertices: positions.map(|pos| Vertex {
                    pos,
                    uv: V2::new(0.0, 0.0),
                }),
                texture: None,
                color: [255, 255, 255],
                mode: DrawMode::Opaque,
                alpha: 1.0,
                unlit: false,
                two_sided,
                receives_fog,
            };
        let mut prepared = Vec::new();
        // Front-facing one-sided triangle (normal points towards the camera).
        let front = make_triangle(
            [
                V3::new(-1.0, -1.0, -1.0),
                V3::new(1.0, -1.0, -1.0),
                V3::new(0.0, 1.0, -1.0),
            ],
            false,
            true,
        );
        prepare_triangle(&front, &view, &scene, &fog, light, false, &mut prepared);
        assert_eq!(prepared.len(), 1);
        assert!(prepared[0].fogged);
        // Reversing the winding makes it back-facing: culled unless two-sided.
        let back = make_triangle(
            [
                V3::new(-1.0, -1.0, -1.0),
                V3::new(0.0, 1.0, -1.0),
                V3::new(1.0, -1.0, -1.0),
            ],
            false,
            true,
        );
        prepared.clear();
        prepare_triangle(&back, &view, &scene, &fog, light, false, &mut prepared);
        assert!(prepared.is_empty());
        let mut two_sided_back = back;
        two_sided_back.two_sided = true;
        two_sided_back.receives_fog = false;
        prepare_triangle(
            &two_sided_back,
            &view,
            &scene,
            &fog,
            light,
            false,
            &mut prepared,
        );
        assert_eq!(prepared.len(), 1);
        assert!(!prepared[0].fogged);
        // One vertex behind the near plane -> polygon clipped into 2 triangles.
        let crossing = make_triangle(
            [
                V3::new(-1.0, 0.5, -1.0),
                V3::new(1.0, 0.5, -1.0),
                V3::new(0.0, -0.5, 1.0),
            ],
            true,
            true,
        );
        prepared.clear();
        prepare_triangle(&crossing, &view, &scene, &fog, light, false, &mut prepared);
        assert_eq!(prepared.len(), 2);
        // Entirely behind the camera -> nothing.
        let behind = make_triangle(
            [
                V3::new(-1.0, -1.0, 1.0),
                V3::new(1.0, -1.0, 1.0),
                V3::new(0.0, 1.0, 1.0),
            ],
            true,
            true,
        );
        prepared.clear();
        prepare_triangle(&behind, &view, &scene, &fog, light, false, &mut prepared);
        assert!(prepared.is_empty());
    }

    #[test]
    fn adaptive_quality_scales_down_and_recovers_with_hysteresis() {
        assert_eq!(quality_resolution(0), (INTERNAL_WIDTH, INTERNAL_HEIGHT));
        let last = QUALITY_SCALES.len() - 1;
        let (width, height) = quality_resolution(last);
        assert!(width < INTERNAL_WIDTH && height < INTERNAL_HEIGHT);
        let mut slow = 0u8;
        let mut fast = 0u8;
        let slow_ms = ADAPT_DOWN_MS + 5.0;
        let medium_ms = (ADAPT_DOWN_MS + ADAPT_UP_MS) * 0.5;
        let fast_ms = (ADAPT_UP_MS - 3.0).max(0.0);
        for _ in 0..ADAPT_DOWN_FRAMES - 1 {
            assert_eq!(next_quality_level(0, slow_ms, &mut slow, &mut fast), None);
        }
        assert_eq!(
            next_quality_level(0, slow_ms, &mut slow, &mut fast),
            Some(1)
        );
        // Medium frames clear both streaks instead of oscillating quality.
        assert_eq!(next_quality_level(1, medium_ms, &mut slow, &mut fast), None);
        assert_eq!((slow, fast), (0, 0));
        for _ in 0..ADAPT_UP_FRAMES - 1 {
            assert_eq!(next_quality_level(1, fast_ms, &mut slow, &mut fast), None);
        }
        assert_eq!(
            next_quality_level(1, fast_ms, &mut slow, &mut fast),
            Some(0)
        );
        // At the lowest level, slow frames cannot step down further.
        for _ in 0..ADAPT_DOWN_FRAMES + 2 {
            assert_eq!(
                next_quality_level(last, slow_ms + 20.0, &mut slow, &mut fast),
                None
            );
        }
        let mut state = Scene3dTest::new(0, 0.0).unwrap();
        assert_eq!(state.quality_level(), 0);
        assert_eq!(state.render_resolution(), (INTERNAL_WIDTH, INTERNAL_HEIGHT));
        state.hold_frames = 0;
        state.frame_ms = slow_ms;
        for _ in 0..ADAPT_DOWN_FRAMES {
            state.update_adaptive_quality();
        }
        assert_eq!(state.quality_level(), 1);
        assert_eq!(state.render_resolution(), quality_resolution(1));
        state.hold_frames = 0;
        state.frame_ms = fast_ms;
        for _ in 0..ADAPT_UP_FRAMES {
            state.update_adaptive_quality();
        }
        assert_eq!(state.quality_level(), 0);
        assert_eq!(state.render_resolution(), (INTERNAL_WIDTH, INTERNAL_HEIGHT));
    }

    #[test]
    #[ignore = "manual performance benchmark"]
    fn bench_render_all_scenes() {
        for index in 0..TESTS.len() {
            for threads in [MAX_RENDER_THREADS, 1] {
                let mut pixels = Vec::new();
                let mut depth = Vec::new();
                render_scene_at(
                    index,
                    0.0,
                    &mut pixels,
                    &mut depth,
                    INTERNAL_WIDTH,
                    INTERNAL_HEIGHT,
                    threads,
                );
                let frames = 60;
                let started = Instant::now();
                for frame in 0..frames {
                    render_scene_at(
                        index,
                        frame as f32 / 30.0,
                        &mut pixels,
                        &mut depth,
                        INTERNAL_WIDTH,
                        INTERNAL_HEIGHT,
                        threads,
                    );
                }
                let ms = started.elapsed().as_secs_f32() * 1000.0 / frames as f32;
                println!(
                    "{}: {:.2} ms/frame ({} thread(s), {}x{})",
                    TESTS[index].id, ms, threads, INTERNAL_WIDTH, INTERNAL_HEIGHT
                );
            }
        }
    }

    #[test]
    fn state_rejects_invalid_index_and_tracks_scene_info() {
        assert!(Scene3dTest::new(TESTS.len(), 0.0).is_none());
        let state = Scene3dTest::new(3, 0.0).unwrap();
        assert_eq!(state.info().id, "3dtest04");
        assert_eq!(state.triangles(), 92);
        assert_eq!(state.texture_label(), "—");
        let mut pixels = Vec::new();
        let mut depth = Vec::new();
        render_scene(3, 0.0, &mut pixels, &mut depth);
        assert_eq!(frame_difference(&pixels, &pixels), 0);
    }
}
