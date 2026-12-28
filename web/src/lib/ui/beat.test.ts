import { describe, expect, it } from 'vitest';
import { beatAt, pulseOf, strongs } from './beat';
describe('beats', () => {
  const beats = [500, 1000, 1510, 2000, 2495];
  it('finds the beat that was just heard, also after a jump', () => {
    expect([0, 499, 500, 1509, 1510, 9999].map((t) => beatAt(beats, t))).toEqual([
      -1, -1, 0, 1, 2, 4,
    ]);
    expect(beatAt([], 5)).toBe(-1);
  });
  it('knows the first beat of a bar only from data', () => {
    expect(strongs({ beats_ms: beats, downbeats_ms: [505, 2490] })).toEqual([
      true,
      false,
      false,
      false,
      true,
    ]);
    expect(strongs({ beats_ms: beats, downbeats_ms: [] })).not.toContain(true);
    expect(strongs({ beats_ms: beats, downbeats_ms: [1250] })).not.toContain(true);
  });
  it('is strongest on the beat and fades before the next one', () => {
    expect(pulseOf(0, 1)).toBe(1);
    expect(pulseOf(400, 1)).toBeLessThan(0.08);
    expect(pulseOf(-1, 1)).toBe(0);
    expect(pulseOf(5000, 1)).toBe(0);
  });
});
