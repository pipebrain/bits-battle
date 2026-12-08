//! Exact MSCC `CHIPS.DAT` / `.CCL` binary levelset parser & encoder (`magical/CHIPS.EXE/seg4.asm`).

pub const BOARD_SIZE: usize = 32;
pub const BOARD_CELLS: usize = BOARD_SIZE * BOARD_SIZE;

pub const MAGIC_MSCC: u32 = 0x0002_AAAC;
pub const MAGIC_MSCC_NOPW: u32 = 0x0102_AAAC;
pub const MAGIC_LYNX: u32 = 0x0003_AAAC;
pub const MAGIC_LYNX_NOPW: u32 = 0x0103_AAAC;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackRuleset {
    Ms,
    Lynx,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrapConnection {
    pub button_x: u16,
    pub button_y: u16,
    pub trap_x: u16,
    pub trap_y: u16,
    /// `Connection.flag` from `structs.asm`: `0` = trap closed (holds entity) unless button pressed;
    /// note we verify exact semantics against `logic.asm:PressTrapButton`/`EnterTrap`.
    pub flag: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CloneConnection {
    pub button_x: u16,
    pub button_y: u16,
    pub machine_x: u16,
    pub machine_y: u16,
}

#[derive(Debug, Clone)]
pub struct LevelData {
    pub number: u16,
    pub time_limit: u16,
    pub chips_required: u16,
    pub upper: [u8; BOARD_CELLS],
    pub lower: [u8; BOARD_CELLS],
    pub title: String,
    pub hint: String,
    pub password: String,
    pub traps: Vec<TrapConnection>,
    pub clones: Vec<CloneConnection>,
    pub initial_monsters: Vec<(u8, u8)>,
}

impl Default for LevelData {
    fn default() -> Self {
        Self {
            number: 1,
            time_limit: 0,
            chips_required: 0,
            upper: [0; BOARD_CELLS],
            lower: [0; BOARD_CELLS],
            title: String::new(),
            hint: String::new(),
            password: String::new(),
            traps: Vec::new(),
            clones: Vec::new(),
            initial_monsters: Vec::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct LevelSet {
    pub name: String,
    pub magic: u32,
    pub levels: Vec<LevelData>,
}

#[inline]
fn read_u16_le(bytes: &[u8], offset: &mut usize) -> Result<u16, String> {
    if *offset + 2 > bytes.len() {
        return Err(format!("Unexpected EOF reading u16 at offset {}", *offset));
    }
    let val = u16::from_le_bytes([bytes[*offset], bytes[*offset + 1]]);
    *offset += 2;
    Ok(val)
}

#[inline]
fn read_u32_le(bytes: &[u8], offset: &mut usize) -> Result<u32, String> {
    if *offset + 4 > bytes.len() {
        return Err(format!("Unexpected EOF reading u32 at offset {}", *offset));
    }
    let val = u32::from_le_bytes([
        bytes[*offset],
        bytes[*offset + 1],
        bytes[*offset + 2],
        bytes[*offset + 3],
    ]);
    *offset += 4;
    Ok(val)
}

/// `ExpandTilesRLE` from `seg4.asm:603`.
pub fn expand_tiles_rle(src: &[u8]) -> Result<[u8; BOARD_CELLS], String> {
    let mut dest = [0u8; BOARD_CELLS];
    let mut si = 0usize;
    let mut di = 0usize;
    while di < BOARD_CELLS && si < src.len() {
        let b = src[si];
        si += 1;
        if b == 0xFF {
            if si + 2 > src.len() {
                return Err("Truncated RLE 0xFF run in map layer".to_string());
            }
            let count = src[si] as usize;
            let tile = src[si + 1];
            si += 2;
            let end = (di + count).min(BOARD_CELLS);
            dest[di..end].fill(tile);
            di = end;
        } else {
            dest[di] = b;
            di += 1;
        }
    }
    Ok(dest)
}

/// RLE compressor producing standard `0xFF, count, tile` MSCC layer data.
pub fn compress_tiles_rle(layer: &[u8; BOARD_CELLS]) -> Vec<u8> {
    let mut out = Vec::with_capacity(256);
    let mut i = 0usize;
    while i < BOARD_CELLS {
        let tile = layer[i];
        let mut run = 1usize;
        while i + run < BOARD_CELLS && layer[i + run] == tile && run < 255 {
            run += 1;
        }
        if run >= 4 || tile == 0xFF {
            out.push(0xFF);
            out.push(run as u8);
            out.push(tile);
        } else {
            for _ in 0..run {
                out.push(tile);
            }
        }
        i += run;
    }
    out
}

fn decode_c_string(raw: &[u8], xor_mask: u8) -> String {
    let mut out = Vec::with_capacity(raw.len());
    for &b in raw {
        if b == 0 {
            break;
        }
        out.push(b ^ xor_mask);
    }
    out.into_iter().map(|c| c as char).collect()
}

impl LevelSet {
    /// Returns the ruleset indicated by the `.DAT` / `.CCL` magic header
    /// (`0x0002AAAC` / `0x0102AAAC` = MS, `0x0003AAAC` / `0x0103AAAC` = Atari Lynx).
    pub fn preferred_ruleset(&self) -> PackRuleset {
        if (self.magic & 0x00FF_FFFF) == 0x0003_AAAC {
            PackRuleset::Lynx
        } else {
            PackRuleset::Ms
        }
    }

    /// Parse a full `CHIPS.DAT` or `.CCL` file (`seg4.asm:ReadLevelData` + `DecodeLevelFields`).
    pub fn from_bytes(name: impl Into<String>, bytes: &[u8]) -> Result<Self, String> {
        let mut off = 0usize;
        let magic = read_u32_le(bytes, &mut off)?;
        if !matches!(
            magic,
            MAGIC_MSCC | MAGIC_MSCC_NOPW | MAGIC_LYNX | MAGIC_LYNX_NOPW
        ) {
            return Err(format!(
                "Invalid CHIPS.DAT / CCL signature 0x{magic:08X} (expected 0x0002AAAC MS or 0x0003AAAC Lynx)"
            ));
        }
        let num_levels = read_u16_le(bytes, &mut off)? as usize;
        let mut levels = Vec::with_capacity(num_levels.min(512));

        for idx in 0..num_levels {
            if off + 2 > bytes.len() {
                break;
            }
            let level_bytes_len = read_u16_le(bytes, &mut off)? as usize;
            if off + level_bytes_len > bytes.len() {
                return Err(format!(
                    "Level {} chunk size {} exceeds remaining file bytes",
                    idx + 1,
                    level_bytes_len
                ));
            }
            let chunk = &bytes[off..off + level_bytes_len];
            off += level_bytes_len;

            let level = Self::parse_level_chunk(chunk, (idx + 1) as u16)?;
            levels.push(level);
        }

        if levels.is_empty() {
            return Err("Level set contains 0 valid levels".to_string());
        }

        Ok(Self {
            name: name.into(),
            magic,
            levels,
        })
    }

    fn parse_level_chunk(chunk: &[u8], fallback_num: u16) -> Result<LevelData, String> {
        let mut p = 0usize;
        let number = read_u16_le(chunk, &mut p).unwrap_or(fallback_num);
        let mut time_limit = read_u16_le(chunk, &mut p)?;
        let mut chips_required = read_u16_le(chunk, &mut p)?;
        let map_detail = read_u16_le(chunk, &mut p)?;
        if map_detail != 0 && map_detail != 1 {
            return Err(format!("Unsupported map detail word {map_detail} in level {number}"));
        }

        let layer1_len = read_u16_le(chunk, &mut p)? as usize;
        if p + layer1_len > chunk.len() {
            return Err(format!("Level {number} upper layer truncated"));
        }
        let upper = expand_tiles_rle(&chunk[p..p + layer1_len])?;
        p += layer1_len;

        let layer2_len = read_u16_le(chunk, &mut p)? as usize;
        if p + layer2_len > chunk.len() {
            return Err(format!("Level {number} lower layer truncated"));
        }
        let lower = expand_tiles_rle(&chunk[p..p + layer2_len])?;
        p += layer2_len;

        let mut title = String::new();
        let mut hint = String::new();
        let mut password = String::new();
        let mut traps = Vec::new();
        let mut clones = Vec::new();
        let mut initial_monsters = Vec::new();

        if p + 2 <= chunk.len() {
            let fields_len = read_u16_le(chunk, &mut p)? as usize;
            let fields_end = (p + fields_len).min(chunk.len());
            while p + 2 <= fields_end {
                let field_type = chunk[p];
                let field_size = chunk[p + 1] as usize;
                p += 2;
                if p + field_size > fields_end {
                    break;
                }
                let fdata = &chunk[p..p + field_size];
                p += field_size;

                match field_type {
                    1 if fdata.len() >= 2 => {
                        time_limit = u16::from_le_bytes([fdata[0], fdata[1]]);
                    }
                    2 if fdata.len() >= 2 => {
                        chips_required = u16::from_le_bytes([fdata[0], fdata[1]]);
                    }
                    3 => {
                        title = decode_c_string(fdata, 0x00);
                    }
                    4 => {
                        let count = fdata.len() / 10;
                        traps.clear();
                        for i in 0..count {
                            let base = i * 10;
                            traps.push(TrapConnection {
                                button_x: u16::from_le_bytes([fdata[base], fdata[base + 1]]),
                                button_y: u16::from_le_bytes([fdata[base + 2], fdata[base + 3]]),
                                trap_x: u16::from_le_bytes([fdata[base + 4], fdata[base + 5]]),
                                trap_y: u16::from_le_bytes([fdata[base + 6], fdata[base + 7]]),
                                flag: u16::from_le_bytes([fdata[base + 8], fdata[base + 9]]),
                            });
                        }
                    }
                    5 => {
                        let count = fdata.len() / 8;
                        clones.clear();
                        for i in 0..count {
                            let base = i * 8;
                            clones.push(CloneConnection {
                                button_x: u16::from_le_bytes([fdata[base], fdata[base + 1]]),
                                button_y: u16::from_le_bytes([fdata[base + 2], fdata[base + 3]]),
                                machine_x: u16::from_le_bytes([fdata[base + 4], fdata[base + 5]]),
                                machine_y: u16::from_le_bytes([fdata[base + 6], fdata[base + 7]]),
                            });
                        }
                    }
                    6 => {
                        password = decode_c_string(fdata, 0x99);
                    }
                    7 => {
                        hint = decode_c_string(fdata, 0x00);
                    }
                    8 => {
                        password = decode_c_string(fdata, 0x00);
                    }
                    10 => {
                        let count = fdata.len() / 2;
                        initial_monsters.clear();
                        for i in 0..count {
                            initial_monsters.push((fdata[i * 2], fdata[i * 2 + 1]));
                        }
                    }
                    _ => {}
                }
            }
        }

        Ok(LevelData {
            number,
            time_limit,
            chips_required,
            upper,
            lower,
            title,
            hint,
            password,
            traps,
            clones,
            initial_monsters,
        })
    }

    /// Encode a `LevelSet` into a valid `.CCL` / `CHIPS.DAT` binary file, preserving its MS or Lynx magic signature.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        let magic = if matches!(
            self.magic,
            MAGIC_MSCC | MAGIC_MSCC_NOPW | MAGIC_LYNX | MAGIC_LYNX_NOPW
        ) {
            self.magic
        } else {
            MAGIC_MSCC
        };
        out.extend_from_slice(&magic.to_le_bytes());
        out.extend_from_slice(&(self.levels.len() as u16).to_le_bytes());

        for (i, lvl) in self.levels.iter().enumerate() {
            let mut chunk = Vec::new();
            let num = if lvl.number == 0 { (i + 1) as u16 } else { lvl.number };
            chunk.extend_from_slice(&num.to_le_bytes());
            chunk.extend_from_slice(&lvl.time_limit.to_le_bytes());
            chunk.extend_from_slice(&lvl.chips_required.to_le_bytes());
            chunk.extend_from_slice(&1u16.to_le_bytes());

            let rle_upper = compress_tiles_rle(&lvl.upper);
            chunk.extend_from_slice(&(rle_upper.len() as u16).to_le_bytes());
            chunk.extend_from_slice(&rle_upper);

            let rle_lower = compress_tiles_rle(&lvl.lower);
            chunk.extend_from_slice(&(rle_lower.len() as u16).to_le_bytes());
            chunk.extend_from_slice(&rle_lower);

            let mut fields = Vec::new();
            if !lvl.title.is_empty() {
                let mut bytes: Vec<u8> = lvl.title.bytes().take(63).collect();
                bytes.push(0);
                fields.push(3u8);
                fields.push(bytes.len() as u8);
                fields.extend_from_slice(&bytes);
            }
            if !lvl.traps.is_empty() {
                let count = lvl.traps.len().min(25);
                fields.push(4u8);
                fields.push((count * 10) as u8);
                for tr in lvl.traps.iter().take(count) {
                    fields.extend_from_slice(&tr.button_x.to_le_bytes());
                    fields.extend_from_slice(&tr.button_y.to_le_bytes());
                    fields.extend_from_slice(&tr.trap_x.to_le_bytes());
                    fields.extend_from_slice(&tr.trap_y.to_le_bytes());
                    fields.extend_from_slice(&tr.flag.to_le_bytes());
                }
            }
            if !lvl.clones.is_empty() {
                let count = lvl.clones.len().min(31);
                fields.push(5u8);
                fields.push((count * 8) as u8);
                for cl in lvl.clones.iter().take(count) {
                    fields.extend_from_slice(&cl.button_x.to_le_bytes());
                    fields.extend_from_slice(&cl.button_y.to_le_bytes());
                    fields.extend_from_slice(&cl.machine_x.to_le_bytes());
                    fields.extend_from_slice(&cl.machine_y.to_le_bytes());
                }
            }
            if !lvl.password.is_empty() {
                let mut bytes: Vec<u8> = lvl.password.bytes().take(9).map(|b| b ^ 0x99).collect();
                bytes.push(0);
                fields.push(6u8);
                fields.push(bytes.len() as u8);
                fields.extend_from_slice(&bytes);
            }
            if !lvl.hint.is_empty() {
                let mut bytes: Vec<u8> = lvl.hint.bytes().take(127).collect();
                bytes.push(0);
                fields.push(7u8);
                fields.push(bytes.len() as u8);
                fields.extend_from_slice(&bytes);
            }
            if !lvl.initial_monsters.is_empty() {
                let count = lvl.initial_monsters.len().min(127);
                fields.push(10u8);
                fields.push((count * 2) as u8);
                for &(mx, my) in lvl.initial_monsters.iter().take(count) {
                    fields.push(mx);
                    fields.push(my);
                }
            }

            chunk.extend_from_slice(&(fields.len() as u16).to_le_bytes());
            chunk.extend_from_slice(&fields);

            out.extend_from_slice(&(chunk.len() as u16).to_le_bytes());
            out.extend_from_slice(&chunk);
        }

        out
    }
}
