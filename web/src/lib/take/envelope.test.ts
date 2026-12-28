import { describe, expect, it } from 'vitest';
import { gainAt, merge, ramps, type Span } from './envelope';

const at = (p: { t: number; v: number }[], t: number) => {
  for (let i = 1; i < p.length; i++)
    if (t <= p[i].t) {
      const a = p[i - 1],
        b = p[i];
      return b.t === a.t ? b.v : a.v + ((b.v - a.v) * (t - a.t)) / (b.t - a.t);
    }
  return p[p.length - 1].v;
};
describe('when a voice is heard', () => {
  const w: Span[] = [
    [1000, 2000],
    [3000, 3080],
  ];
  it('merges what touches', () =>
    expect(
      merge([
        [5, 9],
        [0, 3],
        [3, 4],
        [8, 12],
        [20, 20],
      ]),
    ).toEqual([
      [0, 4],
      [5, 12],
    ]));
  it('is always on without windows', () => {
    expect(gainAt([], 5)).toBe(1);
    expect(ramps([], 700)).toEqual([{ t: 700, v: 1 }]);
  });
  it('fades in and out inside the window', () => {
    expect(gainAt(w, 999)).toBe(0);
    expect(gainAt(w, 1030)).toBeCloseTo(0.5);
    expect(gainAt(w, 1500)).toBe(1);
    expect(gainAt(w, 1970)).toBeCloseTo(0.5);
    expect(gainAt(w, 2500)).toBe(0);
  });
  it('reaches the middle of a very short one', () => expect(gainAt(w, 3040)).toBe(1));
  it('schedules the same shape from any position', () => {
    for (const from of [0, 1020, 1500, 1980, 2500, 3050]) {
      const p = ramps(w, from);
      expect(p[0].t).toBe(from);
      for (let t = from; t < 3300; t += 7) expect(at(p, t)).toBeCloseTo(gainAt(w, t), 5);
      for (let i = 1; i < p.length; i++) expect(p[i].t).toBeGreaterThanOrEqual(p[i - 1].t);
    }
  });
});
