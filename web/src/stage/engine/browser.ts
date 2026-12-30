import {
  fileUrl,
  type Asset,
  type Chart,
  type GuideVoice,
  type LiveScore,
  type Mix,
  type Part,
  type PitchFrame,
  type ScoreResult,
  type Song,
  type VoiceFx,
} from '@/lib/api';
import AnalysisWorker from './analysis.worker?worker';
import type { FromWorker, ToWorker, Voice } from './analysis.worker';
import { chirp, type Calibration } from './calibrate';
import { followClock, HeardClock, Timeline } from './clock';
import { decodeStem } from './decode';
import { DEFAULT_MICS, Mics, type MicOptions } from './mics';
import type { FromPlayer, ToPlayer } from './player.worklet';
import playerUrl from './player.worklet?worker&url';
import type { Recorded, Voiced } from './take';
import { SR } from './timeline';
import {
  Emitter,
  type EngineEvents,
  type EngineState,
  type LoadOptions,
  type Singer,
  type SongSource,
  type StageEngine,
  type Tune,
} from './types';
import { BASIC_FX, loadVoice, WEB_FX } from './voice';

const DEFAULT_TUNE: Tune = {
  playing: false,
  rate: 1,
  key: 0,
  mix: { instrumental: 0.9, lead: 0, backing: 0.5, mic: 1 },
  loop: null,
  fillIn: false,
  voice: null,
};
/**
 * The same selection order as the native engine: backing track + lead vocals + backing vocals, then
 * backing track + vocals, and finally the original.
 */
export function pickStems(song: Song): [Asset | null, Asset | null, Asset | null] | null {
  const s = song.stems;
  if (s.instrumental)
    return s.lead
      ? [s.instrumental, s.lead, s.backing ?? null]
      : s.vocals
        ? [s.instrumental, s.vocals, null]
        : [s.instrumental, null, s.backing ?? null];
  return s.original ? [s.original, null, null] : null;
}

/**
 * The track that replaces the lead vocals when the guide vocals play only one person. Only songs
 * where male and female can be separated have it.
 */
export const soloStem = (song: Song, voice: GuideVoice | null | undefined): Asset | null => {
  const s = song.stems;
  return (voice && s.instrumental && s.male && s.female && s[voice]) || null;
};
const linear = (a: Asset | null) =>
  a ? 10 ** (Math.max(-40, Math.min(24, a.gain_db || 0)) / 20) : 0;

/**
 * How long the scoring module may stay silent before the score is given up. The next song must not
 * be held up by it.
 */
const FINISH_MS = 5000;
/** This person's fixed id within the song, unchanged when the microphone changes. */
export const singerKey = (s: Singer) => [s.part, s.profile?.id ?? '', s.memberId ?? ''].join('|');

/** Browser playback engine. Audio, microphones and scoring are all handled on this device. */
export class BrowserEngine implements StageEngine {
  readonly kind = 'browser' as const;
  get fx() {
    return this.mics.full || !this.mics.states.some((s) => s.status === 'on') ? WEB_FX : BASIC_FX;
  }
  state: EngineState = {
    status: 'empty',
    loaded: 0,
    buffering: false,
    locked: true,
    scoring: false,
    mics: [],
  };
  readonly ctx: AudioContext;
  readonly mics: Mics;
  readonly ready: Promise<void>;
  private events = new Emitter();
  private player: AudioWorkletNode | null = null;
  private worker = new AnalysisWorker();
  private master: GainNode;
  private chorus: GainNode;
  private time = new Timeline(3);
  private heard = new HeardClock();
  private tune: Tune = structuredClone(DEFAULT_TUNE);
  private gains: [number, number, number] = [1, 1, 1];
  private guide: number | null = null;
  private streams = 0;
  /**
   * Which file the lead vocal track currently is; `busy` means the first load has not finished,
   * `off` mutes it while swapping files.
   */
  private lead: { path: string | null; busy: boolean; off: boolean; swap: AbortController | null } =
    { path: null, busy: false, off: false, swap: null };
  private abort: AbortController | null = null;
  private singers: Singer[] = [];
  private source: {
    src: SongSource;
    opts: LoadOptions;
    /** Held until the audio engine is ready, then sent all at once */
    up: boolean;
  } | null = null;
  private jobs = new Map<number, (v: unknown) => void>();
  private serial = 0;
  private micOpts: MicOptions = { ...DEFAULT_MICS, mics: [] };
  private timers = new Set<ReturnType<typeof setTimeout>>();
  private shifted = 0;
  private chartNow: Chart | null = null;
  private delay = 0;
  private clock: (() => number) | null = null;
  private slew = 1;
  private follower?: ReturnType<typeof setInterval>;
  private dead = false;
  private deaf = false;
  broken = false;

