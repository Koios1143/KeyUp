import type { Doc } from './model';
import type { Tap } from './lyrics';

/** 敲拍對時：每按一下，下一個字從這裡開始。放開的時間若明顯早於下一下，就當成這個字的結束。 */
export class TapSession {
  readonly items: { line: string; tok: number; text: string }[];
  taps: { start: number; end: number | null }[] = [];
  /** `latency`：從聽到到按下的習慣延遲，會從每一下扣掉。`all`：不分分部，依序敲完全部。 */
  constructor(
    doc: Doc,
    from: string,
    private offset = doc.offset_ms,
    private latency = 0,
    all = false,
  ) {
    const i = doc.lines.findIndex((l) => l.id === from),
      first = doc.lines[i],
      part = first?.part,
      bg = first?.background;
    this.items =
      i < 0
        ? []
        : doc.lines
            .slice(i)
            .filter((l) => all || (l.part === part && l.background === bg))
            .flatMap((l) => l.tokens.map((t) => ({ line: l.id, tok: t.id, text: t.text })));
  }
  get index() {
    return this.taps.length;
  }
  get done() {
    return this.taps.length >= this.items.length;
  }
  get current() {
    return this.items[this.taps.length];
  }
  /** 剛按下、正在唱的字。 */
  get active() {
    return this.items[this.taps.length - 1];
  }
  press(ms: number): boolean {
    if (this.done) return false;
    const t = ms - this.latency,
      prev = this.taps.at(-1);
    if (prev && t - prev.start < 20) return false;
    if (prev && (prev.end === null || t - prev.end < 150 || prev.end > t)) prev.end = t;
    this.taps.push({ start: t, end: null });
    return true;
  }
  release(ms: number) {
    const p = this.taps.at(-1);
    if (p && p.end === null && ms - this.latency - p.start >= 60) p.end = ms - this.latency;
  }
  /** 退回 n 個字，回傳應該從哪裡重新播放。 */
  back(n = 1): number {
    this.taps.length = Math.max(0, this.taps.length - n);
    const p = this.taps.at(-1);
    if (p) p.end = null;
    return Math.max(0, (p?.start ?? 0) + this.latency - 1500);
  }
  /** 結果（譜面時間）。最後一個字還沒放開時，用平均長度。 */
  result(): Tap[] {
    const avg =
      this.taps.length > 1
        ? (this.taps.at(-1)!.start - this.taps[0].start) / (this.taps.length - 1)
        : 400;
    return this.taps.map((t, i) => {
      const next = this.taps[i + 1]?.start ?? Infinity,
        end = Math.min(next, t.end ?? t.start + Math.min(avg, 800));
      return {
        line: this.items[i].line,
        tok: this.items[i].tok,
        start: Math.max(0, Math.round(t.start - this.offset)),
        end: Math.max(0, Math.round(end - this.offset)),
      };
    });
  }
}
