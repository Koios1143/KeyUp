import { describe, expect, it } from 'vitest';
import type { Chart, Line, Note, Part, Technique, TechniqueHit } from '@/lib/api/types';
import { canBreak, countdown, fillX, karaokeSlots, wrap } from './lyrics';
import { OctaveFold, Track } from './hits';
import { above, interlude, lineTimed, prepare, skippable, visibleNotes } from './prepare';

const line = (id: string, a: number, b: number, part: Part = 'a', background = false): Line => ({
  id,
  start_ms: a,
  end_ms: b,
  part,
  background,
  tokens: [{ text: id, start_ms: a, end_ms: b, confidence: 1 }],
  translations: {},
  origin: 'user',
  confidence: 1,
});
const note = (a: number, b: number, midi = 60, part: Part = 'a'): Note => ({
  start_ms: a,
  end_ms: b,
  midi,
  part,
  confidence: 1,
});
const chart = (lines: Line[], notes: Note[] = [], offset_ms = 0): Chart => ({
  version: 1,
  song_id: 's',
  lines,
  notes,
  offset_ms,
  beats_ms: [],
  downbeats_ms: [],
});

describe('chart windowing', () => {
  it('returns every note that touches the window, including long ones that started earlier', () => {
    const p = prepare(
      chart(
        [],
        [note(0, 9000), note(1000, 1200), note(5000, 5200), note(8000, 8100), note(12000, 12500)],
      ),
    );
    const [i, j] = visibleNotes(p, 7000, 9000),
      got = p.notes
        .slice(i, j)
        .filter((n) => n.end_ms > 7000)
        .map((n) => n.start_ms);
    expect(got).toEqual([0, 8000]);
    expect(visibleNotes(p, 13000, 20000)).toEqual([5, 5]);
  });
  it('matches a brute force search on random charts', () => {
    let s = 7;
    const r = () => (s = (s * 16807) % 2147483647) / 2147483647;
    for (let k = 0; k < 40; k++) {
      const notes = Array.from({ length: 80 }, () => {
          const a = Math.round(r() * 60000);
          return note(a, a + 50 + Math.round(r() * 4000));
        }),
        p = prepare(chart([], notes)),
        from = r() * 60000,
        to = from + r() * 8000,
        [i, j] = visibleNotes(p, from, to);
      const want = p.notes.filter((n) => n.end_ms > from && n.start_ms <= to);
      expect(p.notes.slice(i, j).filter((n) => n.end_ms > from)).toEqual(want);
    }
  });
  it('binary search', () => {
    expect(above([1, 2, 2, 5], 2)).toBe(3);
    expect(above([], 2)).toBe(0);
  });
  it('leaves out notes away from the lyrics, unless there are no lyrics to go by', () => {
    const away = note(5000, 6000),
      on = note(1000, 2000),
      notes = (...l: Line[]) => prepare(chart(l, [on, away])).notes.map((n) => n.start_ms);
    expect(notes(line('x', 1000, 2000))).toEqual([1000]);
    expect(notes()).toEqual([1000, 5000]);
    expect(notes(line('x', 1000, 2000), line('y', 0, 0))).toEqual([1000, 5000]);
  });
  it('applies the user offset once', () => {
    const p = prepare(chart([line('x', 1000, 2000)], [note(1000, 2000)], 250));
    expect(p.lines[0].start_ms).toBe(1250);
    expect(p.lines[0].tokens[0].end_ms).toBe(2250);
    expect(p.notes[0].start_ms).toBe(1250);
    expect(p.chart.offset_ms).toBe(0);
  });
});