  constructor() {
    // Fixed at 48 kHz: the same as the song package, so chunked decoding does not resample at the
    // seams.
    this.ctx = new AudioContext({ sampleRate: SR, latencyHint: 'interactive' });
    this.master = this.ctx.createGain();
    this.master.connect(this.ctx.destination);
    this.chorus = this.ctx.createGain();
    this.chorus.connect(this.ctx.destination);
    this.mics = new Mics(
      this.ctx,
      (index, port) => this.work({ t: 'mic', index, port }, [port]),
      (index) => this.work({ t: 'unmic', index }),
      () => {
        this.patch({ mics: this.mics.states });
        this.options();
      },
      loadVoice(this.ctx),
    );
    this.worker.onmessage = (e: MessageEvent<FromWorker>) => this.fromWorker(e.data);
    this.worker.onerror = (e) => {
      console.error('[stage] analysis worker', e.message ?? e);
      if (this.state.scoring) return;
      this.deaf = true;
      for (const done of [...this.jobs.values()]) done(null);
    };
    this.ctx.onstatechange = () => {
      this.heard.reset();
      this.patch({ locked: this.ctx.state !== 'running' });
    };
    this.ready = this.start();
    this.ready.catch((e) => {
      console.error('[stage] engine', e);
      this.broken = true;
      this.patch({ status: 'failed' });
    });
  }
  private async start() {
    await this.ctx.audioWorklet.addModule(playerUrl);
    if (this.dead) return;
    const p = (this.player = new AudioWorkletNode(this.ctx, 'kara-player', {
      numberOfInputs: 0,
      numberOfOutputs: 1,
      outputChannelCount: [2],
    }));
    p.connect(this.master);
    p.port.onmessage = (e: MessageEvent<FromPlayer>) => this.fromPlayer(e.data);
    p.onprocessorerror = () => {
      console.error('[stage] audio processor stopped');
      this.broken = true;
      this.patch({ status: 'failed' });
    };
    const ch = new MessageChannel();
    this.play({ t: 'link', port: ch.port1 }, [ch.port1]);
    this.work({ t: 'init', sr: SR, player: ch.port2 }, [ch.port2]);
    this.options();
    void this.ctx.resume().catch(() => {});
  }
  private play(m: ToPlayer, transfer: Transferable[] = []) {
    this.player?.port.postMessage(m, transfer);
  }
  private work(m: ToWorker, transfer: Transferable[] = []) {
    this.worker.postMessage(m, transfer);
  }
  private patch(p: Partial<EngineState>) {
    this.state = { ...this.state, ...p };
    this.events.emit('state', this.state);
  }
  on<K extends keyof EngineEvents>(type: K, fn: (e: EngineEvents[K]) => void) {
    return this.events.on(type, fn);
  }

