//! Clean-Room `.TWS` (Tile World Solution) Binary Format Decoder, Encoder, Live Gameplay Recorder,
//! Visual Replay Driver, and Headless Batch Solution Verifier.
//! Implemented strictly from Brian Raiter's public `.TWS` specification (`tworldff.html`).

use crate::dat_parser::LevelData;
use crate::mscc::{MsccGame, Ruleset};
use crate::tiles::{Autopsy, Dir};

/// Little-endian 32-bit `.TWS` magic signature (`35 33 9B 99`).
pub const TWS_MAGIC: u32 = 0x999B_3335;

/// Single encoded player input in a `.TWS` solution stream (`tworldff.html`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TwsMoveAction {
    /// Orthogonal move: `0 = North`, `1 = West`, `2 = South`, `3 = East`.
    Dir(Dir),
    /// Lynx diagonal / simultaneous two-key move:
    /// `4 = NW`, `5 = SW`, `6 = NE`, `7 = SE`.
    Diagonal(Dir, Dir),
    /// MS relative mouse target click (`16..=376`, `dx` and `dy` in `-9..=9`).
    MouseRel { dx: i32, dy: i32 },
}

impl TwsMoveAction {
    pub fn to_code(self) -> u16 {
        match self {
            TwsMoveAction::Dir(Dir::North) => 0,
            TwsMoveAction::Dir(Dir::West) => 1,
            TwsMoveAction::Dir(Dir::South) => 2,
            TwsMoveAction::Dir(Dir::East) => 3,
            TwsMoveAction::Diagonal(a, b) => {
                let n = a == Dir::North || b == Dir::North;
                let s = a == Dir::South || b == Dir::South;
                let w = a == Dir::West || b == Dir::West;
                match (n, s, w) {
                    (true, _, true) => 4,  // NW
                    (_, true, true) => 5,  // SW
                    (true, _, false) => 6, // NE
                    _ => 7,                // SE
                }
            }
            TwsMoveAction::MouseRel { dx, dy } => {
                let cx = dx.clamp(-9, 9) + 9;
                let cy = dy.clamp(-9, 9) + 9;
                (16 + cy * 19 + cx) as u16
            }
        }
    }