describe('two line layout', () => {
  const p = prepare(
    chart([
      line('a', 10000, 13000),
      line('b', 13200, 16000),
      line('c', 16200, 19000),
      line('d', 30000, 33000),
      line('e', 33100, 35000),
    ]),
  );
  const at = (t: number) =>
    karaokeSlots(p, t)
      .filter((s) => s.alpha > 0.5)
      .map((s) => `${s.line.id}${s.slot}`)
      .sort();
  it('hides lyrics until shortly before the first line', () => {
    expect(at(5000)).toEqual([]);
    expect(at(7500)).toEqual(['a0', 'b1']);
  });
  it('replaces the finished line while the other one is sung', () => {
    expect(at(12000)).toEqual(['a0', 'b1']);
    expect(at(14500)).toEqual(['b1', 'c0']);
  });
  it('clears the screen in an interlude and restarts at the top', () => {
    expect(at(22000)).toEqual([]);
    expect(at(29000)).toEqual(['d0', 'e1']);
  });
  it('never shows two lines in the same slot', () => {
    for (let t = 0; t < 40000; t += 50) {
      const s = karaokeSlots(p, t).map((x) => x.slot);
      expect(new Set(s).size).toBe(s.length);
    }
  });
  it('always shows the line being sung', () => {
    for (const l of p.lines)
      for (let t = l.start_ms; t < l.end_ms; t += 100)
        expect(karaokeSlots(p, t).some((s) => s.line === l && s.alpha === 1)).toBe(true);
  });
  it('gives overlapping duet lines their own rows', () => {
    const q = prepare(
      chart([
        line('a', 0, 4000),
        line('b', 1000, 5000, 'b'),
        line('c', 2000, 6000, 'c'),
        line('d', 6100, 8000),
      ]),
    );
    expect(q.lines.map((l) => l.slot)).toEqual([0, 1, 2, 0]);
  });
  it('attaches background vocals to the line they accompany', () => {
    const q = prepare(
      chart([line('a', 0, 4000), line('ooh', 3500, 5000, 'a', true), line('b', 4500, 7000)]),
    );
    expect(q.lines.map((l) => l.id)).toEqual(['a', 'b']);
    expect(q.lines[0].under.map((l) => l.id)).toEqual(['ooh']);
  });
  it('keeps the next line on top: the upper row waits until the lower line has begun', () => {
    const q = prepare(
        chart([
          line('a', 10000, 12000),
          line('b', 14500, 16000),
          line('c', 16500, 19000),
          line('d', 19200, 21000),
        ]),
      ),
      rows = (t: number) =>
        karaokeSlots(q, t)
          .filter((s) => s.alpha > 0.5)
          .map((s) => `${s.line.id}${s.slot}`)
          .sort();
    expect(rows(11000)).toEqual(['a0', 'b1']);
    expect(rows(13500)).toEqual(['b1']);
    expect(rows(14400)).toEqual(['b1']);
    expect(rows(14800)).toEqual(['b1', 'c0']);
    expect(rows(17000)).toEqual(['c0', 'd1']);
  });
  it('keeps a line until its background vocals are over', () => {
    const q = prepare(
        chart([
          line('a', 10000, 13000),
          line('ooh', 13000, 16000, 'a', true),
          line('b', 16000, 19000),
          line('ah', 19000, 22000, 'a', true),
        ]),
      ),
      rows = (t: number) =>
        karaokeSlots(q, t)
          .filter((s) => s.alpha > 0.5)
          .map((s) => s.line.id);
    expect(rows(15900)).toEqual(['a', 'b']);
    expect(rows(21900)).toEqual(['b']);
    expect(rows(23500)).toEqual([]);
  });
  it('reports intro and interlude', () => {
    expect(interlude(p, 100)).toEqual({ start: 0, end: 10000, intro: true });
    expect(interlude(p, 25000)).toEqual({ start: 19000, end: 30000, intro: false });
    expect(interlude(p, 12000)).toBeNull();
    expect(interlude(p, 36000)).toBeNull();
  });
});

describe('spoken lines', () => {
  const talk = { ...line('rap', 3000, 5000), spoken: true },
    p = prepare(
      chart(
        [line('a', 0, 2000), talk],
        [
          { ...note(0, 1000, 60), line: 0 },
          { ...note(3000, 3400, 50), line: 1 },
        ],
      ),
    );
  it('have no notes, but are known', () => {
    expect(p.notes.map((n) => n.start_ms)).toEqual([0]);
    expect(p.said).toEqual([[3000, 5000]]);
    expect(p.lines).toHaveLength(2);
  });
  it('do not draw the voice', () => {
    const k = new Track('a', 'a', p);
    k.push(
      Array.from({ length: 200 }, (_, i) => ({
        t_ms: 3000 + i * 10,
        midi: 50 + (i % 7),
        confidence: 0.9,
        rms_db: -20,
      })),
      0,
    );
    expect(k.trail.every((x) => Number.isNaN(x.m))).toBe(true);
  });
});

