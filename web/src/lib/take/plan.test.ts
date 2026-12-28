import { describe, expect, it } from 'vitest';
import type { Chart, Line, Note } from '@/lib/api/types';
import { applyPlan } from './plan';

const line = (i: number, o: Partial<Line> = {}): Line => ({
  id: `l${i}`,
  start_ms: i * 4000,
  end_ms: i * 4000 + 3000,
  part: 'a',
  background: false,
  tokens: [],
  translations: {},
  origin: 'user',
  confidence: 1,
  ...o,
});
const note = (start_ms: number, l: number | null): Note => ({
  start_ms,
  end_ms: start_ms + 500,
  midi: 60,
  part: 'a',
  line: l,
  token: null,
  confidence: 1,
});
const chart = (): Chart => ({
  version: 1,
  song_id: 's',
  lines: [line(0), line(1), line(2)],
  notes: [note(0, 0), note(4000, null), note(8000, 2)],
  offset_ms: 0,
  beats_ms: [],
  downbeats_ms: [],
});

describe('relay plan', () => {
  it('gives every line and its notes to a singer', () => {
    const c = applyPlan(chart(), 'ha*');
    expect(c.lines.map((l) => l.part)).toEqual(['h', 'a', 'all']);
    expect(c.notes.map((n) => n.part)).toEqual(['h', 'a', 'all']);
  });
  it('does not change the chart it was given', () => {
    const c = chart();
    applyPlan(c, 'bbb');
    expect(c).toEqual(chart());
  });
  it('is ignored when it does not fit the lyrics', () => {
    const c = chart();
    for (const p of [null, undefined, '', 'ab', 'abcd', 'ab?']) expect(applyPlan(c, p)).toBe(c);
  });
  it('skips backing lines for notes without a line', () => {
    const c = {
      ...chart(),
      lines: [line(0, { background: true, end_ms: 9000 }), line(1), line(2)],
    };
    expect(applyPlan(c, 'abc').notes[1].part).toBe('b');
  });
});
