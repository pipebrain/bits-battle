//! 3D Visual Physics, Shallow-Water Ripple Solver, Canonical "Clone & Copy" Prototype Plume Bank,
//! Event Particle System, Rigid-Body Debris, Decals, and Smooth Spring Animations.

use crate::assets::{
    LAYER_DECAL_FROST, LAYER_DECAL_SCORCH, LAYER_DECAL_SLIME, LAYER_DECAL_SPLASH,
};
use crate::dat_parser::{BOARD_CELLS, BOARD_SIZE};
use crate::tiles::{Dir, MonsterKind, tile};
use glam::Vec3;

pub const FLUID_SUB: usize = 3;
pub const FLUID_RES: usize = BOARD_SIZE * FLUID_SUB; // 96x96 live wave grid
const FLUID_CELLS: usize = FLUID_RES * FLUID_RES;

/// Maximum GPU particle instances rendered per frame (combines transient event particles + cloned ambient plumes).
pub const MAX_PARTICLES: usize = 6144;
/// Dedicated cap for transient event particles (explosions, splashes, footsteps, pickups) so fire fields never starve them.
pub const MAX_EVENT_PARTICLES: usize = 1536;
pub const MAX_DEBRIS: usize = 384;
pub const MAX_DECALS: usize = 512;

/// Canonical "Clone & Copy" Prototype Physics Counts:
/// Instead of simulating thousands of independent fire/portal/fuse particles across 300+ tiles on the CPU,
/// we step a fixed O(1) bank of 92 prototype particles in local tile space and clone-stamp them with
/// 8-way dihedral rotations/flips + distance LOD onto every visible tile in the camera frustum!
pub const FIRE_PROTOTYPE_COUNT: usize = 8;
pub const FIRE_PROTO_FLAMES: usize = 6;
pub const FIRE_PROTO_SPARKS: usize = 2;
pub const FIRE_PROTO_SMOKE: usize = 1;
pub const FIRE_PROTO_SLOTS: usize = FIRE_PROTO_FLAMES + FIRE_PROTO_SPARKS + FIRE_PROTO_SMOKE; // 9

pub const PORTAL_PROTOTYPE_COUNT: usize = 2;
pub const PORTAL_PROTO_SLOTS: usize = 6;

pub const FUSE_PROTOTYPE_COUNT: usize = 2;
pub const FUSE_PROTO_SLOTS: usize = 4;

