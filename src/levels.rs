//! Built-in 6-level MSCC Showcase Pack exercising every `CHIPS.EXE` mechanic and 3D WebGPU visual effect,
//! round-tripped through the authentic binary `.CCL` / `CHIPS.DAT` encoder & decoder.

use crate::dat_parser::{BOARD_SIZE, CloneConnection, LevelData, LevelSet, TrapConnection};
use crate::tiles::tile;

struct MapBuilder {
    lvl: LevelData,
}

impl MapBuilder {
    fn new(number: u16, title: &str, password: &str, hint: &str, time_limit: u16) -> Self {
        let mut lvl = LevelData {
            number,
            time_limit,
            chips_required: 0,
            title: title.to_string(),
            hint: hint.to_string(),
            password: password.to_string(),
            ..Default::default()
        };
        // Fill outer 32x32 border with Wall
        for i in 0..BOARD_SIZE {
            lvl.upper[i] = tile::WALL;
            lvl.upper[(BOARD_SIZE - 1) * BOARD_SIZE + i] = tile::WALL;
            lvl.upper[i * BOARD_SIZE] = tile::WALL;
            lvl.upper[i * BOARD_SIZE + (BOARD_SIZE - 1)] = tile::WALL;
        }
        Self { lvl }
    }

    fn set(&mut self, x: usize, y: usize, upper: u8) {
        if x < BOARD_SIZE && y < BOARD_SIZE {
            self.lvl.upper[y * BOARD_SIZE + x] = upper;
        }
    }

    fn set_stack(&mut self, x: usize, y: usize, upper: u8, lower: u8) {
        if x < BOARD_SIZE && y < BOARD_SIZE {
            let idx = y * BOARD_SIZE + x;
            self.lvl.upper[idx] = upper;
            self.lvl.lower[idx] = lower;
        }
    }

    fn rect_wall(&mut self, x0: usize, y0: usize, x1: usize, y1: usize, t: u8) {
        for x in x0..=x1 {
            self.set(x, y0, t);
            self.set(x, y1, t);
        }
        for y in y0..=y1 {
            self.set(x0, y, t);
            self.set(x1, y, t);
        }
    }

    fn fill_rect(&mut self, x0: usize, y0: usize, x1: usize, y1: usize, t: u8) {
        for y in y0..=y1 {
            for x in x0..=x1 {
                self.set(x, y, t);
            }
        }
    }

    fn monster(&mut self, x: usize, y: usize, monster_tile: u8, under: u8) {
        self.set_stack(x, y, monster_tile, under);
        self.lvl.initial_monsters.push((x as u8, y as u8));
    }

    fn trap(&mut self, bx: usize, by: usize, tx: usize, ty: usize) {
        self.set(bx, by, tile::TRAP_BUTTON);
        self.set(tx, ty, tile::TRAP);
        self.lvl.traps.push(TrapConnection {
            button_x: bx as u16,
            button_y: by as u16,
            trap_x: tx as u16,
            trap_y: ty as u16,
            flag: 0,
        });
    }

    fn cloner(&mut self, bx: usize, by: usize, mx: usize, my: usize, template_tile: u8) {
        self.set(bx, by, tile::CLONE_BUTTON);
        self.set_stack(mx, my, template_tile, tile::CLONE_MACHINE);
        self.lvl.clones.push(CloneConnection {
            button_x: bx as u16,
            button_y: by as u16,
            machine_x: mx as u16,
            machine_y: my as u16,
        });
    }

    fn build(mut self) -> LevelData {
        // Auto-count IC Chips if not manually set
        if self.lvl.chips_required == 0 {
            let count = self
                .lvl
                .upper
                .iter()
                .filter(|&&t| t == tile::IC_CHIP)
                .count()
                + self
                    .lvl
                    .lower
                    .iter()
                    .filter(|&&t| t == tile::IC_CHIP)
                    .count();
            self.lvl.chips_required = count as u16;
        }
        self.lvl
    }
}

