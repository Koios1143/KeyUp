/**
 * Audio thread: mix the tracks (16-bit, held in memory) → through signalsmith-stretch when needed →
 * output.
 * At the original key and speed it outputs directly without any processing. All jumps are done on
 * the virtual stream, so they stay sample-accurate even with speed and key changes.
 * The position is reported to the UI and the analysis Worker as Marks (context time → song
 * position), and is the only playback clock source in the whole system.
 */
import { release, type AudioWorkletProcessorLike } from './capture.worklet';
import 'signalsmith-stretch';
import type { Mark } from './clock';
import { MIN_LOOP, Splice, SR, type Loop } from './timeline';

export const CHUNK = 65536;
export type ToPlayer =
  | { t: 'open'; stems: number; frames: number }
  | { t: 'pcm'; stem: number; index: number; data: Int16Array; upto: number }
  | { t: 'end'; stem: number; frames: number }
  | { t: 'close' }
  | { t: 'play' }
  | { t: 'pause' }
  | { t: 'seek'; pos: number }
  | { t: 'tune'; rate: number; key: number }
  | { t: 'slew'; k: number }
  | { t: 'loop'; loop: [number, number] | null }
  | { t: 'gain'; g: number[] }
  | { t: 'fill'; level: number; to: number }
  | { t: 'link'; port: MessagePort }
  | { t: 'tap'; on: boolean };
export type JumpReason = 'seek' | 'loop' | 'play' | 'pause';
export type FromPlayer =
  | { t: 'ready'; latency: number }
  | { t: 'mark'; mark: Mark; reason: JumpReason | 'tune'; from?: number }
  | { t: 'buffer'; on: boolean }
  | { t: 'ended' }
  | { t: 'tick'; at: number }
  | { t: 'ref'; frame: number; l: Float32Array; r: Float32Array; guide: Float32Array };

declare const currentFrame: number;
type Wasm = {
  HEAP8: Int8Array;
  exports?: { memory: WebAssembly.Memory };
  _setTransposeSemitones(s: number, limit: number): void;
  _setFormantSemitones(s: number, comp: boolean): void;
  _setFormantBase(f: number): void;
  _seek(n: number, rate: number): void;
  _process(i: number, o: number): void;
  _reset(): void;
};
type StretchBase = AudioWorkletProcessorLike & {
  wasmModule: Wasm;
  wasmReady?: boolean;
  config: Record<string, unknown>;
  configure(): void;
  bufferLength: number;
  buffersIn: number[];
  buffersOut: number[];
  inputLatencySeconds: number;
  outputLatencySeconds: number;
};
const { base, register } = release();
const Base = base as unknown as new (o?: unknown) => StretchBase;

type Stem = { chunks: (Int16Array | undefined)[]; ready: number; frames: number };
type Tune = { n: number; v: number; rate: number; semis: number; st: boolean };
const FADE = 480,
  WARM = Math.round(SR * 0.09),
  REF = 480;

class Player extends Base {
  /**
   * The parent class takes over message handling on port; give it an empty one and keep the real
   * one for ourselves.
   */
  // @ts-expect-error override as an accessor
  get port(): MessagePort {
    const s = this as unknown as { _p?: object };
    return (s._p ??= { postMessage() {}, onmessage: null }) as MessagePort;
  }
  private out: MessagePort;
  private link: MessagePort | null = null;
  private stems: Stem[] = [];
  private total = 0;
  private splice = new Splice(0, null);
  private loop: [number, number] | null = null;
  private want = false;
  private running = false;
  private starved = false;
  private dead = false;
  private head = 0;
  private tunes: Tune[] = [{ n: 0, v: 0, rate: 1, semis: 0, st: false }];
  private startAt = 0;
  private env = 0;
  private xf = 0;
  private stopping = false;
  private onStop: (() => void) | null = null;
  private rate = 1;
  private key = 0;
  private slew = 1;
  private gain = [0, 0, 0];
  private target = [0, 0, 0];
  private fill = 0;
  private fillTo = 0.9;
  private L = 0;
  private inLat = 0;
  private setup = false;
  private announced = -1;
  private announcedAt = 0;
  private bl = new Float32Array(128);
  private br = new Float32Array(128);
  private bg = new Float32Array(128);
  private wl = new Float32Array(0);
  private wr = new Float32Array(0);
  private tap = false;
  private ref = {
    frame: 0,
    at: 0,
    l: new Float32Array(REF),
    r: new Float32Array(REF),
    g: new Float32Array(REF),
  };

