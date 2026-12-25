import { describe, expect, it } from 'vitest';
import type { UiPrefs } from '@/lib/api/types';
import type { Take } from '@/lib/api/types/Take';
import { THEMES } from '@/lib/state/prefs.svelte';
import { singerColors } from '@/stage/render/colors';
import { crop, layoutOf, sceneOf, type Scene } from './paint';

describe('picture', () => {
  it('is cropped around the middle', () => { expect(crop(1920, 1080, 1)).toEqual([420, 0, 1080, 1080]); expect(crop(1080, 1920, 1)).toEqual([0, 420, 1080, 1080]); expect(crop(1920, 1080, 16 / 9)).toEqual([0, 0, 1920, 1080]); });
});
describe('layout', () => {
  const o = { lane: false, laneHeight: 0.28, raise: false, full: false };
  it('is the same at every size', () => { for (const [w, h] of [[1920, 1080], [1080, 1920]]) { const a = layoutOf(w, h, o), b = layoutOf(w / 3, h / 3, o); for (const k of ['lane', 'lyrics', 'card'] as const) for (const x of ['x', 'y', 'w', 'h'] as const) expect(b[k][x] * 3).toBeCloseTo(a[k][x], 6); } });
  it('keeps everything inside the frame', () => { for (const [w, h] of [[1920, 1080], [1080, 1920]]) { const l = layoutOf(w, h, o); for (const b of [l.lane, l.lyrics, l.card]) { expect(b.x).toBeGreaterThanOrEqual(0); expect(b.y).toBeGreaterThanOrEqual(0); expect(b.x + b.w).toBeLessThanOrEqual(w); expect(b.y + b.h).toBeLessThanOrEqual(h); } } });
  it('gives a wide video its own band in portrait, and a tall one the whole frame', () => { expect(layoutOf(1080, 1920, o).band).not.toBeNull(); expect(layoutOf(1080, 1920, { ...o, full: true }).band).toBeNull(); expect(layoutOf(1920, 1080, o).band).toBeNull(); });
  it('leaves the bottom of portrait videos to the controls of video apps', () => { const { lyrics } = layoutOf(1080, 1920, o); expect(lyrics.y + lyrics.h).toBeLessThan(1920 * 0.84); });
});
describe('singers', () => {
  const people = ['#111111', '#222222'].map((color, i) => ({ id: `p${i}`, name: `P${i}`, card: { color } })), perf = (i: number, relay: string | null) => ({ id: `r${i}`, profile_id: `p${i}`, part: 'ab'[i], relay, score: null, rate: 1 });
  const scene = (relay: string | null) => sceneOf({ take: { performances: [perf(1, relay), perf(0, relay)], profiles: people, voices: [], fill: [] } as unknown as Take, id: 'r0', song: null, chart: null, end: 1000, ui: { theme: { colors: THEMES.mono.colors } } as unknown as UiPrefs, words: {} as Scene['words'], nameless: '?' });
  it('wear the colour of their lyrics in a relay, and their own otherwise', () => {
    const c = singerColors(THEMES.mono.colors, 2); expect(scene('ab').singers.map((s) => [s.name, s.profile?.card.color])).toEqual([['P0', c.a], ['P1', c.b]]); expect(scene(null).singers.map((s) => s.profile?.card.color)).toEqual(['#111111', '#222222']); expect(people[0].card.color).toBe('#111111');
  });
});
