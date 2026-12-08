// ============================================================================
// Clean-Room Standard MIDI File (.MID SMF Format 0/1) Parser, WebAudio GM/FM
// Polyphonic Synthesizer, & Built-In MIT/CC0 Freeware MIDI Soundtrack
// ============================================================================

/**
 * Parse a Standard MIDI File (`.MID` / `.MIDI`, SMF Format 0, 1, or 2) into
 * a sorted timeline of events in seconds with accurate mid-song tempo mapping.
 */
export function parseStandardMidiFile(uint8) {
  const bytes = uint8 instanceof Uint8Array ? uint8 : new Uint8Array(uint8);
  if (bytes.length < 14) {
    throw new Error("MIDI file too short");
  }
  const magic = String.fromCharCode(bytes[0], bytes[1], bytes[2], bytes[3]);
  if (magic !== "MThd") {
    throw new Error("Invalid MIDI header (expected MThd)");
  }
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const headerLen = view.getUint32(4, false);
  const format = view.getUint16(8, false);
  const numTracks = view.getUint16(10, false);
  const division = view.getUint16(12, false);

  let ticksPerBeat = 480;
  let fixedMicrosPerTick = null;
  if ((division & 0x8000) === 0) {
    ticksPerBeat = Math.max(1, division);
  } else {
    const fpsCode = 256 - (division >> 8);
    const fps = fpsCode === 29 ? 29.97 : fpsCode;
    const subframes = Math.max(1, division & 0xff);
    fixedMicrosPerTick = 1_000_000 / (fps * subframes);
  }

  let offset = 8 + headerLen;
  const rawEvents = [];
  const tempoChanges = [{ tick: 0, microsPerBeat: 500_000 }]; // 120 BPM default
  let title = "";
  let orderCounter = 0;

  const readVlq = (state) => {
    let val = 0;
    for (let i = 0; i < 4 && state.pos < state.end; i++) {
      const b = bytes[state.pos++];
      val = (val << 7) | (b & 0x7f);
      if ((b & 0x80) === 0) break;
    }
    return val >>> 0;
  };

  for (let trk = 0; trk < numTracks && offset + 8 <= bytes.length; trk++) {
    const chunkId = String.fromCharCode(
      bytes[offset],
      bytes[offset + 1],
      bytes[offset + 2],
      bytes[offset + 3]
    );
    const chunkLen = view.getUint32(offset + 4, false);
    const chunkStart = offset + 8;
    const chunkEnd = Math.min(bytes.length, chunkStart + chunkLen);
    offset = chunkStart + chunkLen;

    if (chunkId !== "MTrk") continue;

    const st = { pos: chunkStart, end: chunkEnd };
    let absTick = 0;
    let runningStatus = 0;

    while (st.pos < st.end) {
      const delta = readVlq(st);
      absTick += delta;
      if (st.pos >= st.end) break;

      let status = bytes[st.pos];
      if (status < 0x80) {
        if (!runningStatus) break;
        status = runningStatus;
      } else {
        st.pos++;
        if (status < 0xf0) {
          runningStatus = status;
        } else if (status === 0xf0 || status === 0xf7) {
          runningStatus = 0;
        }
      }

      if (status === 0xff) {
        // Meta event
        if (st.pos >= st.end) break;
        const metaType = bytes[st.pos++];
        const len = readVlq(st);
        const dataStart = st.pos;
        st.pos = Math.min(st.end, st.pos + len);

        if (metaType === 0x03 && !title && len > 0) {
          const slice = bytes.subarray(dataStart, dataStart + len);
          const decoded = new TextDecoder("latin1").decode(slice).replace(/\0+/g, "").trim();
          if (decoded) title = decoded;
        } else if (metaType === 0x51 && len === 3 && dataStart + 3 <= st.end) {
          const mpb =
            (bytes[dataStart] << 16) |
            (bytes[dataStart + 1] << 8) |
            bytes[dataStart + 2];
          if (mpb > 0) {
            tempoChanges.push({ tick: absTick, microsPerBeat: mpb, order: orderCounter++ });
          }
        } else if (metaType === 0x2f) {
          break;
        }
        continue;
      }

      if (status === 0xf0 || status === 0xf7) {
        const len = readVlq(st);
        st.pos = Math.min(st.end, st.pos + len);
        continue;
      }

      const hi = status & 0xf0;
      const ch = status & 0x0f;

      if (hi === 0xc0 || hi === 0xd0) {
        const d1 = st.pos < st.end ? bytes[st.pos++] : 0;
        if (hi === 0xc0) {
          rawEvents.push({ tick: absTick, order: orderCounter++, type: "program", ch, program: d1 & 0x7f });
        }
      } else if (hi >= 0x80 && hi <= 0xe0) {
        const d1 = st.pos < st.end ? bytes[st.pos++] : 0;
        const d2 = st.pos < st.end ? bytes[st.pos++] : 0;
        if (hi === 0x90 && d2 > 0) {
          rawEvents.push({
            tick: absTick,
            order: orderCounter++,
            type: "noteOn",
            ch,
            note: d1 & 0x7f,
            vel: d2 & 0x7f,
          });
        } else if (hi === 0x80 || (hi === 0x90 && d2 === 0)) {
          rawEvents.push({
            tick: absTick,
            order: orderCounter++,
            type: "noteOff",
            ch,
            note: d1 & 0x7f,
          });
        } else if (hi === 0xb0) {
          rawEvents.push({
            tick: absTick,
            order: orderCounter++,
            type: "cc",
            ch,
            cc: d1 & 0x7f,
            val: d2 & 0x7f,
          });
        } else if (hi === 0xe0) {
          const bend14 = ((d2 & 0x7f) << 7) | (d1 & 0x7f);
          rawEvents.push({
            tick: absTick,
            order: orderCounter++,
            type: "pitchBend",
            ch,
            bend: (bend14 - 8192) / 8192, // [-1, +1]
          });
        }
      }
    }
  }

  rawEvents.sort((a, b) => a.tick - b.tick || a.order - b.order);
  tempoChanges.sort((a, b) => a.tick - b.tick || (a.order ?? 0) - (b.order ?? 0));

  // Build piecewise-linear tick -> seconds converter
  const tempoPoints = [];
  let accumSec = 0;
  let prevTick = 0;
  let curMpb = 500_000;

  for (const tc of tempoChanges) {
    if (tc.tick > prevTick) {
      const dticks = tc.tick - prevTick;
      const dsec = fixedMicrosPerTick
        ? (dticks * fixedMicrosPerTick) / 1_000_000
        : (dticks * curMpb) / (ticksPerBeat * 1_000_000);
      accumSec += dsec;
      prevTick = tc.tick;
    }
    curMpb = tc.microsPerBeat;
    tempoPoints.push({ tick: tc.tick, sec: accumSec, microsPerBeat: curMpb });
  }

  let tpIdx = 0;
  const tickToSec = (tick) => {
    while (tpIdx + 1 < tempoPoints.length && tempoPoints[tpIdx + 1].tick <= tick) {
      tpIdx++;
    }
    const base = tempoPoints[tpIdx];
    const dticks = Math.max(0, tick - base.tick);
    const dsec = fixedMicrosPerTick
      ? (dticks * fixedMicrosPerTick) / 1_000_000
      : (dticks * base.microsPerBeat) / (ticksPerBeat * 1_000_000);
    return base.sec + dsec;
  };

  // Pair noteOn -> noteOff into bounded-duration note events so lookahead scheduling is zero-leak!
  const activeNotes = new Map(); // (ch<<8 | note) -> stack of noteOn entries
  const sustainedNotes = new Array(16).fill(null).map(() => []);
  const pedalDown = new Array(16).fill(false);
  const timeline = [];

  for (const ev of rawEvents) {
    const t = tickToSec(ev.tick);
    if (ev.type === "noteOn") {
      const key = (ev.ch << 8) | ev.note;
      let stack = activeNotes.get(key);
      if (!stack) {
        stack = [];
        activeNotes.set(key, stack);
      }
      // Close any overlapping retrigger on same channel+pitch
      if (stack.length > 0) {
        const prev = stack.pop();
        prev.dur = Math.max(0.025, Math.min(8.0, t - prev.time));
      }
      const entry = {
        time: t,
        type: "note",
        ch: ev.ch,
        note: ev.note,
        vel: ev.vel / 127,
        dur: 0.25,
      };
      stack.push(entry);
      timeline.push(entry);
    } else if (ev.type === "noteOff") {
      const key = (ev.ch << 8) | ev.note;
      const stack = activeNotes.get(key);
      if (stack && stack.length > 0) {
        const prev = stack.shift();
        if (pedalDown[ev.ch]) {
          sustainedNotes[ev.ch].push(prev);
        } else {
          prev.dur = Math.max(0.025, Math.min(8.0, t - prev.time));
        }
      }
    } else if (ev.type === "cc") {
      if (ev.cc === 64) {
        const down = ev.val >= 64;
        if (pedalDown[ev.ch] && !down) {
          for (const prev of sustainedNotes[ev.ch]) {
            prev.dur = Math.max(0.03, Math.min(8.0, t - prev.time));
          }
          sustainedNotes[ev.ch].length = 0;
        }
        pedalDown[ev.ch] = down;
      } else if (ev.cc === 120 || ev.cc === 123) {
        for (const [k, stack] of activeNotes.entries()) {
          if ((k >> 8) === ev.ch) {
            while (stack.length > 0) {
              const prev = stack.pop();
              prev.dur = Math.max(0.025, Math.min(8.0, t - prev.time));
            }
          }
        }
      } else if (ev.cc === 7 || ev.cc === 10 || ev.cc === 11) {
        timeline.push({ time: t, type: "cc", ch: ev.ch, cc: ev.cc, val: ev.val / 127 });
      }
    } else if (ev.type === "program") {
      timeline.push({ time: t, type: "program", ch: ev.ch, program: ev.program });
    } else if (ev.type === "pitchBend") {
      timeline.push({ time: t, type: "pitchBend", ch: ev.ch, bend: ev.bend });
    }
  }

  let endTime = 0;
  for (const ev of timeline) {
    const end = ev.type === "note" ? ev.time + ev.dur : ev.time;
    if (end > endTime) endTime = end;
  }

  // Trim leading silence > 0.15s so tracks start promptly
  let firstNoteTime = Infinity;
  for (const ev of timeline) {
    if (ev.type === "note") {
      firstNoteTime = ev.time;
      break;
    }
  }
  if (Number.isFinite(firstNoteTime) && firstNoteTime > 0.15) {
    const shift = firstNoteTime - 0.05;
    for (const ev of timeline) {
      if (ev.type === "note") {
        ev.time = Math.max(0, ev.time - shift);
      } else {
        ev.time = Math.max(0, ev.time - shift);
      }
    }
    endTime = Math.max(0.5, endTime - shift);
  }

  timeline.sort((a, b) => a.time - b.time);

  return {
    format,
    title,
    duration: Math.max(1.0, endTime + 0.08),
    events: timeline,
  };
}

