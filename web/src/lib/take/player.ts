/**
 * Performance replay: backing track, backing vocals, original vocals and each person's voice are
 * decoded separately, with volumes and timing adjustable at any time. Exported audio is mixed by
 * the server; the same rules are used here, so it sounds the same.
 */
import { rtc } from '@/lib/rtc';
import { playback } from '@/lib/state/speaker';
import { quiet } from '@/lib/state/where.svelte';
import { stemUrl, voiceUrl, type StemKind } from '@/lib/api';
import { ApiFail } from '@/lib/api/client';
import type { Take } from '@/lib/api/types/Take';
import { fromDb, merge, ramps, type Span } from './envelope';
import { aborted, getFile } from './files';
import { levelAt, type Cut } from './range';
import { DEFAULT_VOICE, fxOf, type Choices } from './settings';

/**
 * A piece of audio; `at` is the second in the recording. In a relay only the times when each person
 * sounds are kept, so even eight people do not take much memory.
 */
type Piece = { at: number; buffer: AudioBuffer };
type Track = { key: string; url: string; pieces: Piece[]; seconds: number };
type Live = { sources: AudioBufferSourceNode[]; level: GainNode; env: GainNode; key: string };
/**
 * Added before and after each piece, so there is still audio for the fades and slight time offsets.
 */
const EDGE = 0.15;
/** Preparation time before playback starts, so all tracks start at the same instant. */
const AHEAD = 0.06;
/** How long the browser may take to allow sound, in milliseconds. */
const ALLOW = 1500;

/** Keep only the parts that will sound. */
export function cut(
  b: AudioBuffer,
  spans: Span[],
  rate: number,
  make = (length: number, channels: number, sampleRate: number) =>
    new AudioBuffer({ length, numberOfChannels: channels, sampleRate }),
): Piece[] {
  if (!spans.length) return [{ at: 0, buffer: b }];
  const sr = b.sampleRate,
    out: Piece[] = [],
    list = merge(spans.map(([a, z]): Span => [a / 1000 / rate - EDGE, z / 1000 / rate + EDGE]));
  if (list.reduce((n, [a, z]) => n + z - a, 0) > b.duration * 0.9) return [{ at: 0, buffer: b }];
  for (const [a, z] of list) {
    const i = Math.max(0, Math.floor(a * sr)),
      n = Math.min(b.length, Math.ceil(z * sr)) - i;
    if (n <= 0) continue;
    const c = make(n, b.numberOfChannels, sr);
    for (let k = 0; k < b.numberOfChannels; k++)
      c.copyToChannel(b.getChannelData(k).subarray(i, i + n), k);
    out.push({ at: i / sr, buffer: c });
  }
  return out;
}
const LIMIT = { threshold: -4, knee: 0, ratio: 20, attack: 0.002, release: 0.12 };
/**
 * The browser's compressor adds makeup gain automatically, and each computes it differently. Try
 * once with a very quiet sound and subtract the excess, so volume does not change when there is no
 * compression.
 */
let boost: Promise<number> | undefined;
const boosted = () =>
  (boost ??= (async () => {
    const c = new OfflineAudioContext(1, 9600, 48000),
      s = c.createConstantSource(),
      k = c.createDynamicsCompressor();
    for (const [n, v] of Object.entries(LIMIT)) k[n as keyof typeof LIMIT].value = v;
    s.offset.value = 0.01;
    s.connect(k).connect(c.destination);
    s.start();
    const y = (await c.startRendering()).getChannelData(0).at(-1)! / 0.01;
    return y > 0.5 && y < 4 ? y : 1;
  })().catch(() => 1));
/**
 * On low-memory devices (mostly phones) the backing track is also downsampled, which is good enough
 * for preview.
 */
const small = () =>
  ((navigator as { deviceMemory?: number }).deviceMemory ?? 8) <= 4 ||
  matchMedia('(pointer: coarse)').matches;

