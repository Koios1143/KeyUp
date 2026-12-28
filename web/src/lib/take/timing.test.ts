import { describe, expect, it } from 'vitest';
import {
  bitrate,
  fadeGain,
  fileName,
  frameAt,
  frameCount,
  frameLength,
  remaining,
  sizeOf,
  stamp,
} from './timing';

describe('frames', () => {
  it('cover exactly the length of the sound', () => {
    for (const d of [1, 114.2857, 239.013, 0.01])
      for (const fps of [30, 60]) {
        const n = frameCount(d, fps);
        let sum = 0;
        for (let i = 0; i < n; i++) sum += frameLength(i, d, fps);
        expect(sum).toBeCloseTo(d, 6);
        expect(frameAt(n - 1, fps)).toBeLessThan(d);
      }
  });
  it('need no extra frame when it fits', () => {
    expect(frameCount(10, 30)).toBe(300);
    expect(frameCount(114.3, 30)).toBe(3429);
  });
  it('have even sizes', () => {
    for (const s of ['wide', 'tall', 'square'] as const)
      for (const r of [1080, 720] as const) for (const x of sizeOf(s, r)) expect(x % 2).toBe(0);
    expect(sizeOf('tall', 1080)).toEqual([1080, 1920]);
    expect(sizeOf('square', 720)).toEqual([720, 720]);
  });
  it('get about 10 Mbps at 1080p30', () => {
    expect(bitrate(1920, 1080, 30)).toBeGreaterThan(9e6);
    expect(bitrate(1920, 1080, 30)).toBeLessThan(12e6);
    expect(bitrate(1280, 720, 30)).toBeLessThan(6e6);
  });
});
describe('fades and times', () => {
  it('go straight from nothing to everything', () => {
    expect([-5, 0, 100, 200, 900].map((x) => fadeGain(x, 200))).toEqual([0, 0, 0.5, 1, 1]);
    expect(fadeGain(0, 0)).toBe(1);
  });
  it('show tenths and carry over', () => {
    expect(stamp(62_540)).toBe('1:02.5');
    expect(stamp(59_960)).toBe('1:00.0');
    expect(stamp(-4)).toBe('0:00.0');
  });
});
describe('time left', () => {
  it('waits until it can be known', () => {
    expect(remaining(0.5, 500)).toBeNull();
    expect(remaining(0.001, 5000)).toBeNull();
  });
  it('follows the speed so far', () => {
    expect(remaining(0.25, 10_000)).toBe(30);
    expect(remaining(1, 10_000)).toBe(0);
  });
});
describe('file name', () => {
  it('has the artist, the title and the singers', () =>
    expect(fileName('示範歌曲', '末班車以後', ['小恩', '阿哲'], 'mp4')).toBe(
      '示範歌曲 - 末班車以後 (小恩, 阿哲).mp4',
    ));
  it('has nothing a file system refuses', () => {
    expect(fileName('A/B', 'x:y?"z"', ['a|b'], 'mp4')).toBe('A_B - x_y__z_ (a_b).mp4');
    expect(fileName('', '..', [], 'mp4')).toBe('KeyUp.mp4');
    expect(fileName('', 'con', [], 'm4a')).toBe('_con.m4a');
    expect(fileName('a\nb', 'c\u202e', [], 'mp4')).toBe('ab - c.mp4');
  });
  it('says which part of the song it is, however long the title', () => {
    expect(fileName('A', 'b', [], 'mp4', '0:42-1:12')).toBe('A - b [0.42-1.12].mp4');
    const n = fileName('', '字'.repeat(300), ['x'], 'mp4', '0:42-1:12');
    expect(n.endsWith(' [0.42-1.12].mp4')).toBe(true);
    expect(new TextEncoder().encode(n).length).toBeLessThan(200);
  });
  it('stays short', () => {
    const n = fileName(
      '很長的歌手名稱'.repeat(3),
      '歌名'.repeat(12),
      Array.from({ length: 8 }, (_, i) => `第${i}位歌手朋友`),
      'mp4',
    );
    expect(new TextEncoder().encode(n).length).toBeLessThan(200);
    expect(n).toMatch(/\+\d\)\.mp4$/);
    expect(new TextEncoder().encode(fileName('', '字'.repeat(300), [], 'mp4')).length).toBeLessThan(
      200,
    );
  });
});