// ============================================================================
// Minimal SMF Format 1 Binary Writer for Built-In MIT/CC0 Freeware Tracks
// ============================================================================
function writeVlq(out, value) {
  let v = Math.max(0, value >>> 0);
  const bytes = [v & 0x7f];
  while ((v >>>= 7) > 0) {
    bytes.push((v & 0x7f) | 0x80);
  }
  for (let i = bytes.length - 1; i >= 0; i--) out.push(bytes[i]);
}

function encodeSmfTrack(events) {
  events.sort((a, b) => a.tick - b.tick || a.pri - b.pri);
  const body = [];
  let lastTick = 0;
  for (const ev of events) {
    writeVlq(body, Math.max(0, ev.tick - lastTick));
    lastTick = ev.tick;
    for (const b of ev.bytes) body.push(b & 0xff);
  }
  writeVlq(body, 0);
  body.push(0xff, 0x2f, 0x00);

  const out = [0x4d, 0x54, 0x72, 0x6b]; // MTrk
  const len = body.length >>> 0;
  out.push((len >>> 24) & 0xff, (len >>> 16) & 0xff, (len >>> 8) & 0xff, len & 0xff);
  for (const b of body) out.push(b);
  return out;
}

function buildSmfFile({ title, bpm, ppq = 96, tracks }) {
  const metaEvs = [];
  const nameBytes = [...new TextEncoder().encode(title)];
  metaEvs.push({ tick: 0, pri: 0, bytes: [0xff, 0x03, nameBytes.length, ...nameBytes] });
  const mpb = Math.round(60_000_000 / bpm);
  metaEvs.push({
    tick: 0,
    pri: 1,
    bytes: [0xff, 0x51, 0x03, (mpb >> 16) & 0xff, (mpb >> 8) & 0xff, mpb & 0xff],
  });

  const encodedTracks = [encodeSmfTrack(metaEvs)];
  for (const tr of tracks) {
    const evs = [];
    if (typeof tr.program === "number" && tr.ch !== 9) {
      evs.push({ tick: 0, pri: 0, bytes: [0xc0 | tr.ch, tr.program] });
    }
    if (typeof tr.vol === "number") {
      evs.push({ tick: 0, pri: 1, bytes: [0xb0 | tr.ch, 7, tr.vol] });
    }
    if (typeof tr.pan === "number") {
      evs.push({ tick: 0, pri: 1, bytes: [0xb0 | tr.ch, 10, tr.pan] });
    }
    for (const [startStep, note, durSteps, vel = 96] of tr.notes) {
      const t0 = Math.round(startStep * (ppq / 4)); // 16th-note grid
      const t1 = Math.max(t0 + 6, Math.round((startStep + durSteps) * (ppq / 4)));
      evs.push({ tick: t0, pri: 3, bytes: [0x90 | tr.ch, note, vel] });
      evs.push({ tick: t1, pri: 2, bytes: [0x80 | tr.ch, note, 0] });
    }
    encodedTracks.push(encodeSmfTrack(evs));
  }

  const totalTracks = encodedTracks.length;
  const header = [
    0x4d, 0x54, 0x68, 0x64, // MThd
    0x00, 0x00, 0x00, 0x06,
    0x00, 0x01, // Format 1
    (totalTracks >> 8) & 0xff, totalTracks & 0xff,
    (ppq >> 8) & 0xff, ppq & 0xff,
  ];
  const totalLen = header.length + encodedTracks.reduce((s, t) => s + t.length, 0);
  const buf = new Uint8Array(totalLen);
  buf.set(header, 0);
  let pos = header.length;
  for (const t of encodedTracks) {
    buf.set(t, pos);
    pos += t.length;
  }
  return buf;
}