  // ---- From the audio thread ----
  private fromPlayer(m: FromPlayer) {
    if (m.t === 'mark') {
      this.time.push(m.mark);
      this.mics.setMarks(this.time.list, m.mark);
      if (m.reason === 'tune') return;
      const reason = m.reason,
        from = m.from ?? m.mark.pos,
        to = m.mark.pos,
        wait = Math.max(0, (m.mark.at - this.now()) * 1000),
        id = setTimeout(() => {
          this.timers.delete(id);
          this.events.emit('jump', { from, to, reason });
        }, wait);
      this.timers.add(id);
    } else if (m.t === 'buffer') this.patch({ buffering: m.on });
    else if (m.t === 'ended') {
      const id = setTimeout(() => {
        this.timers.delete(id);
        this.events.emit('ended', {});
      }, this.roundTrip() + 200);
      this.timers.add(id);
    } // The last note is still on its way.
  }
  private fromWorker(m: FromWorker) {
    if (m.t === 'pitch') this.events.emit('pitch', { part: m.part, frames: m.frames, local: true });
    else if (m.t === 'live') this.events.emit('live', { score: m.score, local: true });
    else if (m.t === 'level') this.events.emit('level', { mic: m.mic, db: m.db, midi: m.midi });
    else if (m.t === 'ready') this.patch({ scoring: m.wasm });
    else if (m.t === 'finished') this.jobs.get(m.id)?.(m.results);
    else if (m.t === 'voices') this.jobs.get(m.id)?.(m.list);
    else if (m.t === 'calibrated') this.jobs.get(m.id)?.(m.result);
  }
  /**
   * Ask the Worker to do something and wait for the result; null when the Worker fails to load or
   * takes too long to answer.
   */
  private ask<T>(m: (id: number) => ToWorker, ms: number): Promise<T | null> {
    if (this.deaf || this.dead) return Promise.resolve(null);
    const id = ++this.serial;
    return new Promise((ok) => {
      const late = setTimeout(() => {
          console.error('[stage] analysis worker did not answer');
          done(null);
        }, ms),
        done = (v: unknown) => {
          clearTimeout(late);
          this.jobs.delete(id);
          ok(v as T | null);
        };
      this.jobs.set(id, done);
      this.work(m(id));
    });
  }

  // ---- Clock ----
  /**
   * Latency (seconds) that calibration measured but the browser does not know about, such as a TV.
   * Lyrics and video are delayed by this much too.
   */
  private hidden() {
    const c = this.micOpts.roundTripMs;
    if (c === null) return 0;
    const ms = c - this.estimate();
    return ms > 30 ? Math.min(ms, 400) / 1000 : 0;
  }
  /** The context time (seconds) the speakers are playing right now. */
  private now(): number {
    return this.device() - this.hidden();
  }
  private device(): number {
    const c = this.ctx;
    if (c.state !== 'running') {
      this.heard.reset();
      return c.currentTime;
    }
    const s = c.getOutputTimestamp?.();
    return this.heard.sample(
      performance.now(),
      c.currentTime,
      c.outputLatency || c.baseLatency || 0,
      s?.contextTime,
      s?.performanceTime,
    );
  }
  position() {
    return this.time.position(this.now());
  }
  get playing() {
    return this.time.rate(this.now()) > 0;
  }
  /**
   * How many milliseconds the sung voice differs from the backing track heard at the time. Uses the
   * calibrated value when available, otherwise estimates from what the browser reports.
   */
  roundTrip() {
    return this.micOpts.roundTripMs ?? this.estimate();
  }
  private estimate() {
    return (
      ((this.ctx.outputLatency || this.ctx.baseLatency || 0.02) + this.mics.inputLatency() + 0.01) *
      1000
    );
  }
  private options() {
    if (!this.mics) return;
    const bleed =
      this.micOpts.cancelBleed &&
      (this.mics.states.some((s) => s.status === 'on') ||
        (this.streams > 0 && !!this.source?.opts.shared));
    this.mics.setTiming(this.roundTrip() / 1000, this.shifted);
    this.work({
      t: 'options',
      rt: this.roundTrip() / 1000,
      bleed,
      fill: this.tune.fillIn,
      fillTo: Math.max(0.6, this.tune.mix.instrumental) * this.gains[1],
    });
    this.play({ t: 'tap', on: bleed });
  }

