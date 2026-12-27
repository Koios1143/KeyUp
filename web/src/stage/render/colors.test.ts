import { describe, expect, it } from 'vitest';
import { THEMES } from '@/lib/state/prefs.svelte';
import { contrast, distance } from '@/lib/ui/card/color';
import { halves, singerColors } from './colors';

describe('singer colours', () => {
  it('keep the theme for one singer', () =>
    expect(singerColors(THEMES.mono.colors, 1).a).toBe('#ffffff'));
  it('never leave the first of several singers white', () => {
    const c = singerColors(THEMES.mono.colors, 2);
    expect(c.a).not.toBe('#ffffff');
    expect(c.a).not.toBe(c.b);
    expect(c.all).toBe('#ffffff');
  });
  it('are different for all eight people of a relay, in every theme', () => {
    for (const th of Object.values(THEMES)) {
      const c = singerColors(th.colors, 8),
        l = (['a', 'b', 'c', 'd', 'e', 'f', 'g', 'h'] as const).map((k) => c[k]);
      expect(new Set(l).size).toBe(8);
      for (let i = 4; i < 8; i++) {
        expect(contrast(l[i], '#0b0b0d')).toBeGreaterThan(6);
        for (let j = 0; j < i; j++) expect(distance(l[i], l[j])).toBeGreaterThan(9);
      }
    }
  });
  it('keep a theme that has a colour already', () =>
    expect(singerColors(THEMES.ice.colors, 2).a).toBe(THEMES.ice.colors[0]));
});
describe('dots of two singers', () => {
  it('are one dot on about the same note, the first singer on top like the lines behind it', () => {
    expect(halves([50, 50], 0, 5)).toEqual({ up: 0, mid: 50, ys: [50, 50] });
    expect(halves([52, 48], 1, 5)).toEqual({ up: 0, mid: 50, ys: [50, 50] });
  });
  it('part when the notes do, the higher one on top', () => {
    expect(halves([70, 40], 0, 5)).toEqual({ up: 1, mid: 55, ys: [70, 40] });
    expect(halves([40, 70], 1, 5)?.up).toBe(0);
  });
  it('do not flicker in between', () => {
    expect(halves([56, 50], 0, 5)?.up).toBe(0);
    expect(halves([56, 50], 1, 5)?.up).toBe(1);
  });
  it('are whole when only one is singing', () => {
    expect(halves([50, null], 0, 5)).toBeNull();
    expect(halves([50], 0, 5)).toBeNull();
  });
});
