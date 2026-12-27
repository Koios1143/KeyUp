import { describe, expect, it } from 'vitest';
import { contrast, levelColor, levelRgb, levelText, levelTint, luminance } from './level';
const all = Array.from({ length: 91 }, (_, i) => 1 + i / 10);
describe('difficulty colour', () => {
  it('gets darker with every step, so the order survives without hue', () => {
    for (let i = 1; i < all.length; i++)
      expect(luminance(levelRgb(all[i]))).toBeLessThan(luminance(levelRgb(all[i - 1])));
  });
  it('keeps the number readable', () => {
    for (const d of all) expect(levelColor(d).ratio).toBeGreaterThanOrEqual(4.5);
  });
  it('keeps a plain number readable on every dark surface, in the same order', () => {
    const on = luminance([28, 28, 34]);
    all.forEach((d, i) => {
      const l = luminance(levelText(d));
      expect(contrast(l, on)).toBeGreaterThanOrEqual(4.5);
      if (i) expect(l).toBeLessThan(luminance(levelText(all[i - 1])));
    });
  });
  it('keeps a white number readable on a tinted cover', () => {
    for (const d of all)
      expect(
        contrast(luminance(levelTint(d).match(/\d+/g)!.map(Number)), 1),
      ).toBeGreaterThanOrEqual(4.5);
  });
  it('accepts values outside the scale', () => {
    expect(levelRgb(0)).toEqual(levelRgb(1));
    expect(levelRgb(12)).toEqual(levelRgb(10));
  });
});
