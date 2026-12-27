import { expect, it } from 'vitest';
import type { Performance } from '@/lib/api/types';
import { board, gapAbove, monthStart, pool } from './ranking';
const p = (who: string | null, total: number, at = 0, coverage = 1) =>
  ({
    id: `${who}${total}${at}`,
    profile_id: who,
    sung_at: at,
    score: { total, coverage },
  }) as unknown as Performance;
it('keeps the best of each person', () =>
  expect(
    board([p('a', 80), p('b', 90), p('a', 95), p(null, 99), p('c', 99, 0, 0.2)]).map((x) => [
      x.perf.profile_id,
      x.place,
    ]),
  ).toEqual([
    ['a', 1],
    ['b', 2],
  ]));
it('gives equal scores the same place, earlier first', () =>
  expect(
    board([p('a', 90, 5), p('b', 90, 1), p('c', 80), p('d', 95)]).map((x) => [
      x.perf.profile_id,
      x.place,
    ]),
  ).toEqual([
    ['d', 1],
    ['b', 2],
    ['a', 2],
    ['c', 4],
  ]));
it('counts scores that look equal as equal', () =>
  expect(board([p('a', 90.001), p('b', 90.002)]).map((x) => x.place)).toEqual([1, 1]));
it('measures the gap to the next higher place', () => {
  const b = board([p('a', 95), p('b', 90, 1), p('c', 90, 2)]);
  expect(gapAbove(b, 'c')).toEqual({ place: 1, gap: 5 });
  expect(gapAbove(b, 'a')).toBeNull();
  expect(gapAbove(b, 'x')).toBeNull();
  expect(gapAbove(board([p('a', 90, 1), p('b', 90, 2)]), 'b')).toBeNull();
});
it('starts the month at local midnight', () =>
  expect(new Date(monthStart(new Date(2026, 1, 28, 23))).toString()).toBe(
    new Date(2026, 1, 1).toString(),
  ));
it('limits how many requests run together and survives failures', async () => {
  let now = 0,
    top = 0;
  const r = await pool([1, 2, 3, 4, 5], 2, async (x) => {
    top = Math.max(top, ++now);
    await new Promise((ok) => setTimeout(ok, 1));
    now--;
    if (x === 3) throw new Error('x');
    return x * 2;
  });
  expect(r).toEqual([2, 4, null, 8, 10]);
  expect(top).toBe(2);
});
