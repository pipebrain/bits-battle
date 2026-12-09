import init, { BitsBattleEngine } from "./pkg/bits_battle.js";
import { MidiSynthPlayer } from "./midi_player.js";

// ============================================================================
// Progressive Enhancement Fallbacks (Modern Web Guidance compliant)
// ============================================================================

// 1. Conditionally load Popover polyfill ONLY when native Popover API is absent
if (!Object.hasOwn(HTMLElement.prototype, "popover")) {
  import("https://unpkg.com/@oddbird/popover-polyfill@latest/dist/popover.min.js").catch(() => {});
}

// 2. Safari progressive enhancement fallback for <dialog closedby="any"> light-dismiss
if (!("closedBy" in HTMLDialogElement.prototype)) {
  const outside = (e, dialog) => {
    const r = dialog.getBoundingClientRect();
    return e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom;
  };
  for (const dialog of document.querySelectorAll('dialog[closedby="any"]')) {
    let pressedOutside = false;
    dialog.addEventListener("pointerdown", (e) => {
      pressedOutside = outside(e, dialog);
    });
    dialog.addEventListener("pointerup", (e) => {
      if (pressedOutside && outside(e, dialog)) dialog.close();
    });
  }
}

// 3. Roving-tabindex fallback for `focusgroup="toolbar wrap"` when native focusgroup is unsupported
function wireToolbarFocusgroupFallback(bar) {
  if (!bar || "focusGroup" in HTMLElement.prototype) return;
  const getVisibleButtons = () =>
    [...bar.querySelectorAll(":scope > [role='group'] > button")].filter(
      (b) => b.offsetParent !== null && !b.disabled && b.getAttribute("aria-disabled") !== "true"
    );

  const syncInitialTabStops = () => {
    const items = getVisibleButtons();
    if (!items.length) return;
    if (!items.some((b) => b.tabIndex === 0)) {
      items.forEach((b, i) => {
        b.tabIndex = i === 0 ? 0 : -1;
      });
    }
  };
  syncInitialTabStops();
  window.addEventListener("resize", syncInitialTabStops);

  bar.addEventListener("focusin", ({ target }) => {
    const items = getVisibleButtons();
    if (items.includes(target)) {
      items.forEach((b) => {
        b.tabIndex = b === target ? 0 : -1;
      });
    }
  });

  bar.addEventListener("keydown", (e) => {
    if (!document.activeElement || !document.activeElement.matches(":focus-visible")) return;
    const items = getVisibleButtons();
    const cur = items.indexOf(document.activeElement);
    if (cur < 0) return;
    const rtl = getComputedStyle(bar).direction === "rtl";
    let next = -1;
    if (e.key === "ArrowRight") {
      next = (cur + (rtl ? -1 : 1) + items.length) % items.length;
    } else if (e.key === "ArrowLeft") {
      next = (cur + (rtl ? 1 : -1) + items.length) % items.length;
    } else if (e.key === "Home") {
      next = 0;
    } else if (e.key === "End") {
      next = items.length - 1;
    }
    if (next >= 0) {
      e.preventDefault();
      e.stopPropagation();
      items.forEach((b, i) => {
        b.tabIndex = i === next ? 0 : -1;
      });
      items[next].focus();
    }
  });
}

// Exact CHIPS.EXE (`data.asm`) mapping from SoundEffect ID (0..=14) to Win95 .WAV filename
const WAV_NAME_TO_IDS = {
  "blip2.wav": [0],
  "door.wav": [1],
  "bummer.wav": [2],
  "ditty1.wav": [3],
  "chimes.wav": [4, 7],
  "oof3.wav": [5],
  "strike.wav": [6],
  "click3.wav": [8],
  "pop2.wav": [9],
  "water2.wav": [10],
  "hit3.wav": [11],
  "teleport.wav": [12],
  "click1.wav": [13],
  "bell.wav": [14],
};

// ============================================================================
// IndexedDB Persistence for User-Supplied Win95 / Community / MIDI Files
// ============================================================================
const IDB_NAME = "bits-battle-win95-db";
const IDB_STORE = "assets";

function openAssetDb() {
  return new Promise((resolve, reject) => {
    const req = indexedDB.open(IDB_NAME, 1);
    req.onupgradeneeded = () => {
      if (!req.result.objectStoreNames.contains(IDB_STORE)) {
        req.result.createObjectStore(IDB_STORE);
      }
    };
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error);
  });
}

async function idbPut(key, val) {
  try {
    const db = await openAssetDb();
    await new Promise((resolve, reject) => {
      const tx = db.transaction(IDB_STORE, "readwrite");
      tx.objectStore(IDB_STORE).put(val, key);
      tx.oncomplete = () => resolve();
      tx.onerror = () => reject(tx.error);
    });
    db.close();
  } catch (_) {}
}

async function idbGetAll() {
  try {
    const db = await openAssetDb();
    const entries = await new Promise((resolve, reject) => {
      const tx = db.transaction(IDB_STORE, "readonly");
      const store = tx.objectStore(IDB_STORE);
      const out = new Map();
      const req = store.openCursor();
      req.onsuccess = () => {
        const cur = req.result;
        if (cur) {
          out.set(cur.key, cur.value);
          cur.continue();
        } else {
          resolve(out);
        }
      };
      req.onerror = () => reject(req.error);
    });
    db.close();
    return entries;
  } catch (_) {
    return new Map();
  }
}

async function idbClearAll() {
  try {
    const db = await openAssetDb();
    await new Promise((resolve, reject) => {
      const tx = db.transaction(IDB_STORE, "readwrite");
      tx.objectStore(IDB_STORE).clear();
      tx.oncomplete = () => resolve();
      tx.onerror = () => reject(tx.error);
    });
    db.close();
  } catch (_) {}
}

// ============================================================================
// Hybrid Win95 .WAV Sample Player + Clean-Room WebAudio SFX Synthesizer
// ============================================================================
class MsccSynth {
  constructor() {
    this.ctx = null;
    this.enabled = true;
    this.rawWavById = new Map(); // id -> Uint8Array
    this.decodedById = new Map(); // id -> AudioBuffer
    this.loadedWavNames = new Set();
  }

  ensureContext() {
    if (!this.ctx) {
      const AC = window.AudioContext || window.webkitAudioContext;
      if (AC) this.ctx = new AC();
    }
    return this.ctx;
  }

  unlock() {
    const ctx = this.ensureContext();
    if (ctx && ctx.state === "suspended") {
      ctx.resume().catch(() => {});
    }
    if (this.enabled) {
      this.decodePendingWavs();
    }
  }

  registerWavBytes(fileName, bytes) {
    const lower = fileName.toLowerCase();
    const ids = WAV_NAME_TO_IDS[lower];
    if (!ids) return false;
    this.loadedWavNames.add(lower);
    const copy = new Uint8Array(bytes);
    for (const id of ids) {
      this.rawWavById.set(id, copy);
      this.decodedById.delete(id);
    }
    if (this.ctx) {
      this.decodePendingWavs();
    }
    return true;
  }

  clearWavs() {
    this.rawWavById.clear();
    this.decodedById.clear();
    this.loadedWavNames.clear();
  }

  decodePendingWavs() {
    const ctx = this.ensureContext();
    if (!ctx) return;
    for (const [id, bytes] of this.rawWavById.entries()) {
      if (this.decodedById.has(id)) continue;
      const slice = bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength);
      ctx
        .decodeAudioData(slice)
        .then((audioBuf) => {
          this.decodedById.set(id, audioBuf);
        })
        .catch(() => {});
    }
  }

  tone(freq, endFreq, dur, type = "triangle", gainVal = 0.14, delay = 0) {
    if (!this.enabled || !this.ctx) return;
    const t0 = this.ctx.currentTime + delay;
    const osc = this.ctx.createOscillator();
    const gain = this.ctx.createGain();
    osc.type = type;
    osc.frequency.setValueAtTime(freq, t0);
    if (endFreq !== freq) {
      osc.frequency.exponentialRampToValueAtTime(Math.max(endFreq, 20), t0 + dur);
    }
    gain.gain.setValueAtTime(gainVal, t0);
    gain.gain.exponentialRampToValueAtTime(0.001, t0 + dur);
    osc.connect(gain).connect(this.ctx.destination);
    osc.start(t0);
    osc.stop(t0 + dur + 0.01);
  }

  noise(dur, filterFreq = 900, gainVal = 0.18) {
    if (!this.enabled || !this.ctx) return;
    const len = Math.max(1, Math.floor(this.ctx.sampleRate * dur));
    const buf = this.ctx.createBuffer(1, len, this.ctx.sampleRate);
    const data = buf.getChannelData(0);
    for (let i = 0; i < len; i++) data[i] = Math.random() * 2 - 1;
    const src = this.ctx.createBufferSource();
    src.buffer = buf;
    const filt = this.ctx.createBiquadFilter();
    filt.type = "lowpass";
    filt.frequency.value = filterFreq;
    const gain = this.ctx.createGain();
    const t0 = this.ctx.currentTime;
    gain.gain.setValueAtTime(gainVal, t0);
    gain.gain.exponentialRampToValueAtTime(0.001, t0 + dur);
    src.connect(filt).connect(gain).connect(this.ctx.destination);
    src.start(t0);
  }

  play(id) {
    if (!this.enabled || !this.ctx) return;
    const wavBuf = this.decodedById.get(id);
    if (wavBuf) {
      const src = this.ctx.createBufferSource();
      src.buffer = wavBuf;
      const gain = this.ctx.createGain();
      gain.gain.value = 0.75;
      src.connect(gain).connect(this.ctx.destination);
      src.start();
      return;
    }

    switch (id) {
      case 0: // PickUpTool
        this.tone(520, 880, 0.09, "sine", 0.15);
        this.tone(880, 1240, 0.11, "triangle", 0.12, 0.06);
        break;
      case 1: // OpenDoor
        this.tone(240, 520, 0.14, "sawtooth", 0.12);
        break;
      case 2: // ChipDeath
      case 14: // OutOfTime
        this.tone(360, 95, 0.34, "sawtooth", 0.18);
        this.noise(0.22, 500, 0.14);
        break;
      case 3: // LevelComplete
        [523.25, 659.25, 783.99, 1046.5].forEach((f, idx) =>
          this.tone(f, f * 1.02, 0.16, "triangle", 0.16, idx * 0.08)
        );
        break;
      case 4: // Socket
      case 7: // SoundOn
        this.tone(440, 880, 0.12, "triangle", 0.14);
        this.tone(660, 1320, 0.16, "sine", 0.14, 0.07);
        break;
      case 5: // BlockedMove (oof)
        this.tone(135, 72, 0.08, "square", 0.10);
        break;
      case 6: // Thief
        this.tone(640, 210, 0.22, "sawtooth", 0.15);
        break;
      case 8: // PickUpChip
        this.tone(780, 1480, 0.085, "sine", 0.15);
        break;
      case 9: // Switch
        this.tone(420, 620, 0.055, "square", 0.10);
        break;
      case 10: // Splash
        this.noise(0.26, 1400, 0.20);
        this.tone(320, 140, 0.18, "sine", 0.10);
        break;
      case 11: // Bomb
        this.noise(0.42, 480, 0.28);
        this.tone(120, 34, 0.36, "sawtooth", 0.22);
        break;
      case 12: // Teleport
        this.tone(320, 1280, 0.16, "sine", 0.14);
        break;
      case 13: // Tick
        this.tone(980, 980, 0.035, "sine", 0.09);
        break;
      default:
        break;
    }
  }
}

