# Bit's Battle (`bits-battle`)

![Bit's Battle 3D WebGPU Diorama View](./docs/inferno-foundry-3d.png)

**Bit's Battle** is a mobile-first **Rust + WebAssembly + WebGPU** 3D / HD-2D grid puzzle game and engine. It pairs tick-accurate classic MSCC (`CHIPS.EXE`) simulation rules and binary `.DAT` / `.CCL` levelset support with a complete modern 3D graphical upgrade:

- **3 Switchable Visual Editions + 2 Simulation Rulesets**:
  - **3D WebGPU**: Full 3D extruded architecture, 96×96 shallow-water liquids, volumetric flames/smoke/sparks, dynamic lights, fog, and 4 cameras (**Diorama**, **2D HD**, **Chase 3D**, **1st-Person**).
  - **Win95 1:1**: Period-authentic Windows 95 WEP (`#008080` desktop, `#C0C0C0` 3D bevel window, sunken `9×9` discrete viewport, floating Level/Password placard, yellow/green 3-digit `17×23` LED counters, and `4×2` inventory/hint swap). Ships with clean-room 16-color VGA pixel art and can load your original Win95 `CHIPS.DAT`, `CHIPS.EXE` (`NE` `BI_RLE4` `OBJ32_4` + `#200` LED digits), and `*.WAV` sound effects 100% locally in-browser!
  - **Amiga Smooth**: 1990 Commodore Amiga OCS/ECS copper-and-steel edition featuring continuous sub-tile pixel scrolling of the `9×9` viewport, constant-velocity linear sprite/crate/monster gliding, multi-frame animated water/fire/exit/teleport tiles, and copper-blind level wipe transitions.
  - **Independent Ruleset Toggle (`Win95 MS` vs. `4-Subtick Atari Lynx`)**: Mix any visual edition with either strict `CHIPS.EXE` MS timing (`110 ms` tick, even/odd parity, latch-open brown trap buttons) or competition-grade **4-Subtick Atari Lynx** rules (`50 ms` `20 Hz` subticks, 4-subtick walk / 2-subtick slide / 8-subtick Teeth & Blob timers, two-key perpendicular **Block Slapping**, clockwise `E→S→W→N` random force floors, Lynx fire-as-wall & blue-key-destruction rules, force-floor perpendicular substitution, and dynamic hold-down brown trap buttons). Auto-detects `0x0002AAAC` (MS) and `0x0003AAAC` (Lynx) `.DAT` / `.CCL` headers!
- **Tile World `.TWS` Solution Replay Player, Live Recorder & Batch Verifier**:
  - Automatically records your playthroughs at `20 Hz` tick precision, exports standard binary `.TWS` (`0x999B3335`) solution files, imports community `.TWS` files, plays visual replays (`1×` / `2×` / `4×`) across **3D First-Person / Diorama**, **Win95 1:1**, or **Amiga Smooth**, and headlessly verifies entire `.TWS` solution packs in milliseconds.
- **128×128 Procedural HD Sprites & PBR Normal-Mapped Tiles**: Pure-Rust 128-layer SDF/procedural `Rgba8UnormSrgb` albedo + Sobel-derived normal, roughness, and emissive texture arrays generated at startup with zero copyrighted external assets.
- **3D Architecture, Liquids & Physics**:
  - Extruded 3D bevelled stone/metal walls, pneumatic hydraulic toggle walls & doors, raised 3D ice corner bumpers, translucent energy panels, and scrolling neon conveyors.
  - Recessed 3D water and magma basins driven by a live **96×96 2D shallow-water ripple solver** (`FluidField`) with Fresnel reflections, shoreline foam, and caustics.
  - Tumbling **3D rigid-body debris shards** on bomb blasts, dirt digging, door unlocks, and heavy water splashes.
  - Persistent **projected surface decals** (bomb scorch craters, water splash rings, toxic blob slime trails, and frost skids).
- **Volumetric Flames, Fire-Lit Smoke, Sparks & Fog (`v0.1.2` "Clone & Copy" Plume Engine)**:
  - **`O(1)` Canonical Prototype Plume Physics**: Steps a fixed 92-particle local prototype bank (`8` fire cells, `2` portal vortexes, `2` bomb fuses) and clone-stamps them onto visible tiles using 8-way dihedral rotations/reflections + distance LOD—keeping 300+ fire-tile levels locked at 60+ FPS while reserving dedicated event capacity for explosions, splashes, and footsteps.
  - **6-Plane Frustum & Neighbor Face Culling + `3×3` Fire Light Clustering**: Gribb-Hartmann view-frustum culling, seamless contiguous magma/water basins with culled internal faces, `3×3`-sector merged fire area lights, vertex-lit smoke shaders, and early cone/circle fragment discards in WGSL.
- **4 Switchable Camera Modes**:
  - **Diorama** (3/4 HD-2D perspective tilt) · **2D HD** (top-down orthographic) · **Chase 3D** (third-person follow) · **1st-Person** (corridor eye-cam with visor lantern).
- **Mobile-First MD3 Top App Bar, Bluetooth Controllers & Freeware MIDI Audio (`v0.1.1`)**:
  - **Material Design 3 iPadOS / macOS Unified Top App Bar**: Single-row translucent MD3 dark-tonal toolbar (`--md-sys-color-*` containers, outlined segmented Edition switcher, quick toggles, and viewport-aware Control Center popover).
  - **Single-Tap Precision & Bluetooth Controller Support**: `240 ms` Delayed Auto-Shift + 4-subtick anti-bounce cadence ensures every single key, touch D-pad, or controller tap moves strictly 1 tile while holding walks smoothly. Native W3C Gamepad API supports Xbox, PlayStation, Switch, and 8BitDo Bluetooth/USB controllers (hysteresis analog deadzones, Lynx two-axis block slapping, right-stick 3D camera orbit, and L2/R2 trigger zoom).
  - **Freeware FM-MIDI Soundtrack & Native `.MID` Player**: Built-in Standard MIDI File (`.MID`, SMF Format 0/1) parser and WebAudio General-MIDI FM/subtractive polyphonic synthesizer with 3 original MIT/CC0 FM soundtrack loops plus drag-and-drop support for Win95 `CHIP01.MID` / `CHIP02.MID` and community `.MID` files.
  - **iOS, Android & Desktop PWA Icons**: Crisp vector `favicon.svg`, `180×180` opaque iOS `apple-touch-icon.png`, and `192×192` / `512×512` / Android `maskable` PWA icons.
- **Authentic Classic Puzzle Compatibility**:
  - Implements the exact 112-entry `TileTable`, `110 ms` even/odd tick cadence, half-speed `Teeth` & `Blob`, all 9 creature AI rules, `SlipLoop` ice/force deflections, trap/cloner/tank wiring, reverse-order teleporters, and 16-bit MS CRT LCG RNG—grounded against the community [`magical/CHIPS.EXE`](https://github.com/magical/CHIPS.EXE) disassembly specification.
  - Ships with an original 6-level 3D Showcase Pack (*Silicon Sanctuary*, *Inferno Foundry*, *Cryo & Conveyor Lab*, *Aqua Reactor*, *Automaton Factory*, *Menagerie Gauntlet*).

## Quick Start

### Prerequisites
- Rust (`1.87+`) with the `wasm32-unknown-unknown` target (`rustup target add wasm32-unknown-unknown`)
- [`wasm-pack`](https://rustwasm.github.io/wasm-pack/)
- A WebGPU-enabled desktop or mobile browser (Chrome, Edge, Safari 18+, or Firefox Nightly)

### Test, Build & Serve Locally

```bash
# Run MSCC simulation, .CCL RLE round-trip, and native GPU WGSL validation tests
cargo test

# Compile optimized release WebAssembly + WebGPU package into ./web/pkg
./build_web.sh

# Serve locally (127.0.0.1 provides the secure context required by WebGPU)
python3 -m http.server 8790 --bind 127.0.0.1 --directory ./web
```

Then open `http://127.0.0.1:8790/` on desktop or mobile.

## Controls

| Input | Action |
| :--- | :--- |
| **Thumb D-Pad** / **Swipe** / **WASD** / **Arrows** / **Gamepad D-Pad & Left Stick** | Move Bit (1-tile single-tap precision, smooth hold-repeat & Lynx block slapping) |
| **Tap / Click on 3D Board** | Ray-picked 3D tap-to-walk |
| **2-Finger Pinch & Drag** / **Right-Drag** / **Gamepad Right Stick & L2/R2** | Zoom & orbit 3D camera |
| **`C`** or **`1`–`4`** / **Gamepad `X`** | Switch between **Diorama**, **2D HD**, **Chase 3D**, and **1st-Person** (in 3D edition) |
| **`E`** / **Top MD3 Segmented Bar** / **Gamepad `Select`** | Switch between **3D WebGPU**, **Win95 1:1**, and **Amiga Smooth** editions |
| **`R`** / **Gamepad `Y`** | Restart current level |
| **`B`** / **`N`** (or **`🎵`** / **`⋯`** top bar menu) | Toggle Freeware FM-MIDI Music (`B`) / Next `.MID` Track (`N`) |
| **`M`** (or **`🔊`** top bar button) | Toggle sound effects (Win95 `.WAV` samples when imported, or WebAudio synth) |
| **`L1 / R1`** (Gamepad) or **`◀ / ▶`** | Previous / Next level |
| **`⋯` Menu → Import Files** or **Drag & Drop Folder/Files** | Import local `CHIPS.DAT`, `.CCL` (`0x0002AAAC` MS / `0x0003AAAC` Lynx), `.TWS` replays, `*.MID` music (`CHIP01.MID`), `CHIPS.EXE` (`OBJ32_4` + `#200` LEDs), and `*.WAV` files |

## Project Structure

```text
src/
  lib.rs          # wasm-bindgen BitsBattleEngine entry point & 110ms tick accumulator
  tiles.rs        # Tile IDs (0x00..=0x6F), directions, death autopsies, and sound cues
  dat_parser.rs   # Binary RLE .DAT / .CCL levelset decoder & encoder (0x0002AAAC MS & 0x0003AAAC Lynx)
  tws.rs          # Clean-room Tile World .TWS binary solution codec, 20Hz recorder, replay player & verifier
  win95_res.rs    # Win16 NE CHIPS.EXE & BI_RLE4 DIB extractor + clean-room Win95 VGA & Amiga OCS atlases
  mscc.rs         # Tick-accurate Win95 MS & 4-Subtick Atari Lynx simulation engines
  levels.rs       # Built-in 6-level original 3D Showcase Pack
  assets.rs       # Procedural 128x128 x 128-layer HD Albedo + PBR Normal/Roughness/Emissive generator
  physics_fx.rs   # 96x96 shallow-water wave solver, 3D debris physics, particles & decals
  renderer.rs     # Pure-Rust wgpu 3D/HD-2D multi-pass renderer & dynamic light clustering
  shaders.wgsl    # WGSL PBR, animated liquid caustics, sprite, volumetric flame/smoke & fog shaders
web/
  index.html      # MD3 unified Top App Bar, viewport-aware popover & native <dialog> modals
  styles.css      # Official MD3 dark tonal tokens, container queries & Win95/Amiga classic themes
  app.js          # Anti-bounce input arbiter, W3C Bluetooth Gamepad poller, asset loader & SFX synth
  midi_player.js  # Standard MIDI File (.MID) parser, WebAudio FM/GM synth & 3 MIT/CC0 soundtracks
  icons/          # Vector favicon.svg, iOS 180x180 apple-touch-icon.png & Android/PWA icons
```

## License

MIT — see [LICENSE](./LICENSE).
