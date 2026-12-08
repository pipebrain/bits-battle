//! Authentic `magical/CHIPS.EXE` (Microsoft Chip's Challenge) Simulation Engine.
//! Implements `logic.asm`, `movement.asm`, and `data.asm` (`TileTable`, `DoTick`, `MonsterLoop`,
//! `SlipLoop`, `SlideMovement`, `MoveChip`, `MoveBlock`, `MoveMonster`, `EnterTrap`, `EnterTeleport`,
//! `PressCloneButton`, `PressTankButton`, `PressToggleButton`, and 16-bit MS CRT `rand()`).

use crate::dat_parser::{BOARD_CELLS, BOARD_SIZE, CloneConnection, LevelData, TrapConnection};
use crate::physics_fx::FxEvent;
use crate::tiles::{
    Autopsy, Dir, SoundEffect, is_chip, is_monster, monster_kind, set_tile_dir, tile,
};

/// Exact 112x6 `TileTable` from `CHIPS.EXE/data.asm:229-341`.
/// Columns: `[chip_can, chip_act, block_can, block_act, mon_can, mon_act]`
pub const TILE_TABLE: [[u8; 6]; 112] = [
    [1, 0, 1, 0, 1, 1], // 0x00 Floor
    [0, 0, 0, 0, 0, 0], // 0x01 Wall
    [1, 1, 0, 0, 0, 0], // 0x02 ICChip
    [2, 2, 1, 2, 2, 2], // 0x03 Water
    [2, 2, 1, 1, 2, 2], // 0x04 Fire
    [0, 0, 0, 0, 0, 0], // 0x05 InvisibleWall
    [2, 4, 2, 1, 2, 1], // 0x06 PanelN
    [2, 4, 2, 1, 2, 1], // 0x07 PanelW
    [2, 4, 2, 1, 2, 1], // 0x08 PanelS
    [2, 4, 2, 1, 2, 1], // 0x09 PanelE
    [2, 0, 0, 0, 0, 0], // 0x0A Block
    [1, 3, 0, 0, 0, 0], // 0x0B Dirt
    [2, 5, 1, 4, 1, 4], // 0x0C Ice
    [2, 5, 1, 4, 1, 4], // 0x0D ForceS
    [0, 0, 0, 0, 0, 0], // 0x0E BlockN
    [0, 0, 0, 0, 0, 0], // 0x0F BlockW
    [0, 0, 0, 0, 0, 0], // 0x10 BlockS
    [0, 0, 0, 0, 0, 0], // 0x11 BlockE
    [2, 5, 1, 4, 1, 4], // 0x12 ForceN
    [2, 5, 1, 4, 1, 4], // 0x13 ForceE
    [2, 5, 1, 4, 1, 4], // 0x14 ForceW
    [1, 4, 1, 1, 0, 0], // 0x15 Exit
    [2, 3, 0, 0, 0, 0], // 0x16 BlueDoor
    [2, 3, 0, 0, 0, 0], // 0x17 RedDoor
    [2, 3, 0, 0, 0, 0], // 0x18 GreenDoor
    [2, 3, 0, 0, 0, 0], // 0x19 YellowDoor
    [2, 5, 2, 4, 2, 4], // 0x1A IceWallNW
    [2, 5, 2, 4, 2, 4], // 0x1B IceWallNE
    [2, 5, 2, 4, 2, 4], // 0x1C IceWallSE
    [2, 5, 2, 4, 2, 4], // 0x1D IceWallSW
    [2, 0, 0, 0, 0, 0], // 0x1E FakeFloor
    [2, 0, 0, 0, 0, 0], // 0x1F FakeWall
    [0, 0, 0, 0, 0, 0], // 0x20 Unused20
    [2, 4, 0, 0, 0, 0], // 0x21 Thief
    [2, 3, 0, 0, 0, 0], // 0x22 Socket
    [1, 4, 1, 1, 1, 1], // 0x23 ToggleButton
    [1, 4, 1, 1, 1, 1], // 0x24 CloneButton
    [0, 0, 0, 0, 0, 0], // 0x25 ToggleWall
    [1, 4, 1, 1, 1, 1], // 0x26 ToggleFloor
    [1, 4, 1, 1, 1, 1], // 0x27 TrapButton
    [1, 4, 1, 1, 1, 1], // 0x28 TankButton
    [1, 7, 1, 7, 1, 7], // 0x29 Teleport
    [1, 2, 1, 5, 1, 5], // 0x2A Bomb
    [1, 6, 1, 6, 1, 6], // 0x2B Trap
    [2, 0, 0, 0, 0, 0], // 0x2C HiddenWall
    [1, 4, 1, 1, 0, 0], // 0x2D Gravel
    [2, 4, 0, 0, 0, 0], // 0x2E PopupWall
    [1, 4, 1, 1, 1, 1], // 0x2F Hint
    [2, 4, 2, 1, 2, 1], // 0x30 PanelSE
    [0, 0, 0, 0, 0, 0], // 0x31 CloneMachine
    [2, 5, 1, 4, 0, 0], // 0x32 ForceRandom
    [0, 0, 0, 0, 0, 0], // 0x33 ChipSplash
    [0, 0, 0, 0, 0, 0], // 0x34 ChipBurned
    [0, 0, 0, 0, 0, 0], // 0x35 ChipBombed
    [0, 0, 0, 0, 0, 0], // 0x36 Unused36
    [0, 0, 0, 0, 0, 0], // 0x37 Unused37
    [0, 0, 0, 0, 0, 0], // 0x38 Unused38
    [0, 0, 0, 0, 0, 0], // 0x39 ChipExit
    [0, 0, 0, 0, 0, 0], // 0x3A Exit2
    [0, 0, 0, 0, 0, 0], // 0x3B Exit3
    [0, 0, 1, 1, 1, 0], // 0x3C SwimN
    [0, 0, 1, 1, 1, 0], // 0x3D SwimW
    [0, 0, 1, 1, 1, 0], // 0x3E SwimS
    [0, 0, 1, 1, 1, 0], // 0x3F SwimE
    // 0x40..=0x63 Monsters (36 entries)
    [2, 2, 0, 0, 0, 0],
    [2, 2, 0, 0, 0, 0],
    [2, 2, 0, 0, 0, 0],
    [2, 2, 0, 0, 0, 0],
    [2, 2, 0, 0, 0, 0],
    [2, 2, 0, 0, 0, 0],
    [2, 2, 0, 0, 0, 0],
    [2, 2, 0, 0, 0, 0],
    [2, 2, 0, 0, 0, 0],
    [2, 2, 0, 0, 0, 0],
    [2, 2, 0, 0, 0, 0],
    [2, 2, 0, 0, 0, 0],
    [2, 2, 0, 0, 0, 0],
    [2, 2, 0, 0, 0, 0],
    [2, 2, 0, 0, 0, 0],
    [2, 2, 0, 0, 0, 0],
    [2, 2, 0, 0, 0, 0],
    [2, 2, 0, 0, 0, 0],
    [2, 2, 0, 0, 0, 0],
    [2, 2, 0, 0, 0, 0],
    [2, 2, 0, 0, 0, 0],
    [2, 2, 0, 0, 0, 0],
    [2, 2, 0, 0, 0, 0],
    [2, 2, 0, 0, 0, 0],
    [2, 2, 0, 0, 0, 0],
    [2, 2, 0, 0, 0, 0],
    [2, 2, 0, 0, 0, 0],
    [2, 2, 0, 0, 0, 0],
    [2, 2, 0, 0, 0, 0],
    [2, 2, 0, 0, 0, 0],
    [2, 2, 0, 0, 0, 0],
    [2, 2, 0, 0, 0, 0],
    [2, 2, 0, 0, 0, 0],
    [2, 2, 0, 0, 0, 0],
    [2, 2, 0, 0, 0, 0],
    [2, 2, 0, 0, 0, 0],
    // 0x64..=0x67 Keys
    [2, 1, 1, 1, 1, 1],
    [2, 1, 1, 1, 1, 1],
    [2, 1, 1, 1, 1, 1],
    [2, 1, 1, 1, 1, 1],
    // 0x68..=0x6B Boots
    [2, 1, 1, 1, 0, 0],
    [2, 1, 1, 1, 0, 0],
    [2, 1, 1, 1, 0, 0],
    [2, 1, 1, 1, 0, 0],
    // 0x6C..=0x6F ChipN..=ChipE
    [0, 0, 1, 1, 1, 0],
    [0, 0, 1, 1, 1, 0],
    [0, 0, 1, 1, 1, 0],
    [0, 0, 1, 1, 1, 0],
];

/// Exact 16-bit Microsoft CRT LCG (`crt.asm:103-126`).
#[derive(Debug, Clone, Copy)]
pub struct MsccRng {
    pub seed: u32,
}

impl MsccRng {
    pub const fn new(seed: u16) -> Self {
        Self { seed: seed as u32 }
    }

    pub fn srand(&mut self, seed: u16) {
        self.seed = seed as u32;
    }

    pub fn rand(&mut self) -> u16 {
        self.seed = self.seed.wrapping_mul(214_013).wrapping_add(2_531_011);
        ((self.seed >> 16) & 0x7FFF) as u16
    }

