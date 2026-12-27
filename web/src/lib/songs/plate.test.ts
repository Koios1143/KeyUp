import { describe, expect, it } from 'vitest';
import { corner, rounded, strip } from './plate';
describe('slanted plate', () => {
  it('is a plain polygon without rounding', () => {
    expect(strip(100, 50, 10, 0)).toBe('M10 0L100 0L100 50L0 50Z');
  });
  it('rounds a right angle with the given radius', () => {
    expect(
      rounded(
        [
          [0, 0],
          [40, 0],
          [40, 40],
          [0, 40],
        ],
        10,
      ),
    ).toBe(
      'M0 10A10 10 0 0 1 10 0L30 0A10 10 0 0 1 40 10L40 30A10 10 0 0 1 30 40L10 40A10 10 0 0 1 0 30Z',
    );
  });
  it('stays a plate when the setting is large', () => {
    expect(corner(80, 40)).toBe(16);
    expect(corner(80, 10)).toBe(10);
    expect(corner(80, -1)).toBe(0);
  });
  it('never lets two corners overlap on a short edge', () => {
    expect(
      rounded(
        [
          [0, 0],
          [10, 0],
          [10, 40],
          [0, 40],
        ],
        10,
      ),
    ).toContain('A5 5');
  });
});