/**
 * Generate 3 original MIT/CC0 early-90s FM / SoundBlaster puzzle `.MID` tracks!
 */
export function buildBuiltinFreewareMidiTracks() {
  // Track 1: "Bit's Stride (FM Mix)" — 124 BPM 8-bar loop (128 16th steps)
  // Funky A-minor / Dorian puzzle strut inspired by classic 90s shareware FM soundtracks
  const t1Bass = [];
  const t1Keys = [];
  const t1Lead = [];
  const t1Drums = [];
  const prog1 = [
    // [rootBass, chordNotes, barIndex]
    [45, [60, 64, 69], 0], // Am7
    [43, [59, 62, 67], 1], // G
    [41, [60, 64, 67], 2], // Fmaj7
    [40, [59, 64, 68], 3], // E7
    [45, [60, 64, 69], 4], // Am7
    [50, [62, 66, 69], 5], // D9 (Dorian lift!)
    [41, [60, 65, 69], 6], // F
    [40, [59, 64, 68], 7], // E7
  ];
  for (const [root, chord, bar] of prog1) {
    const b = bar * 16;
    // Syncopated 16th FM slap bassline
    t1Bass.push(
      [b + 0, root, 2.5, 108],
      [b + 3, root, 1.5, 92],
      [b + 6, root + 12, 2, 102],
      [b + 8, root, 2.5, 105],
      [b + 11, root + 7, 1.8, 95],
      [b + 14, root + 10, 1.8, 98]
    );
    // DX7 FM Electric Piano stabs
    for (const n of chord) {
      t1Keys.push([b + 0, n, 3.5, 76], [b + 6, n, 2.5, 72], [b + 12, n, 3.0, 74]);
    }
    // Crisp 16th-note Ch10 Drum groove
    for (let s = 0; s < 16; s += 2) {
      t1Drums.push([b + s, s === 14 ? 46 : 42, 1, s % 4 === 0 ? 78 : 58]);
    }
    t1Drums.push([b + 0, 36, 1, 112], [b + 4, 38, 1, 104], [b + 10, 36, 1, 106], [b + 12, 38, 1, 106]);
    if (bar % 4 === 3) {
      t1Drums.push([b + 14, 47, 1, 96], [b + 15, 45, 1, 100]);
    }
  }
  // Catchy 8-bar synth brass / lead melody
  const mel1 = [
    [0, 76, 3], [3, 79, 2], [6, 81, 4], [12, 79, 2], [14, 76, 2],
    [16, 74, 3], [19, 76, 2], [22, 79, 4], [28, 76, 2], [30, 74, 2],
    [32, 72, 3], [35, 76, 2], [38, 79, 4], [44, 81, 3],
    [48, 76, 6], [56, 74, 3], [60, 71, 3],
    [64, 76, 3], [67, 79, 2], [70, 81, 3], [74, 84, 4], [78, 81, 2],
    [80, 83, 3], [83, 81, 2], [86, 78, 4], [92, 81, 3],
    [96, 79, 3], [99, 77, 2], [102, 76, 3], [106, 72, 4],
    [112, 76, 6], [120, 74, 2], [122, 76, 2], [124, 79, 3],
  ];
  for (const [st, n, d] of mel1) t1Lead.push([st, n, d * 0.92, 98]);

  const track1 = buildSmfFile({
    title: "Bit's Stride (FM Mix)",
    bpm: 124,
    tracks: [
      { ch: 0, program: 4, vol: 92, pan: 46, notes: t1Keys },  // Electric Piano 1
      { ch: 1, program: 38, vol: 112, pan: 64, notes: t1Bass }, // Synth Bass 1
      { ch: 2, program: 62, vol: 96, pan: 80, notes: t1Lead },  // Synth Brass 1
      { ch: 9, program: 0, vol: 105, pan: 64, notes: t1Drums }, // Standard Drum Kit
    ],
  });

  // Track 2: "Silicon Pop (95 Mix)" — 132 BPM upbeat C-major / A-minor puzzle bounce
  const t2Bass = [];
  const t2Arp = [];
  const t2Lead = [];
  const t2Drums = [];
  const prog2 = [
    [48, [60, 64, 67, 72], 0], // C
    [43, [59, 62, 67, 71], 1], // G
    [45, [60, 64, 69, 72], 2], // Am
    [41, [60, 65, 69, 72], 3], // F
    [48, [60, 64, 67, 72], 4], // C
    [40, [59, 64, 68, 71], 5], // E7
    [45, [60, 64, 69, 72], 6], // Am
    [43, [59, 62, 67, 74], 7], // G7
  ];
  for (const [root, arp, bar] of prog2) {
    const b = bar * 16;
    for (let i = 0; i < 16; i += 4) {
      t2Bass.push([b + i, root, 1.8, 106], [b + i + 2, root + 12, 1.6, 92]);
    }
    for (let i = 0; i < 16; i += 2) {
      t2Arp.push([b + i, arp[(i >> 1) % arp.length], 1.6, 74]);
    }
    for (let s = 0; s < 16; s += 2) {
      t2Drums.push([b + s, 42, 1, 64]);
    }
    t2Drums.push([b + 0, 36, 1, 110], [b + 4, 38, 1, 102], [b + 8, 36, 1, 105], [b + 12, 38, 1, 104]);
  }
  const mel2 = [
    [0, 79, 3], [4, 76, 2], [6, 72, 4], [12, 74, 2], [14, 76, 2],
    [16, 74, 6], [24, 71, 3], [28, 74, 3],
    [32, 76, 3], [36, 72, 2], [38, 69, 4], [44, 72, 2], [46, 76, 2],
    [48, 77, 5], [54, 76, 3], [58, 74, 4],
    [64, 79, 3], [68, 84, 3], [72, 81, 3], [76, 79, 3],
    [80, 80, 4], [84, 76, 3], [88, 74, 3], [92, 71, 3],
    [96, 72, 3], [100, 76, 3], [104, 81, 4], [110, 79, 2],
    [112, 74, 8], [122, 76, 2], [124, 77, 3],
  ];
  for (const [st, n, d] of mel2) t2Lead.push([st, n, d * 0.9, 94]);

  const track2 = buildSmfFile({
    title: "Silicon Pop (95 Mix)",
    bpm: 132,
    tracks: [
      { ch: 0, program: 11, vol: 88, pan: 42, notes: t2Arp },  // Vibraphone
      { ch: 1, program: 34, vol: 108, pan: 64, notes: t2Bass }, // Picked Bass
      { ch: 2, program: 80, vol: 90, pan: 84, notes: t2Lead },  // Square Lead
      { ch: 9, program: 0, vol: 100, pan: 64, notes: t2Drums },
    ],
  });

  // Track 3: "Copper Horizon (OCS Mix)" — 116 BPM atmospheric Amiga synth groove
  const t3Bass = [];
  const t3Pad = [];
  const t3Bell = [];
  const t3Drums = [];
  const prog3 = [
    [38, [57, 62, 65], 0], // Dm
    [46, [58, 62, 65], 1], // Bb
    [41, [60, 65, 69], 2], // F
    [36, [55, 60, 64], 3], // C
    [38, [57, 62, 65], 4], // Dm
    [43, [58, 62, 67], 5], // Gm
    [46, [58, 62, 65], 6], // Bb
    [45, [57, 61, 64], 7], // A7
  ];
  for (const [root, pad, bar] of prog3) {
    const b = bar * 16;
    t3Bass.push(
      [b + 0, root, 3, 108],
      [b + 4, root, 2, 96],
      [b + 7, root + 12, 2, 98],
      [b + 10, root, 2.5, 102],
      [b + 14, root + 7, 1.8, 96]
    );
    for (const n of pad) t3Pad.push([b + 0, n, 15, 70]);
    const arpNotes = [pad[0] + 12, pad[1] + 12, pad[2] + 12, pad[1] + 24];
    for (let s = 0; s < 16; s += 2) {
      t3Bell.push([b + s, arpNotes[(s >> 1) % 4], 1.8, 84]);
      t3Drums.push([b + s, 42, 1, 56]);
    }
    t3Drums.push([b + 0, 36, 1, 106], [b + 6, 36, 1, 96], [b + 8, 38, 1, 100]);
  }

  const track3 = buildSmfFile({
    title: "Copper Horizon (OCS Mix)",
    bpm: 116,
    tracks: [
      { ch: 0, program: 89, vol: 84, pan: 52, notes: t3Pad },   // Warm Pad
      { ch: 1, program: 39, vol: 110, pan: 64, notes: t3Bass }, // Synth Bass 2
      { ch: 2, program: 98, vol: 88, pan: 78, notes: t3Bell },  // Crystal / FM Bell
      { ch: 9, program: 0, vol: 96, pan: 64, notes: t3Drums },
    ],
  });

  return [
    { id: "builtin:stride", name: "Bit's Stride (FM Mix)", bytes: track1, builtin: true },
    { id: "builtin:pop95", name: "Silicon Pop (95 Mix)", bytes: track2, builtin: true },
    { id: "builtin:copper", name: "Copper Horizon (OCS Mix)", bytes: track3, builtin: true },
  ];
}

