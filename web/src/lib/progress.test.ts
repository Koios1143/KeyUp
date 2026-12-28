import { expect, it } from 'vitest';
import type { PlanItem } from './api';
import { held, tally, why } from './progress';

const item = (id: string, bytes: number, state: PlanItem['state'], progress = 0) =>
  ({ id, bytes, state, progress }) as PlanItem;
it('keeps finished items in the total, so progress never goes back', () => {
  const seen = new Set(['a', 'b']);
  expect(
    tally(
      [
        item('a', 100, 'downloading', 0.5),
        item('b', 300, 'downloading'),
        item('c', 900, 'missing'),
      ],
      seen,
    ),
  ).toEqual({ total: 400, part: 0.125, busy: true, held: false, failed: 0 });
  expect(
    tally([item('a', 100, 'ready', 1), item('b', 300, 'downloading', 0.1)], seen).part,
  ).toBeCloseTo(0.325);
  expect(tally([item('a', 100, 'ready', 1), item('b', 300, 'failed')], seen)).toMatchObject({
    busy: false,
    failed: 1,
  });
  expect(tally([], seen)).toMatchObject({ total: 0, part: 0 });
});
it('explains a wait for the virus scanner and the reason of a failure', () => {
  const wait = { ...item('a', 100, 'downloading', 1), error: 'file_held' as const };
  expect(held(wait)).toBe(true);
  expect(why(wait)).toContain('自動繼續');
  expect(tally([wait], new Set(['a'])).held).toBe(true);
  expect(held({ state: 'failed', error: 'file_held' })).toBe(false);
  expect(why({ state: 'failed', error: 'offline' })).toBeTruthy();
  expect(why({ state: 'failed' })).toBeNull();
  expect(why({ state: 'downloading', error: null })).toBeNull();
});
