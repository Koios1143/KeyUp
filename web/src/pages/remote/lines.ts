import type { Chart, Line } from '@/lib/api/types';
/**
 * The lyrics to display: background vocals and empty lines removed, the global offset applied,
 * sorted by time.
 */
export function readable(c: Chart | null): Line[] {
  if (!c?.lines) return [];
  const o = c.offset_ms ?? 0;
  return c.lines
    .filter((l) => !l.background && l.tokens.some((k) => k.text.trim()))
    .map((l) =>
      o
        ? {
            ...l,
            start_ms: l.start_ms + o,
            end_ms: l.end_ms + o,
            tokens: l.tokens.map((k) => ({ ...k, start_ms: k.start_ms + o, end_ms: k.end_ms + o })),
          }
        : l,
    )
    .sort((a, b) => a.start_ms - b.start_ms);
}
/**
 * Plain-text lyrics: every line has the same time. The same test as isUntimed in the stage's
 * prepare.ts.
 */
export const untimed = (l: Pick<Line, 'start_ms' | 'end_ms'>[]) =>
  l.length > 0 &&
  l.every((x) => x.start_ms === l[0].start_ms) &&
  (l.length > 1 || l[0].end_ms <= l[0].start_ms);
/** Index of the current line; switches lines 250 ms early. −1 before the start. */
export function currentLine(lines: Pick<Line, 'start_ms'>[], ms: number): number {
  let lo = 0,
    hi = lines.length;
  while (lo < hi) {
    const m = (lo + hi) >> 1;
    if (lines[m].start_ms <= ms + 250) lo = m + 1;
    else hi = m;
  }
  return lo - 1;
}
