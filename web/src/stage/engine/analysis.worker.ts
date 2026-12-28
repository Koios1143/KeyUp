/**
 * Pitch, scoring, fill-in decisions and latency calibration. Microphones and the player send here
 * directly over MessagePort, without going through the main thread.
 */
import type {
  Chart,
  Difficulty,
  F0Track,
  LiveScore,
  Part,
  PitchFrame,
  ScoreResult,
} from '@/lib/api/types';
import { calibrate, type Calibration } from './calibrate';
import { Timeline } from './clock';
import type { Detector } from './detector';
import { loadDsp, parseLive, type Dsp, type WasmBleed, type WasmScorer } from './dsp';
import { expectedNotes } from './expected';
import { whoseTurn } from '@/lib/relay';
import { FillIn } from './fillin';
import type { FromPlayer } from './player.worklet';
import { Keys, Take, type Recorded, type Voiced } from './take';

/**
 * `who` is this person's fixed id within the song; mic null means there is currently no microphone,
 * and the score is kept for now.
 */
export type Voice = { who: string; part: Part; scorePart: Part; mic: number | null };
export type ToWorker =
  | { t: 'init'; sr: number; player: MessagePort }
  | {
      t: 'load';
      chart: Chart | null;
      f0: F0Track | null;
      voices: Voice[];
      remote: Part[];
      key: number;
      rate: number;
      difficulty: Difficulty;
      scoring: boolean;
      shared: boolean;
      /**
       * Singer or microphone change within the same song: when the chart is unchanged, those who
       * stay keep their score uninterrupted
       */
      keep: boolean;
    }
  | { t: 'tune'; key: number; rate: number }
  | { t: 'shift'; ms: number }
  | { t: 'options'; rt: number; bleed: boolean; fill: boolean; fillTo: number }
  | { t: 'mic'; index: number; port: MessagePort }
  | { t: 'unmic'; index: number }
  | { t: 'mic-delay'; index: number; rt: number }
  | { t: 'voiced'; part: Part; at: number }
  | { t: 'finish'; id: number }
  | {
      t: 'record';
      mics: Recorded[];
      /**
       * People who agreed to recording. When someone withdraws consent, or the song changes, their
       * recording is discarded immediately
       */
      people: string[];
    }
  | { t: 'voices'; id: number }
  | { t: 'calibrate'; id: number; mic: number; clicks: number[]; until: number };
export type FromWorker =
  | { t: 'ready'; wasm: boolean }
  | { t: 'pitch'; part: Part; frames: PitchFrame[] }
  | { t: 'live'; score: LiveScore }
  | { t: 'level'; mic: number; db: number; midi: number | null }
  | { t: 'finished'; id: number; results: { who: string; score: ScoreResult }[] }
  | { t: 'voices'; id: number; list: Voiced[] }
  | { t: 'calibrated'; id: number; result: Calibration };

const scope = self as unknown as {
  postMessage(m: FromWorker): void;
  onmessage: ((e: MessageEvent<ToWorker>) => void) | null;
};
const post = (m: FromWorker) => scope.postMessage(m);
type Mic = {
  port: MessagePort;
  det: Detector;
  bleed: WasmBleed | null;
  next: number;
  origin: number;
  peak: number;
  midi: number | null;
  count: number;
  voicedUntil: number;
  /** Only external streams have their own latency */
  rt: number | null;
  record: { from: number; data: Float32Array[] } | null;
};

let sr = 48000,
  dsp: Dsp | null = null,
  player: MessagePort | null = null,
  rt = 0.05,
  useBleed = false,
  useFill = false,
  fillTo = 0.9,
  shift = 0;
/**
 * One score per person, until handed over or the song changes. People whose microphone disappears
 * midway are kept too, so the score covers the whole song.
 */