// ============================================================================
// WebAudio General-MIDI FM / Subtractive Lookahead Sequencer
// ============================================================================
export class MidiSynthPlayer {
  constructor(getAudioContext) {
    this.getAudioContext = getAudioContext;
    this.enabled = false;
    this.playing = false;
    this.volume = 0.30;
    this.tracks = [];
    this.currentTrackIndex = 0;
    this.parsedSong = null;

    // Channel state (0..15)
    this.chProgram = new Uint8Array(16);
    this.chVol = new Float32Array(16).fill(0.82);
    this.chExpr = new Float32Array(16).fill(1.0);
    this.chPan = new Float32Array(16).fill(0.0);
    this.chBend = new Float32Array(16).fill(0.0);

    this.songStartAudioTime = 0;
    this.eventCursor = 0;
    this.timerId = null;
    this.masterGain = null;
    this.compressor = null;
    this.noiseBuffer = null;
    this.activeVoiceEnds = [];
    this.onStateChange = null;

    for (const tr of buildBuiltinFreewareMidiTracks()) {
      this.tracks.push({
        id: tr.id,
        name: tr.name,
        bytes: tr.bytes,
        builtin: true,
        parsed: parseStandardMidiFile(tr.bytes),
      });
    }
    this.selectTrack(0, { autoplay: false });
  }

