/** 虛擬串流 → 歌曲取樣點，循環的跳接在這裡接好並交叉淡化。與 kara-audio/timeline.rs 相同規則，兩個引擎行為一致。 */
export type Range = [number, number];
/** 循環的範圍；null 為從頭唱到尾。 */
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
  /** 要求從 s 播放時，實際應該開始的位置。 */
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
  /** 讀到 vEnd 之前會碰到的跳接全部確定下來。 */
  private commit(vEnd: number) {
    while (this.next && vEnd > this.next.v - this.next.fade) {
      this.segs.push(this.next);
      this.plan();
    }
    this.high = Math.max(this.high, vEnd);
  }
  /** 播放中改變循環。回傳 false 表示已經讀過頭，呼叫端要從目前位置重新開始。 */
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
  /** 虛擬位置 v 聽到的歌曲取樣點（可為小數）。 */
  frame(v: number): number {
    let s = this.segs[0];
    for (const x of this.segs) if (x.v <= v) s = x;
    return s.s + v - s.v;
  }
  /** v 之後第一個跳接（含尚未確定的）。 */
  nextJump(v: number): Seg | null {
    return this.segs.find((s) => s.v > v) ?? (this.next && this.next.v > v ? this.next : null);
  }
  /** 之後只剩無聲的虛擬位置；會一直循環時為 null。 */
  end(total: number): number | null {
    if (this.next) return null;
    const l = this.segs[this.segs.length - 1];
    return l.v + total - l.s;
  }
  /** 把 [v, v+n) 拆成連續片段。`g0`→`g1` 為片段頭尾音量；交叉淡化時同一段會呼叫兩次，內容相加。 */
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
      // 淡入：跳接點前 fade 個取樣就開始播目的地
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
    // 早於播放位置且不再需要的片段
    while (this.segs.length > 2 && this.segs[1].v < v - SR * 2) this.segs.shift();
  }
}
