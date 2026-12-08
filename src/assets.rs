//! Procedural 128x128 HD Albedo + PBR (Normal, Roughness, Emissive) Texture Array Generator
//! covering all `0x00..=0x6F` MSCC tiles, directional creatures, items, Chip poses, and FX decals.

use crate::tiles::{Dir, MonsterKind, monster_kind, tile};

pub const TEX_SIZE: usize = 128;
pub const NUM_LAYERS: usize = 128;
const LAYER_BYTES: usize = TEX_SIZE * TEX_SIZE * 4;

// Extra decal / FX layers stored at 0x70..0x7F
pub const LAYER_DECAL_SCORCH: u8 = 0x70;
pub const LAYER_DECAL_SPLASH: u8 = 0x71;
pub const LAYER_DECAL_SLIME: u8 = 0x72;
pub const LAYER_DECAL_FROST: u8 = 0x73;
pub const LAYER_WALL_SIDE: u8 = 0x74;
pub const LAYER_BASIN_SIDE: u8 = 0x75;

pub struct GeneratedAtlas {
    pub width: u32,
    pub height: u32,
    pub layers: u32,
    /// `Rgba8UnormSrgb` (R, G, B, Alpha)
    pub albedo: Vec<u8>,
    /// `Rgba8Unorm` (NormalX, NormalY, Roughness, Emissive)
    pub material: Vec<u8>,
}

#[derive(Clone, Copy)]
struct Px {
    r: f32,
    g: f32,
    b: f32,
    a: f32,
    h: f32,
    rough: f32,
    emit: f32,
}

impl Px {
    const TRANSPARENT: Self = Self {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 0.0,
        h: 0.0,
        rough: 0.6,
        emit: 0.0,
    };

    #[inline]
    fn solid(rgb: [f32; 3], h: f32, rough: f32, emit: f32) -> Self {
        Self {
            r: rgb[0],
            g: rgb[1],
            b: rgb[2],
            a: 1.0,
            h,
            rough,
            emit,
        }
    }

    #[inline]
    fn blend_over(&mut self, top: Self, cov: f32) {
        let alpha = (top.a * cov).clamp(0.0, 1.0);
        if alpha <= 0.0001 {
            return;
        }
        let inv = 1.0 - alpha;
        let out_a = alpha + self.a * inv;
        if out_a > 0.0001 {
            self.r = (top.r * alpha + self.r * self.a * inv) / out_a;
            self.g = (top.g * alpha + self.g * self.a * inv) / out_a;
            self.b = (top.b * alpha + self.b * self.a * inv) / out_a;
        }
        self.a = out_a;
        self.h = self.h * inv + top.h * alpha;
        self.rough = self.rough * inv + top.rough * alpha;
        self.emit = self.emit * inv + top.emit * alpha;
    }
}

#[inline]
fn hash2(ix: i32, iy: i32, seed: u32) -> f32 {
    let mut n = (ix as u32)
        .wrapping_mul(374761393)
        .wrapping_add((iy as u32).wrapping_mul(668265263))
        .wrapping_add(seed.wrapping_mul(1442695041));
    n = (n ^ (n >> 13)).wrapping_mul(1274126177);
    n ^= n >> 16;
    (n & 0x00FF_FFFF) as f32 / 16777215.0
}

fn value_noise(x: f32, y: f32, period: i32, seed: u32) -> f32 {
    let xi = x.floor() as i32;
    let yi = y.floor() as i32;
    let xf = x - x.floor();
    let yf = y - y.floor();
    let u = xf * xf * (3.0 - 2.0 * xf);
    let v = yf * yf * (3.0 - 2.0 * yf);

    let wrap = |k: i32| -> i32 {
        if period > 0 {
            k.rem_euclid(period)
        } else {
            k
        }
    };

    let a = hash2(wrap(xi), wrap(yi), seed);
    let b = hash2(wrap(xi + 1), wrap(yi), seed);
    let c = hash2(wrap(xi), wrap(yi + 1), seed);
    let d = hash2(wrap(xi + 1), wrap(yi + 1), seed);
    let ab = a + (b - a) * u;
    let cd = c + (d - c) * u;
    ab + (cd - ab) * v
}

fn fbm(u: f32, v: f32, base_freq: i32, seed: u32) -> f32 {
    let mut sum = 0.0;
    let mut amp = 0.5;
    let mut freq = base_freq;
    for oct in 0..4 {
        sum += amp * value_noise(u * freq as f32, v * freq as f32, freq, seed + oct * 37);
        freq *= 2;
        amp *= 0.5;
    }
    sum
}

fn voronoi(u: f32, v: f32, cells: i32, seed: u32) -> (f32, f32, f32) {
    let gx = u * cells as f32;
    let gy = v * cells as f32;
    let ix = gx.floor() as i32;
    let iy = gy.floor() as i32;
    let mut d1 = 99.0f32;
    let mut d2 = 99.0f32;
    let mut cell_id = 0.0f32;
    for dy in -1..=1 {
        for dx in -1..=1 {
            let cx = (ix + dx).rem_euclid(cells);
            let cy = (iy + dy).rem_euclid(cells);
            let jx = hash2(cx, cy, seed);
            let jy = hash2(cx, cy, seed ^ 0x9E37);
            let px = (ix + dx) as f32 + 0.15 + 0.70 * jx;
            let py = (iy + dy) as f32 + 0.15 + 0.70 * jy;
            let dist = ((gx - px).powi(2) + (gy - py).powi(2)).sqrt();
            if dist < d1 {
                d2 = d1;
                d1 = dist;
                cell_id = hash2(cx, cy, seed ^ 0x517C);
            } else if dist < d2 {
                d2 = dist;
            }
        }
    }
    (d1, (d2 - d1).max(0.0), cell_id)
}