const scorers = new Map<string, WasmScorer>();
let terms = '';
let voices: Voice[] = [],
  remote: Part[] = [],
  fill = new FillIn(null),
  lastTick = 0,
  sent = 0,
  shared = false,
  notes: Chart['notes'] = [],
  sheet: Chart | null = null,
  key = 0;
/**
 * One raw voice recording per group of people, regardless of which microphone: changing microphones
 * midway continues the same one.
 */
const takes = new Map<string, Take>();
let recorded = new Map<number, string>(),
  speed = 1,
  keys = new Keys();
/**
 * After a speed change the recorded audio no longer maps to the song the same way, so record from
 * the start.
 */
const paced = (rate: number) => {
  if (rate === speed) return;
  speed = rate;
  takes.clear();
  keys = new Keys();
};
const time = new Timeline(6),
  mics = new Map<number, Mic>(),
  remoteVoiced = new Map<Part, number>();
const refs = new Map<number, { l: Float32Array; r: Float32Array; guide: Float32Array }>();
let guide: Detector | null = null;

function fromPlayer(m: FromPlayer) {
  if (m.t === 'mark') time.push(m.mark);
  else if (m.t === 'ref') {
    refs.set(Math.round(m.frame / 480), m);
    for (const k of refs.keys())
      if (refs.size > 60) refs.delete(k);
      else break;
    if (guide && useBleed) {
      guide.push(m.guide);
      for (const x of mics.values()) x.bleed?.addGuide(guide);
    }
  } else if (m.t === 'tick' && useFill) {
    const dt = Math.min(100, (m.at - lastTick) * 1000);
    lastTick = m.at;
    const hear = m.at - rt;
    if (dt <= 0 || time.rate(hear) === 0) return;
    const level = fill.update(time.position(hear) - shift, dt, (p) => {
      const mine = voices.filter(
          (v) =>
            v.mic !== null &&
            mics.has(v.mic) &&
            (v.scorePart === p || v.scorePart === 'all' || p === 'all'),
        ),
        far = remote.filter((q) => q === p || p === 'all');
      if (!mine.length && !far.length) return null;
      return (
        mine.some((v) => mics.get(v.mic!)!.voicedUntil > m.at) ||
        far.some((q) => (remoteVoiced.get(q) ?? 0) > performance.now())
      );
    });
    if (Math.abs(level - sent) > 0.004 || (sent !== level && (level < 0.01 || level > 0.99))) {
      sent = level;
      player?.postMessage({ t: 'fill', level, to: fillTo });
    }
  }
}

