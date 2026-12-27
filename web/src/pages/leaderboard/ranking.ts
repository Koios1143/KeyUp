import type { Performance } from '@/lib/api/types';

/** 伺服器列入排行的最低演唱比例。 */
export const MIN_COVERAGE = 0.3;
export type Place = { perf: Performance; place: number };
/** 每人最高分，由高到低。同分時先唱的在前、名次相同。 */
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
/** 畫面顯示到小數兩位，名次也以此為準。 */
const same = (p: Performance) => p.score!.total.toFixed(2);
export const monthStart = (now: Date) => new Date(now.getFullYear(), now.getMonth(), 1).getTime();
/** 依序最多同時跑 `n` 個；個別失敗回傳 null。 */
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
          /* 留 null */
        }
      }
    }),
  );
  return out;
}
/** 自己與前一名的差距。第一名或不在榜上為 null。 */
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
