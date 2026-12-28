import { describe, expect, it } from 'vitest';
import type { Chart, Line, Part, ScoreResult } from '@/lib/api/types';
import { prepare } from '@/stage/chart/prepare';
import { cardsOf, endFrom, introOf, marksOf, scoreAt, shownAt, singingAt, turns } from './schedule';

const line = (
  id: string,
  start_ms: number,
  end_ms: number,
  part: Part = 'a',
  background = false,
): Line => ({
  id,
  start_ms,
  end_ms,
  part,
  background,
  tokens: [{ text: 'la', start_ms, end_ms, confidence: 1 }],
  translations: {},
  origin: 'user',
  confidence: 1,
});
const song = (...lines: Line[]) =>
  prepare({
    version: 1,
    song_id: 's',
    lines,
    notes: [],
    offset_ms: 0,
    beats_ms: [],
    downbeats_ms: [],
  } as Chart);
const relay = song(
    line('0', 12_000, 15_000, 'a'),
    line('1', 15_200, 18_000, 'a'),
    line('2', 18_400, 21_000, 'b'),
    line('x', 19_000, 20_000, 'a', true),
    line('3', 24_000, 27_000, 'all'),
    line('4', 40_000, 43_000, 'c'),
    line('5', 42_500, 46_000, 'a'),
  ),
  END = 60_000;
const parts: Part[] = ['a', 'b', 'c'];

