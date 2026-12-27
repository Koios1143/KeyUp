import type { Chart, Line } from '@/lib/api/types';
/** 要顯示的歌詞：去掉背景和聲與空行，套用整體位移，依時間排序。 */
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
/** 只有純文字的歌詞：每句時間都相同。與舞台 prepare.ts 的 isUntimed 相同的判斷。 */
export const untimed = (l: Pick<Line, 'start_ms' | 'end_ms'>[]) =>
  l.length > 0 &&
  l.every((x) => x.start_ms === l[0].start_ms) &&
  (l.length > 1 || l[0].end_ms <= l[0].start_ms);
/** 目前這句的索引；提早 250 ms 換句。還沒開始為 −1。 */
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