  ensureMasterChain() {
    const ctx = this.getAudioContext();
    if (!ctx) return null;
    if (!this.masterGain || this.masterGain.context !== ctx) {
      this.compressor = ctx.createDynamicsCompressor();
      this.compressor.threshold.value = -16;
      this.compressor.knee.value = 18;
      this.compressor.ratio.value = 4;
      this.compressor.attack.value = 0.004;
      this.compressor.release.value = 0.16;

      this.masterGain = ctx.createGain();
      this.masterGain.gain.value = this.enabled ? this.volume : 0.0;
      this.compressor.connect(this.masterGain).connect(ctx.destination);

      // Cached white-noise buffer for Ch10 drums
      const len = Math.floor(ctx.sampleRate * 0.45);
      this.noiseBuffer = ctx.createBuffer(1, len, ctx.sampleRate);
      const d = this.noiseBuffer.getChannelData(0);
      for (let i = 0; i < len; i++) d[i] = Math.random() * 2 - 1;
    }
    return ctx;
  }

  registerMidiBytes(fileName, bytes, { autoSelect = true } = {}) {
    const copy = new Uint8Array(bytes);
    const parsed = parseStandardMidiFile(copy);
    const cleanName = parsed.title
      ? `${fileName} (${parsed.title})`
      : fileName;
    const id = `user:${fileName.toLowerCase()}`;
    const existingIdx = this.tracks.findIndex((t) => t.id === id);
    const entry = {
      id,
      fileName,
      name: cleanName,
      bytes: copy,
      builtin: false,
      parsed,
    };
    let idx;
    if (existingIdx >= 0) {
      this.tracks[existingIdx] = entry;
      idx = existingIdx;
    } else {
      this.tracks.push(entry);
      idx = this.tracks.length - 1;
    }
    if (autoSelect) {
      this.selectTrack(idx, { autoplay: this.enabled });
    } else {
      this.notify();
    }
    return entry;
  }