describe('fill', () => {
  const cells = [
    { a: 100, b: 200, x0: 0, x1: 10 },
    { a: 300, b: 500, x0: 10, x1: 40 },
  ];
  it('follows tokens and waits in gaps', () => {
    expect([0, 100, 150, 250, 400, 900].map((t) => fillX(cells, t))).toEqual([0, 0, 5, 10, 25, 40]);
  });
  it('never moves backwards', () => {
    let last = 0;
    for (let t = 0; t < 700; t += 3) {
      const x = fillX(cells, t);
      expect(x).toBeGreaterThanOrEqual(last);
      last = x;
    }
  });
  it('counts down only after a real gap', () => {
    expect(countdown(10000, 8500, 8000).dots).toBe(2);
    expect(countdown(10000, 9900, 8000).dots).toBe(1);
    expect(countdown(10000, 8500, 900).dots).toBe(0);
    expect(countdown(10000, 5000, 8000).dots).toBe(0);
    expect(countdown(10000, 7000, 8000, 0.5).dots).toBe(0);
  });
});

describe('wrapping', () => {
  const px = (n: number, w = 10, breakable = true) =>
    Array.from({ length: n }, () => ({ width: w, breakable }));
  it('keeps short lines on one row', () => {
    expect(wrap(px(5), 100)).toEqual({ rows: [[0, 5]], scale: 1 });
  });
  it('shrinks slightly before wrapping', () => {
    const r = wrap(px(12), 100);
    expect(r.rows.length).toBe(1);
    expect(r.scale).toBeCloseTo(100 / 120);
  });
  it('splits evenly', () => {
    expect(wrap(px(16), 100)).toEqual({
      rows: [
        [0, 8],
        [8, 16],
      ],
      scale: 1,
    });
  });
  it('only breaks where allowed and shrinks when it must', () => {
    const p = px(16).map((x, i) => ({ ...x, breakable: i === 3 })),
      r = wrap(p, 100);
    expect(r.rows).toEqual([
      [0, 4],
      [4, 16],
    ]);
    expect(r.scale).toBeCloseTo(100 / 120);
  });
  it('fits whatever happens', () => {
    for (let n = 1; n < 60; n += 3)
      for (const max of [40, 90, 200]) {
        const p = px(n, 7 + (n % 5)),
          r = wrap(p, max, 0.8, 2);
        expect(r.rows[0][0]).toBe(0);
        expect(r.rows[r.rows.length - 1][1]).toBe(n);
        for (const [a, b] of r.rows)
          expect((b - a) * (7 + (n % 5)) * r.scale).toBeLessThanOrEqual(max + 0.01);
      }
  });
  it('respects words and Japanese line-start rules', () => {
    expect(canBreak('riv', 'er ')).toBe(false);
    expect(canBreak('river ', 'runs')).toBe(true);
    expect(canBreak('走', '以')).toBe(true);
    expect(canBreak('か', 'っ')).toBe(false);
    expect(canBreak('夜', '。')).toBe(false);
    expect(canBreak('。', '明')).toBe(true);
  });
});

