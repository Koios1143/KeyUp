import { expect, test } from 'vitest';
import type { Chart, Part } from '@/lib/api/types';
import { myNext, nowAndNext, onTurn, teamScore, turnsOf, whoseTurn } from './relay';

const line = (start_ms: number, part: Part, background = false) => ({
  id: `${start_ms}`,
  start_ms,
  end_ms: start_ms + 900,
  part,
  background,
  tokens: [],
});
const chart = {
    offset_ms: 100,
    lines: [
      line(1000, 'a'),
      line(2000, 'a'),
      line(2500, 'b', true),
      line(3000, 'b'),
      line(5000, 'all'),
      line(6000, 'a'),
    ],
    notes: [],
  } as unknown as Chart,
  turns = turnsOf(chart);

test('連續的句子合成一段，和聲不算', () => {
  expect(turns).toEqual([
    { part: 'a', start: 1100, end: 3000 },
    { part: 'b', start: 3100, end: 4000 },
    { part: 'all', start: 5100, end: 6000 },
    { part: 'a', start: 6100, end: 7000 },
  ]);
});
test('目前與下一位', () => {
  expect(nowAndNext(turns, 0)).toMatchObject({
    now: { part: 'a' },
    next: { part: 'b' },
    left: 3100,
  });
  expect(nowAndNext(turns, 4500)).toMatchObject({
    now: { part: 'b' },
    next: { part: 'all' },
    left: 600,
  });
  expect(nowAndNext(turns, 9000)).toMatchObject({ now: { part: 'a' }, next: null });
  expect(nowAndNext([], 0)).toBeNull();
});
test('我下一次開口', () => {
  expect([0, 1500, 3050, 4500, 5500, 8000].map((t) => myNext(turns, t, 'b'))).toEqual([
    3100,
    3100,
    3100,
    5100,
    null,
    null,
  ]);
  expect(myNext(turns, 0, 'a')).toBe(1100);
});
test('傳著唱的麥克風算給最近那一句的人', () => {
  expect([0, 2600, 2960, 4400, 5800].map((t) => whoseTurn(chart, ['a', 'b'], t))).toEqual([
    'a',
    'a',
    'b',
    'b',
    'a',
  ]);
  expect(whoseTurn(chart, ['c'], 0)).toBe('c');
  expect(whoseTurn(null, ['c', 'd'], 0)).toBe('c');
});
test('全隊總分依長度加權', () => {
  const n = (start_ms: number, ms: number, part: Part) => ({
      start_ms,
      end_ms: start_ms + ms,
      part,
    }),
    notes = [n(0, 3000, 'a'), n(3000, 1000, 'b')],
    s = (total: number) => ({ total });
  expect(teamScore({ a: s(80), b: s(100) }, notes, ['a', 'b'])).toBe(85);
  expect(teamScore({ a: s(80), b: s(0) }, notes, ['a', 'b'], 3000)).toBe(80);
  expect(teamScore({}, notes, ['a', 'b'])).toBeNull();
});
test('只畫輪到的人的歌聲，提早開口也算', () => {
  const turns = turnsOf({
    lines: [
      { part: 'a', start_ms: 1000, end_ms: 3000 },
      { part: 'b', start_ms: 5000, end_ms: 7000 },
      { part: 'all', start_ms: 9000, end_ms: 9500 },
    ] as never,
    offset_ms: 0,
  });
  expect([500, 3600, 3800, 5000, 8500].map((t) => onTurn(turns, 'a', t))).toEqual([
    true,
    true,
    false,
    false,
    true,
  ]);
  expect(onTurn(turns, 'b', 5000)).toBe(true);
  expect(onTurn([], 'a', 0)).toBe(true);
});