// ============================================================================
// Authentic 3-Digit 17x23 LED Counter Renderer (`#200` DIB + Clean-Room 7-Seg)
// ============================================================================
const SEG7_MASKS = {
  0: 0b1110111,
  1: 0b0010010,
  2: 0b1011101,
  3: 0b1011011,
  4: 0b0111010,
  5: 0b1101011,
  6: 0b1101111,
  7: 0b1010010,
  8: 0b1111111,
  9: 0b1111011,
  10: 0b0000000,
  11: 0b0001000,
};

let authenticDigitsSheetCanvas = null;

function installAuthenticDigitsRgba(rgbaBytes) {
  if (!rgbaBytes || rgbaBytes.length !== 17 * 552 * 4) {
    authenticDigitsSheetCanvas = null;
    return;
  }
  const off = document.createElement("canvas");
  off.width = 17;
  off.height = 552;
  const ctx = off.getContext("2d");
  const img = new ImageData(new Uint8ClampedArray(rgbaBytes), 17, 552);
  ctx.putImageData(img, 0, 0);
  authenticDigitsSheetCanvas = off;
}

function counterGlyphs(value, untimed = false) {
  if (untimed) return [11, 11, 11];
  const v = Math.max(0, Math.min(999, Math.floor(value)));
  const d0 = v % 10;
  const d1 = Math.floor(v / 10) % 10;
  const d2 = Math.floor(v / 100);
  const g2 = d2 === 0 ? 10 : d2;
  const g1 = d2 === 0 && d1 === 0 ? 10 : d1;
  return [g2, g1, d0];
}

function paintLedCanvas(canvasEl, value, { untimed = false, highlightGreen = false, amiga = false } = {}) {
  const ctx = canvasEl.getContext("2d");
  if (!ctx) return;
  const glyphs = counterGlyphs(value, untimed);

  if (!amiga && authenticDigitsSheetCanvas) {
    const colorOffset = highlightGreen ? 0 : 12;
    ctx.fillStyle = "#000000";
    ctx.fillRect(0, 0, 51, 23);
    for (let i = 0; i < 3; i++) {
      const ptrIdx = glyphs[i] + colorOffset;
      const ySrc = (23 - ptrIdx) * 23;
      ctx.drawImage(authenticDigitsSheetCanvas, 0, ySrc, 17, 23, i * 17, 0, 17, 23);
    }
    return;
  }

  ctx.fillStyle = "#000000";
  ctx.fillRect(0, 0, 51, 23);

  const [litCol, dimCol] = amiga
    ? highlightGreen
      ? ["#38f29c", "#0c3a26"]
      : ["#ffbe3b", "#3d2708"]
    : highlightGreen
      ? ["#00ff00", "#005000"]
      : ["#ffff00", "#545400"];

  for (let i = 0; i < 3; i++) {
    const ox = i * 17;
    const mask = SEG7_MASKS[glyphs[i]] ?? 0;
    const seg = (bit, x, y, w, h) => {
      ctx.fillStyle = mask & bit ? litCol : dimCol;
      ctx.fillRect(ox + x, y, w, h);
    };
    seg(0b1000000, 4, 2, 9, 2);
    seg(0b0100000, 2, 4, 2, 6);
    seg(0b0010000, 13, 4, 2, 6);
    seg(0b0001000, 4, 10, 9, 2);
    seg(0b0000100, 2, 12, 2, 7);
    seg(0b0000010, 13, 12, 2, 7);
    seg(0b0000001, 4, 19, 9, 2);
  }
}

// ============================================================================
// Engine, MIDI Player, & UI State
// ============================================================================
const synth = new MsccSynth();
const midiPlayer = new MidiSynthPlayer(() => synth.ensureContext());
const CAM_SHORT_NAMES = ["3D", "2D", "CHS", "1P"];
const RULESET_NAMES = ["Win95 MS", "Lynx 4-Tick"];
const REPLAY_SPEEDS = [1, 2, 4];

const appStage = document.getElementById("appStage");
const canvas = document.getElementById("gpuCanvas");
const bootOverlay = document.getElementById("bootOverlay");
const bootMessage = document.getElementById("bootMessage");
const levelsDialog = document.getElementById("levelsDialog");
const fxDialog = document.getElementById("fxDialog");
const appMenuBtn = document.getElementById("appMenuBtn");
const appMenuPopover = document.getElementById("appMenuPopover");
const toolbarStatus = document.getElementById("toolbarStatus");

const ledLevelCanvas = document.getElementById("ledLevelCanvas");
const ledTimeCanvas = document.getElementById("ledTimeCanvas");
const ledChipsCanvas = document.getElementById("ledChipsCanvas");

let engine = null;
let lastHudJson = "";
let lastStatus = 0;
let cameraRelative = true;
let dragOrbitMode = false;
let levelListCache = [];
let hasAuthenticDat = false;
let hasAuthenticExe = false;
let currentReplaySpeedIdx = 0;

// FPS & CPU frame-time telemetry
let fpsFrames = 0;
let fpsAccum = 0;
let currentFps = 60;
let avgCpuMs = 0.4;
let hudPollAccum = 1.0;
let lastLedSignature = "";
let lastCoreHudSignature = "";

function announceStatus(msg) {
  if (toolbarStatus) {
    toolbarStatus.textContent = msg;
  }
}

function unlockAllAudio() {
  synth.unlock();
  midiPlayer.unlockAndResumeIfEnabled();
}

function computeCanvasPixels() {
  const is3d = !engine || engine.get_edition() === 0;
  const maxDpr = is3d ? 1.75 : 2.0;
  const dpr = Math.min(window.devicePixelRatio || 1, maxDpr);
  const w = Math.max(64, Math.floor(canvas.clientWidth * dpr));
  const h = Math.max(64, Math.floor(canvas.clientHeight * dpr));
  return { w, h };
}

let lastPixelW = 0;
let lastPixelH = 0;

function syncCanvasSize() {
  const { w, h } = computeCanvasPixels();
  if (lastPixelW !== w || lastPixelH !== h) {
    lastPixelW = w;
    lastPixelH = h;
    if (engine) {
      engine.resize(w, h);
    } else {
      canvas.width = w;
      canvas.height = h;
    }
  }
}

function syncMidiUI() {
  const on = midiPlayer.enabled;
  const select = document.getElementById("midiTrackSelect");
  const curTrack = midiPlayer.getCurrentTrack();

  document.getElementById("musicBtn").setAttribute("aria-pressed", String(on));
  document.getElementById("menuMusicToggleBtn").setAttribute("aria-pressed", String(on));
  document.getElementById("classicMusicBtn").style.opacity = on ? "1" : "0.55";
  const trackLabel = curTrack ? curTrack.name : "Freeware MIDI";
  document.getElementById("musicBtn").title =
    `${on ? "MIDI Music On" : "MIDI Music Off"} · ${trackLabel} (B to toggle, N for next track)`;

  if (select) {
    if (select.options.length !== midiPlayer.tracks.length) {
      select.replaceChildren();
      midiPlayer.tracks.forEach((tr, i) => {
        const opt = document.createElement("option");
        opt.value = String(i);
        opt.textContent = tr.builtin ? `🎵 ${tr.name}` : `💿 ${tr.name}`;
        select.appendChild(opt);
      });
    } else {
      midiPlayer.tracks.forEach((tr, i) => {
        const want = tr.builtin ? `🎵 ${tr.name}` : `💿 ${tr.name}`;
        if (select.options[i] && select.options[i].textContent !== want) {
          select.options[i].textContent = want;
        }
      });
    }
    select.value = String(midiPlayer.currentTrackIndex);
  }
}

midiPlayer.onStateChange = () => {
  syncMidiUI();
  updateAssetStatusUI();
};

