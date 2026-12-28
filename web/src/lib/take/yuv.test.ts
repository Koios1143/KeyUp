import { describe, expect, it } from 'vitest';
import { toNv12 } from './yuv';

const flat = (r: number, g: number, b: number) => {
  const px = new Uint8ClampedArray(4 * 4 * 4),
    out = new Uint8Array(24);
  for (let i = 0; i < 16; i++) px.set([r, g, b, 255], i * 4);
  toNv12(px, 4, 4, out);
  return [out[5], out[16], out[17], new Set(out.subarray(0, 16)).size];
};
describe('BT.709 limited range', () => {
  it('uses the standard code values', () => {
    expect(flat(0, 0, 0)).toEqual([16, 128, 128, 1]);
    expect(flat(255, 255, 255)).toEqual([235, 128, 128, 1]);
    expect(flat(255, 0, 0)).toEqual([63, 102, 240, 1]);
    expect(flat(0, 255, 0)).toEqual([173, 42, 26, 1]);
    expect(flat(0, 0, 255)).toEqual([32, 240, 118, 1]);
  });
  it('places the colour on the left pixel of each pair', () => {
    const px = new Uint8ClampedArray(4 * 2 * 4),
      out = new Uint8Array(12);
    for (let y = 0; y < 2; y++)
      for (let x = 0; x < 4; x++)
        px.set(x < 2 ? [255, 0, 0, 255] : [255, 255, 255, 255], (y * 4 + x) * 4);
    toNv12(px, 4, 2, out);
    expect([...out.subarray(0, 4)]).toEqual([63, 63, 235, 235]);
    expect([out[9], out[11]]).toEqual([240, 156]);
  });
});