  constructor(o?: unknown) {
    super(o);
    this.out = super.port;
    this.out.onmessage = (e: MessageEvent<ToPlayer>) => this.handle(e.data);
  }
  private post(m: FromPlayer) {
    this.out.postMessage(m);
    if (m.t === 'mark') this.link?.postMessage(m);
  }

  private handle(m: ToPlayer) {
    switch (m.t) {
      case 'open':
        this.stems = Array.from({ length: m.stems }, () => ({ chunks: [], ready: 0, frames: -1 }));
        this.total = m.frames;
        this.want = this.running = this.starved = this.dead = this.stopping = false;
        this.onStop = null;
        this.loop = null;
        this.fill = 0;
        this.env = 0;
        this.xf = 0;
        this.head = 0;
        this.place(0);
        this.markStop('seek');
        break;
      case 'pcm': {
        const s = this.stems[m.stem];
        if (s) {
          s.chunks[m.index] = m.data;
          s.ready = m.upto;
        }
        break;
      }
      case 'end': {
        const s = this.stems[m.stem];
        if (s) {
          s.frames = m.frames;
          s.ready = Infinity;
        }
        if (this.stems.every((x) => x.frames >= 0))
          this.total = Math.max(...this.stems.map((x) => x.frames));
        break;
      }
      case 'close':
        this.stems = [];
        this.want = this.running = false;
        this.env = 0;
        break;
      case 'play':
        if (!this.stems.length) break;
        this.want = true;
        if (this.dead) {
          this.dead = false;
          this.place(0);
        }
        if (!this.running && !this.starved) this.begin('play');
        break; // While fading out, playback resumes on its own after stopping.
      case 'pause':
        this.want = false;
        if (this.starved) {
          this.starved = false;
          this.post({ t: 'buffer', on: false });
        }
        if (this.running) this.halt(() => this.markStop('pause'));
        break;
      case 'seek': {
        const from = this.songMs(this.headNow());
        const s = Math.max(0, (m.pos * SR) / 1000);
        this.dead = false;
        this.jump(() => {
          this.place(s);
          this.markStop('seek', from);
        });
        break;
      }
      case 'tune':
        if (m.rate !== this.rate || m.key !== this.key) {
          this.rate = m.rate;
          this.key = m.key;
          this.retune();
        }
        break;
      case 'slew':
        if (m.k !== this.slew) {
          this.slew = m.k;
          this.retune();
        }
        break;
      case 'loop':
        this.setLoop(m.loop);
        break;
      case 'gain':
        this.target = m.g;
        break;
      case 'fill':
        this.fill = m.level;
        this.fillTo = m.to;
        break;
      case 'link':
        this.link = m.port;
        m.port.onmessage = (e: MessageEvent<ToPlayer>) => this.handle(e.data);
        break;
      case 'tap':
        this.tap = m.on;
        this.ref.at = 0;
        break;
    }
  }

  // ---- Position ----
  private range(): Loop {
    const a = this.loop && Math.round((this.loop[0] * SR) / 1000),
      b = this.loop && Math.min(Math.round((this.loop[1] * SR) / 1000), this.total);
    return a !== null && b !== null && b - a >= MIN_LOOP ? [a, b] : null;
  }
  private place(song: number) {
    const r = this.range();
    this.splice = new Splice(
      Splice.entry(r, Math.round(Math.min(song, Math.max(0, this.total)))),
      r,
    );
    this.head = 0;
    this.announced = -1;
  }
  private seg(n: number): Tune {
    let t = this.tunes[0];
    for (const x of this.tunes) if (x.n <= n) t = x;
    return t;
  }
  private vAt(n: number) {
    const t = this.seg(n);
    return t.v + (n - t.n) * t.rate;
  }
  private headNow() {
    return this.running && currentFrame >= this.startAt ? this.vAt(currentFrame) : this.head;
  }
  /** At which context sample virtual position v will be played. */
  private nAt(v: number) {
    let t = this.tunes[0];
    for (const x of this.tunes) if (x.v <= v) t = x;
    return t.n + (v - t.v) / t.rate;
  }
  private songMs(v: number) {
    return (this.splice.frame(v) / SR) * 1000;
  }
  private mark(n: number, pos: number, rate: number, reason: JumpReason | 'tune', from?: number) {
    this.post({ t: 'mark', mark: { at: n / SR, pos, rate }, reason, from });
  }
  private markStop(reason: JumpReason, from?: number) {
    this.mark(currentFrame, this.songMs(this.head), 0, reason, from);
  }
  private neutral() {
    return this.key === 0 && Math.abs(this.rate - 1) < 1e-4;
  }

