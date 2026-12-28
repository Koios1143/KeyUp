import { describe, expect, it } from 'vitest';
import { cut } from './player';

const make = (length: number, numberOfChannels: number, sampleRate: number) => {
  const d = Array.from({ length: numberOfChannels }, () => new Float32Array(length));
  return {
    length,
    numberOfChannels,
    sampleRate,
    duration: length / sampleRate,
    getChannelData: (k: number) => d[k],
    copyToChannel: (x: Float32Array, k: number) => d[k].set(x),
  } as unknown as AudioBuffer;
};
describe('voices of a relay', () => {
  const b = make(60_000, 1, 1000);
  b.getChannelData(0).forEach((_, i, a) => {
    a[i] = i;
  });
  it('keep only what is heard, at the right place', () => {
    const p = cut(
      b,
      [
        [10_000, 14_000],
        [40_000, 42_000],
      ],
      1,
      make,
    );
    expect(p.map((x) => [x.at, x.buffer.length])).toEqual([
      [9.85, 4300],
      [39.85, 2300],
    ]);
    expect(p[1].buffer.getChannelData(0)[0]).toBe(39_850);
  });
  it('use the time of the recording at another speed', () =>
    expect(cut(b, [[20_000, 22_000]], 2, make)[0].at).toBeCloseTo(9.85));
  it('stay whole without windows or when almost everything is heard', () => {
    expect(cut(b, [], 1, make)[0].buffer).toBe(b);
    expect(cut(b, [[0, 59_000]], 1, make)[0].buffer).toBe(b);
  });
  it('stop at the end of the file', () =>
    expect(
      cut(
        b,
        [
          [59_000, 70_000],
          [80_000, 81_000],
        ],
        1,
        make,
      ).map((x) => x.buffer.length),
    ).toEqual([1150]));
});