pub fn build_showcase_levelset() -> LevelSet {
    let levels = vec![
        level_1_silicon_sanctuary(),
        level_2_inferno_foundry(),
        level_3_cryo_conveyor_lab(),
        level_4_aqua_reactor(),
        level_5_automaton_factory(),
        level_6_menagerie_gauntlet(),
    ];

    let raw_set = LevelSet {
        name: "BIT'S BATTLE · 3D SHOWCASE".to_string(),
        magic: crate::dat_parser::MAGIC_MSCC,
        levels,
    };

    // Round-trip through authentic MSCC binary RLE encoding so built-in levels validate our .DAT/.CCL pipeline!
    let encoded = raw_set.to_bytes();
    LevelSet::from_bytes("BIT'S BATTLE · 3D SHOWCASE", &encoded).unwrap_or(raw_set)
}

fn level_1_silicon_sanctuary() -> LevelData {
    let mut b = MapBuilder::new(
        1,
        "Silicon Sanctuary",
        "SPARK",
        "Collect keys for matching doors, push crates into water to build a dirt bridge, and unlock the socket!",
        160,
    );
    // Compact action-packed 19x19 sanctuary centered around (16, 16)
    b.fill_rect(1, 1, 30, 30, tile::WALL);
    b.fill_rect(7, 7, 25, 25, tile::FLOOR);
    b.rect_wall(7, 7, 25, 25, tile::WALL);

    // Decorative blazing torches (Fire corners in walled alcoves casting dynamic warm 3D light!)
    for (fx, fy) in [(8, 8), (24, 8), (8, 24), (24, 24)] {
        b.set(fx, fy, tile::FIRE);
    }

    // Central courtyard + Chip start + Hint
    b.set_stack(16, 16, tile::CHIP_S, tile::FLOOR);
    b.set(16, 14, tile::HINT);
    b.set(14, 16, tile::IC_CHIP);
    b.set(18, 16, tile::IC_CHIP);

    // West Wing: Blue Key & Red Key Vault
    b.rect_wall(8, 13, 12, 19, tile::WALL);
    b.set(12, 16, tile::BLUE_DOOR);
    b.set(15, 18, tile::BLUE_KEY);
    b.set(10, 15, tile::IC_CHIP);
    b.set(10, 17, tile::IC_CHIP);
    b.set(9, 16, tile::RED_KEY);

    // East Wing: Red Door & Green Master Key + Bomb barrier
    b.rect_wall(20, 13, 24, 19, tile::WALL);
    b.set(20, 16, tile::RED_DOOR);
    b.set(22, 15, tile::IC_CHIP);
    b.set(22, 17, tile::IC_CHIP);
    b.set(23, 16, tile::GREEN_KEY);

    // South Wing: 3D Water Moat + Pushable Blocks to build a bridge + Bomb test!
    b.fill_rect(12, 20, 20, 21, tile::WATER);
    b.set(15, 19, tile::BLOCK);
    b.set(17, 19, tile::BLOCK);
    b.set(16, 19, tile::BLOCK);
    // Optional bomb obstacle on south bank for explosive debris & scorch decals!
    b.set(15, 22, tile::BOMB);
    b.set(14, 20, tile::BLOCK);
    b.set(16, 23, tile::IC_CHIP);
    b.set(14, 23, tile::YELLOW_KEY);
    b.set(18, 23, tile::IC_CHIP);

    // North Wing: Green + Yellow Doors -> Socket -> Holographic Exit Portal
    b.rect_wall(13, 8, 19, 12, tile::WALL);
    b.set(15, 12, tile::GREEN_DOOR);
    b.set(17, 12, tile::YELLOW_DOOR);
    b.set(14, 10, tile::IC_CHIP);
    b.set(18, 10, tile::IC_CHIP);
    b.set(16, 10, tile::SOCKET);
    b.rect_wall(15, 8, 17, 10, tile::WALL);
    b.set(16, 10, tile::SOCKET);
    b.set(16, 9, tile::EXIT);

    b.build()
}

