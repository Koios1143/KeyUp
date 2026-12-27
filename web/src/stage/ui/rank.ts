import type { LiveScore, Part, Performance } from '@/lib/api/types';

/** 名次：分數高的在前，同分同名次。沒有分數的排最後。 */
export function ranked<T>(
  list: T[],
  score: (x: T) => number | null | undefined,
): { x: T; rank: number; score: number | null }[] {
  const l = list
    .map((x) => ({ x, score: score(x) ?? null }))
    .sort((a, b) => (b.score ?? -1) - (a.score ?? -1));
  let last = 0;
  return l.map((e, i) => {
    if (!i || e.score !== l[i - 1].score) last = i + 1;
    return { ...e, rank: last };
  });
}
/** 自己目前第幾名，和前一名差多少；第一名時是領先第二名多少。只有一個人時沒有名次。 */
export function standing(
  live: Partial<Record<Part, LiveScore>>,
  parts: Part[],
  me: Part,
): { rank: number; gap: number } | null {
  if (parts.length < 2 || !live[me]) return null;
  const l = ranked(parts, (p) => live[p] && Math.round(live[p]!.total * 10) / 10),
    i = l.findIndex((e) => e.x === me),
    mine = l[i];
  const other =
    mine.rank === 1 ? l[i === 0 ? 1 : 0] : [...l].reverse().find((e) => e.rank < mine.rank);
  return { rank: mine.rank, gap: Math.abs((other?.score ?? mine.score!) - mine.score!) };
}
/** 這首的成績，一個人一筆。 */
export const board = (list: Performance[]) =>
  ranked(
    list.filter((p) => p.score),
    (p) => p.score!.total,
  );