function onMic(index: number, frame: number, data: Float32Array) {
  const m = mics.get(index);
  if (!m || !dsp) return;
  if (m.record) m.record.data.push(data.slice());
  const key_ = recorded.get(index);
  if (key_ !== undefined) {
    const hear = frame / sr - (m.rt ?? rt);
    if (time.rate(hear) > 0) {
      let x = takes.get(key_);
      if (!x) takes.set(key_, (x = new Take(key_, sr)));
      const ms = time.position(hear);
      x.mic = index;
      x.push(ms / 1000 / speed, data);
      keys.sung(ms, ms + (data.length / sr) * 1000 * speed, key);
    }
  }
  if (Math.abs(frame - m.next) > 1) {
    m.det.reset();
    m.bleed?.reset();
    m.origin = frame;
  }
  m.next = frame + data.length;
  // With room capture, phones also hear the backing track.
  const clean = m.bleed && useBleed && (m.rt === null || shared) ? m.bleed : null;
  if (clean) {
    const r = refs.get(Math.round(frame / 480));
    clean.process(
      data,
      r?.l ?? new Float32Array(data.length),
      r?.r ?? new Float32Array(data.length),
    );
  }
  const lag = clean ? clean.latencyMs() : 0,
    seats = voices.filter((v) => v.mic === index);
  if (shared) {
    const hear = m.next / sr - lag / 1000 - 0.03 - (m.rt ?? rt);
    m.det.setExpected?.(
      time.rate(hear) > 0
        ? expectedNotes(
            notes,
            time.position(hear) - shift,
            seats.length === 1 ? seats[0].scorePart : 'all',
            key,
          )
        : new Float32Array(),
    );
  }
  const n = m.det.push(data);
  clean?.filter(m.det);
  const frames: PitchFrame[] = [];
  for (let i = 0; i < n; i++) {
    const midi = m.det.midi(i),
      db = m.det.rmsDb(i),
      confidence = m.det.confidence(i),
      at = m.origin / sr + (m.det.tMs(i) - lag) / 1000,
      hear = at - (m.rt ?? rt);
    if (!Number.isNaN(midi)) {
      m.voicedUntil = at + 0.12;
      m.midi = midi;
    }
    m.peak = Math.max(m.peak, db);
    if (time.rate(hear) > 0)
      frames.push({
        t_ms: time.position(hear),
        midi: Number.isNaN(midi) ? null : midi,
        confidence,
        rms_db: db,
      });
  }
  if (++m.count >= 5) {
    post({ t: 'level', mic: index, db: m.peak, midi: m.midi });
    m.count = 0;
    m.peak = -120;
    m.midi = null;
  }
  if (frames.length && seats.length) {
    // Passing the song around: only the person whose turn it is appears on screen.
    const who =
      seats.length > 1
        ? whoseTurn(
            sheet,
            seats.map((v) => v.scorePart),
            frames[0].t_ms - shift,
          )
        : null;
    post({ t: 'pitch', part: (seats.find((v) => v.scorePart === who) ?? seats[0]).part, frames });
  }
  if (frames.length)
    for (const v of seats) {
      const s = scorers.get(v.who);
      if (!s) continue;
      for (const f of frames) {
        const live = s.push(f.t_ms - shift, f.midi ?? NaN, f.confidence, f.rms_db);
        if (live) post({ t: 'live', score: { ...parseLive(live), part: v.part } });
      }
    }
}
function addMic(index: number, port: MessagePort) {
  if (!dsp) return;
  mics.get(index)?.port.close();
  mics.set(index, {
    port,
    det: dsp.voice(sr),
    bleed: dsp.bleed ? new dsp.bleed(sr, 300) : null,
    next: -1,
    origin: 0,
    peak: -120,
    midi: null,
    count: 0,
    voicedUntil: 0,
    rt: null,
    record: null,
  });
  port.onmessage = (e: MessageEvent<{ frame: number; data: Float32Array }>) =>
    onMic(index, e.data.frame, e.data.data);
}
const freeScorers = () => {
  for (const s of scorers.values()) s.free();
  scorers.clear();
};