export type PlayerState = {
  /** 0–1 */
  progress: number;
  ready: boolean;
  playing: boolean;
  /** Play was pressed but it is still loading */
  waiting: boolean;
  error: unknown;
};
export class TakePlayer {
  readonly rate: number;
  state: PlayerState = { progress: 0, ready: false, playing: false, waiting: false, error: null };
  /** Length of the music in seconds; 0 before loading */
  seconds = 0;
  private ctx: AudioContext | null = null;
  private limit: AudioNode | null = null;
  /** Master volume of this playback; faded out on stop, and a new one is used next time */
  private bus: GainNode | null = null;
  private tracks = new Map<string, Track>();
  private jobs = new Map<string, { url: string; stop: AbortController; done: number }>();
  private live = new Map<string, Live>();
  private startAt = 0;
  private from = 0;
  private gone = false;
  private want = false;
  private end: ReturnType<typeof setTimeout> | undefined;
  private allow: ReturnType<typeof setTimeout> | undefined;
  private queue: Promise<unknown> = Promise.resolve();
  private missing = new Set<string>();
  private stopAt: number | null = null;
  private run = 0;
  /** Play only this segment, on repeat */
  private cut: Cut | null = null;
  constructor(
    private take: Take,
    private id: string,
    private choices: Choices,
    private onchange: (s: PlayerState) => void = () => {},
  ) {
    this.rate = take.voices[0]?.meta.rate || take.performances.find((p) => p.id === id)?.rate || 1;
  }

