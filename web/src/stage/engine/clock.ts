/**
 * Time conversion. Pure functions and pure classes, shared by the audio thread, the Worker and the
 * UI.
 */

/**
 * From context time `at` (seconds), the position starts at `pos` (milliseconds) and advances at
 * `rate`; rate 0 means stopped.
 */
export type Mark = { at: number; pos: number; rate: number };

/**
 * Context time ↔ song position. Keeps about `keep` seconds of history, so microphone data that
 * arrives late can still be converted.
 */
export class Timeline {
  private marks: Mark[] = [];
  constructor(private keep = 4) {}
  push(m: Mark) {
    while (this.marks.length && this.marks[this.marks.length - 1].at >= m.at - 1e-9)
      this.marks.pop();
    this.marks.push(m);
    while (this.marks.length > 1 && this.marks[1].at < m.at - this.keep) this.marks.shift();
  }
  mark(at: number): Mark | null {
    for (let i = this.marks.length - 1; i >= 0; i--)
      if (this.marks[i].at <= at) return this.marks[i];
    return this.marks[0] ?? null;
  }
  /** Before the first mark, the position is taken to be at the starting point. */
  position(at: number): number {
    const m = this.mark(at);
    return m ? m.pos + Math.max(0, at - m.at) * 1000 * m.rate : 0;
  }
  rate(at: number): number {
    const m = this.mark(at);
    return m && at >= m.at ? m.rate : 0;
  }
  get list(): readonly Mark[] {
    return this.marks;
  }
  get last(): Mark | null {
    return this.marks[this.marks.length - 1] ?? null;
  }
  clear() {
    this.marks = [];
  }
}

/**
 * Estimates which context time the speakers are playing right now.
 * getOutputTimestamp readings jitter and are unreliable in some browsers, so they are only used to
 * slowly correct a smooth clock.
 */
export class HeardClock {
  private t = NaN;
  private perf = 0;
  /**
   * perfMs and contextTime are readings at the moment of sampling; stampCtx/stampPerf come from
   * getOutputTimestamp; latency is the fallback value (seconds).
   */
  sample(
    perfMs: number,
    contextTime: number,
    latency: number,
    stampCtx?: number,
    stampPerf?: number,
  ): number {
    const back = contextTime - Math.max(0, latency);
    let raw = back;
    if (stampCtx && stampPerf) {
      const s = stampCtx + (perfMs - stampPerf) / 1000;
      // Plausible range: no later than the audio computed so far, and no more than half a second
      // behind the fallback value.
      if (s <= contextTime + 0.02 && s >= back - 0.5) raw = s;
    }
    const guess = this.t + (perfMs - this.perf) / 1000;
    this.t =
      Number.isFinite(guess) && Math.abs(raw - guess) < 0.06 ? guess + (raw - guess) * 0.06 : raw;
    this.perf = perfMs;
    return this.t;
  }
  reset() {
    this.t = NaN;
  }
}

/**
 * WebKitGTK (the Linux desktop build) clears the picture and stalls every time the video speed
 * changes, which looks like black flicker.
 */
export const canNudge = (ua: string) =>
  !(/Linux/.test(ua) && /AppleWebKit/.test(ua) && !/Chrom|Android/.test(ua));

/**
 * How the video catches up with the audio: small errors are corrected by adjusting speed, and it
 * jumps only beyond 250 ms. With `nudge` false there is no speed adjustment, and it jumps beyond 80
 * ms.
 */
export function videoSync(
  videoMs: number,
  audioMs: number,
  rate: number,
  nudge = true,
): { seek: number | null; rate: number } {
  const err = audioMs - videoMs;
  if (!nudge) return { seek: Math.abs(err) > 80 ? audioMs : null, rate };
  if (Math.abs(err) > 250) return { seek: audioMs, rate };
  if (Math.abs(err) < 18) return { seek: null, rate };
  const k = Math.max(-0.08, Math.min(0.08, err / 1500));
  return { seek: null, rate: Math.round(rate * (1 + k) * 1000) / 1000 };
}

/**
 * Follow an external clock (online room): returns whether to jump, or the speed adjustment factor.
 * The error is in milliseconds.
 */
export function followClock(errMs: number, slewing: boolean): { jump: boolean; slew: number } {
  const a = Math.abs(errMs);
  if (a > 120) return { jump: true, slew: 1 };
  if (a < (slewing ? 4 : 15)) return { jump: false, slew: 1 };
  return { jump: false, slew: 1 + Math.sign(errMs) * Math.min(0.006, a / 4000) };
}

export type Wire = { playing: boolean; position_ms: number; at: number; rate: number };
export const wirePosition = (t: Wire, now: number) =>
  t.playing ? t.position_ms + (now - t.at) * t.rate : t.position_ms;
/**
 * On receiving a Transport from the server, decide whether someone asked to jump to another
 * position.
 * The server broadcasts using the position we reported ourselves, so a match with any of the engine
 * position, the last received or the last reported does not count.
 */
export function isSeek(
  next: Wire,
  now: number,
  engineMs: number,
  known: (Wire | null)[],
  tolerance = 450,
): boolean {
  const p = wirePosition(next, now);
  if (Math.abs(p - engineMs) <= tolerance) return false;
  return !known.some((k) => k && Math.abs(wirePosition(k, now) - p) <= tolerance);
}
