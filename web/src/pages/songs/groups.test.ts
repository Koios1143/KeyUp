import { describe, expect, it } from 'vitest';
import type { Song } from '@/lib/api';
import { heads } from './groups';
const now = new Date(2026, 11, 24, 12).getTime(),
  h = 36e5,
  song = (o: object) =>
    ({ artist: 'A', difficulty: 3, last_played_at: null, added_at: now, ...o }) as unknown as Song;
describe('song groups', () => {
  it('uses calendar days for the last time a song was sung', () => {
    expect(
      heads(
        [2, 11, 13, 40, 24 * 10, 24 * 60]
          .map((x) => song({ last_played_at: now - x * h }))
          .concat(song({})),
        'recent',
        now,
      ).map((x) => x?.when ?? null),
    ).toEqual(['today', null, 'yesterday', 'week', 'month', 'older', 'never']);
  });
  it('starts a group once for neighbours', () => {
    expect(
      heads([song({}), song({}), song({ artist: 'B' })], 'artist', now).map((x) => x?.name ?? null),
    ).toEqual(['A', null, 'B']);
    expect(
      heads(
        [song({ difficulty: 3.2 }), song({ difficulty: 3.9 }), song({ difficulty: null })],
        'difficulty',
        now,
      ).map((x) => x?.level ?? null),
    ).toEqual([3, null, 0]);
  });
  it('has none for other orders', () => {
    expect(heads([song({})], 'title', now)).toEqual([null]);
  });
});