describe('singer track', () => {
  const p = prepare(chart([], [note(0, 1000, 60), note(1000, 2000, 67)])),
    frames = (from: number, to: number, midi: number | null) =>
      Array.from({ length: (to - from) / 10 }, (_, i) => ({
        t_ms: from + i * 10,
        midi,
        confidence: 0.9,
        rms_db: -20,
      }));
  it('colours notes sung an octave lower', () => {
    const k = new Track('a', 'a', p);
    k.push(frames(0, 1000, 48), 0);
    const h = k.hits.get(p.notes[0])!;
    expect(h[0].b - h[0].a).toBeGreaterThan(950);
    expect(h[0].c).toBe(1);
  });
  it('takes the key change out before drawing', () => {
    const k = new Track('a', 'a', p);
    k.push(frames(0, 500, 63), 3);
    expect(k.trail[k.trail.length - 1].m).toBe(60);
  });
  it('ignores wrong notes and silence', () => {
    const k = new Track('a', 'a', p);
    k.push(frames(0, 500, 63), 0);
    k.push(frames(500, 1000, null), 0);
    expect(k.hits.size).toBe(0);
  });
  it('keeps earlier hits when a loop starts again', () => {
    const k = new Track('a', 'a', p);
    k.push(frames(0, 1000, 60), 0);
    k.push(frames(1000, 2000, 67), 0);
    expect(k.hits.size).toBe(2);
    k.push(frames(1000, 1050, null), 0);
    expect([...k.hits.keys()]).toEqual([p.notes[0]]);
  });
  it('does not draw short slips to another octave', () => {
    const k = new Track('a', 'a', p),
      f = frames(0, 1000, 60).map((x, i) =>
        i % 25 === 10 || i % 25 === 11 ? { ...x, midi: 48 } : i === 60 ? { ...x, midi: 79 } : x,
      );
    k.push(f, 0);
    const drawn = k.trail.map((x) => x.m).filter((m) => !Number.isNaN(m));
    expect(drawn.every((m) => m === 60)).toBe(true);
    expect(drawn.length).toBeGreaterThan(80);
  });
  it('draws a voice from its first moment once it is sure', () => {
    const k = new Track('a', 'a', p);
    k.push(frames(0, 20, 60), 0);
    expect(k.trail.every((x) => Number.isNaN(x.m))).toBe(true);
    k.push(frames(20, 100, 60), 0);
    expect(k.trail.every((x) => x.m === 60)).toBe(true);
  });
  it('follows a real change of octave', () => {
    const k = new Track('a', 'a', p);
    k.push(frames(0, 500, 60), 0);
    k.push(frames(500, 900, 72), 0);
    expect(k.trail.every((x) => x.m === 60)).toBe(true);
  });
  it('does not flip octaves on a single stray frame', () => {
    const f = new OctaveFold();
    f.push(48, 60, 10);
    expect(f.octave).toBe(1);
    f.push(72, 60, 10);
    expect(f.octave).toBe(1);
    for (let i = 0; i < 15; i++) f.push(72, 60, 10);
    expect(f.octave).toBe(-1);
  });
});