  clearUserTracks() {
    this.tracks = this.tracks.filter((t) => t.builtin);
    this.selectTrack(0, { autoplay: this.enabled });
  }

  resetChannelState() {
    this.chProgram.fill(0);
    this.chVol.fill(0.82);
    this.chExpr.fill(1.0);
    this.chPan.fill(0.0);
    this.chBend.fill(0.0);
  }

  selectTrack(index, { autoplay = this.enabled } = {}) {
    if (this.tracks.length === 0) return;
    const idx = ((index % this.tracks.length) + this.tracks.length) % this.tracks.length;
    this.currentTrackIndex = idx;
    this.parsedSong = this.tracks[idx].parsed;
    this.stopScheduler();
    if (autoplay && this.enabled) {
      this.startScheduler();
    }
    this.notify();
  }

  nextTrack() {
    this.selectTrack(this.currentTrackIndex + 1, { autoplay: this.enabled });
  }

  setEnabled(flag) {
    this.enabled = Boolean(flag);
    const ctx = this.ensureMasterChain();
    if (ctx && this.masterGain) {
      const now = ctx.currentTime;
      this.masterGain.gain.cancelScheduledValues(now);
      this.masterGain.gain.setTargetAtTime(this.enabled ? this.volume : 0.0, now, 0.03);
    }
    if (this.enabled) {
      if (ctx && ctx.state === "suspended") {
        ctx.resume().catch(() => {});
      }
      this.startScheduler();
    } else {
      this.stopScheduler();
    }
    this.notify();
  }

  toggle() {
    this.setEnabled(!this.enabled);
    return this.enabled;
  }

  unlockAndResumeIfEnabled() {
    if (!this.enabled) return;
    const ctx = this.ensureMasterChain();
    if (!ctx) return;
    if (ctx.state === "suspended") {
      ctx.resume().catch(() => {});
    }
    if (!this.playing) {
      this.startScheduler();
    }
  }

  startScheduler() {
    const ctx = this.ensureMasterChain();
    if (!ctx || !this.parsedSong) return;
    this.stopScheduler();
    this.resetChannelState();
    this.playing = true;
    this.eventCursor = 0;
    this.songStartAudioTime = ctx.currentTime + 0.05;
    this.scheduleSlice();
    this.timerId = window.setInterval(() => this.scheduleSlice(), 42);
  }

  stopScheduler() {
    if (this.timerId !== null) {
      clearInterval(this.timerId);
      this.timerId = null;
    }
    this.playing = false;
  }