describe('turns of a relay', () => {
  it('joins the lines of one person and leaves out backing lines', () =>
    expect(turns(relay).map((x) => [x.part, x.start, x.end])).toEqual([
      ['a', 12_000, 18_000],
      ['b', 18_400, 21_000],
      ['all', 24_000, 27_000],
      ['c', 40_000, 43_000],
      ['a', 42_500, 46_000],
    ]));
  const { cards, next } = cardsOf(relay, parts, 'relay', END),
    who = (t: number) => shownAt(cards, t)?.who ?? null;
  it('shows everybody with the title and then whoever is singing', () => {
    expect(who(3000)).toEqual([0, 1, 2]);
    expect(who(9000)).toEqual([0]);
    expect(who(20_000)).toEqual([1]);
    expect(who(25_000)).toEqual([0, 1, 2]);
    expect(who(41_000)).toEqual([2]);
    expect(who(43_000)).toEqual([0]);
  });
  it('changes a little before the next person begins, but never while somebody still sings', () => {
    expect(cards.find((c) => c.who[0] === 1)).toMatchObject({ from: 18_000 });
    expect(cards.find((c) => c.who.length === 3 && c.from > 9000)).toMatchObject({ from: 22_500 });
  });
  it('changes at the start of a line that overlaps', () => expect(who(42_499)).toEqual([2]));
  it('is away during an instrumental break', () => {
    expect(who(34_000)).toBeNull();
    expect(who(37_000)).toEqual([2]);
  });
  it('never shows two cards', () => {
    for (let i = 1; i < cards.length; i++)
      expect(cards[i].from).toBeGreaterThanOrEqual(cards[i - 1].to);
  });
  it('announces the next person just before the change', () => {
    const n = next.find((x) => x.who[0] === 1)!;
    expect(n.to).toBe(18_000);
    expect(n.from).toBe(14_000);
    expect(next.some((x) => x.who[0] === 2)).toBe(false);
  });
  it('does not announce when the turn is too short to read it', () => {
    const p = song(line('0', 9000, 9900, 'a'), line('1', 10_000, 12_000, 'b')),
      list = cardsOf(p, ['a', 'b'], 'relay', 30_000).next;
    expect(list[0].to - list[0].from).toBeGreaterThanOrEqual(1200);
    const q = song(
      line('0', 9000, 11_000, 'a'),
      line('1', 11_100, 12_400, 'b'),
      line('2', 12_500, 15_000, 'a'),
    );
    expect(cardsOf(q, ['a', 'b'], 'relay', 30_000).next.map((x) => x.who[0])).toEqual([1]);
  });
  it('moves over the previous card and fades out alone', () => {
    expect(shownAt(cards, 18_100)).toMatchObject({ who: [1], over: [0], alpha: 1 });
    expect(shownAt(cards, 18_600)).toMatchObject({ k: 1, over: null });
    const last = cards[cards.length - 1];
    expect(shownAt(cards, last.to - 100)!.alpha).toBeLessThan(0.5);
  });
  it('leaves out people who are not in the take', () => {
    const c = cardsOf(relay, ['a'], 'relay', END).cards;
    expect(shownAt(c, 20_000)).toBeNull();
    expect(shownAt(c, 13_000)?.who).toEqual([0]);
  });
});
describe('other takes', () => {
  it('shows one singer at the beginning and after long breaks only', () => {
    const p = song(line('0', 12_000, 20_000), line('1', 40_000, 50_000)),
      c = cardsOf(p, ['a'], 'solo', END).cards;
    expect(shownAt(c, 3000)).not.toBeNull();
    expect(shownAt(c, 18_000)).toBeNull();
    expect(shownAt(c, 38_000)).not.toBeNull();
    expect(shownAt(c, 48_000)).toBeNull();
  });
  it('keeps a row while people sing together', () => {
    const p = song(
        line('0', 2000, 5000, 'a'),
        line('1', 5000, 8000, 'b'),
        line('2', 30_000, 32_000, 'a'),
      ),
      c = cardsOf(p, ['a', 'b'], 'group', END).cards;
    expect(shownAt(c, 6000)?.who).toEqual([0, 1]);
    expect(shownAt(c, 20_000)).toBeNull();
    expect(singingAt(p, 'a', 3000)).toBe(true);
    expect(singingAt(p, 'b', 3000)).toBe(false);
  });
  it('works without lyrics', () => {
    const p = song();
    expect(cardsOf(p, ['a'], 'solo', END).cards).toHaveLength(1);
    expect(cardsOf(p, ['a', 'b'], 'group', END).cards).toHaveLength(1);
    expect(cardsOf(p, [], 'relay', END).cards).toEqual([]);
  });
});
describe('title and end', () => {
  it('has a large title only when the intro is long enough', () => {
    expect(introOf(relay, END)).toEqual({ from: 300, to: 7000, big: true });
    expect(introOf(song(line('0', 4000, 6000)), END).big).toBe(false);
    expect(introOf(song(line('0', 9000, 12_000)), END).to).toBeLessThan(9000 - 3400);
  });
  it('puts the scores over the end of the song', () => {
    expect(endFrom(100_000, 160_000)).toBe(150_000);
    expect(endFrom(100_000, 108_000)).toBe(101_000);
    expect(endFrom(100_000, 104_500)).toBe(100_800);
    expect(endFrom(100_000, 101_000)).toBe(98_500);
    expect(endFrom(0, 1000)).toBe(0);
  });
  it('lasts as long at another speed', () =>
    expect((160_000 - endFrom(100_000, 160_000, 1.25)) / 1.25).toBe(10_000));
});
describe('a video that begins in the middle', () => {
  it('shows a small title at once, or a large one in a long break', () => {
    expect(introOf(relay, END, 1, 18_200)).toEqual({ from: 18_500, to: 23_200, big: false });
    expect(introOf(relay, END, 1, 28_000)).toEqual({ from: 28_300, to: 35_000, big: true });
    expect(introOf(relay, END, 2, 18_200).from).toBe(18_800);
  });
  it('lets the card come in after the first frame', () => {
    const { cards, next } = cardsOf(relay, parts, 'relay', END, 1, 19_000);
    expect(shownAt(cards, 19_100)).toBeNull();
    expect(shownAt(cards, 20_500)?.who).toEqual([1]);
    expect(shownAt(cards, 25_000)?.who).toEqual([0, 1, 2]);
    expect([...cards, ...next].every((c) => c.from >= 19_600 && c.to > c.from)).toBe(true);
  });
  it('shows who sings alone', () => {
    const p = song(line('0', 12_000, 20_000), line('1', 40_000, 50_000)),
      c = cardsOf(p, ['a'], 'solo', END, 1, 42_000).cards;
    expect(shownAt(c, 42_100)).toBeNull();
    expect(shownAt(c, 44_000)?.who).toEqual([0]);
    expect(shownAt(c, 49_500)).toBeNull();
  });
  it('keeps the row of people who sing together', () => {
    const p = song(
        line('0', 2000, 5000, 'a'),
        line('1', 5000, 8000, 'b'),
        line('2', 30_000, 34_000, 'a'),
      ),
      c = cardsOf(p, ['a', 'b'], 'group', END, 1, 31_000).cards;
    expect(c).toHaveLength(1);
    expect(c[0].from).toBe(31_600);
  });
});
describe('score while singing', () => {
  const s = {
      total: 80,
      lines: [
        ['0', 90, 'perfect'],
        ['1', 95, 'perfect'],
        ['2', 55, 'good'],
      ].map(([line_id, score, judge]) => ({ line_id, score, judge })),
    } as unknown as ScoreResult,
    m = marksOf(s, relay);
  it('appears after the first line and ends at the total', () => {
    expect(scoreAt(m, 14_000)).toBeNull();
    expect(scoreAt(m, 15_600)).toBeCloseTo(90, 5);
    expect(scoreAt(m, 50_000)).toBeCloseTo(80, 5);
  });
  it('counts perfect lines in a row', () => expect(m.map((x) => x.run)).toEqual([1, 2, 0]));
  it('is empty without a score', () => {
    expect(marksOf(null, relay)).toEqual([]);
    expect(scoreAt([], 5)).toBeNull();
  });
});
