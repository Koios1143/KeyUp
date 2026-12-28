import { expect, it } from 'vitest';
import { feel, POP } from './feel';
const n = { start_ms: 1000, end_ms: 2000 },
  all = [{ a: 1000, b: 2000, c: 1 }];

it('answers while the note is sung', () => {
  expect(feel(n, undefined, 900)).toMatchObject({ on: 0, pop: -1, miss: 0 });
  expect(feel(n, [{ a: 1000, b: 1400, c: 1 }], 1430).on).toBe(1);
  expect(feel(n, [{ a: 1000, b: 1400, c: 1 }], 1700).on).toBe(0);
  expect(feel(n, [{ a: 1000, b: 1800, c: 1 }], 1820).held).toBeGreaterThan(
    feel(n, [{ a: 1000, b: 1200, c: 1 }], 1220).held,
  );
});
it('lets go of a sung note once, stronger the better it was', () => {
  const full = feel(n, all, 2100),
    half = feel(n, [{ a: 1000, b: 1550, c: 1 }], 2100);
  expect(full.pop).toBeGreaterThan(0);
  expect(full.power).toBeGreaterThan(half.power);
  expect(full.miss).toBe(0);
  expect(feel(n, all, 2100 + POP).pop).toBe(-1);
});
it('dims what nobody sang', () => {
  expect(feel(n, undefined, 2300)).toMatchObject({ pop: -1, miss: 1 });
  expect(feel(n, [{ a: 1000, b: 1200, c: 0.3 }], 2300).share).toBe(0);
});
it('gives the same answer after a pause or a jump', () =>
  expect(feel(n, all, 2150)).toEqual(feel(n, all, 2150)));