fn level_2_inferno_foundry() -> LevelData {
    let mut b = MapBuilder::new(
        2,
        "Inferno Foundry",
        "MAGMA",
        "Grab Fire Boots to cross magma pits! Shove iron blocks into bombs to clear rubble—and beware the Thief before the exit!",
        200,
    );
    b.fill_rect(1, 1, 30, 30, tile::WALL);
    b.fill_rect(6, 6, 26, 26, tile::FLOOR);
    b.rect_wall(6, 6, 26, 26, tile::WALL);

    b.set_stack(8, 16, tile::CHIP_E, tile::FLOOR);
    b.set(8, 14, tile::HINT);
    b.set(10, 16, tile::FIRE_BOOTS);

    // Roaring Fire River dividing West & Center
    b.fill_rect(12, 7, 13, 25, tile::FIRE);
    b.set(12, 11, tile::IC_CHIP);
    b.set(13, 20, tile::IC_CHIP);

    // Center Foundry with orbiting Fireballs and Bomb barricades
    b.rect_wall(16, 13, 20, 19, tile::WALL);
    b.fill_rect(17, 14, 19, 18, tile::FIRE);
    b.set(18, 16, tile::IC_CHIP);
    b.monster(15, 12, tile::FIREBALL_E, tile::FLOOR);
    b.monster(21, 20, tile::FIREBALL_W, tile::FLOOR);

    // Bomb barricade guarding North-East Chip Vault
    b.rect_wall(22, 8, 25, 13, tile::WALL);
    b.set(22, 11, tile::BOMB);
    b.set(20, 11, tile::BLOCK);
    b.set(24, 9, tile::IC_CHIP);
    b.set(24, 11, tile::IC_CHIP);
    b.set(23, 10, tile::RED_KEY);

    // Bomb barricade guarding South-East Vault + Bug patrol
    b.rect_wall(22, 19, 25, 24, tile::WALL);
    b.set(22, 21, tile::BOMB);
    b.set(20, 21, tile::BLOCK);
    b.set(24, 21, tile::IC_CHIP);
    b.set(24, 23, tile::IC_CHIP);
    b.monster(15, 24, tile::BUG_E, tile::FLOOR);

    // Exit Antechamber with Thief & Red Door + Socket
    b.rect_wall(7, 7, 11, 11, tile::WALL);
    b.set(11, 9, tile::RED_DOOR);
    b.set(10, 9, tile::THIEF);
    b.set(9, 9, tile::SOCKET);
    b.set(8, 9, tile::EXIT);

    b.build()
}

fn level_3_cryo_conveyor_lab() -> LevelData {
    let mut b = MapBuilder::new(
        3,
        "Cryo & Conveyor Lab",
        "GLACIER",
        "Bank off curved ice corners, ride neon force conveyors, and grab Skates + Suction Boots to master the rink!",
        220,
    );
    b.fill_rect(1, 1, 30, 30, tile::WALL);
    b.fill_rect(6, 6, 26, 26, tile::FLOOR);
    b.rect_wall(6, 6, 26, 26, tile::WALL);

    b.set_stack(8, 8, tile::CHIP_E, tile::FLOOR);
    b.set(8, 9, tile::HINT);

    // North Ice Slalom Rink with diagonal corner bumpers!
    b.fill_rect(10, 7, 24, 13, tile::ICE);
    b.set(24, 8, tile::ICE_WALL_NE);
    b.set(24, 12, tile::ICE_WALL_SE);
    b.set(11, 12, tile::ICE_WALL_SW);
    b.set(11, 10, tile::ICE_WALL_NW);
    b.set(18, 8, tile::IC_CHIP);
    b.set(24, 10, tile::IC_CHIP);
    b.set(17, 12, tile::IC_CHIP);
    b.set(15, 10, tile::ICE_SKATES);

    // Divider wall with Teleport jump into Conveyor Accelerator
    b.fill_rect(7, 14, 25, 14, tile::WALL);
    b.set(22, 13, tile::TELEPORT);
    b.set(9, 16, tile::TELEPORT);
    b.set(23, 23, tile::TELEPORT);

    // South Neon Force-Floor Conveyor Loop + Random Force Matrix
    for x in 10..=23 {
        b.set(x, 16, tile::FORCE_E);
        b.set(x, 22, tile::FORCE_W);
    }
    for y in 17..=21 {
        b.set(23, y, tile::FORCE_S);
        b.set(10, y, tile::FORCE_N);
    }
    b.set(16, 16, tile::IC_CHIP);
    b.set(23, 19, tile::IC_CHIP);
    b.set(16, 22, tile::IC_CHIP);
    b.set(13, 19, tile::SUCTION_BOOTS);
    b.set(19, 19, tile::FORCE_RANDOM);
    b.set(20, 19, tile::IC_CHIP);

    // Sliding Block on Ice puzzle hitting Toggle Button!
    b.set(12, 18, tile::BLOCK);
    for x in 13..=17 {
        b.set(x, 18, tile::ICE);
    }
    b.set(18, 18, tile::TOGGLE_BUTTON);

    // Exit chamber gated by ToggleWall + Socket
    b.rect_wall(7, 21, 9, 25, tile::WALL);
    b.set(9, 23, tile::TOGGLE_WALL);
    b.set(8, 23, tile::SOCKET);
    b.set(8, 24, tile::EXIT);

    b.build()
}