  // ---- Songs ----
  async load(src: SongSource, opts: LoadOptions): Promise<void> {
    this.unload();
    this.speak();
    const abort = (this.abort = new AbortController()),
      stems = pickStems(src.song),
      { signal } = abort;
    this.patch({ status: 'loading', loaded: 0, buffering: false });
    const solo = stems && soloStem(src.song, this.tune.voice);
    if (solo) stems[1] = solo;
    if (!stems) {
      this.patch({ status: 'failed' });
      throw new Error('no stems');
    }
    const source: NonNullable<typeof this.source> = (this.source = { src, opts, up: false });
    this.shifted = 0;
    this.singers = opts.singers;
    await this.ready;
    if (signal.aborted) return;
    source.up = true;
    this.setSingers(this.singers, source.src.chart);
    const list = stems
      .map((a, slot) => ({ a, slot }))
      .filter((x): x is { a: Asset; slot: number } => !!x.a);
    this.gains = stems.map(linear) as [number, number, number];
    this.lead = { path: stems[1]?.path ?? null, busy: !!stems[1], off: false, swap: null };
    this.play({ t: 'open', stems: 3, frames: Math.round((src.song.duration_ms / 1000) * SR) });
    for (const [i, a] of stems.entries()) if (!a) this.play({ t: 'end', stem: i, frames: 0 });
    this.mixer();
    this.options();
    this.play({ t: 'tune', rate: this.tune.rate, key: this.tune.key });
    this.play({ t: 'loop', loop: this.tune.loop });
    if (opts.startMs) this.play({ t: 'seek', pos: opts.startMs });
    const need = Math.round((((opts.startMs ?? 0) + 1500) / 1000) * SR),
      have = list.map(() => 0),
      part = list.map(() => 0);
    await new Promise<void>((ok, bad) => {
      signal.addEventListener('abort', () => ok(), { once: true });
      const check = () => {
          if (have.every((h) => h >= need)) ready();
        },
        ready = () => {
          if (!signal.aborted && this.state.status === 'loading') {
            this.patch({ status: 'ready' });
            if (this.tune.playing) this.play({ t: 'play' });
          }
          ok();
        };
      list.forEach(({ a, slot }, i) => {
        decodeStem(
          fileUrl(src.song.id, a.path),
          this.ctx,
          {
            pcm: (index, data, upto) => {
              if (signal.aborted) return;
              this.play({ t: 'pcm', stem: slot, index, data, upto }, [data.buffer]);
              have[i] = upto;
              check();
            },
            end: (frames) => {
              if (signal.aborted) return;
              this.play({ t: 'end', stem: slot, frames });
              have[i] = Infinity;
              check();
              if (slot === 1) {
                this.lead.busy = false;
                this.voice();
              }
            },
            progress: (r) => {
              if (signal.aborted) return;
              part[i] = r;
              this.patch({ loaded: part.reduce((x, y) => x + y, 0) / part.length });
            },
          },
          signal,
        ).catch((e: Error) => {
          if (signal.aborted) return;
          console.error('[stage] stem', a.path, e);
          abort.abort();
          this.play({ t: 'pause' });
          this.patch({ status: 'failed', buffering: false });
          bad(e);
        });
      });
    });
  }
  setSingers(
    singers: Singer[],
    chart: Chart | null,
    o: { keep?: boolean; scoring?: boolean; shared?: boolean } = {},
  ) {
    const source = this.source;
    if (!source) return;
    const keep = !!o.keep,
      opts = (source.opts = {
        ...source.opts,
        scoring: o.scoring ?? source.opts.scoring,
        shared: o.shared ?? source.opts.shared,
      }),
      src = (source.src = { ...source.src, chart });
    this.singers = singers;
    if (!source.up) return;
    const voices: Voice[] = singers
      .filter((s) => s.source !== 'remote')
      .map((s) => ({
        who: singerKey(s),
        part: s.part,
        scorePart: s.scorePart,
        mic: s.source === 'local' ? (s.mic ?? null) : null,
      }));
    if (!keep) this.shifted = 0;
    this.songFx(chart);
    this.options();
    this.work({
      t: 'load',
      chart,
      f0: src.f0 ?? null,
      voices,
      remote: singers.filter((s) => s.source === 'remote').map((s) => s.part),
      key: this.tune.key,
      rate: this.tune.rate,
      difficulty: opts.difficulty,
      scoring: opts.scoring !== false,
      shared: !!opts.shared,
      keep,
    });
  }
  unload() {
    this.setRecorded([], []);
    this.source = null;
    this.lead.swap?.abort();
    this.lead = { path: null, busy: false, off: false, swap: null };
    this.abort?.abort();
    this.abort = null;
    for (const t of this.timers) clearTimeout(t);
    this.timers.clear();
    this.play({ t: 'close' });
    this.time.clear();
    this.mics.setMarks([], null);
    this.guide = null;
    this.patch({ status: 'empty', loaded: 0, buffering: false });
  }

