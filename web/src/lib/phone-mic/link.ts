import { FrameClock, HostClock, db, pack } from './wire';

export type PhoneMicPhase = 'connecting' | 'live' | 'reconnecting' | 'closed';
/**
 * `not_local`: not on the same local network. `feature_disabled`: the host turned off the
 * microphone feature.
 */
export type PhoneMicError =
  | 'unauthorized'
  | 'audio_device_unavailable'
  | 'too_many_microphones'
  | 'replaced'
  | 'unsupported'
  | 'invalid'
  | 'not_local'
  | 'feature_disabled';
export type PhoneMicState = {
  phase: PhoneMicPhase;
  error: PhoneMicError | null;
  micId: string | null;
  /** From capture on the phone to the host mixer, excluding the host speakers. */
  latencyMs: number | null;
  jitterMs: number;
  lossPct: number;
  /** The connection is too poor for singing */
  weak: boolean;
  levelDb: number;
  speaker: boolean;
  /** Muted by the room host */
  muted: boolean;
};
export const INITIAL: PhoneMicState = {
  phase: 'connecting',
  error: null,
  micId: null,
  latencyMs: null,
  jitterMs: 0,
  lossPct: 0,
  weak: false,
  levelDb: -120,
  speaker: false,
  muted: false,
};

export interface Wire {
  onopen: (() => void) | null;
  onmessage: ((e: { data: unknown }) => void) | null;
  onclose: (() => void) | null;
  readonly readyState: number;
  readonly bufferedAmount: number;
  send(d: string | ArrayBuffer): void;
  close(): void;
}
type Env = {
  dial: () => Wire;
  now: () => number;
  onstate: (s: PhoneMicState) => void;
  captureMs: number;
};
type FromHost =
  | { type: 'ready'; mic_id: string; server_ms: number }
  | { type: 'pong'; t: number; server_ms: number }
  | {
      type: 'status';
      latency_ms: number | null;
      jitter_ms: number;
      loss_pct: number;
      weak: boolean;
      speaker: boolean;
      muted: boolean;
    }
  | { type: 'error'; code: string };

const FATAL = new Set<string>([
  'audio_device_unavailable',
  'too_many_microphones',
  'replaced',
  'invalid',
  'not_local',
  'feature_disabled',
]);
/** When congested, it is better to drop audio than to fall further and further behind. */
const MAX_QUEUED_MS = 150;
/**
 * The main connection may not be back yet when the network recovers; retry if rejected during this
 * time.
 */
const UNAUTHORIZED_MS = 10_000;

export class Link {
  state: PhoneMicState = { ...INITIAL };
  private ws: Wire | null = null;
  private tries = 0;
  private done = false;
  private frames: FrameClock | null = null;
  private host = new HostClock();
  private rate = 0;
  private timers = new Set<ReturnType<typeof setTimeout>>();
  private pinger?: ReturnType<typeof setInterval>;
  private refusedAt: number | null = null;
  private levelAt = 0;
  private peak = -120;
  constructor(private env: Env) {
    this.dial();
  }

  private set(p: Partial<PhoneMicState>) {
    this.state = { ...this.state, ...p };
    this.env.onstate(this.state);
  }
  private later(ms: number, f: () => void) {
    const t = setTimeout(() => {
      this.timers.delete(t);
      f();
    }, ms);
    this.timers.add(t);
  }
  private dial() {
    if (this.done) return;
    const ws = (this.ws = this.env.dial());
    let said: string | null = null;
    this.host = new HostClock();
    ws.onopen = () => {
      ws.send(JSON.stringify({ type: 'hello', version: 1 }));
    };
    ws.onmessage = (e) => {
      if (this.ws !== ws || typeof e.data !== 'string') return;
      let m: FromHost;
      try {
        m = JSON.parse(e.data) as FromHost;
      } catch {
        return;
      }
      if (m.type === 'ready') {
        this.tries = 0;
        this.refusedAt = null;
        this.set({ phase: 'live', error: null, micId: m.mic_id });
        // Measure the time offset quickly a few times first, then once a second, which also tells
        // the host the phone is still there.
        const ping = () => {
          if (this.ws === ws && ws.readyState === 1)
            ws.send(JSON.stringify({ type: 'ping', t: this.env.now() }));
        };
        ping();
        for (const ms of [60, 120, 200, 300]) this.later(ms, ping);
        clearInterval(this.pinger);
        this.pinger = setInterval(ping, 1000);
      } else if (m.type === 'pong') this.host.push(m.t, m.server_ms, this.env.now());
      else if (m.type === 'status')
        this.set({
          latencyMs: m.latency_ms,
          jitterMs: m.jitter_ms,
          lossPct: m.loss_pct,
          weak: m.weak,
          speaker: m.speaker,
          muted: m.muted,
        });
      else if (m.type === 'error') said = m.code;
    };
    ws.onclose = () => {
      if (this.ws !== ws) return;
      this.ws = null;
      clearInterval(this.pinger);
      if (this.done) return;
      if (said === 'unauthorized') this.refusedAt ??= this.env.now();
      if (
        said &&
        (FATAL.has(said) ||
          (this.refusedAt !== null && this.env.now() - this.refusedAt >= UNAUTHORIZED_MS))
      )
        return this.end(said as PhoneMicError);
      this.set({ phase: this.state.micId ? 'reconnecting' : 'connecting', latencyMs: null });
      this.later(Math.min(3000, 200 * 2 ** this.tries++), () => this.dial());
    };
  }
  /**
   * `index` is the number of the first sample on the audio clock; the numbering still advances
   * during interruptions.
   */
  audio(x: Float32Array, rate: number, index: number) {
    const now = this.env.now();
    if (!this.frames || rate !== this.rate) {
      this.frames = new FrameClock(rate);
      this.rate = rate;
    }
    this.frames.push(index + x.length, now);
    this.peak = Math.max(this.peak, db(x));
    if (now - this.levelAt >= 200) {
      this.levelAt = now;
      this.set({ levelDb: this.peak });
      this.peak = -120;
    }
    const ws = this.ws;
    if (
      this.state.phase !== 'live' ||
      ws?.readyState !== 1 ||
      ws.bufferedAmount > (MAX_QUEUED_MS * rate * 2) / 1000
    )
      return;
    const o = this.host.offset;
    ws.send(
      pack(x, rate, index, o === null ? null : this.frames.at(index) - this.env.captureMs + o),
    );
  }
  end(error: PhoneMicError | null) {
    if (this.done) return;
    this.done = true;
    clearInterval(this.pinger);
    for (const t of this.timers) clearTimeout(t);
    this.timers.clear();
    const ws = this.ws;
    this.ws = null;
    ws?.close();
    this.set({ phase: 'closed', error, latencyMs: null });
  }
}
