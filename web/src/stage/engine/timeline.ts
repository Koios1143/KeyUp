/**
 * Virtual stream → song samples; loop jumps are joined and cross-faded here. Same rules as
 * kara-audio/timeline.rs, so both engines behave the same.
 */
export type Range = [number, number];
/** Loop range; null means sing from start to end. */
export type Loop = Range | null;
type Seg = { v: number; s: number; fade: number };
export const SR = 48000;
const LOOP_FADE = 480;
export const MIN_LOOP = 4800;
const same = (a: Loop, b: Loop) => a?.[0] === b?.[0] && a?.[1] === b?.[1];

export class Splice {
  private segs: Seg[];
  private next: Seg | null = null;
  private high = 0;
  constructor(
    start: number,
    private loop: Loop,
  ) {
    this.segs = [{ v: 0, s: start, fade: 0 }];
    this.plan();
  }
  /** Where playback should actually start when asked to play from s. */
  static entry(loop: Loop, s: number): number {
    return loop && (s < loop[0] || s >= loop[1]) ? loop[0] : s;
  }
  private plan() {
    const last = this.segs[this.segs.length - 1];
    this.next = null;
    if (!this.loop) return;
    const [a, b] = this.loop;
    if (last.s < b)
      this.next = {
        v: last.v + b - last.s,
        s: a,
        fade: Math.max(0, Math.min(LOOP_FADE, (b - a) >> 2, (b - last.s) >> 1)),
      };
  }
  /** Fix all jumps that would be met before reading up to vEnd. */
  private commit(vEnd: number) {
    while (this.next && vEnd > this.next.v - this.next.fade) {
      this.segs.push(this.next);
      this.plan();
    }
    this.high = Math.max(this.high, vEnd);
  }
  /**
   * Change the loop during playback. Returns false when reading has already passed it, and the
   * caller must restart from the current position.
   */
  setLoop(loop: Loop, head: number): boolean {
    if (same(loop, this.loop)) return true;
    const here = Math.floor(this.frame(head)),
      last = this.segs[this.segs.length - 1];
    if (last.v - last.fade > head || Splice.entry(loop, here) !== here) return false;
    const old = this.loop;
    this.loop = loop;
    this.plan();
    if (this.next && this.next.v - this.next.fade < this.high) {
      this.loop = old;
      this.plan();
      return false;
    }
    return true;
  }
  /** The song sample heard at virtual position v (may be fractional). */
  frame(v: number): number {
    let s = this.segs[0];
    for (const x of this.segs) if (x.v <= v) s = x;
    return s.s + v - s.v;
  }
  /** The first jump after v (including ones not yet fixed). */
  nextJump(v: number): Seg | null {
    return this.segs.find((s) => s.v > v) ?? (this.next && this.next.v > v ? this.next : null);
  }
  /** The virtual position after which only silence remains; null when it loops forever. */
  end(total: number): number | null {
    if (this.next) return null;
    const l = this.segs[this.segs.length - 1];
    return l.v + total - l.s;
  }
  /**
   * Split [v, v+n) into contiguous segments. `g0`→`g1` is the volume at the start and end of a
   * segment; during a cross-fade the same stretch is called twice and the content is added.
   */
  read(
    v: number,
    n: number,
    emit: (offset: number, song: number, len: number, g0: number, g1: number) => void,
  ) {
    this.commit(v + n);
    for (let i = 0; i < this.segs.length; i++) {
      const a = this.segs[i],
        b = this.segs[i + 1];
      const from = Math.max(v, a.v),
        to = Math.min(v + n, b ? b.v : Infinity);
      if (from >= to && !(a.fade && v < a.v && v + n > a.v - a.fade)) continue;
      // Fade in: start playing the destination fade samples before the jump point.
      if (a.fade) {
        const f0 = Math.max(v, a.v - a.fade),
          f1 = Math.min(v + n, a.v);
        if (f1 > f0)
          emit(
            f0 - v,
            a.s + f0 - a.v,
            f1 - f0,
            (f0 - a.v + a.fade) / a.fade,
            (f1 - a.v + a.fade) / a.fade,
          );
      }
      if (from >= to) continue;
      const cut = b?.fade ? Math.min(to, Math.max(from, b.v - b.fade)) : to;
      if (cut > from) emit(from - v, a.s + from - a.v, cut - from, 1, 1);
      if (b && to > cut)
        emit(cut - v, a.s + cut - a.v, to - cut, (b.v - cut) / b.fade, (b.v - to) / b.fade);
    }
    // Segments that are behind the playback position and no longer needed.
    while (this.segs.length > 2 && this.segs[1].v < v - SR * 2) this.segs.shift();
  }
}
