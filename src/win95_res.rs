//! Win16 `NE` (`CHIPS.EXE`) Resource Extractor, `BI_RGB` + `BI_RLE4` Windows DIB/BMP Decoder,
//! Clean-Room Win95 32x32 16-Color VGA Pixel Atlas, and Clean-Room Amiga 32x32 OCS/ECS Pixel Atlas.

use crate::assets::{GeneratedAtlas, NUM_LAYERS, TEX_SIZE};
use crate::tiles::{Dir, MonsterKind, monster_kind, tile};

const LAYER_BYTES: usize = TEX_SIZE * TEX_SIZE * 4;

// Animated & transparent extra layers for Amiga Smooth mode (0x70..=0x7F)
pub const LAYER_AMIGA_BLOCK_TRANS: u8 = 0x70;
pub const LAYER_AMIGA_SWIM_N: u8 = 0x72;
pub const LAYER_AMIGA_SWIM_W: u8 = 0x73;
pub const LAYER_AMIGA_SWIM_S: u8 = 0x74;
pub const LAYER_AMIGA_SWIM_E: u8 = 0x75;
pub const LAYER_AMIGA_WATER_F1: u8 = 0x76;
pub const LAYER_AMIGA_WATER_F2: u8 = 0x77;
pub const LAYER_AMIGA_WATER_F3: u8 = 0x78;
pub const LAYER_AMIGA_FIRE_F1: u8 = 0x79;
pub const LAYER_AMIGA_FIRE_F2: u8 = 0x7A;
pub const LAYER_AMIGA_FIRE_F3: u8 = 0x7B;
pub const LAYER_AMIGA_EXIT_F1: u8 = 0x7C;
pub const LAYER_AMIGA_TELE_F1: u8 = 0x7D;

pub struct DecodedDib {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

pub struct ExtractedWin95Pack {
    pub atlas: GeneratedAtlas,
    /// Optional `#200` LED digits sheet (`17 x 552` RGBA, 24 stacked `17x23` digits: 0..12 yellow-green, 12..24 red)
    pub digits_rgba: Option<(u32, u32, Vec<u8>)>,
    /// Optional `INFOWND` sidebar background (`154 x 300` RGBA)
    pub infownd_rgba: Option<(u32, u32, Vec<u8>)>,
}

#[inline]
fn rd_u16(b: &[u8], off: usize) -> Result<u16, String> {
    if off + 2 > b.len() {
        return Err(format!("EOF reading u16 at {off}"));
    }
    Ok(u16::from_le_bytes([b[off], b[off + 1]]))
}

#[inline]
fn rd_u32(b: &[u8], off: usize) -> Result<u32, String> {
    if off + 4 > b.len() {
        return Err(format!("EOF reading u32 at {off}"));
    }
    Ok(u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]]))
}

#[inline]
fn rd_i32(b: &[u8], off: usize) -> Result<i32, String> {
    Ok(rd_u32(b, off)? as i32)
}