  // ---- Control ----
  setTune(p: Partial<Tune>) {
    const old = this.tune,
      t = (this.tune = { ...old, ...p });
    if (t.key !== old.key || t.rate !== old.rate) {
      this.play({ t: 'tune', key: t.key, rate: t.rate });
      this.work({ t: 'tune', key: t.key, rate: t.rate });
      this.mics.setTune(t.key, t.rate);
    }
    if (JSON.stringify(t.loop) !== JSON.stringify(old.loop)) this.play({ t: 'loop', loop: t.loop });
    if (t.voice !== old.voice) this.voice();
    if (p.mix) this.mixer();
    if (p.mix || t.fillIn !== old.fillIn) this.options();
    if (t.playing !== old.playing && this.state.status === 'ready')
      this.play({ t: t.playing ? 'play' : 'pause' });
  }
  /**
   * Switch to playing only one person (or back): mute first, replace the content of the lead vocal
   * track, then restore the volume. The backing track is not interrupted.
   */
  private voice() {
    const song = this.source?.src.song,
      now = this.lead;
    if (!song || !now.path) return;
    const a = soloStem(song, this.tune.voice) ?? pickStems(song)?.[1];
    if (!a) return;
    if (a.path === now.path) {
      if (!now.swap) now.off = false;
      this.mixer();
      return;
    }
    now.off = true;
    this.mixer();
    if (now.busy) return; // Runs again after loading finishes.
    now.swap?.abort();
    const swap = (now.swap = new AbortController()),
      { signal } = swap;
    now.path = a.path;
    decodeStem(
      fileUrl(song.id, a.path),
      this.ctx,
      {
        pcm: (index, data) => {
          if (!signal.aborted)
            this.play({ t: 'pcm', stem: 1, index, data, upto: Infinity }, [data.buffer]);
        },
        progress: () => {},
        end: () => {
          if (signal.aborted) return;
          this.gains[1] = linear(a);
          now.off = false;
          now.swap = null;
          this.mixer();
          this.options();
        },
      },
      signal,
    ).catch((e: Error) => {
      if (!signal.aborted) console.error('[stage] guide', a.path, e);
    });
  }
  private mixer() {
    const m: Mix = this.tune.mix,
      solo = this.source && soloStem(this.source.src.song, this.tune.voice);
    this.play({
      t: 'gain',
      g: [
        m.instrumental * this.gains[0],
        this.lead.off ? 0 : (this.guide ?? m.lead) * this.gains[1],
        solo ? 0 : m.backing * this.gains[2],
      ],
    });
    this.mics.setLevel(m.mic);
    this.chorus.gain.setTargetAtTime(m.mic, this.ctx.currentTime, 0.03);
  }
  setOffset(ms: number) {
    this.shifted = ms;
    this.work({ t: 'shift', ms });
    this.mics.setTiming(this.roundTrip() / 1000, ms);
  }
  seek(ms: number) {
    this.play({ t: 'seek', pos: ms });
  }
  setGuide(level: number | null) {
    this.guide = level;
    this.mixer();
  }
  /** Speaker device; ignored when the browser does not support it. */
  async setOutput(id: string | null | undefined) {
    const c = this.ctx as AudioContext & { setSinkId?(id: string): Promise<void> };
    await c.setSinkId?.(id ?? '').catch((e) => console.warn('[stage] output device', e));
  }
  private loud = 1;
  private hushed = false;
  setMaster(v: number) {
    this.loud = v;
    if (!this.hushed) this.master.gain.setTargetAtTime(v, this.ctx.currentTime, 0.03);
  }
  async hush(ms: number) {
    if (this.hushed || this.dead) return;
    this.hushed = true;
    const g = this.master.gain,
      at = this.ctx.currentTime,
      v = g.value;
    g.cancelScheduledValues(at);
    g.setValueAtTime(v, at);
    g.linearRampToValueAtTime(0, at + ms / 1000);
    await new Promise((r) => setTimeout(r, ms + 20));
  }
  private speak() {
    if (!this.hushed) return;
    this.hushed = false;
    const g = this.master.gain;
    g.cancelScheduledValues(this.ctx.currentTime);
    g.setTargetAtTime(this.loud, this.ctx.currentTime, 0.01);
  }
  async unlock() {
    await this.ctx.resume().catch(() => {});
    return this.ctx.state === 'running';
  }
  finish(): Promise<{ singer: Singer; score: ScoreResult }[]> {
    return this.ask<{ who: string; score: ScoreResult }[]>(
      (id) => ({ t: 'finish', id }),
      FINISH_MS,
    ).then((r) =>
      (r ?? []).flatMap((x) => {
        const singer = this.singers.find((s) => singerKey(s) === x.who);
        return singer ? [{ singer, score: x.score }] : [];
      }),
    );
  }

