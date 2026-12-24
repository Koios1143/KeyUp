/** 虛擬串流 → 歌曲取樣點，循環與副歌跳接都在這裡接好並交叉淡化。與 kara-audio/timeline.rs 相同規則，兩個引擎行為一致。 */
export type Range = [number, number];
export type Rule = { loop: Range | null; regions: Range[] };
type Seg = { v: number; s: number; fade: number };
export const SR = 48000;
const LOOP_FADE = 480, CHORUS_FADE = 9600;
export const MIN_LOOP = 4800;
const same = (a: Rule, b: Rule) => JSON.stringify(a) === JSON.stringify(b);

export class Splice {
  private segs: Seg[]; private next: Seg | null = null; private stop: number | null = null; private high = 0;
  constructor(start: number, private rule: Rule) { this.segs = [{ v: 0, s: start, fade: 0 }]; this.plan(); }
  /** 要求從 s 播放時，實際應該開始的位置。 */
  static entry(rule: Rule, s: number): number {
    if (rule.loop) return s >= rule.loop[0] && s < rule.loop[1] ? s : rule.loop[0];
    const r = rule.regions.find((x) => s < x[1]);
    return r ? Math.max(s, r[0]) : (rule.regions[0]?.[0] ?? s);
  }
  private plan() {
    const last = this.segs[this.segs.length - 1]; this.stop = null; this.next = null;
    const jump = (at: number, to: number, fade: number): Seg => ({ v: last.v + at - last.s, s: to, fade: Math.max(0, Math.min(fade, (at - last.s) >> 1)) });
    if (this.rule.loop) { const [a, b] = this.rule.loop; if (last.s < b) this.next = jump(b, a, Math.min(LOOP_FADE, (b - a) >> 2)); return; }
    const i = this.rule.regions.findIndex((r) => last.s < r[1]); if (i < 0) return;
    const r = this.rule.regions[i + 1], end = this.rule.regions[i][1];
    if (r) this.next = jump(end, r[0], CHORUS_FADE); else this.stop = last.v + end - last.s;
  }
  /** 讀到 vEnd 之前會碰到的跳接全部確定下來。 */
  private commit(vEnd: number) {
    while (this.next && vEnd > this.next.v - this.next.fade) { this.segs.push(this.next); this.plan(); }
    this.high = Math.max(this.high, vEnd);
  }
  /** 播放中換規則。回傳 false 表示已經讀過頭，呼叫端要從目前位置重新開始。 */
  setRule(rule: Rule, head: number): boolean {
    if (same(rule, this.rule)) return true;
    const here = Math.floor(this.frame(head)), last = this.segs[this.segs.length - 1];
    if (last.v - last.fade > head || Splice.entry(rule, here) !== here) return false;
    const old = this.rule; this.rule = rule; this.plan();
    if (this.next && this.next.v - this.next.fade < this.high) { this.rule = old; this.plan(); return false; }
    return true;
  }
  /** 虛擬位置 v 聽到的歌曲取樣點（可為小數）。 */
  frame(v: number): number { let s = this.segs[0]; for (const x of this.segs) if (x.v <= v) s = x; return s.s + v - s.v; }
  /** v 之後第一個跳接（含尚未確定的）。 */
  nextJump(v: number): Seg | null { return this.segs.find((s) => s.v > v) ?? (this.next && this.next.v > v ? this.next : null); }
  /** 之後只剩無聲的虛擬位置；會一直循環時為 null。 */
  end(total: number): number | null { if (this.next) return null; const l = this.segs[this.segs.length - 1]; return Math.min(this.stop ?? Infinity, l.v + total - l.s); }
  /** 把 [v, v+n) 拆成連續片段。`g0`→`g1` 為片段頭尾音量；交叉淡化時同一段會呼叫兩次，內容相加。 */
  read(v: number, n: number, emit: (offset: number, song: number, len: number, g0: number, g1: number) => void) {
    this.commit(v + n);
    for (let i = 0; i < this.segs.length; i++) {
      const a = this.segs[i], b = this.segs[i + 1];
      const from = Math.max(v, a.v), to = Math.min(v + n, b ? b.v : Infinity); if (from >= to && !(a.fade && v < a.v && v + n > a.v - a.fade)) continue;
      // 淡入：跳接點前 fade 個取樣就開始播目的地
      if (a.fade) { const f0 = Math.max(v, a.v - a.fade), f1 = Math.min(v + n, a.v); if (f1 > f0) emit(f0 - v, a.s + f0 - a.v, f1 - f0, (f0 - a.v + a.fade) / a.fade, (f1 - a.v + a.fade) / a.fade); }
      if (from >= to) continue;
      const cut = b?.fade ? Math.min(to, Math.max(from, b.v - b.fade)) : to;
      if (cut > from) emit(from - v, a.s + from - a.v, cut - from, 1, 1);
      if (b && to > cut) emit(cut - v, a.s + cut - a.v, to - cut, (b.v - cut) / b.fade, (b.v - to) / b.fade);
    }
    // 早於播放位置且不再需要的片段
    while (this.segs.length > 2 && this.segs[1].v < v - SR * 2) this.segs.shift();
  }
}

/** 副歌段落（取樣點），相距 0.5 秒內的合併。 */
export function choruses(sections: { kind: string; start_ms: number; end_ms: number }[]): Range[] {
  const v = sections.filter((s) => s.kind === 'chorus' && s.end_ms > s.start_ms).map((s): Range => [Math.round((s.start_ms * SR) / 1000), Math.round((s.end_ms * SR) / 1000)]).sort((a, b) => a[0] - b[0]);
  const out: Range[] = [];
  for (const [a, b] of v) { const l = out[out.length - 1]; if (l && a <= l[1] + SR / 2) l[1] = Math.max(l[1], b); else out.push([a, b]); }
  return out;
}