/// Decode either a standalone `.BMP` file (`"BM"` prefix) or a raw Win16 `RT_BITMAP` DIB (`biSize = 40`).
/// Supports `1bpp`, `4bpp` (`BI_RGB` & `BI_RLE4`), `8bpp`, and `24/32bpp`.
pub fn decode_bmp_or_dib(bytes: &[u8]) -> Result<DecodedDib, String> {
    if bytes.len() < 40 {
        return Err("BMP/DIB buffer too small".to_string());
    }
    let (dib_off, explicit_bits_off) = if &bytes[0..2] == b"BM" && bytes.len() >= 54 {
        let bf_off = rd_u32(bytes, 10)? as usize;
        (14usize, Some(bf_off))
    } else {
        (0usize, None)
    };

    let dib = &bytes[dib_off..];
    let bi_size = rd_u32(dib, 0)? as usize;
    if bi_size < 40 || dib.len() < bi_size {
        return Err(format!("Unsupported DIB header size {bi_size}"));
    }
    let width = rd_i32(dib, 4)?;
    let raw_height = rd_i32(dib, 8)?;
    let bpp = rd_u16(dib, 14)?;
    let compression = rd_u32(dib, 16)?;
    let clr_used = rd_u32(dib, 32)? as usize;

    if width <= 0 || raw_height == 0 || width > 4096 || raw_height.unsigned_abs() > 4096 {
        return Err(format!("Invalid DIB dimensions {width}x{raw_height}"));
    }
    let w = width as usize;
    let h = raw_height.unsigned_abs() as usize;
    let top_down = raw_height < 0;

    let palette_entries = match bpp {
        1 => if clr_used > 0 { clr_used } else { 2 },
        4 => if clr_used > 0 { clr_used } else { 16 },
        8 => if clr_used > 0 { clr_used } else { 256 },
        24 | 32 => 0,
        _ => return Err(format!("Unsupported DIB bit depth {bpp}")),
    };

    let pal_off = bi_size;
    if pal_off + palette_entries * 4 > dib.len() {
        return Err("DIB palette truncated".to_string());
    }
    let mut palette = [[0u8; 4]; 256];
    for i in 0..palette_entries.min(256) {
        let p = pal_off + i * 4;
        // Windows RGBQUAD is (Blue, Green, Red, Reserved)
        palette[i] = [dib[p + 2], dib[p + 1], dib[p], 255];
    }

    let bits_off_in_dib = match explicit_bits_off {
        Some(bf_off) if bf_off >= dib_off => bf_off - dib_off,
        _ => pal_off + palette_entries * 4,
    };
    if bits_off_in_dib > dib.len() {
        return Err("DIB pixel offset out of range".to_string());
    }
    let bits = &dib[bits_off_in_dib..];

    let mut rgba = vec![0u8; w * h * 4];
    let mut set_px = |x: usize, row_from_bottom: usize, col: [u8; 4]| {
        if x < w && row_from_bottom < h {
            let y = if top_down { row_from_bottom } else { h - 1 - row_from_bottom };
            let idx = (y * w + x) * 4;
            rgba[idx..idx + 4].copy_from_slice(&col);
        }
    };

    match (bpp, compression) {
        (4, 2) => {
            // BI_RLE4 (used by OBJ32_4.BMP, INFOWND.BMP, CHIPEND.BMP in CHIPS.EXE!)
            let mut si = 0usize;
            let mut x = 0usize;
            let mut y = 0usize;
            while si + 2 <= bits.len() && y < h {
                let b0 = bits[si];
                let b1 = bits[si + 1];
                si += 2;
                if b0 > 0 {
                    let hi = ((b1 >> 4) & 0x0F) as usize;
                    let lo = (b1 & 0x0F) as usize;
                    for k in 0..(b0 as usize) {
                        let c = if k & 1 == 0 { palette[hi] } else { palette[lo] };
                        set_px(x, y, c);
                        x += 1;
                    }
                } else {
                    match b1 {
                        0 => {
                            x = 0;
                            y += 1;
                        }
                        1 => break,
                        2 => {
                            if si + 2 > bits.len() {
                                break;
                            }
                            x += bits[si] as usize;
                            y += bits[si + 1] as usize;
                            si += 2;
                        }
                        n => {
                            let count = n as usize;
                            let byte_len = count.div_ceil(2);
                            let padded = (byte_len + 1) & !1;
                            if si + byte_len > bits.len() {
                                break;
                            }
                            for k in 0..count {
                                let byte = bits[si + k / 2];
                                let nib = if k & 1 == 0 {
                                    (byte >> 4) & 0x0F
                                } else {
                                    byte & 0x0F
                                } as usize;
                                set_px(x, y, palette[nib]);
                                x += 1;
                            }
                            si = (si + padded).min(bits.len());
                        }
                    }
                }
            }
        }
        (1, 0) => {
            let stride = (w + 31) / 32 * 4;
            for y in 0..h {
                let row_off = y * stride;
                if row_off >= bits.len() {
                    break;
                }
                for x in 0..w {
                    let b_idx = row_off + (x >> 3);
                    if b_idx < bits.len() {
                        let bit = (bits[b_idx] >> (7 - (x & 7))) & 1;
                        set_px(x, y, palette[bit as usize]);
                    }
                }
            }
        }
        (4, 0) => {
            let stride = (w * 4 + 31) / 32 * 4;
            for y in 0..h {
                let row_off = y * stride;
                if row_off >= bits.len() {
                    break;
                }
                for x in 0..w {
                    let b_idx = row_off + (x >> 1);
                    if b_idx < bits.len() {
                        let nib = if x & 1 == 0 {
                            (bits[b_idx] >> 4) & 0x0F
                        } else {
                            bits[b_idx] & 0x0F
                        } as usize;
                        set_px(x, y, palette[nib]);
                    }
                }
            }
        }
        (8, 0) => {
            let stride = (w + 3) & !3;
            for y in 0..h {
                let row_off = y * stride;
                for x in 0..w {
                    if row_off + x < bits.len() {
                        set_px(x, y, palette[bits[row_off + x] as usize]);
                    }
                }
            }
        }
        (24, 0) => {
            let stride = (w * 3 + 3) & !3;
            for y in 0..h {
                let row_off = y * stride;
                for x in 0..w {
                    let p = row_off + x * 3;
                    if p + 3 <= bits.len() {
                        set_px(x, y, [bits[p + 2], bits[p + 1], bits[p], 255]);
                    }
                }
            }
        }
        (32, 0) => {
            let stride = w * 4;
            for y in 0..h {
                let row_off = y * stride;
                for x in 0..w {
                    let p = row_off + x * 4;
                    if p + 4 <= bits.len() {
                        set_px(x, y, [bits[p + 2], bits[p + 1], bits[p], 255]);
                    }
                }
            }
        }
        _ => {
            return Err(format!(
                "Unsupported DIB bpp={bpp} compression={compression}"
            ));
        }
    }

    Ok(DecodedDib {
        width: w as u32,
        height: h as u32,
        rgba,
    })
}