async function handle(m: ToWorker) {
  switch (m.t) {
    case 'init':
      sr = m.sr;
      player = m.player;
      player.onmessage = (e: MessageEvent<FromPlayer>) => fromPlayer(e.data);
      dsp = await loadDsp();
      if (dsp.wasm) guide = dsp.detector(sr);
      post({ t: 'ready', wasm: dsp.wasm });
      break;
    case 'load': {
      const chart = m.chart ? JSON.stringify(m.chart) : '',
        now = JSON.stringify([m.difficulty, m.scoring, m.shared, chart]),
        same = m.keep && now === terms,
        old = new Map(voices.map((v) => [v.who, v.scorePart]));
      terms = now;
      if (!same) {
        freeScorers();
        shift = 0;
        fill = new FillIn(m.chart);
        sent = -1;
        remoteVoiced.clear();
      }
      if (shared && !m.shared)
        for (const x of mics.values()) x.det.setExpected?.(new Float32Array());
      shared = m.shared;
      sheet = m.chart;
      notes = m.chart?.notes ?? [];
      key = m.key;
      paced(m.rate);
      voices = m.voices;
      remote = m.remote;
      // Recalculate for people no longer on the singer list, or who switched to other lines.
      for (const [who, s] of scorers)
        if (voices.find((v) => v.who === who)?.scorePart !== old.get(who)) {
          s.free();
          scorers.delete(who);
        }
      if (!dsp?.scorer || !m.scoring || !m.chart?.notes.length) break;
      const ref = m.f0 ? JSON.stringify(m.f0) : undefined;
      for (const v of voices)
        if (v.mic !== null && !scorers.has(v.who))
          try {
            const s = new dsp.scorer(chart, v.scorePart, m.key, m.difficulty, ref);
            s.setRate(m.rate);
            scorers.set(v.who, s);
          } catch (e) {
            console.error('[stage] scorer', e);
          }
      break;
    }
    case 'tune':
      key = m.key;
      paced(m.rate);
      for (const s of scorers.values()) {
        s.setKey(m.key);
        s.setRate(m.rate);
      }
      break;
    case 'shift':
      shift = m.ms;
      break;
    case 'options':
      rt = m.rt;
      useBleed = m.bleed;
      fillTo = m.fillTo;
      if (useFill && !m.fill) {
        fill.level = 0;
        sent = 0;
        player?.postMessage({ t: 'fill', level: 0, to: fillTo });
      }
      useFill = m.fill;
      if (!useBleed) refs.clear();
      break;
    case 'mic':
      addMic(m.index, m.port);
      break;
    case 'unmic': {
      const x = mics.get(m.index);
      x?.port.close();
      x?.det.free?.();
      x?.bleed?.free();
      mics.delete(m.index);
      break;
    }
    case 'mic-delay': {
      const x = mics.get(m.index);
      if (x) x.rt = m.rt;
      break;
    }
    case 'voiced':
      remoteVoiced.set(m.part, performance.now() + 250);
      break;
    case 'finish': {
      const results: { who: string; score: ScoreResult }[] = [];
      for (const [who, s] of scorers)
        try {
          results.push({ who, score: JSON.parse(s.finish()) as ScoreResult });
        } catch (e) {
          console.error('[stage] finish', e);
        }
      scorers.clear();
      post({ t: 'finished', id: m.id, results });
      break;
    }
    case 'record':
      recorded = new Map(m.mics.map((x) => [x.mic, x.key]));
      for (const k of takes.keys())
        if (!k.split(',').every((p) => m.people.includes(p))) takes.delete(k);
      if (!takes.size && !recorded.size) keys = new Keys();
      break;
    case 'voices': {
      const list: Voiced[] = [];
      for (const [k, x] of takes) {
        const wav = x.wav();
        if (wav)
          list.push({
            people: k.split(','),
            mic: x.mic,
            heard: x.heard,
            wav,
            rate: speed,
            keys: keys.marks(key),
          });
      }
      takes.clear();
      keys = new Keys();
      post({ t: 'voices', id: m.id, list });
      break;
    }
    case 'calibrate': {
      const x = mics.get(m.mic);
      if (!x) {
        post({ t: 'calibrated', id: m.id, result: { roundTripMs: 0, confidence: 0 } });
        break;
      }
      const from = x.next;
      x.record = { from, data: [] };
      const wait = setInterval(() => {
        if (x.next / sr < m.until && mics.get(m.mic) === x) return;
        clearInterval(wait);
        const r = x.record!;
        x.record = null;
        const all = new Float32Array(r.data.reduce((a, b) => a + b.length, 0));
        let p = 0;
        for (const d of r.data) {
          all.set(d, p);
          p += d.length;
        }
        post({ t: 'calibrated', id: m.id, result: calibrate(all, from / sr, sr, m.clicks) });
      }, 60);
      break;
    }
  }
}
// Process in order; messages received while loading WASM are queued behind.
let chain: Promise<void> = Promise.resolve();
scope.onmessage = (e) => {
  chain = chain.then(() => handle(e.data)).catch((err) => console.error('[stage] worker', err));
};
