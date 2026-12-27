import type { LiveScore, Part, Performance } from '@/lib/api/types';

/** Places: higher scores first, equal scores share a place. Those without a score come last. */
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
/**
 * Your current place and the gap to the one ahead; in first place, the lead over second. No place
 * when there is only one person.
 */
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
/** Scores for this song, one per person. */
export const board = (list: Performance[]) =>
  ranked(
    list.filter((p) => p.score),
    (p) => p.score!.total,
  );