/// Parse a Win16 New Executable (`CHIPS.EXE`) `RT_BITMAP` resource table (`chips.asm:58-184`)
/// OR a standalone `OBJ32_4.BMP` tilesheet file!
pub fn extract_win95_resources(bytes: &[u8]) -> Result<ExtractedWin95Pack, String> {
    if bytes.len() < 64 {
        return Err("File too small to be CHIPS.EXE or OBJ32_4.BMP".to_string());
    }

    // Case 1: Standalone OBJ32_4.BMP
    if &bytes[0..2] == b"BM" {
        let dib = decode_bmp_or_dib(bytes)?;
        let atlas = build_atlas_from_obj32_sheet(&dib)?;
        return Ok(ExtractedWin95Pack {
            atlas,
            digits_rgba: None,
            infownd_rgba: None,
        });
    }

    // Case 2: 16-bit Win16 `MZ` -> `NE` executable (`CHIPS.EXE`)
    if &bytes[0..2] != b"MZ" {
        return Err("Unrecognized file header (expected Win16 MZ/NE CHIPS.EXE or BM .BMP)".to_string());
    }
    let ne_off = rd_u32(bytes, 0x3C)? as usize;
    if ne_off + 0x40 > bytes.len() || &bytes[ne_off..ne_off + 2] != b"NE" {
        return Err("Executable does not contain a Win16 NE header".to_string());
    }

    let rtab_rel = rd_u16(bytes, ne_off + 0x24)? as usize;
    let rtab = ne_off + rtab_rel;
    if rtab + 4 > bytes.len() {
        return Err("NE resource table out of bounds".to_string());
    }

    let align_shift = rd_u16(bytes, rtab)? as usize;
    let mut pos = rtab + 2;

    let mut obj32_4: Option<DecodedDib> = None;
    let mut obj32_4e: Option<DecodedDib> = None;
    let mut digits_200: Option<(u32, u32, Vec<u8>)> = None;
    let mut infownd: Option<(u32, u32, Vec<u8>)> = None;

    while pos + 2 <= bytes.len() {
        let type_id = rd_u16(bytes, pos)?;
        if type_id == 0 {
            break;
        }
        if pos + 8 > bytes.len() {
            break;
        }
        let count = rd_u16(bytes, pos + 2)? as usize;
        pos += 8;

        for _ in 0..count {
            if pos + 12 > bytes.len() {
                break;
            }
            let off_sec = rd_u16(bytes, pos)? as usize;
            let len_sec = rd_u16(bytes, pos + 2)? as usize;
            let res_id = rd_u16(bytes, pos + 6)?;
            pos += 12;

            if type_id == 0x8002 {
                // RT_BITMAP
                let byte_off = off_sec << align_shift;
                let byte_len = len_sec << align_shift;
                if byte_off >= bytes.len() {
                    continue;
                }
                let end = (byte_off + byte_len).min(bytes.len());
                let slice = &bytes[byte_off..end];

                if (res_id & 0x8000) != 0 {
                    let int_id = res_id & 0x7FFF;
                    if int_id == 200
                        && let Ok(d) = decode_bmp_or_dib(slice)
                    {
                        digits_200 = Some((d.width, d.height, d.rgba));
                    }
                } else {
                    let name_off = rtab + res_id as usize;
                    if name_off < bytes.len() {
                        let nlen = bytes[name_off] as usize;
                        if name_off + 1 + nlen <= bytes.len() {
                            let name = String::from_utf8_lossy(
                                &bytes[name_off + 1..name_off + 1 + nlen],
                            )
                            .to_ascii_uppercase();
                            match name.as_str() {
                                "OBJ32_4" => {
                                    if let Ok(d) = decode_bmp_or_dib(slice) {
                                        obj32_4 = Some(d);
                                    }
                                }
                                "OBJ32_4E" => {
                                    if let Ok(d) = decode_bmp_or_dib(slice) {
                                        obj32_4e = Some(d);
                                    }
                                }
                                "INFOWND" => {
                                    if let Ok(d) = decode_bmp_or_dib(slice) {
                                        infownd = Some((d.width, d.height, d.rgba));
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                }
            }
        }
    }

    let sheet = obj32_4
        .or(obj32_4e)
        .ok_or_else(|| "OBJ32_4 bitmap resource not found inside CHIPS.EXE".to_string())?;
    let atlas = build_atlas_from_obj32_sheet(&sheet)?;

    Ok(ExtractedWin95Pack {
        atlas,
        digits_rgba: digits_200,
        infownd_rgba: infownd,
    })
}

/// Convert decoded `416x512` `OBJ32_4` (`13 cols x 16 rows` of `32x32` tiles) into a 128-layer
/// `128x128` `GeneratedAtlas` using exact `seg2.asm:DrawTile` (`SRCPAINT` mask + `SRCAND` fg) rules!
pub fn build_atlas_from_obj32_sheet(sheet: &DecodedDib) -> Result<GeneratedAtlas, String> {
    if sheet.width < 416 || sheet.height < 512 {
        return Err(format!(
            "Tilesheet dimensions {}x{} smaller than expected 416x512 OBJ32_4",
            sheet.width, sheet.height
        ));
    }
    let sw = sheet.width as usize;
    let mut albedo = vec![0u8; NUM_LAYERS * LAYER_BYTES];
    let mut material = vec![0u8; NUM_LAYERS * LAYER_BYTES];

    // Neutral flat normal (128, 128), matte roughness (200), zero emissive (0)
    for px in material.chunks_exact_mut(4) {
        px.copy_from_slice(&[128, 128, 200, 0]);
    }

    let sample_sheet = |cell_id: u8, tx: usize, ty: usize| -> [u8; 4] {
        let col = (cell_id >> 4) as usize;
        let row = (cell_id & 0x0F) as usize;
        let sx = col * 32 + tx;
        let sy = row * 32 + ty;
        let idx = (sy * sw + sx) * 4;
        [
            sheet.rgba[idx],
            sheet.rgba[idx + 1],
            sheet.rgba[idx + 2],
            255,
        ]
    };

    for id in 0..=0x6Fu8 {
        let base = (id as usize) * LAYER_BYTES;
        let is_trans = (tile::FIRST_TRANSPARENT..=tile::LAST_TRANSPARENT).contains(&id);

        for ty in 0..32usize {
            for tx in 0..32usize {
                let rgba = if is_trans {
                    // Exact `seg2.asm:160-191`:
                    // `id + 0x60` = white opaque silhouette on black background
                    // `id + 0x30` = colored sprite on white background
                    let mask = sample_sheet(id + 0x60, tx, ty);
                    let fg = sample_sheet(id + 0x30, tx, ty);
                    let opaque =
                        (mask[0] as u16 + mask[1] as u16 + mask[2] as u16) > 128;
                    if opaque {
                        [fg[0], fg[1], fg[2], 255]
                    } else {
                        [0, 0, 0, 0]
                    }
                } else {
                    sample_sheet(id, tx, ty)
                };

                // 4x4 nearest-neighbor integer upscale into 128x128 layer
                for oy in 0..4usize {
                    for ox in 0..4usize {
                        let dx = tx * 4 + ox;
                        let dy = ty * 4 + oy;
                        let dst = base + (dy * TEX_SIZE + dx) * 4;
                        albedo[dst..dst + 4].copy_from_slice(&rgba);
                    }
                }
            }
        }
    }

    Ok(GeneratedAtlas {
        width: TEX_SIZE as u32,
        height: TEX_SIZE as u32,
        layers: NUM_LAYERS as u32,
        albedo,
        material,
    })
}

// ============================================================================
// Clean-Room 32x32 Pixel Art Generators (Win95 16-Color VGA & Amiga 32-Color OCS)
// ============================================================================

#[derive(Clone, Copy, PartialEq, Eq)]
enum RetroStyle {
    Win95Vga,
    AmigaOcs,
}

type Canvas32 = [[u8; 4]; 32 * 32];

#[inline]
fn put32(c: &mut Canvas32, x: i32, y: i32, col: [u8; 4]) {
    if (0..32).contains(&x) && (0..32).contains(&y) {
        c[(y as usize) * 32 + (x as usize)] = col;
    }
}

fn rect32(c: &mut Canvas32, x0: i32, y0: i32, x1: i32, y1: i32, col: [u8; 4]) {
    for y in y0..=y1 {
        for x in x0..=x1 {
            put32(c, x, y, col);
        }
    }
}

fn bevel32(
    c: &mut Canvas32,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    fill: [u8; 4],
    hi: [u8; 4],
    lo: [u8; 4],
    thick: i32,
) {
    rect32(c, x0, y0, x1, y1, fill);
    for t in 0..thick {
        for x in (x0 + t)..=(x1 - t) {
            put32(c, x, y0 + t, hi);
            put32(c, x, y1 - t, lo);
        }
        for y in (y0 + t)..=(y1 - t) {
            put32(c, x0 + t, y, hi);
            put32(c, x1 - t, y, lo);
        }
    }
}

fn circle32(c: &mut Canvas32, cx: i32, cy: i32, r: i32, col: [u8; 4]) {
    for y in (cy - r)..=(cy + r) {
        for x in (cx - r)..=(cx + r) {
            let dx = x - cx;
            let dy = y - cy;
            if dx * dx + dy * dy <= r * r {
                put32(c, x, y, col);
            }
        }
    }
}

fn rotate_pt32(x: i32, y: i32, dir: Dir) -> (i32, i32) {
    match dir {
        Dir::North => (x, y),
        Dir::South => (31 - x, 31 - y),
        Dir::East => (31 - y, x),
        Dir::West => (y, 31 - x),
    }
}

fn put32_rot(c: &mut Canvas32, x: i32, y: i32, dir: Dir, col: [u8; 4]) {
    let (rx, ry) = rotate_pt32(x, y, dir);
    put32(c, rx, ry, col);
}

fn write_canvas32_to_atlas(albedo: &mut [u8], layer: u8, canvas: &Canvas32) {
    let base = (layer as usize) * LAYER_BYTES;
    for y in 0..32usize {
        for x in 0..32usize {
            let rgba = canvas[y * 32 + x];
            for oy in 0..4usize {
                for ox in 0..4usize {
                    let dx = x * 4 + ox;
                    let dy = y * 4 + oy;
                    let dst = base + (dy * TEX_SIZE + dx) * 4;
                    albedo[dst..dst + 4].copy_from_slice(&rgba);
                }
            }
        }
    }
}

pub fn generate_cleanroom_win95_atlas() -> GeneratedAtlas {
    generate_retro_pixel_atlas(RetroStyle::Win95Vga)
}

pub fn generate_amiga_ocs_atlas() -> GeneratedAtlas {
    generate_retro_pixel_atlas(RetroStyle::AmigaOcs)
}

fn generate_retro_pixel_atlas(style: RetroStyle) -> GeneratedAtlas {
    let mut albedo = vec![0u8; NUM_LAYERS * LAYER_BYTES];
    let mut material = vec![0u8; NUM_LAYERS * LAYER_BYTES];
    for px in material.chunks_exact_mut(4) {
        px.copy_from_slice(&[128, 128, 190, 0]);
    }

    for id in 0..=0x6Fu8 {
        let mut c = [[0u8; 4]; 32 * 32];
        draw_retro_tile(style, id, 0, &mut c);
        write_canvas32_to_atlas(&mut albedo, id, &c);
    }

    // Extra animated frames for Amiga Smooth edition!
    if style == RetroStyle::AmigaOcs {
        for (f, layer) in [
            (1, LAYER_AMIGA_WATER_F1),
            (2, LAYER_AMIGA_WATER_F2),
            (3, LAYER_AMIGA_WATER_F3),
        ] {
            let mut c = [[0u8; 4]; 32 * 32];
            draw_retro_tile(style, tile::WATER, f, &mut c);
            write_canvas32_to_atlas(&mut albedo, layer, &c);
        }
        for (f, layer) in [
            (1, LAYER_AMIGA_FIRE_F1),
            (2, LAYER_AMIGA_FIRE_F2),
            (3, LAYER_AMIGA_FIRE_F3),
        ] {
            let mut c = [[0u8; 4]; 32 * 32];
            draw_retro_tile(style, tile::FIRE, f, &mut c);
            write_canvas32_to_atlas(&mut albedo, layer, &c);
        }
        let mut ce = [[0u8; 4]; 32 * 32];
        draw_retro_tile(style, tile::EXIT, 1, &mut ce);
        write_canvas32_to_atlas(&mut albedo, LAYER_AMIGA_EXIT_F1, &ce);

        let mut ct = [[0u8; 4]; 32 * 32];
        draw_retro_tile(style, tile::TELEPORT, 1, &mut ct);
        write_canvas32_to_atlas(&mut albedo, LAYER_AMIGA_TELE_F1, &ct);

        // Transparent-border gliding crate for Amiga sub-tile block pushing
        let mut cb = [[0u8; 4]; 32 * 32];
        bevel32(
            &mut cb,
            1,
            1,
            30,
            30,
            [196, 148, 76, 255],
            [248, 212, 132, 255],
            [116, 76, 28, 255],
            3,
        );
        bevel32(
            &mut cb,
            7,
            7,
            24,
            24,
            [196, 148, 76, 255],
            [116, 76, 28, 255],
            [248, 212, 132, 255],
            1,
        );
        write_canvas32_to_atlas(&mut albedo, LAYER_AMIGA_BLOCK_TRANS, &cb);

        // Transparent-background swimming sprites so Amiga sub-tile swimming doesn't drag an opaque water square
        for (dir, layer) in [
            (Dir::North, LAYER_AMIGA_SWIM_N),
            (Dir::West, LAYER_AMIGA_SWIM_W),
            (Dir::South, LAYER_AMIGA_SWIM_S),
            (Dir::East, LAYER_AMIGA_SWIM_E),
        ] {
            let mut cs = [[0u8; 4]; 32 * 32];
            draw_retro_hero(dir, true, &mut cs);
            for wx in 8..=24 {
                put32(&mut cs, wx, 21, [120, 228, 255, 255]);
            }
            write_canvas32_to_atlas(&mut albedo, layer, &cs);
        }
    }

    GeneratedAtlas {
        width: TEX_SIZE as u32,
        height: TEX_SIZE as u32,
        layers: NUM_LAYERS as u32,
        albedo,
        material,
    }
}

fn draw_retro_floor(style: RetroStyle, c: &mut Canvas32) {
    match style {
        RetroStyle::Win95Vga => {
            // Classic Windows 95 #C0C0C0 raised beveled 32x32 square with #808080 grid line
            bevel32(
                c,
                0,
                0,
                31,
                31,
                [192, 192, 192, 255],
                [255, 255, 255, 255],
                [128, 128, 128, 255],
                1,
            );
        }
        RetroStyle::AmigaOcs => {
            // Amiga 1990 rich steel-blue metallic riveted deck plate
            bevel32(
                c,
                0,
                0,
                31,
                31,
                [56, 72, 100, 255],
                [92, 114, 148, 255],
                [28, 38, 56, 255],
                2,
            );
            for (rx, ry) in [(4, 4), (27, 4), (4, 27), (27, 27)] {
                put32(c, rx, ry, [132, 156, 192, 255]);
                put32(c, rx + 1, ry + 1, [24, 32, 48, 255]);
            }
        }
    }
}

fn draw_retro_tile(style: RetroStyle, id: u8, anim_frame: usize, c: &mut Canvas32) {
    match id {
        tile::FLOOR | tile::INVISIBLE_WALL | tile::POPUP_WALL | tile::HIDDEN_WALL => {
            draw_retro_floor(style, c)
        }
        tile::WALL => match style {
            RetroStyle::Win95Vga => {
                bevel32(
                    c,
                    0,
                    0,
                    31,
                    31,
                    [128, 128, 128, 255],
                    [255, 255, 255, 255],
                    [56, 56, 56, 255],
                    3,
                );
                bevel32(
                    c,
                    6,
                    6,
                    25,
                    25,
                    [144, 144, 144, 255],
                    [96, 96, 96, 255],
                    [210, 210, 210, 255],
                    1,
                );
            }
            RetroStyle::AmigaOcs => {
                // Warm Amiga copper-ochre masonry bricks
                rect32(c, 0, 0, 31, 31, [44, 26, 16, 255]);
                for row in 0..4 {
                    let y0 = row * 8 + 1;
                    let shift = if row % 2 == 0 { 0 } else { 8 };
                    for col in -1..3 {
                        let x0 = col * 16 + shift + 1;
                        bevel32(
                            c,
                            x0,
                            y0,
                            x0 + 13,
                            y0 + 5,
                            [172, 104, 52, 255],
                            [224, 156, 88, 255],
                            [108, 60, 28, 255],
                            1,
                        );
                    }
                }
            }
        },
        tile::FAKE_FLOOR | tile::FAKE_WALL => {
            bevel32(
                c,
                0,
                0,
                31,
                31,
                [0, 108, 212, 255],
                [108, 196, 255, 255],
                [0, 44, 128, 255],
                3,
            );
        }
        tile::DIRT => {
            let base = if style == RetroStyle::Win95Vga {
                [136, 76, 24, 255]
            } else {
                [148, 92, 44, 255]
            };
            rect32(c, 0, 0, 31, 31, base);
            for y in 0..32 {
                for x in 0..32 {
                    let h = ((x * 37 + y * 91) ^ (x * y)) & 15;
                    if h < 4 {
                        put32(c, x, y, [92, 48, 16, 255]);
                    } else if h > 12 {
                        put32(c, x, y, [188, 124, 64, 255]);
                    }
                }
            }
        }
        tile::GRAVEL => {
            draw_retro_floor(style, c);
            for y in (2..30).step_by(4) {
                for x in (2..30).step_by(4) {
                    let ox = (y / 4) % 2;
                    circle32(c, x + ox, y, 1, [116, 116, 116, 255]);
                    put32(c, x + ox, y - 1, [228, 228, 228, 255]);
                }
            }
        }
        tile::WATER => {
            let bg = if style == RetroStyle::Win95Vga {
                [0, 56, 200, 255]
            } else {
                [16, 76, 184, 255]
            };
            rect32(c, 0, 0, 31, 31, bg);
            let phase = (anim_frame * 2) as i32;
            for y in (3..30).step_by(6) {
                for x in 0..32 {
                    let wave = ((x + phase + y) % 8 - 4).abs();
                    if wave <= 1 {
                        put32(c, x, y + wave, [92, 216, 255, 255]);
                    }
                }
            }
        }
        tile::FIRE => {
            rect32(c, 0, 0, 31, 31, [168, 24, 0, 255]);
            let shift = (anim_frame * 3) as i32;
            for x in 1..31 {
                let h1 = 10 + ((x * 5 + shift) % 11);
                let h2 = 6 + ((x * 7 + shift * 2) % 9);
                for y in (31 - h1)..31 {
                    put32(c, x, y, [248, 124, 12, 255]);
                }
                for y in (31 - h2)..31 {
                    put32(c, x, y, [255, 236, 48, 255]);
                }
            }
        }
        tile::ICE | tile::ICE_WALL_NW..=tile::ICE_WALL_SW => {
            rect32(c, 0, 0, 31, 31, [144, 236, 255, 255]);
            for k in [6, 15, 24] {
                for t in 0..10 {
                    put32(c, k + t - 5, t + 4, [255, 255, 255, 255]);
                }
            }
            let wall_c = [56, 84, 112, 255];
            match id {
                tile::ICE_WALL_NW => {
                    for y in 0..32 {
                        for x in 0..32 {
                            if x + y < 14 {
                                put32(c, x, y, wall_c);
                            }
                        }
                    }
                }
                tile::ICE_WALL_NE => {
                    for y in 0..32 {
                        for x in 0..32 {
                            if (31 - x) + y < 14 {
                                put32(c, x, y, wall_c);
                            }
                        }
                    }
                }
                tile::ICE_WALL_SE => {
                    for y in 0..32 {
                        for x in 0..32 {
                            if (31 - x) + (31 - y) < 14 {
                                put32(c, x, y, wall_c);
                            }
                        }
                    }
                }
                tile::ICE_WALL_SW => {
                    for y in 0..32 {
                        for x in 0..32 {
                            if x + (31 - y) < 14 {
                                put32(c, x, y, wall_c);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        tile::FORCE_N | tile::FORCE_S | tile::FORCE_E | tile::FORCE_W => {
            let dir = match id {
                tile::FORCE_N => Dir::North,
                tile::FORCE_S => Dir::South,
                tile::FORCE_E => Dir::East,
                _ => Dir::West,
            };
            rect32(c, 0, 0, 31, 31, [16, 132, 76, 255]);
            for cy in [10, 22] {
                for dx in -8..=8i32 {
                    let dy = dx.abs() / 2;
                    for t in 0..3 {
                        put32_rot(c, 16 + dx, cy - 4 + dy + t, dir, [152, 255, 120, 255]);
                    }
                }
            }
        }
        tile::FORCE_RANDOM => {
            for y in 0..32 {
                for x in 0..32 {
                    let p = ((x / 4 + y / 4) * 53) & 3;
                    let col = match p {
                        0 => [32, 184, 104, 255],
                        1 => [244, 208, 44, 255],
                        2 => [64, 168, 248, 255],
                        _ => [224, 72, 184, 255],
                    };
                    put32(c, x, y, col);
                }
            }
        }
        tile::BLOCK | tile::BLOCK_N..=tile::BLOCK_E => {
            let (fill, hi, lo) = if style == RetroStyle::Win95Vga {
                ([172, 132, 76, 255], [236, 196, 136, 255], [104, 72, 32, 255])
            } else {
                ([196, 148, 76, 255], [248, 212, 132, 255], [116, 76, 28, 255])
            };
            bevel32(c, 1, 1, 30, 30, fill, hi, lo, 3);
            bevel32(c, 7, 7, 24, 24, fill, lo, hi, 1);
        }
        tile::EXIT | tile::EXIT_2 | tile::EXIT_3 => {
            let flip = anim_frame & 1 != 0;
            let c1 = if flip { [255, 255, 255, 255] } else { [24, 116, 248, 255] };
            let c2 = if flip { [24, 116, 248, 255] } else { [255, 255, 255, 255] };
            rect32(c, 0, 0, 31, 31, c1);
            rect32(c, 4, 4, 27, 27, c2);
            rect32(c, 8, 8, 23, 23, c1);
            rect32(c, 12, 12, 19, 19, c2);
        }
        tile::BLUE_DOOR | tile::RED_DOOR | tile::GREEN_DOOR | tile::YELLOW_DOOR => {
            let col = match id {
                tile::BLUE_DOOR => [24, 116, 248, 255],
                tile::RED_DOOR => [228, 36, 36, 255],
                tile::GREEN_DOOR => [28, 196, 68, 255],
                _ => [244, 208, 24, 255],
            };
            bevel32(
                c,
                0,
                0,
                31,
                31,
                col,
                [255, 255, 255, 255],
                [40, 40, 40, 255],
                3,
            );
            circle32(c, 16, 13, 4, [16, 16, 20, 255]);
            rect32(c, 14, 15, 18, 23, [16, 16, 20, 255]);
        }
        tile::SOCKET => {
            bevel32(
                c,
                0,
                0,
                31,
                31,
                [112, 116, 128, 255],
                [220, 224, 232, 255],
                [48, 52, 60, 255],
                2,
            );
            rect32(c, 9, 9, 22, 22, [20, 44, 36, 255]);
            for p in [11, 15, 19] {
                rect32(c, p, 5, p + 1, 8, [248, 212, 56, 255]);
                rect32(c, p, 23, p + 1, 26, [248, 212, 56, 255]);
            }
        }
        tile::TOGGLE_WALL | tile::TOGGLE_FLOOR => {
            draw_retro_floor(style, c);
            let col = if id == tile::TOGGLE_WALL {
                [28, 208, 68, 255]
            } else {
                [20, 108, 48, 255]
            };
            for i in (2..29).step_by(4) {
                rect32(c, i, 2, i + 2, 4, col);
                rect32(c, i, 27, i + 2, 29, col);
                rect32(c, 2, i, 4, i + 2, col);
                rect32(c, 27, i, 29, i + 2, col);
            }
        }
        tile::TOGGLE_BUTTON | tile::CLONE_BUTTON | tile::TRAP_BUTTON | tile::TANK_BUTTON => {
            draw_retro_floor(style, c);
            let col = match id {
                tile::TOGGLE_BUTTON => [32, 212, 68, 255],
                tile::CLONE_BUTTON => [232, 36, 36, 255],
                tile::TRAP_BUTTON => [168, 104, 36, 255],
                _ => [36, 124, 248, 255],
            };
            circle32(c, 16, 16, 8, [36, 36, 44, 255]);
            circle32(c, 16, 16, 6, col);
            put32(c, 14, 14, [255, 255, 255, 255]);
        }
        tile::TELEPORT => {
            draw_retro_floor(style, c);
            let c1 = if anim_frame & 1 == 0 {
                [48, 208, 255, 255]
            } else {
                [180, 248, 255, 255]
            };
            circle32(c, 16, 16, 11, [20, 72, 168, 255]);
            circle32(c, 16, 16, 7, c1);
            circle32(c, 16, 16, 3, [255, 255, 255, 255]);
        }
        tile::TRAP => {
            draw_retro_floor(style, c);
            circle32(c, 16, 16, 10, [148, 108, 44, 255]);
            circle32(c, 16, 16, 7, [28, 24, 20, 255]);
        }
        tile::CLONE_MACHINE => {
            bevel32(
                c,
                0,
                0,
                31,
                31,
                [128, 132, 144, 255],
                [232, 236, 244, 255],
                [56, 60, 68, 255],
                2,
            );
            circle32(c, 16, 16, 9, [224, 36, 44, 255]);
            rect32(c, 15, 10, 17, 22, [255, 255, 255, 255]);
            rect32(c, 10, 15, 22, 17, [255, 255, 255, 255]);
        }
        tile::HINT => {
            draw_retro_floor(style, c);
            rect32(c, 6, 6, 25, 25, [24, 108, 224, 255]);
            rect32(c, 12, 9, 19, 11, [255, 255, 255, 255]);
            rect32(c, 18, 11, 20, 15, [255, 255, 255, 255]);
            rect32(c, 14, 15, 18, 18, [255, 255, 255, 255]);
            rect32(c, 14, 21, 17, 23, [255, 255, 255, 255]);
        }
        tile::PANEL_N | tile::PANEL_W | tile::PANEL_S | tile::PANEL_E | tile::PANEL_SE => {
            draw_retro_floor(style, c);
            let pcol = [64, 224, 255, 255];
            if id == tile::PANEL_N {
                rect32(c, 0, 0, 31, 2, pcol);
            }
            if matches!(id, tile::PANEL_S | tile::PANEL_SE) {
                rect32(c, 0, 29, 31, 31, pcol);
            }
            if id == tile::PANEL_W {
                rect32(c, 0, 0, 2, 31, pcol);
            }
            if matches!(id, tile::PANEL_E | tile::PANEL_SE) {
                rect32(c, 29, 0, 31, 31, pcol);
            }
        }
        tile::IC_CHIP => {
            // In classic 2D Win95/Amiga, 0x02 is an opaque tile on Floor; we draw floor + crisp IC chip!
            draw_retro_floor(style, c);
            for py in [9, 13, 17, 21] {
                rect32(c, 6, py, 25, py + 1, [248, 212, 48, 255]);
            }
            rect32(c, 9, 6, 22, 25, [24, 32, 36, 255]);
            rect32(c, 12, 9, 19, 22, [36, 224, 148, 255]);
        }
        tile::BOMB => {
            draw_retro_floor(style, c);
            circle32(c, 15, 18, 8, [28, 32, 36, 255]);
            put32(c, 12, 15, [220, 228, 240, 255]);
            rect32(c, 18, 9, 21, 11, [255, 216, 36, 255]);
        }
        tile::THIEF => {
            draw_retro_floor(style, c);
            rect32(c, 7, 11, 24, 13, [24, 20, 32, 255]);
            rect32(c, 11, 6, 20, 11, [24, 20, 32, 255]);
            circle32(c, 16, 18, 6, [52, 44, 68, 255]);
            put32(c, 14, 16, [255, 72, 196, 255]);
            put32(c, 18, 16, [255, 72, 196, 255]);
        }
        tile::CHIP_SPLASH => {
            draw_retro_tile(style, tile::WATER, 0, c);
            circle32(c, 16, 16, 9, [224, 248, 255, 255]);
            circle32(c, 16, 16, 5, [56, 168, 255, 255]);
        }
        tile::CHIP_BURNED | tile::CHIP_BOMBED => {
            draw_retro_tile(style, tile::FIRE, 0, c);
            circle32(c, 16, 16, 7, [36, 32, 32, 255]);
        }
        tile::CHIP_EXIT => {
            draw_retro_tile(style, tile::EXIT, 0, c);
            draw_retro_hero(Dir::South, false, c);
        }
        // Transparent Sprites (0x40..=0x6F & Swim 0x3C..=0x3F)
        tile::SWIM_N..=tile::SWIM_E => {
            draw_retro_tile(style, tile::WATER, 0, c);
            draw_retro_hero(Dir::from_low_bits(id), true, c);
        }
        tile::BLUE_KEY..=tile::YELLOW_KEY => {
            let col = match id {
                tile::BLUE_KEY => [44, 148, 255, 255],
                tile::RED_KEY => [244, 48, 48, 255],
                tile::GREEN_KEY => [44, 228, 84, 255],
                _ => [252, 220, 36, 255],
            };
            circle32(c, 16, 10, 5, col);
            circle32(c, 16, 10, 2, [0, 0, 0, 0]);
            rect32(c, 15, 15, 17, 26, col);
            rect32(c, 17, 20, 21, 21, col);
            rect32(c, 17, 24, 22, 25, col);
        }
        tile::FLIPPER..=tile::SUCTION_BOOTS => {
            let col = match id {
                tile::FLIPPER => [36, 188, 252, 255],
                tile::FIRE_BOOTS => [248, 84, 24, 255],
                tile::ICE_SKATES => [236, 248, 255, 255],
                _ => [48, 216, 108, 255],
            };
            rect32(c, 10, 8, 16, 22, col);
            rect32(c, 10, 19, 23, 25, col);
            rect32(c, 9, 25, 24, 27, [252, 212, 48, 255]);
        }
        tile::CHIP_N..=tile::CHIP_E => {
            draw_retro_hero(Dir::from_low_bits(id), false, c);
        }
        _ if monster_kind(id).is_some() => {
            draw_retro_monster(monster_kind(id).unwrap(), Dir::from_low_bits(id), c);
        }
        _ => draw_retro_floor(style, c),
    }
}

fn draw_retro_hero(dir: Dir, swimming: bool, c: &mut Canvas32) {
    // Head
    circle32(c, 16, 9, 5, [248, 200, 160, 255]);
    rect32(c, 11, 4, 21, 7, [108, 60, 28, 255]);
    if dir != Dir::North {
        let sx = match dir {
            Dir::East => 2,
            Dir::West => -2,
            _ => 0,
        };
        rect32(c, 13 + sx, 8, 19 + sx, 10, [48, 228, 255, 255]);
    }
    // Red torso
    rect32(c, 10, 14, 22, if swimming { 20 } else { 22 }, [228, 44, 48, 255]);
    put32(c, 16, 17, [255, 220, 48, 255]);
    if !swimming {
        rect32(c, 11, 23, 14, 28, [36, 88, 196, 255]);
        rect32(c, 18, 23, 21, 28, [36, 88, 196, 255]);
        rect32(c, 10, 28, 14, 29, [228, 44, 48, 255]);
        rect32(c, 18, 28, 22, 29, [228, 44, 48, 255]);
    }
}

fn draw_retro_monster(kind: MonsterKind, dir: Dir, c: &mut Canvas32) {
    match kind {
        MonsterKind::Bug => {
            for ly in [11, 16, 21] {
                for x in 6..=25 {
                    put32_rot(c, x, ly, dir, [64, 40, 16, 255]);
                }
            }
            for y in 9..=24 {
                for x in 10..=21 {
                    put32_rot(c, x, y, dir, [236, 176, 36, 255]);
                }
            }
            put32_rot(c, 13, 7, dir, [255, 48, 48, 255]);
            put32_rot(c, 18, 7, dir, [255, 48, 48, 255]);
        }
        MonsterKind::Fireball => {
            circle32(c, 16, 16, 8, [248, 84, 16, 255]);
            circle32(c, 16, 16, 5, [255, 232, 64, 255]);
        }
        MonsterKind::Ball => {
            circle32(c, 16, 16, 8, [228, 68, 168, 255]);
            circle32(c, 13, 13, 2, [255, 196, 232, 255]);
        }
        MonsterKind::Tank => {
            for y in 6..=25 {
                for x in [7, 8, 9, 22, 23, 24] {
                    put32_rot(c, x, y, dir, [44, 48, 56, 255]);
                }
            }
            for y in 9..=24 {
                for x in 10..=21 {
                    put32_rot(c, x, y, dir, [48, 128, 232, 255]);
                }
            }
            for y in 4..=14 {
                put32_rot(c, 15, y, dir, [120, 196, 255, 255]);
                put32_rot(c, 16, y, dir, [120, 196, 255, 255]);
            }
        }
        MonsterKind::Glider => {
            for i in 0..12 {
                for w in -i..=i {
                    put32_rot(c, 16 + w, 8 + i, dir, [48, 224, 252, 255]);
                }
            }
            put32_rot(c, 16, 12, dir, [255, 236, 64, 255]);
        }
        MonsterKind::Teeth => {
            circle32(c, 16, 16, 8, [48, 192, 72, 255]);
            rect32(c, 11, 18, 21, 21, [128, 16, 24, 255]);
            for fx in [12, 15, 18, 20] {
                put32(c, fx, 18, [255, 255, 255, 255]);
            }
            put32(c, 13, 12, [255, 44, 44, 255]);
            put32(c, 19, 12, [255, 44, 44, 255]);
        }
        MonsterKind::Walker => {
            for i in 6..=25 {
                put32(c, i, i, [200, 212, 228, 255]);
                put32(c, 31 - i, i, [200, 212, 228, 255]);
            }
            circle32(c, 16, 16, 5, [64, 164, 255, 255]);
        }
        MonsterKind::Blob => {
            circle32(c, 16, 17, 7, [48, 212, 64, 255]);
            circle32(c, 11, 20, 4, [48, 212, 64, 255]);
            circle32(c, 21, 19, 4, [48, 212, 64, 255]);
            put32(c, 14, 14, [184, 255, 140, 255]);
        }
        MonsterKind::Paramecium => {
            for y in 6..=25 {
                for x in 12..=19 {
                    put32_rot(c, x, y, dir, [228, 140, 52, 255]);
                }
            }
            put32_rot(c, 16, 11, dir, [255, 240, 80, 255]);
            put32_rot(c, 16, 20, dir, [255, 240, 80, 255]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cleanroom_win95_and_amiga_atlases_generate() {
        let w95 = generate_cleanroom_win95_atlas();
        assert_eq!(w95.albedo.len(), NUM_LAYERS * LAYER_BYTES);
        let amiga = generate_amiga_ocs_atlas();
        assert_eq!(amiga.albedo.len(), NUM_LAYERS * LAYER_BYTES);
    }

    #[test]
    fn test_rle4_dib_decoder() {
        // Minimal 4x2 4bpp BI_RLE4 DIB
        let mut dib = vec![0u8; 40 + 16 * 4];
        dib[0..4].copy_from_slice(&40u32.to_le_bytes());
        dib[4..8].copy_from_slice(&4i32.to_le_bytes());
        dib[8..12].copy_from_slice(&2i32.to_le_bytes());
        dib[12..14].copy_from_slice(&1u16.to_le_bytes());
        dib[14..16].copy_from_slice(&4u16.to_le_bytes());
        dib[16..20].copy_from_slice(&2u32.to_le_bytes()); // BI_RLE4
        // Palette entry 1 = Red (B=0, G=0, R=255, 0)
        dib[40 + 4..40 + 8].copy_from_slice(&[0, 0, 255, 0]);
        // RLE4: 4 pixels of index 1 (0x04, 0x11), EOL (0,0), 4 pixels of index 1 (0x04, 0x11), EOB (0,1)
        dib.extend_from_slice(&[4, 0x11, 0, 0, 4, 0x11, 0, 1]);

        let decoded = decode_bmp_or_dib(&dib).expect("RLE4 decode");
        assert_eq!((decoded.width, decoded.height), (4, 2));
        assert_eq!(&decoded.rgba[0..4], &[255, 0, 0, 255]);
    }

    #[test]
    fn test_local_obj32_4_bmp_extraction_if_present() {
        let obj_path = std::path::Path::new("../shared-dev/ref/CHIPS.EXE/res/OBJ32_4.bmp");
        if !obj_path.exists() {
            return; // Gracefully skip on public CI without local ref repo
        }
        let bytes = std::fs::read(obj_path).expect("read OBJ32_4.bmp");
        let pack = extract_win95_resources(&bytes).expect("decode RLE4 OBJ32_4.bmp");
        assert_eq!(pack.atlas.width, 128);
        assert_eq!(pack.atlas.height, 128);
        assert_eq!(pack.atlas.layers, 128);

        // Verify transparent sprite 0x6E (ChipS) has transparent corners (alpha == 0) and opaque center (alpha == 255)
        let chip_s_base = (tile::CHIP_S as usize) * LAYER_BYTES;
        assert_eq!(pack.atlas.albedo[chip_s_base + 3], 0, "ChipS top-left corner should be masked transparent");
        let center_px = chip_s_base + (64 * TEX_SIZE + 64) * 4;
        assert_eq!(pack.atlas.albedo[center_px + 3], 255, "ChipS center pixel should be opaque");

        let digits_path = std::path::Path::new("../shared-dev/ref/CHIPS.EXE/res/200.bmp");
        if digits_path.exists() {
            let dbytes = std::fs::read(digits_path).expect("read 200.bmp");
            let ddib = decode_bmp_or_dib(&dbytes).expect("decode 200.bmp");
            assert_eq!((ddib.width, ddib.height), (17, 552));
        }
    }
}