#[derive(Debug, Clone)]
pub enum FxEvent {
    ChipMoved {
        from: (i32, i32),
        to: (i32, i32),
        dir: Dir,
        swimming: bool,
        sliding: bool,
    },
    MonsterMoved {
        id: u32,
        kind: MonsterKind,
        from: (i32, i32),
        to: (i32, i32),
        dir: Dir,
    },
    BlockMoved {
        from: (i32, i32),
        to: (i32, i32),
        dir: Dir,
    },
    Splash {
        x: i32,
        y: i32,
        heavy: bool,
    },
    Explosion {
        x: i32,
        y: i32,
    },
    Burned {
        x: i32,
        y: i32,
    },
    ChipCollected {
        x: i32,
        y: i32,
    },
    ItemCollected {
        x: i32,
        y: i32,
        tile: u8,
    },
    DoorOpened {
        x: i32,
        y: i32,
        tile: u8,
    },
    SocketOpened {
        x: i32,
        y: i32,
    },
    Teleported {
        from: (i32, i32),
        to: (i32, i32),
    },
    PopupErupted {
        x: i32,
        y: i32,
    },
    DirtCleared {
        x: i32,
        y: i32,
    },
    ThiefTriggered {
        x: i32,
        y: i32,
    },
    BlockedBump {
        x: i32,
        y: i32,
        dir: Dir,
    },
    CloneSpawned {
        x: i32,
        y: i32,
    },
    LevelWon {
        x: i32,
        y: i32,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum ParticleKind {
    Flame = 0,
    Smoke = 1,
    Spark = 2,
    WaterDrop = 3,
    PortalMote = 4,
    Dust = 5,
}

#[derive(Clone, Copy)]
pub struct Particle {
    pub pos: Vec3,
    pub vel: Vec3,
    pub color: [f32; 4],
    pub size_start: f32,
    pub size_end: f32,
    pub age: f32,
    pub life: f32,
    pub kind: ParticleKind,
    pub seed: f32,
}

impl Default for Particle {
    fn default() -> Self {
        Self {
            pos: Vec3::ZERO,
            vel: Vec3::ZERO,
            color: [1.0; 4],
            size_start: 0.1,
            size_end: 0.05,
            age: 0.0,
            life: 1.0,
            kind: ParticleKind::Flame,
            seed: 0.0,
        }
    }
}

/// Canonical O(1) Prototype Physics Bank for Fire Tiles, Fireballs, Portals, and Bomb Fuses.
pub struct PrototypeFxBank {
    pub fire: [[Particle; FIRE_PROTO_SLOTS]; FIRE_PROTOTYPE_COUNT],
    pub portal: [[Particle; PORTAL_PROTO_SLOTS]; PORTAL_PROTOTYPE_COUNT],
    pub fuse: [[Particle; FUSE_PROTO_SLOTS]; FUSE_PROTOTYPE_COUNT],
}

impl PrototypeFxBank {
    pub fn new(rng: &mut XorShift32) -> Self {
        let mut bank = Self {
            fire: [[Particle::default(); FIRE_PROTO_SLOTS]; FIRE_PROTOTYPE_COUNT],
            portal: [[Particle::default(); PORTAL_PROTO_SLOTS]; PORTAL_PROTOTYPE_COUNT],
            fuse: [[Particle::default(); FUSE_PROTO_SLOTS]; FUSE_PROTOTYPE_COUNT],
        };
        bank.reseed(rng);
        bank
    }

    pub fn reseed(&mut self, rng: &mut XorShift32) {
        for cell in &mut self.fire {
            for (slot, p) in cell.iter_mut().enumerate() {
                Self::respawn_fire_slot(p, slot, rng, true);
            }
        }
        for cell in &mut self.portal {
            for (slot, p) in cell.iter_mut().enumerate() {
                Self::respawn_portal_slot(p, slot, rng, true);
            }
        }
        for cell in &mut self.fuse {
            for p in cell.iter_mut() {
                Self::respawn_fuse_slot(p, rng, true);
            }
        }
    }

    #[inline]
    fn respawn_fire_slot(p: &mut Particle, slot: usize, rng: &mut XorShift32, stagger_age: bool) {
        if slot < FIRE_PROTO_FLAMES {
            let life = rng.range(0.32, 0.62);
            let phase_frac = (slot as f32 + rng.f32()) / FIRE_PROTO_FLAMES as f32;
            let age = if stagger_age { life * phase_frac } else { 0.0 };
            let mut part = Particle {
                pos: Vec3::new(rng.range(-0.28, 0.28), -0.05, rng.range(-0.28, 0.28)),
                vel: Vec3::new(rng.range(-0.20, 0.20), rng.range(1.15, 2.25), rng.range(-0.20, 0.20)),
                color: [1.0, rng.range(0.46, 0.82), 0.12, 0.92],
                size_start: rng.range(0.28, 0.43),
                size_end: 0.05,
                age,
                life,
                kind: ParticleKind::Flame,
                seed: rng.f32() * 100.0,
            };
            if age > 0.0 {
                part.pos += part.vel * age;
                part.vel.y += 1.1 * age;
            }
            *p = part;
        } else if slot < FIRE_PROTO_FLAMES + FIRE_PROTO_SPARKS {
            let life = rng.range(0.45, 0.85);
            let age = if stagger_age { rng.range(0.0, life) } else { 0.0 };
            let mut part = Particle {
                pos: Vec3::new(rng.range(-0.24, 0.24), 0.18, rng.range(-0.24, 0.24)),
                vel: Vec3::new(rng.range(-0.65, 0.65), rng.range(2.1, 3.8), rng.range(-0.65, 0.65)),
                color: [1.0, 0.86, 0.32, 1.0],
                size_start: 0.08,
                size_end: 0.02,
                age,
                life,
                kind: ParticleKind::Spark,
                seed: rng.f32() * 100.0,
            };
            if age > 0.0 {
                part.pos += part.vel * age * 0.6;
            }
            *p = part;
        } else {
            let life = rng.range(1.0, 1.65);
            let age = if stagger_age { rng.range(0.0, life) } else { 0.0 };
            let mut part = Particle {
                pos: Vec3::new(rng.range(-0.18, 0.18), 0.52, rng.range(-0.18, 0.18)),
                vel: Vec3::new(rng.range(-0.14, 0.14), rng.range(0.75, 1.25), rng.range(-0.14, 0.14)),
                color: [0.19, 0.18, 0.20, 0.34],
                size_start: 0.20,
                size_end: 0.48,
                age,
                life,
                kind: ParticleKind::Smoke,
                seed: rng.f32() * 100.0,
            };
            if age > 0.0 {
                part.pos += part.vel * age;
            }
            *p = part;
        }
    }

    #[inline]
    fn respawn_portal_slot(p: &mut Particle, slot: usize, rng: &mut XorShift32, stagger_age: bool) {
        let life = rng.range(0.68, 0.95);
        let age = if stagger_age {
            life * ((slot as f32 + rng.f32()) / PORTAL_PROTO_SLOTS as f32)
        } else {
            0.0
        };
        let a = rng.range(0.0, std::f32::consts::TAU);
        let mut part = Particle {
            pos: Vec3::new(a.cos() * 0.32, 0.06, a.sin() * 0.32),
            vel: Vec3::new(0.0, rng.range(0.70, 1.35), 0.0),
            color: [0.32, 0.90, 1.0, 0.88],
            size_start: 0.12,
            size_end: 0.02,
            age,
            life,
            kind: ParticleKind::PortalMote,
            seed: rng.f32() * 100.0,
        };
        if age > 0.0 {
            part.pos.y += part.vel.y * age;
        }
        *p = part;
    }

    #[inline]
    fn respawn_fuse_slot(p: &mut Particle, rng: &mut XorShift32, stagger_age: bool) {
        let life = rng.range(0.22, 0.36);
        let age = if stagger_age { rng.range(0.0, life) } else { 0.0 };
        let mut part = Particle {
            pos: Vec3::new(0.16, 0.68, -0.04),
            vel: Vec3::new(rng.range(-1.3, 1.3), rng.range(1.4, 2.8), rng.range(-1.3, 1.3)),
            color: [1.0, 0.86, 0.28, 1.0],
            size_start: 0.09,
            size_end: 0.02,
            age,
            life,
            kind: ParticleKind::Spark,
            seed: rng.f32() * 100.0,
        };
        if age > 0.0 {
            part.pos += part.vel * age;
        }
        *p = part;
    }

    /// Step all 92 canonical prototype particles in O(1) time (zero Vec allocations or removals).
    pub fn step(&mut self, dt: f32, time: f32, rng: &mut XorShift32) {
        for cell in &mut self.fire {
            for (slot, p) in cell.iter_mut().enumerate() {
                p.age += dt;
                if p.age >= p.life {
                    Self::respawn_fire_slot(p, slot, rng, false);
                    continue;
                }
                match p.kind {
                    ParticleKind::Flame => {
                        let swirl_x = (time * 7.0 + p.seed).sin() * 1.35;
                        let swirl_z = (time * 6.3 + p.seed * 1.7).cos() * 1.35;
                        p.vel.y += 2.2 * dt;
                        p.pos += (p.vel + Vec3::new(swirl_x, 0.0, swirl_z) * 0.26) * dt;
                    }
                    ParticleKind::Smoke => {
                        let drift_x = (time * 2.2 + p.seed).sin() * 0.55;
                        let drift_z = (time * 1.9 + p.seed * 1.3).cos() * 0.55;
                        p.vel.x *= 1.0 - dt * 1.5;
                        p.vel.z *= 1.0 - dt * 1.5;
                        p.vel.y = (p.vel.y + 0.38 * dt).min(1.75);
                        p.pos += (p.vel + Vec3::new(drift_x, 0.0, drift_z) * 0.38) * dt;
                    }
                    _ => {
                        // Rising fire ember (buoyant thermal updraft instead of heavy floor bounce)
                        let flutter = (time * 9.0 + p.seed).sin() * 0.45;
                        p.vel.y -= 3.2 * dt;
                        p.pos += (p.vel + Vec3::new(flutter, 0.0, -flutter) * 0.3) * dt;
                    }
                }
            }
        }

        for cell in &mut self.portal {
            for (slot, p) in cell.iter_mut().enumerate() {
                p.age += dt;
                if p.age >= p.life {
                    Self::respawn_portal_slot(p, slot, rng, false);
                    continue;
                }
                let swirl = time * 4.5 + p.seed;
                p.pos += (p.vel + Vec3::new(swirl.cos() * 0.48, 0.0, swirl.sin() * 0.48)) * dt;
            }
        }

        for cell in &mut self.fuse {
            for p in cell.iter_mut() {
                p.age += dt;
                if p.age >= p.life {
                    Self::respawn_fuse_slot(p, rng, false);
                    continue;
                }
                p.vel.y -= 14.5 * dt;
                p.pos += p.vel * dt;
            }
        }
    }
}

#[derive(Clone, Copy)]
pub struct DebrisBody {
    pub pos: Vec3,
    pub vel: Vec3,
    pub rot_axis: Vec3,
    pub angle: f32,
    pub ang_vel: f32,
    pub scale: Vec3,
    pub color: [f32; 4],
    pub age: f32,
    pub life: f32,
}

#[derive(Clone, Copy)]
pub struct Decal {
    pub x: f32,
    pub z: f32,
    pub radius: f32,
    pub rotation: f32,
    pub layer: u8,
    pub alpha: f32,
    pub age: f32,
}

#[derive(Clone, Copy)]
pub struct SmoothMove {
    pub from_x: f32,
    pub from_z: f32,
    pub to_x: f32,
    pub to_z: f32,
    pub progress: f32,
    pub duration: f32,
    pub dir: Dir,
}

impl SmoothMove {
    pub fn stationary(x: i32, y: i32, dir: Dir) -> Self {
        Self {
            from_x: x as f32 + 0.5,
            from_z: y as f32 + 0.5,
            to_x: x as f32 + 0.5,
            to_z: y as f32 + 0.5,
            progress: 1.0,
            duration: 0.10,
            dir,
        }
    }

    pub fn current_pos(&self) -> (f32, f32, f32) {
        let t = self.progress.clamp(0.0, 1.0);
        let s = 1.0 - (1.0 - t).powi(2) * (1.0 - 0.35 * t);
        let s = s.clamp(0.0, 1.04);
        let x = self.from_x + (self.to_x - self.from_x) * s;
        let z = self.from_z + (self.to_z - self.from_z) * s;
        let hop = (t * std::f32::consts::PI).sin() * if t < 1.0 { 1.0 } else { 0.0 };
        (x, z, hop)
    }

    /// Pure constant-velocity linear interpolation (`[0..1]`) for Amiga smooth sub-tile gliding.
    pub fn linear_pos(&self) -> (f32, f32) {
        let t = self.progress.clamp(0.0, 1.0);
        (
            self.from_x + (self.to_x - self.from_x) * t,
            self.from_z + (self.to_z - self.from_z) * t,
        )
    }
}

#[derive(Clone, Copy)]
pub struct BlockAnim {
    pub dest_x: i32,
    pub dest_y: i32,
    pub mv: SmoothMove,
}

pub struct FluidField {
    pub curr: Vec<f32>,
    pub prev: Vec<f32>,
    pub next: Vec<f32>,
    pub mask: Vec<u8>,
    pub has_water: bool,
    min_fx: usize,
    max_fx: usize,
    min_fy: usize,
    max_fy: usize,
    accum: f32,
}

impl FluidField {
    pub fn new() -> Self {
        Self {
            curr: vec![0.0; FLUID_CELLS],
            prev: vec![0.0; FLUID_CELLS],
            next: vec![0.0; FLUID_CELLS],
            mask: vec![0; FLUID_CELLS],
            has_water: false,
            min_fx: 1,
            max_fx: 0,
            min_fy: 1,
            max_fy: 0,
            accum: 0.0,
        }
    }

    pub fn clear(&mut self) {
        self.curr.fill(0.0);
        self.prev.fill(0.0);
        self.next.fill(0.0);
        self.accum = 0.0;
    }

    pub fn sync_water_mask(&mut self, upper: &[u8; BOARD_CELLS], lower: &[u8; BOARD_CELLS]) {
        let mut any = false;
        let mut min_tx = BOARD_SIZE;
        let mut max_tx = 0usize;
        let mut min_ty = BOARD_SIZE;
        let mut max_ty = 0usize;

        for ty in 0..BOARD_SIZE {
            for tx in 0..BOARD_SIZE {
                let idx = ty * BOARD_SIZE + tx;
                let is_water = upper[idx] == tile::WATER
                    || lower[idx] == tile::WATER
                    || (upper[idx] >= tile::SWIM_N && upper[idx] <= tile::SWIM_E)
                    || upper[idx] == tile::CHIP_SPLASH;
                if is_water {
                    any = true;
                    min_tx = min_tx.min(tx);
                    max_tx = max_tx.max(tx);
                    min_ty = min_ty.min(ty);
                    max_ty = max_ty.max(ty);
                }
                let val = u8::from(is_water);
                let base_fx = tx * FLUID_SUB;
                let base_fy = ty * FLUID_SUB;
                for sy in 0..FLUID_SUB {
                    let row = (base_fy + sy) * FLUID_RES + base_fx;
                    for sx in 0..FLUID_SUB {
                        self.mask[row + sx] = val;
                    }
                }
            }
        }

        self.has_water = any;
        if any {
            self.min_fx = (min_tx * FLUID_SUB).max(1);
            self.max_fx = ((max_tx + 1) * FLUID_SUB - 1).min(FLUID_RES - 2);
            self.min_fy = (min_ty * FLUID_SUB).max(1);
            self.max_fy = ((max_ty + 1) * FLUID_SUB - 1).min(FLUID_RES - 2);
        } else {
            self.min_fx = 1;
            self.max_fx = 0;
            self.min_fy = 1;
            self.max_fy = 0;
        }
    }

    pub fn impulse(&mut self, world_x: f32, world_z: f32, strength: f32, radius_cells: i32) {
        if !self.has_water {
            return;
        }
        let cx = (world_x * FLUID_SUB as f32) as i32;
        let cy = (world_z * FLUID_SUB as f32) as i32;
        for dy in -radius_cells..=radius_cells {
            for dx in -radius_cells..=radius_cells {
                let fx = cx + dx;
                let fy = cy + dy;
                if fx >= 1 && fx < (FLUID_RES as i32 - 1) && fy >= 1 && fy < (FLUID_RES as i32 - 1)
                {
                    let idx = fy as usize * FLUID_RES + fx as usize;
                    if self.mask[idx] != 0 {
                        let r2 = (dx * dx + dy * dy) as f32;
                        let max_r2 = (radius_cells * radius_cells).max(1) as f32;
                        if r2 <= max_r2 {
                            let w = (1.0 - r2 / (max_r2 + 0.5)).powi(2);
                            self.curr[idx] = (self.curr[idx] + strength * w).clamp(-0.42, 0.42);
                        }
                    }
                }
            }
        }
    }

    /// Step 2D wave PDE strictly within the active water bounding box, using separable 1D trig tables!
    pub fn step(&mut self, dt: f32, time: f32) {
        if !self.has_water || self.min_fx > self.max_fx || self.min_fy > self.max_fy {
            self.accum = 0.0;
            return;
        }
        self.accum = (self.accum + dt).min(0.06);
        let fixed = 1.0 / 60.0;
        if self.accum < fixed {
            return;
        }

        // Precompute separable 1D shoreline pulse tables (<= 192 trig ops instead of 17,672!)
        let mut sin_x = [0.0f32; FLUID_RES];
        let mut cos_y = [0.0f32; FLUID_RES];
        for x in self.min_fx..=self.max_fx {
            sin_x[x] = (x as f32 * 0.45 + time * 2.6).sin() * 0.0018;
        }
        for y in self.min_fy..=self.max_fy {
            cos_y[y] = (y as f32 * 0.42 - time * 2.1).cos();
        }

        while self.accum >= fixed {
            self.accum -= fixed;
            let c2 = 0.28f32;
            let damp = 0.965f32;
            for y in self.min_fy..=self.max_fy {
                let row = y * FLUID_RES;
                let cy_val = cos_y[y];
                for x in self.min_fx..=self.max_fx {
                    let i = row + x;
                    if self.mask[i] == 0 {
                        self.next[i] = 0.0;
                        continue;
                    }
                    let h = self.curr[i];
                    let hl = if self.mask[i - 1] != 0 { self.curr[i - 1] } else { h };
                    let hr = if self.mask[i + 1] != 0 { self.curr[i + 1] } else { h };
                    let hu = if self.mask[i - FLUID_RES] != 0 {
                        self.curr[i - FLUID_RES]
                    } else {
                        h
                    };
                    let hd = if self.mask[i + FLUID_RES] != 0 {
                        self.curr[i + FLUID_RES]
                    } else {
                        h
                    };
                    let lap = (hl + hr + hu + hd) - 4.0 * h;
                    let ambient = sin_x[x] * cy_val;
                    let nxt = (2.0 * h - self.prev[i] + c2 * lap) * damp + ambient;
                    self.next[i] = nxt.clamp(-0.45, 0.45);
                }
            }
            std::mem::swap(&mut self.prev, &mut self.curr);
            std::mem::swap(&mut self.curr, &mut self.next);
        }
    }

    /// Bilinearly sample wave displacement at continuous world `(x, z)` in `[0..32]`.
    #[inline]
    pub fn sample_height(&self, wx: f32, wz: f32) -> f32 {
        if !self.has_water {
            return 0.0;
        }
        let gx = (wx * FLUID_SUB as f32 - 0.5).clamp(0.0, (FLUID_RES - 1) as f32);
        let gz = (wz * FLUID_SUB as f32 - 0.5).clamp(0.0, (FLUID_RES - 1) as f32);
        let x0 = gx.floor() as usize;
        let z0 = gz.floor() as usize;
        let x1 = (x0 + 1).min(FLUID_RES - 1);
        let z1 = (z0 + 1).min(FLUID_RES - 1);
        let tx = gx - x0 as f32;
        let tz = gz - z0 as f32;
        let h00 = self.curr[z0 * FLUID_RES + x0];
        let h10 = self.curr[z0 * FLUID_RES + x1];
        let h01 = self.curr[z1 * FLUID_RES + x0];
        let h11 = self.curr[z1 * FLUID_RES + x1];
        let a = h00 + (h10 - h00) * tx;
        let b = h01 + (h11 - h01) * tx;
        a + (b - a) * tz
    }
}

pub struct XorShift32 {
    state: u32,
}

impl XorShift32 {
    pub fn new(seed: u32) -> Self {
        Self {
            state: seed.max(1),
        }
    }

    #[inline]
    pub fn next_u32(&mut self) -> u32 {
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.state = x;
        x
    }

    #[inline]
    pub fn f32(&mut self) -> f32 {
        (self.next_u32() & 0x00FF_FFFF) as f32 / 16777216.0
    }

    #[inline]
    pub fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.f32()
    }
}

pub struct PhysicsFxWorld {
    pub time: f32,
    pub fluid: FluidField,
    pub prototypes: PrototypeFxBank,
    pub particles: Vec<Particle>,
    pub debris: Vec<DebrisBody>,
    pub decals: Vec<Decal>,
    decal_cursor: usize,
    pub chip_move: SmoothMove,
    pub chip_yaw: f32,
    pub bump_offset: Vec3,
    pub monster_moves: Vec<(u32, SmoothMove)>,
    pub block_anims: Vec<BlockAnim>,
    pub wall_heights: [f32; BOARD_CELLS],
    wall_anim_timer: f32,
    pub camera_shake: f32,
    pub flash_light: Option<(Vec3, [f32; 3], f32)>,
    pub step_duration: f32,
    pub slide_duration: f32,
    pub wipe_progress: f32,
    rng: XorShift32,
}

#[inline]
fn push_part(particles: &mut Vec<Particle>, p: Particle) {
    if particles.len() < MAX_EVENT_PARTICLES {
        particles.push(p);
    }
}

#[inline]
fn push_dec(decals: &mut Vec<Decal>, decal_cursor: &mut usize, d: Decal) {
    if decals.len() < MAX_DECALS {
        decals.push(d);
    } else {
        decals[*decal_cursor] = d;
        *decal_cursor = (*decal_cursor + 1) % MAX_DECALS;
    }
}

impl Default for PhysicsFxWorld {
    fn default() -> Self {
        Self::new()
    }
}

impl PhysicsFxWorld {
    pub fn new() -> Self {
        let mut rng = XorShift32::new(0xC419_53D1);
        let prototypes = PrototypeFxBank::new(&mut rng);
        Self {
            time: 0.0,
            fluid: FluidField::new(),
            prototypes,
            particles: Vec::with_capacity(MAX_EVENT_PARTICLES),
            debris: Vec::with_capacity(MAX_DEBRIS),
            decals: Vec::with_capacity(MAX_DECALS),
            decal_cursor: 0,
            chip_move: SmoothMove::stationary(16, 16, Dir::South),
            chip_yaw: Dir::South.yaw_radians(),
            bump_offset: Vec3::ZERO,
            monster_moves: Vec::with_capacity(64),
            block_anims: Vec::with_capacity(32),
            wall_heights: [0.0; BOARD_CELLS],
            wall_anim_timer: 0.0,
            camera_shake: 0.0,
            flash_light: None,
            step_duration: 0.10,
            slide_duration: 0.055,
            wipe_progress: 0.0,
            rng,
        }
    }