function updateAssetStatusUI() {
  const parts = [];
  if (hasAuthenticDat) parts.push("CHIPS.DAT");
  if (hasAuthenticExe) parts.push(authenticDigitsSheetCanvas ? "CHIPS.EXE (OBJ32_4 + #200 LED)" : "OBJ32_4.BMP");
  if (synth.loadedWavNames.size > 0) parts.push(`${synth.loadedWavNames.size} .WAVs`);
  const userMidis = midiPlayer.tracks.filter((t) => !t.builtin).length;
  if (userMidis > 0) parts.push(`${userMidis} .MID`);

  const line = document.getElementById("win95AssetStatusLine");
  const badgeText = document.getElementById("assetBadgeText");

  if (parts.length > 0) {
    line.textContent = `Loaded Local Assets: ${parts.join(" + ")}`;
    badgeText.dataset.authentic = "true";
    badgeText.textContent = "Win95 ✓";
  } else {
    line.textContent =
      "Assets: Clean-Room Built-In + 3 Freeware FM .MIDs (drop CHIPS.DAT / CHIPS.EXE / .CCL / .TWS / *.WAV / *.MID)";
    badgeText.dataset.authentic = "false";
    badgeText.textContent = "Built-In";
  }
}

function setEditionUI(edition) {
  if (!engine) return;
  const ed = Number(edition) || 0;
  engine.set_edition(ed);
  appStage.dataset.edition = String(ed);
  for (const btn of document.querySelectorAll("[data-edition-btn]")) {
    btn.setAttribute("aria-pressed", String(Number(btn.dataset.editionBtn) === ed));
  }

  const titleEl = document.getElementById("classicWindowTitle");
  const iconEl = document.getElementById("classicAppIcon");
  if (ed === 1) {
    iconEl.textContent = "🪟";
    titleEl.textContent = hasAuthenticExe
      ? "Chip's Challenge - Windows 95 (1:1)"
      : "Bit's Battle - Win95 1:1 Edition";
  } else if (ed === 2) {
    iconEl.textContent = "⚡";
    titleEl.textContent = "BIT'S BATTLE · AMIGA OCS SMOOTH";
  }

  requestAnimationFrame(() => {
    syncCanvasSize();
    lastHudJson = "";
  });
}

function syncRulesetPillFromEngine() {
  if (!engine) return;
  const rs = engine.get_ruleset();
  appStage.dataset.ruleset = String(rs);
  document.getElementById("rulesetLabel").textContent = RULESET_NAMES[rs] || "Win95 MS";
  for (const btn of document.querySelectorAll("[data-ruleset-opt]")) {
    btn.setAttribute("aria-pressed", String(Number(btn.dataset.rulesetOpt) === rs));
  }
}

function setRulesetUI(ruleset) {
  if (!engine) return;
  const rs = Number(ruleset) ? 1 : 0;
  engine.set_ruleset(rs);
  syncRulesetPillFromEngine();
  hideOutcome();
  lastHudJson = "";
  announceStatus(`Ruleset switched to ${RULESET_NAMES[rs]}`);
}

function setCameraModeUI(mode) {
  if (!engine) return;
  engine.set_camera_mode(mode);
  document.getElementById("camModeLabel").textContent = CAM_SHORT_NAMES[mode] || "3D";
  for (const btn of document.querySelectorAll("[data-cam]")) {
    btn.setAttribute("aria-pressed", String(Number(btn.dataset.cam) === mode));
  }
}

function refreshLevelsModal() {
  if (!engine) return;
  levelListCache = JSON.parse(engine.level_list_json());
  const hud = JSON.parse(engine.hud_state_json());
  const packType = hud.packRuleset === 1 ? "0x0003AAAC Lynx" : "0x0002AAAC MS";
  document.getElementById("packMetaLabel").textContent =
    `Pack: ${hud.pack} (${levelListCache.length} levels · ${packType}) · Solved: ${hud.solvedCount} · Score: ${hud.totalScore}`;
  updateAssetStatusUI();

  const container = document.getElementById("levelListContainer");
  container.replaceChildren();
  for (const lvl of levelListCache) {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "level-card";
    btn.dataset.current = String(lvl.index === hud.levelIndex);

    const top = document.createElement("div");
    top.className = "level-card-top";
    const topLeft = document.createElement("span");
    topLeft.textContent = `Level ${lvl.number}${lvl.password ? " · " + lvl.password : ""}`;
    top.appendChild(topLeft);

    if (lvl.solved) {
      const badge = document.createElement("span");
      badge.className = "solved-badge";
      badge.textContent = `✓ ${(lvl.bestTicks / 20).toFixed(2)}s`;
      top.appendChild(badge);
    }

    const title = document.createElement("div");
    title.className = "level-card-title";
    title.textContent = lvl.title || `Level ${lvl.number}`;

    const bottomRow = document.createElement("div");
    bottomRow.className = "level-card-row";

    const sub = document.createElement("span");
    sub.style.fontSize = "0.75rem";
    sub.style.color = "#b7c4dc";
    sub.textContent = `◈ ${lvl.chips} chips · ⏱ ${lvl.time === 0 ? "Untimed" : lvl.time + "s"}`;
    bottomRow.appendChild(sub);

    if (lvl.solved) {
      const repBtn = document.createElement("span");
      repBtn.className = "mini-replay-btn";
      repBtn.textContent = "▶ Replay";
      repBtn.title = "Watch .TWS solution replay";
      repBtn.addEventListener("click", (ev) => {
        ev.stopPropagation();
        startLevelReplay(lvl.index);
        levelsDialog.close();
      });
      bottomRow.appendChild(repBtn);
    }

    btn.append(top, title, bottomRow);
    btn.addEventListener("click", () => {
      engine.load_level(lvl.index);
      hideOutcome();
      levelsDialog.close();
    });
    container.appendChild(btn);
  }
}

function startLevelReplay(levelIndex) {
  if (!engine) return;
  const spd = REPLAY_SPEEDS[currentReplaySpeedIdx] || 1;
  if (engine.start_replay(levelIndex, spd)) {
    syncRulesetPillFromEngine();
    hideOutcome();
    lastHudJson = "";
  }
}

function hideOutcome() {
  document.getElementById("outcomeCard").hidden = true;
  lastStatus = 0;
}

function updateHud(state) {
  // 1. Only mutate DOM HUD & Canvas2D LEDs when gameplay counters/inventory actually changed (never on particle count jitter!)
  const coreSig = `${state.edition}|${state.ruleset}|${state.levelIndex}|${state.levelNumber}|${state.chips}|${state.time}|${state.untimed}|${state.totalScore}|${state.placardVisible}|${state.hintVisible}|${state.status}|${state.replayActive}|${state.twsTick}|${state.keys.join(",")}|${state.boots.join(",")}`;
  if (coreSig !== lastCoreHudSignature) {
    lastCoreHudSignature = coreSig;

    document.getElementById("hudLevelBadge").textContent = `L${state.levelNumber}`;
    document.getElementById("hudLevelTitle").textContent =
      state.title || `Level ${state.levelNumber}`;
    document.getElementById("hudChipsLeft").textContent = String(state.chips);

    const timeEl = document.getElementById("hudTimeLeft");
    const timeWrap = timeEl.closest(".time-stat");
    if (state.untimed) {
      timeEl.textContent = "∞";
      timeWrap.dataset.low = "false";
    } else {
      timeEl.textContent = String(state.time).padStart(3, "0");
      timeWrap.dataset.low = String(state.time <= 15 && state.time > 0);
    }

    const keyIds = [
      ["invKeyBlue", "cntKeyBlue", "cSlotKeyBlue", "cCntBlue"],
      ["invKeyRed", "cntKeyRed", "cSlotKeyRed", "cCntRed"],
      ["invKeyGreen", "cntKeyGreen", "cSlotKeyGreen", "cCntGreen"],
      ["invKeyYellow", "cntKeyYellow", "cSlotKeyYellow", "cCntYellow"],
    ];
    keyIds.forEach(([slotId, cntId, cSlotId, cCntId], idx) => {
      const count = state.keys[idx] || 0;
      const activeStr = String(count > 0);
      document.getElementById(slotId).dataset.active = activeStr;
      document.getElementById(cntId).textContent = idx === 2 && count > 0 ? "∞" : String(count);
      document.getElementById(cSlotId).dataset.active = activeStr;
      document.getElementById(cCntId).textContent =
        count > 1 ? String(count) : idx === 2 && count > 0 ? "∞" : "";
    });

    const bootIds = [
      ["invBootFlipper", "cSlotBootFlipper"],
      ["invBootFire", "cSlotBootFire"],
      ["invBootSkate", "cSlotBootSkate"],
      ["invBootSuction", "cSlotBootSuction"],
    ];
    bootIds.forEach(([id, cid], idx) => {
      const activeStr = String(Boolean(state.boots[idx]));
      document.getElementById(id).dataset.active = activeStr;
      document.getElementById(cid).dataset.active = activeStr;
    });

    if (state.edition !== 0) {
      const ledSig = `${state.edition}|${state.levelNumber}|${state.time}|${state.untimed}|${state.chips}|${Boolean(authenticDigitsSheetCanvas)}`;
      if (ledSig !== lastLedSignature) {
        lastLedSignature = ledSig;
        const isAmiga = state.edition === 2;
        paintLedCanvas(ledLevelCanvas, state.levelNumber, {
          untimed: false,
          highlightGreen: false,
          amiga: isAmiga,
        });
        paintLedCanvas(ledTimeCanvas, state.time, {
          untimed: state.untimed,
          highlightGreen: !state.untimed && state.time <= 15,
          amiga: isAmiga,
        });
        paintLedCanvas(ledChipsCanvas, state.chips, {
          untimed: false,
          highlightGreen: state.chips === 0,
          amiga: isAmiga,
        });
      }
      document.getElementById("classicScoreVal").textContent = String(state.totalScore);
    }

    const placard = document.getElementById("win95Placard");
    if (state.edition === 1 && state.placardVisible && state.status === 0) {
      document.getElementById("placardLevelText").textContent = `Level ${state.levelNumber}`;
      document.getElementById("placardTitleText").textContent =
        `"${(state.title || `LEVEL ${state.levelNumber}`).toUpperCase()}"`;
      const pwEl = document.getElementById("placardPwText");
      if (state.password) {
        pwEl.textContent = `Password: ${state.password}`;
        pwEl.hidden = false;
      } else {
        pwEl.hidden = true;
      }
      placard.hidden = false;
    } else {
      placard.hidden = true;
    }

    const hasHint = Boolean(state.hintVisible && state.hint);
    document.getElementById("classicInvGrid").hidden = hasHint;
    const classicHintBox = document.getElementById("classicHintBox");
    classicHintBox.hidden = !hasHint;
    if (hasHint) {
      document.getElementById("classicHintText").textContent = state.hint;
    }

    const hintBanner = document.getElementById("hintBanner");
    if (state.edition === 0 && hasHint) {
      document.getElementById("hintText").textContent = state.hint;
      hintBanner.hidden = false;
    } else {
      hintBanner.hidden = true;
    }

    appStage.dataset.ruleset = String(state.ruleset);
    document.getElementById("rulesetLabel").textContent = RULESET_NAMES[state.ruleset] || "Win95 MS";
    for (const btn of document.querySelectorAll("[data-ruleset-opt]")) {
      btn.setAttribute("aria-pressed", String(Number(btn.dataset.rulesetOpt) === state.ruleset));
    }

    const replayBar = document.getElementById("replayBar");
    if (state.replayActive) {
      document.getElementById("replayProgressText").textContent =
        `REPLAY · ${(state.twsTick / 20).toFixed(1)}s / ${(state.replayTotalTicks / 20).toFixed(1)}s`;
      replayBar.hidden = false;
    } else {
      replayBar.hidden = true;
    }
  }

  if (state.status !== lastStatus) {
    lastStatus = state.status;
    const card = document.getElementById("outcomeCard");
    const scoreLine = document.getElementById("outcomeScoreLine");
    const skipBtn = document.getElementById("outcomeSkipBtn");
    const replayBtn = document.getElementById("outcomeReplayBtn");

    if (state.status === 0) {
      card.hidden = true;
    } else {
      const won = state.status === 7;
      document.getElementById("outcomeHeading").textContent = won
        ? `Level ${state.levelNumber} Complete!`
        : state.edition === 1 && hasAuthenticExe
          ? "Chip's Challenge"
          : "Bit Was Stopped!";
      document.getElementById("outcomeBody").textContent = won
        ? `Cleared in ${state.steps} steps (${(state.twsTick / 20).toFixed(2)}s)${state.untimed ? "" : " · " + state.time + "s left"}.`
        : state.statusMessage;

      if (won) {
        scoreLine.textContent =
          `Level Bonus: +${state.levelBonus} · Time Bonus: +${state.timeBonus} · Total: ${state.totalScore}`;
        scoreLine.hidden = false;
        skipBtn.hidden = true;
        replayBtn.hidden = !state.hasSolution;
      } else {
        scoreLine.hidden = true;
        skipBtn.hidden = !state.melindaOffer;
        replayBtn.hidden = !state.hasSolution;
      }

      const primary = document.getElementById("outcomePrimaryBtn");
      primary.textContent = won ? "Next Level ▶" : "Try Again ↻";
      card.hidden = false;
    }
  }

  if (fxDialog.open) {
    document.getElementById("fxTelemetry").textContent =
      `FPS: ${currentFps} (${avgCpuMs.toFixed(2)} ms CPU) · Cloned Plumes: ${state.clonedPlumes ?? 0} · Particles: ${state.particles}`;
  }
}

