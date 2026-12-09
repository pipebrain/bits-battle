//! `bits-battle`: Pure-Rust WebGPU + WebAssembly 3D / HD-2D / Win95 / Amiga Engine ("Bit's Battle"),
//! compatible with MSCC (`CHIPS.EXE`) & 4-Subtick Atari Lynx rulesets, `.DAT`/`.CCL` packs, and `.TWS` solution replays.

pub mod assets;
pub mod dat_parser;
pub mod levels;
pub mod mscc;
pub mod physics_fx;
pub mod renderer;
pub mod tiles;
pub mod tws;
pub mod win95_res;

#[cfg(target_arch = "wasm32")]
use crate::dat_parser::{LevelSet, PackRuleset};
#[cfg(target_arch = "wasm32")]
use crate::levels::build_showcase_levelset;
use crate::mscc::{MsccGame, Ruleset};
#[cfg(target_arch = "wasm32")]
use crate::physics_fx::PhysicsFxWorld;
#[cfg(target_arch = "wasm32")]
use crate::renderer::{CameraMode, EditionMode, WgpuRenderer};
use crate::tiles::{Autopsy, Dir};
use crate::tws::{TwsMoveAction, TwsRecorder, TwsReplayPlayer, TwsSet};
#[cfg(target_arch = "wasm32")]
use crate::tws::verify_solution_headless;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;

/// Exact `110 ms` tick interval from `CHIPS.EXE/seg2.asm:2468` (`SetTimer(..., 110, ...)`).
pub const MSCC_TICK_SECONDS: f32 = 0.110;

/// Delayed Auto-Shift (`240 ms`) + minimum 4-subtick guard so a single tap on keyboard,
/// touch D-pad, or Bluetooth controller never bounces into a 2nd square, while holding
/// engages full-speed movement cleanly.
pub const INITIAL_HOLD_DELAY_SECONDS: f32 = 0.240;
pub const INITIAL_HOLD_GUARD_SUBTICKS: u8 = 4;

/// Deterministic input & `20 Hz` subtick cadence controller shared by WASM runtime and native unit tests.
#[derive(Debug, Default)]
pub struct InputCadence {
    pub tick_accum: f32,
    pub hold_delay_sec: f32,
    pub hold_guard_subticks: u8,
    pub held_primary: Option<Dir>,
    pub held_secondary: Option<Dir>,
}

impl InputCadence {
    pub fn reset(&mut self) {
        self.tick_accum = 0.0;
        self.hold_delay_sec = 0.0;
        self.hold_guard_subticks = 0;
        self.held_primary = None;
        self.held_secondary = None;
    }

    pub fn press_discrete(
        &mut self,
        game: &mut MsccGame,
        recorder: &mut TwsRecorder,
        tws_set: &mut TwsSet,
        replay_active: bool,
        dir: Dir,
    ) {
        if replay_active {
            return;
        }
        if !game.has_started_moving {
            self.tick_accum = 0.0;
        }
        self.hold_delay_sec = INITIAL_HOLD_DELAY_SECONDS;
        self.hold_guard_subticks = INITIAL_HOLD_GUARD_SUBTICKS;
        apply_recorded_move(game, recorder, tws_set, false, dir, self.held_secondary);
    }

    pub fn set_held_dirs(
        &mut self,
        game: &mut MsccGame,
        replay_active: bool,
        primary: Option<Dir>,
        secondary: Option<Dir>,
    ) {
        if replay_active {
            self.held_primary = None;
            self.held_secondary = None;
            self.hold_delay_sec = 0.0;
            self.hold_guard_subticks = 0;
            return;
        }
        self.held_primary = primary;
        self.held_secondary = secondary;
        if let Some(p) = primary {
            game.level_placard_visible = false;
            game.has_started_moving = true;
            let _ = p;
        } else {
            self.hold_delay_sec = 0.0;
            self.hold_guard_subticks = 0;
        }
    }

