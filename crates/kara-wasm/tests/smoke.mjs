// Runs the built module the way an AudioWorklet does: no fetch, no TextEncoder/TextDecoder,
// a precompiled WebAssembly.Module and 128-sample blocks. Run scripts/build-wasm first.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const dir = new URL("../../../web/src/stage/engine/wasm/", import.meta.url);
const module = new WebAssembly.Module(
  readFileSync(new URL("kara_bg.wasm", dir)),
);
const saved = { TextEncoder, TextDecoder, fetch, URL };
for (const k of Object.keys(saved)) delete globalThis[k];
const kara = await import(new saved.URL("kara.js", dir).href);
assert.notEqual(
  globalThis.TextDecoder,
  saved.TextDecoder,
  "uses the fallback codec",
);
kara.initSync({ module });

// The fallback codec agrees with the platform's.
for (const s of ["", "abc", "無敵のカラオケ", "노래방", "é😀𠮷"]) {
  const bytes = new saved.TextEncoder().encode(s);
  assert.deepEqual([...new TextEncoder().encode(s)], [...bytes]);
  assert.equal(new TextDecoder().decode(bytes), s);
}

const sr = 48000;
const notes = [60, 62, 64, 65, 67, 65, 64, 62, 60, 64, 67, 72];
const chart = {
  version: 1,
  song_id: "曲",
  offset_ms: 0,
  beats_ms: [],
  lines: [0, 1, 2].map((i) => ({
    id: `行${i}`,
    start_ms: 500 + i * 2400,
    end_ms: 2500 + i * 2400,
    part: "a",
    background: false,
    tokens: [],
    translations: {},
    origin: "user",
    confidence: 1,
  })),
  notes: notes.map((midi, i) => {
    const start_ms = 500 + Math.floor(i / 4) * 2400 + (i % 4) * 500;
    return {
      start_ms,
      end_ms: start_ms + 500,
      midi,
      part: "a",
      line: Math.floor(i / 4),
      token: null,
      confidence: 1,
    };
  }),
};
const pitchAt = (ms) =>
  chart.notes.find((n) => ms >= n.start_ms && ms < n.end_ms)?.midi;

const detector = new kara.PitchDetector(sr);
const scorer = new kara.Scorer(
  JSON.stringify(chart),
  "a",
  0,
  "normal",
  undefined,
);
const block = new Float32Array(128);
let phase = 0,
  updates = 0,
  lines = [],
  frames = 0,
  busy = 0,
  worst = 0;
for (let at = 0; at < sr * 8; at += 128) {
  for (let i = 0; i < 128; i++) {
    const midi = pitchAt(((at + i) / sr) * 1000);
    phase += midi ? (440 * 2 ** ((midi - 69) / 12)) / sr : 0;
    block[i] = midi
      ? 0.2 *
        (Math.sin(2 * Math.PI * phase) +
          0.5 * Math.sin(4 * Math.PI * phase) +
          0.25 * Math.sin(6 * Math.PI * phase))
      : 0;
  }
  const t0 = performance.now();
  const n = detector.push(block);
  for (let i = 0; i < n; i++) {
    frames++;
    const live = scorer.push(
      detector.tMs(i),
      detector.midi(i),
      detector.confidence(i),
      detector.rmsDb(i),
    );
    if (live) {
      updates++;
      const l = JSON.parse(live);
      if (l.last_line) lines.push(l.last_line);
    }
  }
  const took = performance.now() - t0;
  busy += took;
  worst = Math.max(worst, took);
}
const result = JSON.parse(scorer.finish());
assert.deepEqual(
  lines.map((l) => l.line_id),
  ["行0", "行1", "行2"],
);
assert.ok(
  result.breakdown.pitch > 98 && result.total > 85,
  JSON.stringify(result.breakdown),
);
assert.ok(result.coverage > 0.99 && updates > 30);
assert.throws(
  () => new kara.Scorer("{}", "a", 0, "normal", undefined),
  /invalid chart/,
);
assert.throws(
  () => new kara.Scorer(JSON.stringify(chart), "z", 0, "normal", undefined),
  /unknown part/,
);

const canceller = new kara.BleedCanceller(sr, 300);
const mic = Float32Array.from(
  { length: 1024 },
  (_, i) => Math.sin(i / 20) * 0.1,
);
const copy = mic.slice();
canceller.process(mic, new Float32Array(1024), new Float32Array(1024));
assert.ok(
  Math.abs(
    mic[1000] - copy[1000 - Math.round((canceller.latencyMs() * sr) / 1000)],
  ) < 1e-6,
);
const quantum = [0, 1, 2].map((s) =>
  Float32Array.from({ length: 128 }, (_, i) => Math.sin(i * (s + 1) * 0.7)),
);
let slowest = 0,
  spent = 0;
for (let i = 0; i < 4000; i++) {
  const t0 = performance.now();
  canceller.process(...quantum);
  const took = performance.now() - t0;
  spent += took;
  if (i > 1000) slowest = Math.max(slowest, took);
}
console.log(
  `canceller: ${((spent / 4000 / 2.667) * 100).toFixed(1)}% of real time, slowest block ${slowest.toFixed(2)} ms of 2.67 ms`,
);
canceller.addGuide(detector);
canceller.filter(detector);

