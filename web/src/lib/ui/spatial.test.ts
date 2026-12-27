import { expect, it } from 'vitest';
import { nearest, type Box } from './spatial';
const b = (left: number, top: number, w = 40, h = 40): Box => ({
  left,
  top,
  right: left + w,
  bottom: top + h,
});
// Two rows: a wide item plus two buttons to its right.
const rows = [b(0, 0, 300), b(310, 0), b(360, 0), b(0, 60, 300), b(310, 60), b(360, 60)];
const go = (i: number, d: Parameters<typeof nearest>[2]) => {
  const l = rows.filter((_, k) => k !== i),
    n = nearest(rows[i], l, d);
  return n < 0 ? -1 : rows.indexOf(l[n]);
};
it('moves inside a row and keeps the column between rows', () => {
  expect(go(0, 'ArrowRight')).toBe(1);
  expect(go(1, 'ArrowRight')).toBe(2);
  expect(go(2, 'ArrowRight')).toBe(-1);
  expect(go(2, 'ArrowLeft')).toBe(1);
  expect(go(0, 'ArrowDown')).toBe(3);
  expect(go(1, 'ArrowDown')).toBe(4);
  expect(go(5, 'ArrowUp')).toBe(2);
  expect(go(0, 'ArrowUp')).toBe(-1);
});
it('prefers the next row over one further away', () => {
  expect(nearest(b(0, 0, 300), [b(0, 200, 300), b(400, 60)], 'ArrowDown')).toBe(1);
});
