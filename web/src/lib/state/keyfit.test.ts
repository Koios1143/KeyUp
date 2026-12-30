import { expect, it } from 'vitest';
import type { VocalRange } from '../api/types';
import { suggestKey } from './keyfit';

const range = (p10: number, p90: number): VocalRange => ({
  low: p10 - 4,
  high: p90 + 4,
  p10,
  p90,
});
const low = range(47, 60),
  high = range(60, 74);

it('moves a song that is a little too high or too low', () => {
  expect(suggestKey(range(52, 64), low)).toBe(-4);
  expect(suggestKey(range(56, 68), high)).toBe(4);
});
it('keeps the key when the song fits an octave lower or higher', () => {
  expect(suggestKey(range(60, 67), low)).toBe(0);
  expect(suggestKey(range(50, 60), high)).toBe(0);
});
it('moves a song that is still a little off after the octave', () => {
  expect(suggestKey(range(62, 75), low)).toBe(-3);
  expect(suggestKey(range(54, 68), low)).toBe(4);
});
it('sings as written when that is about as good as an octave away', () => {
  expect(suggestKey(range(53, 63), low)).toBe(-3);
});
it('suggests nothing without both ranges, or for a single semitone', () => {
  expect(suggestKey(null, low)).toBeNull();
  expect(suggestKey(range(50, 60), undefined)).toBeNull();
  expect(suggestKey(range(49, 61), low)).toBe(0);
});
