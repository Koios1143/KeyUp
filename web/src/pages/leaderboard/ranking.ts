import type { Performance } from '@/lib/api/types';

/** Minimum fraction sung for the server to rank a performance. */
export const MIN_COVERAGE = 0.3;
export type Place = { perf: Performance; place: number };
/**
 * Each person's highest score, from high to low. Ties list the earlier one first with the same
 * placing.
 */
export function board(list: Performance[]): Place[] {
  const best = new Map<string, Performance>();
  for (const p of list) {
    if (!p.profile_id || !p.score || p.score.coverage < MIN_COVERAGE) continue;
    const o = best.get(p.profile_id);
    if (
      !o ||
      p.score.total > o.score!.total ||
      (p.score.total === o.score!.total && p.sung_at < o.sung_at)
    )
      best.set(p.profile_id, p);
  }
  const s = [...best.values()].sort(
    (a, b) => b.score!.total - a.score!.total || a.sung_at - b.sung_at,
  );
  let place = 0;
  return s.map((perf, i) => {
    if (i === 0 || same(perf) !== same(s[i - 1])) place = i + 1;
    return { perf, place };
  });
}
/** Scores are shown to two decimals, and placing follows that too. */
const same = (p: Performance) => p.score!.total.toFixed(2);
export const monthStart = (now: Date) => new Date(now.getFullYear(), now.getMonth(), 1).getTime();
/** Runs at most `n` at a time, in order; an individual failure returns null. */
export async function pool<T, R>(
  list: T[],
  n: number,
  f: (x: T) => Promise<R>,
): Promise<(R | null)[]> {
  const out: (R | null)[] = Array(list.length).fill(null);
  let i = 0;
  await Promise.all(
    Array.from({ length: Math.min(n, list.length) }, async () => {
      while (i < list.length) {
        const k = i++;
        try {
          out[k] = await f(list[k]);
        } catch {
          /* Leave it null. */
        }
      }
    }),
  );
  return out;
}
/** The gap between the user and the next rank up. Null for first place or when not ranked. */
export function gapAbove(
  list: Place[],
  me: string | null | undefined,
): { place: number; gap: number } | null {
  const i = list.findIndex((x) => x.perf.profile_id === me);
  if (i < 0 || list[i].place === 1) return null;
  let k = i - 1;
  while (k > 0 && list[k].place === list[i].place) k--;
  return { place: list[k].place, gap: list[k].perf.score!.total - list[i].perf.score!.total };
}