    pub fn from_code(code: u16) -> Result<Self, String> {
        match code {
            0 => Ok(TwsMoveAction::Dir(Dir::North)),
            1 => Ok(TwsMoveAction::Dir(Dir::West)),
            2 => Ok(TwsMoveAction::Dir(Dir::South)),
            3 => Ok(TwsMoveAction::Dir(Dir::East)),
            4 => Ok(TwsMoveAction::Diagonal(Dir::North, Dir::West)),
            5 => Ok(TwsMoveAction::Diagonal(Dir::South, Dir::West)),
            6 => Ok(TwsMoveAction::Diagonal(Dir::North, Dir::East)),
            7 => Ok(TwsMoveAction::Diagonal(Dir::South, Dir::East)),
            16..=376 => {
                let v = (code - 16) as i32;
                let dx = (v % 19) - 9;
                let dy = (v / 19) - 9;
                Ok(TwsMoveAction::MouseRel { dx, dy })
            }
            _ => Err(format!("Unsupported TWS direction code {code}")),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TwsTimedMove {
    /// Absolute `20 Hz` tick (`1/20` second) at which this input occurs.
    pub abs_tick: u32,
    pub action: TwsMoveAction,
}

#[derive(Debug, Clone)]
pub struct TwsSolution {
    pub level_number: u16,
    pub password: String,
    pub flags: u8,
    pub rnd_slide_dir: Dir,
    pub stepping: u8,
    pub prng_seed: u32,
    pub total_ticks: u32,
    pub moves: Vec<TwsTimedMove>,
}

#[derive(Debug, Clone)]
pub struct TwsSet {
    pub ruleset: Ruleset,
    pub recent_level: u16,
    pub set_name: Option<String>,
    pub solutions: Vec<TwsSolution>,
}

impl Default for TwsSet {
    fn default() -> Self {
        Self {
            ruleset: Ruleset::MsWin95,
            recent_level: 1,
            set_name: None,
            solutions: Vec::new(),
        }
    }
}

#[inline]
fn rd_u16(b: &[u8], off: usize) -> Result<u16, String> {
    if off + 2 > b.len() {
        return Err(format!("TWS EOF reading u16 at {off}"));
    }
    Ok(u16::from_le_bytes([b[off], b[off + 1]]))
}

#[inline]
fn rd_u32(b: &[u8], off: usize) -> Result<u32, String> {
    if off + 4 > b.len() {
        return Err(format!("TWS EOF reading u32 at {off}"));
    }
    Ok(u32::from_le_bytes([
        b[off],
        b[off + 1],
        b[off + 2],
        b[off + 3],
    ]))
}

/// Decode a raw `.TWS` packed move byte stream into absolute `20 Hz` timed moves.
pub fn decode_tws_moves(stream: &[u8]) -> Result<Vec<TwsTimedMove>, String> {
    let mut raw_deltas: Vec<(u32, TwsMoveAction)> = Vec::new();
    let mut i = 0usize;

    while i < stream.len() {
        let b0 = stream[i];
        match b0 & 0x03 {
            0 => {
                // Format 3: 1 byte packing 3 orthogonal moves, each with T = 3 (4 ticks)
                i += 1;
                let d1 = TwsMoveAction::from_code(((b0 >> 2) & 0x03) as u16)?;
                let d2 = TwsMoveAction::from_code(((b0 >> 4) & 0x03) as u16)?;
                let d3 = TwsMoveAction::from_code(((b0 >> 6) & 0x03) as u16)?;
                raw_deltas.push((3, d1));
                raw_deltas.push((3, d2));
                raw_deltas.push((3, d3));
            }
            1 => {
                // Format 1a: 1 byte `TTTDDD01`
                i += 1;
                let dir = ((b0 >> 2) & 0x07) as u16;
                let t = ((b0 >> 5) & 0x07) as u32;
                raw_deltas.push((t, TwsMoveAction::from_code(dir)?));
            }
            2 => {
                // Format 1b: 2 bytes `TTTTTTTT TTTDDD10`
                if i + 2 > stream.len() {
                    return Err("Truncated 2-byte Format 1b TWS move".to_string());
                }
                let val = u16::from_le_bytes([b0, stream[i + 1]]);
                i += 2;
                let dir = (val >> 2) & 0x07;
                let t = ((val >> 5) & 0x07FF) as u32;
                raw_deltas.push((t, TwsMoveAction::from_code(dir)?));
            }
            _ => {
                if (b0 & 0x10) == 0 {
                    // Format 2: 4 bytes `0000TTTT TTTTTTTT TTTTTTTT TTT0DD11`
                    if i + 4 > stream.len() {
                        return Err("Truncated 4-byte Format 2 TWS move".to_string());
                    }
                    let val = u32::from_le_bytes([b0, stream[i + 1], stream[i + 2], stream[i + 3]]);
                    i += 4;
                    let dir = ((val >> 2) & 0x03) as u16;
                    let t = (val >> 5) & 0x007F_FFFF;
                    raw_deltas.push((t, TwsMoveAction::from_code(dir)?));
                } else {
                    // Format 4: `2..=5` bytes (`N = (b0 >> 2) & 3`, size = `N + 2`)
                    // `000TTTTT TTTTTTTT TTTTTTTT TTDDDDDD DDD1NN11`
                    let n = ((b0 >> 2) & 0x03) as usize;
                    let size = n + 2;
                    if i + size > stream.len() {
                        return Err(format!("Truncated {size}-byte Format 4 TWS move"));
                    }
                    let mut val = 0u64;
                    for k in 0..size {
                        val |= (stream[i + k] as u64) << (k * 8);
                    }
                    i += size;
                    let dir = ((val >> 5) & 0x01FF) as u16;
                    let t_mask: u64 = match n {
                        0 => 0x03,
                        1 => 0x03FF,
                        2 => 0x0003_FFFF,
                        _ => 0x007F_FFFF,
                    };
                    let t = ((val >> 14) & t_mask) as u32;
                    raw_deltas.push((t, TwsMoveAction::from_code(dir)?));
                }
            }
        }
    }

    let mut moves = Vec::with_capacity(raw_deltas.len());
    let mut prev_abs = 0u32;
    for (idx, (t, action)) in raw_deltas.into_iter().enumerate() {
        let abs_tick = if idx == 0 {
            t
        } else {
            prev_abs.saturating_add(t).saturating_add(1)
        };
        prev_abs = abs_tick;
        moves.push(TwsTimedMove { abs_tick, action });
    }
    Ok(moves)
}

/// Encode absolute `20 Hz` timed moves into a compact standard `.TWS` byte stream.
pub fn encode_tws_moves(moves: &[TwsTimedMove]) -> Vec<u8> {
    let mut deltas: Vec<(u32, u16)> = Vec::with_capacity(moves.len());
    let mut prev_abs = 0u32;
    for (idx, m) in moves.iter().enumerate() {
        let t = if idx == 0 {
            m.abs_tick
        } else {
            m.abs_tick.saturating_sub(prev_abs + 1)
        };
        prev_abs = m.abs_tick;
        deltas.push((t.min(0x007F_FFFF), m.action.to_code()));
    }

    let mut out = Vec::with_capacity(deltas.len());
    let mut i = 0usize;
    while i < deltas.len() {
        // Format 3 check: 3 consecutive orthogonal moves each with T == 3 (4 ticks apart)
        if i + 3 <= deltas.len()
            && deltas[i].0 == 3
            && deltas[i + 1].0 == 3
            && deltas[i + 2].0 == 3
            && deltas[i].1 <= 3
            && deltas[i + 1].1 <= 3
            && deltas[i + 2].1 <= 3
        {
            let b = ((deltas[i].1 as u8) << 2)
                | ((deltas[i + 1].1 as u8) << 4)
                | ((deltas[i + 2].1 as u8) << 6);
            out.push(b);
            i += 3;
            continue;
        }

        let (t, code) = deltas[i];
        i += 1;

        if code <= 7 && t <= 7 {
            // Format 1a (1 byte)
            let b = 0x01 | ((code as u8) << 2) | ((t as u8) << 5);
            out.push(b);
        } else if code <= 7 && t <= 2047 {
            // Format 1b (2 bytes)
            let val: u16 = 0x02 | (code << 2) | ((t as u16) << 5);
            out.extend_from_slice(&val.to_le_bytes());
        } else if code <= 3 {
            // Format 2 (4 bytes)
            let val: u32 = 0x03 | ((code as u32) << 2) | (t << 5);
            out.extend_from_slice(&val.to_le_bytes());
        } else {
            // Format 4 (2..=5 bytes)
            let n: u64 = if t <= 0x03 {
                0
            } else if t <= 0x03FF {
                1
            } else if t <= 0x0003_FFFF {
                2
            } else {
                3
            };
            let size = (n as usize) + 2;
            let val: u64 = 0x03 | (n << 2) | 0x10 | ((code as u64) << 5) | ((t as u64) << 14);
            for k in 0..size {
                out.push(((val >> (k * 8)) & 0xFF) as u8);
            }
        }
    }
    out
}

impl TwsSet {
    /// Parse a binary `.TWS` solution file (`tworldff.html`).
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() < 8 {
            return Err("TWS buffer smaller than 8-byte header".to_string());
        }
        let sig = rd_u32(bytes, 0)?;
        if sig != TWS_MAGIC {
            return Err(format!(
                "Invalid .TWS signature 0x{sig:08X} (expected 0x999B3335)"
            ));
        }
        let ruleset_byte = bytes[4];
        let ruleset = match ruleset_byte {
            1 => Ruleset::AmigaLynx,
            2 => Ruleset::MsWin95,
            other => return Err(format!("Unsupported .TWS ruleset byte {other}")),
        };
        let recent_level = rd_u16(bytes, 5)?;
        let extra_hdr = bytes[7] as usize;
        let mut pos = 8 + extra_hdr;
        if pos > bytes.len() {
            return Err("TWS header extension exceeds file length".to_string());
        }

        let mut set_name = None;
        let mut solutions = Vec::new();
        let mut first_record = true;

        while pos + 4 <= bytes.len() {
            let rec_len = rd_u32(bytes, pos)?;
            pos += 4;
            if rec_len == 0 {
                continue;
            }
            if rec_len == 0xFFFF_FFFF {
                break;
            }
            let rlen = rec_len as usize;
            if pos + rlen > bytes.len() {
                return Err(format!("TWS record length {rlen} exceeds EOF at {pos}"));
            }
            let rec = &bytes[pos..pos + rlen];
            pos += rlen;

            if first_record && rlen >= 16 && rec[0..6] == [0, 0, 0, 0, 0, 0] {
                first_record = false;
                let raw_name = &rec[16..];
                let nul = raw_name
                    .iter()
                    .position(|&b| b == 0)
                    .unwrap_or(raw_name.len());
                let s = String::from_utf8_lossy(&raw_name[..nul]).trim().to_string();
                if !s.is_empty() {
                    set_name = Some(s);
                }
                continue;
            }
            first_record = false;

            if rlen == 6 {
                // Password-only record (no solution moves)
                continue;
            }
            if rlen < 16 {
                continue;
            }

            let level_number = rd_u16(rec, 0)?;
            let pw_end = rec[2..6]
                .iter()
                .position(|&b| b == 0)
                .map(|p| 2 + p)
                .unwrap_or(6);
            let password = String::from_utf8_lossy(&rec[2..pw_end]).trim().to_string();
            let flags = rec[6];
            let step_slide = rec[7];
            let rnd_slide_dir = Dir::from_low_bits(step_slide & 0x03);
            let stepping = (step_slide >> 3) & 0x07;
            let prng_seed = rd_u32(rec, 8)?;
            let total_ticks = rd_u32(rec, 12)?;
            let moves = decode_tws_moves(&rec[16..])?;

            if !moves.is_empty() || total_ticks > 0 {
                solutions.push(TwsSolution {
                    level_number,
                    password,
                    flags,
                    rnd_slide_dir,
                    stepping,
                    prng_seed,
                    total_ticks,
                    moves,
                });
            }
        }

        Ok(TwsSet {
            ruleset,
            recent_level,
            set_name,
            solutions,
        })
    }

    /// Serialize this `TwsSet` into a standard binary `.TWS` file.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(256);
        out.extend_from_slice(&TWS_MAGIC.to_le_bytes());
        let ruleset_byte = match self.ruleset {
            Ruleset::AmigaLynx => 1u8,
            Ruleset::MsWin95 => 2u8,
        };
        out.push(ruleset_byte);
        out.extend_from_slice(&self.recent_level.to_le_bytes());
        out.push(0u8); // extra header bytes

        if let Some(name) = &self.set_name
            && !name.is_empty()
        {
            let name_bytes = name.as_bytes();
            let rec_len = (16 + name_bytes.len() + 1) as u32;
            out.extend_from_slice(&rec_len.to_le_bytes());
            out.extend_from_slice(&[0u8; 16]);
            out.extend_from_slice(name_bytes);
            out.push(0u8);
        }

        for sol in &self.solutions {
            let move_bytes = encode_tws_moves(&sol.moves);
            let rec_len = (16 + move_bytes.len()) as u32;
            out.extend_from_slice(&rec_len.to_le_bytes());
            out.extend_from_slice(&sol.level_number.to_le_bytes());

            let mut pw_buf = [0u8; 4];
            for (i, b) in sol.password.as_bytes().iter().take(4).enumerate() {
                pw_buf[i] = *b;
            }
            out.extend_from_slice(&pw_buf);
            out.push(sol.flags);

            let slide_bits = match sol.rnd_slide_dir {
                Dir::North => 0u8,
                Dir::West => 1u8,
                Dir::South => 2u8,
                Dir::East => 3u8,
            };
            let step_slide = ((sol.stepping & 0x07) << 3) | slide_bits;
            out.push(step_slide);
            out.extend_from_slice(&sol.prng_seed.to_le_bytes());
            out.extend_from_slice(&sol.total_ticks.to_le_bytes());
            out.extend_from_slice(&move_bytes);
        }

        out
    }

    pub fn find_for_level(&self, lvl: &LevelData) -> Option<&TwsSolution> {
        if !lvl.password.is_empty()
            && let Some(s) = self.solutions.iter().find(|s| {
                s.level_number == lvl.number
                    && (s.password.is_empty()
                        || s.password.eq_ignore_ascii_case(&lvl.password))
            })
        {
            return Some(s);
        }
        self.solutions.iter().find(|s| s.level_number == lvl.number)
    }

    /// Insert or replace a level solution if it is new or achieves an equal/faster tick time.
    pub fn upsert_solution(&mut self, sol: TwsSolution) -> bool {
        self.recent_level = sol.level_number;
        if let Some(existing) = self
            .solutions
            .iter_mut()
            .find(|s| s.level_number == sol.level_number)
        {
            if sol.total_ticks <= existing.total_ticks || existing.moves.is_empty() {
                *existing = sol;
                return true;
            }
            false
        } else {
            self.solutions.push(sol);
            self.solutions.sort_by_key(|s| s.level_number);
            true
        }
    }
}

/// Live gameplay `.TWS` recorder attached to `MsccGame`.
#[derive(Debug, Clone)]
pub struct TwsRecorder {
    pub level_number: u16,
    pub password: String,
    pub prng_seed: u32,
    pub stepping: u8,
    pub rnd_slide_dir: Dir,
    pub moves: Vec<TwsTimedMove>,
    pub finalized: bool,
}

impl TwsRecorder {
    pub fn new_for_game(game: &MsccGame) -> Self {
        Self {
            level_number: game.level_number,
            password: game.level_password.clone(),
            prng_seed: game.level_initial_rng_seed,
            stepping: game.level_initial_stepping,
            rnd_slide_dir: game.level_initial_rnd_slide_dir,
            moves: Vec::with_capacity(128),
            finalized: false,
        }
    }