// ============================================================================
// Multi-File Importer (.DAT / .CCL / .TWS / .MID / CHIPS.EXE / OBJ32_4.BMP / *.WAV)
// ============================================================================
async function applySingleAssetBytes(fileName, bytes, { persist = true, autoPlayMidi = false } = {}) {
  if (!engine) return false;
  const lower = fileName.toLowerCase();

  if (lower.endsWith(".dat") || lower.endsWith(".ccl")) {
    engine.load_dat_bytes(fileName, bytes);
    syncRulesetPillFromEngine();
    hasAuthenticDat = lower === "chips.dat" || hasAuthenticDat;
    if (persist) await idbPut("levelset", { name: fileName, bytes });
    return true;
  }

  if (lower.endsWith(".tws")) {
    engine.load_tws_bytes(bytes);
    syncRulesetPillFromEngine();
    if (persist) await idbPut("tws", { name: fileName, bytes });
    return true;
  }

  if (lower.endsWith(".mid") || lower.endsWith(".midi")) {
    midiPlayer.registerMidiBytes(fileName, bytes, { autoSelect: true });
    if (autoPlayMidi && !midiPlayer.enabled) {
      setMidiEnabled(true);
    }
    if (persist) await idbPut(`mid:${lower}`, { name: fileName, bytes });
    return true;
  }

  if (lower.endsWith(".exe") || lower.endsWith(".bmp")) {
    const metaJson = engine.load_win95_exe_or_bmp(bytes);
    const meta = JSON.parse(metaJson);
    hasAuthenticExe = true;
    if (meta.hasDigits) {
      const digitsRgba = engine.take_win95_digits_rgba();
      installAuthenticDigitsRgba(digitsRgba);
    }
    if (persist) await idbPut("exe_or_bmp", { name: fileName, bytes });
    return true;
  }

  if (lower.endsWith(".wav")) {
    const ok = synth.registerWavBytes(lower, bytes);
    if (ok && persist) {
      await idbPut(`wav:${lower}`, bytes);
    }
    return ok;
  }

  return false;
}

async function importWin95FileList(fileList, { autoSwitchToWin95 = true } = {}) {
  if (!fileList || fileList.length === 0 || !engine) return;
  let importedExeOrDat = false;
  const errors = [];

  const fileRank = (name) => (/\.(tws)$/i.test(name) ? 2 : /\.(dat|ccl)$/i.test(name) ? 1 : 0);
  const files = [...fileList].sort((a, b) => fileRank(a.name) - fileRank(b.name));

  for (const file of files) {
    try {
      const bytes = new Uint8Array(await file.arrayBuffer());
      const ok = await applySingleAssetBytes(file.name, bytes, {
        persist: true,
        autoPlayMidi: /\.(mid|midi)$/i.test(file.name),
      });
      if (ok && /\.(dat|ccl|exe|bmp)$/i.test(file.name)) {
        importedExeOrDat = true;
      }
    } catch (err) {
      errors.push(`${file.name}: ${err}`);
    }
  }

  if (importedExeOrDat && autoSwitchToWin95 && hasAuthenticExe && engine.get_edition() === 0) {
    setEditionUI(1);
  }
  hideOutcome();
  updateAssetStatusUI();
  syncMidiUI();
  if (levelsDialog.open) refreshLevelsModal();
  lastHudJson = "";

  if (errors.length > 0) {
    console.warn("Asset import warnings:", errors);
  }
}

async function restoreCachedOrLocalWin95Assets() {
  const cached = await idbGetAll();
  let restoredAny = false;

  if (cached.has("exe_or_bmp")) {
    const item = cached.get("exe_or_bmp");
    try {
      await applySingleAssetBytes(item.name, item.bytes, { persist: false });
      restoredAny = true;
    } catch (_) {}
  }
  for (const [k, v] of cached.entries()) {
    if (typeof k === "string" && k.startsWith("wav:")) {
      await applySingleAssetBytes(k.slice(4), v, { persist: false });
      restoredAny = true;
    } else if (typeof k === "string" && k.startsWith("mid:") && v) {
      try {
        await applySingleAssetBytes(v.name || k.slice(4), v.bytes || v, { persist: false });
        restoredAny = true;
      } catch (_) {}
    }
  }
  if (cached.has("levelset") && cached.get("levelset")) {
    const item = cached.get("levelset");
    try {
      await applySingleAssetBytes(item.name, item.bytes, { persist: false });
      restoredAny = true;
    } catch (_) {}
  }
  if (cached.has("tws") && cached.get("tws")) {
    const item = cached.get("tws");
    try {
      await applySingleAssetBytes(item.name, item.bytes, { persist: false });
      restoredAny = true;
    } catch (_) {}
  }

  const isLocalDev = location.hostname === "127.0.0.1" || location.hostname === "localhost";
  if (!restoredAny && isLocalDev) {
    try {
      const dirResp = await fetch("./local-win95/");
      if (dirResp.ok) {
        const html = await dirResp.text();
        const doc = new DOMParser().parseFromString(html, "text/html");
        const hrefs = [...doc.querySelectorAll("a[href]")]
          .map((a) => decodeURIComponent(a.getAttribute("href") || ""))
          .filter((h) => /\.(dat|ccl|tws|mid|midi|exe|bmp|wav)$/i.test(h) && !h.includes("/"));

        const rank = (n) => (/\.(tws)$/i.test(n) ? 2 : /\.(dat|ccl)$/i.test(n) ? 1 : 0);
        hrefs.sort((a, b) => rank(a) - rank(b));
        for (const fname of hrefs) {
          const fResp = await fetch(`./local-win95/${encodeURIComponent(fname)}`);
          if (fResp.ok) {
            const bytes = new Uint8Array(await fResp.arrayBuffer());
            await applySingleAssetBytes(fname, bytes, { persist: false });
          }
        }
      }
    } catch (_) {}
  }

  try {
    if (localStorage.getItem("bits-battle-midi-on") === "1") {
      midiPlayer.setEnabled(true);
    }
  } catch (_) {}

  syncMidiUI();
  updateAssetStatusUI();
}

