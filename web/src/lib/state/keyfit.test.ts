import { expect, test } from 'vitest';
import { suggestKey } from './keyfit';

const range = (p10: number, p90: number) => ({ low: p10 - 2, high: p90 + 4, p10, p90 });
const man = range(47, 60),
  woman = range(57, 72);

test('nothing is suggested without both ranges', () => {
  expect(suggestKey(null, man)).toBeNull();
  expect(suggestKey(man, undefined)).toBeNull();
});
test('a song that fits keeps its key', () => {
  expect(suggestKey(range(48, 60), man)).toBe(0);
  expect(suggestKey(range(48, 61), man)).toBe(0);
});
test('a song that is a little too high goes down', () => {
  expect(suggestKey(range(52, 64), man)).toBe(-4);
  expect(suggestKey(range(54, 66), man)).toBe(-6);
});
test('a song of the other voice is sung an octave away', () => {
  expect(suggestKey(range(59, 72), man)).toBe(0);
  expect(suggestKey(range(62, 75), man)).toBe(-3);
  expect(suggestKey(range(45, 58), woman)).toBe(0);
});
test('no singer gets the lowest key for most songs', () => {
  const keys = [];
  for (let low = 55; low <= 64; low++) keys.push(suggestKey(range(low, low + 13), man));
  expect(keys.filter((k) => k === -6).length).toBeLessThanOrEqual(1);
});