    pub fn rand_int(&mut self, max: u16) -> u16 {
        self.rand() % max
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Inventory {
    pub blue_keys: u16,
    pub red_keys: u16,
    pub green_keys: u16,
    pub yellow_keys: u16,
    pub flippers: u16,
    pub fire_boots: u16,
    pub ice_skates: u16,
    pub suction_boots: u16,
}

impl Inventory {
    pub fn reset(&mut self, boots_only: bool) {
        if !boots_only {
            self.blue_keys = 0;
            self.red_keys = 0;
            self.green_keys = 0;
            self.yellow_keys = 0;
        }
        self.flippers = 0;
        self.fire_boots = 0;
        self.ice_skates = 0;
        self.suction_boots = 0;
    }

    pub fn have_boots_for_tile(&self, t: u8) -> bool {
        match t {
            tile::WATER => self.flippers > 0,
            tile::FIRE => self.fire_boots > 0,
            tile::ICE | tile::ICE_WALL_NW..=tile::ICE_WALL_SW => self.ice_skates > 0,
            tile::FORCE_S | tile::FORCE_N | tile::FORCE_E | tile::FORCE_W | tile::FORCE_RANDOM => {
                self.suction_boots > 0
            }
            _ => false,
        }
    }

    pub fn can_open_door(&mut self, t: u8, consume: bool) -> bool {
        match t {
            tile::BLUE_DOOR if self.blue_keys > 0 => {
                if consume {
                    self.blue_keys -= 1;
                }
                true
            }
            tile::RED_DOOR if self.red_keys > 0 => {
                if consume {
                    self.red_keys -= 1;
                }
                true
            }
            tile::GREEN_DOOR if self.green_keys > 0 => {
                // GreenKey is never consumed in MSCC!
                true
            }
            tile::YELLOW_DOOR if self.yellow_keys > 0 => {
                if consume {
                    self.yellow_keys -= 1;
                }
                true
            }
            _ => false,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Monster {
    pub id: u32, // Stable visual entity ID for 3D interpolation
    pub tile: u8,
    pub x: i32,
    pub y: i32,
    pub xdir: i32,
    pub ydir: i32,
    pub slipping: bool,
    pub rem_ticks: u8,
}

#[derive(Debug, Clone, Copy)]
pub struct Slipper {
    pub tile: u8,
    pub x: i32,
    pub y: i32,
    pub xdir: i32,
    pub ydir: i32,
    pub is_monster: bool, // Note: misnamed `isblock` in structs.asm; 0=Block, 1=Monster
    pub rem_ticks: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Ruleset {
    /// Strict `CHIPS.EXE` Windows 95 simulation: `110 ms` tick (`2` 20Hz subticks of `55 ms`),
    /// even/odd step parity, latch-open brown trap buttons, `0.44s` idle snap-to-South, `1.1s` MSCC clock.
    MsWin95 = 0,
    /// True 4-Subtick Atari Lynx / Amiga simulation (`50 ms` 20Hz subticks: `4` subticks normal walk,
    /// `2` subticks ice/force-floor slide, `8` subticks Teeth/Blob, diagonal block slapping,
    /// clockwise `E->S->W->N` random force floors, Lynx collision rules, dynamic hold-down traps).
    AmigaLynx = 1,
}

impl Ruleset {
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Ruleset::AmigaLynx,
            _ => Ruleset::MsWin95,
        }
    }

    /// Full step cadence (`0.220s` in Win95 MS, `0.200s` = `4` subticks in Lynx/Amiga).
    pub fn walk_duration_seconds(self) -> f32 {
        match self {
            Ruleset::MsWin95 => 0.220,
            Ruleset::AmigaLynx => 0.200,
        }
    }

    /// Slide step cadence (`0.110s` in Win95 MS, `0.100s` = `2` subticks in Lynx/Amiga).
    pub fn tick_seconds(self) -> f32 {
        match self {
            Ruleset::MsWin95 => 0.110,
            Ruleset::AmigaLynx => 0.100,
        }
    }

    /// Unified `20 Hz` `.TWS` subtick duration (`0.055s` in MS so 2 subticks = `110ms` `DoTick`;
    /// `0.050s` in Lynx so 4 subticks = `200ms` walk & 20 subticks = `1.000s` exact second).
    pub fn subtick_seconds(self) -> f32 {
        match self {
            Ruleset::MsWin95 => 0.055,
            Ruleset::AmigaLynx => 0.050,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SlideWho {
    Chip = 0,
    Block = 1,
    Monster = 2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MonsterMove {
    Blocked = 0,
    Alive = 1,
    Dead = 2,
}

#[inline]
fn idx_of(x: i32, y: i32) -> usize {
    (y as usize) * BOARD_SIZE + (x as usize)
}

#[inline]
fn in_bounds(x: i32, y: i32) -> bool {
    (0..BOARD_SIZE as i32).contains(&x) && (0..BOARD_SIZE as i32).contains(&y)
}

#[inline]
fn turn_left_xy(x: i32, y: i32) -> (i32, i32) {
    match 2 * x + y {
        -2 => (0, 1),
        -1 => (-1, 0),
        1 => (1, 0),
        2 => (0, -1),
        _ => (x, y),
    }
}

#[inline]
fn turn_right_xy(x: i32, y: i32) -> (i32, i32) {
    match 2 * x + y {
        -2 => (0, -1),
        -1 => (1, 0),
        1 => (-1, 0),
        2 => (0, 1),
        _ => (x, y),
    }
}

#[inline]
fn set_tile_dir_xy(orig: u8, xdir: i32, ydir: i32) -> u8 {
    let base = orig & 0xFC;
    match 2 * xdir + ydir {
        -2 => base + 1,
        -1 => base,
        1 => base + 2,
        2 => base + 3,
        _ => orig,
    }
}

#[inline]
fn is_panel(t: u8) -> bool {
    (tile::PANEL_N..=tile::PANEL_E).contains(&t) || t == tile::PANEL_SE
}

#[inline]
fn is_any_button(t: u8) -> bool {
    matches!(
        t,
        tile::TOGGLE_BUTTON | tile::CLONE_BUTTON | tile::TRAP_BUTTON | tile::TANK_BUTTON
    )
}

/// `CheckPanelWalls` (`logic.asm:2921-3076`)
pub fn check_panel_walls(t: u8, xdir: i32, ydir: i32, is_entering: bool) -> bool {
    let (dx, dy) = if is_entering {
        (-xdir, -ydir)
    } else {
        (xdir, ydir)
    };
    let (bn, bw, bs, be) = match t {
        tile::PANEL_N => (true, false, false, false),
        tile::PANEL_W => (false, true, false, false),
        tile::PANEL_S => (false, false, true, false),
        tile::PANEL_E => (false, false, false, true),
        tile::ICE_WALL_NW => (true, true, false, false),
        tile::ICE_WALL_NE => (true, false, false, true),
        tile::ICE_WALL_SE | tile::PANEL_SE => (false, false, true, true),
        tile::ICE_WALL_SW => (false, true, true, false),
        _ => return true,
    };
    if bn && (dx, dy) == (0, -1) {
        return false;
    }
    if bs && (dx, dy) == (0, 1) {
        return false;
    }
    if bw && (dx, dy) == (-1, 0) {
        return false;
    }
    if be && (dx, dy) == (1, 0) {
        return false;
    }
    true
}

pub struct MsccGame {
    pub ruleset: Ruleset,
    pub upper: [u8; BOARD_CELLS],
    pub lower: [u8; BOARD_CELLS],
    pub level_number: u16,
    pub level_title: String,
    pub level_hint: String,
    pub level_password: String,
    pub initial_time_limit: u16,
    pub time_remaining: u16,
    pub chips_remaining: i32,
    pub chip_x: i32,
    pub chip_y: i32,
    pub chip_dir: Dir,
    pub is_sliding: bool,
    pub slide_dir: (i32, i32),
    pub is_buffered: bool,
    pub buffered_dir: (i32, i32),
    pub buffered_slap_dir: Option<Dir>,
    pub held_dir: Option<Dir>,
    pub held_secondary_dir: Option<Dir>,
    pub chip_has_moved: bool,
    lynx_chip_rem: u8,
    lynx_ff_override_ready: bool,
    lynx_hazard_cooldowns: Vec<(i32, i32, u8)>,
    pub lynx_rnd_slide_dir: Dir,
    pub stepping: u8,
    pub tws_tick: u32,
    pub level_initial_rng_seed: u32,
    pub level_initial_rnd_slide_dir: Dir,
    pub level_initial_stepping: u8,
    pub have_mouse_target: bool,
    pub mouse_target: (i32, i32),
    pub idle_tick_count: u16,
    pub step_count: u32,
    pub autopsy: Autopsy,
    pub hint_visible: bool,
    pub level_placard_visible: bool,
    pub restart_count: u16,
    pub melinda_count: u16,
    pub last_level_bonus: u32,
    pub last_time_bonus: u32,
    pub total_score: u32,
    pub paused: bool,
    pub has_started_moving: bool, // Timer waits until first input on a freshly loaded level
    pub inv: Inventory,
    pub monsters: Vec<Monster>,
    pub slip_list: Vec<Slipper>,
    pub toggle_list: Vec<(i32, i32)>,
    pub trap_list: Vec<TrapConnection>,
    pub clone_list: Vec<CloneConnection>,
    pub teleport_list: Vec<(i32, i32)>,
    /// Global `CurrentTick` (`data.asm:216`) — never reset across levels/restarts!
    pub current_tick: u16,
    pub rng: MsccRng,
    pub walker_rng: MsccRng,
    next_monster_id: u32,
    pub pending_fx: Vec<FxEvent>,
    pub pending_sfx: Vec<SoundEffect>,
}

impl MsccGame {
    pub fn new(seed: u16) -> Self {
        Self {
            ruleset: Ruleset::MsWin95,
            upper: [0; BOARD_CELLS],
            lower: [0; BOARD_CELLS],
            level_number: 0,
            level_title: String::new(),
            level_hint: String::new(),
            level_password: String::new(),
            initial_time_limit: 0,
            time_remaining: 0,
            chips_remaining: 0,
            chip_x: 16,
            chip_y: 16,
            chip_dir: Dir::South,
            is_sliding: false,
            slide_dir: (0, 0),
            is_buffered: false,
            buffered_dir: (0, 0),
            buffered_slap_dir: None,
            held_dir: None,
            held_secondary_dir: None,
            chip_has_moved: false,
            lynx_chip_rem: 0,
            lynx_ff_override_ready: false,
            lynx_hazard_cooldowns: Vec::with_capacity(8),
            // Starts at North so first clockwise `turn_right()` pushes East (`rulecomp.html`)!
            lynx_rnd_slide_dir: Dir::North,
            stepping: 0,
            tws_tick: 0,
            level_initial_rng_seed: seed as u32,
            level_initial_rnd_slide_dir: Dir::North,
            level_initial_stepping: 0,
            have_mouse_target: false,
            mouse_target: (0, 0),
            idle_tick_count: 0,
            step_count: 0,
            autopsy: Autopsy::Alive,
            hint_visible: false,
            level_placard_visible: true,
            restart_count: 0,
            melinda_count: 0,
            last_level_bonus: 0,
            last_time_bonus: 0,
            total_score: 0,
            paused: false,
            has_started_moving: false,
            inv: Inventory::default(),
            monsters: Vec::with_capacity(64),
            slip_list: Vec::with_capacity(32),
            toggle_list: Vec::with_capacity(64),
            trap_list: Vec::new(),
            clone_list: Vec::new(),
            teleport_list: Vec::new(),
            current_tick: 0,
            rng: MsccRng::new(seed),
            walker_rng: MsccRng::new(0x5A3C),
            next_monster_id: 1,
            pending_fx: Vec::with_capacity(32),
            pending_sfx: Vec::with_capacity(16),
        }
    }

    /// `InitBoard` (`logic.asm:687-926`) + `LoadAndStartLevel` (`seg4.asm:346`).
    pub fn load_level(&mut self, data: &LevelData) {
        if self.level_number == data.number && self.has_started_moving && self.autopsy != Autopsy::LevelComplete {
            self.restart_count = self.restart_count.saturating_add(1);
            if self.step_count >= 30 {
                self.melinda_count = self.melinda_count.saturating_add(1);
            }
        } else if self.level_number != data.number {
            self.restart_count = 0;
            self.melinda_count = 0;
        }
        self.upper = data.upper;
        self.lower = data.lower;
        self.level_number = data.number;
        self.level_title = data.title.clone();
        self.level_hint = data.hint.clone();
        self.level_password = data.password.clone();
        self.initial_time_limit = data.time_limit;
        self.time_remaining = data.time_limit;
        self.chips_remaining = data.chips_required as i32;
        self.chip_x = 0;
        self.chip_y = 0;
        self.chip_dir = Dir::South;
        self.is_sliding = false;
        self.slide_dir = (0, 0);
        self.is_buffered = false;
        self.buffered_dir = (0, 0);
        self.buffered_slap_dir = None;
        self.held_dir = None;
        self.held_secondary_dir = None;
        self.chip_has_moved = false;
        self.lynx_chip_rem = 0;
        self.lynx_ff_override_ready = false;
        self.lynx_hazard_cooldowns.clear();
        self.tws_tick = 0;
        // Under Lynx, walkers re-seed deterministically at the start of every level (`rulecomp.html`)!
        self.walker_rng = MsccRng::new(0x5A3C);
        self.level_initial_rng_seed = self.rng.seed;
        self.level_initial_rnd_slide_dir = self.lynx_rnd_slide_dir;
        self.level_initial_stepping = if self.ruleset == Ruleset::MsWin95 {
            if (self.current_tick & 1) != 0 { 4 } else { 0 }
        } else {
            self.stepping & 7
        };
        self.have_mouse_target = false;
        self.idle_tick_count = 0;
        self.step_count = 0;
        self.autopsy = Autopsy::Alive;
        self.hint_visible = false;
        self.level_placard_visible = true;
        self.last_level_bonus = 0;
        self.last_time_bonus = 0;
        self.paused = false;
        self.has_started_moving = false;
        self.inv.reset(false);
        self.monsters.clear();
        self.slip_list.clear();
        self.toggle_list.clear();
        self.teleport_list.clear();
        self.trap_list = data.traps.clone();
        self.clone_list = data.clones.clone();
        self.pending_fx.clear();
        self.pending_sfx.clear();

        // 1. Populate MonsterList from InitialMonsterList
        for &(mx, my) in &data.initial_monsters {
            let x = mx as i32;
            let y = my as i32;
            if !in_bounds(x, y) {
                continue;
            }
            let t = self.upper[idx_of(x, y)];
            if is_monster(t) {
                let d = Dir::from_low_bits(t);
                let (dx, dy) = d.delta();
                self.new_monster(t, x, y, dx, dy, false);
            }
        }

        // 2. Row-major board scan for ToggleWall/Floor, Teleport, and ChipN..ChipE
        for y in 0..BOARD_SIZE as i32 {
            for x in 0..BOARD_SIZE as i32 {
                let pos = idx_of(x, y);
                let mut t = self.upper[pos];
                if is_monster(t) {
                    t = self.lower[pos];
                }
                match t {
                    tile::TOGGLE_WALL | tile::TOGGLE_FLOOR => self.toggle_list.push((x, y)),
                    tile::TELEPORT => self.teleport_list.push((x, y)),
                    tile::CHIP_N..=tile::CHIP_E => {
                        self.chip_x = x;
                        self.chip_y = y;
                        self.chip_dir = Dir::from_low_bits(t);
                    }
                    _ => {}
                }
            }
        }
    }

    pub fn take_events(&mut self) -> (Vec<FxEvent>, Vec<SoundEffect>) {
        (
            std::mem::take(&mut self.pending_fx),
            std::mem::take(&mut self.pending_sfx),
        )
    }

    /// Configure exact deterministic `.TWS` starting state immediately after `load_level`.
    pub fn apply_tws_start_state(&mut self, prng_seed: u32, stepping: u8, rnd_slide_dir: Dir) {
        self.rng.seed = prng_seed;
        self.stepping = stepping & 7;
        self.lynx_rnd_slide_dir = rnd_slide_dir;
        if self.ruleset == Ruleset::MsWin95 {
            self.current_tick = if (stepping & 4) != 0 { 1 } else { 0 };
        }
        self.tws_tick = 0;
        self.level_initial_rng_seed = prng_seed;
        self.level_initial_rnd_slide_dir = rnd_slide_dir;
        self.level_initial_stepping = self.stepping;
    }

    /// Synchronous key/D-pad directional press (`WM_KEYDOWN` in `seg2.asm:4000`).
    pub fn input_direction(&mut self, dir: Dir) {
        if self.paused || self.autopsy != Autopsy::Alive {
            return;
        }
        self.level_placard_visible = false;
        self.has_started_moving = true;
        let (dx, dy) = dir.delta();
        if self.ruleset == Ruleset::AmigaLynx {
            if self.lynx_chip_rem == 0 && !self.is_sliding {
                let ok = self.move_chip((dx, dy), true, true);
                if ok {
                    self.lynx_chip_rem = self.lynx_move_duration_for_chip();
                } else {
                    // Lynx failed move imposes zero cooldown — can retry next 50ms subtick!
                    self.chip_has_moved = false;
                }
            } else {
                self.is_buffered = true;
                self.buffered_dir = (dx, dy);
            }
        } else {
            self.move_chip((dx, dy), true, true);
        }
    }

    /// Lynx diagonal / simultaneous two-key input (`primary` movement + `secondary` perpendicular block slap).
    pub fn input_diagonal(&mut self, primary: Dir, secondary: Dir) {
        if self.paused || self.autopsy != Autopsy::Alive {
            return;
        }
        self.level_placard_visible = false;
        self.has_started_moving = true;
        if self.ruleset == Ruleset::AmigaLynx {
            if self.lynx_chip_rem == 0 && !self.is_sliding {
                self.try_lynx_block_slap(secondary);
                let ok = self.move_chip(primary.delta(), true, true);
                if ok {
                    self.lynx_chip_rem = self.lynx_move_duration_for_chip();
                } else {
                    self.chip_has_moved = false;
                }
            } else {
                self.is_buffered = true;
                self.buffered_dir = primary.delta();
                self.buffered_slap_dir = Some(secondary);
            }
        } else {
            self.input_direction(primary);
        }
    }

    /// Update continuous held primary & optional perpendicular subordinate direction (for Lynx block slapping).
    pub fn set_held_direction(&mut self, dir: Option<Dir>) {
        if self.paused || self.autopsy != Autopsy::Alive {
            self.held_dir = None;
            self.held_secondary_dir = None;
            return;
        }
        if dir.is_some() {
            self.level_placard_visible = false;
            self.has_started_moving = true;
        }
        self.held_dir = dir;
    }

    pub fn set_held_secondary_direction(&mut self, dir: Option<Dir>) {
        if self.paused || self.autopsy != Autopsy::Alive {
            self.held_secondary_dir = None;
            return;
        }
        self.held_secondary_dir = dir;
    }

    /// Tap / click-to-walk target (`WM_LBUTTONDOWN`).
    pub fn input_target_tile(&mut self, tx: i32, ty: i32) {
        if self.paused || self.autopsy != Autopsy::Alive || !in_bounds(tx, ty) {
            return;
        }
        self.level_placard_visible = false;
        self.has_started_moving = true;
        self.have_mouse_target = true;
        self.mouse_target = (tx, ty);
        self.is_buffered = false;
    }

    fn lynx_move_duration_for_chip(&self) -> u8 {
        if self.is_sliding {
            let low = self.lower[idx_of(self.chip_x, self.chip_y)];
            if matches!(
                low,
                tile::ICE
                    | tile::ICE_WALL_NW..=tile::ICE_WALL_SW
                    | tile::FORCE_N
                    | tile::FORCE_S
                    | tile::FORCE_E
                    | tile::FORCE_W
                    | tile::FORCE_RANDOM
            ) {
                return 2;
            }
        }
        4
    }

    fn try_lynx_block_slap(&mut self, slap_dir: Dir) -> bool {
        let (sx, sy) = slap_dir.delta();
        let bx = self.chip_x + sx;
        let by = self.chip_y + sy;
        if in_bounds(bx, by)
            && self.upper[idx_of(bx, by)] == tile::BLOCK
            && self.find_slipper(bx, by).is_none()
        {
            return self.move_block((bx, by), (sx, sy), 0xFF, None);
        }
        false
    }

    /// Unified `20 Hz` `.TWS` subtick step (`55 ms` half-`DoTick` in `MsWin95`; `50 ms` frame in `AmigaLynx`).
    pub fn step_20hz_subtick(&mut self) {
        if self.paused || !self.has_started_moving || self.autopsy != Autopsy::Alive {
            return;
        }
        self.tws_tick = self.tws_tick.saturating_add(1);
        match self.ruleset {
            Ruleset::MsWin95 => {
                if (self.tws_tick & 1) == 0 {
                    self.step_ms_dotick();
                }
            }
            Ruleset::AmigaLynx => {
                self.step_lynx_subtick();
            }
        }
    }

    /// Advance one full MS `110 ms` `DoTick` (or 2 Lynx `50 ms` subticks when called from legacy 10Hz tests).
    pub fn step_tick(&mut self) {
        if self.paused || !self.has_started_moving || self.autopsy != Autopsy::Alive {
            return;
        }
        match self.ruleset {
            Ruleset::MsWin95 => {
                self.tws_tick = self.tws_tick.saturating_add(2);
                self.step_ms_dotick();
            }
            Ruleset::AmigaLynx => {
                self.tws_tick = self.tws_tick.saturating_add(1);
                self.step_lynx_subtick();
            }
        }
    }

    /// Authentic 4-subtick (`50 ms` / `20 Hz`) Atari Lynx simulation frame (`rulecomp.html`).
    pub fn step_lynx_subtick(&mut self) {
        if self.paused || !self.has_started_moving || self.autopsy != Autopsy::Alive {
            return;
        }
        self.current_tick = self.current_tick.wrapping_add(1);
        let subtick = self.tws_tick.wrapping_add(self.stepping as u32);

        // 1. Decay 6-subtick Lynx bomb/water splash cooldowns
        for entry in &mut self.lynx_hazard_cooldowns {
            entry.2 = entry.2.saturating_sub(1);
        }
        self.lynx_hazard_cooldowns.retain(|e| e.2 > 0);

        // 2. Chip 4-subtick / 2-subtick motion timer
        self.lynx_chip_rem = self.lynx_chip_rem.saturating_sub(1);
        if self.lynx_chip_rem == 0 && self.autopsy == Autopsy::Alive {
            self.chip_has_moved = false;

            if self.is_sliding {
                let cur_low = self.lower[idx_of(self.chip_x, self.chip_y)];
                let on_force = matches!(
                    cur_low,
                    tile::FORCE_N
                        | tile::FORCE_S
                        | tile::FORCE_E
                        | tile::FORCE_W
                        | tile::FORCE_RANDOM
                );

                // Lynx Force-Floor alternation: after 1 involuntary force-floor slide, Chip may
                // substitute a perpendicular voluntary move (`rulecomp.html`)!
                let mut substituted = false;
                if on_force && self.lynx_ff_override_ready {
                    let cand = if self.is_buffered {
                        Some(self.buffered_dir)
                    } else {
                        self.held_dir.map(|d| d.delta())
                    };
                    if let Some(vd) = cand {
                        let same = vd == self.slide_dir;
                        let opposite = vd == (-self.slide_dir.0, -self.slide_dir.1);
                        if !same && !opposite {
                            self.is_buffered = false;
                            self.buffered_slap_dir = None;
                            self.lynx_ff_override_ready = false;
                            let moved = self.move_chip(vd, true, true);
                            self.chip_has_moved = false;
                            if moved {
                                self.lynx_chip_rem = self.lynx_move_duration_for_chip();
                                substituted = true;
                            }
                        }
                    }
                }

                if !substituted && self.autopsy == Autopsy::Alive {
                    let sdir = self.slide_dir;
                    let moved = self.move_chip(sdir, false, true);
                    if !moved && self.is_sliding && self.autopsy == Autopsy::Alive {
                        let mut rev = (-self.slide_dir.0, -self.slide_dir.1);
                        let (cx, cy) = (self.chip_x, self.chip_y);
                        self.slide_movement((cx, cy), (cx, cy), &mut rev, SlideWho::Chip, None);
                        let sdir2 = self.slide_dir;
                        let moved2 = self.move_chip(sdir2, false, true);
                        if !moved2 && self.autopsy == Autopsy::Alive {
                            let mut rev2 = (-self.slide_dir.0, -self.slide_dir.1);
                            let (cx2, cy2) = (self.chip_x, self.chip_y);
                            self.slide_movement(
                                (cx2, cy2),
                                (cx2, cy2),
                                &mut rev2,
                                SlideWho::Chip,
                                None,
                            );
                        }
                    }
                    let new_low = self.lower[idx_of(self.chip_x, self.chip_y)];
                    self.lynx_ff_override_ready = matches!(
                        new_low,
                        tile::FORCE_N
                            | tile::FORCE_S
                            | tile::FORCE_E
                            | tile::FORCE_W
                            | tile::FORCE_RANDOM
                    );
                    self.lynx_chip_rem = if self.is_sliding {
                        self.lynx_move_duration_for_chip()
                    } else {
                        4
                    };
                }
            } else {
                // Subordinate perpendicular Block Slap!
                if let Some(slap) = self.buffered_slap_dir.take().or(self.held_secondary_dir) {
                    self.try_lynx_block_slap(slap);
                }

                // Voluntary move (0 cooldown on failed attempt!)
                if self.is_buffered {
                    let bdir = self.buffered_dir;
                    self.is_buffered = false;
                    self.have_mouse_target = false;
                    if self.move_chip(bdir, true, true) {
                        self.lynx_chip_rem = self.lynx_move_duration_for_chip();
                    } else {
                        self.chip_has_moved = false;
                    }
                } else if let Some(hdir) = self.held_dir {
                    self.have_mouse_target = false;
                    if self.move_chip(hdir.delta(), true, true) {
                        self.lynx_chip_rem = self.lynx_move_duration_for_chip();
                    } else {
                        self.chip_has_moved = false;
                    }
                } else if self.have_mouse_target {
                    let prev_pos = (self.chip_x, self.chip_y);
                    self.do_mouse_step_even_tick();
                    if (self.chip_x, self.chip_y) != prev_pos {
                        self.lynx_chip_rem = self.lynx_move_duration_for_chip();
                    }
                } else if self.lower[idx_of(self.chip_x, self.chip_y)] == tile::TRAP
                    && !self.is_trap_closed(self.chip_x, self.chip_y)
                {
                    // Under Lynx, when a brown button opens a beartrap, Chip departs involuntarily
                    let d = self.chip_dir.delta();
                    if self.move_chip(d, false, true) {
                        self.lynx_chip_rem = self.lynx_move_duration_for_chip();
                    }
                }
            }
        }

        if self.autopsy != Autopsy::Alive {
            return;
        }

        // 3. Sliding Blocks & Slipping Monsters (2-subtick double speed; 4-subtick for Blob)
        self.slip_loop_lynx();
        if self.autopsy != Autopsy::Alive {
            if self.autopsy != Autopsy::LevelComplete {
                self.held_dir = None;
                self.pending_sfx.push(SoundEffect::ChipDeath);
            }
            return;
        }

        // 4. Non-Slipping Monsters (4-subtick normal speed, 8-subtick Teeth & Blob)
        if !self.monsters.is_empty() {
            let is_half_speed_turn = (subtick % 8) == 0;
            self.monster_loop_lynx(is_half_speed_turn);
            if self.autopsy != Autopsy::Alive && self.autopsy != Autopsy::LevelComplete {
                self.held_dir = None;
                self.pending_sfx.push(SoundEffect::ChipDeath);
                return;
            }
        }

        // 5. True 20Hz Game Clock Countdown (20 subticks * 50ms = 1.000s)
        if self.time_remaining > 0 && self.tws_tick > 0 && (self.tws_tick % 20) == 0 {
            self.time_remaining -= 1;
            if self.time_remaining <= 15 && self.time_remaining > 0 {
                self.pending_sfx.push(SoundEffect::Tick);
            }
            if self.time_remaining == 0 {
                self.held_dir = None;
                self.pending_sfx.push(SoundEffect::ChipDeathByTime);
                self.autopsy = Autopsy::OutOfTime;
            }
        }
    }

    fn step_ms_dotick(&mut self) {
        self.current_tick = self.current_tick.wrapping_add(1);
        let tick = self.current_tick;

        if (tick & 1) == 0 {
            // === EVEN TICK PHASE 1: Chip voluntary / buffered / held / mouse / idle ===
            if !self.is_sliding {
                if self.chip_has_moved {
                    self.chip_has_moved = false;
                } else if self.is_buffered {
                    let bdir = self.buffered_dir;
                    self.is_buffered = false;
                    self.have_mouse_target = false;
                    if self.autopsy == Autopsy::Alive {
                        self.move_chip(bdir, true, true);
                        self.chip_has_moved = false;
                    }
                } else if let Some(hdir) = self.held_dir {
                    self.have_mouse_target = false;
                    if self.autopsy == Autopsy::Alive {
                        self.move_chip(hdir.delta(), true, true);
                        self.chip_has_moved = false;
                    }
                } else if self.have_mouse_target {
                    self.do_mouse_step_even_tick();
                } else {
                    let prev_idle = self.idle_tick_count;
                    self.idle_tick_count = self.idle_tick_count.saturating_add(1);
                    if prev_idle >= 2 {
                        let cidx = idx_of(self.chip_x, self.chip_y);
                        let up = self.upper[cidx];
                        if up != tile::CHIP_S && up != tile::SWIM_S {
                            self.upper[cidx] = if self.lower[cidx] == tile::WATER {
                                tile::SWIM_S
                            } else {
                                tile::CHIP_S
                            };
                            self.chip_dir = Dir::South;
                        }
                    }
                }
            }

            // === EVEN TICK PHASE 2: Non-slipping Monsters ===
            if self.autopsy == Autopsy::Alive && !self.monsters.is_empty() {
                let is_even_turn = (tick & 3) == 0;
                self.monster_loop(is_even_turn);
                if self.autopsy != Autopsy::Alive && self.autopsy != Autopsy::LevelComplete {
                    self.held_dir = None;
                    self.pending_sfx.push(SoundEffect::ChipDeath);
                    return;
                }
            }
        } else {
            // === ODD TICK PHASE 1b: Buffered keystroke ===
            if self.is_buffered && !self.is_sliding && !self.chip_has_moved {
                let bdir = self.buffered_dir;
                if self.autopsy == Autopsy::Alive {
                    self.move_chip(bdir, true, true);
                }
                self.is_buffered = false;
                self.have_mouse_target = false;
            }
        }

        if self.autopsy != Autopsy::Alive {
            return;
        }

        // === ALL TICKS PHASE 3: Chip sliding + Force-Floor override ===
        if self.is_sliding {
            self.idle_tick_count = 0;
            let sdir = self.slide_dir;
            let moved = self.move_chip(sdir, false, true);
            if !moved && self.is_sliding && self.autopsy == Autopsy::Alive {
                // Bounce back immediately on the same tick
                let mut rev = (-self.slide_dir.0, -self.slide_dir.1);
                let cx = self.chip_x;
                let cy = self.chip_y;
                self.slide_movement((cx, cy), (cx, cy), &mut rev, SlideWho::Chip, None);
                let sdir2 = self.slide_dir;
                let moved2 = self.move_chip(sdir2, false, true);
                if !moved2 && self.autopsy == Autopsy::Alive {
                    let mut rev2 = (-self.slide_dir.0, -self.slide_dir.1);
                    let cx2 = self.chip_x;
                    let cy2 = self.chip_y;
                    self.slide_movement((cx2, cy2), (cx2, cy2), &mut rev2, SlideWho::Chip, None);
                }
            }

            if self.autopsy != Autopsy::Alive {
                return;
            }

            if self.chip_has_moved {
                self.chip_has_moved = false;
            } else if self.is_buffered {
                let bdir = self.buffered_dir;
                if !(self.is_sliding && bdir == self.slide_dir) {
                    self.move_chip(bdir, true, true);
                }
                self.is_buffered = false;
                self.have_mouse_target = false;
            } else if let Some(hdir) = self.held_dir {
                let hd = hdir.delta();
                if !(self.is_sliding && hd == self.slide_dir) {
                    self.move_chip(hd, true, true);
                }
            } else if self.have_mouse_target {
                self.do_mouse_step_after_sliding();
            }
        }

        if self.autopsy != Autopsy::Alive {
            return;
        }

        // === ALL TICKS PHASE 4: SlipList ===
        self.slip_loop();
        if self.autopsy != Autopsy::Alive {
            if self.autopsy != Autopsy::LevelComplete {
                self.pending_sfx.push(SoundEffect::ChipDeath);
            }
            return;
        }

        // === ALL TICKS PHASE 5: Game Clock Countdown ===
        if self.time_remaining > 0 && tick != 0 && (tick % 10) == 0 {
            self.time_remaining -= 1;
            if self.time_remaining <= 15 && self.time_remaining > 0 {
                self.pending_sfx.push(SoundEffect::Tick);
            }
            if self.time_remaining == 0 {
                self.pending_sfx.push(SoundEffect::ChipDeathByTime);
                self.autopsy = Autopsy::OutOfTime;
            }
        }
    }

    fn pick_mouse_dirs(&self) -> ((i32, i32), (i32, i32), bool) {
        let dx = self.mouse_target.0 - self.chip_x;
        let dy = self.mouse_target.1 - self.chip_y;
        let orthogonal = dx == 0 || dy == 0;
        let primary = if dy.abs() >= dx.abs() {
            (0, if dy > 0 { 1 } else { -1 })
        } else {
            (if dx > 0 { 1 } else { -1 }, 0)
        };
        let secondary = if dy.abs() >= dx.abs() {
            (dx.signum(), 0)
        } else {
            (0, dy.signum())
        };
        (primary, secondary, orthogonal)
    }

    fn do_mouse_step_even_tick(&mut self) {
        if (self.chip_x, self.chip_y) == self.mouse_target {
            self.have_mouse_target = false;
            self.chip_has_moved = false;
            return;
        }
        let (dir1, dir2, orthogonal) = self.pick_mouse_dirs();
        if self.autopsy == Autopsy::Alive
            && !self.move_chip(dir1, true, orthogonal)
            && self.have_mouse_target
            && self.autopsy == Autopsy::Alive
        {
            self.chip_has_moved = false;
            if dir2 == (0, 0) || !self.move_chip(dir2, true, true) {
                self.have_mouse_target = false;
            }
        }
        if self.autopsy != Autopsy::Alive || (self.chip_x, self.chip_y) == self.mouse_target {
            self.have_mouse_target = false;
        }
        self.chip_has_moved = false;
    }

    fn do_mouse_step_after_sliding(&mut self) {
        if (self.chip_x, self.chip_y) == self.mouse_target {
            self.have_mouse_target = false;
            return;
        }
        let (dir1, dir2, orthogonal) = self.pick_mouse_dirs();
        if self.autopsy == Autopsy::Alive && !(self.is_sliding && dir1 == self.slide_dir) {
            if !self.move_chip(dir1, true, orthogonal)
                && self.have_mouse_target
                && self.autopsy == Autopsy::Alive
                && !(self.is_sliding && dir2 == self.slide_dir)
                && (dir2 == (0, 0) || !self.move_chip(dir2, true, true))
            {
                self.have_mouse_target = false;
            }
        }
        if self.autopsy != Autopsy::Alive || (self.chip_x, self.chip_y) == self.mouse_target {
            self.have_mouse_target = false;
        }
    }

    fn new_monster(
        &mut self,
        t: u8,
        x: i32,
        y: i32,
        xdir: i32,
        ydir: i32,
        cloning: bool,
    ) {
        let pos = idx_of(x, y);
        let mut lower_t = self.lower[pos];
        if !cloning && lower_t == tile::CLONE_MACHINE {
            return;
        }

        let id = self.next_monster_id;
        self.next_monster_id += 1;
        self.monsters.push(Monster {
            id,
            tile: t,
            x,
            y,
            xdir,
            ydir,
            slipping: false,
            rem_ticks: 0,
        });

        if self.upper[pos] != t {
            self.lower[pos] = self.upper[pos];
            lower_t = self.lower[pos];
        }
        self.upper[pos] = t;

        if lower_t == tile::TRAP {
            self.enter_trap((x, y), (-1, -1));
            return;
        }

        if is_chip(lower_t) {
            self.autopsy = Autopsy::Eaten;
        }
    }

    fn find_monster(&self, x: i32, y: i32) -> Option<usize> {
        self.monsters.iter().position(|m| m.x == x && m.y == y)
    }

    fn delete_monster(&mut self, idx: usize) {
        if idx >= self.monsters.len() {
            return;
        }
        if self.monsters[idx].slipping {
            let (mx, my) = (self.monsters[idx].x, self.monsters[idx].y);
            self.delete_slipper_at(mx, my);
        }
        self.monsters.remove(idx);
    }

    fn find_slipper(&self, x: i32, y: i32) -> Option<usize> {
        self.slip_list.iter().position(|s| s.x == x && s.y == y)
    }

    fn delete_slipper_at(&mut self, x: i32, y: i32) {
        if let Some(si) = self.find_slipper(x, y) {
            if self.slip_list[si].is_monster
                && let Some(mi) = self.find_monster(x, y)
            {
                self.monsters[mi].slipping = false;
            }
            self.slip_list.remove(si);
        }
    }

    fn find_trap_span(&self, tx: i32, ty: i32) -> Option<(usize, usize)> {
        let first = self
            .trap_list
            .iter()
            .position(|c| c.trap_x as i32 == tx && c.trap_y as i32 == ty)?;
        let mut last = first;
        while last + 1 < self.trap_list.len()
            && self.trap_list[last + 1].trap_x as i32 == tx
            && self.trap_list[last + 1].trap_y as i32 == ty
        {
            last += 1;
        }
        Some((first, last))
    }

    fn is_trap_closed(&self, tx: i32, ty: i32) -> bool {
        match self.ruleset {
            Ruleset::MsWin95 => match self
                .trap_list
                .iter()
                .position(|c| c.trap_x as i32 == tx && c.trap_y as i32 == ty)
            {
                None => true,
                Some(idx) => self.trap_list[idx].flag == 1,
            },
            Ruleset::AmigaLynx => {
                // Amiga / Lynx dynamic hold-button rule: trap is open iff at least one
                // connected brown TrapButton currently has an entity standing on it!
                let mut found_any = false;
                for c in &self.trap_list {
                    if c.trap_x as i32 == tx && c.trap_y as i32 == ty {
                        found_any = true;
                        let bx = c.button_x as i32;
                        let by = c.button_y as i32;
                        if in_bounds(bx, by) && self.upper[idx_of(bx, by)] != tile::TRAP_BUTTON {
                            return false;
                        }
                    }
                }
                let _ = found_any;
                true
            }
        }
    }

    fn enter_trap(&mut self, dest: (i32, i32), src: (i32, i32)) {
        let Some((first, last)) = self.find_trap_span(dest.0, dest.1) else {
            return;
        };
        let mut flag = 1u16;
        for i in first..=last {
            let bx = self.trap_list[i].button_x as i32;
            let by = self.trap_list[i].button_y as i32;
            if in_bounds(bx, by)
                && self.upper[idx_of(bx, by)] != tile::TRAP_BUTTON
                && (bx, by) != src
            {
                flag = 0;
                break;
            }
        }
        for i in first..=last {
            self.trap_list[i].flag = flag;
        }
    }

    fn press_trap_button(&mut self, bx: i32, by: i32) {
        self.pending_sfx.push(SoundEffect::Switch);
        let Some(ci) = self
            .trap_list
            .iter()
            .position(|c| c.button_x as i32 == bx && c.button_y as i32 == by)
        else {
            return;
        };
        let tx = self.trap_list[ci].trap_x as i32;
        let ty = self.trap_list[ci].trap_y as i32;
        if let Some((first, last)) = self.find_trap_span(tx, ty) {
            for i in first..=last {
                self.trap_list[i].flag = 0;
            }
        }
    }

    fn press_toggle_button(&mut self) {
        self.pending_sfx.push(SoundEffect::Switch);
        for i in 0..self.toggle_list.len() {
            let (tx, ty) = self.toggle_list[i];
            let p = idx_of(tx, ty);
            if self.upper[p] == tile::TOGGLE_WALL {
                self.upper[p] = tile::TOGGLE_FLOOR;
            } else if self.upper[p] == tile::TOGGLE_FLOOR {
                self.upper[p] = tile::TOGGLE_WALL;
            }
            if self.lower[p] == tile::TOGGLE_WALL {
                self.lower[p] = tile::TOGGLE_FLOOR;
            } else if self.lower[p] == tile::TOGGLE_FLOOR {
                self.lower[p] = tile::TOGGLE_WALL;
            }
        }
    }

    fn press_tank_button(&mut self) {
        self.pending_sfx.push(SoundEffect::Switch);
        for i in 0..self.monsters.len() {
            let t = self.monsters[i].tile;
            if (tile::TANK_N..=tile::TANK_E).contains(&t) {
                if self.ruleset == Ruleset::AmigaLynx && self.monsters[i].rem_ticks > 0 {
                    continue;
                }
                let d = Dir::from_low_bits(t).turn_around();
                let (nx, ny) = d.delta();
                let nt = set_tile_dir(t, d);
                self.monsters[i].xdir = nx;
                self.monsters[i].ydir = ny;
                self.monsters[i].tile = nt;
                let p = idx_of(self.monsters[i].x, self.monsters[i].y);
                self.upper[p] = nt;
            }
        }
    }

    fn press_clone_button(&mut self, bx: i32, by: i32) {
        self.pending_sfx.push(SoundEffect::Switch);
        let Some(ci) = self
            .clone_list
            .iter()
            .position(|c| c.button_x as i32 == bx && c.button_y as i32 == by)
        else {
            return;
        };
        let mx = self.clone_list[ci].machine_x as i32;
        let my = self.clone_list[ci].machine_y as i32;
        if !in_bounds(mx, my) {
            return;
        }
        let clone_tile = self.upper[idx_of(mx, my)];
        if is_monster(clone_tile) {
            let d = Dir::from_low_bits(clone_tile);
            let (dx, dy) = d.delta();
            let dest_x = mx + dx;
            let dest_y = my + dy;
            if !in_bounds(dest_x, dest_y) {
                return;
            }
            let can_enter = self
                .monster_can_enter_tile(clone_tile, (dest_x, dest_y), (dx, dy))
                .is_some()
                || self.upper[idx_of(dest_x, dest_y)] == clone_tile;
            if can_enter && self.find_monster(mx, my).is_none() {
                self.new_monster(clone_tile, mx, my, dx, dy, true);
                self.pending_fx.push(FxEvent::CloneSpawned { x: mx, y: my });
                // Under Lynx, a cloned creature departs the clone machine immediately (`rulecomp.html`)!
                if self.ruleset == Ruleset::AmigaLynx
                    && let Some(mi) = self.find_monster(mx, my)
                {
                    let mut pos = (mx, my);
                    let mut ndir = (dx, dy);
                    let s = self.move_monster(&mut pos, &mut ndir, clone_tile);
                    if s == MonsterMove::Alive {
                        let t = self.upper[idx_of(pos.0, pos.1)];
                        self.monsters[mi].tile = t;
                        self.monsters[mi].x = pos.0;
                        self.monsters[mi].y = pos.1;
                        self.monsters[mi].xdir = ndir.0;
                        self.monsters[mi].ydir = ndir.1;
                        self.monsters[mi].rem_ticks =
                            if (tile::TEETH_N..=tile::TEETH_E).contains(&t)
                                || (tile::BLOB_N..=tile::BLOB_E).contains(&t)
                            {
                                8
                            } else {
                                4
                            };
                    } else if s == MonsterMove::Dead {
                        self.delete_monster(mi);
                    }
                }
            }
        } else if (tile::BLOCK_N..=tile::BLOCK_E).contains(&clone_tile) {
            let d = Dir::from_low_bits(clone_tile - tile::BLOCK_N);
            let (dx, dy) = d.delta();
            let dest_x = mx + dx;
            let dest_y = my + dy;
            if !in_bounds(dest_x, dest_y) {
                return;
            }
            if self
                .block_can_enter_tile(tile::BLOCK, (dest_x, dest_y), (dx, dy))
                .is_some()
            {
                self.pending_fx.push(FxEvent::CloneSpawned { x: mx, y: my });
                self.move_block((mx, my), (dx, dy), tile::BLOCK, None);
            }
        }
    }

    fn trigger_button(&mut self, btn_tile: u8, pos: (i32, i32)) {
        match btn_tile {
            tile::TOGGLE_BUTTON => self.press_toggle_button(),
            tile::CLONE_BUTTON => self.press_clone_button(pos.0, pos.1),
            tile::TRAP_BUTTON => self.press_trap_button(pos.0, pos.1),
            tile::TANK_BUTTON => self.press_tank_button(),
            _ => {}
        }
    }

    fn enter_teleport(&mut self, dest: &mut (i32, i32), dir: (i32, i32), who: SlideWho) {
        let Some(start_idx) = self
            .teleport_list
            .iter()
            .position(|&(tx, ty)| tx == dest.0 && ty == dest.1)
        else {
            return;
        };
        if self.teleport_list.len() <= 1 {
            return;
        }
        let orig_tile = self.upper[idx_of(dest.0, dest.1)];
        let len = self.teleport_list.len();
        let mut cur = if start_idx == 0 { len - 1 } else { start_idx - 1 };

        while cur != start_idx {
            let (tx, ty) = self.teleport_list[cur];
            if self.upper[idx_of(tx, ty)] == tile::TELEPORT {
                let ex = tx + dir.0;
                let ey = ty + dir.1;
                if in_bounds(ex, ey) {
                    let ok = match who {
                        SlideWho::Chip => {
                            if self.upper[idx_of(ex, ey)] == tile::BLOCK
                                && !self.move_block((ex, ey), dir, 0xFF, None)
                            {
                                false
                            } else {
                                self.chip_can_enter_tile((ex, ey), dir, false, true).is_some()
                            }
                        }
                        SlideWho::Block => self
                            .block_can_enter_tile(orig_tile, (ex, ey), dir)
                            .is_some(),
                        SlideWho::Monster => self
                            .monster_can_enter_tile(orig_tile, (ex, ey), dir)
                            .is_some(),
                    };
                    if ok {
                        if who == SlideWho::Chip {
                            self.pending_sfx.push(SoundEffect::Teleport);
                        }
                        let from = *dest;
                        *dest = (tx, ty);
                        self.pending_fx.push(FxEvent::Teleported { from, to: *dest });
                        return;
                    }
                }
            }
            cur = if cur == 0 { len - 1 } else { cur - 1 };
        }
    }

    fn slide_movement(
        &mut self,
        src: (i32, i32),
        dest: (i32, i32),
        dir: &mut (i32, i32),
        who: SlideWho,
        mut facing: Option<&mut u8>,
    ) {
        let entry_dir = *dir;
        let dest_idx = idx_of(dest.0, dest.1);
        let mut floor = if src == dest {
            self.lower[dest_idx]
        } else {
            self.upper[dest_idx]
        };
        if is_chip(floor) {
            floor = self.lower[dest_idx];
        }

        let slip_idx = if who == SlideWho::Block || who == SlideWho::Monster {
            Some(self.find_slipper(src.0, src.1).unwrap_or_else(|| {
                self.slip_list.push(Slipper {
                    tile: 0,
                    x: 0,
                    y: 0,
                    xdir: 0,
                    ydir: 0,
                    is_monster: false,
                    rem_ticks: 0,
                });
                self.slip_list.len() - 1
            }))
        } else {
            self.is_sliding = true;
            None
        };

        let prev_dir = match slip_idx {
            Some(si) => (self.slip_list[si].xdir, self.slip_list[si].ydir),
            None => self.slide_dir,
        };

        let new_dir = match floor {
            tile::ICE | tile::TELEPORT | tile::TRAP => entry_dir,
            tile::FORCE_N => (0, -1),
            tile::FORCE_S => (0, 1),
            tile::FORCE_E => (1, 0),
            tile::FORCE_W => (-1, 0),
            tile::FORCE_RANDOM => match self.ruleset {
                Ruleset::MsWin95 => match self.rng.rand_int(4) {
                    0 => (0, -1),
                    1 => (0, 1),
                    2 => (-1, 0),
                    _ => (1, 0),
                },
                Ruleset::AmigaLynx => {
                    // Lynx deterministic clockwise cycle: East -> South -> West -> North (`rulecomp.html`)
                    self.lynx_rnd_slide_dir = self.lynx_rnd_slide_dir.turn_right();
                    self.lynx_rnd_slide_dir.delta()
                }
            },
            tile::ICE_WALL_NW => match entry_dir {
                (-1, 0) => (0, 1),
                (0, -1) => (1, 0),
                (dx, dy) => (-dx, -dy),
            },
            tile::ICE_WALL_NE => match entry_dir {
                (0, -1) => (-1, 0),
                (1, 0) => (0, 1),
                (dx, dy) => (-dx, -dy),
            },
            tile::ICE_WALL_SE => match entry_dir {
                (0, 1) => (-1, 0),
                (1, 0) => (0, -1),
                (dx, dy) => (-dx, -dy),
            },
            tile::ICE_WALL_SW => match entry_dir {
                (-1, 0) => (0, -1),
                (0, 1) => (1, 0),
                (dx, dy) => (-dx, -dy),
            },
            _ => prev_dir,
        };

        *dir = new_dir;

        if who == SlideWho::Chip {
            self.slide_dir = new_dir;
            return;
        }

        let si = slip_idx.unwrap();
        self.slip_list[si].xdir = new_dir.0;
        self.slip_list[si].ydir = new_dir.1;

        if who == SlideWho::Monster
            && let Some(f) = facing.as_deref_mut()
            && *f != 0xFF
        {
            *f = set_tile_dir_xy(*f, entry_dir.0, entry_dir.1);
        }

        let slip_tile = match facing.as_deref() {
            Some(&f) if f != 0xFF => f,
            _ => self.upper[idx_of(src.0, src.1)],
        };
        self.slip_list[si].tile = slip_tile;
        self.slip_list[si].x = dest.0;
        self.slip_list[si].y = dest.1;
        self.slip_list[si].is_monster = who == SlideWho::Monster;
        if self.ruleset == Ruleset::AmigaLynx {
            let is_blob = (tile::BLOB_N..=tile::BLOB_E).contains(&slip_tile);
            let on_fast = matches!(
                floor,
                tile::ICE
                    | tile::ICE_WALL_NW..=tile::ICE_WALL_SW
                    | tile::FORCE_N
                    | tile::FORCE_S
                    | tile::FORCE_E
                    | tile::FORCE_W
                    | tile::FORCE_RANDOM
            );
            self.slip_list[si].rem_ticks = if is_blob {
                if on_fast { 4 } else { 8 }
            } else if on_fast {
                2
            } else {
                4
            };
        }

        if who == SlideWho::Monster
            && let Some(mi) = self.find_monster(src.0, src.1)
        {
            if let Some(&f) = facing.as_deref()
                && f != 0xFF
            {
                self.monsters[mi].tile = f;
            }
            self.monsters[mi].slipping = true;
        }
    }

    pub fn chip_can_enter_tile(
        &mut self,
        pos: (i32, i32),
        dir: (i32, i32),
        apply_side_effects: bool,
        check_upper: bool,
    ) -> Option<u8> {
        let idx = idx_of(pos.0, pos.1);
        if self.lower[idx] == tile::CLONE_MACHINE {
            return None;
        }
        if self.ruleset == Ruleset::AmigaLynx
            && check_upper
            && self
                .lynx_hazard_cooldowns
                .iter()
                .any(|&(hx, hy, r)| hx == pos.0 && hy == pos.1 && r > 0)
        {
            return None;
        }
        let t = if check_upper {
            self.upper[idx]
        } else {
            self.lower[idx]
        };
        if t as usize >= TILE_TABLE.len() {
            return None;
        }
        let row = TILE_TABLE[t as usize];
        let mut action = row[1];
        if row[0] == 1 {
            return Some(action);
        }
        if row[0] != 2 {
            return None;
        }

        if (tile::FIRST_TRANSPARENT..=tile::LAST_TRANSPARENT).contains(&t) || t == tile::BLOCK {
            self.chip_can_enter_tile(pos, dir, false, false)?;
            return Some(action);
        }

        match t {
            tile::WATER
            | tile::FIRE
            | tile::ICE
            | tile::FORCE_S
            | tile::FORCE_N
            | tile::FORCE_E
            | tile::FORCE_W
            | tile::FORCE_RANDOM => {
                if self.inv.have_boots_for_tile(t) {
                    action = 4;
                }
                Some(action)
            }
            tile::PANEL_N..=tile::PANEL_E | tile::PANEL_SE => {
                if check_panel_walls(t, dir.0, dir.1, true) {
                    Some(action)
                } else {
                    None
                }
            }
            tile::ICE_WALL_NW..=tile::ICE_WALL_SW => {
                if !check_panel_walls(t, dir.0, dir.1, true) {
                    return None;
                }
                if self.inv.have_boots_for_tile(t) {
                    action = 4;
                }
                Some(action)
            }
            tile::BLUE_DOOR..=tile::YELLOW_DOOR => {
                if !self.inv.can_open_door(t, apply_side_effects) {
                    return None;
                }
                if apply_side_effects {
                    self.pending_sfx.push(SoundEffect::OpenDoor);
                    self.pending_fx.push(FxEvent::DoorOpened {
                        x: pos.0,
                        y: pos.1,
                        tile: t,
                    });
                }
                Some(action)
            }
            tile::FAKE_FLOOR => {
                if apply_side_effects {
                    self.upper[idx] = tile::FLOOR;
                }
                Some(action)
            }
            tile::FAKE_WALL | tile::HIDDEN_WALL => {
                if apply_side_effects {
                    self.upper[idx] = tile::WALL;
                }
                None
            }
            tile::THIEF => {
                if apply_side_effects {
                    self.inv.reset(true);
                    self.pending_sfx.push(SoundEffect::Thief);
                    self.pending_fx
                        .push(FxEvent::ThiefTriggered { x: pos.0, y: pos.1 });
                }
                Some(action)
            }
            tile::SOCKET => {
                if self.chips_remaining != 0 {
                    return None;
                }
                if apply_side_effects {
                    self.pending_sfx.push(SoundEffect::Socket);
                    self.pending_fx
                        .push(FxEvent::SocketOpened { x: pos.0, y: pos.1 });
                }
                Some(action)
            }
            tile::POPUP_WALL => {
                if apply_side_effects {
                    self.upper[idx] = tile::WALL;
                    self.pending_fx
                        .push(FxEvent::PopupErupted { x: pos.0, y: pos.1 });
                }
                Some(action)
            }
            _ => None,
        }
    }

    fn block_can_enter_tile(
        &self,
        _block_tile: u8,
        pos: (i32, i32),
        dir: (i32, i32),
    ) -> Option<u8> {
        let idx = idx_of(pos.0, pos.1);
        if self.lower[idx] == tile::CLONE_MACHINE {
            return None;
        }
        let t = self.upper[idx];
        if t as usize >= TILE_TABLE.len() {
            return None;
        }
        if self.ruleset == Ruleset::AmigaLynx {
            // Under Lynx, blocks cannot enter Hint, Exit, Boots, GreenKey, or YellowKey (`rulecomp.html`)
            if matches!(
                t,
                tile::HINT
                    | tile::EXIT
                    | tile::GREEN_KEY
                    | tile::YELLOW_KEY
                    | tile::FLIPPER..=tile::SUCTION_BOOTS
            ) {
                return None;
            }
            if matches!(t, tile::ICE_WALL_NW..=tile::ICE_WALL_SW)
                && !check_panel_walls(t, dir.0, dir.1, true)
            {
                return None;
            }
        }
        let row = TILE_TABLE[t as usize];
        if row[2] == 1 {
            return Some(row[3]);
        }
        if row[2] == 2 && check_panel_walls(t, dir.0, dir.1, true) {
            return Some(row[3]);
        }
        None
    }

    fn monster_can_enter_tile(
        &self,
        monster_tile: u8,
        pos: (i32, i32),
        dir: (i32, i32),
    ) -> Option<u8> {
        let idx = idx_of(pos.0, pos.1);
        if self.lower[idx] == tile::CLONE_MACHINE {
            return None;
        }
        let mut t = self.upper[idx];
        if is_chip(t) {
            t = self.lower[idx];
        }
        if t as usize >= TILE_TABLE.len() {
            return None;
        }
        if self.ruleset == Ruleset::AmigaLynx {
            // Under Lynx: all monsters can enter ForceRandom; monsters cannot enter Hint, GreenKey, or YellowKey
            if t == tile::FORCE_RANDOM {
                return Some(4);
            }
            if matches!(t, tile::HINT | tile::GREEN_KEY | tile::YELLOW_KEY) {
                return None;
            }
        }
        let row = TILE_TABLE[t as usize];
        let mut action = row[5];
        if row[4] == 1 {
            return Some(action);
        }
        if row[4] != 2 {
            return None;
        }
        match t {
            tile::WATER => {
                if (tile::GLIDER_N..=tile::GLIDER_E).contains(&monster_tile) {
                    action = 1;
                }
                Some(action)
            }
            tile::FIRE => {
                if self.ruleset == Ruleset::AmigaLynx {
                    // Under Lynx, NO monster except Fireball ever enters Fire (`rulecomp.html`)!
                    if (tile::FIREBALL_N..=tile::FIREBALL_E).contains(&monster_tile) {
                        return Some(1);
                    }
                    return None;
                }
                if (tile::BUG_N..=tile::BUG_E).contains(&monster_tile)
                    || (tile::WALKER_N..=tile::WALKER_E).contains(&monster_tile)
                {
                    return None;
                }
                if (tile::FIREBALL_N..=tile::FIREBALL_E).contains(&monster_tile) {
                    action = 1;
                }
                Some(action)
            }
            tile::PANEL_N..=tile::PANEL_E
            | tile::PANEL_SE
            | tile::ICE_WALL_NW..=tile::ICE_WALL_SW => {
                if check_panel_walls(t, dir.0, dir.1, true) {
                    Some(action)
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    fn move_block(
        &mut self,
        src: (i32, i32),
        mut dir: (i32, i32),
        mut block_tile_override: u8,
        mut delayed_btn: Option<&mut Option<(i32, i32)>>,
    ) -> bool {
        let mut dest = (src.0 + dir.0, src.1 + dir.1);
        if !in_bounds(dest.0, dest.1) {
            self.delete_slipper_at(src.0, src.1);
            return false;
        }
        let src_lower = self.lower[idx_of(src.0, src.1)];
        if src_lower == tile::TRAP && self.is_trap_closed(src.0, src.1) {
            self.delete_slipper_at(src.0, src.1);
            return false;
        }
        if is_panel(src_lower) && !check_panel_walls(src_lower, dir.0, dir.1, false) {
            self.delete_slipper_at(src.0, src.1);
            return false;
        }

        let src_upper = self.upper[idx_of(src.0, src.1)];
        let Some(mut action) = self.block_can_enter_tile(src_upper, dest, dir) else {
            self.delete_slipper_at(src.0, src.1);
            return false;
        };

        let move_dir = Dir::from_delta(dir.0, dir.1).unwrap_or(Dir::South);

        match action {
            1 => {
                self.lower[idx_of(dest.0, dest.1)] = self.upper[idx_of(dest.0, dest.1)];
            }
            2 => {
                // Block enters Water -> turns into Dirt!
                self.pending_sfx.push(SoundEffect::Splash);
                self.pending_fx.push(FxEvent::Splash {
                    x: dest.0,
                    y: dest.1,
                    heavy: true,
                });
                if self.ruleset == Ruleset::AmigaLynx {
                    self.lynx_hazard_cooldowns.push((dest.0, dest.1, 6));
                }
                block_tile_override = tile::DIRT;
            }
            4 => {
                self.slide_movement(
                    src,
                    dest,
                    &mut dir,
                    SlideWho::Block,
                    Some(&mut block_tile_override),
                );
                self.lower[idx_of(dest.0, dest.1)] = self.upper[idx_of(dest.0, dest.1)];
            }
            5 => {
                // Block hits Bomb -> Explosion!
                self.pending_sfx.push(SoundEffect::Bomb);
                self.pending_fx.push(FxEvent::Explosion {
                    x: dest.0,
                    y: dest.1,
                });
                if self.ruleset == Ruleset::AmigaLynx {
                    self.lynx_hazard_cooldowns.push((dest.0, dest.1, 6));
                }
                block_tile_override = tile::FLOOR;
            }
            6 => {
                if self.find_slipper(src.0, src.1).is_some() {
                    self.slide_movement(
                        src,
                        dest,
                        &mut dir,
                        SlideWho::Block,
                        Some(&mut block_tile_override),
                    );
                }
                self.enter_trap(dest, src);
                self.lower[idx_of(dest.0, dest.1)] = self.upper[idx_of(dest.0, dest.1)];
            }
            7 => {
                self.enter_teleport(&mut dest, dir, SlideWho::Block);
                self.slide_movement(
                    src,
                    dest,
                    &mut dir,
                    SlideWho::Block,
                    Some(&mut block_tile_override),
                );
                self.lower[idx_of(dest.0, dest.1)] = self.upper[idx_of(dest.0, dest.1)];
                action = 4;
            }
            _ => {}
        }

        if action != 4 && action != 6 {
            self.delete_slipper_at(src.0, src.1);
        }

        let written_tile = if block_tile_override != 0xFF {
            block_tile_override
        } else {
            src_upper
        };
        self.upper[idx_of(dest.0, dest.1)] = written_tile;

        if self.lower[idx_of(src.0, src.1)] != tile::CLONE_MACHINE {
            self.upper[idx_of(src.0, src.1)] = self.lower[idx_of(src.0, src.1)];
            self.lower[idx_of(src.0, src.1)] = tile::FLOOR;
        }

        if written_tile == tile::BLOCK {
            self.pending_fx.push(FxEvent::BlockMoved {
                from: src,
                to: dest,
                dir: move_dir,
            });
        }

        if action == 1 {
            let under = self.lower[idx_of(dest.0, dest.1)];
            if let Some(out) = delayed_btn.as_deref_mut() {
                if is_any_button(under) {
                    *out = Some(dest);
                }
            } else {
                self.trigger_button(under, dest);
            }
        } else if let Some(out) = delayed_btn {
            *out = None;
        }

        if is_chip(self.lower[idx_of(dest.0, dest.1)]) {
            self.autopsy = Autopsy::Squished;
        }
        true
    }

    fn move_chip(&mut self, mut dir: (i32, i32), voluntary: bool, sound: bool) -> bool {
        if self.paused || self.autopsy != Autopsy::Alive {
            return false;
        }
        if voluntary {
            if self.chip_has_moved {
                if !self.is_buffered {
                    self.is_buffered = true;
                    self.buffered_dir = dir;
                }
                return false;
            }
            self.is_buffered = false;
            self.chip_has_moved = true;
        }
        self.idle_tick_count = 0;

        let src = (self.chip_x, self.chip_y);
        let mut dest = (src.0 + dir.0, src.1 + dir.1);
        if !in_bounds(dest.0, dest.1) {
            return self.chip_blocked(dir, sound);
        }

        let mut prev_slide_lower = 0xFFu8;
        if self.is_sliding {
            prev_slide_lower = self.lower[idx_of(src.0, src.1)];
            if voluntary {
                match prev_slide_lower {
                    tile::ICE | tile::ICE_WALL_NW..=tile::ICE_WALL_SW | tile::TELEPORT => {
                        return false;
                    }
                    tile::FORCE_S
                    | tile::FORCE_N
                    | tile::FORCE_W
                    | tile::FORCE_E
                    | tile::FORCE_RANDOM => {
                        if dir == self.slide_dir {
                            return false;
                        }
                    }
                    _ => {}
                }
            }
        }

        let src_lower = self.lower[idx_of(src.0, src.1)];
        if src_lower == tile::TRAP && self.is_trap_closed(src.0, src.1) {
            return self.chip_blocked(dir, sound);
        }
        if is_panel(src_lower) && !check_panel_walls(src_lower, dir.0, dir.1, false) {
            return self.chip_blocked(dir, sound);
        }

        let mut delayed_btn: Option<(i32, i32)> = None;
        if self.upper[idx_of(dest.0, dest.1)] == tile::BLOCK {
            if let Some(si) = self.find_slipper(dest.0, dest.1) {
                let sdir = (self.slip_list[si].xdir, self.slip_list[si].ydir);
                if dir == sdir || (dir.0 + sdir.0 == 0 && dir.1 + sdir.1 == 0) {
                    return self.chip_blocked(dir, sound);
                }
            }
            let pushed = self.move_block(dest, dir, 0xFF, Some(&mut delayed_btn));
            if self.autopsy != Autopsy::Alive {
                return self.finish_chip_death(src, dest, dir);
            }
            if !pushed {
                return self.chip_blocked(dir, sound);
            }
        }

        let pre_dest_tile = self.upper[idx_of(dest.0, dest.1)];
        let Some(mut action) = self.chip_can_enter_tile(dest, dir, true, true) else {
            return self.chip_blocked(dir, sound);
        };

        // Pop source tile
        self.upper[idx_of(src.0, src.1)] = self.lower[idx_of(src.0, src.1)];
        self.lower[idx_of(src.0, src.1)] = tile::FLOOR;
        if self.upper[idx_of(src.0, src.1)] == tile::HINT {
            self.hint_visible = false;
        }

        match action {
            0 => {}
            1 => {
                let item = self.upper[idx_of(dest.0, dest.1)];
                match item {
                    tile::IC_CHIP => {
                        if self.chips_remaining > 0 {
                            self.chips_remaining -= 1;
                        }
                        self.pending_sfx.push(SoundEffect::PickUpChip);
                        self.pending_fx.push(FxEvent::ChipCollected {
                            x: dest.0,
                            y: dest.1,
                        });
                    }
                    tile::BLUE_KEY => {
                        self.inv.blue_keys += 1;
                        self.pending_sfx.push(SoundEffect::PickUpTool);
                        self.pending_fx.push(FxEvent::ItemCollected {
                            x: dest.0,
                            y: dest.1,
                            tile: item,
                        });
                    }
                    tile::RED_KEY => {
                        self.inv.red_keys += 1;
                        self.pending_sfx.push(SoundEffect::PickUpTool);
                        self.pending_fx.push(FxEvent::ItemCollected {
                            x: dest.0,
                            y: dest.1,
                            tile: item,
                        });
                    }
                    tile::GREEN_KEY => {
                        self.inv.green_keys += 1;
                        self.pending_sfx.push(SoundEffect::PickUpTool);
                        self.pending_fx.push(FxEvent::ItemCollected {
                            x: dest.0,
                            y: dest.1,
                            tile: item,
                        });
                    }
                    tile::YELLOW_KEY => {
                        self.inv.yellow_keys += 1;
                        self.pending_sfx.push(SoundEffect::PickUpTool);
                        self.pending_fx.push(FxEvent::ItemCollected {
                            x: dest.0,
                            y: dest.1,
                            tile: item,
                        });
                    }
                    tile::FLIPPER => {
                        self.inv.flippers += 1;
                        self.pending_sfx.push(SoundEffect::PickUpTool);
                        self.pending_fx.push(FxEvent::ItemCollected {
                            x: dest.0,
                            y: dest.1,
                            tile: item,
                        });
                    }
                    tile::FIRE_BOOTS => {
                        self.inv.fire_boots += 1;
                        self.pending_sfx.push(SoundEffect::PickUpTool);
                        self.pending_fx.push(FxEvent::ItemCollected {
                            x: dest.0,
                            y: dest.1,
                            tile: item,
                        });
                    }
                    tile::ICE_SKATES => {
                        self.inv.ice_skates += 1;
                        self.pending_sfx.push(SoundEffect::PickUpTool);
                        self.pending_fx.push(FxEvent::ItemCollected {
                            x: dest.0,
                            y: dest.1,
                            tile: item,
                        });
                    }
                    tile::SUCTION_BOOTS => {
                        self.inv.suction_boots += 1;
                        self.pending_sfx.push(SoundEffect::PickUpTool);
                        self.pending_fx.push(FxEvent::ItemCollected {
                            x: dest.0,
                            y: dest.1,
                            tile: item,
                        });
                    }
                    _ => {}
                }
            }
            2 => {
                let hazard = self.upper[idx_of(dest.0, dest.1)];
                self.autopsy = match hazard {
                    tile::WATER => Autopsy::Drowned,
                    tile::FIRE => Autopsy::Burned,
                    tile::BOMB => Autopsy::Bombed,
                    _ => Autopsy::Eaten,
                };
                return self.finish_chip_death(src, dest, dir);
            }
            3 => {
                if pre_dest_tile == tile::DIRT {
                    self.pending_fx.push(FxEvent::DirtCleared {
                        x: dest.0,
                        y: dest.1,
                    });
                }
            }
            4 => {
                self.lower[idx_of(dest.0, dest.1)] = self.upper[idx_of(dest.0, dest.1)];
            }
            5 => {
                self.slide_movement(src, dest, &mut dir, SlideWho::Chip, None);
                if self.is_buffered
                    && self.upper[idx_of(dest.0, dest.1)] != prev_slide_lower
                    && self.buffered_dir == (-dir.0, -dir.1)
                {
                    self.chip_has_moved = true;
                    self.is_buffered = false;
                }
                self.lower[idx_of(dest.0, dest.1)] = self.upper[idx_of(dest.0, dest.1)];
            }
            6 => {
                self.enter_trap(dest, src);
                self.lower[idx_of(dest.0, dest.1)] = self.upper[idx_of(dest.0, dest.1)];
            }
            7 => {
                self.enter_teleport(&mut dest, dir, SlideWho::Chip);
                self.slide_movement(src, dest, &mut dir, SlideWho::Chip, None);
                action = 5;
                self.lower[idx_of(dest.0, dest.1)] = self.upper[idx_of(dest.0, dest.1)];
            }
            _ => {}
        }

        self.chip_x = dest.0;
        self.chip_y = dest.1;
        let final_dir = Dir::from_delta(dir.0, dir.1).unwrap_or(self.chip_dir);
        self.chip_dir = final_dir;

        let swimming = self.lower[idx_of(dest.0, dest.1)] == tile::WATER;
        let base = if swimming { tile::SWIM_N } else { tile::CHIP_N };
        self.upper[idx_of(dest.0, dest.1)] = set_tile_dir(base, final_dir);

        if action == 4 {
            let under = self.lower[idx_of(dest.0, dest.1)];
            if under == tile::HINT {
                self.hint_visible = true;
            } else if is_any_button(under) {
                self.trigger_button(under, dest);
            }
        }

        if let Some(btn_pos) = delayed_btn {
            let under_btn = self.lower[idx_of(btn_pos.0, btn_pos.1)];
            self.trigger_button(under_btn, btn_pos);
        }

        if self.is_sliding && action != 5 {
            self.is_sliding = false;
        }

        self.step_count += 1;

        self.pending_fx.push(FxEvent::ChipMoved {
            from: src,
            to: dest,
            dir: final_dir,
            swimming,
            sliding: self.is_sliding,
        });

        if self.lower[idx_of(dest.0, dest.1)] == tile::EXIT {
            self.upper[idx_of(dest.0, dest.1)] = tile::CHIP_EXIT;
            self.autopsy = Autopsy::LevelComplete;
            self.held_dir = None;
            // Classic Win95 CHIPS.EXE score formula (`seg4.asm:LevelCompleted`):
            // LevelBonus = (LevelNumber * 500) * max(1.0 - 0.2 * Restarts, 0.2), TimeBonus = TimeLeft * 10
            let scale_tenths = 10u32
                .saturating_sub((self.restart_count as u32) * 2)
                .max(2);
            self.last_level_bonus = ((self.level_number.max(1) as u32) * 500 * scale_tenths) / 10;
            self.last_time_bonus = (self.time_remaining as u32) * 10;
            self.total_score = self
                .total_score
                .saturating_add(self.last_level_bonus + self.last_time_bonus);
            self.pending_sfx.push(SoundEffect::LevelComplete);
            self.pending_fx.push(FxEvent::LevelWon {
                x: dest.0,
                y: dest.1,
            });
        }

        true
    }

    fn finish_chip_death(&mut self, src: (i32, i32), dest: (i32, i32), dir: (i32, i32)) -> bool {
        let dest_idx = idx_of(dest.0, dest.1);
        let hazard = self.upper[dest_idx];
        self.lower[dest_idx] = hazard;
        let final_dir = Dir::from_delta(dir.0, dir.1).unwrap_or(self.chip_dir);
        self.chip_x = dest.0;
        self.chip_y = dest.1;
        self.chip_dir = final_dir;

        match self.autopsy {
            Autopsy::Drowned => {
                self.upper[dest_idx] = tile::CHIP_SPLASH;
                self.pending_fx.push(FxEvent::Splash {
                    x: dest.0,
                    y: dest.1,
                    heavy: true,
                });
            }
            Autopsy::Burned => {
                self.upper[dest_idx] = tile::CHIP_BURNED;
                self.pending_fx.push(FxEvent::Burned {
                    x: dest.0,
                    y: dest.1,
                });
            }
            Autopsy::Bombed => {
                self.upper[dest_idx] = set_tile_dir(tile::CHIP_N, final_dir);
                self.pending_fx.push(FxEvent::Explosion {
                    x: dest.0,
                    y: dest.1,
                });
            }
            _ => {
                self.upper[dest_idx] = set_tile_dir(tile::CHIP_N, final_dir);
            }
        }
        self.pending_fx.push(FxEvent::ChipMoved {
            from: src,
            to: dest,
            dir: final_dir,
            swimming: false,
            sliding: false,
        });
        self.pending_sfx.push(SoundEffect::ChipDeath);
        false
    }

    fn chip_blocked(&mut self, dir: (i32, i32), sound: bool) -> bool {
        let idx = idx_of(self.chip_x, self.chip_y);
        if let Some(d) = Dir::from_delta(dir.0, dir.1) {
            self.chip_dir = d;
            let base = if self.lower[idx] == tile::WATER {
                tile::SWIM_N
            } else {
                tile::CHIP_N
            };
            self.upper[idx] = set_tile_dir(base, d);
            self.pending_fx.push(FxEvent::BlockedBump {
                x: self.chip_x,
                y: self.chip_y,
                dir: d,
            });
        }
        if sound {
            self.pending_sfx.push(SoundEffect::BlockedMove);
        }
        false
    }

    fn move_monster(
        &mut self,
        pos: &mut (i32, i32),
        dir: &mut (i32, i32),
        mut facing: u8,
    ) -> MonsterMove {
        let src = *pos;
        let step_dir = *dir;
        let mut dest = (src.0 + step_dir.0, src.1 + step_dir.1);
        if !in_bounds(dest.0, dest.1) {
            self.delete_slipper_at(src.0, src.1);
            return MonsterMove::Blocked;
        }
        let src_lower = self.lower[idx_of(src.0, src.1)];
        if src_lower == tile::TRAP && self.is_trap_closed(src.0, src.1) {
            self.delete_slipper_at(src.0, src.1);
            return MonsterMove::Blocked;
        }
        if is_panel(src_lower) && !check_panel_walls(src_lower, step_dir.0, step_dir.1, false) {
            self.delete_slipper_at(src.0, src.1);
            return MonsterMove::Blocked;
        }

        let src_upper = self.upper[idx_of(src.0, src.1)];
        let Some(mut action) = self.monster_can_enter_tile(src_upper, dest, step_dir) else {
            self.delete_slipper_at(src.0, src.1);
            return MonsterMove::Blocked;
        };

        let m_info = self
            .find_monster(src.0, src.1)
            .map(|mi| (self.monsters[mi].id, monster_kind(self.monsters[mi].tile)));

        let mut dead = false;
        match action {
            0 | 1 => {
                let dest_t = self.upper[idx_of(dest.0, dest.1)];
                self.lower[idx_of(dest.0, dest.1)] =
                    if self.ruleset == Ruleset::AmigaLynx && dest_t == tile::BLUE_KEY {
                        // Under Lynx, monsters crossing a Blue Key destroy it (`rulecomp.html`)
                        tile::FLOOR
                    } else {
                        dest_t
                    };
            }
            2 => {
                // Drowned in Water or Burned in Fire (dest tile stays untouched!)
                let dest_t = self.upper[idx_of(dest.0, dest.1)];
                if dest_t == tile::WATER || self.lower[idx_of(dest.0, dest.1)] == tile::WATER {
                    self.pending_fx.push(FxEvent::Splash {
                        x: dest.0,
                        y: dest.1,
                        heavy: false,
                    });
                } else {
                    self.pending_fx.push(FxEvent::Burned {
                        x: dest.0,
                        y: dest.1,
                    });
                }
                dead = true;
            }
            4 => {
                self.slide_movement(src, dest, dir, SlideWho::Monster, Some(&mut facing));
                self.lower[idx_of(dest.0, dest.1)] = self.upper[idx_of(dest.0, dest.1)];
            }
            5 => {
                self.pending_sfx.push(SoundEffect::Bomb);
                self.pending_fx.push(FxEvent::Explosion {
                    x: dest.0,
                    y: dest.1,
                });
                facing = tile::FLOOR;
                dead = true;
            }
            6 => {
                self.enter_trap(dest, src);
                self.lower[idx_of(dest.0, dest.1)] = self.upper[idx_of(dest.0, dest.1)];
            }
            7 => {
                self.enter_teleport(&mut dest, step_dir, SlideWho::Monster);
                self.slide_movement(src, dest, dir, SlideWho::Monster, Some(&mut facing));
                self.lower[idx_of(dest.0, dest.1)] = self.upper[idx_of(dest.0, dest.1)];
                action = 4;
            }
            _ => {}
        }

        if action != 4 {
            self.delete_slipper_at(src.0, src.1);
        }

        if action != 2 {
            self.upper[idx_of(dest.0, dest.1)] = if facing != 0xFF { facing } else { src_upper };
        }

        if self.lower[idx_of(src.0, src.1)] != tile::CLONE_MACHINE {
            self.upper[idx_of(src.0, src.1)] = self.lower[idx_of(src.0, src.1)];
            self.lower[idx_of(src.0, src.1)] = tile::FLOOR;
        }

        if action == 1 {
            let under = self.lower[idx_of(dest.0, dest.1)];
            match under {
                tile::TOGGLE_BUTTON => self.press_toggle_button(),
                tile::CLONE_BUTTON => self.press_clone_button(dest.0, dest.1),
                tile::TRAP_BUTTON => self.press_trap_button(dest.0, dest.1),
                tile::TANK_BUTTON => {
                    let m_idx = self.find_monster(src.0, src.1);
                    if let Some(mi) = m_idx {
                        self.monsters[mi].x = dest.0;
                        self.monsters[mi].y = dest.1;
                        self.monsters[mi].xdir = dir.0;
                        self.monsters[mi].ydir = dir.1;
                    }
                    self.press_tank_button();
                    if let Some(mi) = m_idx {
                        *dir = (self.monsters[mi].xdir, self.monsters[mi].ydir);
                    }
                }
                _ => {}
            }
        }

        if !dead && is_chip(self.lower[idx_of(dest.0, dest.1)]) {
            self.autopsy = Autopsy::Eaten;
        }

        if !dead
            && let Some((mid, Some(mkind))) = m_info
        {
            let mdir = Dir::from_delta(dir.0, dir.1).unwrap_or(Dir::South);
            self.pending_fx.push(FxEvent::MonsterMoved {
                id: mid,
                kind: mkind,
                from: src,
                to: dest,
                dir: mdir,
            });
        }

        *pos = dest;
        if dead {
            MonsterMove::Dead
        } else {
            MonsterMove::Alive
        }
    }

    fn finish_monster_step(
        &mut self,
        i: &mut usize,
        len: &mut usize,
        status: MonsterMove,
        pos: (i32, i32),
        ndir: (i32, i32),
    ) {
        if status == MonsterMove::Alive {
            let t = self.upper[idx_of(pos.0, pos.1)];
            let m = &mut self.monsters[*i];
            m.tile = t;
            m.x = pos.0;
            m.y = pos.1;
            m.xdir = ndir.0;
            m.ydir = ndir.1;
        } else if status == MonsterMove::Dead {
            self.delete_monster(*i);
            *i = i.wrapping_sub(1);
            *len -= 1;
        }
    }

    /// `MonsterLoop` (`logic.asm:941-2167`).
    fn monster_loop(&mut self, is_even_turn: bool) {
        let mut len = self.monsters.len();
        let mut i = 0usize;
        let mut newdir = (0i32, 0i32);

        while i < len {
            if self.monsters[i].slipping {
                i += 1;
                continue;
            }
            let mut pos = (self.monsters[i].x, self.monsters[i].y);
            let mdir = (self.monsters[i].xdir, self.monsters[i].ydir);
            let mtile = self.monsters[i].tile;
            if !is_monster(mtile) {
                i += 1;
                continue;
            }
            let lower = self.lower[idx_of(pos.0, pos.1)];
            let on_trap_or_clone = lower == tile::TRAP || lower == tile::CLONE_MACHINE;
            let species = (mtile - tile::FIRST_MONSTER) / 4;

            match species {
                // 0: Bug (Left, Straight, Right, Back)
                0 => {
                    if !on_trap_or_clone {
                        newdir = turn_left_xy(mdir.0, mdir.1);
                    }
                    let facing = set_tile_dir_xy(mtile, newdir.0, newdir.1);
                    let mut s = self.move_monster(&mut pos, &mut newdir, facing);
                    if s == MonsterMove::Blocked && !on_trap_or_clone {
                        for cand in [
                            mdir,
                            turn_right_xy(mdir.0, mdir.1),
                            (-mdir.0, -mdir.1),
                        ] {
                            newdir = cand;
                            let f = set_tile_dir_xy(self.monsters[i].tile, newdir.0, newdir.1);
                            s = self.move_monster(&mut pos, &mut newdir, f);
                            if s != MonsterMove::Blocked {
                                break;
                            }
                        }
                    }
                    if s != MonsterMove::Blocked {
                        self.finish_monster_step(&mut i, &mut len, s, pos, newdir);
                    }
                }
                // 1: Fireball (Straight, Right, Left, Back)
                1 => {
                    newdir = mdir;
                    let facing = set_tile_dir_xy(mtile, newdir.0, newdir.1);
                    let mut s = self.move_monster(&mut pos, &mut newdir, facing);
                    if s == MonsterMove::Blocked && !on_trap_or_clone {
                        for cand in [
                            turn_right_xy(mdir.0, mdir.1),
                            turn_left_xy(mdir.0, mdir.1),
                            (-mdir.0, -mdir.1),
                        ] {
                            newdir = cand;
                            let f = set_tile_dir_xy(self.monsters[i].tile, newdir.0, newdir.1);
                            s = self.move_monster(&mut pos, &mut newdir, f);
                            if s != MonsterMove::Blocked {
                                break;
                            }
                        }
                    }
                    if s != MonsterMove::Blocked {
                        self.finish_monster_step(&mut i, &mut len, s, pos, newdir);
                    }
                }
                // 2: Ball (Straight, Back)
                2 => {
                    newdir = mdir;
                    let facing = set_tile_dir_xy(mtile, newdir.0, newdir.1);
                    let mut s = self.move_monster(&mut pos, &mut newdir, facing);
                    if s == MonsterMove::Blocked && !on_trap_or_clone {
                        newdir = (-mdir.0, -mdir.1);
                        let f = set_tile_dir_xy(self.monsters[i].tile, newdir.0, newdir.1);
                        s = self.move_monster(&mut pos, &mut newdir, f);
                    }
                    if s != MonsterMove::Blocked {
                        self.finish_monster_step(&mut i, &mut len, s, pos, newdir);
                    }
                }
                // 3: Tank (Straight; stops to (0,0) when blocked unless held in closed trap)
                3 => {
                    newdir = mdir;
                    let facing = set_tile_dir_xy(mtile, newdir.0, newdir.1);
                    let s = self.move_monster(&mut pos, &mut newdir, facing);
                    if s != MonsterMove::Blocked {
                        self.finish_monster_step(&mut i, &mut len, s, pos, newdir);
                    } else {
                        let mx = self.monsters[i].x;
                        let my = self.monsters[i].y;
                        let held = self.lower[idx_of(mx, my)] == tile::TRAP
                            && self.is_trap_closed(mx, my);
                        if !held {
                            self.monsters[i].xdir = 0;
                            self.monsters[i].ydir = 0;
                        }
                    }
                }
                // 4: Glider (Straight, Left, Right, Back)
                4 => {
                    newdir = mdir;
                    let facing = set_tile_dir_xy(mtile, newdir.0, newdir.1);
                    let mut s = self.move_monster(&mut pos, &mut newdir, facing);
                    if s == MonsterMove::Blocked && !on_trap_or_clone {
                        for cand in [
                            turn_left_xy(mdir.0, mdir.1),
                            turn_right_xy(mdir.0, mdir.1),
                            (-mdir.0, -mdir.1),
                        ] {
                            newdir = cand;
                            let f = set_tile_dir_xy(self.monsters[i].tile, newdir.0, newdir.1);
                            s = self.move_monster(&mut pos, &mut newdir, f);
                            if s != MonsterMove::Blocked {
                                break;
                            }
                        }
                    }
                    if s != MonsterMove::Blocked {
                        self.finish_monster_step(&mut i, &mut len, s, pos, newdir);
                    }
                }
                // 5: Teeth (Half-speed; chases Chip, vertical tie-break)
                5 => {
                    if !is_even_turn {
                        i += 1;
                        continue;
                    }
                    let dx = self.chip_x - self.monsters[i].x;
                    let dy = self.chip_y - self.monsters[i].y;
                    if !on_trap_or_clone {
                        newdir = if dx.abs() <= dy.abs() {
                            (0, if dy > 0 { 1 } else { -1 })
                        } else {
                            (if dx > 0 { 1 } else { -1 }, 0)
                        };
                    }
                    let facing = set_tile_dir_xy(mtile, newdir.0, newdir.1);
                    let mut s = self.move_monster(&mut pos, &mut newdir, facing);
                    if s != MonsterMove::Blocked {
                        self.finish_monster_step(&mut i, &mut len, s, pos, newdir);
                    } else if !on_trap_or_clone {
                        let second = if dy.abs() >= dx.abs() {
                            if dx > 0 {
                                Some((1, 0))
                            } else if dx < 0 {
                                Some((-1, 0))
                            } else {
                                None
                            }
                        } else if dy > 0 {
                            Some((0, 1))
                        } else if dy < 0 {
                            Some((0, -1))
                        } else {
                            None
                        };
                        if let Some(d2) = second {
                            newdir = d2;
                            let f = set_tile_dir_xy(self.monsters[i].tile, newdir.0, newdir.1);
                            s = self.move_monster(&mut pos, &mut newdir, f);
                        }
                        if s != MonsterMove::Blocked {
                            self.finish_monster_step(&mut i, &mut len, s, pos, newdir);
                        } else {
                            newdir = if dy.abs() >= dx.abs() {
                                (0, if dy > 0 { 1 } else { -1 })
                            } else {
                                (if dx > 0 { 1 } else { -1 }, 0)
                            };
                            let nt = set_tile_dir_xy(self.monsters[i].tile, newdir.0, newdir.1);
                            self.upper[idx_of(pos.0, pos.1)] = nt;
                            self.monsters[i].tile = nt;
                        }
                    }
                }
                // 6: Walker (Straight; rejection-sampled random {Left, Right, Back})
                6 => {
                    newdir = mdir;
                    let facing = set_tile_dir_xy(mtile, newdir.0, newdir.1);
                    let mut s = self.move_monster(&mut pos, &mut newdir, facing);
                    if s == MonsterMove::Blocked && !on_trap_or_clone {
                        let base_dir = newdir;
                        let mut mask = 0u8;
                        while mask != 7 {
                            match self.rng.rand_int(3) {
                                0 => {
                                    if mask & 1 != 0 {
                                        continue;
                                    }
                                    mask |= 1;
                                    newdir = turn_left_xy(base_dir.0, base_dir.1);
                                }
                                1 => {
                                    if mask & 2 != 0 {
                                        continue;
                                    }
                                    mask |= 2;
                                    newdir = turn_right_xy(base_dir.0, base_dir.1);
                                }
                                _ => {
                                    if mask & 4 != 0 {
                                        continue;
                                    }
                                    mask |= 4;
                                    newdir = (-base_dir.0, -base_dir.1);
                                }
                            }
                            let f = set_tile_dir_xy(self.monsters[i].tile, newdir.0, newdir.1);
                            s = self.move_monster(&mut pos, &mut newdir, f);
                            if s != MonsterMove::Blocked {
                                break;
                            }
                        }
                    }
                    if s != MonsterMove::Blocked {
                        self.finish_monster_step(&mut i, &mut len, s, pos, newdir);
                    }
                }
                // 7: Blob (Half-speed; random cardinal dir, then random {Left, Right, Back})
                7 => {
                    if !is_even_turn {
                        i += 1;
                        continue;
                    }
                    loop {
                        newdir.0 = (self.rng.rand_int(3) as i32) - 1;
                        newdir.1 = (self.rng.rand_int(3) as i32) - 1;
                        if (newdir.0 == 0 && newdir.1 != 0) || (newdir.1 == 0 && newdir.0 != 0) {
                            break;
                        }
                    }
                    let facing = set_tile_dir_xy(mtile, newdir.0, newdir.1);
                    let mut s = self.move_monster(&mut pos, &mut newdir, facing);
                    if s == MonsterMove::Blocked {
                        let base_dir = newdir;
                        let mut mask = 0u8;
                        while mask != 7 {
                            match self.rng.rand_int(3) {
                                0 => {
                                    if mask & 1 != 0 {
                                        continue;
                                    }
                                    mask |= 1;
                                    newdir = turn_left_xy(base_dir.0, base_dir.1);
                                }
                                1 => {
                                    if mask & 2 != 0 {
                                        continue;
                                    }
                                    mask |= 2;
                                    newdir = turn_right_xy(base_dir.0, base_dir.1);
                                }
                                _ => {
                                    if mask & 4 != 0 {
                                        continue;
                                    }
                                    mask |= 4;
                                    newdir = (-base_dir.0, -base_dir.1);
                                }
                            }
                            let f = set_tile_dir_xy(self.monsters[i].tile, newdir.0, newdir.1);
                            s = self.move_monster(&mut pos, &mut newdir, f);
                            if s != MonsterMove::Blocked {
                                break;
                            }
                        }
                    }
                    if s != MonsterMove::Blocked {
                        self.finish_monster_step(&mut i, &mut len, s, pos, newdir);
                    }
                }
                // 8: Paramecium (Right, Straight, Left, Back)
                8 => {
                    if !on_trap_or_clone {
                        newdir = turn_right_xy(mdir.0, mdir.1);
                    }
                    let facing = set_tile_dir_xy(mtile, newdir.0, newdir.1);
                    let mut s = self.move_monster(&mut pos, &mut newdir, facing);
                    if s == MonsterMove::Blocked && !on_trap_or_clone {
                        for cand in [
                            mdir,
                            turn_left_xy(mdir.0, mdir.1),
                            (-mdir.0, -mdir.1),
                        ] {
                            newdir = cand;
                            let f = set_tile_dir_xy(self.monsters[i].tile, newdir.0, newdir.1);
                            s = self.move_monster(&mut pos, &mut newdir, f);
                            if s != MonsterMove::Blocked {
                                break;
                            }
                        }
                    }
                    if s != MonsterMove::Blocked {
                        self.finish_monster_step(&mut i, &mut len, s, pos, newdir);
                    }
                }
                _ => {}
            }
            i += 1;
        }
    }

    /// `SlipLoop` (`logic.asm:2330-2659`).
    fn slip_loop(&mut self) {
        let mut i = 0usize;
        while i < self.slip_list.len() {
            let prev_len = self.slip_list.len();
            let s = self.slip_list[i];
            let mut pos = (s.x, s.y);
            let mut dir = (s.xdir, s.ydir);

            if s.is_monster {
                let mi = self.find_monster(pos.0, pos.1);
                let facing = set_tile_dir_xy(self.upper[idx_of(pos.0, pos.1)], dir.0, dir.1);
                let mut status = self.move_monster(&mut pos, &mut dir, facing);
                if status == MonsterMove::Blocked {
                    let lower = self.lower[idx_of(pos.0, pos.1)];
                    if matches!(lower, tile::ICE | tile::ICE_WALL_NW..=tile::ICE_WALL_SW) {
                        dir = (-dir.0, -dir.1);
                        let mut dummy = 0xFFu8;
                        self.slide_movement(pos, pos, &mut dir, SlideWho::Monster, Some(&mut dummy));
                        let f2 = set_tile_dir_xy(self.upper[idx_of(pos.0, pos.1)], dir.0, dir.1);
                        status = self.move_monster(&mut pos, &mut dir, f2);
                        if status == MonsterMove::Blocked {
                            dir = (-dir.0, -dir.1);
                            let mut dummy2 = 0xFFu8;
                            self.slide_movement(
                                pos,
                                pos,
                                &mut dir,
                                SlideWho::Monster,
                                Some(&mut dummy2),
                            );
                        }
                    } else {
                        let mut dummy = 0xFFu8;
                        self.slide_movement(pos, pos, &mut dir, SlideWho::Monster, Some(&mut dummy));
                    }
                }

                if status == MonsterMove::Alive {
                    if let Some(idx) = mi
                        && idx < self.monsters.len()
                    {
                        let nt = set_tile_dir_xy(self.upper[idx_of(pos.0, pos.1)], dir.0, dir.1);
                        self.monsters[idx].x = pos.0;
                        self.monsters[idx].y = pos.1;
                        self.monsters[idx].xdir = dir.0;
                        self.monsters[idx].ydir = dir.1;
                        self.monsters[idx].tile = nt;
                    }
                } else if status == MonsterMove::Dead
                    && let Some(idx) = mi
                {
                    self.delete_monster(idx);
                }
            } else {
                let mut moved = self.move_block(pos, dir, 0xFF, None);
                if !moved {
                    let lower = self.lower[idx_of(pos.0, pos.1)];
                    if matches!(lower, tile::ICE | tile::ICE_WALL_NW..=tile::ICE_WALL_SW) {
                        dir = (-dir.0, -dir.1);
                        let mut dummy = 0xFFu8;
                        self.slide_movement(pos, pos, &mut dir, SlideWho::Block, Some(&mut dummy));
                        moved = self.move_block(pos, dir, 0xFF, None);
                        if !moved {
                            dir = (-dir.0, -dir.1);
                            let mut dummy2 = 0xFFu8;
                            self.slide_movement(
                                pos,
                                pos,
                                &mut dir,
                                SlideWho::Block,
                                Some(&mut dummy2),
                            );
                        }
                    } else {
                        let mut dummy = 0xFFu8;
                        self.slide_movement(pos, pos, &mut dir, SlideWho::Block, Some(&mut dummy));
                    }
                }
            }

            if self.slip_list.len() == prev_len {
                i += 1;
            }
        }
    }

    /// 4-subtick Atari Lynx `SlipLoop` (`2` subticks on Ice/Force, `4` for Blob on Ice/Force).
    fn slip_loop_lynx(&mut self) {
        let mut i = 0usize;
        while i < self.slip_list.len() {
            self.slip_list[i].rem_ticks = self.slip_list[i].rem_ticks.saturating_sub(1);
            if self.slip_list[i].rem_ticks > 0 {
                i += 1;
                continue;
            }
            let prev_len = self.slip_list.len();
            let s = self.slip_list[i];
            let mut pos = (s.x, s.y);
            let mut dir = (s.xdir, s.ydir);

            if s.is_monster {
                let mi = self.find_monster(pos.0, pos.1);
                let facing = set_tile_dir_xy(self.upper[idx_of(pos.0, pos.1)], dir.0, dir.1);
                let mut status = self.move_monster(&mut pos, &mut dir, facing);
                if status == MonsterMove::Blocked {
                    let lower = self.lower[idx_of(pos.0, pos.1)];
                    if matches!(lower, tile::ICE | tile::ICE_WALL_NW..=tile::ICE_WALL_SW) {
                        dir = (-dir.0, -dir.1);
                        let mut dummy = 0xFFu8;
                        self.slide_movement(pos, pos, &mut dir, SlideWho::Monster, Some(&mut dummy));
                        let f2 = set_tile_dir_xy(self.upper[idx_of(pos.0, pos.1)], dir.0, dir.1);
                        status = self.move_monster(&mut pos, &mut dir, f2);
                        if status == MonsterMove::Blocked {
                            dir = (-dir.0, -dir.1);
                            let mut dummy2 = 0xFFu8;
                            self.slide_movement(
                                pos,
                                pos,
                                &mut dir,
                                SlideWho::Monster,
                                Some(&mut dummy2),
                            );
                        }
                    } else {
                        let mut dummy = 0xFFu8;
                        self.slide_movement(pos, pos, &mut dir, SlideWho::Monster, Some(&mut dummy));
                    }
                }

                if status == MonsterMove::Alive {
                    if let Some(idx) = mi
                        && idx < self.monsters.len()
                    {
                        let nt = set_tile_dir_xy(self.upper[idx_of(pos.0, pos.1)], dir.0, dir.1);
                        self.monsters[idx].x = pos.0;
                        self.monsters[idx].y = pos.1;
                        self.monsters[idx].xdir = dir.0;
                        self.monsters[idx].ydir = dir.1;
                        self.monsters[idx].tile = nt;
                        self.monsters[idx].rem_ticks = 4;
                    }
                } else if status == MonsterMove::Dead
                    && let Some(idx) = mi
                {
                    self.delete_monster(idx);
                }
            } else {
                let mut moved = self.move_block(pos, dir, 0xFF, None);
                if !moved {
                    let lower = self.lower[idx_of(pos.0, pos.1)];
                    if matches!(lower, tile::ICE | tile::ICE_WALL_NW..=tile::ICE_WALL_SW) {
                        dir = (-dir.0, -dir.1);
                        let mut dummy = 0xFFu8;
                        self.slide_movement(pos, pos, &mut dir, SlideWho::Block, Some(&mut dummy));
                        moved = self.move_block(pos, dir, 0xFF, None);
                        if !moved {
                            dir = (-dir.0, -dir.1);
                            let mut dummy2 = 0xFFu8;
                            self.slide_movement(
                                pos,
                                pos,
                                &mut dir,
                                SlideWho::Block,
                                Some(&mut dummy2),
                            );
                        }
                    } else {
                        let mut dummy = 0xFFu8;
                        self.slide_movement(pos, pos, &mut dir, SlideWho::Block, Some(&mut dummy));
                    }
                }
                let _ = moved;
            }

            if self.slip_list.len() == prev_len {
                i += 1;
            }
        }
    }

    /// 4-subtick Atari Lynx `MonsterLoop` (`4` subticks normal, `8` subticks Teeth & Blob,
    /// single-choice Walker/Blob RNG with independent `walker_rng`, immediate retry next subtick if blocked).
    fn monster_loop_lynx(&mut self, is_half_speed_turn: bool) {
        let mut len = self.monsters.len();
        let mut i = 0usize;

        while i < len {
            if self.monsters[i].slipping {
                i += 1;
                continue;
            }
            self.monsters[i].rem_ticks = self.monsters[i].rem_ticks.saturating_sub(1);
            if self.monsters[i].rem_ticks > 0 {
                i += 1;
                continue;
            }

            let mut pos = (self.monsters[i].x, self.monsters[i].y);
            let mdir = (self.monsters[i].xdir, self.monsters[i].ydir);
            let mtile = self.monsters[i].tile;
            if !is_monster(mtile) {
                i += 1;
                continue;
            }
            let lower = self.lower[idx_of(pos.0, pos.1)];
            // Under Lynx, creatures always exit beartraps and clone machines in the direction they face!
            let on_trap_or_clone = lower == tile::TRAP || lower == tile::CLONE_MACHINE;
            let species = (mtile - tile::FIRST_MONSTER) / 4;
            let mut newdir = mdir;
            let mut status = MonsterMove::Blocked;

            match species {
                0 => {
                    // Bug: Left, Straight, Right, Back
                    let cands = if on_trap_or_clone {
                        vec![mdir]
                    } else {
                        vec![
                            turn_left_xy(mdir.0, mdir.1),
                            mdir,
                            turn_right_xy(mdir.0, mdir.1),
                            (-mdir.0, -mdir.1),
                        ]
                    };
                    for cand in cands {
                        newdir = cand;
                        let f = set_tile_dir_xy(self.monsters[i].tile, newdir.0, newdir.1);
                        status = self.move_monster(&mut pos, &mut newdir, f);
                        if status != MonsterMove::Blocked {
                            break;
                        }
                    }
                }
                1 => {
                    // Fireball: Straight, Right, Left, Back
                    let cands = if on_trap_or_clone {
                        vec![mdir]
                    } else {
                        vec![
                            mdir,
                            turn_right_xy(mdir.0, mdir.1),
                            turn_left_xy(mdir.0, mdir.1),
                            (-mdir.0, -mdir.1),
                        ]
                    };
                    for cand in cands {
                        newdir = cand;
                        let f = set_tile_dir_xy(self.monsters[i].tile, newdir.0, newdir.1);
                        status = self.move_monster(&mut pos, &mut newdir, f);
                        if status != MonsterMove::Blocked {
                            break;
                        }
                    }
                }
                2 => {
                    // Ball: Straight, Back
                    let cands = if on_trap_or_clone {
                        vec![mdir]
                    } else {
                        vec![mdir, (-mdir.0, -mdir.1)]
                    };
                    for cand in cands {
                        newdir = cand;
                        let f = set_tile_dir_xy(self.monsters[i].tile, newdir.0, newdir.1);
                        status = self.move_monster(&mut pos, &mut newdir, f);
                        if status != MonsterMove::Blocked {
                            break;
                        }
                    }
                }
                3 => {
                    // Tank
                    newdir = mdir;
                    if newdir != (0, 0) {
                        let f = set_tile_dir_xy(mtile, newdir.0, newdir.1);
                        status = self.move_monster(&mut pos, &mut newdir, f);
                        if status == MonsterMove::Blocked {
                            let held = lower == tile::TRAP && self.is_trap_closed(pos.0, pos.1);
                            if !held {
                                self.monsters[i].xdir = 0;
                                self.monsters[i].ydir = 0;
                            }
                        }
                    }
                }
                4 => {
                    // Glider: Straight, Left, Right, Back
                    let cands = if on_trap_or_clone {
                        vec![mdir]
                    } else {
                        vec![
                            mdir,
                            turn_left_xy(mdir.0, mdir.1),
                            turn_right_xy(mdir.0, mdir.1),
                            (-mdir.0, -mdir.1),
                        ]
                    };
                    for cand in cands {
                        newdir = cand;
                        let f = set_tile_dir_xy(self.monsters[i].tile, newdir.0, newdir.1);
                        status = self.move_monster(&mut pos, &mut newdir, f);
                        if status != MonsterMove::Blocked {
                            break;
                        }
                    }
                }
                5 => {
                    // Teeth: Half-speed (8 subticks)
                    if !is_half_speed_turn {
                        i += 1;
                        continue;
                    }
                    let dx = self.chip_x - pos.0;
                    let dy = self.chip_y - pos.1;
                    if on_trap_or_clone {
                        newdir = mdir;
                        let f = set_tile_dir_xy(mtile, newdir.0, newdir.1);
                        status = self.move_monster(&mut pos, &mut newdir, f);
                    } else {
                        let pri = if dx.abs() <= dy.abs() {
                            (0, if dy > 0 { 1 } else { -1 })
                        } else {
                            (if dx > 0 { 1 } else { -1 }, 0)
                        };
                        newdir = pri;
                        let f = set_tile_dir_xy(mtile, newdir.0, newdir.1);
                        status = self.move_monster(&mut pos, &mut newdir, f);
                        if status == MonsterMove::Blocked {
                            let sec = if dy.abs() >= dx.abs() {
                                if dx != 0 { Some((dx.signum(), 0)) } else { None }
                            } else if dy != 0 {
                                Some((0, dy.signum()))
                            } else {
                                None
                            };
                            if let Some(d2) = sec {
                                newdir = d2;
                                let f2 = set_tile_dir_xy(self.monsters[i].tile, newdir.0, newdir.1);
                                status = self.move_monster(&mut pos, &mut newdir, f2);
                            }
                            if status == MonsterMove::Blocked {
                                let nt = set_tile_dir_xy(self.monsters[i].tile, pri.0, pri.1);
                                self.upper[idx_of(pos.0, pos.1)] = nt;
                                self.monsters[i].tile = nt;
                            }
                        }
                    }
                }
                6 => {
                    // Lynx Walker: Straight; if blocked, selects ONE direction from independent walker_rng (`rulecomp.html`)!
                    newdir = mdir;
                    let f = set_tile_dir_xy(mtile, newdir.0, newdir.1);
                    status = self.move_monster(&mut pos, &mut newdir, f);
                    if status == MonsterMove::Blocked && !on_trap_or_clone {
                        newdir = match self.walker_rng.rand_int(4) {
                            0 => (0, -1),
                            1 => (-1, 0),
                            2 => (0, 1),
                            _ => (1, 0),
                        };
                        let f2 = set_tile_dir_xy(self.monsters[i].tile, newdir.0, newdir.1);
                        status = self.move_monster(&mut pos, &mut newdir, f2);
                    }
                }
                7 => {
                    // Lynx Blob: Half-speed (8 subticks), picks ONE random direction from all 4 (`rulecomp.html`)
                    if !is_half_speed_turn {
                        i += 1;
                        continue;
                    }
                    newdir = if on_trap_or_clone {
                        mdir
                    } else {
                        match self.rng.rand_int(4) {
                            0 => (0, -1),
                            1 => (-1, 0),
                            2 => (0, 1),
                            _ => (1, 0),
                        }
                    };
                    let f = set_tile_dir_xy(mtile, newdir.0, newdir.1);
                    status = self.move_monster(&mut pos, &mut newdir, f);
                }
                8 => {
                    // Paramecium: Right, Straight, Left, Back
                    let cands = if on_trap_or_clone {
                        vec![mdir]
                    } else {
                        vec![
                            turn_right_xy(mdir.0, mdir.1),
                            mdir,
                            turn_left_xy(mdir.0, mdir.1),
                            (-mdir.0, -mdir.1),
                        ]
                    };
                    for cand in cands {
                        newdir = cand;
                        let f = set_tile_dir_xy(self.monsters[i].tile, newdir.0, newdir.1);
                        status = self.move_monster(&mut pos, &mut newdir, f);
                        if status != MonsterMove::Blocked {
                            break;
                        }
                    }
                }
                _ => {}
            }

            if status != MonsterMove::Blocked {
                let prev_i = i;
                self.finish_monster_step(&mut i, &mut len, status, pos, newdir);
                if status == MonsterMove::Alive && prev_i < self.monsters.len() {
                    self.monsters[prev_i].rem_ticks = if species == 5 || species == 7 {
                        8
                    } else {
                        4
                    };
                }
                // Clear any Lynx bomb/water 6-tick hazard cooldown if a monster stepped onto that tile
                if status == MonsterMove::Alive {
                    self.lynx_hazard_cooldowns
                        .retain(|&(hx, hy, _)| !(hx == pos.0 && hy == pos.1));
                }
            }
            i += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::levels::build_showcase_levelset;

    #[test]
    fn test_mscc_rng_lcg_sequence() {
        let mut rng = MsccRng::new(1);
        assert_eq!(rng.rand(), 41);
        assert_eq!(rng.rand(), 18467);
        assert_eq!(rng.rand(), 6334);
    }

    #[test]
    fn test_ccl_roundtrip_and_showcase_pack() {
        let set = build_showcase_levelset();
        assert_eq!(set.levels.len(), 6);
        assert_eq!(set.levels[0].title, "Silicon Sanctuary");
        assert!(set.levels[0].chips_required > 0);

        let mut game = MsccGame::new(42);
        for lvl in &set.levels {
            game.load_level(lvl);
            assert_eq!(game.autopsy, Autopsy::Alive);
            assert!(in_bounds(game.chip_x, game.chip_y));
        }
    }

    #[test]
    fn test_block_water_bridge_and_bomb_blast() {
        let mut lvl = LevelData::default();
        lvl.upper[idx_of(5, 5)] = tile::CHIP_E;
        lvl.upper[idx_of(6, 5)] = tile::BLOCK;
        lvl.upper[idx_of(7, 5)] = tile::WATER;
        lvl.upper[idx_of(5, 6)] = tile::BLOCK;
        lvl.upper[idx_of(5, 7)] = tile::BOMB;

        let mut game = MsccGame::new(1);
        game.load_level(&lvl);

        // Push block East into Water -> becomes Dirt, Chip moves to (6, 5)
        game.input_direction(Dir::East);
        assert_eq!((game.chip_x, game.chip_y), (6, 5));
        assert_eq!(game.upper[idx_of(7, 5)], tile::DIRT);

        // Step onto Dirt -> becomes Floor!
        game.chip_has_moved = false;
        game.input_direction(Dir::East);
        assert_eq!((game.chip_x, game.chip_y), (7, 5));
        assert_eq!(game.lower[idx_of(7, 5)], tile::FLOOR);

        // Reload and push block South into Bomb -> both destroyed to Floor!
        game.load_level(&lvl);
        game.input_direction(Dir::South);
        assert_eq!((game.chip_x, game.chip_y), (5, 6));
        assert_eq!(game.upper[idx_of(5, 7)], tile::FLOOR);
    }

    #[test]
    fn test_green_key_infinite_and_thief_strips_only_boots() {
        let mut lvl = LevelData::default();
        lvl.upper[idx_of(3, 3)] = tile::CHIP_E;
        lvl.upper[idx_of(4, 3)] = tile::GREEN_KEY;
        lvl.upper[idx_of(5, 3)] = tile::FIRE_BOOTS;
        lvl.upper[idx_of(6, 3)] = tile::GREEN_DOOR;
        lvl.upper[idx_of(7, 3)] = tile::THIEF;
        lvl.upper[idx_of(8, 3)] = tile::GREEN_DOOR;

        let mut game = MsccGame::new(1);
        game.load_level(&lvl);

        for _ in 0..5 {
            game.chip_has_moved = false;
            game.input_direction(Dir::East);
        }
        assert_eq!((game.chip_x, game.chip_y), (8, 3));
        assert_eq!(game.inv.green_keys, 1); // Still 1 after opening 2 GreenDoors AND passing Thief!
        assert_eq!(game.inv.fire_boots, 0); // Stripped by Thief!
    }

    #[test]
    fn test_ice_corner_deflection_and_teleport_reverse_order() {
        let mut lvl = LevelData::default();
        lvl.upper[idx_of(2, 5)] = tile::CHIP_E;
        lvl.upper[idx_of(3, 5)] = tile::ICE;
        lvl.upper[idx_of(4, 5)] = tile::ICE_WALL_SE; // Moving East into SE corner deflects North!
        lvl.upper[idx_of(4, 4)] = tile::TELEPORT;
        lvl.upper[idx_of(8, 8)] = tile::TELEPORT;

        let mut game = MsccGame::new(1);
        game.load_level(&lvl);
        game.input_direction(Dir::East); // Onto Ice (3,5), sliding East
        assert!(game.is_sliding);
        game.step_tick(); // Slides East onto IceWallSE (4,5) -> deflected North!
        assert_eq!((game.chip_x, game.chip_y), (4, 5));
        assert_eq!(game.slide_dir, (0, -1));
        game.step_tick(); // Slides North into Teleport (4,4) -> warps to (8,8)!
        assert_eq!((game.chip_x, game.chip_y), (8, 8));
        game.step_tick(); // Slides North off Teleport (8,8) onto Floor (8,7) and stops sliding!
        assert_eq!((game.chip_x, game.chip_y), (8, 7));
        assert!(!game.is_sliding);
    }

    #[test]
    fn test_win95_vs_amiga_lynx_trap_rules_and_scoring() {
        let mut lvl = LevelData::default();
        lvl.number = 4;
        lvl.time_limit = 120;
        lvl.upper[idx_of(2, 2)] = tile::CHIP_E;
        lvl.upper[idx_of(3, 2)] = tile::TRAP;
        lvl.upper[idx_of(4, 2)] = tile::EXIT;
        // Connected brown TrapButton at (5, 5)
        lvl.upper[idx_of(5, 5)] = tile::TRAP_BUTTON;
        lvl.traps.push(TrapConnection {
            button_x: 5,
            button_y: 5,
            trap_x: 3,
            trap_y: 2,
            flag: 0,
        });

        // 1. Win95 MS rules: Trap latches open after button is pressed and vacated!
        let mut game_ms = MsccGame::new(1);
        game_ms.ruleset = Ruleset::MsWin95;
        game_ms.load_level(&lvl);
        assert!(game_ms.level_placard_visible);

        // Chip steps onto Trap (3,2) while (5,5) is uncovered -> trapped!
        game_ms.input_direction(Dir::East);
        assert!(!game_ms.level_placard_visible);
        assert_eq!((game_ms.chip_x, game_ms.chip_y), (3, 2));
        game_ms.chip_has_moved = false;
        game_ms.input_direction(Dir::East);
        assert_eq!((game_ms.chip_x, game_ms.chip_y), (3, 2), "trapped on closed trap");

        // Simulate pressing TrapButton (5,5) and immediately uncovering it (Upper stays TRAP_BUTTON):
        // Under Win95 MS rules, press_trap_button latches flag=0 so Chip can still escape!
        game_ms.press_trap_button(5, 5);
        assert_eq!(game_ms.upper[idx_of(5, 5)], tile::TRAP_BUTTON);
        game_ms.chip_has_moved = false;
        game_ms.input_direction(Dir::East); // Steps onto EXIT (4,2)!
        assert_eq!(game_ms.autopsy, Autopsy::LevelComplete);
        assert_eq!(game_ms.last_level_bonus, 4 * 500);
        assert_eq!(game_ms.last_time_bonus, 120 * 10);
        assert_eq!(game_ms.total_score, 3200);

        // 2. Amiga / Lynx rules: Trap dynamically closes when brown button is uncovered,
        //    and dynamically opens while an entity stands on the brown button!
        let mut game_amiga = MsccGame::new(1);
        game_amiga.ruleset = Ruleset::AmigaLynx;
        game_amiga.load_level(&lvl);
        game_amiga.input_direction(Dir::East); // Onto Trap (3,2)
        assert_eq!((game_amiga.chip_x, game_amiga.chip_y), (3, 2));

        // Even if press_trap_button fired earlier, if (5,5) is uncovered, Amiga trap stays CLOSED!
        game_amiga.press_trap_button(5, 5);
        game_amiga.chip_has_moved = false;
        game_amiga.lynx_chip_rem = 0;
        game_amiga.input_direction(Dir::East);
        assert_eq!((game_amiga.chip_x, game_amiga.chip_y), (3, 2), "Amiga trap must close when button uncovered");

        // Place a Block on brown button (5,5) -> Amiga trap immediately opens!
        game_amiga.upper[idx_of(5, 5)] = tile::BLOCK;
        game_amiga.chip_has_moved = false;
        game_amiga.lynx_chip_rem = 0;
        game_amiga.input_direction(Dir::East);
        assert_eq!(game_amiga.autopsy, Autopsy::LevelComplete);
    }

    #[test]
    fn test_lynx_4subtick_block_slap_clockwise_rff_and_fire_wall() {
        let mut lvl = LevelData::default();
        lvl.upper[idx_of(5, 5)] = tile::CHIP_E;
        // Block sitting on top of lethal FIRE at (5, 6)!
        lvl.upper[idx_of(5, 6)] = tile::BLOCK;
        lvl.lower[idx_of(5, 6)] = tile::FIRE;
        // Random force floor at (8, 5)
        lvl.upper[idx_of(8, 5)] = tile::FORCE_RANDOM;
        // Glider facing East toward Fire at (2, 10) -> (3, 10)
        lvl.upper[idx_of(2, 10)] = tile::GLIDER_E;
        lvl.upper[idx_of(3, 10)] = tile::FIRE;
        lvl.upper[idx_of(2, 9)] = tile::BLUE_KEY;
        lvl.initial_monsters.push((2, 10));

        let mut game = MsccGame::new(1);
        game.ruleset = Ruleset::AmigaLynx;
        game.load_level(&lvl);

        // 1. Diagonal Block Slap (primary East, secondary South):
        //    Chip slaps the Block off (5,6) onto (5,7) AND steps safely East to (6,5) without burning on (5,6)!
        game.input_diagonal(Dir::East, Dir::South);
        assert_eq!(game.autopsy, Autopsy::Alive);
        assert_eq!((game.chip_x, game.chip_y), (6, 5));
        assert_eq!(game.upper[idx_of(5, 6)], tile::FIRE);
        assert_eq!(game.upper[idx_of(5, 7)], tile::BLOCK);
        assert_eq!(game.lynx_chip_rem, 4, "normal Lynx move takes 4 subticks");

        // Advance 4 subticks (200ms):
        // - Glider at (2,10) treats Fire at (3,10) as a wall under Lynx, turns Left (North) onto BlueKey (2,9),
        //   and destroys the BlueKey underneath it!
        for _ in 0..4 {
            game.step_20hz_subtick();
        }
        assert_eq!(game.lynx_chip_rem, 0);
        assert_eq!(game.monsters.len(), 1, "Glider must not burn in Fire under Lynx");
        assert_eq!((game.monsters[0].x, game.monsters[0].y), (2, 9));
        assert_eq!(
            game.lower[idx_of(2, 9)],
            tile::FLOOR,
            "Monster crossing BlueKey destroys it under Lynx"
        );

        // 2. Lynx Random Force Floor cycles clockwise starting East -> South -> West -> North!
        game.input_direction(Dir::East); // (6,5) -> (7,5)
        for _ in 0..4 {
            game.step_20hz_subtick();
        }
        game.input_direction(Dir::East); // (7,5) -> (8,5) FORCE_RANDOM (first use -> pushes East!)
        assert!(game.is_sliding);
        assert_eq!(game.slide_dir, (1, 0), "first Lynx RFF push must be East");
        assert_eq!(game.lynx_chip_rem, 2, "entering Force Floor moves at double speed (2 subticks)");
    }
}
