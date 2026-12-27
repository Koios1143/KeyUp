import type { Doc } from './model';
import type { Tap } from './lyrics';

/**
 * Tap timing: each tap starts the next word there. A release clearly earlier than the next tap
 * counts as the end of that word.
 */
export class TapSession {
  readonly items: { line: string; tok: number; text: string }[];
  taps: { start: number; end: number | null }[] = [];
  /**
   * `latency`: the habitual delay between hearing and pressing, subtracted from every tap. `all`:
   * ignore parts and tap through everything in order.
   */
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
  /** The word just tapped and being sung. */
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
  /** Go back n words; returns where to replay from. */
  back(n = 1): number {
    this.taps.length = Math.max(0, this.taps.length - n);
    const p = this.taps.at(-1);
    if (p) p.end = null;
    return Math.max(0, (p?.start ?? 0) + this.latency - 1500);
  }
  /** Result (chart time). If the last word has not been released, use the average length. */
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