    pub fn set_glide_cadence(&mut self, step_duration: f32, slide_duration: f32) {
        self.step_duration = step_duration.max(0.02);
        self.slide_duration = slide_duration.max(0.02);
    }

    pub fn reset_for_level(
        &mut self,
        chip_x: i32,
        chip_y: i32,
        chip_dir: Dir,
        upper: &[u8; BOARD_CELLS],
        lower: &[u8; BOARD_CELLS],
    ) {
        self.particles.clear();
        self.debris.clear();
        self.decals.clear();
        self.decal_cursor = 0;
        self.monster_moves.clear();
        self.block_anims.clear();
        self.fluid.clear();
        self.fluid.sync_water_mask(upper, lower);
        self.prototypes.reseed(&mut self.rng);
        self.chip_move = SmoothMove::stationary(chip_x, chip_y, chip_dir);
        self.chip_yaw = chip_dir.yaw_radians();
        self.bump_offset = Vec3::ZERO;
        self.camera_shake = 0.0;
        self.flash_light = None;
        self.wipe_progress = 0.0;
        self.wall_anim_timer = 0.0;
        for i in 0..BOARD_CELLS {
            self.wall_heights[i] = target_wall_height(upper[i]);
        }
    }

    fn spawn_debris_burst(
        &mut self,
        wx: f32,
        wy: f32,
        wz: f32,
        count: usize,
        base_col: [f32; 3],
        speed: f32,
    ) {
        for _ in 0..count {
            if self.debris.len() >= MAX_DEBRIS {
                break;
            }
            let ang = self.rng.range(0.0, std::f32::consts::TAU);
            let spd = self.rng.range(speed * 0.35, speed);
            let up = self.rng.range(speed * 0.55, speed * 1.25);
            let tint = self.rng.range(0.75, 1.25);
            let axis = Vec3::new(
                self.rng.range(-1.0, 1.0),
                self.rng.range(-1.0, 1.0),
                self.rng.range(-1.0, 1.0),
            )
            .normalize_or_zero();
            self.debris.push(DebrisBody {
                pos: Vec3::new(
                    wx + self.rng.range(-0.22, 0.22),
                    wy + self.rng.range(0.05, 0.35),
                    wz + self.rng.range(-0.22, 0.22),
                ),
                vel: Vec3::new(ang.cos() * spd, up, ang.sin() * spd),
                rot_axis: if axis.length_squared() < 0.01 {
                    Vec3::Y
                } else {
                    axis
                },
                angle: self.rng.range(0.0, 6.28),
                ang_vel: self.rng.range(-14.0, 14.0),
                scale: Vec3::new(
                    self.rng.range(0.06, 0.15),
                    self.rng.range(0.05, 0.13),
                    self.rng.range(0.06, 0.15),
                ),
                color: [
                    (base_col[0] * tint).min(1.0),
                    (base_col[1] * tint).min(1.0),
                    (base_col[2] * tint).min(1.0),
                    1.0,
                ],
                age: 0.0,
                life: self.rng.range(1.2, 2.6),
            });
        }
    }