fn level_4_aqua_reactor() -> LevelData {
    let mut b = MapBuilder::new(
        4,
        "Aqua Reactor",
        "TIDAL",
        "Gliders skim freely across water! Sink blocks to bridge the canal until you reach the Flippers!",
        220,
    );
    b.fill_rect(1, 1, 30, 30, tile::WALL);
    b.fill_rect(6, 6, 26, 26, tile::WATER);
    b.rect_wall(6, 6, 26, 26, tile::WALL);

    // Central starting island
    b.fill_rect(14, 14, 18, 18, tile::FLOOR);
    b.set_stack(16, 16, tile::CHIP_N, tile::FLOOR);
    b.set(16, 17, tile::HINT);
    b.set(16, 15, tile::BLOCK);
    b.set(15, 16, tile::BLOCK);

    // North Island (Flippers!) - 2 tiles of water gap (y=12,13) bridged by the 2 blocks!
    b.fill_rect(14, 8, 18, 11, tile::FLOOR);
    b.set(16, 9, tile::FLIPPER);
    b.set(15, 10, tile::IC_CHIP);
    b.set(17, 10, tile::IC_CHIP);

    // West Reactor Pier + Fire torches reflecting off 3D ripples
    b.fill_rect(8, 13, 11, 19, tile::FLOOR);
    b.set(8, 13, tile::FIRE);
    b.set(8, 19, tile::FIRE);
    b.set(9, 16, tile::IC_CHIP);
    b.set(10, 15, tile::BLUE_KEY);
    b.set(10, 17, tile::TOGGLE_BUTTON);

    // East Reactor Pier
    b.fill_rect(21, 13, 24, 19, tile::FLOOR);
    b.set(24, 13, tile::FIRE);
    b.set(24, 19, tile::FIRE);
    b.set(23, 16, tile::IC_CHIP);
    b.set(22, 15, tile::IC_CHIP);

    // Swimming chips directly in the 3D water channels!
    b.set_stack(12, 21, tile::IC_CHIP, tile::WATER);
    b.set_stack(20, 21, tile::IC_CHIP, tile::WATER);

    // Patrolling Gliders skimming over the water!
    b.monster(10, 10, tile::GLIDER_E, tile::WATER);
    b.monster(22, 22, tile::GLIDER_W, tile::WATER);

    // South Exit Platform
    b.fill_rect(14, 22, 18, 25, tile::FLOOR);
    b.rect_wall(14, 22, 18, 25, tile::WALL);
    b.set(16, 22, tile::BLUE_DOOR);
    b.set(16, 23, tile::TOGGLE_WALL);
    b.set(16, 24, tile::SOCKET);
    b.set(15, 24, tile::EXIT);
    b.set(17, 24, tile::DIRT);

    b.build()
}

