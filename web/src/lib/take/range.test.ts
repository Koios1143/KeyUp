import { describe, expect, it } from 'vitest';
import type { Section } from '@/lib/api/types';
import {
  chorusOf,
  cutOf,
  fit,
  levelAt,
  marksOf,
  moveAll,
  moveEnd,
  moveStart,
  pick,
  snap,
  type Range,
} from './range';

const END = 100_000,
  lines = Array.from({ length: 20 }, (_, i) => ({
    start_ms: 5000 + i * 4000,
    end_ms: 8000 + i * 4000,
  })),
  marks = marksOf(lines, END),
  room = { marks, end: END, min: 3000, within: 500 };
const clean = ([a, b]: Range) =>
  !lines.some((l) => (l.start_ms < a && l.end_ms > a) || (l.start_ms < b && l.end_ms > b));

describe('places to cut', () => {
  it('lie between the lines', () => {
    expect(marks.starts.slice(0, 3)).toEqual([0, 4700, 8700]);
    expect(marks.ends.slice(0, 2)).toEqual([8700, 12_700]);
    expect(marks.ends.slice(-2)).toEqual([84_700, END]);
    for (const x of [...marks.starts, ...marks.ends])
      expect(lines.some((l) => l.start_ms < x && l.end_ms > x)).toBe(false);
  });
  it('never begin or end inside a line that overlaps another', () => {
    const m = marksOf(
      [
        { start_ms: 1000, end_ms: 5000 },
        { start_ms: 4000, end_ms: 7000 },
        { start_ms: 7000, end_ms: 9000 },
      ],
      20_000,
    );
    expect(m.starts).toEqual([0, 700, 7000]);
    expect(m.ends).toEqual([7000, 9700, 20_000]);
  });
  it('are the ends of the song without lyrics', () =>
    expect(marksOf([], END)).toEqual({ starts: [0], ends: [END] }));
  it('attract only what is near', () => {
    expect(snap([0, 1000], 900, 200)).toBe(1000);
    expect(snap([0, 1000], 700, 200)).toBe(700);
    expect(snap([], 5, 9)).toBe(5);
  });
});
describe('changing a range', () => {
  const r: Range = [20_700, 40_700];
  it('moves one end and leaves the other', () => {
    expect(moveStart(r, 12_900, room)).toEqual([12_700, 40_700]);
    expect(moveEnd(r, 52_500, room)).toEqual([20_700, 52_700]);
    expect(moveEnd(r, 50_000, room)).toEqual([20_700, 50_000]);
  });
  it('keeps the shortest length and stays in the song', () => {
    expect(moveStart(r, 90_000, room)).toEqual([37_700, 40_700]);
    expect(moveEnd(r, 0, room)).toEqual([20_700, 23_700]);
    expect(moveStart(r, -50, room)[0]).toBe(0);
    expect(moveEnd(r, 1e9, room)[1]).toBe(END);
  });
  it('keeps the length when all of it moves', () => {
    expect(moveAll(r, 24_500, room)).toEqual([24_700, 44_700]);
    expect(moveAll(r, -9000, room)).toEqual([0, 20_000]);
    expect(moveAll(r, 95_000, room)).toEqual([80_000, END]);
  });
});
describe('quick ranges', () => {
  it('are never longer than asked and do not cut a line', () => {
    for (const n of [15_000, 30_000, 60_000])
      for (const at of [0, 5000, 21_234, 60_000, 99_000]) {
        const r = pick(at, n, marks, END);
        expect(r[1] - r[0]).toBeLessThanOrEqual(n + 1);
        expect(r[1] - r[0]).toBeGreaterThanOrEqual(n * 0.75);
        expect(r[0]).toBeGreaterThanOrEqual(0);
        expect(r[1]).toBeLessThanOrEqual(END);
        expect(clean(r)).toBe(true);
      }
  });
  it('take the whole of a short song', () =>
    expect(pick(500, 60_000, marksOf([], 40_000), 40_000)).toEqual([0, 40_000]));
  it('are as long as asked when there is nothing to hold on to', () =>
    expect(pick(10_000, 15_000, marksOf([], END), END)).toEqual([10_000, 25_000]));
  const s = (kind: Section['kind'], start_ms: number, end_ms: number) =>
      ({ kind, start_ms, end_ms }) as Section,
    sections = [s('verse', 5000, 25_000), s('chorus', 25_000, 41_000), s('chorus', 61_000, 77_000)];
  it('find the chorus after the playhead, then the next one', () => {
    const a = chorusOf(sections, marks, END, 0, null)!;
    expect(a).toEqual([24_700, 40_700]);
    expect(clean(a)).toBe(true);
    const b = chorusOf(sections, marks, END, a[0], a)!;
    expect(b).toEqual([60_700, 76_700]);
    expect(chorusOf(sections, marks, END, b[0], b)).toEqual(a);
    expect(chorusOf(sections, marks, END, 50_000, null)).toEqual(b);
    expect(chorusOf(sections, marks, END, 90_000, null)).toEqual(a);
  });
  it('have no chorus when the song has none', () =>
    expect(chorusOf(sections.slice(0, 1), marks, END, 0, null)).toBeNull());
});
describe('a cut', () => {
  it('is nothing for the whole song', () => {
    expect(cutOf(null, END, true)).toBeNull();
    expect(cutOf([0, END + 5], END, true)).toBeNull();
    expect(fit([99_500, 200_000], END)).toBeNull();
  });
  it('fades only where something is missing', () => {
    expect(cutOf([0, 30_000], END, true)).toMatchObject({ in: 0, out: 1200, ends: true });
    expect(cutOf([70_000, END], END, true)).toMatchObject({ in: 400, out: 0, ends: false });
    expect(cutOf([1000, 30_000], END, false)).toMatchObject({ in: 0, out: 0, ends: true });
  });
  it('fades in the time of the video, not of the song', () => {
    const c = cutOf([10_000, 40_000], END, true);
    expect(levelAt(c, 10_000, 2)).toBe(0);
    expect(levelAt(c, 10_400, 2)).toBeCloseTo(0.5);
    expect(levelAt(c, 20_000, 2)).toBe(1);
    expect(levelAt(c, 38_800, 2)).toBeCloseTo(0.5);
    expect(levelAt(c, 40_000, 2)).toBe(0);
    expect(levelAt(null, 5)).toBe(1);
  });
});