    pub fn process_events(
        &mut self,
        events: &[FxEvent],
        upper: &[u8; BOARD_CELLS],
        lower: &[u8; BOARD_CELLS],
        enable_3d_fx: bool,
    ) {
        let mut needs_water_resync = false;

        for ev in events {
            match *ev {
                FxEvent::ChipMoved {
                    from,
                    to,
                    dir,
                    swimming,
                    sliding,
                } => {
                    // Toggle buttons may raise/lower toggle walls on step!
                    self.wall_anim_timer = 0.42;
                    let manhattan = (to.0 - from.0).abs() + (to.1 - from.1).abs();
                    self.chip_move = SmoothMove {
                        from_x: from.0 as f32 + 0.5,
                        from_z: from.1 as f32 + 0.5,
                        to_x: to.0 as f32 + 0.5,
                        to_z: to.1 as f32 + 0.5,
                        progress: if manhattan > 1 { 1.0 } else { 0.0 },
                        duration: if sliding {
                            self.slide_duration
                        } else {
                            self.step_duration
                        },
                        dir,
                    };
                    if !enable_3d_fx {
                        continue;
                    }
                    let wx = to.0 as f32 + 0.5;
                    let wz = to.1 as f32 + 0.5;
                    if swimming {
                        self.fluid.impulse(wx, wz, -0.18, 3);
                        self.spawn_water_splash(wx, wz, 10, 2.4);
                    } else if sliding {
                        push_dec(
                            &mut self.decals,
                            &mut self.decal_cursor,
                            Decal {
                                x: wx,
                                z: wz,
                                radius: 0.36,
                                rotation: dir.yaw_radians(),
                                layer: LAYER_DECAL_FROST,
                                alpha: 0.38,
                                age: 0.0,
                            },
                        );
                        for _ in 0..4 {
                            let a = self.rng.range(0.0, 6.28);
                            push_part(
                                &mut self.particles,
                                Particle {
                                    pos: Vec3::new(wx, 0.08, wz),
                                    vel: Vec3::new(
                                        a.cos() * 1.1,
                                        self.rng.range(0.4, 1.3),
                                        a.sin() * 1.1,
                                    ),
                                    color: [0.75, 0.96, 1.0, 0.85],
                                    size_start: 0.10,
                                    size_end: 0.02,
                                    age: 0.0,
                                    life: 0.35,
                                    kind: ParticleKind::Spark,
                                    seed: self.rng.f32() * 100.0,
                                },
                            );
                        }
                    } else {
                        for _ in 0..2 {
                            push_part(
                                &mut self.particles,
                                Particle {
                                    pos: Vec3::new(
                                        wx + self.rng.range(-0.14, 0.14),
                                        0.05,
                                        wz + self.rng.range(-0.14, 0.14),
                                    ),
                                    vel: Vec3::new(
                                        self.rng.range(-0.35, 0.35),
                                        self.rng.range(0.20, 0.55),
                                        self.rng.range(-0.35, 0.35),
                                    ),
                                    color: [0.72, 0.74, 0.78, 0.32],
                                    size_start: 0.12,
                                    size_end: 0.28,
                                    age: 0.0,
                                    life: 0.36,
                                    kind: ParticleKind::Dust,
                                    seed: self.rng.f32() * 100.0,
                                },
                            );
                        }
                    }
                }
                FxEvent::MonsterMoved {
                    id,
                    kind,
                    from,
                    to,
                    dir,
                } => {
                    self.wall_anim_timer = 0.42;
                    let manhattan = (to.0 - from.0).abs() + (to.1 - from.1).abs();
                    let mv = SmoothMove {
                        from_x: from.0 as f32 + 0.5,
                        from_z: from.1 as f32 + 0.5,
                        to_x: to.0 as f32 + 0.5,
                        to_z: to.1 as f32 + 0.5,
                        progress: if manhattan > 1 { 1.0 } else { 0.0 },
                        duration: self.step_duration,
                        dir,
                    };
                    if let Some(entry) = self.monster_moves.iter_mut().find(|(mid, _)| *mid == id) {
                        entry.1 = mv;
                    } else {
                        self.monster_moves.push((id, mv));
                    }
                    if !enable_3d_fx {
                        continue;
                    }
                    let wx = to.0 as f32 + 0.5;
                    let wz = to.1 as f32 + 0.5;
                    match kind {
                        MonsterKind::Blob => {
                            push_dec(
                                &mut self.decals,
                                &mut self.decal_cursor,
                                Decal {
                                    x: from.0 as f32 + 0.5,
                                    z: from.1 as f32 + 0.5,
                                    radius: 0.38,
                                    rotation: self.rng.range(0.0, 6.28),
                                    layer: LAYER_DECAL_SLIME,
                                    alpha: 0.55,
                                    age: 0.0,
                                },
                            );
                        }
                        MonsterKind::Glider => {
                            self.fluid.impulse(wx, wz, -0.09, 2);
                        }
                        MonsterKind::Tank => {
                            for _ in 0..3 {
                                push_part(
                                    &mut self.particles,
                                    Particle {
                                        pos: Vec3::new(
                                            from.0 as f32 + 0.5,
                                            0.28,
                                            from.1 as f32 + 0.5,
                                        ),
                                        vel: Vec3::new(
                                            self.rng.range(-0.3, 0.3),
                                            self.rng.range(0.7, 1.3),
                                            self.rng.range(-0.3, 0.3),
                                        ),
                                        color: [0.34, 0.36, 0.40, 0.52],
                                        size_start: 0.14,
                                        size_end: 0.38,
                                        age: 0.0,
                                        life: 0.65,
                                        kind: ParticleKind::Smoke,
                                        seed: self.rng.f32() * 100.0,
                                    },
                                );
                            }
                        }
                        _ => {}
                    }
                }
                FxEvent::BlockMoved { from, to, dir } => {
                    self.wall_anim_timer = 0.42;
                    let manhattan = (to.0 - from.0).abs() + (to.1 - from.1).abs();
                    self.block_anims
                        .retain(|b| !(b.dest_x == from.0 && b.dest_y == from.1));
                    self.block_anims.push(BlockAnim {
                        dest_x: to.0,
                        dest_y: to.1,
                        mv: SmoothMove {
                            from_x: from.0 as f32 + 0.5,
                            from_z: from.1 as f32 + 0.5,
                            to_x: to.0 as f32 + 0.5,
                            to_z: to.1 as f32 + 0.5,
                            progress: if manhattan > 1 { 1.0 } else { 0.0 },
                            duration: self.step_duration,
                            dir,
                        },
                    });
                    if !enable_3d_fx {
                        continue;
                    }
                    for _ in 0..4 {
                        push_part(
                            &mut self.particles,
                            Particle {
                                pos: Vec3::new(
                                    from.0 as f32 + 0.5 + self.rng.range(-0.25, 0.25),
                                    0.06,
                                    from.1 as f32 + 0.5 + self.rng.range(-0.25, 0.25),
                                ),
                                vel: Vec3::new(
                                    self.rng.range(-0.6, 0.6),
                                    self.rng.range(0.3, 0.8),
                                    self.rng.range(-0.6, 0.6),
                                ),
                                color: [0.76, 0.66, 0.52, 0.42],
                                size_start: 0.16,
                                size_end: 0.36,
                                age: 0.0,
                                life: 0.45,
                                kind: ParticleKind::Dust,
                                seed: self.rng.f32() * 100.0,
                            },
                        );
                    }
                }
                FxEvent::Splash { x, y, heavy } => {
                    needs_water_resync = true;
                    if !enable_3d_fx {
                        continue;
                    }
                    let wx = x as f32 + 0.5;
                    let wz = y as f32 + 0.5;
                    self.fluid.impulse(
                        wx,
                        wz,
                        if heavy { -0.38 } else { -0.24 },
                        if heavy { 5 } else { 3 },
                    );
                    self.spawn_water_splash(
                        wx,
                        wz,
                        if heavy { 30 } else { 18 },
                        if heavy { 4.8 } else { 3.2 },
                    );
                    push_dec(
                        &mut self.decals,
                        &mut self.decal_cursor,
                        Decal {
                            x: wx,
                            z: wz,
                            radius: if heavy { 0.72 } else { 0.52 },
                            rotation: self.rng.range(0.0, 6.28),
                            layer: LAYER_DECAL_SPLASH,
                            alpha: 0.75,
                            age: 0.0,
                        },
                    );
                    if heavy {
                        self.camera_shake = self.camera_shake.max(0.16);
                        self.spawn_debris_burst(wx, 0.1, wz, 8, [0.54, 0.38, 0.22], 3.4);
                    }
                }
                FxEvent::Explosion { x, y } => {
                    if !enable_3d_fx {
                        continue;
                    }
                    let wx = x as f32 + 0.5;
                    let wz = y as f32 + 0.5;
                    self.camera_shake = self.camera_shake.max(0.45);
                    self.flash_light = Some((Vec3::new(wx, 0.8, wz), [1.0, 0.62, 0.18], 1.0));
                    self.fluid.impulse(wx, wz, -0.36, 6);
                    push_dec(
                        &mut self.decals,
                        &mut self.decal_cursor,
                        Decal {
                            x: wx,
                            z: wz,
                            radius: 0.86,
                            rotation: self.rng.range(0.0, 6.28),
                            layer: LAYER_DECAL_SCORCH,
                            alpha: 0.92,
                            age: 0.0,
                        },
                    );
                    self.spawn_debris_burst(wx, 0.2, wz, 20, [0.24, 0.22, 0.20], 5.8);
                    for _ in 0..24 {
                        let a = self.rng.range(0.0, 6.28);
                        let s = self.rng.range(0.6, 3.8);
                        push_part(
                            &mut self.particles,
                            Particle {
                                pos: Vec3::new(wx, 0.25, wz),
                                vel: Vec3::new(
                                    a.cos() * s,
                                    self.rng.range(1.2, 4.5),
                                    a.sin() * s,
                                ),
                                color: [1.0, 0.65, 0.15, 0.95],
                                size_start: 0.42,
                                size_end: 0.08,
                                age: 0.0,
                                life: self.rng.range(0.35, 0.75),
                                kind: ParticleKind::Flame,
                                seed: self.rng.f32() * 100.0,
                            },
                        );
                    }
                    for _ in 0..18 {
                        let a = self.rng.range(0.0, 6.28);
                        let s = self.rng.range(0.3, 1.8);
                        push_part(
                            &mut self.particles,
                            Particle {
                                pos: Vec3::new(
                                    wx + self.rng.range(-0.2, 0.2),
                                    0.35,
                                    wz + self.rng.range(-0.2, 0.2),
                                ),
                                vel: Vec3::new(
                                    a.cos() * s,
                                    self.rng.range(1.4, 3.2),
                                    a.sin() * s,
                                ),
                                color: [0.16, 0.15, 0.16, 0.72],
                                size_start: 0.30,
                                size_end: 0.85,
                                age: 0.0,
                                life: self.rng.range(1.0, 1.9),
                                kind: ParticleKind::Smoke,
                                seed: self.rng.f32() * 100.0,
                            },
                        );
                    }
                    for _ in 0..26 {
                        let a = self.rng.range(0.0, 6.28);
                        let s = self.rng.range(2.2, 6.8);
                        push_part(
                            &mut self.particles,
                            Particle {
                                pos: Vec3::new(wx, 0.30, wz),
                                vel: Vec3::new(
                                    a.cos() * s,
                                    self.rng.range(2.5, 6.5),
                                    a.sin() * s,
                                ),
                                color: [1.0, 0.88, 0.35, 1.0],
                                size_start: 0.14,
                                size_end: 0.03,
                                age: 0.0,
                                life: self.rng.range(0.45, 1.0),
                                kind: ParticleKind::Spark,
                                seed: self.rng.f32() * 100.0,
                            },
                        );
                    }
                }
                FxEvent::Burned { x, y } => {
                    if !enable_3d_fx {
                        continue;
                    }
                    let wx = x as f32 + 0.5;
                    let wz = y as f32 + 0.5;
                    self.camera_shake = self.camera_shake.max(0.22);
                    push_dec(
                        &mut self.decals,
                        &mut self.decal_cursor,
                        Decal {
                            x: wx,
                            z: wz,
                            radius: 0.62,
                            rotation: self.rng.range(0.0, 6.28),
                            layer: LAYER_DECAL_SCORCH,
                            alpha: 0.80,
                            age: 0.0,
                        },
                    );
                    for _ in 0..20 {
                        let a = self.rng.range(0.0, 6.28);
                        let s = self.rng.range(0.3, 1.6);
                        push_part(
                            &mut self.particles,
                            Particle {
                                pos: Vec3::new(wx, 0.2, wz),
                                vel: Vec3::new(
                                    a.cos() * s,
                                    self.rng.range(1.6, 3.8),
                                    a.sin() * s,
                                ),
                                color: [1.0, 0.52, 0.10, 0.95],
                                size_start: 0.34,
                                size_end: 0.06,
                                age: 0.0,
                                life: self.rng.range(0.4, 0.85),
                                kind: ParticleKind::Flame,
                                seed: self.rng.f32() * 100.0,
                            },
                        );
                    }
                    for _ in 0..12 {
                        push_part(
                            &mut self.particles,
                            Particle {
                                pos: Vec3::new(wx, 0.45, wz),
                                vel: Vec3::new(
                                    self.rng.range(-0.6, 0.6),
                                    self.rng.range(1.3, 2.7),
                                    self.rng.range(-0.6, 0.6),
                                ),
                                color: [0.14, 0.13, 0.14, 0.68],
                                size_start: 0.24,
                                size_end: 0.72,
                                age: 0.0,
                                life: self.rng.range(0.95, 1.7),
                                kind: ParticleKind::Smoke,
                                seed: self.rng.f32() * 100.0,
                            },
                        );
                    }
                }
                FxEvent::ChipCollected { x, y } => {
                    if !enable_3d_fx {
                        continue;
                    }
                    let wx = x as f32 + 0.5;
                    let wz = y as f32 + 0.5;
                    self.flash_light = Some((Vec3::new(wx, 0.7, wz), [0.25, 1.0, 0.78], 0.55));
                    for _ in 0..16 {
                        let a = self.rng.range(0.0, 6.28);
                        let s = self.rng.range(0.8, 2.6);
                        push_part(
                            &mut self.particles,
                            Particle {
                                pos: Vec3::new(wx, 0.35, wz),
                                vel: Vec3::new(
                                    a.cos() * s,
                                    self.rng.range(1.5, 3.6),
                                    a.sin() * s,
                                ),
                                color: [0.28, 1.0, 0.82, 1.0],
                                size_start: 0.16,
                                size_end: 0.02,
                                age: 0.0,
                                life: self.rng.range(0.35, 0.70),
                                kind: ParticleKind::PortalMote,
                                seed: self.rng.f32() * 100.0,
                            },
                        );
                    }
                }
                FxEvent::ItemCollected { x, y, tile: t } => {
                    if !enable_3d_fx {
                        continue;
                    }
                    let wx = x as f32 + 0.5;
                    let wz = y as f32 + 0.5;
                    let col = item_fx_color(t);
                    for _ in 0..14 {
                        let a = self.rng.range(0.0, 6.28);
                        let s = self.rng.range(0.8, 2.4);
                        push_part(
                            &mut self.particles,
                            Particle {
                                pos: Vec3::new(wx, 0.35, wz),
                                vel: Vec3::new(
                                    a.cos() * s,
                                    self.rng.range(1.4, 3.2),
                                    a.sin() * s,
                                ),
                                color: [col[0], col[1], col[2], 1.0],
                                size_start: 0.16,
                                size_end: 0.03,
                                age: 0.0,
                                life: 0.55,
                                kind: ParticleKind::PortalMote,
                                seed: self.rng.f32() * 100.0,
                            },
                        );
                    }
                }
                FxEvent::DoorOpened { x, y, tile: t } => {
                    self.wall_anim_timer = 0.42;
                    if !enable_3d_fx {
                        continue;
                    }
                    let wx = x as f32 + 0.5;
                    let wz = y as f32 + 0.5;
                    let col = item_fx_color(t);
                    self.spawn_debris_burst(wx, 0.45, wz, 10, col, 3.4);
                }
                FxEvent::SocketOpened { x, y } => {
                    self.wall_anim_timer = 0.42;
                    if !enable_3d_fx {
                        continue;
                    }
                    let wx = x as f32 + 0.5;
                    let wz = y as f32 + 0.5;
                    self.flash_light = Some((Vec3::new(wx, 0.8, wz), [1.0, 0.85, 0.25], 0.7));
                    self.spawn_debris_burst(wx, 0.5, wz, 14, [0.95, 0.78, 0.24], 4.0);
                }
                FxEvent::Teleported { from, to } => {
                    if !enable_3d_fx {
                        continue;
                    }
                    for (px, pz) in [
                        (from.0 as f32 + 0.5, from.1 as f32 + 0.5),
                        (to.0 as f32 + 0.5, to.1 as f32 + 0.5),
                    ] {
                        for _ in 0..18 {
                            let a = self.rng.range(0.0, 6.28);
                            push_part(
                                &mut self.particles,
                                Particle {
                                    pos: Vec3::new(
                                        px + a.cos() * 0.28,
                                        self.rng.range(0.1, 0.9),
                                        pz + a.sin() * 0.28,
                                    ),
                                    vel: Vec3::new(
                                        -a.sin() * 1.8,
                                        self.rng.range(1.2, 2.8),
                                        a.cos() * 1.8,
                                    ),
                                    color: [0.30, 0.88, 1.0, 0.95],
                                    size_start: 0.18,
                                    size_end: 0.02,
                                    age: 0.0,
                                    life: 0.6,
                                    kind: ParticleKind::PortalMote,
                                    seed: self.rng.f32() * 100.0,
                                },
                            );
                        }
                    }
                }
                FxEvent::PopupErupted { x, y } => {
                    self.wall_anim_timer = 0.45;
                    if x >= 0 && x < BOARD_SIZE as i32 && y >= 0 && y < BOARD_SIZE as i32 {
                        self.wall_heights[y as usize * BOARD_SIZE + x as usize] = 0.05;
                    }
                    if !enable_3d_fx {
                        continue;
                    }
                    self.camera_shake = self.camera_shake.max(0.14);
                    self.spawn_debris_burst(
                        x as f32 + 0.5,
                        0.2,
                        y as f32 + 0.5,
                        8,
                        [0.48, 0.52, 0.58],
                        2.8,
                    );
                }
                FxEvent::DirtCleared { x, y } => {
                    if !enable_3d_fx {
                        continue;
                    }
                    self.spawn_debris_burst(
                        x as f32 + 0.5,
                        0.15,
                        y as f32 + 0.5,
                        9,
                        [0.48, 0.31, 0.16],
                        2.6,
                    );
                }
                FxEvent::ThiefTriggered { x, y } => {
                    if !enable_3d_fx {
                        continue;
                    }
                    let wx = x as f32 + 0.5;
                    let wz = y as f32 + 0.5;
                    for _ in 0..16 {
                        push_part(
                            &mut self.particles,
                            Particle {
                                pos: Vec3::new(wx, 0.35, wz),
                                vel: Vec3::new(
                                    self.rng.range(-1.4, 1.4),
                                    self.rng.range(0.8, 2.2),
                                    self.rng.range(-1.4, 1.4),
                                ),
                                color: [0.58, 0.22, 0.78, 0.68],
                                size_start: 0.24,
                                size_end: 0.60,
                                age: 0.0,
                                life: 0.9,
                                kind: ParticleKind::Smoke,
                                seed: self.rng.f32() * 100.0,
                            },
                        );
                    }
                }
                FxEvent::BlockedBump { dir, .. } => {
                    let (dx, dy) = dir.delta();
                    self.bump_offset = Vec3::new(dx as f32 * 0.16, 0.0, dy as f32 * 0.16);
                }
                FxEvent::CloneSpawned { x, y } => {
                    if !enable_3d_fx {
                        continue;
                    }
                    let wx = x as f32 + 0.5;
                    let wz = y as f32 + 0.5;
                    for _ in 0..12 {
                        let a = self.rng.range(0.0, 6.28);
                        push_part(
                            &mut self.particles,
                            Particle {
                                pos: Vec3::new(wx, 0.5, wz),
                                vel: Vec3::new(
                                    a.cos() * 2.2,
                                    self.rng.range(1.0, 2.8),
                                    a.sin() * 2.2,
                                ),
                                color: [1.0, 0.28, 0.34, 1.0],
                                size_start: 0.16,
                                size_end: 0.03,
                                age: 0.0,
                                life: 0.45,
                                kind: ParticleKind::Spark,
                                seed: self.rng.f32() * 100.0,
                            },
                        );
                    }
                }
                FxEvent::LevelWon { x, y } => {
                    if !enable_3d_fx {
                        continue;
                    }
                    let wx = x as f32 + 0.5;
                    let wz = y as f32 + 0.5;
                    self.flash_light = Some((Vec3::new(wx, 1.0, wz), [0.35, 0.95, 1.0], 1.0));
                    for _ in 0..40 {
                        let a = self.rng.range(0.0, 6.28);
                        let s = self.rng.range(1.2, 4.5);
                        push_part(
                            &mut self.particles,
                            Particle {
                                pos: Vec3::new(wx, 0.4, wz),
                                vel: Vec3::new(
                                    a.cos() * s,
                                    self.rng.range(2.2, 5.8),
                                    a.sin() * s,
                                ),
                                color: [0.40, 0.96, 1.0, 1.0],
                                size_start: 0.22,
                                size_end: 0.04,
                                age: 0.0,
                                life: self.rng.range(0.7, 1.4),
                                kind: ParticleKind::PortalMote,
                                seed: self.rng.f32() * 100.0,
                            },
                        );
                    }
                }
            }
        }

        if needs_water_resync {
            self.fluid.sync_water_mask(upper, lower);
        }
    }

