/** 接力唱歌時輪到誰。時間是歌曲毫秒，已含譜面位移。 */
import type { Chart, LiveScore, Part } from '@/lib/api/types';

/** 同一個人連續的句子合成一段。 */
export type Turn = { part: Part; start: number; end: number };
export function turnsOf(c: Pick<Chart, 'lines' | 'offset_ms'>): Turn[] {
  const out: Turn[] = [],
    off = c.offset_ms ?? 0;
  for (const l of c.lines) {
    if (l.background) continue;
    const last = out[out.length - 1],
      start = l.start_ms + off,
      end = l.end_ms + off;
    if (last && last.part === l.part) last.end = Math.max(last.end, end);
    else out.push({ part: l.part, start, end });
  }
  return out;
}
/** 目前的一段；還沒開始時是第一段。沒有歌詞時是 −1。 */
export function turnAt(turns: Turn[], ms: number): number {
  let i = turns.length ? 0 : -1;
  while (i >= 0 && turns[i + 1] && turns[i + 1].start <= ms) i++;
  return i;
}
/** 目前是誰、下一位是誰、還有幾毫秒。最後一段沒有下一位。 */
export function nowAndNext(
  turns: Turn[],
  ms: number,
): { now: Turn; next: Turn | null; left: number } | null {
  const i = turnAt(turns, ms);
  if (i < 0) return null;
  const next = turns[i + 1] ?? null;
  return { now: turns[i], next, left: next ? next.start - ms : 0 };
}
/** 這個人下一次開口的時間；已經輪到他時是 null。和大家一起唱的段落也算他的。 */
export function myNext(turns: Turn[], ms: number, mine: Part): number | null {
  const is = (t: Turn) => t.part === mine || t.part === 'all',
    i = turnAt(turns, ms);
  if (i < 0 || (is(turns[i]) && ms >= turns[i].start && ms < turns[i].end)) return null;
  return turns.find((t, k) => k >= i && t.start > ms && is(t))?.start ?? null;
}

/** 提早開口與唱慢一點都算在自己的句子裡。 */
const BEFORE = 600,
  AFTER = 700;
/** 接力時這個時間要不要畫出他的歌聲。沒有輪到的人，麥克風常常會收到別人的聲音。 */
export const onTurn = (turns: readonly Turn[], part: Part, ms: number) =>
  !turns.length ||
  part === 'all' ||
  turns.some(
    (t) => (t.part === part || t.part === 'all') && ms >= t.start - BEFORE && ms <= t.end + AFTER,
  );

type Timed = { start_ms: number; end_ms: number; part: Part; background?: boolean };
/** 一支麥克風傳著唱：在 `parts` 之中，這個時間離誰的句子最近。和原生引擎相同的判斷。`t` 是譜面時間。 */
export function whoseTurn(
  c: { lines: readonly Timed[]; notes: readonly Timed[] } | null,
  parts: readonly Part[],
  t: number,
): Part {
  let best = parts[0],
    near = Infinity;
  if (!c || parts.length < 2) return best;
  for (const list of [c.lines, c.notes])
    for (const x of list) {
      if (x.background || !parts.includes(x.part)) continue;
      const d = Math.max(x.start_ms - t, t - x.end_ms, 0);
      if (d < near) {
        near = d;
        best = x.part;
        if (!d && list === c.lines) return best;
      }
    }
  return best;
}

/** 全隊總分：每個人的分數依他目前唱過的音符長度加權，齊唱的部分每個人都算。沒有人有分數時是 null。 */
export function teamScore(
  live: Partial<Record<Part, Pick<LiveScore, 'total'>>>,
  notes: readonly Pick<Timed, 'start_ms' | 'end_ms' | 'part'>[],
  parts: readonly Part[],
  until = Infinity,
): number | null {
  const len = new Map<Part, number>();
  for (const n of notes)
    if (n.start_ms < until) len.set(n.part, (len.get(n.part) ?? 0) + n.end_ms - n.start_ms);
  let sum = 0,
    all = 0;
  for (const p of parts) {
    const s = live[p];
    if (!s) continue;
    const w = (len.get(p) ?? 0) + (len.get('all') ?? 0);
    sum += s.total * w;
    all += w;
  }
  return all > 0 ? sum / all : null;
}