    pub fn record(&mut self, abs_tick: u32, action: TwsMoveAction) {
        if self.finalized {
            return;
        }
        // Coalesce duplicate action on the exact same 20Hz subtick
        if let Some(last) = self.moves.last_mut()
            && last.abs_tick == abs_tick
        {
            last.action = action;
            return;
        }
        self.moves.push(TwsTimedMove { abs_tick, action });
    }

    pub fn finalize(&mut self, total_ticks: u32) -> TwsSolution {
        self.finalized = true;
        TwsSolution {
            level_number: self.level_number,
            password: self.password.clone(),
            flags: 0,
            rnd_slide_dir: self.rnd_slide_dir,
            stepping: self.stepping,
            prng_seed: self.prng_seed,
            total_ticks,
            moves: self.moves.clone(),
        }
    }
}

/// Active visual `.TWS` replay controller for watching solutions in 3D, Win95 1:1, or Amiga Smooth.
#[derive(Debug, Clone)]
pub struct TwsReplayPlayer {
    pub solution: TwsSolution,
    pub cursor: usize,
    pub speed_multiplier: f32,
    pub active: bool,
}

impl TwsReplayPlayer {
    pub fn start(game: &mut MsccGame, level: &LevelData, sol: TwsSolution) -> Self {
        game.load_level(level);
        game.apply_tws_start_state(sol.prng_seed, sol.stepping, sol.rnd_slide_dir);
        game.level_placard_visible = false;
        game.has_started_moving = true;

        let mut player = Self {
            solution: sol,
            cursor: 0,
            speed_multiplier: 1.0,
            active: true,
        };
        // Dispatch any tick-0 initial move immediately before subtick 1
        player.dispatch_moves_for_current_tick(game);
        player
    }