function setMidiEnabled(flag) {
  unlockAllAudio();
  midiPlayer.setEnabled(flag);
  try {
    localStorage.setItem("bits-battle-midi-on", midiPlayer.enabled ? "1" : "0");
  } catch (_) {}
  const tr = midiPlayer.getCurrentTrack();
  announceStatus(midiPlayer.enabled ? `MIDI music playing: ${tr ? tr.name : ""}` : "MIDI music muted");
}

// ============================================================================
// Unified Anti-Bounce Input Arbiter (Touch D-Pad + Keyboard + Bluetooth Gamepad)
// ============================================================================
let activeDpadDir = null;
const heldKeyOrder = []; // [{ code, dir }]
let gamepadPrimaryDir = null;
let gamepadSecondaryDir = null;

function syncEngineHeldDir() {
  if (!engine) return;
  if (lastStatus !== 0) {
    engine.set_held_dirs(-1, -1, cameraRelative);
    return;
  }
  if (activeDpadDir !== null) {
    engine.set_held_dirs(activeDpadDir, -1, cameraRelative);
    return;
  }
  if (gamepadPrimaryDir !== null) {
    const sec = gamepadSecondaryDir !== null ? gamepadSecondaryDir : -1;
    engine.set_held_dirs(gamepadPrimaryDir, sec, cameraRelative);
    return;
  }
  if (heldKeyOrder.length > 0) {
    const isLynx = engine.get_ruleset() === 1;
    if (isLynx) {
      // Atari Lynx: first-held key is primary walk axis; newest perpendicular key is subordinate block-slap!
      const primary = heldKeyOrder[0].dir;
      let secondary = -1;
      for (let i = heldKeyOrder.length - 1; i >= 1; i--) {
        const cand = heldKeyOrder[i].dir;
        if (cand !== primary && (cand + primary) % 2 !== 0) {
          secondary = cand;
          break;
        }
      }
      engine.set_held_dirs(primary, secondary, cameraRelative);
    } else {
      // Win95 MS: newest-held key wins cleanly so rolling fingers around corners never overshoots!
      const newest = heldKeyOrder[heldKeyOrder.length - 1].dir;
      engine.set_held_dirs(newest, -1, cameraRelative);
    }
    return;
  }
  engine.set_held_dirs(-1, -1, cameraRelative);
}

function sendDir(dirCode) {
  if (!engine) return;
  unlockAllAudio();
  lastHudJson = "";
  if (lastStatus !== 0) {
    if (lastStatus === 7) {
      if (!engine.next_level()) engine.load_level(0);
    } else {
      engine.restart_level();
    }
    hideOutcome();
    return;
  }
  engine.press_dir(dirCode, cameraRelative);
}

function setDpadVisual(dirCode) {
  for (const b of document.querySelectorAll(".dpad-btn")) {
    b.dataset.pressed = String(dirCode !== null && Number(b.dataset.dir) === dirCode);
  }
}

function startDpadHold(dirCode) {
  if (activeDpadDir === dirCode) return;
  activeDpadDir = dirCode;
  setDpadVisual(dirCode);
  sendDir(dirCode);
  syncEngineHeldDir();
}

function stopDpadHold() {
  activeDpadDir = null;
  setDpadVisual(null);
  syncEngineHeldDir();
}

function wireDpad() {
  const cluster = document.getElementById("dpadCluster");
  let trackingPointer = null;

  const resolvePadFromPoint = (clientX, clientY) => {
    const el = document.elementFromPoint(clientX, clientY);
    const btn = el && el.closest && el.closest(".dpad-btn");
    return btn ? Number(btn.dataset.dir) : null;
  };

  cluster.addEventListener("contextmenu", (e) => e.preventDefault());

  cluster.addEventListener("pointerdown", (e) => {
    const dir = resolvePadFromPoint(e.clientX, e.clientY);
    if (dir === null) return;
    e.preventDefault();
    trackingPointer = e.pointerId;
    cluster.setPointerCapture(e.pointerId);
    startDpadHold(dir);
  });

  cluster.addEventListener("pointermove", (e) => {
    if (e.pointerId !== trackingPointer) return;
    const dir = resolvePadFromPoint(e.clientX, e.clientY);
    if (dir !== null && dir !== activeDpadDir) {
      startDpadHold(dir);
    }
  });

  const endPointer = (e) => {
    if (e.pointerId === trackingPointer) {
      trackingPointer = null;
      stopDpadHold();
    }
  };
  cluster.addEventListener("pointerup", endPointer);
  cluster.addEventListener("pointercancel", endPointer);
}

// ============================================================================
// W3C Gamepad API: Bluetooth & USB Controller Support (Xbox / PS / Switch / 8BitDo)
// ============================================================================
const STICK_ENGAGE = 0.48;
const STICK_RELEASE = 0.30;
let connectedGamepadName = "";
let stickLatchedX = 0; // -1, 0, +1
let stickLatchedY = 0; // -1, 0, +1
const prevGamepadButtons = new Array(18).fill(false);
let syntheticGamepadOverride = null; // Optional deterministic QA test injection

function cleanControllerName(rawId) {
  if (!rawId) return "Controller";
  return rawId.replace(/\s*\([^)]*Vendor[^)]*\)\s*/gi, "").trim().slice(0, 34) || "Controller";
}

function updateGamepadBadgeUI(name) {
  const clean = name ? cleanControllerName(name) : "";
  if (clean === connectedGamepadName) return;
  connectedGamepadName = clean;

  const connected = Boolean(clean);
  const badgeBtn = document.getElementById("gamepadBadgeBtn");
  const badgeLbl = document.getElementById("gamepadBadgeLabel");
  const menuBox = document.getElementById("menuGamepadStatus");
  const fxCard = document.getElementById("fxGamepadCard");
  const fxTitle = document.getElementById("fxGamepadTitle");

  badgeBtn.dataset.connected = String(connected);
  appMenuBtn.dataset.padConnected = String(connected);

  if (connected) {
    badgeLbl.textContent = clean.length > 12 ? clean.split(" ")[0] : clean;
    badgeBtn.title = `Connected: ${clean}`;
    menuBox.dataset.connected = "true";
    menuBox.textContent = `🎮 Connected: ${clean}`;
    fxCard.dataset.connected = "true";
    fxTitle.textContent = `🎮 Connected: ${clean}`;
    announceStatus(`Controller connected: ${clean}`);
  } else {
    badgeLbl.textContent = "Pad";
    badgeBtn.title = "No controller detected — press any button on a paired Bluetooth or USB controller";
    menuBox.dataset.connected = "false";
    menuBox.textContent = "🎮 Bluetooth / USB Controller: Press any button to pair";
    fxCard.dataset.connected = "false";
    fxTitle.textContent = "🎮 Bluetooth / USB Controller: Standby";
  }
}

function readActiveGamepad() {
  if (syntheticGamepadOverride) return syntheticGamepadOverride;
  if (typeof navigator.getGamepads !== "function") return null;
  const pads = navigator.getGamepads();
  if (!pads) return null;
  for (const gp of pads) {
    if (gp && gp.connected) return gp;
  }
  return null;
}

