//! Exact tile IDs, directions, death causes, and sound cues from `magical/CHIPS.EXE/constants.asm`.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Dir {
    North = 0,
    West = 1,
    South = 2,
    East = 3,
}

impl Dir {
    #[inline]
    pub const fn delta(self) -> (i32, i32) {
        match self {
            Dir::North => (0, -1),
            Dir::West => (-1, 0),
            Dir::South => (0, 1),
            Dir::East => (1, 0),
        }
    }

    #[inline]
    pub const fn from_delta(dx: i32, dy: i32) -> Option<Self> {
        match (dx, dy) {
            (0, -1) => Some(Dir::North),
            (-1, 0) => Some(Dir::West),
            (0, 1) => Some(Dir::South),
            (1, 0) => Some(Dir::East),
            _ => None,
        }
    }

    /// `TurnLeft` from `logic.asm:114`
    #[inline]
    pub const fn turn_left(self) -> Self {
        match self {
            Dir::North => Dir::West,
            Dir::West => Dir::South,
            Dir::South => Dir::East,
            Dir::East => Dir::North,
        }
    }

    /// `TurnRight` from `logic.asm:169`
    #[inline]
    pub const fn turn_right(self) -> Self {
        match self {
            Dir::North => Dir::East,
            Dir::East => Dir::South,
            Dir::South => Dir::West,
            Dir::West => Dir::North,
        }
    }

    /// `TurnAround` from `logic.asm:222`
    #[inline]
    pub const fn turn_around(self) -> Self {
        match self {
            Dir::North => Dir::South,
            Dir::South => Dir::North,
            Dir::West => Dir::East,
            Dir::East => Dir::West,
        }
    }

    #[inline]
    pub const fn from_low_bits(tile: u8) -> Self {
        match tile & 0x03 {
            0 => Dir::North,
            1 => Dir::West,
            2 => Dir::South,
            _ => Dir::East,
        }
    }

    /// Yaw angle in radians for 3D camera & directional sprites (+X = East, +Z = South, -Z = North).
    #[inline]
    pub fn yaw_radians(self) -> f32 {
        match self {
            Dir::North => 0.0,
            Dir::East => std::f32::consts::FRAC_PI_2,
            Dir::South => std::f32::consts::PI,
            Dir::West => -std::f32::consts::FRAC_PI_2,
        }
    }
}

/// Exact tile byte constants (`0x00..=0x6F`) from `CHIPS.EXE/constants.asm`.
pub mod tile {
    pub const FLOOR: u8 = 0x00;
    pub const WALL: u8 = 0x01;
    pub const IC_CHIP: u8 = 0x02;
    pub const WATER: u8 = 0x03;
    pub const FIRE: u8 = 0x04;
    pub const INVISIBLE_WALL: u8 = 0x05;
    pub const PANEL_N: u8 = 0x06;
    pub const PANEL_W: u8 = 0x07;
    pub const PANEL_S: u8 = 0x08;
    pub const PANEL_E: u8 = 0x09;
    pub const BLOCK: u8 = 0x0A;
    pub const DIRT: u8 = 0x0B;
    pub const ICE: u8 = 0x0C;
    pub const FORCE_S: u8 = 0x0D;
    pub const BLOCK_N: u8 = 0x0E;
    pub const BLOCK_W: u8 = 0x0F;
    pub const BLOCK_S: u8 = 0x10;
    pub const BLOCK_E: u8 = 0x11;
    pub const FORCE_N: u8 = 0x12;
    pub const FORCE_E: u8 = 0x13;
    pub const FORCE_W: u8 = 0x14;
    pub const EXIT: u8 = 0x15;
    pub const BLUE_DOOR: u8 = 0x16;
    pub const RED_DOOR: u8 = 0x17;
    pub const GREEN_DOOR: u8 = 0x18;
    pub const YELLOW_DOOR: u8 = 0x19;
    pub const ICE_WALL_NW: u8 = 0x1A;
    pub const ICE_WALL_NE: u8 = 0x1B;
    pub const ICE_WALL_SE: u8 = 0x1C;
    pub const ICE_WALL_SW: u8 = 0x1D;
    pub const FAKE_FLOOR: u8 = 0x1E;
    pub const FAKE_WALL: u8 = 0x1F;
    pub const UNUSED_20: u8 = 0x20;
    pub const THIEF: u8 = 0x21;
    pub const SOCKET: u8 = 0x22;
    pub const TOGGLE_BUTTON: u8 = 0x23;
    pub const CLONE_BUTTON: u8 = 0x24;
    pub const TOGGLE_WALL: u8 = 0x25;
    pub const TOGGLE_FLOOR: u8 = 0x26;
    pub const TRAP_BUTTON: u8 = 0x27;
    pub const TANK_BUTTON: u8 = 0x28;
    pub const TELEPORT: u8 = 0x29;
    pub const BOMB: u8 = 0x2A;
    pub const TRAP: u8 = 0x2B;
    pub const HIDDEN_WALL: u8 = 0x2C;
    pub const GRAVEL: u8 = 0x2D;
    pub const POPUP_WALL: u8 = 0x2E;
    pub const HINT: u8 = 0x2F;
    pub const PANEL_SE: u8 = 0x30;
    pub const CLONE_MACHINE: u8 = 0x31;
    pub const FORCE_RANDOM: u8 = 0x32;
    pub const CHIP_SPLASH: u8 = 0x33;
    pub const CHIP_BURNED: u8 = 0x34;
    pub const CHIP_BOMBED: u8 = 0x35;
    pub const UNUSED_36: u8 = 0x36;
    pub const UNUSED_37: u8 = 0x37;
    pub const UNUSED_38: u8 = 0x38;
    pub const CHIP_EXIT: u8 = 0x39;
    pub const EXIT_2: u8 = 0x3A;
    pub const EXIT_3: u8 = 0x3B;
    pub const SWIM_N: u8 = 0x3C;
    pub const SWIM_W: u8 = 0x3D;
    pub const SWIM_S: u8 = 0x3E;
    pub const SWIM_E: u8 = 0x3F;

