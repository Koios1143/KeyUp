import { describe, expect, it } from 'vitest';
import type { UiPrefs } from '@/lib/api/types';
import type { Take } from '@/lib/api/types/Take';
import { THEMES } from '@/lib/state/prefs.svelte';
import { singerColors } from '@/stage/render/colors';
import { arrange, crop, layoutOf, plainRoman, sceneOf, type Scene } from './paint';

describe('picture', () => {
  it('is cropped around the middle', () => {
    expect(crop(1920, 1080, 1)).toEqual([420, 0, 1080, 1080]);
    expect(crop(1080, 1920, 1)).toEqual([0, 420, 1080, 1080]);
    expect(crop(1920, 1080, 16 / 9)).toEqual([0, 0, 1920, 1080]);
  });
});
describe('layout', () => {
  const o = { lane: false, laneHeight: 0.28, raise: false, full: false };
  it('is the same at every size', () => {
    for (const [w, h] of [
      [1920, 1080],
      [1080, 1920],
      [1080, 1080],
    ]) {
      const a = layoutOf(w, h, o),
        b = layoutOf(w / 3, h / 3, o);
      for (const k of ['lane', 'lyrics', 'card'] as const)
        for (const x of ['x', 'y', 'w', 'h'] as const) expect(b[k][x] * 3).toBeCloseTo(a[k][x], 6);
    }
  });
  it('keeps everything inside the frame', () => {
    for (const [w, h] of [
      [1920, 1080],
      [1080, 1920],
      [1080, 1080],
    ]) {
      const l = layoutOf(w, h, o);
      for (const b of [l.lane, l.lyrics, l.card]) {
        expect(b.x).toBeGreaterThanOrEqual(0);
        expect(b.y).toBeGreaterThanOrEqual(0);
        expect(b.x + b.w).toBeLessThanOrEqual(w);
        expect(b.y + b.h).toBeLessThanOrEqual(h);
      }
    }
  });
  it('gives a wide video its own band in portrait, and a tall one the whole frame', () => {
    expect(layoutOf(1080, 1920, o).band).not.toBeNull();
    expect(layoutOf(1080, 1920, { ...o, full: true }).band).toBeNull();
    expect(layoutOf(1920, 1080, o).band).toBeNull();
  });
  it('puts the picture above the words in a square', () => {
    const { band, lyrics } = layoutOf(1080, 1080, o);
    expect(band!.y + band!.h).toBeLessThan(lyrics.y + lyrics.h / 2);
    expect(layoutOf(1080, 1080, { ...o, full: true }).band).toBeNull();
  });
  it('leaves the bottom of portrait videos to the controls of video apps', () => {
    const { lyrics } = layoutOf(1080, 1920, o);
    expect(lyrics.y + lyrics.h).toBeLessThan(1920 * 0.84);
  });
});
describe('arrangement', () => {
  const sizes = [
    [1920, 1080],
    [1080, 1920],
    [1080, 1080],
  ] as const;
  it('keeps the words, the cards and the pitch line apart for 1 to 8 singers', () => {
    for (const [W, H] of sizes)
      for (const place of ['bottom', 'middle', 'side'] as const) {
        if (place === 'side' && W <= H) continue;
        for (const lane of [false, true])
          for (const people of [null, 0, 2, 3, 5, 8])
            for (const part of [0.3, 0.7, 1]) {
              const L = layoutOf(W, H, {
                  lane,
                  laneHeight: 0.34,
                  raise: false,
                  full: false,
                  place,
                  large: true,
                }),
                o = { place, wide: W > H, lane, tall: L.lyrics.h * part, people, ratio: 16 / 9 };
              let room = arrange(L, H, o);
              if (!L.side && o.tall > room + 1) {
                L.lyrics.y += L.lyrics.h - room;
                L.lyrics.h = o.tall = room;
                room = arrange(L, H, o);
              }
              const why = JSON.stringify({ W, H, place, lane, people, part }),
                rows = Math.ceil((people || 0) / L.cols),
                stack =
                  people === null
                    ? 0
                    : rows
                      ? rows * L.card.h * 0.72 + (rows - 1) * 22 * L.u
                      : L.card.h,
                cards = L.card.y + L.card.h - stack,
                low = L.lyrics.y + L.lyrics.h,
                top = low - o.tall;
              expect(room, why).toBeGreaterThan(0.18 * H);
              expect(low, why).toBeLessThanOrEqual(H * 0.97);
              expect(top, why).toBeGreaterThan(0.04 * H);
              if (lane) {
                expect(L.lane.y, why).toBeGreaterThanOrEqual(0.049 * H);
                expect(
                  (L.side ? Math.min(L.side.y, top) : stack ? cards : top) + 1,
                  why,
                ).toBeGreaterThanOrEqual(L.lane.y + L.lane.h);
              }
              if (L.side) {
                expect(L.side.h, why).toBeGreaterThan(0.1 * H);
                expect(L.side.x + L.side.w).toBeLessThan(L.lyrics.x);
                if (stack) expect(cards, why).toBeGreaterThan(L.side.y + L.side.h);
                expect(L.card.y + L.card.h, why).toBeLessThan(H * 0.96);
              } else if (stack) expect(top, why).toBeGreaterThanOrEqual(cards + stack);
            }
      }
  });
  it('puts the words in the middle when asked, and beside the picture only in a wide frame', () => {
    const L = layoutOf(1920, 1080, {
      lane: false,
      laneHeight: 0.28,
      raise: false,
      full: false,
      place: 'middle',
    });
    arrange(L, 1080, {
      place: 'middle',
      wide: true,
      lane: false,
      tall: 300,
      people: null,
      ratio: 1,
    });
    expect(L.lyrics.y + L.lyrics.h - 150).toBeCloseTo(540, 6);
    expect(
      layoutOf(1920, 1080, {
        lane: false,
        laneHeight: 0.28,
        raise: false,
        full: false,
        place: 'side',
      }).side,
    ).not.toBeNull();
  });
});
describe('romanisation', () => {
  it('is left out where furigana already says it', () => {
    const k = (text: string, ruby: string | null, roman: string) => ({
        text,
        ruby,
        roman,
        start_ms: 0,
        end_ms: 1,
      }),
      line = {
        tokens: [k('歌', 'うた', 'uta'), k('って', null, 'tte')],
        under: [],
        translations: {},
      },
      p = { lines: [line] } as unknown as Scene['prep'],
      of = (ruby: 'ja'[]) =>
        plainRoman(p, 'ja', { ruby, chinese_reading: 'zhuyin' }).lines[0].tokens.map(
          (x) => x.roman ?? null,
        );
    expect(of(['ja'])).toEqual([null, 'tte']);
    expect(of([])).toEqual(['uta', 'tte']);
  });
});
describe('singers', () => {
  const people = ['#111111', '#222222'].map((color, i) => ({
      id: `p${i}`,
      name: `P${i}`,
      card: { color },
    })),
    perf = (i: number, relay: string | null) => ({
      id: `r${i}`,
      profile_id: `p${i}`,
      part: 'ab'[i],
      relay,
      score: null,
      rate: 1,
    });
  const scene = (relay: string | null) =>
    sceneOf({
      take: {
        performances: [perf(1, relay), perf(0, relay)],
        profiles: people,
        voices: [],
        fill: [],
      } as unknown as Take,
      id: 'r0',
      song: null,
      chart: null,
      end: 1000,
      ui: { theme: { colors: THEMES.mono.colors } } as unknown as UiPrefs,
      words: {} as Scene['words'],
      nameless: '?',
    });
  it('wear the colour of their lyrics in a relay, and their own otherwise', () => {
    const c = singerColors(THEMES.mono.colors, 2);
    expect(scene('ab').singers.map((s) => [s.name, s.profile?.card.color])).toEqual([
      ['P0', c.a],
      ['P1', c.b],
    ]);
    expect(scene(null).singers.map((s) => s.profile?.card.color)).toEqual(['#111111', '#222222']);
    expect(people[0].card.color).toBe('#111111');
  });
});