    pub fn dispatch_moves_for_current_tick(&mut self, game: &mut MsccGame) {
        if !self.active || game.autopsy != Autopsy::Alive {
            self.active = false;
            return;
        }
        while self.cursor < self.solution.moves.len()
            && self.solution.moves[self.cursor].abs_tick <= game.tws_tick
        {
            let mv = self.solution.moves[self.cursor];
            self.cursor += 1;
            apply_tws_action(game, mv.action);
        }
        if self.cursor >= self.solution.moves.len()
            && game.tws_tick > self.solution.total_ticks.saturating_add(40)
        {
            self.active = false;
        }
    }
}

pub fn apply_tws_action(game: &mut MsccGame, action: TwsMoveAction) {
    match action {
        TwsMoveAction::Dir(d) => {
            game.input_direction(d);
        }
        TwsMoveAction::Diagonal(d1, d2) => {
            game.input_diagonal(d1, d2);
        }
        TwsMoveAction::MouseRel { dx, dy } => {
            let tx = (game.chip_x + dx).clamp(0, 31);
            let ty = (game.chip_y + dy).clamp(0, 31);
            game.input_target_tile(tx, ty);
        }
    }
}

/// Headlessly simulate a `TwsSolution` against `level` under `ruleset`, returning `Ok(win_ticks)`
/// if `Autopsy::LevelComplete` is reached or `Err(autopsy)` otherwise.
pub fn verify_solution_headless(
    level: &LevelData,
    ruleset: Ruleset,
    sol: &TwsSolution,
) -> Result<u32, Autopsy> {
    let mut game = MsccGame::new(1);
    game.ruleset = ruleset;
    let mut player = TwsReplayPlayer::start(&mut game, level, sol.clone());
    let max_ticks = sol.total_ticks.saturating_add(60).clamp(40, 200_000);

    while game.autopsy == Autopsy::Alive && game.tws_tick < max_ticks {
        game.step_20hz_subtick();
        if game.autopsy == Autopsy::Alive {
            player.dispatch_moves_for_current_tick(&mut game);
        }
    }

    if game.autopsy == Autopsy::LevelComplete {
        Ok(game.tws_tick)
    } else {
        Err(game.autopsy)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dat_parser::BOARD_SIZE;
    use crate::tiles::tile;

    #[test]
    fn test_tworldff_spec_delta_ticks_and_all_four_move_formats() {
        // Exact example from Brian Raiter's tworldff.html:
        // "0:N, 3:W, 9:S. This would translate to a move north at tick 0, a move west at tick 4, and a move south at tick 14."
        let spec_moves = vec![
            TwsTimedMove {
                abs_tick: 0,
                action: TwsMoveAction::Dir(Dir::North),
            },
            TwsTimedMove {
                abs_tick: 4,
                action: TwsMoveAction::Dir(Dir::West),
            },
            TwsTimedMove {
                abs_tick: 14,
                action: TwsMoveAction::Dir(Dir::South),
            },
            // Format 3 run: 3 orthogonal moves 4 ticks apart (T=3 each)
            TwsTimedMove {
                abs_tick: 18,
                action: TwsMoveAction::Dir(Dir::East),
            },
            TwsTimedMove {
                abs_tick: 22,
                action: TwsMoveAction::Dir(Dir::North),
            },
            TwsTimedMove {
                abs_tick: 26,
                action: TwsMoveAction::Dir(Dir::East),
            },
            // Format 1b (2-byte) + Lynx Diagonal SE
            TwsTimedMove {
                abs_tick: 300,
                action: TwsMoveAction::Diagonal(Dir::South, Dir::East),
            },
            // Format 2 (4-byte large wait > 2047)
            TwsTimedMove {
                abs_tick: 5000,
                action: TwsMoveAction::Dir(Dir::West),
            },
            // Format 4 (relative mouse move (-4, +6))
            TwsTimedMove {
                abs_tick: 5020,
                action: TwsMoveAction::MouseRel { dx: -4, dy: 6 },
            },
        ];

        let mut set = TwsSet {
            ruleset: Ruleset::AmigaLynx,
            recent_level: 7,
            set_name: Some("showcase.ccl".to_string()),
            solutions: vec![TwsSolution {
                level_number: 7,
                password: "SPARK".to_string(),
                flags: 0,
                rnd_slide_dir: Dir::East,
                stepping: 3,
                prng_seed: 0x1234_5678,
                total_ticks: 5030,
                moves: spec_moves.clone(),
            }],
        };

        let bytes = set.to_bytes();
        assert_eq!(&bytes[0..4], &[0x35, 0x33, 0x9B, 0x99]);

        let decoded = TwsSet::from_bytes(&bytes).expect("decode TWS");
        assert_eq!(decoded.ruleset, Ruleset::AmigaLynx);
        assert_eq!(decoded.recent_level, 7);
        assert_eq!(decoded.set_name.as_deref(), Some("showcase.ccl"));
        assert_eq!(decoded.solutions.len(), 1);
        let sol = &decoded.solutions[0];
        assert_eq!(sol.level_number, 7);
        assert_eq!(sol.password, "SPAR"); // 4-char TWS password field
        assert_eq!(sol.rnd_slide_dir, Dir::East);
        assert_eq!(sol.stepping, 3);
        assert_eq!(sol.prng_seed, 0x1234_5678);
        assert_eq!(sol.moves, spec_moves);

        // Verify upsert keeps faster solution
        let mut slower = sol.clone();
        slower.total_ticks = 6000;
        assert!(!set.upsert_solution(slower));
    }

    #[test]
    fn test_live_record_encode_and_headless_verify_ms_and_lynx() {
        let mut lvl = LevelData::default();
        lvl.number = 1;
        lvl.password = "TEST".to_string();
        lvl.chips_required = 1;
        lvl.upper[5 * BOARD_SIZE + 2] = tile::CHIP_E;
        lvl.upper[5 * BOARD_SIZE + 3] = tile::IC_CHIP;
        lvl.upper[5 * BOARD_SIZE + 4] = tile::SOCKET;
        lvl.upper[5 * BOARD_SIZE + 5] = tile::EXIT;

        for ruleset in [Ruleset::MsWin95, Ruleset::AmigaLynx] {
            let mut game = MsccGame::new(99);
            game.ruleset = ruleset;
            game.load_level(&lvl);
            let mut rec = TwsRecorder::new_for_game(&game);

            // Step 1 at tick 0 -> (3,5) collects IC Chip
            rec.record(game.tws_tick, TwsMoveAction::Dir(Dir::East));
            game.input_direction(Dir::East);
            for _ in 0..4 {
                game.step_20hz_subtick();
            }

            // Step 2 at tick 4 -> (4,5) opens Socket
            rec.record(game.tws_tick, TwsMoveAction::Dir(Dir::East));
            game.input_direction(Dir::East);
            for _ in 0..4 {
                game.step_20hz_subtick();
            }

            // Step 3 at tick 8 -> (5,5) reaches Exit!
            rec.record(game.tws_tick, TwsMoveAction::Dir(Dir::East));
            game.input_direction(Dir::East);
            assert_eq!(game.autopsy, Autopsy::LevelComplete);

            let sol = rec.finalize(game.tws_tick);
            let mut tws = TwsSet {
                ruleset,
                recent_level: 1,
                set_name: Some("unit.ccl".to_string()),
                solutions: vec![sol],
            };
            let raw = tws.to_bytes();
            let parsed = TwsSet::from_bytes(&raw).expect("roundtrip TWS");
            let verified_ticks = verify_solution_headless(&lvl, parsed.ruleset, &parsed.solutions[0])
                .expect("headless replay must win level");
            assert_eq!(verified_ticks, 8);
            tws.solutions.clear();
        }
    }
}
