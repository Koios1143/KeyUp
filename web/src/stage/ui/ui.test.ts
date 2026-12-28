import { describe, expect, it } from 'vitest';
import { alignOf, defaults, fit, ITEMS, preset, resolve, snap, store, type Shape } from './layout';
import { nearest } from './nav';
import { shadeAt } from './shade';
import { Governor } from '../render/quality';

const land: Shape = { portrait: false, layout: 'karaoke', laneHeight: 0.27 };
describe('stage layout', () => {
  it('keeps lyrics clear of the pitch lane by default', () => {
    for (const portrait of [false, true])
      for (const layout of ['karaoke', 'on_pitch', 'scroll'] as const)
        for (const laneHeight of [0.12, 0.27, 0.45]) {
          const d = defaults({ portrait, layout, laneHeight });
          if (d.lane.visible) expect(d.lyrics.y).toBeGreaterThanOrEqual(d.lane.y + d.lane.h - 1e-9);
          for (const i of ITEMS) expect(fit(d[i])).toEqual(d[i]);
        }
  });
  it('stores only what differs and restores it', () => {
    const next = { ...defaults(land), song: { visible: false, x: 0.1, y: 0.2, w: 0.3, h: 0.1 } },
      kept = { id: 'p:song', visible: true, x: 0, y: 0, w: 1, h: 0.1 },
      items = store([kept], land, next);
    expect(items.map((i) => i.id)).toEqual(['p:song', 'song']);
    expect(resolve(items, land)).toEqual(next);
    expect(resolve(items, { ...land, layout: 'scroll' }).song.visible).toBe(true);
    expect(store(items, land, defaults(land))).toEqual([kept]);
  });
  it('repairs broken values', () => {
    const r = resolve([{ id: 'lyrics', visible: true, x: 3, y: -1, w: 9, h: 0 }], land).lyrics;
    expect(r).toEqual({ visible: true, x: 0, y: 0, w: 1, h: 0.004 });
    expect(
      resolve([{ id: 'lyrics', visible: true, x: NaN, y: 0, w: 1, h: 1 }], land).lyrics,
    ).toEqual(defaults(land).lyrics);
  });
  it('snaps to the centre and to other items', () => {
    const px = { w: 1600, h: 900 };
    const c = snap({ visible: true, x: 0.2985, y: 0.2, w: 0.4, h: 0.1 }, [], px);
    expect(c.box.x).toBeCloseTo(0.3);
    expect(c.gx).toBe(0.5);
    const o = snap(
      { visible: true, x: 0.123, y: 0.2, w: 0.2, h: 0.1 },
      [{ visible: true, x: 0.12, y: 0.6, w: 0.1, h: 0.1 }],
      px,
    );
    expect(o.box.x).toBeCloseTo(0.12);
    expect(snap({ visible: true, x: 0.2, y: 0.2, w: 0.13, h: 0.1 }, [], px).gx).toBeNull();
  });
  it('has presets that stay on screen', () => {
    for (const p of ['standard', 'minimal', 'lower'] as const)
      for (const portrait of [false, true]) {
        const d = preset(p, { ...land, portrait });
        expect(d.lyrics.visible).toBe(true);
        for (const i of ITEMS) expect(fit(d[i])).toEqual(d[i]);
      }
  });
  it('aligns text to the side it sits on', () => {
    const d = defaults(land);
    expect([alignOf(d.song), alignOf(d.singers)]).toEqual(['left', 'right']);
  });
});
describe('directional focus', () => {
  const r = (left: number, top: number, w = 40, h = 40) => ({
      left,
      top,
      right: left + w,
      bottom: top + h,
    }),
    row = [r(0, 100), r(50, 100), r(100, 100)],
    slider = r(0, 40, 300, 30);
  it('moves within a row', () => {
    expect(nearest(row[0], [row[1], row[2]], 'ArrowRight')).toBe(0);
    expect(nearest(row[2], [row[0], row[1]], 'ArrowLeft')).toBe(1);
    expect(nearest(row[0], [row[1], row[2]], 'ArrowLeft')).toBe(-1);
  });
  it('moves between rows and never sideways into another row', () => {
    expect(nearest(row[1], [row[0], row[2], slider], 'ArrowUp')).toBe(2);
    expect(nearest(slider, row, 'ArrowDown')).toBe(2);
    expect(nearest(row[2], [slider], 'ArrowRight')).toBe(-1);
  });
});