  setRecorded(mics: Recorded[], people: string[]) {
    this.work({ t: 'record', mics, people });
  }
  voices(): Promise<Voiced[]> {
    return this.ask<Voiced[]>((id) => ({ t: 'voices', id }), FINISH_MS).then((r) => r ?? []);
  }

  // ---- Microphone ----
  get micOptions() {
    return this.micOpts;
  }
  /** The room's howling prevention setting. */
  setGuard(room: boolean | null) {
    this.mics.setGuard(room);
  }
  setMicFx(index: number, fx: VoiceFx) {
    this.micOpts = {
      ...this.micOpts,
      mics: this.micOpts.mics.map((m, i) => (i === index ? { ...m, fx } : m)),
    };
    this.mics.setFx(index, fx);
  }
  /**
   * Pitch correction and harmony follow the melody each singer is to sing; in a duet they are not
   * pulled toward the other part's notes.
   */
  private songFx(chart: Chart | null) {
    const song = this.source?.src.song,
      base = { key: song?.musical_key ?? null, bpm: song?.bpm ?? null },
      all = chart?.notes.length ? JSON.stringify(chart) : null,
      songs = this.micOpts.mics.map(() => ({ ...base, chart: all }));
    if (chart && all)
      for (const s of this.singers)
        if (s.source === 'local' && s.mic !== undefined && s.scorePart !== 'all') {
          const own = chart.notes.filter((n) => n.part === s.scorePart || n.part === 'all');
          if (own.length)
            songs[s.mic] = { ...base, chart: JSON.stringify({ ...chart, notes: own }) };
        }
    this.mics.setSongs(songs);
    this.chartNow = chart;
  }
  async setMics(o: MicOptions) {
    const more = o.mics.length !== this.micOpts.mics.length;
    this.micOpts = o;
    if (more) this.songFx(this.chartNow);
    await this.ready;
    this.options();
    await this.mics.apply(o);
    this.options();
  }
  /** The local microphone with effects applied, for sending over WebRTC. */
  micStream(index = 0) {
    return this.mics.stream(index);
  }
  /**
   * Play test tones from the speakers and capture them with the microphone to measure round-trip
   * latency.
   */
  calibrate(mic = 0): Promise<Calibration> {
    const c = chirp(SR),
      b = this.ctx.createBuffer(1, c.length, SR);
    b.copyToChannel(c as Float32Array<ArrayBuffer>, 0);
    const t0 = this.ctx.currentTime + 0.4,
      clicks = Array.from({ length: 8 }, (_, i) => t0 + i * 0.7);
    for (const at of clicks) {
      const s = this.ctx.createBufferSource();
      s.buffer = b;
      s.connect(this.ctx.destination);
      s.start(at);
    }
    return this.ask<Calibration>(
      (id) => ({ t: 'calibrate', id, mic, clicks, until: clicks[7] + 0.75 }),
      12_000,
    ).then((r) => r ?? { roundTripMs: 0, confidence: 0 });
  }