// Effects: silent bypass, tune towards the chart, cost of every preset.
const voice = Float32Array.from({ length: sr * 4 }, (_, i) => {
  let v = 0;
  for (let h = 1; h < 16; h++)
    v +=
      Math.sin((2 * Math.PI * h * i * 440 * 2 ** ((60.4 - 69) / 12)) / sr) / h;
  return v * 0.15;
});
const flat = {
  ...chart,
  lines: [],
  notes: [
    {
      start_ms: 0,
      end_ms: 9000,
      midi: 60,
      part: "a",
      line: null,
      token: null,
      confidence: 1,
    },
  ],
};
const sing = (fx, each) => {
  const chain = new kara.VoiceChain(sr);
  chain.setFx(JSON.stringify(fx));
  chain.setSong(JSON.stringify(flat), "C", 120);
  chain.setPosition(0, 1);
  const [l, r] = [new Float32Array(128), new Float32Array(128)];
  let spent = 0;
  for (let at = 0; at + 128 <= voice.length; at += 128) {
    const input = voice.subarray(at, at + 128);
    const t0 = performance.now();
    chain.process(input, l, r);
    spent += performance.now() - t0;
    each?.(l, r, input);
  }
  const latency = chain.latencyMs();
  chain.free();
  return { latency, percent: (spent / 4000) * 100 };
};
const presets = [
  "off",
  "karaoke",
  "natural",
  "ballad",
  "rock",
  "concert",
  "studio",
  "vintage",
  "tune",
  "robot",
];
const off = JSON.parse(kara.fxPreset("off"));
assert.equal(
  sing(off, (l, r, x) => assert.deepEqual([l, r], [x, x])).latency,
  0,
);
const check = new kara.PitchDetector(sr);
let last = 0;
assert.equal(
  sing({ ...off, tune: 1 }, (l) => {
    const n = check.push(l);
    if (n) last = check.midi(n - 1);
  }).latency,
  20,
);
assert.ok(Math.abs(last - 60) < 0.05, `tuned to ${last}`);
// A loudspeaker heard by its own microphone 30 ms later: louder every time round without
// protection.
const howl = (guard) => {
  const chain = new kara.VoiceChain(sr),
    past = new Float32Array(sr * 6),
    d = Math.round(sr * 0.03),
    [x, l, r] = [0, 0, 0].map(() => new Float32Array(128));
  chain.setFx(JSON.stringify(off));
  chain.setFeedbackGuard(guard);
  let found = null;
  for (let at = 0; at + 128 <= past.length; at += 128) {
    for (let i = 0; i < 128; i++) {
      const j = at + i;
      x[i] =
        Math.sin(j * 1.7) * Math.sin(j * j * 0.013) * 1e-3 +
        0.62 * (past[j - d] ?? 0) +
        0.45 * (past[j - d - 61] ?? 0);
    }
    chain.process(x, l, r);
    for (let i = 0; i < 128; i++)
      past[at + i] = Math.max(-1, Math.min(1, l[i]));
    if (chain.feedbackActive) found ??= { at: at / sr, hz: chain.feedbackHz };
  }
  chain.free();
  return {
    found,
    peak: past.subarray(sr * 5).reduce((a, v) => Math.max(a, Math.abs(v)), 0),
  };
};
const [loud, safe] = [howl(false), howl(true)];
assert.ok(loud.peak > 0.9 && !loud.found, `must howl: ${loud.peak}`);
assert.ok(
  safe.peak < 0.05 && safe.found?.hz > 20,
  `howling not removed: ${JSON.stringify(safe)}`,
);
console.log(
  `howling: ${loud.peak.toFixed(2)} without, ${safe.peak.toFixed(3)} with protection, found after ${safe.found.at.toFixed(1)} s`,
);
assert.throws(() => new kara.VoiceChain(sr).setFx("[]x"), /invalid fx/);
assert.throws(() => kara.fxPreset("nope"), /unknown preset/);
const costs = presets.map((p) => [
  p,
  sing(JSON.parse(kara.fxPreset(p))).percent,
]);
costs.push([
  "everything",
  sing({
    ...JSON.parse(kara.fxPreset("robot")),
    harmony: "both",
    harmony_level: 1,
    echo: 0.5,
    bass_db: 1,
    mid_db: 1,
    treble_db: 1,
    deesser: 1,
  }).percent,
]);
console.log(
  `effects, share of one core per microphone: ${costs.map(([p, c]) => `${p} ${c.toFixed(1)}%`).join(", ")}`,
);

const range = JSON.parse(kara.analyzeRange(JSON.stringify(chart.notes)));
assert.equal(kara.suggestKey(JSON.stringify(range), JSON.stringify(range)), 0);
assert.equal(kara.transposeKeyName("C#m", 2), "D#m");
assert.ok(kara.estimateDifficulty(JSON.stringify(chart)) >= 1);
console.log(
  `ok: ${frames} frames, ${updates} updates, total ${result.total.toFixed(1)}; ${((busy / frames) * 1000).toFixed(0)} µs per 10 ms of audio, slowest block ${worst.toFixed(2)} ms`,
);