    pub const BUG_N: u8 = 0x40;
    pub const BUG_W: u8 = 0x41;
    pub const BUG_S: u8 = 0x42;
    pub const BUG_E: u8 = 0x43;
    pub const FIREBALL_N: u8 = 0x44;
    pub const FIREBALL_W: u8 = 0x45;
    pub const FIREBALL_S: u8 = 0x46;
    pub const FIREBALL_E: u8 = 0x47;
    pub const BALL_N: u8 = 0x48;
    pub const BALL_W: u8 = 0x49;
    pub const BALL_S: u8 = 0x4A;
    pub const BALL_E: u8 = 0x4B;
    pub const TANK_N: u8 = 0x4C;
    pub const TANK_W: u8 = 0x4D;
    pub const TANK_S: u8 = 0x4E;
    pub const TANK_E: u8 = 0x4F;
    pub const GLIDER_N: u8 = 0x50;
    pub const GLIDER_W: u8 = 0x51;
    pub const GLIDER_S: u8 = 0x52;
    pub const GLIDER_E: u8 = 0x53;
    pub const TEETH_N: u8 = 0x54;
    pub const TEETH_W: u8 = 0x55;
    pub const TEETH_S: u8 = 0x56;
    pub const TEETH_E: u8 = 0x57;
    pub const WALKER_N: u8 = 0x58;
    pub const WALKER_W: u8 = 0x59;
    pub const WALKER_S: u8 = 0x5A;
    pub const WALKER_E: u8 = 0x5B;
    pub const BLOB_N: u8 = 0x5C;
    pub const BLOB_W: u8 = 0x5D;
    pub const BLOB_S: u8 = 0x5E;
    pub const BLOB_E: u8 = 0x5F;
    pub const PARAMECIUM_N: u8 = 0x60;
    pub const PARAMECIUM_W: u8 = 0x61;
    pub const PARAMECIUM_S: u8 = 0x62;
    pub const PARAMECIUM_E: u8 = 0x63;

    pub const BLUE_KEY: u8 = 0x64;
    pub const RED_KEY: u8 = 0x65;
    pub const GREEN_KEY: u8 = 0x66;
    pub const YELLOW_KEY: u8 = 0x67;

    pub const FLIPPER: u8 = 0x68;
    pub const FIRE_BOOTS: u8 = 0x69;
    pub const ICE_SKATES: u8 = 0x6A;
    pub const SUCTION_BOOTS: u8 = 0x6B;

    pub const CHIP_N: u8 = 0x6C;
    pub const CHIP_W: u8 = 0x6D;
    pub const CHIP_S: u8 = 0x6E;
    pub const CHIP_E: u8 = 0x6F;