  // ---- Playback state ----
  private begin(reason: JumpReason) {
    const st = !this.neutral() && !!this.setup,
      n = currentFrame + (st ? this.L + WARM : 0),
      rate = this.rate * this.slew;
    this.tunes = [{ n, v: this.head, rate, semis: this.key, st }];
    this.startAt = n;
    this.running = true;
    this.stopping = false;
    this.xf = st ? 1 : 0;
    this.env = 0;
    this.announced = -1;
    if (st) this.wasmModule._reset();
    this.mark(n, this.songMs(this.head), rate, reason);
  }
  private halt(then: () => void) {
    const before = this.onStop;
    this.onStop = before
      ? () => {
          before();
          then();
        }
      : then;
    if (this.env <= 0) this.settle();
    else this.stopping = true;
  }
  /**
   * Fade-out complete: run the pending action, then decide whether to keep playing according to the
   * user's intent.
   */
  private settle(reason: JumpReason = 'play') {
    const fn = this.onStop;
    this.onStop = null;
    this.freeze();
    fn?.();
    if (this.want && !this.starved && !this.dead) this.begin(reason);
  }
  private freeze() {
    if (this.running && currentFrame >= this.startAt) this.head = this.vAt(currentFrame);
    this.running = false;
    this.stopping = false;
    this.env = 0;
  }
  /** Stop (if playing) → run → restart according to intent. */
  private jump(fn: () => void) {
    if (this.running) this.halt(fn);
    else {
      fn();
      if (this.starved && this.ready(this.head, SR)) {
        this.starved = false;
        this.post({ t: 'buffer', on: false });
      }
      if (this.want && !this.starved) this.begin('seek');
    }
  }
  private retune() {
    if (!this.running || this.stopping) return;
    const now = this.seg(currentFrame),
      st = !this.neutral(),
      rate = this.rate * this.slew;
    if (currentFrame < this.startAt) {
      this.begin('seek');
      return;
    }
    const n = currentFrame + (now.st ? this.L : st ? this.L + WARM : 0),
      v = this.vAt(n);
    if (!now.st && st) this.wasmModule._reset();
    this.tunes = this.tunes.filter((t) => t.n < n && t.n >= now.n);
    this.tunes.push({ n, v, rate, semis: this.key, st });
    if (n <= this.announcedAt) this.announced = -1;
    this.mark(n, this.songMs(v), rate, 'tune');
  }
  private setLoop(loop: [number, number] | null) {
    if (JSON.stringify(loop) === JSON.stringify(this.loop)) return;
    this.loop = loop;
    if (!this.stems.length) return;
    const v = this.headNow();
    if (this.dead || !this.splice.setLoop(this.range(), v)) {
      const s = this.splice.frame(v),
        from = this.songMs(v);
      this.jump(() => {
        this.place(s);
        this.markStop('seek', from);
      });
    } else this.announced = -1;
  }
  private ready(v: number, ahead: number) {
    const need = this.splice.frame(v) + ahead;
    return this.stems.every((s) => s.ready >= Math.min(need, this.total));
  }

  // ---- Sampling ----
  /** Mix the virtual stream [v, v+n) into l/r. `only` selects a single track. */
  private mix(
    v: number,
    n: number,
    l: Float32Array,
    r: Float32Array,
    g0: number[],
    g1: number[],
    only = -1,
  ) {
    this.splice.read(v, n, (off, song, len, e0, e1) => {
      for (let si = 0; si < this.stems.length; si++) {
        if (only >= 0 && si !== only) continue;
        const a = g0[si] ?? 0,
          b = g1[si] ?? 0;
        if (a < 1e-5 && b < 1e-5) continue;
        const chunks = this.stems[si].chunks,
          dg = (b - a) / n,
          de = (e1 - e0) / len;
        let i = Math.max(0, -song);
        while (i < len) {
          const at = song + i,
            ci = Math.floor(at / CHUNK),
            c = chunks[ci],
            from = at - ci * CHUNK,
            m = Math.min(len - i, CHUNK - from);
          if (c)
            for (let k = 0, p = from * 2; k < m; k++, p += 2) {
              if (p >= c.length) break;
              const o = off + i + k,
                g = ((a + dg * o) * (e0 + de * (i + k))) / 32768;
              l[o] += c[p] * g;
              r[o] += c[p + 1] * g;
            }
          i += m;
        }
      }
    });
  }
  /**
   * Read with cubic interpolation when nudging the speed; happens only briefly during online sync.
   */
  private mixSlow(
    v: number,
    rate: number,
    l: Float32Array,
    r: Float32Array,
    g0: number[],
    g1: number[],
  ) {
    const i0 = Math.floor(v) - 1,
      n = Math.ceil(128 * rate) + 5,
      a = new Float32Array(n),
      b = new Float32Array(n);
    this.mix(i0, n, a, b, g0, g1);
    for (let i = 0; i < 128; i++) {
      const p = v + i * rate - i0,
        k = Math.floor(p),
        f = p - k;
      l[i] += cubic(a, k, f);
      r[i] += cubic(b, k, f);
    }
  }