  private set(s: Partial<PlayerState>) {
    if (this.gone) return;
    this.state = { ...this.state, ...s };
    this.onchange(this.state);
  }
  /** Which audio the current settings need. Ones at volume 0 are not downloaded yet. */
  private wanted(): { key: string; url: string; rate: number; spans: Span[] }[] {
    const c = this.choices.levels,
      low = small(),
      stem = (k: StemKind, rate: number) => ({
        key: k as string,
        url: stemUrl(this.id, k),
        rate,
        spans: [] as Span[],
      }),
      fill = c.fill && this.take.fill.length > 0;
    return [
      stem('instrumental', low ? 32000 : 48000),
      ...(c.backing > 0 ? [stem('backing', 24000)] : []),
      ...(c.lead > 0 || fill ? [stem('lead', 24000)] : []),
      ...this.take.voices
        .filter((v) => !this.voice(v.performance_id).mute)
        .map((v) => ({
          key: v.performance_id,
          url: voiceUrl(v.performance_id, fxOf(this.voice(v.performance_id)), this.into(v)),
          rate: 24000,
          spans: v.windows,
        })),
    ].filter((x) => !this.missing.has(x.key));
  }
  /**
   * When each person's key differs, the voice is shifted to the key of this backing track; when all
   * are the same the URL is unchanged and the same cache is used.
   */
  private into(v: Take['voices'][number]) {
    const own = this.take.voices.find((x) => x.performance_id === this.id);
    return own && JSON.stringify(own.meta.keys) !== JSON.stringify(v.meta.keys)
      ? this.id
      : v.performance_id;
  }
  private voice(id: string) {
    return this.choices.voices[id] ?? DEFAULT_VOICE;
  }
  /** Load the audio still missing. Ones already loading are not restarted. */
  load() {
    if (this.gone) return;
    const list = this.wanted(),
      keep = new Map(list.map((x) => [x.key, x.url]));
    for (const [k, j] of this.jobs)
      if (keep.get(k) !== j.url) {
        j.stop.abort();
        this.jobs.delete(k);
      }
    for (const x of list) {
      if (this.tracks.get(x.key)?.url === x.url || this.jobs.get(x.key)?.url === x.url) continue;
      const job = { url: x.url, stop: new AbortController(), done: 0 };
      this.jobs.set(x.key, job);
      void this.fetch(x, job);
    }
    this.report();
  }
  private async fetch(
    x: ReturnType<TakePlayer['wanted']>[number],
    job: { url: string; stop: AbortController; done: number },
  ) {
    const mine = () => !this.gone && this.jobs.get(x.key) === job;
    try {
      const data = await getFile(x.url, job.stop.signal, (n) => {
        if (mine()) {
          job.done = n * 0.85;
          this.report();
        }
      });
      // Decode one at a time: the browser first expands to the original sample rate, and doing them
      // together would use several times the memory
      const next = this.queue.then(async () => {
        if (!mine()) return null;
        const b = await new OfflineAudioContext(1, 1, x.rate).decodeAudioData(data);
        return { pieces: cut(b, x.spans, this.rate), seconds: b.duration };
      });
      this.queue = next.catch(() => {});
      const got = await next;
      if (!got || !mine()) return;
      this.jobs.delete(x.key);
      this.tracks.set(x.key, { key: x.key, url: x.url, ...got });
      if (x.key === 'instrumental') this.seconds = got.seconds;
      if (this.state.playing) this.join(x.key);
    } catch (e) {
      if (!mine() || aborted(e)) return;
      this.jobs.delete(x.key);
      // Some songs have no backing vocals or original vocals
      if (
        e instanceof ApiFail &&
        e.code === 'not_found' &&
        (x.key === 'backing' || x.key === 'lead')
      )
        this.missing.add(x.key);
      else {
        for (const j of this.jobs.values()) j.stop.abort();
        this.jobs.clear();
        this.want = false;
        playback(false);
        this.set({ error: e, waiting: false });
        return;
      }
    }
    this.report();
  }
  private report() {
    const list = this.wanted(),
      done = list.reduce(
        (a, x) =>
          a + (this.tracks.get(x.key)?.url === x.url ? 1 : (this.jobs.get(x.key)?.done ?? 0)),
        0,
      ),
      left = list.filter((x) => this.tracks.get(x.key)?.url !== x.url);
    this.set({
      progress: list.length ? done / list.length : 1,
      ready: !left.length,
      ...(left.length ? {} : { error: null }),
    });
    if (!left.length && this.want && this.ctx?.state === 'running') {
      this.want = false;
      this.begin();
    }
  }
  /**
   * Must be called at the moment the button is pressed, or phones will not allow sound. If not
   * loaded yet, starts automatically after loading. When the browser does not allow sound, it goes
   * back to not playing, and the next press starts it.
   */
  private hush = () => this.pause();
  play(at?: number, stopAt: number | null = null) {
    if (!quiet.ask(this.hush)) return;
    if (this.gone) return;
    if (this.state.playing) this.halt();
    if (at !== undefined) this.from = Math.max(0, at);
    this.stopAt = stopAt;
    if (!this.ctx) this.open();
    playback(rtc.mic === 'off');
    this.set({ error: null });
    this.want = true;
    this.set({ waiting: true });
    void this.ctx!.resume().then(
      () => this.report(),
      () => {},
    );
    clearTimeout(this.allow);
    this.allow = setTimeout(() => {
      if (this.want && this.ctx?.state !== 'running') this.pause();
    }, ALLOW);
    this.load();
  }
  private open() {
    const c = (this.ctx = new AudioContext({ latencyHint: 'playback' })),
      limit = c.createDynamicsCompressor(),
      trim = c.createGain();
    for (const [n, v] of Object.entries(LIMIT)) limit[n as keyof typeof LIMIT].value = v;
    void boosted().then((x) => {
      trim.gain.value = 1 / x;
    });
    limit.connect(trim).connect(c.destination);
    this.limit = limit;
  }
  /** Play only a segment and repeat it from the start; null is the whole song. */
  loop(cut: Cut | null) {
    this.cut = cut;
    if (this.state.playing) {
      this.halt();
      this.begin();
    } else if (cut) this.from = this.inside(this.from);
  }
  private inside(ms: number) {
    const c = this.cut;
    return c && (ms < c.from || ms > c.to - 30) ? c.from : ms;
  }
  private begin() {
    const c = this.ctx!,
      cut = this.stopAt === null ? this.cut : null;
    if (cut) this.from = this.inside(this.from);
    if (this.from >= this.seconds * 1000 * this.rate - 50) this.from = 0;
    const run = ++this.run;
    this.startAt = c.currentTime + AHEAD;
    this.bus = c.createGain();
    if (cut) this.bus.connect(this.edge(cut)).connect(this.limit!);
    else this.bus.connect(this.limit!);
    for (const k of this.tracks.keys()) this.join(k);
    this.set({ playing: true, waiting: false });
    // Timers slow down in background tabs, so stopping is also driven by the ended event of the
    // music itself
    const music = this.live.get('instrumental')?.sources.at(-1);
    if (music)
      music.onended = () => {
        if (run !== this.run || !this.state.playing) return;
        if (cut) this.again(cut);
        else this.finish(this.seconds * 1000 * this.rate);
      };
    if (cut?.ends)
      this.end = setTimeout(
        () => {
          if (run === this.run) this.again(cut);
        },
        Math.max(0, (cut.to - this.from) / this.rate) + AHEAD * 1000,
      );
    if (this.stopAt !== null) {
      const at = this.stopAt;
      this.end = setTimeout(
        () => {
          if (run === this.run) this.finish(at);
        },
        Math.max(0, (at - this.from) / this.rate) + AHEAD * 1000,
      );
    }
  }
  private again(cut: Cut) {
    this.halt();
    this.from = cut.from;
    this.begin();
  }
  /** Fades at both ends, the same as in export. No sound outside the range. */
  private edge(cut: Cut): GainNode {
    const g = this.ctx!.createGain(),
      r = this.rate,
      at = (ms: number) => this.startAt + (ms - this.from) / 1000 / r,
      p = g.gain;
    p.setValueAtTime(levelAt(cut, this.from, r), this.startAt);
    for (const [ms, v] of [
      [cut.from + cut.in * r, 1],
      ...(cut.ends
        ? [
            [cut.to - Math.max(cut.out, 10) * r, 1],
            [cut.to, 0],
          ]
        : []),
    ])
      if (ms > this.from) p.linearRampToValueAtTime(v, at(ms));
    return g;
  }
  private finish(at: number) {
    this.halt();
    this.from = at;
    playback(false);
    this.set({ playing: false });
  }
  /**
   * Connect a track at the current playback position. When effects change, the new audio takes over
   * directly.
   */
  private join(key: string) {
    const c = this.ctx,
      tr = this.tracks.get(key);
    if (!c || !this.bus || !tr) return;
    const old = this.live.get(key);
    if (old) this.drop(old);
    const now = Math.max(this.startAt, c.currentTime + 0.02),
      t0 = this.from / 1000 / this.rate + (now - this.startAt),
      level = c.createGain(),
      env = c.createGain(),
      v = this.take.voices.find((x) => x.performance_id === key),
      delay = v ? this.voice(key).delay / 1000 : 0,
      spans = v ? merge(v.windows) : key === 'lead' ? this.fillSpans() : [];
    // Original vocals: the whole-song volume plus whatever "fill lines" is short of. Filled lines
    // are as loud as the backing track, the same as the server mix
    level.gain.value = this.gain(key);
    if (key === 'lead') env.gain.value = 0;
    else this.shape(env.gain, spans, t0 - delay, now);
    level.connect(this.bus);
    env.connect(key === 'lead' ? this.bus : level);
    if (key === 'lead' && spans.length)
      this.shape(
        env.gain,
        spans,
        t0,
        now,
        Math.max(0, this.choices.levels.instrumental - this.choices.levels.lead),
      );
    const sources = tr.pieces.flatMap((p) => {
      const from = p.at + delay - t0;
      if (from + p.buffer.duration <= 0) return [];
      const s = c.createBufferSource();
      s.buffer = p.buffer;
      if (key === 'lead') s.connect(level);
      s.connect(env);
      s.start(now + Math.max(0, from), Math.max(0, -from));
      return [s];
    });
    this.live.set(key, { sources, level, env, key });
  }
  private fillSpans() {
    return this.choices.levels.fill ? merge(this.take.fill) : [];
  }
  private shape(p: AudioParam, spans: Span[], t0: number, now: number, scale = 1) {
    const at = t0 * 1000 * this.rate;
    ramps(spans, at).forEach((q, i) => {
      const t = now + (q.t - at) / 1000 / this.rate;
      if (i) p.linearRampToValueAtTime(q.v * scale, t);
      else p.setValueAtTime(q.v * scale, t);
    });
  }
  private gain(key: string): number {
    const l = this.choices.levels;
    if (key === 'instrumental' || key === 'backing' || key === 'lead') return l[key];
    const v = this.voice(key),
      g = this.take.voices.find((x) => x.performance_id === key)?.gain_db ?? 0;
    return v.mute ? 0 : v.level * fromDb(g);
  }
  private drop(x: Live) {
    for (const s of x.sources) {
      s.onended = null;
      try {
        s.stop();
      } catch {
        /* Not started yet */
      }
      s.disconnect();
    }
    x.level.disconnect();
    x.env.disconnect();
    this.live.delete(x.key);
  }
  /**
   * Change settings. Volume changes at once; time offset and line filling reconnect; effects
   * require downloading that person's voice again.
   */
  update(next: Choices) {
    const old = this.choices;
    this.choices = next;
    if (this.gone) return;
    if (this.ctx)
      for (const x of this.live.values())
        x.level.gain.setTargetAtTime(this.gain(x.key), this.ctx.currentTime, 0.02);
    if (this.state.playing) {
      for (const v of this.take.voices)
        if (
          (old.voices[v.performance_id] ?? DEFAULT_VOICE).delay !==
          this.voice(v.performance_id).delay
        )
          this.join(v.performance_id);
      if (
        old.levels.fill !== next.levels.fill ||
        (next.levels.fill &&
          this.take.fill.length &&
          (old.levels.lead !== next.levels.lead ||
            old.levels.instrumental !== next.levels.instrumental))
      )
        this.join('lead');
    }
    if (this.tracks.size || this.jobs.size) this.load();
  }
  /** The position being heard now, in song milliseconds. */
  get position(): number {
    const c = this.ctx;
    if (!this.state.playing || !c) return this.from;
    const heard = c.currentTime - (c.outputLatency || c.baseLatency || 0) - this.startAt;
    return Math.min(
      this.seconds * 1000 * this.rate,
      this.from + Math.max(0, heard) * 1000 * this.rate,
    );
  }
  /** How loud the voice is in each slice of time, 0 to 1. null if not loaded yet. */
  peaks(n: number): number[] | null {
    const list = this.take.voices.flatMap((v) => this.tracks.get(v.performance_id) ?? []),
      total = this.seconds;
    if (!list.length || !total) return null;
    const out = new Array<number>(n).fill(0);
    for (const x of list)
      for (const p of x.pieces) {
        const d = p.buffer.getChannelData(0),
          sr = p.buffer.sampleRate;
        for (let i = 0; i < d.length; i += 64) {
          const k = Math.min(n - 1, Math.floor(((p.at + i / sr) / total) * n)),
            v = Math.abs(d[i]);
          if (v > out[k]) out[k] = v;
        }
      }
    const top = Math.max(...out, 1e-4);
    return out.map((v) => v / top);
  }
  private halt() {
    this.from = this.position;
    this.run++;
    clearTimeout(this.end);
    const c = this.ctx!,
      bus = this.bus,
      at = c.currentTime,
      all = [...this.live.values()].flatMap((x) => x.sources);
    this.live.clear();
    this.bus = null;
    this.state = { ...this.state, playing: false };
    bus?.gain.setValueAtTime(1, at);
    bus?.gain.linearRampToValueAtTime(0, at + 0.02);
    for (const s of all) {
      s.onended = null;
      try {
        s.stop(at + 0.03);
      } catch {
        /* Not started yet */
      }
    }
  }
  pause() {
    quiet.done(this.hush);
    playback(false);
    clearTimeout(this.allow);
    this.want = false;
    if (this.state.playing) this.halt();
    this.set({ playing: false, waiting: false });
    const run = this.run;
    setTimeout(() => {
      if (run === this.run && !this.want && !this.state.playing)
        void this.ctx?.suspend().catch(() => {});
    }, 80);
  }
  seek(ms: number) {
    const on = this.state.playing;
    if (on) this.halt();
    this.from = Math.max(0, ms);
    this.stopAt = null;
    if (on) this.begin();
  }
  retry() {
    this.set({ error: null });
    this.load();
  }
  /** Stop and release all audio. */
  dispose() {
    this.want = false;
    if (this.state.playing) this.halt();
    this.gone = true;
    playback(false);
    clearTimeout(this.end);
    clearTimeout(this.allow);
    for (const j of this.jobs.values()) j.stop.abort();
    this.jobs.clear();
    this.tracks.clear();
    void this.ctx?.close().catch(() => {});
    this.ctx = null;
  }
}