#[inline]
fn smooth_cov(sdf_px: f32) -> f32 {
    let t = ((0.65 - sdf_px) / 1.3).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn sd_circle(px: f32, py: f32, cx: f32, cy: f32, r: f32) -> f32 {
    ((px - cx).powi(2) + (py - cy).powi(2)).sqrt() - r
}

#[inline]
fn sd_rbox(px: f32, py: f32, cx: f32, cy: f32, hx: f32, hy: f32, r: f32) -> f32 {
    let qx = (px - cx).abs() - (hx - r);
    let qy = (py - cy).abs() - (hy - r);
    (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r
}

#[inline]
fn sd_segment(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32, r: f32) -> f32 {
    let pax = px - ax;
    let pay = py - ay;
    let bax = bx - ax;
    let bay = by - ay;
    let denom = (bax * bax + bay * bay).max(1e-5);
    let h = ((pax * bax + pay * bay) / denom).clamp(0.0, 1.0);
    ((pax - bax * h).powi(2) + (pay - bay * h).powi(2)).sqrt() - r
}

#[inline]
fn rotate_uv(px: f32, py: f32, dir: Dir) -> (f32, f32) {
    let cx = 64.0;
    let cy = 64.0;
    let dx = px - cx;
    let dy = py - cy;
    match dir {
        Dir::North => (px, py),
        Dir::South => (cx - dx, cy - dy),
        Dir::East => (cx + dy, cy - dx),
        Dir::West => (cx - dy, cy + dx),
    }
}

#[inline]
fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

impl GeneratedAtlas {
    pub fn generate() -> Self {
        let mut albedo = vec![0u8; NUM_LAYERS * LAYER_BYTES];
        let mut material = vec![0u8; NUM_LAYERS * LAYER_BYTES];

        for layer in 0..NUM_LAYERS {
            let mut grid = vec![Px::TRANSPARENT; TEX_SIZE * TEX_SIZE];
            render_layer(layer as u8, &mut grid);

            let base = layer * LAYER_BYTES;
            for y in 0..TEX_SIZE {
                for x in 0..TEX_SIZE {
                    let p = grid[y * TEX_SIZE + x];
                    let xm = if x > 0 { x - 1 } else { TEX_SIZE - 1 };
                    let xp = if x + 1 < TEX_SIZE { x + 1 } else { 0 };
                    let ym = if y > 0 { y - 1 } else { TEX_SIZE - 1 };
                    let yp = if y + 1 < TEX_SIZE { y + 1 } else { 0 };

                    let dhx = (grid[y * TEX_SIZE + xp].h - grid[y * TEX_SIZE + xm].h) * 2.6;
                    let dhy = (grid[yp * TEX_SIZE + x].h - grid[ym * TEX_SIZE + x].h) * 2.6;
                    let nx = -dhx;
                    let ny = -dhy;
                    let nz = 1.0f32;
                    let inv_len = 1.0 / (nx * nx + ny * ny + nz * nz).sqrt();

                    let idx = base + (y * TEX_SIZE + x) * 4;
                    albedo[idx] = (p.r.clamp(0.0, 1.0) * 255.0) as u8;
                    albedo[idx + 1] = (p.g.clamp(0.0, 1.0) * 255.0) as u8;
                    albedo[idx + 2] = (p.b.clamp(0.0, 1.0) * 255.0) as u8;
                    albedo[idx + 3] = (p.a.clamp(0.0, 1.0) * 255.0) as u8;

                    material[idx] = (((nx * inv_len) * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0) as u8;
                    material[idx + 1] =
                        (((ny * inv_len) * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0) as u8;
                    material[idx + 2] = (p.rough.clamp(0.04, 1.0) * 255.0) as u8;
                    material[idx + 3] = (p.emit.clamp(0.0, 1.0) * 255.0) as u8;
                }
            }
        }

        Self {
            width: TEX_SIZE as u32,
            height: TEX_SIZE as u32,
            layers: NUM_LAYERS as u32,
            albedo,
            material,
        }
    }
}

fn fill_floor_base(grid: &mut [Px], tint_a: [f32; 3], tint_b: [f32; 3], rough: f32, seed: u32) {
    for y in 0..TEX_SIZE {
        for x in 0..TEX_SIZE {
            let u = x as f32 / TEX_SIZE as f32;
            let v = y as f32 / TEX_SIZE as f32;
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let n = fbm(u, v, 6, seed);
            let brush = value_noise(u * 36.0, v * 4.0, 0, seed ^ 0x22) * 0.08;
            let edge = px.min(py).min(128.0 - px).min(128.0 - py);
            let bevel = (edge / 7.0).clamp(0.0, 1.0);
            let groove = if edge < 2.5 { 0.72 } else { 0.90 + 0.10 * bevel };
            let mut col = lerp3(tint_a, tint_b, (n + brush).clamp(0.0, 1.0));
            // Subtle inner recessed panel trim
            let inner = sd_rbox(px, py, 64.0, 64.0, 52.0, 52.0, 6.0).abs();
            if inner < 1.6 {
                col = lerp3(col, [col[0] * 0.78, col[1] * 0.80, col[2] * 0.84], 1.0 - inner / 1.6);
            }
            // Corner rivets
            let mut h = bevel * 0.35 + n * 0.10;
            for (rx, ry) in [(11.0, 11.0), (117.0, 11.0), (11.0, 117.0), (117.0, 117.0)] {
                let d = sd_circle(px, py, rx, ry, 2.8);
                if d < 1.0 {
                    let c = smooth_cov(d);
                    col = lerp3(col, [0.55, 0.58, 0.63], c * 0.55);
                    h += c * 0.22;
                }
            }
            grid[y * TEX_SIZE + x] = Px::solid(
                [col[0] * groove, col[1] * groove, col[2] * groove],
                h,
                rough,
                0.0,
            );
        }
    }
}

fn fill_wall_top_or_side(grid: &mut [Px], c1: [f32; 3], c2: [f32; 3], side_bricks: bool, seed: u32) {
    for y in 0..TEX_SIZE {
        for x in 0..TEX_SIZE {
            let u = x as f32 / TEX_SIZE as f32;
            let v = y as f32 / TEX_SIZE as f32;
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let n = fbm(u, v, 8, seed);
            let mut col = lerp3(c1, c2, n);
            let mut h = 0.5 + n * 0.18;
            if side_bricks {
                let row = (v * 4.0).floor() as i32;
                let shift = if row % 2 == 0 { 0.0 } else { 0.5 };
                let bx = ((u * 2.0 + shift).fract() - 0.5).abs();
                let by = ((v * 4.0).fract() - 0.5).abs();
                let mortar = (0.48 - bx.max(by)).clamp(-0.08, 0.08);
                if mortar < 0.02 {
                    let t = ((0.02 - mortar) / 0.05).clamp(0.0, 1.0);
                    col = lerp3(col, [0.14, 0.15, 0.18], t * 0.75);
                    h -= t * 0.35;
                }
            } else {
                let d_outer = sd_rbox(px, py, 64.0, 64.0, 58.0, 58.0, 8.0);
                let d_inner = sd_rbox(px, py, 64.0, 64.0, 42.0, 42.0, 6.0);
                if d_outer > -3.0 {
                    col = lerp3(col, [c1[0] * 0.55, c1[1] * 0.57, c1[2] * 0.60], 0.65);
                    h -= 0.25;
                } else if d_inner.abs() < 2.2 {
                    col = lerp3(col, [c2[0] * 1.18, c2[1] * 1.18, c2[2] * 1.2], 0.45);
                    h += 0.18;
                }
            }
            grid[y * TEX_SIZE + x] = Px::solid(col, h, 0.52, 0.0);
        }
    }
}

fn render_layer(id: u8, grid: &mut [Px]) {
    match id {
        tile::FLOOR | tile::INVISIBLE_WALL | tile::POPUP_WALL => {
            fill_floor_base(grid, [0.46, 0.49, 0.54], [0.58, 0.61, 0.67], 0.44, 101);
        }
        tile::WALL | tile::HIDDEN_WALL => {
            fill_wall_top_or_side(grid, [0.33, 0.36, 0.42], [0.52, 0.56, 0.63], false, 202);
        }
        LAYER_WALL_SIDE => {
            fill_wall_top_or_side(grid, [0.26, 0.29, 0.35], [0.44, 0.48, 0.55], true, 203);
        }
        LAYER_BASIN_SIDE => {
            fill_wall_top_or_side(grid, [0.16, 0.19, 0.24], [0.28, 0.32, 0.39], true, 204);
        }
        tile::FAKE_FLOOR | tile::FAKE_WALL => {
            // Classic sapphire blue masonry wall/floor
            fill_wall_top_or_side(grid, [0.11, 0.32, 0.68], [0.24, 0.54, 0.92], true, 305);
        }
        tile::DIRT => {
            for y in 0..TEX_SIZE {
                for x in 0..TEX_SIZE {
                    let u = x as f32 / TEX_SIZE as f32;
                    let v = y as f32 / TEX_SIZE as f32;
                    let (_, edge, cid) = voronoi(u, v, 9, 401);
                    let n = fbm(u, v, 10, 402);
                    let col = lerp3(
                        [0.36, 0.22, 0.11],
                        [0.57, 0.37, 0.19],
                        (n * 0.7 + cid * 0.3).clamp(0.0, 1.0),
                    );
                    let groove = (edge * 3.5).clamp(0.55, 1.0);
                    grid[y * TEX_SIZE + x] = Px::solid(
                        [col[0] * groove, col[1] * groove, col[2] * groove],
                        0.3 + groove * 0.4 + n * 0.2,
                        0.88,
                        0.0,
                    );
                }
            }
        }
        tile::GRAVEL => {
            for y in 0..TEX_SIZE {
                for x in 0..TEX_SIZE {
                    let u = x as f32 / TEX_SIZE as f32;
                    let v = y as f32 / TEX_SIZE as f32;
                    let (_, edge, cid) = voronoi(u, v, 14, 420);
                    let n = fbm(u, v, 12, 421);
                    let base = lerp3([0.38, 0.39, 0.40], [0.66, 0.65, 0.61], cid * 0.7 + n * 0.3);
                    let groove = (edge * 4.2).clamp(0.45, 1.0);
                    grid[y * TEX_SIZE + x] = Px::solid(
                        [base[0] * groove, base[1] * groove, base[2] * groove],
                        0.25 + groove * 0.45,
                        0.76,
                        0.0,
                    );
                }
            }
        }
        tile::WATER => {
            for y in 0..TEX_SIZE {
                for x in 0..TEX_SIZE {
                    let u = x as f32 / TEX_SIZE as f32;
                    let v = y as f32 / TEX_SIZE as f32;
                    let (_, edge, _) = voronoi(u, v, 7, 500);
                    let n = fbm(u, v, 6, 501);
                    let caustic = (1.0 - (edge * 3.2).clamp(0.0, 1.0)).powi(2);
                    let mut col = lerp3([0.04, 0.28, 0.62], [0.10, 0.56, 0.88], n);
                    col = lerp3(col, [0.58, 0.92, 1.0], caustic * 0.55);
                    grid[y * TEX_SIZE + x] = Px::solid(col, 0.4 + caustic * 0.3, 0.08, caustic * 0.18);
                }
            }
        }
        tile::FIRE => {
            for y in 0..TEX_SIZE {
                for x in 0..TEX_SIZE {
                    let u = x as f32 / TEX_SIZE as f32;
                    let v = y as f32 / TEX_SIZE as f32;
                    let (_, edge, cid) = voronoi(u, v, 8, 520);
                    let n = fbm(u, v, 8, 521);
                    let crack = (1.0 - (edge * 3.8).clamp(0.0, 1.0)).powf(1.4);
                    let crust = lerp3([0.14, 0.05, 0.03], [0.32, 0.09, 0.04], cid * n);
                    let magma = lerp3([0.98, 0.30, 0.03], [1.0, 0.88, 0.28], crack);
                    let col = lerp3(crust, magma, (crack * 0.85 + 0.22).clamp(0.0, 1.0));
                    grid[y * TEX_SIZE + x] =
                        Px::solid(col, 0.35 + (1.0 - crack) * 0.35, 0.55, 0.35 + crack * 0.65);
                }
            }
        }
        tile::ICE | tile::ICE_WALL_NW | tile::ICE_WALL_NE | tile::ICE_WALL_SE | tile::ICE_WALL_SW => {
            for y in 0..TEX_SIZE {
                for x in 0..TEX_SIZE {
                    let u = x as f32 / TEX_SIZE as f32;
                    let v = y as f32 / TEX_SIZE as f32;
                    let px = x as f32 + 0.5;
                    let py = y as f32 + 0.5;
                    let (_, edge, _) = voronoi(u, v, 5, 600);
                    let n = fbm(u, v, 8, 601);
                    let frost_line = (1.0 - (edge * 6.0).clamp(0.0, 1.0)) * 0.45;
                    let sheen = ((u + v) * std::f32::consts::TAU * 2.0).sin() * 0.06 + 0.06;
                    let mut col = lerp3([0.56, 0.84, 0.96], [0.84, 0.96, 1.0], n + frost_line + sheen);
                    let mut h = 0.5 + frost_line * 0.2;
                    let mut rough = 0.09;

                    // Diagonal bumper rail for ice corners
                    // In MSCC:
                    // NW has solid walls on North & West (deflects N->E, W->S -> diagonal across NW corner or SE?)
                    // Wait: IceWallNW blocks entry from S/E or N/W? In OBJ32_4, IceWallSE has walls on S & E, etc.
                    let rail = match id {
                        tile::ICE_WALL_NW => Some(((0.0, 114.0), (114.0, 0.0), px + py < 114.0)),
                        tile::ICE_WALL_NE => {
                            Some(((14.0, 0.0), (128.0, 114.0), (128.0 - px) + py < 114.0))
                        }
                        tile::ICE_WALL_SE => Some((
                            (14.0, 128.0),
                            (128.0, 14.0),
                            (128.0 - px) + (128.0 - py) < 114.0,
                        )),
                        tile::ICE_WALL_SW => {
                            Some(((0.0, 14.0), (114.0, 128.0), px + (128.0 - py) < 114.0))
                        }
                        _ => None,
                    };
                    if let Some((a, b, behind)) = rail {
                        if behind {
                            col = lerp3([0.24, 0.34, 0.46], [0.38, 0.52, 0.66], n);
                            h = 0.85;
                            rough = 0.35;
                        }
                        let d_rail = sd_segment(px, py, a.0, a.1, b.0, b.1, 7.0);
                        let cov = smooth_cov(d_rail);
                        if cov > 0.0 {
                            col = lerp3(col, [0.82, 0.92, 1.0], cov);
                            h += cov * 0.35;
                        }
                    }

                    grid[y * TEX_SIZE + x] = Px::solid(col, h, rough, 0.06);
                }
            }
        }
        tile::FORCE_N | tile::FORCE_S | tile::FORCE_E | tile::FORCE_W => {
            let dir = match id {
                tile::FORCE_N => Dir::North,
                tile::FORCE_S => Dir::South,
                tile::FORCE_E => Dir::East,
                _ => Dir::West,
            };
            for y in 0..TEX_SIZE {
                for x in 0..TEX_SIZE {
                    let px = x as f32 + 0.5;
                    let py = y as f32 + 0.5;
                    let (rx, ry) = rotate_uv(px, py, dir);
                    let u = rx / 128.0;
                    let v = ry / 128.0;
                    let tread = ((v * 16.0).fract() - 0.5).abs();
                    let mut col = lerp3([0.05, 0.24, 0.18], [0.08, 0.36, 0.26], tread * 2.0);
                    let mut emit = 0.10;
                    let mut h = 0.4 + tread * 0.15;
                    // Twin glowing neon chevrons pointing North in rotated space
                    for cy in [38.0f32, 86.0f32] {
                        let d1 = sd_segment(rx, ry, 64.0, cy - 16.0, 30.0, cy + 12.0, 5.5);
                        let d2 = sd_segment(rx, ry, 64.0, cy - 16.0, 98.0, cy + 12.0, 5.5);
                        let cov = smooth_cov(d1.min(d2));
                        if cov > 0.0 {
                            col = lerp3(col, [0.22, 1.0, 0.64], cov);
                            emit += cov * 0.75;
                            h += cov * 0.2;
                        }
                    }
                    // Side guide rails
                    if !(12.0..=116.0).contains(&u.mul_add(128.0, 0.0)) {
                        col = [0.22, 0.26, 0.30];
                        emit = 0.0;
                        h = 0.72;
                    }
                    grid[y * TEX_SIZE + x] = Px::solid(col, h, 0.25, emit.min(1.0));
                }
            }
        }
        tile::FORCE_RANDOM => {
            for y in 0..TEX_SIZE {
                for x in 0..TEX_SIZE {
                    let u = x as f32 / TEX_SIZE as f32;
                    let v = y as f32 / TEX_SIZE as f32;
                    let n1 = fbm(u, v, 8, 650);
                    let n2 = fbm(v, u, 8, 651);
                    let col = [
                        0.20 + 0.75 * (n1 * 6.28).sin().abs(),
                        0.25 + 0.70 * (n2 * 6.28 + 2.0).sin().abs(),
                        0.35 + 0.65 * ((n1 + n2) * 4.5).cos().abs(),
                    ];
                    grid[y * TEX_SIZE + x] = Px::solid(col, 0.45 + n1 * 0.2, 0.22, 0.52);
                }
            }
        }
        tile::BLOCK | tile::BLOCK_N | tile::BLOCK_W | tile::BLOCK_S | tile::BLOCK_E => {
            // Warm heavy crate / movable sandstone-brass block
            for y in 0..TEX_SIZE {
                for x in 0..TEX_SIZE {
                    let u = x as f32 / TEX_SIZE as f32;
                    let v = y as f32 / TEX_SIZE as f32;
                    let px = x as f32 + 0.5;
                    let py = y as f32 + 0.5;
                    let n = fbm(u, v, 8, 700);
                    let mut col = lerp3([0.56, 0.41, 0.24], [0.74, 0.57, 0.35], n);
                    let frame = sd_rbox(px, py, 64.0, 64.0, 56.0, 56.0, 6.0);
                    let inner = sd_rbox(px, py, 64.0, 64.0, 42.0, 42.0, 4.0);
                    let mut h = 0.6 + n * 0.12;
                    if frame > -2.0 {
                        col = [0.30, 0.22, 0.13];
                        h = 0.35;
                    } else if inner > 0.0 {
                        col = lerp3(col, [0.46, 0.34, 0.20], 0.45);
                        h = 0.78;
                    }
                    // Diagonal reinforcement cross-bars
                    let diag1 = sd_segment(px, py, 24.0, 24.0, 104.0, 104.0, 5.0);
                    let diag2 = sd_segment(px, py, 104.0, 24.0, 24.0, 104.0, 5.0);
                    let dc = smooth_cov(diag1.min(diag2));
                    if dc > 0.0 && inner < 2.0 {
                        col = lerp3(col, [0.66, 0.50, 0.30], dc * 0.65);
                        h += dc * 0.15;
                    }
                    grid[y * TEX_SIZE + x] = Px::solid(col, h, 0.58, 0.0);
                }
            }
        }
        tile::EXIT | tile::EXIT_2 | tile::EXIT_3 => {
            fill_floor_base(grid, [0.14, 0.18, 0.30], [0.22, 0.28, 0.44], 0.25, 720);
            for y in 0..TEX_SIZE {
                for x in 0..TEX_SIZE {
                    let px = x as f32 + 0.5;
                    let py = y as f32 + 0.5;
                    let r = ((px - 64.0).powi(2) + (py - 64.0).powi(2)).sqrt();
                    let ring = ((r * 0.28).sin() * 0.5 + 0.5).powi(2);
                    if r < 52.0 {
                        let c = smooth_cov(r - 50.0);
                        let portal = lerp3([0.10, 0.52, 1.0], [0.65, 0.96, 1.0], ring);
                        grid[y * TEX_SIZE + x].blend_over(
                            Px::solid(portal, 0.6 + ring * 0.2, 0.12, 0.55 + ring * 0.45),
                            c,
                        );
                    }
                }
            }
        }
        tile::BLUE_DOOR | tile::RED_DOOR | tile::GREEN_DOOR | tile::YELLOW_DOOR => {
            let accent = match id {
                tile::BLUE_DOOR => [0.16, 0.56, 1.0],
                tile::RED_DOOR => [0.96, 0.20, 0.22],
                tile::GREEN_DOOR => [0.18, 0.88, 0.38],
                _ => [1.0, 0.82, 0.14],
            };
            fill_wall_top_or_side(
                grid,
                [accent[0] * 0.45, accent[1] * 0.45, accent[2] * 0.45],
                accent,
                false,
                740 + id as u32,
            );
            for y in 0..TEX_SIZE {
                for x in 0..TEX_SIZE {
                    let px = x as f32 + 0.5;
                    let py = y as f32 + 0.5;
                    // Keyhole emblem in center
                    let d_head = sd_circle(px, py, 64.0, 54.0, 12.0);
                    let d_slot = sd_rbox(px, py, 64.0, 72.0, 6.0, 14.0, 2.0);
                    let cov = smooth_cov(d_head.min(d_slot));
                    if cov > 0.0 {
                        grid[y * TEX_SIZE + x].blend_over(
                            Px::solid([0.08, 0.09, 0.12], 0.15, 0.25, 0.25),
                            cov,
                        );
                    }
                    let d_ring = (sd_circle(px, py, 64.0, 62.0, 28.0)).abs() - 3.0;
                    let rc = smooth_cov(d_ring);
                    if rc > 0.0 {
                        grid[y * TEX_SIZE + x]
                            .blend_over(Px::solid(accent, 0.85, 0.20, 0.75), rc);
                    }
                }
            }
        }
        tile::SOCKET => {
            fill_wall_top_or_side(grid, [0.24, 0.26, 0.30], [0.40, 0.43, 0.48], false, 760);
            for y in 0..TEX_SIZE {
                for x in 0..TEX_SIZE {
                    let px = x as f32 + 0.5;
                    let py = y as f32 + 0.5;
                    let chip_box = sd_rbox(px, py, 64.0, 64.0, 24.0, 24.0, 4.0);
                    // Gold pins
                    for i in -2..=2 {
                        let off = i as f32 * 9.0;
                        let pin_h = sd_rbox(px, py, 64.0 + off, 64.0, 2.2, 34.0, 1.0);
                        let pin_v = sd_rbox(px, py, 64.0, 64.0 + off, 34.0, 2.2, 1.0);
                        let pc = smooth_cov(pin_h.min(pin_v));
                        if pc > 0.0 {
                            grid[y * TEX_SIZE + x].blend_over(
                                Px::solid([0.96, 0.78, 0.22], 0.75, 0.22, 0.25),
                                pc,
                            );
                        }
                    }
                    let cc = smooth_cov(chip_box);
                    if cc > 0.0 {
                        grid[y * TEX_SIZE + x].blend_over(
                            Px::solid([0.08, 0.22, 0.18], 0.85, 0.25, 0.45),
                            cc,
                        );
                    }
                }
            }
        }
        tile::TOGGLE_WALL | tile::TOGGLE_FLOOR => {
            let is_wall = id == tile::TOGGLE_WALL;
            fill_floor_base(grid, [0.34, 0.36, 0.40], [0.46, 0.49, 0.54], 0.42, 770);
            let trim = if is_wall {
                [0.20, 0.94, 0.42]
            } else {
                [0.14, 0.55, 0.30]
            };
            for y in 0..TEX_SIZE {
                for x in 0..TEX_SIZE {
                    let px = x as f32 + 0.5;
                    let py = y as f32 + 0.5;
                    let border = (sd_rbox(px, py, 64.0, 64.0, 50.0, 50.0, 6.0)).abs() - 4.5;
                    let dashed = (((px + py) * 0.22).sin() > -0.2) as i32 as f32;
                    let cov = smooth_cov(border) * dashed;
                    if cov > 0.0 {
                        grid[y * TEX_SIZE + x].blend_over(
                            Px::solid(trim, if is_wall { 0.85 } else { 0.35 }, 0.25, if is_wall { 0.75 } else { 0.22 }),
                            cov,
                        );
                    }
                }
            }
        }
        tile::TOGGLE_BUTTON | tile::CLONE_BUTTON | tile::TRAP_BUTTON | tile::TANK_BUTTON => {
            fill_floor_base(grid, [0.44, 0.47, 0.52], [0.55, 0.58, 0.64], 0.44, 780);
            let btn_col = match id {
                tile::TOGGLE_BUTTON => [0.16, 0.92, 0.36],
                tile::CLONE_BUTTON => [0.96, 0.18, 0.20],
                tile::TRAP_BUTTON => [0.72, 0.46, 0.18],
                _ => [0.20, 0.58, 1.0],
            };
            for y in 0..TEX_SIZE {
                for x in 0..TEX_SIZE {
                    let px = x as f32 + 0.5;
                    let py = y as f32 + 0.5;
                    let rim = sd_circle(px, py, 64.0, 64.0, 32.0);
                    let cap = sd_circle(px, py, 64.0, 64.0, 23.0);
                    let rc = smooth_cov(rim);
                    if rc > 0.0 {
                        grid[y * TEX_SIZE + x].blend_over(
                            Px::solid([0.18, 0.20, 0.24], 0.55, 0.35, 0.0),
                            rc,
                        );
                    }
                    let cc = smooth_cov(cap);
                    if cc > 0.0 {
                        let dome = (1.0 - ((px - 58.0).powi(2) + (py - 58.0).powi(2)).sqrt() / 34.0)
                            .clamp(0.4, 1.15);
                        grid[y * TEX_SIZE + x].blend_over(
                            Px::solid(
                                [
                                    (btn_col[0] * dome).min(1.0),
                                    (btn_col[1] * dome).min(1.0),
                                    (btn_col[2] * dome).min(1.0),
                                ],
                                0.85,
                                0.20,
                                0.55,
                            ),
                            cc,
                        );
                    }
                }
            }
        }
        tile::TELEPORT => {
            fill_floor_base(grid, [0.22, 0.26, 0.38], [0.30, 0.36, 0.50], 0.35, 790);
            for y in 0..TEX_SIZE {
                for x in 0..TEX_SIZE {
                    let px = x as f32 + 0.5;
                    let py = y as f32 + 0.5;
                    let r = ((px - 64.0).powi(2) + (py - 64.0).powi(2)).sqrt();
                    for (rad, emit) in [(44.0, 0.65), (28.0, 0.85), (12.0, 1.0)] {
                        let d = (r - rad).abs() - 3.5;
                        let c = smooth_cov(d);
                        if c > 0.0 {
                            grid[y * TEX_SIZE + x].blend_over(
                                Px::solid([0.24, 0.82, 1.0], 0.72, 0.14, emit),
                                c,
                            );
                        }
                    }
                }
            }
        }
        tile::TRAP => {
            fill_floor_base(grid, [0.36, 0.32, 0.26], [0.48, 0.42, 0.34], 0.55, 800);
            for y in 0..TEX_SIZE {
                for x in 0..TEX_SIZE {
                    let px = x as f32 + 0.5;
                    let py = y as f32 + 0.5;
                    let pit = sd_circle(px, py, 64.0, 64.0, 42.0);
                    let ring = pit.abs() - 5.0;
                    if pit < 0.0 {
                        grid[y * TEX_SIZE + x].blend_over(
                            Px::solid([0.12, 0.10, 0.08], 0.10, 0.75, 0.0),
                            smooth_cov(pit),
                        );
                    }
                    let rc = smooth_cov(ring);
                    if rc > 0.0 {
                        grid[y * TEX_SIZE + x].blend_over(
                            Px::solid([0.74, 0.56, 0.24], 0.75, 0.32, 0.0),
                            rc,
                        );
                    }
                    // Steel teeth pointing inward
                    for k in 0..8 {
                        let ang = k as f32 * std::f32::consts::FRAC_PI_4;
                        let ax = 64.0 + ang.cos() * 40.0;
                        let ay = 64.0 + ang.sin() * 40.0;
                        let bx = 64.0 + ang.cos() * 22.0;
                        let by = 64.0 + ang.sin() * 22.0;
                        let tc = smooth_cov(sd_segment(px, py, ax, ay, bx, by, 3.2));
                        if tc > 0.0 {
                            grid[y * TEX_SIZE + x].blend_over(
                                Px::solid([0.82, 0.84, 0.88], 0.82, 0.24, 0.0),
                                tc,
                            );
                        }
                    }
                }
            }
        }
        tile::CLONE_MACHINE => {
            fill_wall_top_or_side(grid, [0.30, 0.32, 0.38], [0.48, 0.52, 0.60], false, 810);
            for y in 0..TEX_SIZE {
                for x in 0..TEX_SIZE {
                    let px = x as f32 + 0.5;
                    let py = y as f32 + 0.5;
                    let chamber = sd_circle(px, py, 64.0, 64.0, 36.0);
                    if chamber < 1.0 {
                        grid[y * TEX_SIZE + x].blend_over(
                            Px::solid([0.92, 0.22, 0.26], 0.80, 0.16, 0.80),
                            smooth_cov(chamber),
                        );
                    }
                    let cross1 = sd_rbox(px, py, 64.0, 64.0, 24.0, 5.0, 2.0);
                    let cross2 = sd_rbox(px, py, 64.0, 64.0, 5.0, 24.0, 2.0);
                    let cc = smooth_cov(cross1.min(cross2));
                    if cc > 0.0 {
                        grid[y * TEX_SIZE + x].blend_over(
                            Px::solid([1.0, 0.92, 0.88], 0.92, 0.15, 0.95),
                            cc,
                        );
                    }
                }
            }
        }
        tile::HINT => {
            fill_floor_base(grid, [0.38, 0.42, 0.50], [0.50, 0.55, 0.64], 0.40, 820);
            for y in 0..TEX_SIZE {
                for x in 0..TEX_SIZE {
                    let px = x as f32 + 0.5;
                    let py = y as f32 + 0.5;
                    let pad = sd_rbox(px, py, 64.0, 64.0, 38.0, 38.0, 10.0);
                    if pad < 1.0 {
                        grid[y * TEX_SIZE + x].blend_over(
                            Px::solid([0.12, 0.42, 0.82], 0.65, 0.22, 0.38),
                            smooth_cov(pad),
                        );
                    }
                    // '?' glyph
                    let top_arc = (sd_circle(px, py, 64.0, 48.0, 14.0)).abs() - 4.5;
                    let stem = sd_segment(px, py, 74.0, 54.0, 64.0, 72.0, 4.5);
                    let dot = sd_circle(px, py, 64.0, 88.0, 5.2);
                    let q_cov = if py > 54.0 && px < 60.0 {
                        smooth_cov(stem.min(dot))
                    } else {
                        smooth_cov(top_arc.min(stem).min(dot))
                    };
                    if q_cov > 0.0 {
                        grid[y * TEX_SIZE + x].blend_over(
                            Px::solid([0.96, 0.98, 1.0], 0.88, 0.18, 0.92),
                            q_cov,
                        );
                    }
                }
            }
        }
        tile::PANEL_N | tile::PANEL_W | tile::PANEL_S | tile::PANEL_E | tile::PANEL_SE => {
            fill_floor_base(grid, [0.46, 0.49, 0.54], [0.58, 0.61, 0.67], 0.44, 101);
            for y in 0..TEX_SIZE {
                for x in 0..TEX_SIZE {
                    let px = x as f32 + 0.5;
                    let py = y as f32 + 0.5;
                    let mut d = 999.0f32;
                    if matches!(id, tile::PANEL_N) {
                        d = d.min(sd_rbox(px, py, 64.0, 6.0, 62.0, 5.0, 2.0));
                    }
                    if matches!(id, tile::PANEL_S | tile::PANEL_SE) {
                        d = d.min(sd_rbox(px, py, 64.0, 122.0, 62.0, 5.0, 2.0));
                    }
                    if matches!(id, tile::PANEL_W) {
                        d = d.min(sd_rbox(px, py, 6.0, 64.0, 5.0, 62.0, 2.0));
                    }
                    if matches!(id, tile::PANEL_E | tile::PANEL_SE) {
                        d = d.min(sd_rbox(px, py, 122.0, 64.0, 5.0, 62.0, 2.0));
                    }
                    let c = smooth_cov(d);
                    if c > 0.0 {
                        grid[y * TEX_SIZE + x].blend_over(
                            Px::solid([0.32, 0.88, 1.0], 0.95, 0.15, 0.72),
                            c,
                        );
                    }
                }
            }
        }
        // --- TRANSPARENT SPRITE ITEMS & HAZARDS ---
        tile::IC_CHIP => render_ic_chip_sprite(grid),
        tile::BOMB => render_bomb_sprite(grid),
        tile::THIEF => render_thief_sprite(grid),
        tile::BLUE_KEY | tile::RED_KEY | tile::GREEN_KEY | tile::YELLOW_KEY => {
            render_key_sprite(id, grid)
        }
        tile::FLIPPER | tile::FIRE_BOOTS | tile::ICE_SKATES | tile::SUCTION_BOOTS => {
            render_boot_sprite(id, grid)
        }
        tile::CHIP_N | tile::CHIP_W | tile::CHIP_S | tile::CHIP_E => {
            render_chip_sprite(Dir::from_low_bits(id), false, grid)
        }
        tile::SWIM_N | tile::SWIM_W | tile::SWIM_S | tile::SWIM_E => {
            render_chip_sprite(Dir::from_low_bits(id), true, grid)
        }
        tile::CHIP_EXIT => render_chip_sprite(Dir::South, false, grid),
        tile::CHIP_SPLASH | tile::CHIP_BURNED | tile::CHIP_BOMBED => {
            render_chip_death_sprite(id, grid)
        }
        LAYER_DECAL_SCORCH | LAYER_DECAL_SPLASH | LAYER_DECAL_SLIME | LAYER_DECAL_FROST => {
            render_decal(id, grid)
        }
        _ if monster_kind(id).is_some() => {
            render_monster_sprite(monster_kind(id).unwrap(), Dir::from_low_bits(id), grid);
        }
        _ => {
            fill_floor_base(grid, [0.46, 0.49, 0.54], [0.58, 0.61, 0.67], 0.44, 101);
        }
    }
}

fn render_ic_chip_sprite(grid: &mut [Px]) {
    for y in 0..TEX_SIZE {
        for x in 0..TEX_SIZE {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let mut out = Px::TRANSPARENT;
            // Golden gull-wing pins along left & right sides
            for i in -3..=3 {
                let py_pin = 66.0 + i as f32 * 11.0;
                let pin = sd_rbox(px, py, 64.0, py_pin, 44.0, 3.0, 1.2);
                out.blend_over(
                    Px::solid([0.98, 0.80, 0.24], 0.55, 0.20, 0.20),
                    smooth_cov(pin),
                );
            }
            // Dark ceramic DIP package body
            let body = sd_rbox(px, py, 64.0, 66.0, 30.0, 42.0, 6.0);
            out.blend_over(
                Px::solid([0.13, 0.16, 0.20], 0.80, 0.32, 0.05),
                smooth_cov(body),
            );
            // Glowing emerald-cyan silicon wafer core + circuit traces
            let die = sd_rbox(px, py, 64.0, 66.0, 18.0, 26.0, 4.0);
            let trace = (((px * 0.6).sin() * (py * 0.6).cos()) * 0.5 + 0.5).clamp(0.0, 1.0);
            let die_col = lerp3([0.08, 0.78, 0.55], [0.35, 1.0, 0.92], trace);
            out.blend_over(Px::solid(die_col, 0.92, 0.15, 0.85), smooth_cov(die));
            // Top orientation notch
            let notch = sd_circle(px, py, 64.0, 26.0, 6.0);
            out.blend_over(
                Px::solid([0.96, 0.84, 0.30], 0.88, 0.20, 0.60),
                smooth_cov(notch),
            );
            grid[y * TEX_SIZE + x] = out;
        }
    }
}

fn render_bomb_sprite(grid: &mut [Px]) {
    for y in 0..TEX_SIZE {
        for x in 0..TEX_SIZE {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let mut out = Px::TRANSPARENT;
            // Fuse cord & bright spark
            let fuse = sd_segment(px, py, 68.0, 38.0, 88.0, 18.0, 3.2);
            out.blend_over(
                Px::solid([0.76, 0.62, 0.38], 0.60, 0.75, 0.0),
                smooth_cov(fuse),
            );
            // Iron sphere
            let sphere = sd_circle(px, py, 62.0, 74.0, 34.0);
            let spec = (1.0 - ((px - 49.0).powi(2) + (py - 60.0).powi(2)).sqrt() / 26.0)
                .clamp(0.0, 1.0)
                .powi(2);
            let col = lerp3([0.12, 0.14, 0.18], [0.58, 0.64, 0.74], spec);
            out.blend_over(Px::solid(col, 0.55 + spec * 0.4, 0.22, 0.0), smooth_cov(sphere));
            // Neck cap
            let cap = sd_rbox(px, py, 66.0, 40.0, 11.0, 6.0, 2.0);
            out.blend_over(
                Px::solid([0.28, 0.31, 0.36], 0.75, 0.30, 0.0),
                smooth_cov(cap),
            );
            // Glowing fuse spark
            let spark = sd_circle(px, py, 90.0, 17.0, 9.0);
            out.blend_over(
                Px::solid([1.0, 0.78, 0.18], 0.95, 0.10, 1.0),
                smooth_cov(spark),
            );
            grid[y * TEX_SIZE + x] = out;
        }
    }
}

fn render_thief_sprite(grid: &mut [Px]) {
    for y in 0..TEX_SIZE {
        for x in 0..TEX_SIZE {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let mut out = Px::TRANSPARENT;
            // Trenchcoat cloak
            let cloak = sd_rbox(px, py, 64.0, 86.0, 28.0, 28.0, 12.0);
            out.blend_over(
                Px::solid([0.16, 0.14, 0.22], 0.70, 0.65, 0.0),
                smooth_cov(cloak),
            );
            // Fedora brim + crown
            let head = sd_circle(px, py, 64.0, 48.0, 15.0);
            out.blend_over(
                Px::solid([0.22, 0.20, 0.28], 0.80, 0.55, 0.0),
                smooth_cov(head),
            );
            let brim = sd_rbox(px, py, 64.0, 38.0, 32.0, 5.0, 2.5);
            let crown = sd_rbox(px, py, 64.0, 27.0, 18.0, 11.0, 4.0);
            out.blend_over(
                Px::solid([0.10, 0.09, 0.14], 0.88, 0.50, 0.0),
                smooth_cov(brim.min(crown)),
            );
            // Glowing mischievous eyes
            let e1 = sd_circle(px, py, 57.0, 48.0, 3.2);
            let e2 = sd_circle(px, py, 71.0, 48.0, 3.2);
            out.blend_over(
                Px::solid([1.0, 0.30, 0.75], 0.92, 0.12, 0.95),
                smooth_cov(e1.min(e2)),
            );
            grid[y * TEX_SIZE + x] = out;
        }
    }
}

fn render_key_sprite(id: u8, grid: &mut [Px]) {
    let col = match id {
        tile::BLUE_KEY => [0.18, 0.62, 1.0],
        tile::RED_KEY => [1.0, 0.22, 0.26],
        tile::GREEN_KEY => [0.20, 0.94, 0.42],
        _ => [1.0, 0.84, 0.16],
    };
    for y in 0..TEX_SIZE {
        for x in 0..TEX_SIZE {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let mut out = Px::TRANSPARENT;
            let bow_outer = sd_circle(px, py, 64.0, 38.0, 21.0);
            let bow_hole = sd_circle(px, py, 64.0, 38.0, 9.0);
            let shaft = sd_rbox(px, py, 64.0, 76.0, 6.5, 28.0, 2.5);
            let tooth1 = sd_rbox(px, py, 74.0, 86.0, 10.0, 4.5, 1.5);
            let tooth2 = sd_rbox(px, py, 76.0, 98.0, 12.0, 4.5, 1.5);
            let d = bow_outer.max(-bow_hole).min(shaft).min(tooth1).min(tooth2);
            let cov = smooth_cov(d);
            if cov > 0.0 {
                let glint = (((px - py) * 0.08).sin() * 0.2 + 0.95).clamp(0.7, 1.25);
                out.blend_over(
                    Px::solid(
                        [
                            (col[0] * glint).min(1.0),
                            (col[1] * glint).min(1.0),
                            (col[2] * glint).min(1.0),
                        ],
                        0.85,
                        0.16,
                        0.55,
                    ),
                    cov,
                );
            }
            grid[y * TEX_SIZE + x] = out;
        }
    }
}

fn render_boot_sprite(id: u8, grid: &mut [Px]) {
    let (main_col, trim_col, emit) = match id {
        tile::FLIPPER => ([0.12, 0.76, 0.96], [0.06, 0.40, 0.72], 0.30),
        tile::FIRE_BOOTS => ([0.96, 0.32, 0.10], [1.0, 0.80, 0.22], 0.55),
        tile::ICE_SKATES => ([0.88, 0.94, 1.0], [0.36, 0.74, 0.98], 0.30),
        _ => ([0.22, 0.84, 0.44], [0.95, 0.74, 0.18], 0.30),
    };
    for y in 0..TEX_SIZE {
        for x in 0..TEX_SIZE {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let mut out = Px::TRANSPARENT;
            let cuff = sd_rbox(px, py, 54.0, 52.0, 16.0, 26.0, 6.0);
            let foot = sd_rbox(px, py, 68.0, 84.0, 30.0, 14.0, 7.0);
            let sole = sd_rbox(px, py, 68.0, 98.0, 33.0, 5.5, 2.5);
            out.blend_over(
                Px::solid(main_col, 0.78, 0.28, emit * 0.6),
                smooth_cov(cuff.min(foot)),
            );
            out.blend_over(Px::solid(trim_col, 0.88, 0.18, emit), smooth_cov(sole));
            if id == tile::ICE_SKATES {
                let blade = sd_rbox(px, py, 68.0, 106.0, 36.0, 3.0, 1.0);
                out.blend_over(
                    Px::solid([0.82, 0.92, 1.0], 0.92, 0.08, 0.40),
                    smooth_cov(blade),
                );
            }
            grid[y * TEX_SIZE + x] = out;
        }
    }
}

fn render_chip_sprite(dir: Dir, swimming: bool, grid: &mut [Px]) {
    for y in 0..TEX_SIZE {
        for x in 0..TEX_SIZE {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            if swimming && py > 82.0 {
                // Lower half submerged in water with glowing ripple ring
                let rip = (sd_rbox(px, py, 64.0, 80.0, 34.0, 8.0, 4.0)).abs() - 2.5;
                let mut out = Px::TRANSPARENT;
                out.blend_over(
                    Px::solid([0.65, 0.94, 1.0], 0.60, 0.12, 0.45),
                    smooth_cov(rip),
                );
                grid[y * TEX_SIZE + x] = out;
                continue;
            }
            let mut out = Px::TRANSPARENT;
            // Sneakers / legs
            if !swimming {
                let leg_l = sd_rbox(px, py, 53.0, 102.0, 8.0, 16.0, 4.0);
                let leg_r = sd_rbox(px, py, 75.0, 102.0, 8.0, 16.0, 4.0);
                out.blend_over(
                    Px::solid([0.16, 0.34, 0.72], 0.65, 0.55, 0.0),
                    smooth_cov(leg_l.min(leg_r)),
                );
                let shoe_l = sd_rbox(px, py, 52.0, 116.0, 10.0, 6.0, 3.0);
                let shoe_r = sd_rbox(px, py, 76.0, 116.0, 10.0, 6.0, 3.0);
                out.blend_over(
                    Px::solid([0.92, 0.24, 0.20], 0.72, 0.38, 0.0),
                    smooth_cov(shoe_l.min(shoe_r)),
                );
            }
            // Iconic red tech-jacket torso + yellow chest badge
            let torso = sd_rbox(px, py, 64.0, 74.0, 22.0, 22.0, 9.0);
            out.blend_over(
                Px::solid([0.88, 0.20, 0.22], 0.80, 0.42, 0.05),
                smooth_cov(torso),
            );
            // Arms
            let arm_l = sd_rbox(px, py, 38.0, 74.0, 6.5, 16.0, 3.5);
            let arm_r = sd_rbox(px, py, 90.0, 74.0, 6.5, 16.0, 3.5);
            out.blend_over(
                Px::solid([0.78, 0.16, 0.18], 0.74, 0.44, 0.0),
                smooth_cov(arm_l.min(arm_r)),
            );
            // Head & hair
            let head = sd_circle(px, py, 64.0, 38.0, 19.0);
            let skin = [0.96, 0.78, 0.64];
            let hair = [0.42, 0.24, 0.12];
            if dir == Dir::North {
                out.blend_over(Px::solid(hair, 0.88, 0.55, 0.0), smooth_cov(head));
                // Backpack with glowing cyan status bar on back
                let pack = sd_rbox(px, py, 64.0, 74.0, 15.0, 16.0, 5.0);
                out.blend_over(
                    Px::solid([0.22, 0.28, 0.38], 0.90, 0.35, 0.0),
                    smooth_cov(pack),
                );
                let led = sd_rbox(px, py, 64.0, 68.0, 9.0, 3.0, 1.5);
                out.blend_over(
                    Px::solid([0.25, 0.95, 1.0], 0.95, 0.12, 0.90),
                    smooth_cov(led),
                );
            } else {
                out.blend_over(Px::solid(skin, 0.86, 0.48, 0.0), smooth_cov(head));
                // Hair cap
                let hair_cap = sd_rbox(px, py, 64.0, 24.0, 20.0, 9.0, 6.0);
                out.blend_over(
                    Px::solid(hair, 0.90, 0.52, 0.0),
                    smooth_cov(hair_cap.max(head)),
                );
                // Nerd-hero visor / glasses shifted by facing direction
                let shift = match dir {
                    Dir::East => 6.0,
                    Dir::West => -6.0,
                    _ => 0.0,
                };
                let visor = sd_rbox(px, py, 64.0 + shift, 38.0, 14.0, 5.5, 2.5);
                out.blend_over(
                    Px::solid([0.20, 0.88, 1.0], 0.94, 0.10, 0.75),
                    smooth_cov(visor),
                );
                let badge = sd_circle(px, py, 64.0 + shift * 0.6, 70.0, 5.5);
                out.blend_over(
                    Px::solid([1.0, 0.84, 0.20], 0.88, 0.22, 0.45),
                    smooth_cov(badge),
                );
            }
            grid[y * TEX_SIZE + x] = out;
        }
    }
}

fn render_chip_death_sprite(id: u8, grid: &mut [Px]) {
    let (core_col, outer_col) = match id {
        tile::CHIP_SPLASH => ([0.78, 0.96, 1.0], [0.14, 0.58, 0.96]),
        tile::CHIP_BURNED => ([1.0, 0.86, 0.25], [0.95, 0.26, 0.05]),
        _ => ([1.0, 0.95, 0.65], [0.95, 0.42, 0.12]),
    };
    for y in 0..TEX_SIZE {
        for x in 0..TEX_SIZE {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let r = ((px - 64.0).powi(2) + (py - 68.0).powi(2)).sqrt();
            let ang = (py - 68.0).atan2(px - 64.0);
            let spikes = (ang * 8.0).sin() * 9.0;
            let d = r - (38.0 + spikes);
            let mut out = Px::TRANSPARENT;
            let cov = smooth_cov(d);
            if cov > 0.0 {
                let t = (1.0 - r / 46.0).clamp(0.0, 1.0);
                out.blend_over(Px::solid(lerp3(outer_col, core_col, t), 0.85, 0.15, 0.90), cov);
            }
            grid[y * TEX_SIZE + x] = out;
        }
    }
}

fn render_monster_sprite(kind: MonsterKind, dir: Dir, grid: &mut [Px]) {
    for y in 0..TEX_SIZE {
        for x in 0..TEX_SIZE {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let (rx, ry) = rotate_uv(px, py, dir);
            let mut out = Px::TRANSPARENT;

            match kind {
                MonsterKind::Bug => {
                    // 6 legs + glossy gold/amber beetle shell + glowing eyes
                    for ly in [50.0, 68.0, 86.0] {
                        let leg = sd_segment(rx, ry, 24.0, ly, 104.0, ly, 3.2);
                        out.blend_over(
                            Px::solid([0.22, 0.15, 0.06], 0.55, 0.45, 0.0),
                            smooth_cov(leg),
                        );
                    }
                    let shell = sd_rbox(rx, ry, 64.0, 70.0, 26.0, 32.0, 18.0);
                    let sheen = (1.0 - ((rx - 56.0).powi(2) + (ry - 62.0).powi(2)).sqrt() / 36.0)
                        .clamp(0.0, 1.0);
                    let col = lerp3([0.55, 0.36, 0.06], [0.98, 0.78, 0.18], sheen);
                    out.blend_over(Px::solid(col, 0.85, 0.18, 0.15), smooth_cov(shell));
                    let head = sd_circle(rx, ry, 64.0, 34.0, 14.0);
                    out.blend_over(
                        Px::solid([0.28, 0.18, 0.08], 0.80, 0.30, 0.0),
                        smooth_cov(head),
                    );
                    let eyes = sd_circle(rx, ry, 57.0, 28.0, 3.5).min(sd_circle(rx, ry, 71.0, 28.0, 3.5));
                    out.blend_over(
                        Px::solid([1.0, 0.24, 0.18], 0.92, 0.10, 0.90),
                        smooth_cov(eyes),
                    );
                }
                MonsterKind::Fireball => {
                    let r = ((rx - 64.0).powi(2) + (ry - 68.0).powi(2)).sqrt();
                    let tail = sd_segment(rx, ry, 64.0, 68.0, 64.0, 108.0, 20.0);
                    let swirl = ((rx * 0.16).sin() + (ry * 0.16).cos()) * 4.5;
                    let d = (r - 28.0 + swirl).min(tail + swirl * 0.6);
                    let cov = smooth_cov(d);
                    if cov > 0.0 {
                        let core = (1.0 - r / 34.0).clamp(0.0, 1.0);
                        let col = lerp3([0.96, 0.22, 0.03], [1.0, 0.96, 0.55], core);
                        out.blend_over(Px::solid(col, 0.85, 0.10, 1.0), cov);
                    }
                }
                MonsterKind::Ball => {
                    let r = sd_circle(px, py, 64.0, 68.0, 32.0);
                    let spec = (1.0 - ((px - 50.0).powi(2) + (py - 52.0).powi(2)).sqrt() / 34.0)
                        .clamp(0.0, 1.0);
                    let col = lerp3([0.74, 0.16, 0.52], [1.0, 0.66, 0.88], spec);
                    out.blend_over(
                        Px::solid(col, 0.65 + spec * 0.35, 0.12, 0.28),
                        smooth_cov(r),
                    );
                }
                MonsterKind::Tank => {
                    let tread_l = sd_rbox(rx, ry, 34.0, 66.0, 10.0, 40.0, 4.0);
                    let tread_r = sd_rbox(rx, ry, 94.0, 66.0, 10.0, 40.0, 4.0);
                    out.blend_over(
                        Px::solid([0.16, 0.18, 0.22], 0.68, 0.60, 0.0),
                        smooth_cov(tread_l.min(tread_r)),
                    );
                    let hull = sd_rbox(rx, ry, 64.0, 68.0, 26.0, 34.0, 7.0);
                    out.blend_over(
                        Px::solid([0.20, 0.48, 0.86], 0.82, 0.30, 0.15),
                        smooth_cov(hull),
                    );
                    let barrel = sd_rbox(rx, ry, 64.0, 30.0, 5.5, 22.0, 2.5);
                    let turret = sd_circle(rx, ry, 64.0, 66.0, 17.0);
                    out.blend_over(
                        Px::solid([0.36, 0.72, 1.0], 0.94, 0.22, 0.35),
                        smooth_cov(barrel.min(turret)),
                    );
                }
                MonsterKind::Glider => {
                    let wing_l = sd_segment(rx, ry, 64.0, 26.0, 20.0, 88.0, 11.0);
                    let wing_r = sd_segment(rx, ry, 64.0, 26.0, 108.0, 88.0, 11.0);
                    let body = sd_segment(rx, ry, 64.0, 22.0, 64.0, 102.0, 10.0);
                    out.blend_over(
                        Px::solid([0.18, 0.88, 0.98], 0.84, 0.16, 0.55),
                        smooth_cov(wing_l.min(wing_r).min(body)),
                    );
                    let cockpit = sd_circle(rx, ry, 64.0, 52.0, 8.0);
                    out.blend_over(
                        Px::solid([1.0, 0.92, 0.35], 0.95, 0.10, 0.90),
                        smooth_cov(cockpit),
                    );
                }
                MonsterKind::Teeth => {
                    let body = sd_circle(px, py, 64.0, 68.0, 32.0);
                    out.blend_over(
                        Px::solid([0.22, 0.74, 0.30], 0.82, 0.36, 0.10),
                        smooth_cov(body),
                    );
                    let mouth = sd_rbox(px, py, 64.0, 80.0, 22.0, 10.0, 4.0);
                    out.blend_over(
                        Px::solid([0.52, 0.08, 0.12], 0.45, 0.40, 0.0),
                        smooth_cov(mouth),
                    );
                    for fx in [48.0, 58.0, 70.0, 80.0] {
                        let fang = sd_rbox(px, py, fx, 75.0, 3.2, 5.5, 1.0);
                        out.blend_over(
                            Px::solid([0.98, 0.98, 0.96], 0.90, 0.18, 0.25),
                            smooth_cov(fang),
                        );
                    }
                    let eyes =
                        sd_circle(px, py, 50.0, 48.0, 7.5).min(sd_circle(px, py, 78.0, 48.0, 7.5));
                    out.blend_over(
                        Px::solid([1.0, 0.22, 0.18], 0.94, 0.12, 0.85),
                        smooth_cov(eyes),
                    );
                }
                MonsterKind::Walker => {
                    let leg1 = sd_segment(px, py, 30.0, 30.0, 98.0, 98.0, 5.5);
                    let leg2 = sd_segment(px, py, 98.0, 30.0, 30.0, 98.0, 5.5);
                    out.blend_over(
                        Px::solid([0.74, 0.78, 0.86], 0.72, 0.26, 0.10),
                        smooth_cov(leg1.min(leg2)),
                    );
                    let core = sd_circle(px, py, 64.0, 64.0, 20.0);
                    out.blend_over(
                        Px::solid([0.28, 0.64, 1.0], 0.92, 0.16, 0.70),
                        smooth_cov(core),
                    );
                }
                MonsterKind::Blob => {
                    let b1 = sd_circle(px, py, 64.0, 72.0, 29.0);
                    let b2 = sd_circle(px, py, 44.0, 82.0, 18.0);
                    let b3 = sd_circle(px, py, 84.0, 80.0, 19.0);
                    let d = b1.min(b2).min(b3);
                    let spec = (1.0 - ((px - 54.0).powi(2) + (py - 58.0).powi(2)).sqrt() / 36.0)
                        .clamp(0.0, 1.0);
                    let col = lerp3([0.12, 0.68, 0.22], [0.58, 1.0, 0.36], spec);
                    out.blend_over(Px::solid(col, 0.75 + spec * 0.25, 0.08, 0.55), smooth_cov(d));
                }
                MonsterKind::Paramecium => {
                    let body = sd_rbox(rx, ry, 64.0, 64.0, 16.0, 42.0, 15.0);
                    out.blend_over(
                        Px::solid([0.86, 0.54, 0.22], 0.82, 0.24, 0.35),
                        smooth_cov(body),
                    );
                    let nuc1 = sd_circle(rx, ry, 64.0, 46.0, 7.0);
                    let nuc2 = sd_circle(rx, ry, 64.0, 80.0, 7.0);
                    out.blend_over(
                        Px::solid([1.0, 0.92, 0.36], 0.92, 0.14, 0.85),
                        smooth_cov(nuc1.min(nuc2)),
                    );
                }
            }

            grid[y * TEX_SIZE + x] = out;
        }
    }
}

fn render_decal(id: u8, grid: &mut [Px]) {
    for y in 0..TEX_SIZE {
        for x in 0..TEX_SIZE {
            let u = x as f32 / TEX_SIZE as f32;
            let v = y as f32 / TEX_SIZE as f32;
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let r = ((px - 64.0).powi(2) + (py - 64.0).powi(2)).sqrt() / 60.0;
            let n = fbm(u, v, 8, 900 + id as u32);
            let falloff = (1.0 - r + (n - 0.5) * 0.35).clamp(0.0, 1.0).powi(2);
            let out = match id {
                LAYER_DECAL_SCORCH => Px {
                        r: 0.06,
                        g: 0.05,
                        b: 0.05,
                        a: (falloff * 0.88).clamp(0.0, 0.88),
                        h: -0.2 * falloff,
                        rough: 0.95,
                        emit: (falloff - 0.55).max(0.0) * 0.6,
                },
                LAYER_DECAL_SPLASH => {
                    let ring = (1.0 - (r - 0.62).abs() * 4.2).clamp(0.0, 1.0);
                    Px {
                        r: 0.45,
                        g: 0.82,
                        b: 1.0,
                        a: ((falloff * 0.35 + ring * 0.55) * (1.0 - r.powi(3))).clamp(0.0, 0.75),
                        h: 0.05,
                        rough: 0.08,
                        emit: ring * 0.25,
                    }
                }
                LAYER_DECAL_SLIME => Px {
                        r: 0.24,
                        g: 0.92,
                        b: 0.28,
                        a: (falloff * 0.65).clamp(0.0, 0.65),
                        h: 0.08,
                        rough: 0.10,
                        emit: falloff * 0.35,
                },
                _ => Px {
                        r: 0.76,
                        g: 0.94,
                        b: 1.0,
                        a: (falloff * 0.55).clamp(0.0, 0.55),
                        h: 0.06,
                        rough: 0.14,
                        emit: 0.15,
                },
            };
            grid[y * TEX_SIZE + x] = out;
        }
    }
}
