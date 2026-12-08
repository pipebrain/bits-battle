//! `bits-battle`: Pure-Rust WebGPU + WebAssembly 3D / HD-2D Engine ("Bit's Battle"),
//! 100% compatible with classic MSCC (`CHIPS.EXE`) tick rules and `.DAT` / `.CCL` levelsets.

pub mod assets;
pub mod dat_parser;
pub mod levels;
pub mod mscc;
pub mod physics_fx;
pub mod renderer;
pub mod tiles;
pub mod win95_res;

#[cfg(target_arch = "wasm32")]
use crate::dat_parser::LevelSet;
#[cfg(target_arch = "wasm32")]
use crate::levels::build_showcase_levelset;
#[cfg(target_arch = "wasm32")]
use crate::mscc::{MsccGame, Ruleset};
#[cfg(target_arch = "wasm32")]
use crate::physics_fx::PhysicsFxWorld;
#[cfg(target_arch = "wasm32")]
use crate::renderer::{CameraMode, EditionMode, WgpuRenderer};
#[cfg(target_arch = "wasm32")]
use crate::tiles::Autopsy;
use crate::tiles::Dir;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;

/// Exact `110 ms` tick interval from `CHIPS.EXE/seg2.asm:2468` (`SetTimer(..., 110, ...)`).
pub const MSCC_TICK_SECONDS: f32 = 0.110;

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub struct BitsBattleEngine {
    levelset: LevelSet,
    current_index: usize,
    game: MsccGame,
    fx: PhysicsFxWorld,
    renderer: WgpuRenderer,
    tick_accum: f32,
    queued_sfx: Vec<u8>,
    win95_digits: Option<(u32, u32, Vec<u8>)>,
    win95_infownd: Option<(u32, u32, Vec<u8>)>,
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
impl BitsBattleEngine {
    /// Asynchronously initialize the WebGPU adapter, device, 128-layer HD PBR texture arrays,
    /// WGSL pipelines, and built-in 6-level Bit's Battle 3D Showcase Pack on the target `<canvas>`.
    pub async fn create(
        canvas: web_sys::HtmlCanvasElement,
        width: u32,
        height: u32,
    ) -> Result<BitsBattleEngine, JsValue> {
        console_error_panic_hook::set_once();

        let seed = (js_sys::Date::now() as u64 & 0xFFFF) as u16;
        let levelset = build_showcase_levelset();
        let mut game = MsccGame::new(seed.max(1));
        let mut fx = PhysicsFxWorld::new();
        let mut renderer = WgpuRenderer::create_from_canvas(canvas, width, height)
            .await
            .map_err(|e| JsValue::from_str(&e))?;

        game.load_level(&levelset.levels[0]);
        fx.reset_for_level(
            game.chip_x,
            game.chip_y,
            game.chip_dir,
            &game.upper,
            &game.lower,
        );
        renderer.snap_camera_to_chip(&fx);

        Ok(BitsBattleEngine {
            levelset,
            current_index: 0,
            game,
            fx,
            renderer,
            tick_accum: 0.0,
            queued_sfx: Vec::with_capacity(16),
            win95_digits: None,
            win95_infownd: None,
        })
    }

    fn sync_glide_cadence(&mut self) {
        if self.renderer.settings.edition == EditionMode::Amiga {
            let t = self.game.ruleset.tick_seconds();
            self.fx.set_glide_cadence(2.0 * t, t);
        } else {
            self.fx.set_glide_cadence(0.10, 0.055);
        }
    }

    fn map_input_dir(&self, dir_code: u8, camera_relative: bool) -> Dir {
        let raw_dir = match dir_code {
            0 => Dir::North,
            1 => Dir::West,
            2 => Dir::South,
            _ => Dir::East,
        };
        if !camera_relative
            || self.renderer.settings.edition != EditionMode::Modern3D
            || self.renderer.settings.camera_mode == CameraMode::TopDown2D
        {
            raw_dir
        } else {
            let cam_yaw = match self.renderer.settings.camera_mode {
                CameraMode::Diorama => -self.renderer.settings.orbit_yaw,
                CameraMode::Chase3D | CameraMode::FirstPerson3D => {
                    self.fx.chip_yaw + self.renderer.settings.orbit_yaw
                }
                CameraMode::TopDown2D => 0.0,
            };
            rotate_input_by_yaw(raw_dir, cam_yaw)
        }
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        self.renderer.resize(width, height);
    }

    /// Step deterministic simulation ticks (`110ms` Win95 MS or `100ms` Amiga/Lynx),
    /// update 60fps wave/particle/debris/glide animations, and submit the WebGPU frame.
    pub fn tick_and_render(&mut self, dt_seconds: f32) {
        let dt = dt_seconds.clamp(0.0, 0.10);
        let tick_sec = self.game.ruleset.tick_seconds();

        if !self.game.paused && self.game.has_started_moving && self.game.autopsy == Autopsy::Alive
        {
            self.tick_accum = (self.tick_accum + dt).min(0.33);
            while self.tick_accum >= tick_sec {
                self.tick_accum -= tick_sec;
                self.game.step_tick();
            }
        }

        let (fx_events, sfx_events) = self.game.take_events();
        for s in sfx_events {
            self.queued_sfx.push(s as u8);
        }
        if !fx_events.is_empty() {
            self.fx
                .process_events(&fx_events, &self.game.upper, &self.game.lower);
        }

        let (cx, cz, _) = self.fx.chip_move.current_pos();
        self.fx
            .update(dt, &self.game.upper, &self.game.lower, cx, cz);
        self.renderer.render(dt, &self.game, &self.fx);
    }

    pub fn drain_sfx(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.queued_sfx)
    }

    /// `dir_code`: `0 = Up/North`, `1 = Left/West`, `2 = Down/South`, `3 = Right/East`.
    /// When `camera_relative` is true in 3D mode, maps D-pad / WASD relative to the active 3D camera yaw!
    pub fn press_dir(&mut self, dir_code: u8, camera_relative: bool) {
        let mapped = self.map_input_dir(dir_code, camera_relative);
        self.game.input_direction(mapped);
    }

    /// Update continuous held direction (`dir_code < 0` clears held state; `0..=3` holds direction).
    pub fn set_held_dir(&mut self, dir_code: i32, camera_relative: bool) {
        if dir_code < 0 {
            self.game.set_held_direction(None);
        } else {
            let mapped = self.map_input_dir(dir_code as u8, camera_relative);
            self.game.set_held_direction(Some(mapped));
        }
    }

    pub fn dismiss_placard(&mut self) {
        self.game.level_placard_visible = false;
    }

    /// Switch visual edition: `0 = Modern 3D WebGPU`, `1 = Win95 1:1`, `2 = Amiga Smooth`.
    pub fn set_edition(&mut self, edition: u8) {
        let next = EditionMode::from_u8(edition);
        if self.renderer.settings.edition != next && next == EditionMode::Amiga {
            self.fx.wipe_progress = 0.0;
        }
        self.renderer.settings.edition = next;
        self.sync_glide_cadence();
    }

    pub fn get_edition(&self) -> u8 {
        self.renderer.settings.edition as u8
    }

    /// Switch simulation ruleset: `0 = Win95 MS (CHIPS.EXE)`, `1 = Amiga / Lynx`.
    pub fn set_ruleset(&mut self, ruleset: u8) {
        self.game.ruleset = Ruleset::from_u8(ruleset);
        self.tick_accum = 0.0;
        self.sync_glide_cadence();
    }

    pub fn get_ruleset(&self) -> u8 {
        self.game.ruleset as u8
    }

    /// Extract original Win95 `CHIPS.EXE` (`OBJ32_4`, `#200` LED digits, `INFOWND`) or standalone
    /// `OBJ32_4.BMP` directly in WebAssembly and hot-swap the `Win95 1:1` GPU texture array!
    pub fn load_win95_exe_or_bmp(&mut self, bytes: &[u8]) -> Result<String, JsValue> {
        let pack = crate::win95_res::extract_win95_resources(bytes)
            .map_err(|e| JsValue::from_str(&e))?;
        self.renderer.upload_win95_atlas(&pack.atlas, true);
        let (has_digits, dw, dh) = match &pack.digits_rgba {
            Some((w, h, _)) => (true, *w, *h),
            None => (false, 0, 0),
        };
        let (has_info, iw, ih) = match &pack.infownd_rgba {
            Some((w, h, _)) => (true, *w, *h),
            None => (false, 0, 0),
        };
        self.win95_digits = pack.digits_rgba;
        self.win95_infownd = pack.infownd_rgba;
        Ok(format!(
            "{{\"authentic\":true,\"hasDigits\":{has_digits},\"digitsWidth\":{dw},\"digitsHeight\":{dh},\"hasInfoWnd\":{has_info},\"infoWidth\":{iw},\"infoHeight\":{ih}}}"
        ))
    }

    pub fn restore_cleanroom_win95_atlas(&mut self) {
        let clean = crate::win95_res::generate_cleanroom_win95_atlas();
        self.renderer.upload_win95_atlas(&clean, false);
        self.win95_digits = None;
        self.win95_infownd = None;
    }

    pub fn take_win95_digits_rgba(&mut self) -> Option<Vec<u8>> {
        self.win95_digits.take().map(|(_, _, rgba)| rgba)
    }

    pub fn take_win95_infownd_rgba(&mut self) -> Option<Vec<u8>> {
        self.win95_infownd.take().map(|(_, _, rgba)| rgba)
    }

    /// Unproject a canvas tap (`ndc_x, ndc_y` in `[-1, 1]`) onto the 3D board plane for tap-to-walk!
    pub fn tap_canvas(&mut self, ndc_x: f32, ndc_y: f32) -> bool {
        if let Some((tx, ty)) = self.renderer.pick_board_tile(ndc_x, ndc_y) {
            self.game.input_target_tile(tx, ty);
            true
        } else {
            false
        }
    }

    pub fn load_level(&mut self, index: usize) -> bool {
        if index >= self.levelset.levels.len() {
            return false;
        }
        self.current_index = index;
        self.tick_accum = 0.0;
        self.game.load_level(&self.levelset.levels[index]);
        self.fx.reset_for_level(
            self.game.chip_x,
            self.game.chip_y,
            self.game.chip_dir,
            &self.game.upper,
            &self.game.lower,
        );
        self.renderer.snap_camera_to_chip(&self.fx);
        true
    }

    pub fn restart_level(&mut self) {
        let idx = self.current_index;
        self.load_level(idx);
    }

    pub fn next_level(&mut self) -> bool {
        if self.current_index + 1 < self.levelset.levels.len() {
            self.load_level(self.current_index + 1)
        } else {
            false
        }
    }

    pub fn prev_level(&mut self) -> bool {
        if self.current_index > 0 {
            self.load_level(self.current_index - 1)
        } else {
            false
        }
    }

    /// Load an external `CHIPS.DAT` or `.CCL` levelset binary directly in WebAssembly!
    pub fn load_dat_bytes(&mut self, name: &str, bytes: &[u8]) -> Result<usize, JsValue> {
        let parsed = LevelSet::from_bytes(name, bytes).map_err(|e| JsValue::from_str(&e))?;
        let count = parsed.levels.len();
        self.levelset = parsed;
        self.load_level(0);
        Ok(count)
    }

    /// Reload the built-in 6-level 3D HD Showcase Pack.
    pub fn load_builtin_showcase(&mut self) -> usize {
        self.levelset = build_showcase_levelset();
        self.load_level(0);
        self.levelset.levels.len()
    }

    /// Export active levelset as standard `.CCL` / `CHIPS.DAT` binary bytes.
    pub fn export_levelset_bytes(&self) -> Vec<u8> {
        self.levelset.to_bytes()
    }

    pub fn set_camera_mode(&mut self, mode: u8) {
        self.renderer.settings.camera_mode = CameraMode::from_u8(mode);
        self.renderer.settings.orbit_yaw = 0.0;
        self.renderer.settings.pitch_bias = 0.0;
    }

    pub fn get_camera_mode(&self) -> u8 {
        self.renderer.settings.camera_mode as u8
    }

    pub fn orbit_camera(&mut self, delta_yaw: f32, delta_pitch: f32) {
        self.renderer.settings.orbit_yaw += delta_yaw;
        self.renderer.settings.pitch_bias =
            (self.renderer.settings.pitch_bias + delta_pitch).clamp(-0.45, 0.45);
    }

    pub fn zoom_camera(&mut self, factor: f32) {
        self.renderer.settings.zoom = (self.renderer.settings.zoom * factor).clamp(0.48, 2.35);
    }

    pub fn reset_camera_view(&mut self) {
        self.renderer.settings.zoom = 1.0;
        self.renderer.settings.orbit_yaw = 0.0;
        self.renderer.settings.pitch_bias = 0.0;
    }

    pub fn set_fx_options(&mut self, fog: bool, particles: bool, liquids: bool, decals: bool) {
        self.renderer.settings.fog_enabled = fog;
        self.renderer.settings.particles_enabled = particles;
        self.renderer.settings.liquids_enabled = liquids;
        self.renderer.settings.decals_enabled = decals;
    }

    pub fn set_paused(&mut self, paused: bool) {
        self.game.paused = paused;
    }

    pub fn hud_state_json(&self) -> String {
        let g = &self.game;
        let inv = &g.inv;
        let status = g.autopsy as u8;
        let status_msg = escape_json(g.autopsy.message());
        let title = escape_json(&g.level_title);
        let pack = escape_json(&self.levelset.name);
        let hint = if g.hint_visible {
            escape_json(&g.level_hint)
        } else {
            String::new()
        };
        let pw = escape_json(&g.level_password);

        format!(
            concat!(
                "{{",
                "\"pack\":\"{}\",",
                "\"levelIndex\":{},",
                "\"levelNumber\":{},",
                "\"totalLevels\":{},",
                "\"title\":\"{}\",",
                "\"password\":\"{}\",",
                "\"chips\":{},",
                "\"time\":{},",
                "\"untimed\":{},",
                "\"steps\":{},",
                "\"status\":{},",
                "\"statusMessage\":\"{}\",",
                "\"hintVisible\":{},",
                "\"hint\":\"{}\",",
                "\"paused\":{},",
                "\"cameraMode\":{},",
                "\"edition\":{},",
                "\"ruleset\":{},",
                "\"authenticWin95\":{},",
                "\"placardVisible\":{},",
                "\"restarts\":{},",
                "\"melindaOffer\":{},",
                "\"levelBonus\":{},",
                "\"timeBonus\":{},",
                "\"totalScore\":{},",
                "\"keys\":[{},{},{},{}],",
                "\"boots\":[{},{},{},{}],",
                "\"particles\":{},",
                "\"debris\":{},",
                "\"decals\":{}",
                "}}"
            ),
            pack,
            self.current_index,
            g.level_number,
            self.levelset.levels.len(),
            title,
            pw,
            g.chips_remaining,
            g.time_remaining,
            g.initial_time_limit == 0,
            g.step_count,
            status,
            status_msg,
            g.hint_visible,
            hint,
            g.paused,
            self.renderer.settings.camera_mode as u8,
            self.renderer.settings.edition as u8,
            g.ruleset as u8,
            self.renderer.win95_has_authentic_assets,
            g.level_placard_visible,
            g.restart_count,
            g.melinda_count >= 10,
            g.last_level_bonus,
            g.last_time_bonus,
            g.total_score,
            inv.blue_keys,
            inv.red_keys,
            inv.green_keys,
            inv.yellow_keys,
            inv.flippers > 0,
            inv.fire_boots > 0,
            inv.ice_skates > 0,
            inv.suction_boots > 0,
            self.fx.particles.len(),
            self.fx.debris.len(),
            self.fx.decals.len(),
        )
    }

    pub fn level_list_json(&self) -> String {
        let mut out = String::from("[");
        for (i, lvl) in self.levelset.levels.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str(&format!(
                "{{\"index\":{},\"number\":{},\"title\":\"{}\",\"password\":\"{}\",\"chips\":{},\"time\":{}}}",
                i,
                lvl.number,
                escape_json(&lvl.title),
                escape_json(&lvl.password),
                lvl.chips_required,
                lvl.time_limit
            ));
        }
        out.push(']');
        out
    }
}

#[allow(dead_code)]
fn rotate_input_by_yaw(input: Dir, yaw: f32) -> Dir {
    let quarter_turns = ((yaw / std::f32::consts::FRAC_PI_2).round() as i32).rem_euclid(4);
    let mut d = input;
    for _ in 0..quarter_turns {
        d = d.turn_right();
    }
    d
}

#[allow(dead_code)]
fn escape_json(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {}
            c => out.push(c),
        }
    }
    out
}