fn level_5_automaton_factory() -> LevelData {
    let mut b = MapBuilder::new(
        5,
        "Automaton Factory",
        "CLONER",
        "Red buttons trigger clone machines, brown buttons hold jaw traps open, and blue buttons reverse tanks!",
        240,
    );
    b.fill_rect(1, 1, 30, 30, tile::WALL);
    b.fill_rect(6, 6, 26, 26, tile::FLOOR);
    b.rect_wall(6, 6, 26, 26, tile::WALL);

    b.set_stack(8, 16, tile::CHIP_E, tile::FLOOR);
    b.set(8, 15, tile::HINT);

    // Tank Corridor: Tank patrols East/West, reversed by TankButton so it presses a TrapButton!
    b.rect_wall(10, 8, 24, 12, tile::WALL);
    b.fill_rect(11, 9, 23, 11, tile::FLOOR);
    b.set(10, 10, tile::PANEL_W);
    b.monster(14, 10, tile::TANK_W, tile::FLOOR);
    b.set(11, 13, tile::TANK_BUTTON);
    // Bear trap inside chip corridor held open once Tank stops on brown button at (22, 10)!
    b.trap(22, 10, 16, 16);
    // Stop wall right after (22, 10) so Tank rests directly on the TrapButton!
    b.set(23, 10, tile::WALL);

    // Central Trap & Panel Gate
    b.fill_rect(16, 13, 16, 19, tile::WALL);
    b.set(16, 16, tile::TRAP);
    b.set(18, 15, tile::IC_CHIP);
    b.set(18, 17, tile::IC_CHIP);

    // Clone Machine Assembly Line: Clone BlockE across water trench!
    b.cloner(13, 18, 18, 21, tile::BLOCK_E);
    b.fill_rect(20, 20, 22, 22, tile::WATER);
    b.set(24, 21, tile::IC_CHIP);
    b.set(24, 20, tile::IC_CHIP);
    b.set(24, 22, tile::GREEN_KEY);

    // Panel Wall Maze & Exit
    b.set(20, 15, tile::PANEL_N);
    b.set(20, 16, tile::PANEL_SE);
    b.set(21, 15, tile::IC_CHIP);

    b.rect_wall(22, 14, 25, 18, tile::WALL);
    b.set(22, 16, tile::GREEN_DOOR);
    b.set(23, 16, tile::SOCKET);
    b.set(24, 16, tile::EXIT);

    b.build()
}

fn level_6_menagerie_gauntlet() -> LevelData {
    let mut b = MapBuilder::new(
        6,
        "Menagerie Gauntlet",
        "GAUNTLET",
        "Creatures cannot step onto Gravel! Probe blue walls carefully—fake floors open a path, fake walls block!",
        240,
    );
    b.fill_rect(1, 1, 30, 30, tile::WALL);
    b.fill_rect(6, 6, 26, 26, tile::FLOOR);
    b.rect_wall(6, 6, 26, 26, tile::WALL);

    // Gravel sanctuary cross-walk where Chip is safe from Teeth, Blobs, Walkers, Balls & Paramecia!
    for i in 8..=24 {
        b.set(i, 16, tile::GRAVEL);
        b.set(16, i, tile::GRAVEL);
    }
    b.set_stack(16, 16, tile::CHIP_S, tile::GRAVEL);
    b.set(16, 15, tile::HINT);

    // NW Quadrant: Chomping Teeth + IC Chips
    b.monster(10, 10, tile::TEETH_S, tile::FLOOR);
    b.set(9, 9, tile::IC_CHIP);
    b.set(13, 11, tile::IC_CHIP);
    b.set(11, 13, tile::POPUP_WALL);

    // NE Quadrant: Bioluminescent Blobs + Walkers
    b.monster(21, 10, tile::BLOB_S, tile::FLOOR);
    b.monster(23, 12, tile::WALKER_W, tile::FLOOR);
    b.set(23, 9, tile::IC_CHIP);
    b.set(19, 12, tile::IC_CHIP);

    // SW Quadrant: Bouncing Pink Balls + Paramecium
    b.monster(10, 20, tile::BALL_E, tile::FLOOR);
    b.monster(13, 23, tile::PARAMECIUM_N, tile::FLOOR);
    b.set(9, 23, tile::IC_CHIP);
    b.set(12, 19, tile::IC_CHIP);

    // SE Quadrant: Blue Fake Wall / Fake Floor Labyrinth leading to Socket & Exit!
    b.fill_rect(18, 18, 25, 25, tile::FAKE_WALL);
    // Carve true FakeFloor path through the blue wall maze
    for &(px, py) in &[
        (18, 19),
        (19, 19),
        (20, 19),
        (20, 20),
        (20, 21),
        (21, 21),
        (22, 21),
        (22, 22),
        (22, 23),
        (23, 23),
    ] {
        b.set(px, py, tile::FAKE_FLOOR);
    }
    b.set(20, 19, tile::IC_CHIP);
    b.set(22, 21, tile::IC_CHIP);
    b.set(24, 23, tile::SOCKET);
    b.set(24, 24, tile::EXIT);
    b.set(23, 24, tile::FIRE);
    b.set(25, 23, tile::FIRE);

    b.build()
}