    pub fn step_simulation(
        &mut self,
        dt: f32,
        game: &mut MsccGame,
        recorder: &mut TwsRecorder,
        tws_set: &mut TwsSet,
        mut replay_player: Option<&mut TwsReplayPlayer>,
    ) -> f32 {
        let subtick_sec = game.ruleset.subtick_seconds();
        let replay_speed = replay_player
            .as_deref()
            .filter(|p| p.active)
            .map(|p| p.speed_multiplier)
            .unwrap_or(1.0);
        let has_replay = replay_player.is_some();

        if self.hold_delay_sec > 0.0 {
            self.hold_delay_sec = (self.hold_delay_sec - dt).max(0.0);
        }

        if !game.paused && game.has_started_moving && game.autopsy == Autopsy::Alive {
            self.tick_accum = (self.tick_accum + dt * replay_speed).min(0.45);
            while self.tick_accum >= subtick_sec && game.autopsy == Autopsy::Alive {
                self.tick_accum -= subtick_sec;
                self.hold_guard_subticks = self.hold_guard_subticks.saturating_sub(1);
                game.step_20hz_subtick();

                if let Some(player) = replay_player.as_deref_mut() {
                    if player.active && game.autopsy == Autopsy::Alive {
                        player.dispatch_moves_for_current_tick(game);
                    }
                    if game.autopsy != Autopsy::Alive {
                        player.active = false;
                    }
                } else if game.autopsy == Autopsy::Alive
                    && self.hold_delay_sec <= 0.0
                    && self.hold_guard_subticks == 0
                    && let Some(hdir) = self.held_primary
                    && !game.chip_has_moved
                {
                    let allow = if game.is_sliding {
                        hdir.delta() != game.slide_dir
                    } else {
                        true
                    };
                    if allow {
                        apply_recorded_move(
                            game,
                            recorder,
                            tws_set,
                            has_replay,
                            hdir,
                            self.held_secondary,
                        );
                    }
                }

                finalize_recording_if_complete(game, recorder, tws_set, has_replay);
            }
        }

        replay_speed
    }
}

fn apply_recorded_move(
    game: &mut MsccGame,
    recorder: &mut TwsRecorder,
    tws_set: &mut TwsSet,
    has_replay: bool,
    primary: Dir,
    secondary: Option<Dir>,
) {
    if game.paused || game.autopsy != Autopsy::Alive {
        return;
    }
    if let Some(sec) = secondary
        && game.ruleset == Ruleset::AmigaLynx
        && sec != primary
        && sec != primary.turn_around()
    {
        recorder.record(game.tws_tick, TwsMoveAction::Diagonal(primary, sec));
        game.input_diagonal(primary, sec);
    } else {
        recorder.record(game.tws_tick, TwsMoveAction::Dir(primary));
        game.input_direction(primary);
    }
    finalize_recording_if_complete(game, recorder, tws_set, has_replay);
}

