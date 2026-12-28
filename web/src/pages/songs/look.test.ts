import { expect, test } from 'vitest';
import { lead, LOOKS, ticks } from './look';

test('the block beside the title grows smoothly while a row is selected', () => {
  for (const look of LOOKS)
    for (const narrow of [false, true]) {
      let was = 0;
      for (let n = 0; n <= 1.001; n += 0.1) {
        const v = lead(look, n, narrow, 80 + (narrow ? 52 : 132) * n);
        expect(v).toBeGreaterThan(was);
        expect(v).toBeLessThan(200);
        was = v;
      }
    }
});
test('ticks add up to the difficulty', () => {
  for (const d of [0, 1, 4.4, 8.3, 10]) expect(ticks(d).reduce((a, b) => a + b, 0)).toBeCloseTo(d);
  expect(ticks(12)).toEqual(Array(10).fill(1));
});
