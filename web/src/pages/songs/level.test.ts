import { describe, expect, it } from 'vitest';
import { levelColor, levelRgb, luminance } from './level';
const all = Array.from({ length: 91 }, (_, i) => 1 + i / 10);
describe('difficulty colour', () => {
  it('gets darker with every step, so the order survives without hue', () => { for (let i = 1; i < all.length; i++) expect(luminance(levelRgb(all[i]))).toBeLessThan(luminance(levelRgb(all[i - 1]))); });
  it('keeps the number readable', () => { for (const d of all) expect(levelColor(d).ratio).toBeGreaterThanOrEqual(4.5); });
  it('accepts values outside the scale', () => { expect(levelRgb(0)).toEqual(levelRgb(1)); expect(levelRgb(12)).toEqual(levelRgb(10)); });
});