describe('one voice for two parts', () => {
  const at = (n: Note, l: number): Note => ({ ...n, line: l }),
    sing = (k: Track, l: { from: number; to: number; midi: number | null }[]) =>
      l.forEach((x) =>
        k.push(
          Array.from({ length: (x.to - x.from) / 10 }, (_, i) => ({
            t_ms: x.from + i * 10,
            midi: x.midi,
            confidence: 0.9,
            rms_db: -20,
          })),
          0,
        ),
      );
  // Two simultaneous lines: A sings 60, 62 and B sings 50, 53, 51 with a different rhythm; the
  // third line is solo.
  const p = prepare(
      chart(
        [line('A', 0, 2000), line('B', 100, 1900, 'b'), line('C', 2000, 3000)],
        [
          at(note(0, 1000, 60), 0),
          at(note(1000, 2000, 62), 0),
          at(note(100, 600, 50, 'b'), 1),
          at(note(700, 1200, 53, 'b'), 1),
          at(note(1300, 1900, 51, 'b'), 1),
          at(note(2000, 3000, 60), 2),
        ],
      ),
    ),
    of = (part: Part) => p.notes.filter((n) => n.part === part && n.line !== 2);
  it("knows which lines get in each other's way", () => {
    expect(p.rivals.size).toBe(5);
    expect(p.rivals.get(of('a')[0])!.others).toEqual([of('b')]);
    expect(p.rivals.has(p.notes.find((n) => n.line === 2)!)).toBe(false);
  });
  it('colours the notes that are sung, in the right octave', () => {
    const a = new Track('a', 'all', p);
    sing(a, [
      { from: 0, to: 1000, midi: 60 },
      { from: 1000, to: 2000, midi: 62 },
    ]);
    expect([...a.hits.keys()]).toEqual(of('a'));
    for (const n of of('a')) {
      const h = a.hits.get(n)!;
      expect(h[h.length - 1].b - h[0].a).toBeGreaterThan(950);
    }
    const b = new Track('a', 'all', p);
    sing(b, [
      { from: 0, to: 100, midi: null },
      { from: 100, to: 650, midi: 50 },
      { from: 650, to: 1250, midi: 53 },
      { from: 1250, to: 1900, midi: 51 },
    ]);
    expect([...b.hits.keys()]).toEqual(of('b'));
    expect(b.trail.filter((x) => !Number.isNaN(x.m)).every((x) => x.m < 55)).toBe(true);
  });
  it('does not call the other line missed', () => {
    const k = new Track('a', 'all', p);
    sing(k, [
      { from: 0, to: 1000, midi: 60 },
      { from: 1000, to: 2000, midi: 62 },
    ]);
    expect(of('b').every((n) => k.elsewhere(n))).toBe(true);
    expect(of('a').some((n) => k.elsewhere(n))).toBe(false);
    const none = new Track('a', 'all', p);
    sing(none, [{ from: 0, to: 2000, midi: null }]);
    expect(p.notes.some((n) => none.elsewhere(n))).toBe(false);
    const own = new Track('a', 'a', p);
    sing(own, [{ from: 0, to: 1000, midi: 50 }]);
    expect(p.notes.some((n) => own.elsewhere(n))).toBe(false);
  });
  it('excuses only the notes that touch when two lines hardly overlap', () => {
    const q = prepare(
      chart(
        [line('A', 0, 3000), line('B', 2600, 6000, 'b')],
        [
          at(note(0, 2000, 60), 0),
          at(note(2000, 3000, 62), 0),
          at(note(2600, 3600, 55, 'b'), 1),
          at(note(3600, 6000, 57, 'b'), 1),
        ],
      ),
    );
    expect([...q.rivals.keys()].map((n) => n.midi).sort()).toEqual([55, 62]);
  });
  it('treats two melodies inside one shared line as two', () => {
    const q = prepare(
        chart(
          [line('AB', 0, 2000, 'all'), line('C', 2000, 3000, 'all')],
          [
            at(note(0, 1000, 60), 0),
            at(note(1000, 2000, 62), 0),
            at(note(0, 1000, 65, 'b'), 0),
            at(note(1000, 2000, 62, 'b'), 0),
            at(note(2000, 3000, 60), 1),
          ],
        ),
      ),
      by = (x: Part) => q.notes.filter((n) => n.part === x && n.line === 0);
    expect(q.rivals.size).toBe(4);
    expect(q.rivals.get(by('a')[1])).toEqual({ own: by('a'), others: [by('b')] });
  });
  it('leaves unison and songs without overlap alone', () => {
    expect(
      prepare(
        chart(
          [line('A', 0, 2000), line('B', 0, 2000, 'b')],
          [at(note(0, 2000, 60), 0), at(note(0, 2000, 72, 'b'), 1)],
        ),
      ).rivals.size,
    ).toBe(0);
    expect(
      prepare(
        chart(
          [line('A', 0, 1000), line('B', 1000, 2000, 'b')],
          [at(note(0, 1000, 60), 0), at(note(1000, 2000, 65, 'b'), 1)],
        ),
      ).rivals.size,
    ).toBe(0);
  });
});

describe('lyrics without word timing', () => {
  const line = (id: string, start_ms: number, end_ms: number, text: string): Line => ({
    id,
    start_ms,
    end_ms,
    part: 'all',
    background: false,
    translations: {},
    origin: 'lrclib',
    confidence: 1,
    tokens: [{ text, start_ms, end_ms, confidence: 1 }],
  });
  const chart = (lines: Line[], offset_ms = 0): Chart => ({
    version: 1,
    song_id: 's',
    lines,
    notes: [],
    offset_ms,
    beats_ms: [],
    downbeats_ms: [],
  });
  it('lights a whole line at its start and fills in the missing end', () => {
    const p = prepare(
      chart(
        [
          line('1', 1000, 1000, '今天的風很大'),
          line('2', 5000, 5000, 'Paper lights along'),
          line('3', 60000, 60000, '結束'),
        ],
        200,
      ),
    );
    expect(p.text).toBeNull();
    expect(p.lines.map((l) => [l.start_ms, l.end_ms])).toEqual([
      [1200, 5150],
      [5200, 13200],
      [60200, 65150],
    ]);
    expect(p.lines[0].tokens.map((k) => k.text)).toEqual([...'今天的風很大']);
    expect(p.lines[1].tokens.map((k) => k.text)).toEqual(['Paper ', 'lights ', 'along']);
    expect(p.lines[0].tokens.every((k) => k.start_ms === 1200 && k.end_ms === 1200)).toBe(true);
  });
  it('keeps word timing where it exists', () => {
    const l = line('1', 0, 1000, '好');
    expect(lineTimed(l)).toBe(false);
    expect(
      lineTimed({
        ...l,
        tokens: [
          { ...l.tokens[0], end_ms: 400 },
          { ...l.tokens[0], start_ms: 400 },
        ],
      }),
    ).toBe(false);
  });
  it('returns plain lyrics as text, without timed lines', () => {
    const p = prepare(chart([line('1', 0, 0, '第一句'), line('2', 0, 0, '第二句')]));
    expect(p.lines).toEqual([]);
    expect(p.text).toHaveLength(2);
    expect(interlude(p, 1000)).toBeNull();
  });
});