  scheduleSlice() {
    if (!this.enabled || !this.playing || !this.parsedSong) return;
    const ctx = this.ensureMasterChain();
    if (!ctx || ctx.state !== "running") return;

    const now = ctx.currentTime;
    // Prune finished voice timestamps
    if (this.activeVoiceEnds.length > 0) {
      this.activeVoiceEnds = this.activeVoiceEnds.filter((t) => t > now);
    }

    // Resync gracefully if tab was backgrounded
    if (now - this.songStartAudioTime > this.parsedSong.duration + 1.5) {
      this.resetChannelState();
      this.eventCursor = 0;
      this.songStartAudioTime = now + 0.04;
    }

    const horizon = now + 0.13;
    const evs = this.parsedSong.events;

    let safety = 0;
    while (safety++ < 512) {
      if (this.eventCursor >= evs.length) {
        const loopEnd = this.songStartAudioTime + this.parsedSong.duration;
        if (loopEnd <= horizon) {
          this.resetChannelState();
          this.eventCursor = 0;
          this.songStartAudioTime = Math.max(now, loopEnd);
          continue;
        }
        break;
      }

      const ev = evs[this.eventCursor];
      const audioTime = this.songStartAudioTime + ev.time;
      if (audioTime > horizon) break;
      this.eventCursor++;

      if (ev.type === "program") {
        this.chProgram[ev.ch] = ev.program;
      } else if (ev.type === "cc") {
        if (ev.cc === 7) this.chVol[ev.ch] = ev.val;
        else if (ev.cc === 11) this.chExpr[ev.ch] = ev.val;
        else if (ev.cc === 10) this.chPan[ev.ch] = (ev.val - 0.5) * 1.5;
      } else if (ev.type === "pitchBend") {
        this.chBend[ev.ch] = ev.bend;
      } else if (ev.type === "note" && audioTime >= now - 0.03) {
        if (this.activeVoiceEnds.length >= 26) continue;
        const t0 = Math.max(now, audioTime);
        if (ev.ch === 9) {
          this.triggerDrum(ctx, t0, ev.note, ev.vel * this.chVol[9] * this.chExpr[9]);
        } else {
          this.triggerMelodicVoice(ctx, t0, ev);
        }
      }
    }
  }

  triggerDrum(ctx, t0, note, gainScale) {
    const g = Math.min(0.9, Math.max(0.02, gainScale));
    // Kick (35, 36)
    if (note === 35 || note === 36) {
      const osc = ctx.createOscillator();
      const gain = ctx.createGain();
      osc.type = "sine";
      osc.frequency.setValueAtTime(145, t0);
      osc.frequency.exponentialRampToValueAtTime(42, t0 + 0.12);
      gain.gain.setValueAtTime(g * 0.65, t0);
      gain.gain.exponentialRampToValueAtTime(0.001, t0 + 0.16);
      osc.connect(gain).connect(this.compressor);
      osc.start(t0);
      osc.stop(t0 + 0.17);
      this.activeVoiceEnds.push(t0 + 0.17);
      return;
    }

    // Snare / Clap / Rim (37, 38, 39, 40)
    if (note >= 37 && note <= 40) {
      if (this.noiseBuffer) {
        const src = ctx.createBufferSource();
        src.buffer = this.noiseBuffer;
        const bp = ctx.createBiquadFilter();
        bp.type = "bandpass";
        bp.frequency.value = note === 37 ? 1900 : 1450;
        bp.Q.value = 0.9;
        const ng = ctx.createGain();
        ng.gain.setValueAtTime(g * 0.44, t0);
        ng.gain.exponentialRampToValueAtTime(0.001, t0 + 0.14);
        src.connect(bp).connect(ng).connect(this.compressor);
        src.start(t0);
        src.stop(t0 + 0.15);
      }
      const body = ctx.createOscillator();
      const bg = ctx.createGain();
      body.type = "triangle";
      body.frequency.setValueAtTime(210, t0);
      body.frequency.exponentialRampToValueAtTime(110, t0 + 0.08);
      bg.gain.setValueAtTime(g * 0.28, t0);
      bg.gain.exponentialRampToValueAtTime(0.001, t0 + 0.09);
      body.connect(bg).connect(this.compressor);
      body.start(t0);
      body.stop(t0 + 0.1);
      this.activeVoiceEnds.push(t0 + 0.15);
      return;
    }

    // Toms (41, 43, 45, 47, 48, 50)
    if ([41, 43, 45, 47, 48, 50].includes(note)) {
      const baseF = 85 + (note - 41) * 14;
      const osc = ctx.createOscillator();
      const gain = ctx.createGain();
      osc.type = "sine";
      osc.frequency.setValueAtTime(baseF * 1.45, t0);
      osc.frequency.exponentialRampToValueAtTime(baseF, t0 + 0.15);
      gain.gain.setValueAtTime(g * 0.45, t0);
      gain.gain.exponentialRampToValueAtTime(0.001, t0 + 0.18);
      osc.connect(gain).connect(this.compressor);
      osc.start(t0);
      osc.stop(t0 + 0.19);
      this.activeVoiceEnds.push(t0 + 0.19);
      return;
    }

    // Hi-Hats / Cymbals / Percussion (42, 44, 46, 49, 51, etc.)
    if (this.noiseBuffer) {
      const open = note === 46 || note === 49 || note === 51 || note === 57;
      const dur = open ? 0.26 : 0.055;
      const src = ctx.createBufferSource();
      src.buffer = this.noiseBuffer;
      const hp = ctx.createBiquadFilter();
      hp.type = "highpass";
      hp.frequency.value = open ? 5200 : 7200;
      const ng = ctx.createGain();
      ng.gain.setValueAtTime(g * (open ? 0.24 : 0.2), t0);
      ng.gain.exponentialRampToValueAtTime(0.001, t0 + dur);
      src.connect(hp).connect(ng).connect(this.compressor);
      src.start(t0);
      src.stop(t0 + dur + 0.01);
      this.activeVoiceEnds.push(t0 + dur + 0.01);
    }
  }