    fn spawn_water_splash(&mut self, wx: f32, wz: f32, count: usize, speed: f32) {
        for _ in 0..count {
            let a = self.rng.range(0.0, 6.28);
            let s = self.rng.range(0.4, speed * 0.65);
            push_part(
                &mut self.particles,
                Particle {
                    pos: Vec3::new(
                        wx + self.rng.range(-0.20, 0.20),
                        -0.08,
                        wz + self.rng.range(-0.20, 0.20),
                    ),
                    vel: Vec3::new(
                        a.cos() * s,
                        self.rng.range(speed * 0.55, speed * 1.2),
                        a.sin() * s,
                    ),
                    color: [0.68, 0.93, 1.0, 0.92],
                    size_start: 0.13,
                    size_end: 0.04,
                    age: 0.0,
                    life: self.rng.range(0.38, 0.78),
                    kind: ParticleKind::WaterDrop,
                    seed: self.rng.f32() * 100.0,
                },
            );
        }
    }

    pub fn update(
        &mut self,
        dt: f32,
        upper: &[u8; BOARD_CELLS],
        enable_3d: bool,
        enable_liquids: bool,
        enable_particles: bool,
    ) {
        let dt = dt.clamp(0.0, 0.05);
        self.time += dt;
        self.wipe_progress = (self.wipe_progress + dt / 0.32).min(1.0);

        // Smooth Chip, Monster & Block interpolation (used by both 3D WebGPU and Amiga Smooth!)
        self.chip_move.progress = (self.chip_move.progress + dt / self.chip_move.duration).min(1.0);
        let target_yaw = self.chip_move.dir.yaw_radians();
        let mut dyaw = (target_yaw - self.chip_yaw) % std::f32::consts::TAU;
        if dyaw > std::f32::consts::PI {
            dyaw -= std::f32::consts::TAU;
        } else if dyaw < -std::f32::consts::PI {
            dyaw += std::f32::consts::TAU;
        }
        self.chip_yaw += dyaw * (1.0 - (-dt * 16.0).exp());

        for (_, mv) in &mut self.monster_moves {
            mv.progress = (mv.progress + dt / mv.duration).min(1.0);
        }
        for b in &mut self.block_anims {
            b.mv.progress = (b.mv.progress + dt / b.mv.duration).min(1.0);
        }
        self.block_anims.retain(|b| b.mv.progress < 1.0);

        // Skip all 3D wave/particle/debris solvers when running Win95 1:1 or Amiga 2D editions!
        if !enable_3d {
            return;
        }

        self.camera_shake = (self.camera_shake - dt * 1.4).max(0.0);
        self.bump_offset *= (1.0 - dt * 14.0).max(0.0);

        if let Some((_, _, ref mut intensity)) = self.flash_light {
            *intensity -= dt * 2.4;
            if *intensity <= 0.01 {
                self.flash_light = None;
            }
        }

        // Only run the 1024-tile pneumatic wall interpolation window right after doors/toggles/popups move!
        if self.wall_anim_timer > 0.0 {
            self.wall_anim_timer = (self.wall_anim_timer - dt).max(0.0);
            let wall_lerp = if self.wall_anim_timer == 0.0 {
                1.0
            } else {
                1.0 - (-dt * 14.0).exp()
            };
            for i in 0..BOARD_CELLS {
                let target = target_wall_height(upper[i]);
                self.wall_heights[i] += (target - self.wall_heights[i]) * wall_lerp;
            }
        }

        if enable_liquids {
            self.fluid.step(dt, self.time);
        }

        if enable_particles {
            // O(1) Canonical Prototype Plume Physics: 92 particles stepped regardless of map fire count!
            self.prototypes.step(dt, self.time, &mut self.rng);
        }

        // Step active transient event particles (splashes, explosions, footsteps, pickups)
        let mut i = 0;
        while i < self.particles.len() {
            let p = &mut self.particles[i];
            p.age += dt;
            if p.age >= p.life {
                self.particles.swap_remove(i);
                continue;
            }
            match p.kind {
                ParticleKind::Flame => {
                    let swirl_x = (self.time * 7.0 + p.seed).sin() * 1.4;
                    let swirl_z = (self.time * 6.3 + p.seed * 1.7).cos() * 1.4;
                    p.vel.y += 2.2 * dt;
                    p.pos += (p.vel + Vec3::new(swirl_x, 0.0, swirl_z) * 0.28) * dt;
                }
                ParticleKind::Smoke => {
                    let drift_x = (self.time * 2.2 + p.seed).sin() * 0.65;
                    let drift_z = (self.time * 1.9 + p.seed * 1.3).cos() * 0.65;
                    p.vel.x *= 1.0 - dt * 1.5;
                    p.vel.z *= 1.0 - dt * 1.5;
                    p.vel.y = (p.vel.y + 0.4 * dt).min(1.85);
                    p.pos += (p.vel + Vec3::new(drift_x, 0.0, drift_z) * 0.45) * dt;
                }
                ParticleKind::Spark | ParticleKind::WaterDrop => {
                    p.vel.y -= 14.5 * dt;
                    p.pos += p.vel * dt;
                    if p.pos.y < 0.03 && p.kind == ParticleKind::Spark {
                        p.pos.y = 0.03;
                        p.vel.y = -p.vel.y * 0.42;
                        p.vel.x *= 0.72;
                        p.vel.z *= 0.72;
                    }
                }
                ParticleKind::PortalMote => {
                    let swirl = self.time * 4.5 + p.seed;
                    p.pos += (p.vel + Vec3::new(swirl.cos() * 0.5, 0.0, swirl.sin() * 0.5)) * dt;
                }
                ParticleKind::Dust => {
                    p.vel *= 1.0 - dt * 3.0;
                    p.pos += p.vel * dt;
                }
            }
            i += 1;
        }

        // Step 3D rigid-body debris shards
        let mut di = 0;
        while di < self.debris.len() {
            let d = &mut self.debris[di];
            d.age += dt;
            if d.age >= d.life {
                self.debris.swap_remove(di);
                continue;
            }
            d.vel.y -= 17.5 * dt;
            d.pos += d.vel * dt;
            d.angle += d.ang_vel * dt;
            if d.pos.y < 0.05 {
                d.pos.y = 0.05;
                if d.vel.y.abs() > 0.8 {
                    d.vel.y = -d.vel.y * 0.46;
                    d.vel.x *= 0.72;
                    d.vel.z *= 0.72;
                    d.ang_vel *= 0.68;
                } else {
                    d.vel = Vec3::ZERO;
                    d.ang_vel = 0.0;
                }
            }
            di += 1;
        }

        for dec in &mut self.decals {
            dec.age += dt;
        }
    }
}

pub fn target_wall_height(t: u8) -> f32 {
    match t {
        tile::WALL
        | tile::HIDDEN_WALL
        | tile::FAKE_WALL
        | tile::FAKE_FLOOR
        | tile::BLUE_DOOR
        | tile::RED_DOOR
        | tile::GREEN_DOOR
        | tile::YELLOW_DOOR
        | tile::SOCKET
        | tile::TOGGLE_WALL
        | tile::CLONE_MACHINE => 1.0,
        _ => 0.0,
    }
}

fn item_fx_color(t: u8) -> [f32; 3] {
    match t {
        tile::BLUE_KEY | tile::BLUE_DOOR | tile::FLIPPER => [0.22, 0.68, 1.0],
        tile::RED_KEY | tile::RED_DOOR | tile::FIRE_BOOTS => [1.0, 0.28, 0.22],
        tile::GREEN_KEY | tile::GREEN_DOOR | tile::SUCTION_BOOTS => [0.22, 0.95, 0.45],
        tile::YELLOW_KEY | tile::YELLOW_DOOR => [1.0, 0.85, 0.20],
        _ => [0.85, 0.94, 1.0],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_prototype_fx_bank_o1_step_and_fluid_zero_water_skip() {
        let mut fx = PhysicsFxWorld::new();
        let mut upper = [tile::FIRE; BOARD_CELLS]; // Extreme stress: 1,024 FIRE tiles!
        let lower = [tile::FLOOR; BOARD_CELLS];
        upper[0] = tile::CHIP_S;
        fx.reset_for_level(0, 0, Dir::South, &upper, &lower);

        assert!(!fx.fluid.has_water, "1024-fire map has zero water");

        // Step 120 frames (2 full seconds) on a 1,024-fire-tile map:
        // Event particle buffer remains 0 (zero ambient particle bloat!),
        // while all 8 canonical fire prototypes step cleanly in O(1) time.
        for _ in 0..120 {
            fx.update(1.0 / 60.0, &upper, true, true, true);
        }
        assert_eq!(fx.particles.len(), 0);
        for cell in &fx.prototypes.fire {
            for p in cell {
                assert!(p.age >= 0.0 && p.age < p.life);
                assert!(p.life > 0.1);
            }
        }
    }
}