  process(_in: Float32Array[][], outputs: Float32Array[][]): boolean {
    const o = outputs[0],
      n = currentFrame;
    if (!o?.[0]) return true;
    if (this.wasmReady && !this.setup) {
      this.config = { blockMs: 120, intervalMs: 30, splitComputation: true };
      this.configure();
      this.L = Math.round(this.outputLatencySeconds * SR);
      this.inLat = Math.round(this.inputLatencySeconds * SR);
      this.wl = new Float32Array(this.bufferLength);
      this.wr = new Float32Array(this.bufferLength);
      this.setup = true;
      this.post({ t: 'ready', latency: this.L / SR });
      if (this.running && !this.neutral()) this.retune();
    }
    if (n % 1024 < 128) {
      this.link?.postMessage({ t: 'tick', at: n / SR } satisfies FromPlayer);
    }
    const l = o[0],
      r = o[1] ?? o[0];
    l.fill(0);
    r.fill(0);
    if (this.starved && this.want && this.ready(this.head, SR)) {
      this.starved = false;
      this.post({ t: 'buffer', on: false });
      this.begin('play');
    }
    if (!this.running) {
      this.feed(n, l, r);
      return true;
    }

    // When data is insufficient, stay in place until more than a second is available, then
    // continue.
    const lookahead = this.xf > 0 || !this.neutral() ? this.L + this.inLat + 256 : 256;
    if (
      !this.stopping &&
      !this.ready(Math.max(this.head, this.vAt(n)), lookahead * Math.max(1, this.rate))
    ) {
      this.starved = true;
      this.post({ t: 'buffer', on: true });
      this.halt(() => this.markStop('pause'));
    }
    if (!this.running) {
      this.feed(n, l, r);
      return true;
    }
    const prev = this.gain.slice();
    const want = [
      this.target[0] ?? 0,
      (this.target[1] ?? 0) +
        (Math.max(this.fillTo, this.target[1] ?? 0) - (this.target[1] ?? 0)) * this.fill,
      this.target[2] ?? 0,
    ];
    for (let i = 0; i < 3; i++) {
      this.gain[i] += (want[i] - this.gain[i]) * 0.16;
      if (Math.abs(want[i] - this.gain[i]) < 1e-4) this.gain[i] = want[i];
    }

    const now = this.seg(n),
      v = this.vAt(n),
      next = this.tunes.find((t) => t.st && t.n > n);
    const useStretch = this.setup && (now.st || this.xf > 0 || !!next);
    const { bl, br, bg } = this;
    bl.fill(0);
    br.fill(0);
    if (n >= this.startAt && (!now.st || this.xf < 1)) {
      if (now.rate === 1 || now.st) this.mix(Math.round(v), 128, bl, br, prev, this.gain);
      else this.mixSlow(v, now.rate, bl, br, prev, this.gain);
    }
    let sl: Float32Array | null = null,
      sr: Float32Array | null = null;
    if (useStretch) {
      const h = n + this.L,
        seg = this.seg(h),
        semis = seg.st ? seg.semis : (next?.semis ?? seg.semis),
        w = this.wasmModule,
        len = this.bufferLength,
        end = Math.round(this.vAt(h)) + this.inLat;
      this.wl.fill(0);
      this.wr.fill(0);
      this.mix(end - len, len, this.wl, this.wr, this.gain, this.gain);
      const mem = () => (w.exports ? w.exports.memory.buffer : w.HEAP8.buffer) as ArrayBuffer;
      new Float32Array(mem(), this.buffersIn[0], len).set(this.wl);
      new Float32Array(mem(), this.buffersIn[1], len).set(this.wr);
      w._setTransposeSemitones(semis, 8000 / SR);
      w._setFormantSemitones(0, false);
      w._setFormantBase(0);
      w._seek(len, seg.rate);
      w._process(0, 128);
      sl = new Float32Array(mem(), this.buffersOut[0], 128);
      sr = new Float32Array(mem(), this.buffersOut[1], 128);
    }
    const audible = n >= this.startAt,
      up = this.stopping ? -1 / FADE : 1 / FADE,
      to = now.st ? 1 : 0;
    for (let i = 0; i < 128; i++) {
      if (this.xf !== to)
        this.xf = to > this.xf ? Math.min(1, this.xf + 1 / FADE) : Math.max(0, this.xf - 1 / FADE);
      if (audible) this.env = Math.max(0, Math.min(1, this.env + up));
      const x = this.xf;
      l[i] = (bl[i] * (1 - x) + (sl ? sl[i] * x : 0)) * this.env;
      r[i] = (br[i] * (1 - x) + (sr ? sr[i] * x : 0)) * this.env;
    }
    if (this.tap) {
      bg.fill(0);
      if (!now.st && audible) {
        const t = this.wlOnly();
        this.mix(Math.round(v), 128, bg, t, prev, this.gain, 1);
      }
    }
    this.feed(n, l, r);

    const rate = now.rate,
      vEnd = v + 128 * rate,
      total = this.splice.end(this.total);
    // Report jumps slightly early so the screen is not a frame late.
    if (audible && !this.stopping) {
      const j = this.splice.nextJump(v);
      if (j && j.v !== this.announced && j.v - v < SR * 0.2 * rate) {
        const at = this.nAt(j.v);
        this.announced = j.v;
        this.announcedAt = at;
        this.mark(
          at,
          (j.s / SR) * 1000,
          this.seg(at).rate,
          'loop',
          this.songMs(v) + ((j.v - v) / SR) * 1000,
        );
        for (const t of this.tunes)
          if (t.n > at)
            this.mark(t.n, (j.s / SR) * 1000 + ((t.v - j.v) / SR) * 1000, t.rate, 'tune');
      }
    }
    if (audible && total !== null && vEnd >= total) {
      this.running = false;
      this.want = false;
      this.env = 0;
      this.head = total;
      this.dead = true;
      this.post({
        t: 'mark',
        mark: {
          at: n / SR,
          pos: (Math.min(this.total, this.splice.frame(total)) / SR) * 1000,
          rate: 0,
        },
        reason: 'pause',
      });
      this.post({ t: 'ended' });
      return true;
    }
    if (this.stopping && this.env <= 0) this.settle();
    return true;
  }
  private scratch = new Float32Array(128);
  private wlOnly() {
    this.scratch.fill(0);
    return this.scratch;
  }
  /** Reference signal for bleed removal. */
  private feed(n: number, l: Float32Array, r: Float32Array) {
    if (!this.tap || !this.link) return;
    const q = this.ref;
    for (let i = 0; i < 128; i++) {
      if (!q.at) q.frame = n + i;
      q.l[q.at] = l[i];
      q.r[q.at] = r[i];
      q.g[q.at] = this.running ? this.bg[i] : 0;
      if (++q.at === REF) {
        q.at = 0;
        const m: FromPlayer = { t: 'ref', frame: q.frame, l: q.l, r: q.r, guide: q.g };
        this.link.postMessage(m, [q.l.buffer, q.r.buffer, q.g.buffer]);
        q.l = new Float32Array(REF);
        q.r = new Float32Array(REF);
        q.g = new Float32Array(REF);
      }
    }
  }
}
function cubic(a: Float32Array, k: number, f: number) {
  const p0 = a[k - 1],
    p1 = a[k],
    p2 = a[k + 1],
    p3 = a[k + 2];
  return (
    p1 + 0.5 * f * (p2 - p0 + f * (2 * p0 - 5 * p1 + 4 * p2 - p3 + f * (3 * (p1 - p2) + p3 - p0)))
  );
}
register('kara-player', Player);

/** Microphone sampling, one packet every 10 milliseconds sent to the analysis Worker. */
const Proc = (
  globalThis as unknown as { AudioWorkletProcessor: new () => AudioWorkletProcessorLike }
).AudioWorkletProcessor;
class Mic extends Proc {
  private to: MessagePort | null = null;
  private buf = new Float32Array(REF);
  private at = 0;
  private frame = 0;
  private alive = true;
  constructor() {
    super();
    this.port.onmessage = (e: MessageEvent<{ port?: MessagePort; stop?: boolean }>) => {
      if (e.data.port) this.to = e.data.port;
      if (e.data.stop) this.alive = false;
    };
  }
  process(inputs: Float32Array[][]): boolean {
    const x = inputs[0]?.[0];
    if (!this.to) return this.alive;
    for (let i = 0; i < 128; i++) {
      if (!this.at) this.frame = currentFrame + i;
      this.buf[this.at] = x ? x[i] : 0;
      if (++this.at === REF) {
        this.at = 0;
        this.to.postMessage({ frame: this.frame, data: this.buf }, [this.buf.buffer]);
        this.buf = new Float32Array(REF);
      }
    }
    return this.alive;
  }
}
register('kara-mic', Mic);