  triggerMelodicVoice(ctx, t0, ev) {
    const prog = this.chProgram[ev.ch] || 0;
    const semitone = ev.note + this.chBend[ev.ch] * 2.0;
    const freq = 440 * Math.pow(2, (semitone - 69) / 12);
    const amp = Math.min(0.42, Math.max(0.015, ev.vel * this.chVol[ev.ch] * this.chExpr[ev.ch] * 0.36));
    const dur = Math.max(0.035, Math.min(4.5, ev.dur));

    // Categorize General MIDI program into classic SoundBlaster FM / wave timbres
    let wave = "triangle";
    let attack = 0.006;
    let release = 0.08;
    let filterMult = 5.5;
    let fmRatio = 0;
    let fmIndex = 0;

    if (prog <= 7) {
      // Piano / FM Electric Piano
      wave = "sine";
      fmRatio = prog >= 4 ? 3.0 : 2.0;
      fmIndex = freq * (prog >= 4 ? 1.45 : 0.9);
      release = 0.12;
    } else if (prog <= 15 || (prog >= 96 && prog <= 103)) {
      // Vibes / Marimba / FM Bell
      wave = "sine";
      fmRatio = 3.5;
      fmIndex = freq * 1.8;
      release = 0.18;
    } else if (prog >= 16 && prog <= 23) {
      // Organ
      wave = "square";
      filterMult = 3.6;
      release = 0.05;
    } else if (prog >= 32 && prog <= 39) {
      // Bass (Finger / Picked / Slap / Synth Bass)
      wave = prog >= 38 ? "sawtooth" : "square";
      filterMult = 3.4;
      attack = 0.004;
      release = 0.06;
    } else if (prog >= 40 && prog <= 55) {
      // Strings / Choir
      wave = "sawtooth";
      attack = 0.045;
      release = 0.18;
      filterMult = 3.2;
    } else if (prog >= 56 && prog <= 79) {
      // Brass / Winds
      wave = "sawtooth";
      attack = 0.014;
      release = 0.09;
      filterMult = 4.6;
    } else if (prog >= 80 && prog <= 87) {
      // Synth Lead
      wave = prog === 80 ? "square" : "sawtooth";
      filterMult = 5.0;
      release = 0.08;
    } else if (prog >= 88 && prog <= 95) {
      // Synth Pad
      wave = "triangle";
      attack = 0.05;
      release = 0.22;
      filterMult = 3.0;
    }

    const osc = ctx.createOscillator();
    osc.type = wave;
    osc.frequency.setValueAtTime(freq, t0);

    // Optional 2-operator FM modulator for authentic OPL2/OPL3 DX tine & bell sparkle!
    let modOsc = null;
    if (fmRatio > 0) {
      modOsc = ctx.createOscillator();
      const modGain = ctx.createGain();
      modOsc.type = "sine";
      modOsc.frequency.setValueAtTime(freq * fmRatio, t0);
      modGain.gain.setValueAtTime(fmIndex, t0);
      modGain.gain.exponentialRampToValueAtTime(Math.max(1, fmIndex * 0.12), t0 + Math.min(dur, 0.32));
      modOsc.connect(modGain).connect(osc.frequency);
    }

    const filter = ctx.createBiquadFilter();
    filter.type = "lowpass";
    const cutoff = Math.min(12000, Math.max(240, freq * filterMult));
    filter.frequency.setValueAtTime(cutoff * 1.35, t0);
    filter.frequency.exponentialRampToValueAtTime(cutoff, t0 + Math.min(dur, 0.18));

    const env = ctx.createGain();
    env.gain.setValueAtTime(0.0001, t0);
    env.gain.linearRampToValueAtTime(amp, t0 + attack);
    const sustainLevel = prog <= 15 ? amp * 0.45 : amp * 0.78;
    if (dur > attack + 0.04) {
      env.gain.exponentialRampToValueAtTime(Math.max(0.001, sustainLevel), t0 + dur);
    }
    const stopAt = t0 + dur + release;
    env.gain.exponentialRampToValueAtTime(0.0001, stopAt);

    let tail = env;
    if (typeof ctx.createStereoPanner === "function" && Math.abs(this.chPan[ev.ch]) > 0.02) {
      const panner = ctx.createStereoPanner();
      panner.pan.setValueAtTime(Math.max(-1, Math.min(1, this.chPan[ev.ch])), t0);
      env.connect(panner);
      tail = panner;
    }

    osc.connect(filter).connect(env);
    tail.connect(this.compressor);

    osc.start(t0);
    osc.stop(stopAt + 0.01);
    if (modOsc) {
      modOsc.start(t0);
      modOsc.stop(stopAt + 0.01);
    }
    this.activeVoiceEnds.push(stopAt + 0.01);
  }

  getCurrentTrack() {
    return this.tracks[this.currentTrackIndex] || null;
  }

  notify() {
    if (typeof this.onStateChange === "function") {
      this.onStateChange({
        enabled: this.enabled,
        playing: this.playing,
        trackIndex: this.currentTrackIndex,
        track: this.getCurrentTrack(),
        tracks: this.tracks,
      });
    }
  }
}
