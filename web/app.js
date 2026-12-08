import init, { BitsBattleEngine } from "./pkg/bits_battle.js";

// Safari progressive enhancement fallback for <dialog closedby="any"> light-dismiss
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

// Lightweight WebAudio Synthesizer for all 15 MSCC CHIPS.EXE SoundEffect IDs
class MsccSynth {
  constructor() {
    this.ctx = null;
    this.enabled = true;
  }

  unlock() {
    if (!this.enabled) return;
    if (!this.ctx) {
      const AC = window.AudioContext || window.webkitAudioContext;
      if (AC) this.ctx = new AC();
    }
    if (this.ctx && this.ctx.state === "suspended") {
      this.ctx.resume().catch(() => {});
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

const synth = new MsccSynth();
const CAM_SHORT_NAMES = ["3D", "2D", "CHS", "1P"];

const canvas = document.getElementById("gpuCanvas");
const bootOverlay = document.getElementById("bootOverlay");
const bootMessage = document.getElementById("bootMessage");
const levelsDialog = document.getElementById("levelsDialog");
const fxDialog = document.getElementById("fxDialog");

let engine = null;
let lastHudJson = "";
let lastStatus = 0;
let cameraRelative = true;
let dragOrbitMode = false;
let levelListCache = [];

// FPS counter
let fpsFrames = 0;
let fpsAccum = 0;
let currentFps = 60;

function computeCanvasPixels() {
  const dpr = Math.min(window.devicePixelRatio || 1, 2);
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

function setCameraModeUI(mode) {
  if (!engine) return;
  engine.set_camera_mode(mode);
  document.getElementById("camModeLabel").textContent = CAM_SHORT_NAMES[mode] || "3D";
  for (const btn of document.querySelectorAll(".cam-pill[data-cam]")) {
    btn.setAttribute("aria-pressed", String(Number(btn.dataset.cam) === mode));
  }
}

function refreshLevelsModal() {
  if (!engine) return;
  levelListCache = JSON.parse(engine.level_list_json());
  const hud = JSON.parse(engine.hud_state_json());
  document.getElementById("packMetaLabel").textContent =
    `Active Pack: ${hud.pack} (${levelListCache.length} levels)`;

  const container = document.getElementById("levelListContainer");
  container.replaceChildren();
  for (const lvl of levelListCache) {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "level-card";
    btn.dataset.current = String(lvl.index === hud.levelIndex);

    const top = document.createElement("div");
    top.className = "level-card-top";
    top.textContent = `Level ${lvl.number}${lvl.password ? " · " + lvl.password : ""}`;

    const title = document.createElement("div");
    title.className = "level-card-title";
    title.textContent = lvl.title || `Level ${lvl.number}`;

    const sub = document.createElement("div");
    sub.style.fontSize = "0.75rem";
    sub.style.color = "#9db0ce";
    sub.textContent = `◈ ${lvl.chips} chips · ⏱ ${lvl.time === 0 ? "Untimed" : lvl.time + "s"}`;

    btn.append(top, title, sub);
    btn.addEventListener("click", () => {
      engine.load_level(lvl.index);
      hideOutcome();
      levelsDialog.close();
    });
    container.appendChild(btn);
  }
}

function hideOutcome() {
  document.getElementById("outcomeCard").hidden = true;
  lastStatus = 0;
}

function updateHud(state) {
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

  // Keys: [blue, red, green, yellow]
  const keyIds = [
    ["invKeyBlue", "cntKeyBlue"],
    ["invKeyRed", "cntKeyRed"],
    ["invKeyGreen", "cntKeyGreen"],
    ["invKeyYellow", "cntKeyYellow"],
  ];
  keyIds.forEach(([slotId, cntId], idx) => {
    const count = state.keys[idx] || 0;
    document.getElementById(slotId).dataset.active = String(count > 0);
    document.getElementById(cntId).textContent = idx === 2 && count > 0 ? "∞" : String(count);
  });

  // Boots: [flipper, fire, skate, suction]
  const bootIds = ["invBootFlipper", "invBootFire", "invBootSkate", "invBootSuction"];
  bootIds.forEach((id, idx) => {
    document.getElementById(id).dataset.active = String(Boolean(state.boots[idx]));
  });

  // Hint toast
  const hintBanner = document.getElementById("hintBanner");
  if (state.hintVisible && state.hint) {
    document.getElementById("hintText").textContent = state.hint;
    hintBanner.hidden = false;
  } else {
    hintBanner.hidden = true;
  }

  // Death / Victory card
  if (state.status !== lastStatus) {
    lastStatus = state.status;
    const card = document.getElementById("outcomeCard");
    if (state.status === 0) {
      card.hidden = true;
    } else {
      const won = state.status === 7;
      document.getElementById("outcomeHeading").textContent = won
        ? `Level ${state.levelNumber} Complete!`
        : "Bit Was Stopped!";
      document.getElementById("outcomeBody").textContent = won
        ? `Cleared in ${state.steps} steps${state.untimed ? "" : " with " + state.time + "s left"}.`
        : state.statusMessage;
      const primary = document.getElementById("outcomePrimaryBtn");
      primary.textContent = won ? "Next Level ▶" : "Try Again ↻";
      card.hidden = false;
    }
  }

  document.getElementById("fxTelemetry").textContent =
    `FPS: ${currentFps} · Particles: ${state.particles} · 3D Debris: ${state.debris} · Decals: ${state.decals}`;
}

// ============================================================================
// Ergonomic Mobile Touch D-Pad (Tap, Hold-Repeat, & Thumb-Slide across pads!)
// ============================================================================
let activeDpadDir = null;
let dpadRepeatTimer = null;

function sendDir(dirCode) {
  if (!engine) return;
  synth.unlock();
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
  stopDpadHold();
  activeDpadDir = dirCode;
  setDpadVisual(dirCode);
  sendDir(dirCode);
  dpadRepeatTimer = window.setInterval(() => {
    if (activeDpadDir !== null) sendDir(activeDpadDir);
  }, 115);
}

function stopDpadHold() {
  activeDpadDir = null;
  setDpadVisual(null);
  if (dpadRepeatTimer !== null) {
    clearInterval(dpadRepeatTimer);
    dpadRepeatTimer = null;
  }
}

function wireDpad() {
  const cluster = document.getElementById("dpadCluster");
  let trackingPointer = null;

  const resolvePadFromPoint = (clientX, clientY) => {
    const el = document.elementFromPoint(clientX, clientY);
    const btn = el && el.closest && el.closest(".dpad-btn");
    return btn ? Number(btn.dataset.dir) : null;
  };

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
// 3D Canvas Multi-Touch Gestures: Tap-to-Walk, Directional Swipe, Pinch & Orbit
// ============================================================================
function wireCanvasGestures() {
  const pointers = new Map();
  let gestureStart = null;
  let lastPinchDist = null;
  let lastMid = null;
  let movedFar = false;

  canvas.addEventListener("contextmenu", (e) => e.preventDefault());

  canvas.addEventListener("pointerdown", (e) => {
    synth.unlock();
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

    if (pointers.size === 2) {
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

      // Right mouse drag, Shift-drag, or Orbit Toggle -> Orbit 3D camera
      if (gestureStart.button === 2 || e.shiftKey || dragOrbitMode) {
        engine.orbit_camera(-dx * 0.0075, dy * 0.0055);
      } else if (!gestureStart.swiped && Math.hypot(totalDx, totalDy) > 30) {
        // Crisp 1-finger directional swipe move!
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
      // Unproject 3D canvas tap onto board tile for authentic MSCC tap-to-walk!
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
      if (!engine) return;
      e.preventDefault();
      engine.zoom_camera(e.deltaY > 0 ? 1.08 : 0.925);
    },
    { passive: false }
  );
}

// ============================================================================
// Keyboard & UI Wiring + Drag-and-Drop .DAT / .CCL Support
// ============================================================================
function wireKeyboardAndUI() {
  const heldKeys = new Set();

  window.addEventListener("keydown", (e) => {
    if (levelsDialog.open || fxDialog.open) return;
    if (e.target && ["INPUT", "TEXTAREA"].includes(e.target.tagName)) return;

    const key = e.key;
    let dir = null;
    if (key === "ArrowUp" || key === "w" || key === "W") dir = 0;
    else if (key === "ArrowLeft" || key === "a" || key === "A") dir = 1;
    else if (key === "ArrowDown" || key === "s" || key === "S") dir = 2;
    else if (key === "ArrowRight" || key === "d" || key === "D") dir = 3;

    if (dir !== null) {
      e.preventDefault();
      heldKeys.add(key);
      sendDir(dir);
      return;
    }

    if (key === "r" || key === "R") {
      engine?.restart_level();
      hideOutcome();
    } else if (key === "c" || key === "C") {
      if (engine) setCameraModeUI((engine.get_camera_mode() + 1) % 4);
    } else if (["1", "2", "3", "4"].includes(key)) {
      setCameraModeUI(Number(key) - 1);
    } else if (key === "m" || key === "M") {
      document.getElementById("soundBtn").click();
    } else if ((key === "Enter" || key === " ") && lastStatus !== 0) {
      e.preventDefault();
      document.getElementById("outcomePrimaryBtn").click();
    }
  });

  window.addEventListener("keyup", (e) => {
    heldKeys.delete(e.key);
  });

  document.getElementById("restartBtn").addEventListener("click", () => {
    engine?.restart_level();
    hideOutcome();
  });

  document.getElementById("camCycleBtn").addEventListener("click", () => {
    if (!engine) return;
    setCameraModeUI((engine.get_camera_mode() + 1) % 4);
  });

  for (const btn of document.querySelectorAll(".cam-pill[data-cam]")) {
    btn.addEventListener("click", () => setCameraModeUI(Number(btn.dataset.cam)));
  }

  const orbitBtn = document.getElementById("dragOrbitToggle");
  orbitBtn.addEventListener("click", () => {
    dragOrbitMode = !dragOrbitMode;
    orbitBtn.setAttribute("aria-pressed", String(dragOrbitMode));
  });

  const soundBtn = document.getElementById("soundBtn");
  soundBtn.addEventListener("click", () => {
    synth.enabled = !synth.enabled;
    if (synth.enabled) synth.unlock();
    soundBtn.setAttribute("aria-pressed", String(synth.enabled));
    document.getElementById("soundIcon").textContent = synth.enabled ? "🔊" : "🔇";
  });

  // Outcome buttons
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

  // Levels & CHIPS.DAT Modal
  document.getElementById("openLevelsBtn").addEventListener("click", () => {
    engine?.set_paused(true);
    refreshLevelsModal();
    levelsDialog.showModal();
  });
  levelsDialog.addEventListener("close", () => {
    levelsDialog.returnValue = "";
    engine?.set_paused(false);
  });

  // FX Modal
  document.getElementById("openFxBtn").addEventListener("click", () => {
    engine?.set_paused(true);
    fxDialog.showModal();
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
  });

  document.getElementById("zoomInBtn").addEventListener("click", () => engine?.zoom_camera(0.85));
  document.getElementById("zoomOutBtn").addEventListener("click", () => engine?.zoom_camera(1.18));
  document.getElementById("resetCamBtn").addEventListener("click", () => engine?.reset_camera_view());

  // Load external CHIPS.DAT / .CCL file
  const loadDatFile = async (file) => {
    if (!file || !engine) return;
    try {
      const buf = new Uint8Array(await file.arrayBuffer());
      engine.load_dat_bytes(file.name, buf);
      hideOutcome();
      refreshLevelsModal();
    } catch (err) {
      alert(`Could not parse ${file.name}: ${err}`);
    }
  };

  document.getElementById("datFileInput").addEventListener("change", (e) => {
    const file = e.target.files && e.target.files[0];
    if (file) loadDatFile(file);
    e.target.value = "";
  });

  document.getElementById("restoreShowcaseBtn").addEventListener("click", () => {
    engine?.load_builtin_showcase();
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

  // Drag-and-drop .DAT / .CCL anywhere on window
  window.addEventListener("dragover", (e) => e.preventDefault());
  window.addEventListener("drop", (e) => {
    e.preventDefault();
    const file = e.dataTransfer?.files?.[0];
    if (file) loadDatFile(file);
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
    engine = await BitsBattleEngine.create(canvas, lastPixelW || canvas.width, lastPixelH || canvas.height);
    bootOverlay.hidden = true;

    wireDpad();
    wireCanvasGestures();
    wireKeyboardAndUI();

    const ro = new ResizeObserver(() => syncCanvasSize());
    ro.observe(canvas);

    // Expose read-only diagnostics hook for verification
    window.__bitsBattle = {
      getState: () => JSON.parse(engine.hud_state_json()),
      setCamera: (m) => setCameraModeUI(m),
      loadLevel: (i) => {
        engine.load_level(i);
        hideOutcome();
      },
      stepDir: (d) => sendDir(d),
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

      engine.tick_and_render(dt);

      const sfx = engine.drain_sfx();
      for (let i = 0; i < sfx.length; i++) synth.play(sfx[i]);

      const hudJson = engine.hud_state_json();
      if (hudJson !== lastHudJson || fpsFrames === 0) {
        lastHudJson = hudJson;
        updateHud(JSON.parse(hudJson));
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
