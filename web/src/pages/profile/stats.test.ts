import { describe, expect, it } from 'vitest';
import type { Performance } from '@/lib/api/types';
import { safeNext } from '../login/next';
import {
  bestPerSong,
  costliest,
  niceMax,
  PARTS,
  piano,
  recentAverages,
  WEIGHT,
  weekStarts,
  zone,
} from './stats';

const perf = (
  song: string,
  total: number | null,
  at = 0,
  coverage = 1,
  id = `${song}${total}${at}`,
) =>
  ({
    id,
    song_id: song,
    sung_at: at,
    score:
      total === null
        ? null
        : { total, coverage, breakdown: Object.fromEntries(PARTS.map((k) => [k, total])) },
  }) as unknown as Performance;
describe('stats', () => {
  it('keeps the best of each song, high to low, and skips unscored', () =>
    expect(
      bestPerSong([perf('a', 80), perf('b', 90), perf('a', 85), perf('c', null)]).map(
        (p) => p.score!.total,
      ),
    ).toEqual([90, 85]));
  it('averages the newest scored performances only', () => {
    const l = [10, 80, 82, 84, 86, 88].map((v, i) => perf('a', v, i));
    expect(recentAverages([...l, perf('a', 0, 99, 0.1), perf('a', null, 100)])!.pitch).toBeCloseTo(
      84,
    );
    expect(recentAverages(l.slice(0, 3))).toBeNull();
  });
  it('finds the item that costs the most after weighting', () => {
    expect(
      costliest({
        pitch: 85,
        stability: 70,
        expression: 90,
        rhythm: 90,
        long_tone: 90,
        technique: 0,
      }),
    ).toBe('pitch');
    expect(Object.values(WEIGHT).reduce((a, b) => a + b)).toBe(100);
  });
  it('starts weeks on Monday across months and years', () => {
    const w = weekStarts(new Date(2027, 0, 3), 3);
    expect(w.map((d) => [d.getMonth() + 1, d.getDate()])).toEqual([
      [12, 14],
      [12, 21],
      [12, 28],
    ]);
    expect(w.every((d) => d.getDay() === 1)).toBe(true);
  });
  it('picks axis tops that halve cleanly', () => {
    for (const [v, m] of [
      [0, 4],
      [5, 6],
      [11, 12],
      [13, 16],
      [29, 30],
      [31, 40],
      [170, 200],
    ])
      expect(niceMax(v)).toBe(m);
  });
  it('lays out a keyboard that contains the range', () => {
    const k = piano({ low: 30, high: 90, p10: 40, p90: 70 });
    expect(k.from).toBe(24);
    expect(k.keys.at(-1)!.midi).toBe(95);
    expect(k.width).toBe(42);
    expect(piano(null).width).toBe(28);
  });
  it('separates comfortable from full range', () => {
    const r = { low: 40, high: 70, p10: 48, p90: 62 };
    expect([39, 40, 48, 62, 63, 71].map((m) => zone(m, r))).toEqual([
      'out',
      'full',
      'ok',
      'ok',
      'full',
      'out',
    ]);
  });
});
it('only returns to pages of this site', () => {
  expect(safeNext('/songs/1?x=2')).toBe('/songs/1?x=2');
  for (const s of [
    '//evil.test',
    '/\\evil.test',
    'https://evil.test',
    'javascript:1',
    '/login',
    '',
    null,
  ])
    expect(safeNext(s)).toBeNull();
});
