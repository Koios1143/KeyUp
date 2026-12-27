import type { Prepared, PLine } from './prepare';

/** The first line of each section appears this much earlier. */
export const LEAD_MS = 3400;
const TAIL_MS = 550,
  FADE_MS = 220;
export type Shown = { line: PLine; slot: number; alpha: number };
const clamp = (x: number) => (x < 0 ? 0 : x > 1 ? 1 : x);
const ease = (x: number) => {
  const k = clamp(x);
  return k * k * (3 - 2 * k);
};

/**
 * Two-line alternating karaoke layout: which line each slot shows at time t. Determined by time
 * alone, so dragging the progress bar does not scramble it.
 */
export function karaokeSlots(p: Prepared, t: number): Shown[] {
  const out: Shown[] = [],
    seen = new Set<number>(),
    previous = new Map<string, PLine>();
  let i = 0;
  // Removed once sung (including backing vocals); replaced early when the next line in the same
  // slot is due soon.
  const leave = (l: PLine, next: PLine) =>
    Math.max(l.end_ms + 120, Math.min(l.until + TAIL_MS, next.start_ms - 900));
  // Among unsung lines, the next one is always on top: only when the lower line starts being sung
  // does the upper one change to a later line.
  const enter = (l: PLine, before: PLine) => {
    let from = leave(before, l);
    for (let k = before.index + 1; k < l.index; k++)
      if (p.lines[k].slot > l.slot)
        from = Math.max(from, Math.min(p.lines[k].start_ms, l.start_ms - 900));
    return from;
  };
  // Start searching from the first section that may still be on screen.
  while (i < p.lines.length && p.paragraphs[p.lines[i].paragraph].end + TAIL_MS < t)
    i = p.paragraphs[p.lines[i].paragraph].last + 1;
  for (; i < p.lines.length; i++) {
    const l = p.lines[i],
      para = p.paragraphs[l.paragraph],
      show = para.start - LEAD_MS;
    if (show > t) break;
    const key = `${l.paragraph}:${l.slot}`,
      before = previous.get(key);
    previous.set(key, l);
    if (seen.has(l.slot)) continue;
    const next = p.lines.find(
      (x) => x.index > l.index && x.slot === l.slot && x.paragraph === l.paragraph,
    );
    const gone = next ? leave(l, next) : l.until + TAIL_MS + (l.index === para.last ? 500 : 0);
    if (t >= gone) continue;
    const from = before ? enter(l, before) : show;
    if (t < from) {
      seen.add(l.slot);
      continue;
    }
    seen.add(l.slot);
    out.push({
      line: l,
      slot: l.slot,
      alpha: ease((t - from) / FADE_MS) * ease((gone - t) / FADE_MS),
    });
  }
  return out;
}

/**
 * Word times and horizontal positions → the x sung up to. It holds between words, and the return
 * value never goes backward.
 */
export type Cell = { a: number; b: number; x0: number; x1: number };
export function fillX(cells: Cell[], t: number): number {
  if (!cells.length || t <= cells[0].a) return cells[0]?.x0 ?? 0;
  let x = cells[0].x0;
  for (const c of cells) {
    if (t < c.a) return x;
    if (t < c.b) return c.x0 + (c.x1 - c.x0) * ((t - c.a) / Math.max(1, c.b - c.a));
    x = c.x1;
  }
  return x;
}

/**
 * Countdown dots before the entry: 3, 2, 1 remaining. 0 means hidden. `gap` is the silence before
 * this line, unlimited for the first line.
 */
export function countdown(
  startMs: number,
  t: number,
  gap: number,
  rate = 1,
): { dots: number; alpha: number } {
  const left = (startMs - t) / rate;
  if (gap < 4000 || left <= 0 || left > 3000) return { dots: 0, alpha: 0 };
  return { dots: Math.ceil(left / 1000), alpha: ease((3000 - left) / 200) };
}

export type Piece = {
  width: number;
  /** A line break is allowed after this word */
  breakable: boolean;
};
/**
 * Split a line into rows. First see whether it fits on one row (shrinking down to `shrink` times is
 * allowed), otherwise find the most even split.
 * Returns the start and end indexes of each row and the scale to apply to the whole line.
 */
export function wrap(
  pieces: Piece[],
  max: number,
  shrink = 0.8,
  rows = 2,
): { rows: [number, number][]; scale: number } {
  const n = pieces.length,
    total = pieces.reduce((a, p) => a + p.width, 0);
  if (!n) return { rows: [], scale: 1 };
  if (total <= max) return { rows: [[0, n]], scale: 1 };
  if (total * shrink <= max) return { rows: [[0, n]], scale: max / total };
  const sum = [0];
  for (const p of pieces) sum.push(sum[sum.length - 1] + p.width);
  const cuts = [0, ...pieces.flatMap((p, i) => (p.breakable && i < n - 1 ? [i + 1] : [])), n];
  const split = (k: number): { widest: number; at: number[] } => {
    // Dynamic programming: with k rows, make the widest row as narrow as possible.
    let best = cuts.map((c) => ({ w: sum[c], at: [0, c] }));
    for (let r = 1; r < k; r++)
      best = cuts.map((c, i) => {
        let b = { w: Infinity, at: [0, c] };
        for (let j = 0; j < i; j++) {
          const w = Math.max(best[j].w, sum[c] - sum[cuts[j]]);
          if (w < b.w - 0.01) b = { w, at: [...best[j].at, c] };
        }
        return b;
      });
    const e = best[best.length - 1];
    return { widest: e.w, at: e.at };
  };
  let pick = split(1),
    k = 1;
  while (k < Math.min(rows, cuts.length - 1) && pick.widest * shrink > max) pick = split(++k);
  const at = [...new Set(pick.at)];
  return {
    rows: at.slice(1).map((e, i): [number, number] => [at[i], e]),
    scale: Math.min(1, max / pick.widest),
  };
}
/**
 * Whether a line may break after a character: anywhere for Chinese and Japanese (subject to
 * line-breaking prohibitions), only at spaces for alphabetic scripts.
 */
export function canBreak(text: string, next: string | undefined): boolean {
  if (next === undefined) return false;
  if (/\s$/.test(text) || /^\s/.test(next)) return true;
  const cjk = /[\u3040-\u30ff\u3400-\u9fff\uf900-\ufaff]/;
  if (!cjk.test(text.slice(-1)) && !/[，。！？、；：」』）]$/.test(text)) return false;
  return (
    !/^[，。！？、；：」』）…ーっゃゅょぁぃぅぇぉッャュョァィゥェォん々〜~!?,.)]/.test(next) &&
    !/[「『（(]$/.test(text)
  );
}