fn finalize_recording_if_complete(
    game: &MsccGame,
    recorder: &mut TwsRecorder,
    tws_set: &mut TwsSet,
    has_replay: bool,
) {
    if !has_replay && !recorder.finalized && game.autopsy == Autopsy::LevelComplete {
        let sol = recorder.finalize(game.tws_tick);
        if tws_set.ruleset != game.ruleset && tws_set.solutions.is_empty() {
            tws_set.ruleset = game.ruleset;
        }
        if tws_set.ruleset == game.ruleset {
            tws_set.upsert_solution(sol);
        }
    }
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub struct BitsBattleEngine {
    levelset: LevelSet,
    current_index: usize,
    game: MsccGame,
    fx: PhysicsFxWorld,
    renderer: WgpuRenderer,
    cadence: InputCadence,
    queued_sfx: Vec<u8>,
    win95_digits: Option<(u32, u32, Vec<u8>)>,
    win95_infownd: Option<(u32, u32, Vec<u8>)>,
    tws_set: TwsSet,
    recorder: TwsRecorder,
    replay_player: Option<TwsReplayPlayer>,
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
impl BitsBattleEngine {
    /// Asynchronously initialize the WebGPU adapter, device, 128-layer HD PBR + Win95 + Amiga texture arrays,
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
        let recorder = TwsRecorder::new_for_game(&game);
        let tws_set = TwsSet {
            ruleset: game.ruleset,
            recent_level: game.level_number,
            set_name: Some(levelset.name.clone()),
            solutions: Vec::new(),
        };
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
            cadence: InputCadence::default(),
            queued_sfx: Vec::with_capacity(16),
            win95_digits: None,
            win95_infownd: None,
            tws_set,
            recorder,
            replay_player: None,
        })
    }

    fn sync_glide_cadence(&mut self) {
        if self.renderer.settings.edition == EditionMode::Amiga {
            self.fx.set_glide_cadence(
                self.game.ruleset.walk_duration_seconds(),
                self.game.ruleset.tick_seconds(),
            );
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

    /// Step deterministic `20 Hz` subticks (`55ms` half-`DoTick` in Win95 MS; `50ms` frame in 4-subtick Lynx),
    /// drive `.TWS` recording or visual replay playback, update 60fps physics/FX, and render WebGPU frame.
    pub fn tick_and_render(&mut self, dt_seconds: f32) {
        let dt = dt_seconds.clamp(0.0, 0.10);
        let replay_speed = self.cadence.step_simulation(
            dt,
            &mut self.game,
            &mut self.recorder,
            &mut self.tws_set,
            self.replay_player.as_mut(),
        );

        let (fx_events, sfx_events) = self.game.take_events();
        for s in sfx_events {
            self.queued_sfx.push(s as u8);
        }
        let is_3d = self.renderer.settings.edition == EditionMode::Modern3D;
        if !fx_events.is_empty() {
            self.fx
                .process_events(&fx_events, &self.game.upper, &self.game.lower, is_3d);
        }

        self.fx.update(
            dt * replay_speed.min(2.5),
            &self.game.upper,
            is_3d,
            self.renderer.settings.liquids_enabled && self.renderer.settings.camera_mode != CameraMode::TopDown2D,
            self.renderer.settings.particles_enabled,
        );
        self.renderer.render(dt, &self.game, &self.fx);
    }

    pub fn drain_sfx(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.queued_sfx)
    }

    /// `dir_code`: `0 = Up/North`, `1 = Left/West`, `2 = Down/South`, `3 = Right/East`.
    pub fn press_dir(&mut self, dir_code: u8, camera_relative: bool) {
        let mapped = self.map_input_dir(dir_code, camera_relative);
        let replay_active = self.replay_player.is_some();
        self.cadence.press_discrete(
            &mut self.game,
            &mut self.recorder,
            &mut self.tws_set,
            replay_active,
            mapped,
        );
    }

    /// Single-direction held update (`dir_code < 0` clears held state).
    pub fn set_held_dir(&mut self, dir_code: i32, camera_relative: bool) {
        self.set_held_dirs(dir_code, -1, camera_relative);
    }

    /// Two-key held update supporting subordinate perpendicular key for Atari Lynx Block Slapping!
    pub fn set_held_dirs(&mut self, primary_code: i32, secondary_code: i32, camera_relative: bool) {
        let primary = if primary_code < 0 {
            None
        } else {
            Some(self.map_input_dir(primary_code as u8, camera_relative))
        };
        let secondary = if secondary_code < 0 {
            None
        } else {
            Some(self.map_input_dir(secondary_code as u8, camera_relative))
        };
        self.cadence
            .set_held_dirs(&mut self.game, self.replay_player.is_some(), primary, secondary);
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

    /// Switch simulation ruleset: `0 = Win95 MS (CHIPS.EXE)`, `1 = 4-Subtick Atari Lynx / Amiga`.
    pub fn set_ruleset(&mut self, ruleset: u8) {
        let next = Ruleset::from_u8(ruleset);
        if self.game.ruleset != next {
            self.game.ruleset = next;
            self.cadence.reset();
            self.sync_glide_cadence();
            if self.tws_set.solutions.is_empty() {
                self.tws_set.ruleset = next;
            }
            // Restart current level cleanly under the new simulation ruleset if mid-play
            let idx = self.current_index;
            self.load_level(idx);
        }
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

    /// Unproject a canvas tap (`ndc_x, ndc_y` in `[-1, 1]`) onto the board plane for tap-to-walk!
    pub fn tap_canvas(&mut self, ndc_x: f32, ndc_y: f32) -> bool {
        if self.replay_player.is_some() {
            return false;
        }
        if let Some((tx, ty)) = self.renderer.pick_board_tile(ndc_x, ndc_y) {
            let dx = tx - self.game.chip_x;
            let dy = ty - self.game.chip_y;
            if (-9..=9).contains(&dx) && (-9..=9).contains(&dy) {
                self.recorder
                    .record(self.game.tws_tick, TwsMoveAction::MouseRel { dx, dy });
            }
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
        self.replay_player = None;
        self.cadence.reset();
        self.current_index = index;
        self.game.load_level(&self.levelset.levels[index]);
        self.recorder = TwsRecorder::new_for_game(&self.game);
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

    /// Load an external `CHIPS.DAT` or `.CCL` levelset (`0x0002AAAC` MS or `0x0003AAAC` Lynx)
    /// and automatically switch to its header-specified ruleset!
    pub fn load_dat_bytes(&mut self, name: &str, bytes: &[u8]) -> Result<usize, JsValue> {
        let parsed = LevelSet::from_bytes(name, bytes).map_err(|e| JsValue::from_str(&e))?;
        let auto_ruleset = match parsed.preferred_ruleset() {
            PackRuleset::Lynx => Ruleset::AmigaLynx,
            PackRuleset::Ms => Ruleset::MsWin95,
        };
        let count = parsed.levels.len();
        self.game.ruleset = auto_ruleset;
        self.sync_glide_cadence();
        self.tws_set = TwsSet {
            ruleset: auto_ruleset,
            recent_level: 1,
            set_name: Some(name.to_string()),
            solutions: Vec::new(),
        };
        self.levelset = parsed;
        self.load_level(0);
        Ok(count)
    }

    /// Reload the built-in 6-level 3D HD Showcase Pack.
    pub fn load_builtin_showcase(&mut self) -> usize {
        self.levelset = build_showcase_levelset();
        self.tws_set = TwsSet {
            ruleset: self.game.ruleset,
            recent_level: 1,
            set_name: Some(self.levelset.name.clone()),
            solutions: Vec::new(),
        };
        self.load_level(0);
        self.levelset.levels.len()
    }

    /// Export active levelset as standard `.CCL` / `CHIPS.DAT` binary bytes (preserving MS or Lynx header).
    pub fn export_levelset_bytes(&self) -> Vec<u8> {
        let mut copy = self.levelset.clone();
        copy.magic = match self.game.ruleset {
            Ruleset::MsWin95 => crate::dat_parser::MAGIC_MSCC,
            Ruleset::AmigaLynx => crate::dat_parser::MAGIC_LYNX,
        };
        copy.to_bytes()
    }

    // ========================================================================
    // .TWS Solution Replay Import, Export, Live Visual Playback & Verification
    // ========================================================================

    /// Load an external Tile World `.TWS` solution file, align ruleset, and return metadata JSON.
    pub fn load_tws_bytes(&mut self, bytes: &[u8]) -> Result<String, JsValue> {
        let parsed = TwsSet::from_bytes(bytes).map_err(|e| JsValue::from_str(&e))?;
        let count = parsed.solutions.len();
        let rs_num = parsed.ruleset as u8;
        let sname = escape_json(parsed.set_name.as_deref().unwrap_or(""));
        self.game.ruleset = parsed.ruleset;
        self.sync_glide_cadence();
        self.tws_set = parsed;
        let idx = self.current_index;
        self.load_level(idx);
        Ok(format!(
            "{{\"solutions\":{count},\"ruleset\":{rs_num},\"setName\":\"{sname}\"}}"
        ))
    }

    /// Export all recorded + imported solutions for the active pack as a standard `.TWS` binary!
    pub fn export_tws_bytes(&self) -> Vec<u8> {
        self.tws_set.to_bytes()
    }

    /// Start visual `.TWS` replay playback on `level_index` (`speed` e.g. `1.0`, `2.0`, `4.0`).
    pub fn start_replay(&mut self, level_index: usize, speed: f32) -> bool {
        if level_index >= self.levelset.levels.len() {
            return false;
        }
        let Some(sol) = self
            .tws_set
            .find_for_level(&self.levelset.levels[level_index])
            .cloned()
        else {
            return false;
        };
        self.current_index = level_index;
        self.cadence.reset();
        self.game.ruleset = self.tws_set.ruleset;
        self.sync_glide_cadence();

        let mut player =
            TwsReplayPlayer::start(&mut self.game, &self.levelset.levels[level_index], sol);
        player.speed_multiplier = speed.clamp(0.25, 8.0);
        self.fx.reset_for_level(
            self.game.chip_x,
            self.game.chip_y,
            self.game.chip_dir,
            &self.game.upper,
            &self.game.lower,
        );
        // Process any tick-0 move FX immediately
        let (fx_events, sfx_events) = self.game.take_events();
        for s in sfx_events {
            self.queued_sfx.push(s as u8);
        }
        if !fx_events.is_empty() {
            let is_3d = self.renderer.settings.edition == EditionMode::Modern3D;
            self.fx
                .process_events(&fx_events, &self.game.upper, &self.game.lower, is_3d);
        }
        self.renderer.snap_camera_to_chip(&self.fx);
        self.replay_player = Some(player);
        true
    }

    pub fn stop_replay(&mut self) {
        if self.replay_player.is_some() {
            self.replay_player = None;
            let idx = self.current_index;
            self.load_level(idx);
        }
    }

    pub fn set_replay_speed(&mut self, speed: f32) {
        if let Some(p) = self.replay_player.as_mut() {
            p.speed_multiplier = speed.clamp(0.25, 8.0);
        }
    }

    /// Headlessly verify all loaded `.TWS` solutions against the active levelset!
    pub fn verify_loaded_tws_json(&self) -> String {
        let mut matched = 0usize;
        let mut passed = 0usize;
        let mut failed = 0usize;

        for lvl in &self.levelset.levels {
            if let Some(sol) = self.tws_set.find_for_level(lvl) {
                matched += 1;
                if verify_solution_headless(lvl, self.tws_set.ruleset, sol).is_ok() {
                    passed += 1;
                } else {
                    failed += 1;
                }
            }
        }
        format!(
            "{{\"matched\":{matched},\"passed\":{passed},\"failed\":{failed},\"ruleset\":{}}}",
            self.tws_set.ruleset as u8
        )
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
        let cur_sol = self
            .levelset
            .levels
            .get(self.current_index)
            .and_then(|lvl| self.tws_set.find_for_level(lvl));
        let has_sol = cur_sol.is_some();
        let best_ticks = cur_sol.map(|s| s.total_ticks).unwrap_or(0);
        let (replay_active, replay_speed, replay_total_ticks) = match &self.replay_player {
            Some(p) if p.active => (true, p.speed_multiplier, p.solution.total_ticks),
            Some(p) => (false, p.speed_multiplier, p.solution.total_ticks),
            None => (false, 1.0, 0),
        };
        let pack_rs = match self.levelset.preferred_ruleset() {
            PackRuleset::Lynx => 1u8,
            PackRuleset::Ms => 0u8,
        };

        format!(
            concat!(
                "{{",
                "\"pack\":\"{}\",",
                "\"packRuleset\":{},",
                "\"levelIndex\":{},",
                "\"levelNumber\":{},",
                "\"totalLevels\":{},",
                "\"title\":\"{}\",",
                "\"password\":\"{}\",",
                "\"chips\":{},",
                "\"time\":{},",
                "\"untimed\":{},",
                "\"steps\":{},",
                "\"twsTick\":{},",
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
                "\"hasSolution\":{},",
                "\"bestTicks\":{},",
                "\"solvedCount\":{},",
                "\"replayActive\":{},",
                "\"replaySpeed\":{:.2},",
                "\"replayTotalTicks\":{},",
                "\"keys\":[{},{},{},{}],",
                "\"boots\":[{},{},{},{}],",
                "\"particles\":{},",
                "\"clonedPlumes\":{},",
                "\"debris\":{},",
                "\"decals\":{}",
                "}}"
            ),
            pack,
            pack_rs,
            self.current_index,
            g.level_number,
            self.levelset.levels.len(),
            title,
            pw,
            g.chips_remaining,
            g.time_remaining,
            g.initial_time_limit == 0,
            g.step_count,
            g.tws_tick,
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
            has_sol,
            best_ticks,
            self.tws_set.solutions.len(),
            replay_active,
            replay_speed,
            replay_total_ticks,
            inv.blue_keys,
            inv.red_keys,
            inv.green_keys,
            inv.yellow_keys,
            inv.flippers > 0,
            inv.fire_boots > 0,
            inv.ice_skates > 0,
            inv.suction_boots > 0,
            self.renderer.last_particle_instances,
            self.renderer.last_cloned_plumes,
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
            let sol = self.tws_set.find_for_level(lvl);
            let solved = sol.is_some();
            let best_ticks = sol.map(|s| s.total_ticks).unwrap_or(0);
            out.push_str(&format!(
                "{{\"index\":{},\"number\":{},\"title\":\"{}\",\"password\":\"{}\",\"chips\":{},\"time\":{},\"solved\":{},\"bestTicks\":{}}}",
                i,
                lvl.number,
                escape_json(&lvl.title),
                escape_json(&lvl.password),
                lvl.chips_required,
                lvl.time_limit,
                solved,
                best_ticks,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dat_parser::LevelData;
    use crate::tiles::tile;
    use crate::tws::verify_solution_headless;

    fn open_hall_level() -> LevelData {
        let mut upper = [tile::FLOOR; 1024];
        let lower = [tile::FLOOR; 1024];
        upper[5 * 32 + 5] = tile::CHIP_S;
        upper[5 * 32 + 12] = tile::EXIT;
        LevelData {
            number: 1,
            time_limit: 100,
            chips_required: 0,
            upper,
            lower,
            title: "TAP HALL".to_string(),
            traps: Vec::new(),
            clones: Vec::new(),
            initial_monsters: Vec::new(),
            hint: String::new(),
            password: "TAPS".to_string(),
        }
    }

    #[test]
    fn test_single_tap_never_bounces_across_rulesets_or_tick_phases() {
        let lvl = open_hall_level();

        // Test both MsWin95 (even AND odd starting current_tick) and AmigaLynx,
        // including worst-case mid-subtick tick_accum phase and 180ms human tap duration!
        for (ruleset, start_tick, start_accum) in [
            (Ruleset::MsWin95, 0u16, 0.0f32),
            (Ruleset::MsWin95, 1u16, 0.0f32),
            (Ruleset::MsWin95, 1u16, 0.053f32),
            (Ruleset::AmigaLynx, 0u16, 0.0f32),
            (Ruleset::AmigaLynx, 3u16, 0.048f32),
        ] {
            let mut game = MsccGame::new(0x1234);
            game.ruleset = ruleset;
            game.current_tick = start_tick;
            game.load_level(&lvl);
            game.has_started_moving = true; // Even if world clock is already running!

            let mut recorder = TwsRecorder::new_for_game(&game);
            let mut tws_set = TwsSet {
                ruleset,
                recent_level: 1,
                set_name: None,
                solutions: Vec::new(),
            };
            let mut cadence = InputCadence {
                tick_accum: start_accum,
                ..Default::default()
            };

            // Keydown / pointerdown: press East and mark East held
            cadence.press_discrete(&mut game, &mut recorder, &mut tws_set, false, Dir::East);
            cadence.set_held_dirs(&mut game, false, Some(Dir::East), None);
            assert_eq!(game.chip_x, 6);
            assert_eq!(game.step_count, 1);

            // Finger stays down for 183ms (~11 frames at 60fps), then releases!
            for _ in 0..11 {
                cadence.step_simulation(1.0 / 60.0, &mut game, &mut recorder, &mut tws_set, None);
            }
            cadence.set_held_dirs(&mut game, false, None, None);

            // Run another 500ms after finger release to ensure zero buffered/ghost extra steps
            for _ in 0..30 {
                cadence.step_simulation(1.0 / 60.0, &mut game, &mut recorder, &mut tws_set, None);
            }

            assert_eq!(
                game.chip_x, 6,
                "Single tap moved more than 1 tile under {ruleset:?} (start_tick={start_tick}, accum={start_accum})"
            );
            assert_eq!(game.step_count, 1);
        }
    }

    #[test]
    fn test_double_tap_and_continuous_hold_move_and_record_cleanly() {
        let lvl = open_hall_level();

        // 1. Intentional rapid double-tap moves 2 squares
        {
            let mut game = MsccGame::new(0x2222);
            game.ruleset = Ruleset::MsWin95;
            game.current_tick = 1;
            game.load_level(&lvl);
            let mut recorder = TwsRecorder::new_for_game(&game);
            let mut tws_set = TwsSet {
                ruleset: Ruleset::MsWin95,
                recent_level: 1,
                set_name: None,
                solutions: Vec::new(),
            };
            let mut cadence = InputCadence::default();

            // Tap 1 (80ms)
            cadence.press_discrete(&mut game, &mut recorder, &mut tws_set, false, Dir::East);
            cadence.set_held_dirs(&mut game, false, Some(Dir::East), None);
            for _ in 0..5 {
                cadence.step_simulation(0.016, &mut game, &mut recorder, &mut tws_set, None);
            }
            cadence.set_held_dirs(&mut game, false, None, None);
            for _ in 0..3 {
                cadence.step_simulation(0.016, &mut game, &mut recorder, &mut tws_set, None);
            }

            // Tap 2 (80ms)
            cadence.press_discrete(&mut game, &mut recorder, &mut tws_set, false, Dir::East);
            cadence.set_held_dirs(&mut game, false, Some(Dir::East), None);
            for _ in 0..5 {
                cadence.step_simulation(0.016, &mut game, &mut recorder, &mut tws_set, None);
            }
            cadence.set_held_dirs(&mut game, false, None, None);
            for _ in 0..20 {
                cadence.step_simulation(0.016, &mut game, &mut recorder, &mut tws_set, None);
            }

            assert_eq!(game.chip_x, 7);
            assert_eq!(game.step_count, 2);
        }

        // 2. Continuous hold walks all 7 squares into the Exit and produces a verified .TWS replay!
        for ruleset in [Ruleset::MsWin95, Ruleset::AmigaLynx] {
            let mut game = MsccGame::new(0x3333);
            game.ruleset = ruleset;
            game.load_level(&lvl);
            let mut recorder = TwsRecorder::new_for_game(&game);
            let mut tws_set = TwsSet {
                ruleset,
                recent_level: 1,
                set_name: None,
                solutions: Vec::new(),
            };
            let mut cadence = InputCadence::default();

            cadence.press_discrete(&mut game, &mut recorder, &mut tws_set, false, Dir::East);
            cadence.set_held_dirs(&mut game, false, Some(Dir::East), None);

            for _ in 0..140 {
                cadence.step_simulation(1.0 / 60.0, &mut game, &mut recorder, &mut tws_set, None);
                if game.autopsy == Autopsy::LevelComplete {
                    break;
                }
            }

            assert_eq!(game.autopsy, Autopsy::LevelComplete);
            assert_eq!(tws_set.solutions.len(), 1);
            verify_solution_headless(&lvl, ruleset, &tws_set.solutions[0])
                .expect("Held-walk recorded .TWS must verify deterministically");
        }
    }
}