    pub const FIRST_MONSTER: u8 = 0x40;
    pub const LAST_MONSTER: u8 = 0x63;
    pub const FIRST_TRANSPARENT: u8 = 0x40;
    pub const LAST_TRANSPARENT: u8 = 0x6F;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum MonsterKind {
    Bug = 0,
    Fireball = 1,
    Ball = 2,
    Tank = 3,
    Glider = 4,
    Teeth = 5,
    Walker = 6,
    Blob = 7,
    Paramecium = 8,
}

#[inline]
pub const fn is_monster(t: u8) -> bool {
    t >= tile::FIRST_MONSTER && t <= tile::LAST_MONSTER
}

#[inline]
pub const fn monster_kind(t: u8) -> Option<MonsterKind> {
    match t & 0xFC {
        0x40 => Some(MonsterKind::Bug),
        0x44 => Some(MonsterKind::Fireball),
        0x48 => Some(MonsterKind::Ball),
        0x4C => Some(MonsterKind::Tank),
        0x50 => Some(MonsterKind::Glider),
        0x54 => Some(MonsterKind::Teeth),
        0x58 => Some(MonsterKind::Walker),
        0x5C => Some(MonsterKind::Blob),
        0x60 => Some(MonsterKind::Paramecium),
        _ => None,
    }
}

#[inline]
pub const fn is_chip(t: u8) -> bool {
    (t >= tile::CHIP_N && t <= tile::CHIP_E) || (t >= tile::SWIM_N && t <= tile::SWIM_E)
}

#[inline]
pub const fn is_swimming_chip(t: u8) -> bool {
    t >= tile::SWIM_N && t <= tile::SWIM_E
}

#[inline]
pub const fn is_clonable_block(t: u8) -> bool {
    t >= tile::BLOCK_N && t <= tile::BLOCK_E
}

#[inline]
pub const fn is_any_block(t: u8) -> bool {
    t == tile::BLOCK || (t >= tile::BLOCK_N && t <= tile::BLOCK_E)
}

#[inline]
pub const fn is_key(t: u8) -> bool {
    t >= tile::BLUE_KEY && t <= tile::YELLOW_KEY
}

#[inline]
pub const fn is_boot(t: u8) -> bool {
    t >= tile::FLIPPER && t <= tile::SUCTION_BOOTS
}

#[inline]
pub const fn is_ice(t: u8) -> bool {
    t == tile::ICE || (t >= tile::ICE_WALL_NW && t <= tile::ICE_WALL_SW)
}

#[inline]
pub const fn is_force_floor(t: u8) -> bool {
    matches!(
        t,
        tile::FORCE_N | tile::FORCE_S | tile::FORCE_E | tile::FORCE_W | tile::FORCE_RANDOM
    )
}

#[inline]
pub const fn is_slip_tile(t: u8) -> bool {
    is_ice(t) || is_force_floor(t)
}

/// `SetTileDir` from `logic.asm:590`
#[inline]
pub const fn set_tile_dir(orig_tile: u8, dir: Dir) -> u8 {
    (orig_tile & 0xFC) | (dir as u8)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Autopsy {
    Alive = 0,
    Burned = 1,
    Drowned = 2,
    Bombed = 3,
    Squished = 4,
    Eaten = 5,
    OutOfTime = 6,
    LevelComplete = 7,
}

impl Autopsy {
    pub const fn message(self) -> &'static str {
        match self {
            Autopsy::Alive => "",
            Autopsy::Burned => "Ooops! Don't step in the fire without fire boots!",
            Autopsy::Drowned => "Ooops! Bit can't swim without flippers!",
            Autopsy::Bombed => "Ooops! Don't touch the bombs!",
            Autopsy::Squished => "Ooops! Watch out for moving blocks!",
            Autopsy::Eaten => "Ooops! Look out for creatures!",
            Autopsy::OutOfTime => "Ooops! Out of time!",
            Autopsy::LevelComplete => "Level Complete!",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum SoundEffect {
    PickUpTool = 0,
    OpenDoor = 1,
    ChipDeath = 2,
    LevelComplete = 3,
    Socket = 4,
    BlockedMove = 5,
    Thief = 6,
    SoundOn = 7,
    PickUpChip = 8,
    Switch = 9,
    Splash = 10,
    Bomb = 11,
    Teleport = 12,
    Tick = 13,
    ChipDeathByTime = 14,
}
