import { expect, test } from 'vitest';
import type { LyricCandidate, ReviewLyrics } from '@/lib/api/types';
import { choices, gapOf } from './rank';

const c = (
  origin: LyricCandidate['origin'],
  match_score: number | null,
  duration_ms = 200_000,
): LyricCandidate => ({
  origin,
  external_id: '1',
  title: '歌',
  artist: '人',
  duration_ms,
  has_line_sync: true,
  has_word_sync: false,
  match_score,
  preview: '',
});
const now = (match_score: number | null, origin: ReviewLyrics['origin'] = 'qq'): ReviewLyrics => ({
  ...c(origin, match_score),
  lines: 30,
  first_line_ms: 1000,
  has_translation: false,
});
const names = (l: ReturnType<typeof choices>) => l.map((x) => x.origin);

test('lyrics are listed by how well they match the singing, the one in use included', () => {
  const l = choices({
    duration_ms: 200_000,
    lyrics: now(0.61),
    others: [c('netease', 0.08), c('kugou', 0.64)],
  });
  expect(names(l)).toEqual(['kugou', 'qq', 'netease']);
  expect(l.map((x) => x.now)).toEqual([false, true, false]);
});
test('before the song has been heard the closest length comes first, and unheard ones follow heard ones', () => {
  expect(
    names(
      choices({
        duration_ms: 200_000,
        lyrics: null,
        others: [c('netease', null, 230_000), c('kugou', null, 201_000)],
      }),
    ),
  ).toEqual(['kugou', 'netease']);
  expect(
    names(
      choices({ duration_ms: 200_000, lyrics: null, others: [c('netease', null, 200_000)] }, [
        c('kugou', 0.2, 260_000),
      ]),
    ),
  ).toEqual(['kugou', 'netease']);
});
test('the same lyrics are listed once and keep the score', () => {
  const l = choices({ duration_ms: 200_000, lyrics: now(null), others: [c('qq', 0.5)] }, [
    c('qq', null),
  ]);
  expect(l).toHaveLength(1);
  expect(l[0]).toMatchObject({ now: true, match_score: 0.5 });
  expect(choices({ duration_ms: 1, lyrics: now(null, 'none'), others: [] })).toEqual([]);
});
test('a difference under two seconds counts as the same length', () => {
  expect([201_400, 212_000, 188_000, 0].map((d) => gapOf({ duration_ms: d }, 200_000))).toEqual([
    0,
    12,
    -12,
    null,
  ]);
});