function pollGamepad(dt) {
  const gp = readActiveGamepad();
  if (!gp) {
    if (connectedGamepadName) updateGamepadBadgeUI("");
    if (gamepadPrimaryDir !== null || gamepadSecondaryDir !== null) {
      gamepadPrimaryDir = null;
      gamepadSecondaryDir = null;
      setDpadVisual(activeDpadDir);
      syncEngineHeldDir();
    }
    return;
  }

  updateGamepadBadgeUI(gp.id || "Bluetooth Controller");

  const btnPressed = (idx) => {
    const b = gp.buttons && gp.buttons[idx];
    if (!b) return false;
    return typeof b === "object" ? Boolean(b.pressed || b.value > 0.55) : Boolean(b);
  };
  const btnValue = (idx) => {
    const b = gp.buttons && gp.buttons[idx];
    if (!b) return 0;
    return typeof b === "object" ? Number(b.value || (b.pressed ? 1 : 0)) : Number(b);
  };
  const justPressed = (idx) => btnPressed(idx) && !prevGamepadButtons[idx];

  const modalOpen = levelsDialog.open || fxDialog.open;

  // Edge-triggered controller face / shoulder / menu buttons
  if (justPressed(9)) {
    // Start / Options: Toggle Levels dialog
    unlockAllAudio();
    if (levelsDialog.open) levelsDialog.close();
    else {
      if (fxDialog.open) fxDialog.close();
      openLevelsModal();
    }
  } else if (justPressed(1) && (modalOpen || appMenuPopover.matches(":popover-open"))) {
    // B / Circle closes open dialog or quick popover
    if (levelsDialog.open) levelsDialog.close();
    else if (fxDialog.open) fxDialog.close();
    else if (appMenuPopover.matches(":popover-open")) appMenuPopover.hidePopover();
  } else if (!modalOpen) {
    if (justPressed(0)) {
      // A / Cross: Confirm outcome or dismiss Win95 placard
      unlockAllAudio();
      if (lastStatus !== 0) {
        document.getElementById("outcomePrimaryBtn").click();
      } else {
        engine?.dismiss_placard();
        lastHudJson = "";
      }
    } else if (justPressed(1) && lastStatus !== 0) {
      // B / Circle on outcome card: Retry level
      engine?.restart_level();
      hideOutcome();
    } else if (justPressed(3)) {
      // Y / Triangle: Quick Restart
      unlockAllAudio();
      engine?.restart_level();
      hideOutcome();
    } else if (justPressed(2)) {
      // X / Square: Cycle 3D Camera (in 3D) or toggle Ruleset (in Classic)
      unlockAllAudio();
      if (engine && engine.get_edition() === 0) {
        setCameraModeUI((engine.get_camera_mode() + 1) % 4);
      } else if (engine) {
        setRulesetUI(engine.get_ruleset() === 0 ? 1 : 0);
      }
    } else if (justPressed(4)) {
      // L1 / LB: Prev Level
      if (engine?.prev_level()) hideOutcome();
    } else if (justPressed(5)) {
      // R1 / RB: Next Level
      if (engine?.next_level()) hideOutcome();
    } else if (justPressed(8)) {
      // Select / Back / Share: Cycle Edition (3D -> Win95 -> Amiga)
      if (engine) setEditionUI((engine.get_edition() + 1) % 3);
    }

    // Continuous 3D Right-Stick Orbit & L2/R2 Trigger Zoom
    if (engine && engine.get_edition() === 0) {
      const rx = (gp.axes && gp.axes[2]) || 0;
      const ry = (gp.axes && gp.axes[3]) || 0;
      if (Math.hypot(rx, ry) > 0.18) {
        engine.orbit_camera(-rx * dt * 2.3, ry * dt * 1.6);
      }
      const l2 = btnValue(6);
      const r2 = btnValue(7);
      if (l2 > 0.15) engine.zoom_camera(1 + l2 * dt * 0.95);
      if (r2 > 0.15) engine.zoom_camera(1 - r2 * dt * 0.78);
    }

    // D-Pad (12=Up->0, 14=Left->1, 13=Down->2, 15=Right->3) + Hysteresis Left Stick (axes[0..1])
    const lx = (gp.axes && gp.axes[0]) || 0;
    const ly = (gp.axes && gp.axes[1]) || 0;

    if (stickLatchedX === 0) {
      if (lx >= STICK_ENGAGE) stickLatchedX = 1;
      else if (lx <= -STICK_ENGAGE) stickLatchedX = -1;
    } else if (Math.abs(lx) < STICK_RELEASE) {
      stickLatchedX = 0;
    }

    if (stickLatchedY === 0) {
      if (ly >= STICK_ENGAGE) stickLatchedY = 1;
      else if (ly <= -STICK_ENGAGE) stickLatchedY = -1;
    } else if (Math.abs(ly) < STICK_RELEASE) {
      stickLatchedY = 0;
    }

    const activeDirs = [];
    if (btnPressed(12)) activeDirs.push(0);
    if (btnPressed(14)) activeDirs.push(1);
    if (btnPressed(13)) activeDirs.push(2);
    if (btnPressed(15)) activeDirs.push(3);

    if (activeDirs.length === 0) {
      // Order dominant stick axis first so primary walk vs Lynx perpendicular slap is intuitive
      const horizDir = stickLatchedX > 0 ? 3 : stickLatchedX < 0 ? 1 : null;
      const vertDir = stickLatchedY > 0 ? 2 : stickLatchedY < 0 ? 0 : null;
      if (horizDir !== null && vertDir !== null) {
        if (Math.abs(lx) >= Math.abs(ly)) activeDirs.push(horizDir, vertDir);
        else activeDirs.push(vertDir, horizDir);
      } else if (horizDir !== null) {
        activeDirs.push(horizDir);
      } else if (vertDir !== null) {
        activeDirs.push(vertDir);
      }
    }

    let nextPrimary = activeDirs.length > 0 ? activeDirs[0] : null;
    let nextSecondary = null;

    // Preserve already-held primary when rolling into a second perpendicular direction (Lynx Block Slap!)
    if (
      gamepadPrimaryDir !== null &&
      activeDirs.includes(gamepadPrimaryDir) &&
      engine?.get_ruleset() === 1
    ) {
      nextPrimary = gamepadPrimaryDir;
      const perp = activeDirs.find((d) => d !== nextPrimary && (d + nextPrimary) % 2 !== 0);
      nextSecondary = perp ?? null;
    } else if (nextPrimary !== null && activeDirs.length > 1) {
      const perp = activeDirs.find((d) => d !== nextPrimary && (d + nextPrimary) % 2 !== 0);
      nextSecondary = perp ?? null;
    }

    if (nextPrimary !== gamepadPrimaryDir || nextSecondary !== gamepadSecondaryDir) {
      const prevPrimary = gamepadPrimaryDir;
      gamepadPrimaryDir = nextPrimary;
      gamepadSecondaryDir = nextSecondary;
      if (activeDpadDir === null) {
        setDpadVisual(gamepadPrimaryDir);
      }
      if (nextPrimary !== null && nextPrimary !== prevPrimary) {
        sendDir(nextPrimary);
      }
      syncEngineHeldDir();
    }
  }

  for (let i = 0; i < prevGamepadButtons.length; i++) {
    prevGamepadButtons[i] = btnPressed(i);
  }
}

window.addEventListener("gamepadconnected", (e) => {
  if (e.gamepad) updateGamepadBadgeUI(e.gamepad.id);
});
window.addEventListener("gamepaddisconnected", () => {
  const still = readActiveGamepad();
  updateGamepadBadgeUI(still ? still.id : "");
});

// ============================================================================
// Canvas Gestures: Tap-to-Walk (3D, Win95 & Amiga!), Swipe, Pinch & 3D Orbit
// ============================================================================
function wireCanvasGestures() {
  const pointers = new Map();
  let gestureStart = null;
  let lastPinchDist = null;
  let lastMid = null;
  let movedFar = false;

  document.getElementById("win95Placard").addEventListener("click", () => {
    engine?.dismiss_placard();
    lastHudJson = "";
  });

  canvas.addEventListener("contextmenu", (e) => e.preventDefault());

  canvas.addEventListener("pointerdown", (e) => {
    unlockAllAudio();
    canvas.setPointerCapture(e.pointerId);
    pointers.set(e.pointerId, { x: e.clientX, y: e.clientY });

    if (pointers.size === 1) {
      gestureStart = {
        x: e.clientX,
        y: e.clientY,
        lastX: e.clientX,
        lastY: e.clientY,
        button: e.button,
        swiped: false,
      };
      movedFar = false;
    } else if (pointers.size === 2) {
      const pts = [...pointers.values()];
      lastPinchDist = Math.hypot(pts[0].x - pts[1].x, pts[0].y - pts[1].y);
      lastMid = { x: (pts[0].x + pts[1].x) * 0.5, y: (pts[0].y + pts[1].y) * 0.5 };
      movedFar = true;
    }
  });

  canvas.addEventListener("pointermove", (e) => {
    if (!pointers.has(e.pointerId) || !engine) return;
    pointers.set(e.pointerId, { x: e.clientX, y: e.clientY });
    const isModern3D = engine.get_edition() === 0;

    if (pointers.size === 2 && isModern3D) {
      const pts = [...pointers.values()];
      const dist = Math.hypot(pts[0].x - pts[1].x, pts[0].y - pts[1].y);
      const mid = { x: (pts[0].x + pts[1].x) * 0.5, y: (pts[0].y + pts[1].y) * 0.5 };
      if (lastPinchDist && dist > 8) {
        engine.zoom_camera(lastPinchDist / dist);
      }
      if (lastMid) {
        engine.orbit_camera(-(mid.x - lastMid.x) * 0.007, (mid.y - lastMid.y) * 0.005);
      }
      lastPinchDist = dist;
      lastMid = mid;
      return;
    }

    if (pointers.size === 1 && gestureStart) {
      const dx = e.clientX - gestureStart.lastX;
      const dy = e.clientY - gestureStart.lastY;
      const totalDx = e.clientX - gestureStart.x;
      const totalDy = e.clientY - gestureStart.y;

      if (Math.hypot(totalDx, totalDy) > 10) movedFar = true;

      if (isModern3D && (gestureStart.button === 2 || e.shiftKey || dragOrbitMode)) {
        engine.orbit_camera(-dx * 0.0075, dy * 0.0055);
      } else if (!gestureStart.swiped && Math.hypot(totalDx, totalDy) > 30) {
        gestureStart.swiped = true;
        if (Math.abs(totalDx) > Math.abs(totalDy)) {
          sendDir(totalDx > 0 ? 3 : 1);
        } else {
          sendDir(totalDy > 0 ? 2 : 0);
        }
      }
      gestureStart.lastX = e.clientX;
      gestureStart.lastY = e.clientY;
    }
  });

  const onUp = (e) => {
    if (!pointers.has(e.pointerId)) return;
    pointers.delete(e.pointerId);
    if (pointers.size < 2) {
      lastPinchDist = null;
      lastMid = null;
    }
    if (pointers.size === 0 && gestureStart && !movedFar && gestureStart.button === 0 && engine) {
      const rect = canvas.getBoundingClientRect();
      const ndcX = ((e.clientX - rect.left) / Math.max(rect.width, 1)) * 2 - 1;
      const ndcY = 1 - ((e.clientY - rect.top) / Math.max(rect.height, 1)) * 2;
      engine.tap_canvas(ndcX, ndcY);
    }
    if (pointers.size === 0) gestureStart = null;
  };

  canvas.addEventListener("pointerup", onUp);
  canvas.addEventListener("pointercancel", onUp);

  canvas.addEventListener(
    "wheel",
    (e) => {
      if (!engine || engine.get_edition() !== 0) return;
      e.preventDefault();
      engine.zoom_camera(e.deltaY > 0 ? 1.08 : 0.925);
    },
    { passive: false }
  );
}

// ============================================================================
// Keyboard, MD3 Top App Bar, Popover Menu, MIDI Controls & Drag-and-Drop
// ============================================================================
function openLevelsModal() {
  if (appMenuPopover.matches(":popover-open")) appMenuPopover.hidePopover();
  engine?.set_paused(true);
  heldKeyOrder.length = 0;
  syncEngineHeldDir();
  refreshLevelsModal();
  levelsDialog.showModal();
}

