import { describe, expect, it } from 'vitest';
import { badgeLook, GLYPH, SHAPE } from './badges';
import { contrast, isHex, markOf, tones } from './color';
import { clampCrop, coverScale, MAX_ZOOM, pan, rotate, START, turned, zoomAt } from './crop';
import { ems, fitName } from './name';
import { isPattern, PATTERNS, patternSvg } from './pattern';

describe('crop', () => {
  const wide = { w: 3000, h: 1000 },
    tall = { w: 1000, h: 2000 };
  /** All four corners of the frame fall inside the image. */
  const covers = (c: typeof START, i: typeof wide, a: number) => {
    const t = turned(i, c.turns),
      s = coverScale(i, c.turns, a) * c.zoom;
    return (
      (t.w * s) / 2 - Math.abs(c.x) >= 0.5 - 1e-9 && (t.h * s) / 2 - Math.abs(c.y) >= 0.5 / a - 1e-9
    );
  };
  it('starts exactly covering the frame', () => {
    expect(coverScale(wide, 0, 3)).toBeCloseTo(1 / 3000);
    expect(coverScale(tall, 0, 1)).toBeCloseTo(1 / 1000);
    expect(coverScale(tall, 1, 1)).toBeCloseTo(1 / 1000);
  });
  it('never shows blank space', () => {
    for (const i of [wide, tall])
      for (const a of [1, 3])
        for (const turns of [0, 1, 2, 3])
          for (const zoom of [0.2, 1, 2.5, 99]) {
            const c = clampCrop({ zoom, turns, x: 9, y: -9 }, i, a);
            expect(covers(c, i, a)).toBe(true);
            expect(c.zoom).toBeLessThanOrEqual(MAX_ZOOM);
          }
  });
  it('keeps the point under the pointer when zooming', () => {
    const a = clampCrop({ ...START, zoom: 2 }, wide, 1),
      b = zoomAt(a, 3, 0.2, 0.1, wide, 1);
    expect((0.2 - b.x) / b.zoom).toBeCloseTo((0.2 - a.x) / a.zoom);
    expect((0.1 - b.y) / b.zoom).toBeCloseTo((0.1 - a.y) / a.zoom);
  });
  it('returns to the start after four turns and undoes a turn', () => {
    const a = pan({ ...START, zoom: 2 }, 0.2, -0.1, { w: 800, h: 800 }, 1);
    let b = a;
    for (let k = 0; k < 4; k++) b = rotate(b, 1, { w: 800, h: 800 }, 1);
    expect(b.turns).toBe(0);
    expect(b.x).toBeCloseTo(a.x);
    expect(b.y).toBeCloseTo(a.y);
    expect(rotate(rotate(a, 1, { w: 800, h: 800 }, 1), -1, { w: 800, h: 800 }, 1).x).toBeCloseTo(
      a.x,
    );
  });
});
describe('colour', () => {
  it('keeps ink readable on every hue, including invalid input', () => {
    for (const c of [
      '#000000',
      '#ffffff',
      '#ff0000',
      '#0000ff',
      '#ffff00',
      '#777777',
      'nope',
      '',
    ]) {
      const k = tones(c);
      expect(contrast(k.ink, k.base)).toBeGreaterThanOrEqual(4.4);
      expect(contrast('#ffffff', k.deep)).toBeGreaterThanOrEqual(7);
      expect(contrast(markOf(c), '#060607')).toBeGreaterThanOrEqual(4.5);
    }
  });
  it('only accepts six digit hex', () => {
    expect(isHex('#9ccaff')).toBe(true);
    expect(isHex('#9cf')).toBe(false);
    expect(isHex('red;}')).toBe(false);
  });
});
describe('name', () => {
  it('measures CJK wider than Latin', () => {
    expect(ems('歌唱')).toBe(2);
    expect(ems('will')).toBeLessThan(ems('mmmm'));
  });
  it('shrinks first, then breaks into two lines', () => {
    expect(fitName('小恩', 8)).toEqual({ scale: 1, lines: 1 });
    expect(fitName('一二三四五六七八九', 8).lines).toBe(1);
    const l = fitName('一二三四五六七八九十一二三四五六', 8);
    expect(l.lines).toBe(2);
    expect(l.scale).toBeGreaterThanOrEqual(0.5);
    expect(fitName('一二三四五六七八九十一二三四五六', 8, 1).lines).toBe(1);
  });
  it('handles an empty name', () => expect(fitName('', 8)).toEqual({ scale: 1, lines: 1 }));
});
describe('pattern', () => {
  it('draws every pattern, the same for the same person', () => {
    for (const p of PATTERNS) {
      const s = patternSvg(p, '#9ccaff', 'p1');
      expect(s.startsWith('<svg')).toBe(true);
      expect(s).not.toContain('NaN');
      expect(patternSvg(p, '#9ccaff', 'p1')).toBe(s);
    }
  });
  it('falls back for unknown ids and does not let input into the markup', () => {
    expect(isPattern('nope')).toBe(false);
    expect(patternSvg('nope', '"><script>', '"><script>')).not.toContain('<script');
  });
});
it('every badge has a drawable shape, unknown ones too', () => {
  for (const id of ['score_95', 'streak_7', 'whatever']) {
    const b = badgeLook(id);
    expect(SHAPE[b.shape]).toBeTruthy();
    if (b.glyph) expect(GLYPH[b.glyph]).toBeTruthy();
  }
});
