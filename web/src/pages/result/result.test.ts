import { describe, expect, it } from 'vitest';
import type { Chart, Note, Performance, ScoreResult } from '@/lib/api/types';
import { block, SHARE_SIZE, shareLayout, wrap, type Box, type ShareKind } from './share';
import {
  attempts,
  countTechniques,
  foldTrace,
  lineAt,
  pitchSpan,
  rowAt,
  rows,
  signed,
} from './view';

const line = (id: string, s: number, e: number) => ({
    id,
    start_ms: s,
    end_ms: e,
    tokens: [{ text: `${id} `, start_ms: s, end_ms: e }],
  }),
  chart = { lines: [line('a', 0, 1000), line('b', 2000, 3000)], notes: [] } as unknown as Chart;
const note = (l: number, s: number, e: number, midi: number) =>
  ({ line: l, start_ms: s, end_ms: e, midi, part: 'a' }) as unknown as Note;
describe('result view', () => {
  const r = rows(chart, {
    lines: [{ line_id: 'b' }, { line_id: 'gone' }, { line_id: 'a' }],
  } as unknown as ScoreResult);
  it('matches scores to lyrics in song order and drops missing lines', () => {
    expect(r.map((x) => [x.n, x.text])).toEqual([
      [1, 'a'],
      [2, 'b'],
    ]);
    expect(rows(null, null)).toEqual([]);
  });
  it('finds the tapped line, or the nearest one', () => {
    expect(rowAt(r, 500)?.n).toBe(1);
    expect(rowAt(r, 1900)?.n).toBe(2);
    expect(rowAt(r, 9000)).toBeNull();
  });
  it('finds the line being sung, the later one where two overlap', () => {
    expect(lineAt(r, 500)?.text).toBe('a');
    expect(lineAt(r, 1500)).toBeNull();
    const [a] = r,
      b = { ...a, text: 'over', line: line('over', 800, 1800) } as (typeof r)[number];
    expect(lineAt([a, b], 700)?.text).toBe('a');
    expect(lineAt([a, b], 900)?.text).toBe('over');
    expect(lineAt([b, a], 900)?.text).toBe('over');
  });
  it('folds octaves per line and keeps silence', () => {
    const t = [...Array(50).fill(4800), ...Array(50).fill(0), ...Array(50).fill(6210)],
      f = foldTrace(t, 20, [note(0, 0, 1000, 60), note(1, 2000, 3000, 62)], chart);
    expect(f.midi[10]).toBeCloseTo(60);
    expect(f.midi[70]).toBeNaN();
    expect(f.midi[120]).toBeCloseTo(62.1);
    expect(f.moved).toBe(true);
  });
  it('does not hide a wrong note as an octave', () => {
    const f = foldTrace(Array(50).fill(6500), 20, [note(0, 0, 1000, 60)], chart);
    expect(f.midi[10]).toBeCloseTo(65);
    expect(f.moved).toBe(false);
  });
  it('gives a readable pitch range even for one note', () => {
    const [a, b] = pitchSpan([note(0, 0, 1, 60)]);
    expect(b - a).toBe(14);
    expect((a + b) / 2).toBe(60);
    expect(pitchSpan([])[1]).toBeGreaterThan(pitchSpan([])[0]);
  });
  it('orders attempts of the same song', () => {
    const p = (id: string, s: string, at: number, sc: unknown = {}) =>
      ({ id, song_id: s, sung_at: at, score: sc }) as unknown as Performance;
    expect(
      attempts([p('3', 'x', 3), p('o', 'y', 2), p('1', 'x', 1), p('n', 'x', 2, null)], 'x').map(
        (q) => q.id,
      ),
    ).toEqual(['1', '3']);
  });
  it('counts techniques', () =>
    expect(
      countTechniques({
        techniques: [
          { kind: 'fall', start_ms: 1 },
          { kind: 'hold', start_ms: 2 },
          { kind: 'hold', start_ms: 5 },
        ],
      } as unknown as ScoreResult),
    ).toEqual([
      { kind: 'hold', at: [2, 5] },
      { kind: 'fall', at: [1] },
    ]));
  it('writes signs that survive rounding', () =>
    expect([signed(1.25), signed(-0.04), signed(-3, 0), signed(0, 2)]).toEqual([
      '+1.3',
      '±0.0',
      '−3',
      '±0.00',
    ]));
});
describe('share image', () => {
  const measure = (s: string, size: number) =>
      [...s].reduce((n, c) => n + (c.charCodeAt(0) > 255 ? 1 : 0.58), 0) * size,
    w10 = (s: string) => [...s].length * 10;
  it('breaks Latin at words and CJK anywhere', () => {
    expect(wrap('Paper lanterns drift', 100, 3, w10).lines).toEqual(['Paper', 'lanterns', 'drift']);
    expect(wrap('一二三四五六', 40, 2, w10).lines).toEqual(['一二三四', '五六']);
    expect(wrap('Donaudampfschiff', 80, 3, w10).lines).toEqual(['Donaudam', 'pfschiff']);
  });
  it('marks text that was cut', () => {
    const r = wrap('一二三四五六七八九', 40, 2, w10);
    expect(r).toEqual({ lines: ['一二三四', '五六七…'], cut: true });
  });
  it('shrinks before cutting', () => {
    const b = block('一二三四五六', { x: 0, y: 0, w: 300 }, 80, 40, 1, measure);
    expect(b.size).toBeLessThanOrEqual(50);
    expect(b.lines).toEqual(['一二三四五六']);
  });
  const texts = [
    ['夜', '林'],
    [
      '極めて長い曲名をここに入れて折り返しと縮小の両方が必要になる場合の表示を確かめる',
      '長い名前の歌手'.repeat(9),
    ],
    [
      'The Extraordinarily Long Song Title That Nobody Can Remember (Live at the Harbour)',
      'Somebody feat. Somebody Else and Friends',
    ],
  ];
  const hit = (a: Box, b: Box) =>
    a.x < b.x + b.w - 0.5 &&
    b.x < a.x + a.w - 0.5 &&
    a.y < b.y + b.h - 0.5 &&
    b.y < a.y + a.h - 0.5;
  for (const kind of ['wide', 'tall'] as ShareKind[])
    for (const [title, artist] of texts)
      for (const [rank, total] of [
        ['S', '88.00'],
        ['SSS+', '100.00'],
      ])
        it(`${kind} ${rank} ${title.slice(0, 8)}: inside the picture, nothing overlaps`, () => {
          const L = shareLayout(kind, { title, artist, rank, total }, measure),
            [W, H] = SHARE_SIZE[kind],
            boxes: Box[] = [L.title, L.artist, L.rank, L.total, L.card, ...L.parts, L.foot];
          for (const b of boxes) {
            expect(b.x).toBeGreaterThanOrEqual(0);
            expect(b.y).toBeGreaterThanOrEqual(0);
            expect(b.x + b.w).toBeLessThanOrEqual(W + 0.5);
            expect(b.y + b.h).toBeLessThanOrEqual(H);
            expect(b.h).toBeGreaterThan(0);
          }
          boxes.forEach((a, i) => boxes.slice(i + 1).forEach((b) => expect(hit(a, b)).toBe(false)));
          expect(measure(total, L.total.size)).toBeLessThanOrEqual(L.total.w + 1);
        });
});