function openFxModal() {
  if (appMenuPopover.matches(":popover-open")) appMenuPopover.hidePopover();
  engine?.set_paused(true);
  heldKeyOrder.length = 0;
  syncEngineHeldDir();
  fxDialog.showModal();
  lastHudJson = "";
}

function wireKeyboardAndUI() {
  wireToolbarFocusgroupFallback(document.getElementById("topAppBar"));

  // Sync aria-expanded + viewport coordinate fallback for #appMenuPopover
  appMenuPopover.addEventListener("toggle", ({ newState }) => {
    const isOpen = newState === "open";
    appMenuBtn.setAttribute("aria-expanded", String(isOpen));
    if (isOpen && !CSS.supports("position-area", "block-end")) {
      const t = appMenuBtn.getBoundingClientRect();
      const m = appMenuPopover.getBoundingClientRect();
      const below = t.bottom + 6 + m.height <= window.innerHeight;
      appMenuPopover.style.top = `${Math.max(6, below ? t.bottom + 6 : t.top - m.height - 6)}px`;
      appMenuPopover.style.left = `${Math.max(8, Math.min(t.right - m.width, window.innerWidth - m.width - 8))}px`;
    }
  });

  // Release button focus on pointer click inside #topAppBar (except popover trigger) so arrow keys immediately control Bit!
  document.getElementById("topAppBar").addEventListener("click", (e) => {
    if (e.detail > 0) {
      const btn = e.target && e.target.closest && e.target.closest("button");
      if (btn && btn.id !== "appMenuBtn" && !btn.closest("#appMenuPopover")) {
        btn.blur();
      }
    }
  });

  window.addEventListener("keydown", (e) => {
    if (levelsDialog.open || fxDialog.open) return;
    if (e.target && ["INPUT", "TEXTAREA", "SELECT"].includes(e.target.tagName)) return;
    // Only reserve Left/Right/Home/End for toolbar roving when a toolbar button has keyboard :focus-visible
    const keyboardInToolbar =
      e.target &&
      e.target.closest &&
      e.target.closest("#topAppBar") &&
      !e.target.closest("#appMenuPopover") &&
      e.target.matches &&
      e.target.matches(":focus-visible");

    const key = e.key;
    let dir = null;
    if (!(keyboardInToolbar && (key === "ArrowLeft" || key === "ArrowRight"))) {
      if (key === "ArrowUp" || key === "w" || key === "W") dir = 0;
      else if (key === "ArrowLeft" || key === "a" || key === "A") dir = 1;
      else if (key === "ArrowDown" || key === "s" || key === "S") dir = 2;
      else if (key === "ArrowRight" || key === "d" || key === "D") dir = 3;
    }

    if (dir !== null) {
      e.preventDefault();
      if (e.repeat) return; // OS key-repeat never re-fires discrete press_dir!
      const code = e.code || key;
      if (!heldKeyOrder.some((k) => k.code === code)) {
        heldKeyOrder.push({ code, dir });
        sendDir(dir);
        syncEngineHeldDir();
      }
      return;
    }

    if (e.repeat) return;

    if (key === "r" || key === "R") {
      engine?.restart_level();
      hideOutcome();
    } else if (key === "c" || key === "C") {
      if (engine && engine.get_edition() === 0) {
        setCameraModeUI((engine.get_camera_mode() + 1) % 4);
      }
    } else if (key === "e" || key === "E") {
      if (engine) setEditionUI((engine.get_edition() + 1) % 3);
    } else if (["1", "2", "3", "4"].includes(key) && engine?.get_edition() === 0) {
      setCameraModeUI(Number(key) - 1);
    } else if (key === "m" || key === "M") {
      toggleSound();
    } else if (key === "b" || key === "B") {
      setMidiEnabled(!midiPlayer.enabled);
    } else if (key === "n" || key === "N") {
      unlockAllAudio();
      midiPlayer.nextTrack();
    } else if ((key === "Enter" || key === " ") && lastStatus !== 0 && !keyboardInToolbar) {
      e.preventDefault();
      document.getElementById("outcomePrimaryBtn").click();
    }
  });

  window.addEventListener("keyup", (e) => {
    const code = e.code || e.key;
    const idx = heldKeyOrder.findIndex((k) => k.code === code || k.code === e.key);
    if (idx !== -1) {
      heldKeyOrder.splice(idx, 1);
      syncEngineHeldDir();
    }
  });

  window.addEventListener("blur", () => {
    heldKeyOrder.length = 0;
    stopDpadHold();
  });

  // MD3 Edition Segmented Button
  for (const btn of document.querySelectorAll("[data-edition-btn]")) {
    btn.addEventListener("click", () => setEditionUI(Number(btn.dataset.editionBtn)));
  }

  // Ruleset chip & popover segmented buttons
  document.getElementById("rulesetToggleBtn").addEventListener("click", () => {
    if (!engine) return;
    setRulesetUI(engine.get_ruleset() === 0 ? 1 : 0);
  });
  for (const btn of document.querySelectorAll("[data-ruleset-opt]")) {
    btn.addEventListener("click", () => setRulesetUI(Number(btn.dataset.rulesetOpt)));
  }

  const toggleSound = () => {
    synth.enabled = !synth.enabled;
    if (synth.enabled) synth.unlock();
    const icon = synth.enabled ? "🔊" : "🔇";
    document.getElementById("soundBtn").setAttribute("aria-pressed", String(synth.enabled));
    document.getElementById("menuSfxToggleBtn").setAttribute("aria-pressed", String(synth.enabled));
    document.getElementById("soundIcon").textContent = icon;
    document.getElementById("classicSoundBtn").textContent = icon;
  };

  const toggleMusic = () => setMidiEnabled(!midiPlayer.enabled);

  document.getElementById("musicBtn").addEventListener("click", toggleMusic);
  document.getElementById("menuMusicToggleBtn").addEventListener("click", toggleMusic);
  document.getElementById("classicMusicBtn").addEventListener("click", toggleMusic);

  document.getElementById("midiNextTrackBtn").addEventListener("click", () => {
    unlockAllAudio();
    midiPlayer.nextTrack();
    if (!midiPlayer.enabled) setMidiEnabled(true);
  });
  document.getElementById("midiTrackSelect").addEventListener("change", (e) => {
    unlockAllAudio();
    midiPlayer.selectTrack(Number(e.target.value) || 0, { autoplay: midiPlayer.enabled });
  });

  document.getElementById("soundBtn").addEventListener("click", toggleSound);
  document.getElementById("menuSfxToggleBtn").addEventListener("click", toggleSound);
  document.getElementById("classicSoundBtn").addEventListener("click", toggleSound);

  document.getElementById("openLevelsBtn").addEventListener("click", openLevelsModal);
  document.getElementById("menuLevelsBtn").addEventListener("click", openLevelsModal);
  document.getElementById("classicLevelsMenuBtn").addEventListener("click", openLevelsModal);

  const triggerFilePicker = () => {
    if (appMenuPopover.matches(":popover-open")) appMenuPopover.hidePopover();
    document.getElementById("datFileInput").click();
  };
  document.getElementById("quickImportBtn").addEventListener("click", triggerFilePicker);
  document.getElementById("classicImportMenuBtn").addEventListener("click", triggerFilePicker);

  document.getElementById("gamepadBadgeBtn").addEventListener("click", openFxModal);
  document.getElementById("openFxBtn").addEventListener("click", openFxModal);
  document.getElementById("classicSettingsBtn").addEventListener("click", openFxModal);

  const doRestart = () => {
    engine?.restart_level();
    hideOutcome();
    announceStatus("Level restarted");
  };
  document.getElementById("restartBtn").addEventListener("click", doRestart);
  document.getElementById("classicRestartMenuBtn").addEventListener("click", doRestart);

  const doPrev = () => {
    if (engine?.prev_level()) hideOutcome();
  };
  const doNext = () => {
    if (engine?.next_level()) hideOutcome();
  };
  document.getElementById("prevLevelBarBtn").addEventListener("click", doPrev);
  document.getElementById("nextLevelBarBtn").addEventListener("click", doNext);
  document.getElementById("menuPrevBtn").addEventListener("click", doPrev);
  document.getElementById("menuNextBtn").addEventListener("click", doNext);
  document.getElementById("classicPrevMenuBtn").addEventListener("click", doPrev);
  document.getElementById("classicNextMenuBtn").addEventListener("click", doNext);

  document.getElementById("menuCamCycleBtn").addEventListener("click", () => {
    if (!engine) return;
    setCameraModeUI((engine.get_camera_mode() + 1) % 4);
  });

  for (const btn of document.querySelectorAll("[data-cam]")) {
    btn.addEventListener("click", () => setCameraModeUI(Number(btn.dataset.cam)));
  }

  const orbitBtn = document.getElementById("dragOrbitToggle");
  orbitBtn.addEventListener("click", () => {
    dragOrbitMode = !dragOrbitMode;
    orbitBtn.setAttribute("aria-pressed", String(dragOrbitMode));
  });

  // Outcome buttons (including Melinda Skip!)
  document.getElementById("outcomePrimaryBtn").addEventListener("click", () => {
    if (!engine) return;
    if (lastStatus === 7) {
      if (!engine.next_level()) engine.load_level(0);
    } else {
      engine.restart_level();
    }
    hideOutcome();
  });
  document.getElementById("outcomeRetryBtn").addEventListener("click", () => {
    engine?.restart_level();
    hideOutcome();
  });
  document.getElementById("outcomeReplayBtn").addEventListener("click", () => {
    if (!engine) return;
    const st = JSON.parse(engine.hud_state_json());
    startLevelReplay(st.levelIndex);
  });
  document.getElementById("outcomeSkipBtn").addEventListener("click", () => {
    if (!engine) return;
    if (!engine.next_level()) engine.load_level(0);
    hideOutcome();
  });

  document.getElementById("replaySpeedBtn").addEventListener("click", () => {
    currentReplaySpeedIdx = (currentReplaySpeedIdx + 1) % REPLAY_SPEEDS.length;
    const spd = REPLAY_SPEEDS[currentReplaySpeedIdx];
    document.getElementById("replaySpeedBtn").textContent = `${spd}×`;
    engine?.set_replay_speed(spd);
  });

  document.getElementById("replayStopBtn").addEventListener("click", () => {
    engine?.stop_replay();
    hideOutcome();
    lastHudJson = "";
  });

  levelsDialog.addEventListener("close", () => {
    levelsDialog.returnValue = "";
    engine?.set_paused(false);
  });

  fxDialog.addEventListener("close", () => {
    fxDialog.returnValue = "";
    engine?.set_paused(false);
  });

  const syncFxFlags = () => {
    if (!engine) return;
    engine.set_fx_options(
      document.getElementById("chkFog").checked,
      document.getElementById("chkParticles").checked,
      document.getElementById("chkLiquids").checked,
      document.getElementById("chkDecals").checked
    );
  };
  for (const id of ["chkFog", "chkParticles", "chkLiquids", "chkDecals"]) {
    document.getElementById(id).addEventListener("change", syncFxFlags);
  }
  document.getElementById("chkCamRelative").addEventListener("change", (e) => {
    cameraRelative = e.target.checked;
  });
  document.getElementById("chkShowDpad").addEventListener("change", (e) => {
    document.getElementById("dpadCluster").hidden = !e.target.checked;
    requestAnimationFrame(() => syncCanvasSize());
  });

  document.getElementById("zoomInBtn").addEventListener("click", () => engine?.zoom_camera(0.85));
  document.getElementById("zoomOutBtn").addEventListener("click", () => engine?.zoom_camera(1.18));
  document.getElementById("resetCamBtn").addEventListener("click", () => engine?.reset_camera_view());

  // Multi-file Importer (<input type="file" multiple>)
  document.getElementById("datFileInput").addEventListener("change", (e) => {
    if (e.target.files && e.target.files.length > 0) {
      importWin95FileList(e.target.files);
    }
    e.target.value = "";
  });

  document.getElementById("restoreShowcaseBtn").addEventListener("click", async () => {
    engine?.load_builtin_showcase();
    hasAuthenticDat = false;
    await idbPut("levelset", null);
    hideOutcome();
    refreshLevelsModal();
  });

  document.getElementById("clearWin95AssetsBtn").addEventListener("click", async () => {
    await idbClearAll();
    engine?.restore_cleanroom_win95_atlas();
    engine?.load_builtin_showcase();
    authenticDigitsSheetCanvas = null;
    synth.clearWavs();
    midiPlayer.clearUserTracks();
    hasAuthenticDat = false;
    hasAuthenticExe = false;
    setEditionUI(engine?.get_edition() ?? 0);
    hideOutcome();
    refreshLevelsModal();
  });

  document.getElementById("exportCclBtn").addEventListener("click", () => {
    if (!engine) return;
    const bytes = engine.export_levelset_bytes();
    const blob = new Blob([bytes], { type: "application/octet-stream" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = "bits-battle-showcase.ccl";
    a.click();
    URL.revokeObjectURL(url);
  });

  document.getElementById("exportTwsBtn").addEventListener("click", () => {
    if (!engine) return;
    const bytes = engine.export_tws_bytes();
    const blob = new Blob([bytes], { type: "application/octet-stream" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = "bits-battle-solutions.tws";
    a.click();
    URL.revokeObjectURL(url);
  });

  document.getElementById("verifyTwsBtn").addEventListener("click", () => {
    if (!engine) return;
    const res = JSON.parse(engine.verify_loaded_tws_json());
    const metaEl = document.getElementById("packMetaLabel");
    if (res.matched === 0) {
      metaEl.textContent = "No .TWS solutions recorded or loaded yet — clear a level or import a .TWS file first!";
    } else {
      metaEl.textContent =
        `⚡ Verified .TWS (${RULESET_NAMES[res.ruleset]}): ${res.passed} / ${res.matched} passed (${res.failed} failed)`;
    }
  });

  const goPasswordOrNumber = () => {
    if (!engine) return;
    const q = document.getElementById("passwordInput").value.trim().toUpperCase();
    if (!q) return;
    const asNum = Number(q);
    const match = levelListCache.find(
      (l) =>
        (Number.isInteger(asNum) && l.number === asNum) ||
        (l.password && l.password.toUpperCase() === q)
    );
    if (match) {
      engine.load_level(match.index);
      document.getElementById("passwordInput").value = "";
      hideOutcome();
      levelsDialog.close();
    }
  };
  document.getElementById("passwordGoBtn").addEventListener("click", goPasswordOrNumber);
  document.getElementById("passwordInput").addEventListener("keydown", (e) => {
    if (e.key === "Enter") goPasswordOrNumber();
  });

  // Multi-file & Folder Drag-and-Drop anywhere on window
  window.addEventListener("dragover", (e) => e.preventDefault());
  window.addEventListener("drop", async (e) => {
    e.preventDefault();
    const items = e.dataTransfer?.items;
    if (items && items.length > 0 && items[0].webkitGetAsEntry) {
      const collected = [];
      const walkEntry = (entry) =>
        new Promise((resolve) => {
          if (!entry) return resolve();
          if (entry.isFile) {
            entry.file((f) => {
              collected.push(f);
              resolve();
            }, () => resolve());
          } else if (entry.isDirectory) {
            const reader = entry.createReader();
            const readBatch = () => {
              reader.readEntries(async (entries) => {
                if (!entries.length) return resolve();
                for (const sub of entries) await walkEntry(sub);
                readBatch();
              }, () => resolve());
            };
            readBatch();
          } else {
            resolve();
          }
        });
      const entries = [...items].map((it) => it.webkitGetAsEntry()).filter(Boolean);
      for (const ent of entries) await walkEntry(ent);
      if (collected.length > 0) {
        await importWin95FileList(collected);
        return;
      }
    }

    const files = e.dataTransfer?.files;
    if (files && files.length > 0) {
      await importWin95FileList(files);
    }
  });
}

async function boot() {
  if (!("gpu" in navigator)) {
    bootMessage.textContent =
      "WebGPU is not enabled in this browser. Open in Chrome, Edge, or Safari 18+ with WebGPU enabled.";
    return;
  }

  try {
    await init("./pkg/bits_battle_bg.wasm");
    syncCanvasSize();
    engine = await BitsBattleEngine.create(
      canvas,
      lastPixelW || canvas.width,
      lastPixelH || canvas.height
    );
    syncMidiUI();
    await restoreCachedOrLocalWin95Assets();
    bootOverlay.hidden = true;

    wireDpad();
    wireCanvasGestures();
    wireKeyboardAndUI();

    const ro = new ResizeObserver(() => syncCanvasSize());
    ro.observe(canvas);

    // Expose read-only & QA diagnostics hook for verification
    window.__bitsBattle = {
      getState: () => JSON.parse(engine.hud_state_json()),
      setEdition: (ed) => setEditionUI(ed),
      setRuleset: (rs) => setRulesetUI(rs),
      setCamera: (m) => setCameraModeUI(m),
      loadLevel: (i) => {
        engine.load_level(i);
        hideOutcome();
      },
      stepDir: (d) => sendDir(d),
      holdDir: (d) => {
        if (d === null || d < 0) stopDpadHold();
        else startDpadHold(d);
      },
      getMidiState: () => ({
        enabled: midiPlayer.enabled,
        playing: midiPlayer.playing,
        trackIndex: midiPlayer.currentTrackIndex,
        trackName: midiPlayer.getCurrentTrack()?.name || "",
        trackCount: midiPlayer.tracks.length,
      }),
      toggleMidi: () => {
        setMidiEnabled(!midiPlayer.enabled);
        return midiPlayer.enabled;
      },
      nextMidiTrack: () => {
        midiPlayer.nextTrack();
        return midiPlayer.getCurrentTrack()?.name || "";
      },
      getPerfStats: () => ({
        fps: currentFps,
        avgCpuMs: Number(avgCpuMs.toFixed(3)),
        state: JSON.parse(engine.hud_state_json()),
      }),
      setSyntheticGamepad: (pad) => {
        syntheticGamepadOverride = pad;
      },
    };

    let lastTime = performance.now();
    const frame = (now) => {
      const dt = Math.min((now - lastTime) * 0.001, 0.1);
      lastTime = now;

      fpsFrames += 1;
      fpsAccum += dt;
      if (fpsAccum >= 0.5) {
        currentFps = Math.round(fpsFrames / fpsAccum);
        fpsFrames = 0;
        fpsAccum = 0;
      }

      pollGamepad(dt);
      const tCpu0 = performance.now();
      engine.tick_and_render(dt);
      const cpuElapsed = performance.now() - tCpu0;
      avgCpuMs = avgCpuMs * 0.88 + cpuElapsed * 0.12;

      const sfx = engine.drain_sfx();
      for (let i = 0; i < sfx.length; i++) synth.play(sfx[i]);

      hudPollAccum += dt;
      if (lastHudJson === "" || sfx.length > 0 || hudPollAccum >= 0.066) {
        hudPollAccum = 0;
        const hudJson = engine.hud_state_json();
        if (hudJson !== lastHudJson || fxDialog.open) {
          lastHudJson = hudJson;
          updateHud(JSON.parse(hudJson));
        }
      }

      requestAnimationFrame(frame);
    };
    requestAnimationFrame(frame);
  } catch (err) {
    console.error("Bit's Battle boot error:", err);
    bootMessage.textContent = `WebGPU initialization error: ${err}`;
  }
}

boot();