  // ---- Remote singers and online sync ----
  pushPitch(part: Part, frames: PitchFrame[]) {
    if (frames.some((f) => f.midi != null)) this.work({ t: 'voiced', part, at: performance.now() });
    this.events.emit('pitch', { part, frames, local: false });
  }
  pushLive(score: LiveScore) {
    this.events.emit('live', { score, local: false });
  }
  /**
   * Other people's voices connect here, and their volume follows the microphones in the mix.
   * Latency compensation is handled on the WebRTC side.
   */
  audio() {
    return { context: this.ctx, destination: this.chorus as AudioNode };
  }
  /**
   * Treat external audio (such as a phone microphone's WebRTC stream) as a microphone for pitch
   * detection and scoring. `latencyMs` is the time from singing to arriving here. Returns a remove
   * function.
   */
  async addMicStream(index: number, stream: MediaStream, latencyMs: () => number) {
    await this.ready;
    const source = this.ctx.createMediaStreamSource(stream),
      tap = new AudioWorkletNode(this.ctx, 'kara-mic', {
        numberOfInputs: 1,
        numberOfOutputs: 0,
        channelCount: 1,
        channelCountMode: 'explicit',
      }),
      ch = new MessageChannel(),
      el = new Audio();
    el.srcObject = stream;
    el.muted = true;
    // Chromium needs an element to be playing for a remote stream to produce sound.
    void el.play().catch(() => {});
    source.connect(tap);
    tap.port.postMessage({ port: ch.port1 }, [ch.port1]);
    this.work({ t: 'mic', index, port: ch.port2 }, [ch.port2]);
    const tell = () =>
      this.work({
        t: 'mic-delay',
        index,
        rt:
          latencyMs() / 1000 +
          (this.ctx.outputLatency || this.ctx.baseLatency || 0.02) +
          this.hidden(),
      });
    tell();
    const id = setInterval(tell, 2000);
    this.streams++;
    this.options();
    return () => {
      clearInterval(id);
      this.streams--;
      this.options();
      this.work({ t: 'unmic', index });
      tap.port.postMessage({ stop: true });
      source.disconnect();
      el.srcObject = null;
    };
  }
  setPlaybackDelay(ms: number) {
    this.delay = Math.max(0, ms);
  }
  /**
   * Follow an external clock (online room). Pass a function returning the target position; null
   * makes this its own clock.
   */
  follow(clock: (() => number) | null) {
    this.clock = clock;
    clearInterval(this.follower);
    if (!clock) {
      this.setSlew(1);
      return;
    }
    this.follower = setInterval(() => {
      if (!this.playing || this.state.status !== 'ready' || this.tune.loop) return;
      const want = clock() - this.delay * this.tune.rate;
      if (want < 0) return;
      const r = followClock(want - this.position(), this.slew !== 1);
      if (r.jump) {
        this.setSlew(1);
        // The new position is heard only after it has started and passed the output latency. Without
        // the latter, the next check would find the same error again and jump forever.
        const start = this.tune.rate !== 1 || this.tune.key ? 260 : 20,
          output = Math.max(0, this.ctx.currentTime - this.now()) * 1000;
        this.seek(want + (start + output) * this.tune.rate);
      } else this.setSlew(r.slew);
    }, 700);
  }
  get following() {
    return !!this.clock;
  }
  private setSlew(k: number) {
    if (k !== this.slew) {
      this.slew = k;
      this.play({ t: 'slew', k });
    }
  }

  dispose() {
    this.dead = true;
    for (const done of [...this.jobs.values()]) done(null);
    this.unload();
    clearInterval(this.follower);
    this.mics.dispose();
    this.worker.terminate();
    this.events.clear();
    void this.ctx.close().catch(() => {});
  }
}