describe('skipping the parts nobody sings', () => {
  const p = prepare(
      chart([line('1', 20000, 22000), line('2', 23000, 25000), line('3', 45000, 48000)]),
    ),
    at = (t: number, rate = 1) => skippable(p, t, rate, 70000);
  it('leaves four seconds before the next line', () => {
    expect(at(0)).toEqual({ kind: 'intro', to: 16000 });
    expect(at(30000)).toEqual({ kind: 'interlude', to: 41000 });
  });
  it('keeps four real seconds at any speed', () => {
    expect(at(0, 0.5)?.to).toBe(18000);
    expect(at(0, 1.5)?.to).toBe(14000);
  });
  it('goes to the end after the last line', () =>
    expect(at(50000)).toEqual({ kind: 'outro', to: 70000 }));
  it('waits for the end of a line, and never appears while someone sings', () => {
    expect(at(21000)).toBeNull();
    expect(at(22500)).toBeNull();
    expect(at(25500)).toBeNull();
    expect(at(48500)).toBeNull();
    expect(at(26100)?.kind).toBe('interlude');
  });
  it('is not offered for a few seconds', () => {
    expect(at(14000)).toBeNull();
    expect(at(68000)).toBeNull();
  });
  it('counts backing vocals between two lines', () => {
    const q = prepare(
      chart([line('1', 0, 2000), line('2', 12000, 14000, 'a', true), line('3', 30000, 31000)]),
    );
    expect(skippable(q, 4000, 1, 40000)?.to).toBe(8000);
  });
  it('does nothing without timed lyrics', () => {
    expect(skippable(prepare(chart([])), 0, 1, 70000)).toBeNull();
    expect(skippable(prepare(chart([line('1', 0, 0), line('2', 0, 0)])), 0, 1, 70000)).toBeNull();
  });
});

describe('techniques found while singing', () => {
  const hit = (kind: Technique, start_ms: number, end_ms: number): TechniqueHit => ({
      kind,
      start_ms,
      end_ms,
    }),
    track = () => new Track('a', 'a', prepare(chart([], [note(0, 5000)]))),
    kinds = (k: Track) => k.marks.map((m) => m.kind);
  it('counts each one once, in order, and leaves out long notes', () => {
    const k = track();
    k.mark([hit('fall', 3000, 3200), hit('hold', 0, 2000)]);
    k.mark([hit('vibrato', 1000, 1800)]);
    k.mark([hit('fall', 3060, 3200)]);
    expect(kinds(k)).toEqual(['vibrato', 'fall']);
  });
  it('forgets the ones that will be sung again', () => {
    const k = track();
    k.mark([hit('scoop', 100, 300), hit('vibrato', 1000, 1800), hit('fall', 3000, 3200)]);
    k.clearFrom(1500);
    expect(kinds(k)).toEqual(['scoop']);
    k.mark([hit('vibrato', 1000, 1800)]);
    expect(kinds(k)).toEqual(['scoop', 'vibrato']);
  });
  it('keeps them when a part nobody sings is skipped', () => {
    const k = track();
    k.mark([hit('scoop', 100, 300)]);
    k.clearFrom(60000);
    expect(kinds(k)).toEqual(['scoop']);
  });
});