describe('shade', () => {
  const base = { dim: 0.35, lane: null, strip: null };
  it('darkens the pitch band without a visible edge', () => {
    const o = { ...base, lane: { y: 0.14, h: 0.27 } };
    expect(shadeAt(o, 0.27)).toBeGreaterThan(shadeAt(base, 0.27) + 0.12);
    expect(shadeAt(o, 0.7)).toBeCloseTo(shadeAt(base, 0.7));
    for (let y = 0; y < 1; y += 0.01)
      expect(Math.abs(shadeAt(o, y + 0.01) - shadeAt(o, y))).toBeLessThan(0.06);
  });
  it('covers burned-in subtitles only at the bottom', () => {
    const o = { ...base, strip: 1 };
    expect(shadeAt(o, 0.9)).toBeGreaterThan(0.9);
    expect(shadeAt(o, 0.6)).toBeCloseTo(shadeAt(base, 0.6));
  });
  it('covers burned-in subtitles behind the whole lyric area', () => {
    const o = { ...base, strip: 0.5 };
    expect(shadeAt(o, 0.55)).toBeGreaterThan(0.88);
    expect(shadeAt(o, 0.4)).toBeCloseTo(shadeAt(base, 0.4));
  });
});
describe('raised lyrics', () => {
  for (const portrait of [false, true])
    for (const layout of ['karaoke', 'scroll', 'on_pitch'] as const)
      it(`keeps the lower strip free: ${layout}${portrait ? ' portrait' : ''}`, () => {
        const d = defaults({ portrait, layout, laneHeight: 0.27, raise: true });
        expect(d.lyrics.y + d.lyrics.h).toBeLessThanOrEqual(0.791);
        expect(d.lyrics.h).toBeGreaterThan(0.2);
        if (d.lane.visible) expect(d.lane.y + d.lane.h).toBeLessThanOrEqual(d.lyrics.y + 0.001);
      });
});
describe('Governor', () => {
  const run = (g: Governor, fps: (level: number) => number, seconds: number) => {
    for (let t = 0; t < seconds * 1000;) {
      const ms = 1000 / fps(g.level);
      g.frame(ms);
      t += ms;
    }
    return g.level;
  };
  it('leaves a smooth stage alone', () => {
    expect(run(new Governor(), () => 60, 30)).toBe(0);
    expect(run(new Governor(), () => 50, 30)).toBe(0);
  });
  it('lowers effects until the frame rate is good', () =>
    expect(run(new Governor(), (l) => [30, 38, 60, 60][l], 60)).toBe(2));
  it('restores everything when lowering does not help', () => {
    const g = new Governor();
    expect(run(g, () => 30, 60)).toBe(0);
    expect(run(g, () => 30, 60)).toBe(0);
  });
  it('aims for 60 when the screen is known to be faster', () => {
    const g = new Governor();
    for (let i = 0; i < 400; i++) g.frame(1000 / 75, false);
    expect(run(g, (l) => (l ? 72 : 51), 20)).toBe(1);
  });
  it('ignores a hidden tab', () => {
    const g = new Governor();
    for (let i = 0; i < 60; i++) g.frame(1000);
    expect(g.level).toBe(0);
  });
  it('retries a level once after a song change', () => {
    const g = new Governor(),
      slow = (l: number) => (l ? 60 : 30);
    expect(run(g, slow, 20)).toBe(1);
    expect(g.relax()).toBe(true);
    expect(run(g, slow, 20)).toBe(1);
    expect(g.relax()).toBe(false);
  });
});

describe('remote control in the dock', () => {
  const at = (i: number) => ({ left: i * 60, right: i * 60 + 48, top: 0, bottom: 48 });
  it('moves one control at a time and stops at the end', () => {
    const row = Array.from({ length: 14 }, (_, i) => at(i));
    for (let i = 0; i < 13; i++) {
      const rest = row.filter((r) => r !== row[i]);
      expect(rest[nearest(row[i], rest, 'ArrowRight')]).toBe(row[i + 1]);
    }
    expect(nearest(row[13], row.slice(0, 13), 'ArrowRight')).toBe(-1);
  });
});
