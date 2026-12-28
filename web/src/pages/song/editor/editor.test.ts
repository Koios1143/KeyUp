import { describe, expect, it } from 'vitest';
import type { Chart, F0Track, LyricConflict } from '@/lib/api/types';
import { fingerprint } from './draft';
import { History } from './history';
import { action, SHEET } from './keys';
import * as L from './lyrics';
import {
  difference,
  doubtful,
  flatten,
  fromChart,
  lineText,
  problems,
  toChart,
  untimed,
  type Doc,
} from './model';
import * as N from './notes';
import { columns, compute, fromRms } from './peaks';
import { TapSession } from './tap';
import { edges, firstVisible, fit, gridAt, longest, msOf, snap, xOf, zoomAt } from './time';
import { diffText, segment, tokenize } from './tokenize';
import { sniff, trust } from './words';
import copy from '@/lib/i18n/zh-Hant/editor';

const tok = (text: string, a: number, b: number) => ({
  text,
  start_ms: a,
  end_ms: b,
  ruby: null,
  roman: null,
  confidence: 0.9,
});
const line = (id: string, a: number, words: string[], len = 300, over = {}) => ({
  id,
  start_ms: a,
  end_ms: a + words.length * len,
  part: 'a' as const,
  background: false,
  translations: {},
  origin: 'lrclib' as const,
  confidence: 0.9,
  tokens: words.map((w, i) => tok(w, a + i * len, a + (i + 1) * len)),
  ...over,
});
const chart = (): Chart => {
  const lines = [
    line('l1', 1000, ['燈', '亮', '著']),
    line('l2', 3000, ['go ', 'home ', 'now']),
    line('l3', 5000, ['唱', '歌'], 400),
    line('b1', 3100, ['ah'], 500, { background: true, part: 'b' }),
  ].sort((a, b) => a.start_ms - b.start_ms);
  const notes = lines
    .filter((l) => !l.background)
    .flatMap((l) =>
      l.tokens.map((t, k) => ({
        start_ms: t.start_ms + 10,
        end_ms: t.end_ms - 10,
        midi: 60 + k * 2,
        part: 'a' as const,
        line: lines.indexOf(l),
        token: k,
        confidence: 0.8,
      })),
    );
  return {
    version: 1,
    song_id: 's',
    lines,
    notes,
    offset_ms: 0,
    beats_ms: Array.from({ length: 20 }, (_, i) => i * 500),
    downbeats_ms: [],
  };
};
const doc = () => fromChart(chart()),
  at = (d: Doc, id: string) => d.lines.find((l) => l.id === id)!;
const times = (d: Doc, id: string) => at(d, id).tokens.map((t) => [t.start_ms, t.end_ms]);
const freeze = <T>(o: T): T => {
  if (o && typeof o === 'object' && !Object.isFrozen(o)) {
    Object.freeze(o);
    Object.values(o).forEach(freeze);
  }
  return o;
};
const ok = (d: Doc) => expect(problems(d)).toEqual([]);

describe('heard', () => {
  it('選取的優先，否則是這段時間裡的', () => {
    const d = { ...doc(), offset_ms: 200 },
      l2 = d.notes.filter((n) => n.line === 'l2'),
      a = at(d, 'l2'),
      span = { a: a.start_ms + 200, b: a.end_ms + 200 };
    expect(N.heard(d, new Set([d.notes[0].id]), span)).toEqual([d.notes[0]]);
    expect(N.heard(d, new Set(), span)).toEqual(l2);
    expect(N.heard(d, new Set(), null)).toEqual([]);
  });
});

describe('model', () => {
  it('round-trips an untouched chart exactly', () => {
    const c = chart();
    expect(toChart(fromChart(c), 's', 1)).toEqual(c);
  });
  it('repairs overlapping and unsorted input', () => {
    const c = chart();
    c.lines.reverse();
    c.lines[3].tokens[1].start_ms = 1100;
    c.lines[3].end_ms = 1200;
    const d = fromChart(c);
    ok(d);
    expect(d.lines.map((l) => l.id)).toEqual(['l1', 'l2', 'b1', 'l3']);
  });
  it('keeps note links after lines are reordered', () => {
    const c = chart();
    c.lines.reverse();
    c.notes.forEach((n) => (n.line = 3 - n.line!));
    const o = toChart(fromChart(c), 's', 1);
    for (const n of o.notes) {
      const t = o.lines[n.line!].tokens[n.token!];
      expect(n.start_ms).toBe(t.start_ms + 10);
    }
  });
  it('counts differences', () => {
    const a = doc(),
      b = L.setText(a, 'l1', '燈亮了');
    expect(difference(a, b)).toEqual({ lines: 1, notes: 0 });
    expect(difference(a, N.deleteNotes(a, [a.notes[0].id]))).toEqual({ lines: 0, notes: 1 });
  });
});

describe('tokenize', () => {
  it('splits by script', () => {
    expect(tokenize('末班車，走了')).toEqual(['末', '班', '車，', '走', '了']);
    expect(tokenize("Don't stop  me now!")).toEqual(["Don't ", 'stop ', 'me ', 'now!']);
    expect(tokenize('きょうは「夜」だ')).toEqual(['きょ', 'う', 'は', '「夜」', 'だ']);
    expect(tokenize('（和聲）啦')).toEqual(['（和', '聲）', '啦']);
    expect(tokenize('한밤 love')).toEqual(['한', '밤 ', 'love']);
    expect(tokenize('  ')).toEqual([]);
  });
  it('never loses characters', () => {
    for (const s of ['a「b」c', '…啊', '♪ la la ♪', 'ーあ', '«oui»'])
      expect(tokenize(s).join('')).toBe(s);
  });
  it('keeps syllables outside the edit', () => {
    expect(segment(['beau', 'ti', 'ful ', 'day'], 'beautiful days')).toEqual([
      'beau',
      'ti',
      'ful ',
      'days',
    ]);
    expect(segment(['go ', 'home'], 'go homes')).toEqual(['go ', 'homes']);
    expect(segment(['燈', '亮', '著'], '燈很亮著')).toEqual(['燈', '很', '亮', '著']);
  });
  it('marks differences', () => {
    const [a, b] = diffText('等你回來', '等妳回來');
    expect(a).toEqual([
      { text: '等', same: true },
      { text: '你', same: false },
      { text: '回來', same: true },
    ]);
    expect(b[1]).toEqual({ text: '妳', same: false });
  });
});

describe('token timing', () => {
  it('slips a shared boundary without moving anything else', () => {
    const d = doc(),
      t = at(d, 'l1').tokens[0],
      r = L.moveEdge(d, 'l1', t.id, 'end', 1400);
    expect(times(r, 'l1')).toEqual([
      [1000, 1400],
      [1400, 1600],
      [1600, 1900],
    ]);
    ok(r);
  });
  it('dragging a start equals dragging the previous end', () => {
    const d = doc(),
      T = at(d, 'l1').tokens;
    expect(times(L.moveEdge(d, 'l1', T[1].id, 'start', 1250), 'l1')).toEqual(
      times(L.moveEdge(d, 'l1', T[0].id, 'end', 1250), 'l1'),
    );
  });
  it('ripples the rest of the line', () => {
    const d = doc(),
      t = at(d, 'l1').tokens[0],
      r = L.moveEdge(d, 'l1', t.id, 'end', 1450, true);
    expect(times(r, 'l1')).toEqual([
      [1000, 1450],
      [1450, 1750],
      [1750, 2050],
    ]);
    expect(at(r, 'l1').end_ms).toBe(2050);
  });
  it('stops at the neighbouring line and at the minimum length', () => {
    const d = doc(),
      T = at(d, 'l1').tokens;
    expect(times(L.moveEdge(d, 'l1', T[2].id, 'end', 99999), 'l1')[2]).toEqual([1600, 3000]);
    expect(times(L.moveEdge(d, 'l1', T[0].id, 'end', 99999, true), 'l1')[2][1]).toBe(3000);
    expect(times(L.moveEdge(d, 'l1', T[0].id, 'end', 0), 'l1')[0]).toEqual([1000, 1020]);
  });
  it('moves a token between its neighbours', () => {
    const d = doc(),
      T = at(d, 'l1').tokens;
    expect(times(L.moveToken(d, 'l1', T[1].id, 100), 'l1')).toEqual([
      [1000, 1400],
      [1400, 1700],
      [1700, 1900],
    ]);
    ok(L.moveToken(d, 'l1', T[1].id, 5000));
    ok(L.moveToken(d, 'l1', T[0].id, -5000));
  });
  it('moves lines with their notes, never across others', () => {
    const d = doc(),
      r = L.moveLines(d, ['l1'], 500, true);
    expect(at(r, 'l1').start_ms).toBe(1500);
    expect(r.notes[0].start_ms).toBe(1510);
    expect(at(L.moveLines(d, ['l1'], 9e5), 'l1').end_ms).toBe(3000);
    expect(at(L.moveLines(d, ['l1', 'l2', 'l3', 'b1'], -9e5), 'l1').start_ms).toBe(0);
  });
  it('spreads evenly', () => {
    const d = doc(),
      r = L.spread(L.moveEdge(d, 'l1', at(d, 'l1').tokens[0].id, 'end', 1500), 'l1');
    expect(times(r, 'l1')).toEqual([
      [1000, 1300],
      [1300, 1600],
      [1600, 1900],
    ]);
  });
  it('aligns tokens to their notes', () => {
    const d = doc(),
      r = L.alignToNotes(d, 'l1');
    expect(times(r, 'l1')).toEqual([
      [1010, 1290],
      [1310, 1590],
      [1610, 1890],
    ]);
    ok(r);
  });
});

describe('text edits', () => {
  it('keeps timing for a same-length fix and drops the stale reading', () => {
    let d = doc();
    d = L.setToken(d, 'l1', at(d, 'l1').tokens[2].id, { ruby: 'ㄓㄜ˙' });
    const r = L.setText(d, 'l1', '燈亮了');
    expect(times(r, 'l1')).toEqual(times(d, 'l1'));
    expect(at(r, 'l1').tokens[2]).toMatchObject({
      text: '了',
      ruby: null,
      id: at(d, 'l1').tokens[2].id,
    });
    expect(at(r, 'l1').origin).toBe('user');
  });
  it('makes room for inserted characters without moving the others', () => {
    const d = doc(),
      r = L.setText(d, 'l1', '燈還亮著');
    expect(times(r, 'l1')).toEqual([
      [1000, 1150],
      [1150, 1300],
      [1300, 1600],
      [1600, 1900],
    ]);
    ok(r);
    const s = L.setText(d, 'l1', '啊燈亮著');
    expect(times(s, 'l1')[0]).toEqual([1000, 1150]);
    ok(s);
  });
  it('relinks notes whose token was replaced', () => {
    const d = doc(),
      r = L.setText(d, 'l1', '全部都改掉了');
    ok(r);
    expect(r.notes.filter((n) => n.line === 'l1').every((n) => n.tok !== null)).toBe(true);
  });
  it('ignores empty or unchanged text', () => {
    const d = doc();
    expect(L.setText(d, 'l1', '   ')).toBe(d);
    expect(L.setText(d, 'l2', 'go home now ')).toBe(d);
  });
  it('splits and merges tokens back', () => {
    const d = doc(),
      t = at(d, 'l2').tokens[1],
      s = L.splitToken(d, 'l2', t.id, 2);
    expect(at(s, 'l2').tokens.map((x) => x.text)).toEqual(['go ', 'ho', 'me ', 'now']);
    ok(s);
    const m = L.mergeTokens(
      s,
      'l2',
      at(s, 'l2')
        .tokens.slice(1, 3)
        .map((x) => x.id),
    );
    expect(toChart(m, 's', 1)).toEqual(toChart(d, 's', 1));
    expect(L.splitToken(d, 'l2', t.id, 4)).toBe(d);
  });
  it('splits and merges lines', () => {
    const d = doc(),
      s = L.splitLine(d, 'l1', at(d, 'l1').tokens[1].id);
    expect(s.lines.length).toBe(5);
    ok(s);
    const m = L.mergeLines(s, 'l1');
    expect(toChart(m, 's', 1)).toEqual(toChart(d, 's', 1));
    const e = L.mergeLines(d, 'l2');
    expect(lineText(at(e, 'l2'))).toBe('go home now 唱歌');
    ok(e);
  });
  it('adds a line only where it fits', () => {
    const d = doc();
    expect(L.addLine(d, 1100, '新的一句')!.doc.lines.length).toBe(5);
    ok(L.addLine(d, 1100, '新的一句')!.doc);
    expect(L.addLine(L.moveLines(d, ['l1'], 1080), 2100, '太長太長太長太長')).toBe(null);
  });
  it('unlinks notes when lines or tokens are deleted', () => {
    const d = doc();
    ok(L.deleteLines(d, ['l1']));
    ok(L.deleteTokens(d, 'l1', [at(d, 'l1').tokens[1].id]));
    expect(
      L.deleteTokens(
        d,
        'l1',
        at(d, 'l1').tokens.map((t) => t.id),
      ).lines.length,
    ).toBe(3);
  });
  it('changes part together with linked notes', () => {
    const r = L.setLine(doc(), ['l1'], { part: 'b' });
    ok(r);
    expect(r.notes.filter((n) => n.line === 'l1').every((n) => n.part === 'b')).toBe(true);
  });
});

describe('conflicts', () => {
  const conflict = (o: Partial<LyricConflict>): LyricConflict => ({
    id: 'c1',
    line_id: 'l1',
    start_ms: 1600,
    end_ms: 1900,
    source_text: '著',
    heard_text: '了',
    use_heard: false,
    confidence: 0.6,
    resolved: false,
    ...o,
  });
  const withC = (o: Partial<LyricConflict> = {}) => fromChart(chart(), [conflict(o)]);
  it('replaces only the differing part, and back', () => {
    const d = withC(),
      r = L.resolveConflict(d, 'c1', true, 'lrclib');
    expect(lineText(at(r, 'l1'))).toBe('燈亮了');
    expect(L.pending(r).length).toBe(0);
    const b = L.resolveConflict(r, 'c1', false, 'lrclib');
    expect(lineText(at(b, 'l1'))).toBe('燈亮著');
    ok(b);
  });
  it('keeps the lyric text when the source is chosen', () => {
    const d = withC(),
      r = L.resolveConflict(d, 'c1', false);
    expect(r.lines).toBe(d.lines);
    expect(r.conflicts[0].resolved).toBe(true);
  });
  it('inserts words missing from the source by time', () => {
    const r = L.resolveConflict(
      withC({ source_text: '', heard_text: '還', start_ms: 1300, end_ms: 1300 }),
      'c1',
      true,
    );
    expect(lineText(at(r, 'l1'))).toBe('燈還亮著');
    ok(r);
  });
  it('removes a line the model did not hear', () => {
    const r = L.resolveConflict(withC({ source_text: '燈亮著', heard_text: '' }), 'c1', true);
    expect(r.lines.some((l) => l.id === 'l1')).toBe(false);
    ok(r);
  });
  it('resolves all', () => {
    const d = fromChart(chart(), [
        conflict({}),
        conflict({
          id: 'c2',
          line_id: 'l3',
          source_text: '歌',
          heard_text: '哥',
          start_ms: 5400,
          end_ms: 5800,
        }),
      ]),
      r = L.resolveAll(d, true);
    expect(L.pending(r)).toEqual([]);
    expect(lineText(at(r, 'l3'))).toBe('唱哥');
  });
});

describe('notes', () => {
  const ids = (d: Doc, ...i: number[]) => i.map((k) => d.notes[k].id);
  it('overrides notes it lands on', () => {
    const d = doc(),
      r = N.moveNotes(d, ids(d, 0), 200, 0);
    ok(r);
    expect(r.notes.length).toBe(d.notes.length);
    expect(r.notes[1]).toMatchObject({ start_ms: 1490, end_ms: 1590 });
    expect(N.moveNotes(d, ids(d, 0), 0, 0)).toBe(d);
  });
  it('clamps pitch and time as a group', () => {
    const d = doc(),
      all = d.notes.map((n) => n.id),
      r = N.moveNotes(d, all, -99999, 999);
    ok(r);
    expect(r.notes[0].start_ms).toBe(0);
    expect(r.notes[1].midi - r.notes[0].midi).toBe(d.notes[1].midi - d.notes[0].midi);
  });
  it('splits, merges, adds and deletes', () => {
    const d = doc(),
      s = N.splitNotes(d, ids(d, 0), 1150);
    expect(s.notes.length).toBe(d.notes.length + 1);
    ok(s);
    const m = N.mergeNotes(s, ids(s, 0, 1));
    expect(m.notes[0]).toMatchObject({ start_ms: 1010, end_ms: 1290 });
    const a = N.addNote(d, 1100, 1700, 64);
    ok(a.doc);
    expect(a.doc.notes.find((n) => n.id === a.id)).toMatchObject({ line: 'l1' });
    expect(N.deleteNotes(d, ids(d, 0)).notes.length).toBe(d.notes.length - 1);
  });
  it('resizes joined notes together', () => {
    const d = N.splitNotes(
        doc(),
        doc().notes.map((n) => n.id),
        0,
      ),
      s = N.splitNotes(d, ids(d, 0), 1150),
      r = N.resizeNote(s, s.notes[0].id, 'end', 1100);
    expect(r.notes[1].start_ms).toBe(1100);
    ok(r);
    ok(N.resizeNote(s, s.notes[0].id, 'end', 1500));
  });
  const f0: F0Track = {
    hop_ms: 10,
    cents: Array.from({ length: 600 }, (_, i) => (i >= 100 && i < 190 ? 6430 : 0)),
    rms_db: [],
  };
  it('snaps to the sung pitch and leaves silence alone', () => {
    const d = doc(),
      r = N.snapToF0(
        d,
        d.notes.map((n) => n.id),
        f0,
      );
    expect(r.notes[0].midi).toBeCloseTo(64.3);
    expect(r.notes[3]).toBe(d.notes[3]);
    expect(N.snapToF0(L.setOffset(d, 4000), ids(d, 0), f0).notes[0]).toBe(d.notes[0]);
  });
  it('fixes octaves with and without f0', () => {
    const d = doc(),
      up = N.transpose(d, ids(d, 1), 12);
    expect(N.fixOctave(up, ids(up, 1), f0).notes[1].midi).toBe(62);
    expect(N.fixOctave(up, ids(up, 1), null).notes[1].midi).toBe(62);
    expect(N.suspects(up.notes)).toEqual(ids(up, 1));
  });
  it('assigns by overlap', () => {
    const d = N.assign(
        doc(),
        doc().notes.map((n) => n.id),
        null,
        null,
      ),
      cleared = N.assign(
        d,
        d.notes.map((n) => n.id),
        null,
        null,
      ),
      r = N.autoAssign(
        cleared,
        d.notes.map((n) => n.id),
      );
    expect(toChart(r, 's', 1)).toEqual(chart());
  });
  it('merging parts never leaves overlaps', () => {
    const d = doc(),
      b = N.setPart(d, ids(d, 0), 'b'),
      over = N.moveNotes(b, ids(b, 0), 150, 0);
    ok(
      N.setPart(
        over,
        over.notes.map((n) => n.id),
        'c',
      ),
    );
  });
});

describe('tap', () => {
  it('writes each press as a start and keeps order', () => {
    const d = doc(),
      s = new TapSession(d, 'l1');
    [900, 1300, 1800, 3000].forEach((t) => s.press(t));
    s.release(3200);
    expect(s.current.text).toBe('home ');
    const r = L.applyTaps(d, s.result());
    expect(times(r, 'l1')).toEqual([
      [900, 1300],
      [1300, 1800],
      [1800, 3000],
    ]);
    expect(at(r, 'l2').tokens[0]).toMatchObject({ start_ms: 3000, end_ms: 3200 });
    ok(r);
  });
  it('is sure of a line once all of it is tapped or confirmed', () => {
    const d = doc(),
      low = {
        ...d,
        lines: d.lines.map((l) => ({
          ...l,
          confidence: 0.3,
          tokens: l.tokens.map((x) => ({ ...x, confidence: 0.3 })),
        })),
      },
      line = (x: Doc) => x.lines.find((l) => l.id === 'l1')!;
    const s = new TapSession(low, 'l1');
    s.press(900);
    s.release(1000);
    const some = L.applyTaps(low, s.result());
    expect(line(some).confidence).toBeLessThan(0.6);
    [1300, 1800, 3000].forEach((x) => s.press(x));
    s.release(3200);
    expect(doubtful(line(L.applyTaps(low, s.result())))).toBe(false);
    const r = L.confirmLine(low, 'l1');
    expect(line(r).confidence).toBe(1);
    expect(line(r).tokens.every((x) => x.confidence === 1)).toBe(true);
    expect(line(r).start_ms).toBe(line(low).start_ms);
    expect(L.confirmLine(r, 'l1')).toBe(r);
    expect(r.lines.filter((l) => l.confidence < 0.6)).toHaveLength(low.lines.length - 1);
  });
  it('early release leaves a gap, back undoes a press', () => {
    const s = new TapSession(doc(), 'l1');
    s.press(1000);
    s.release(1200);
    s.press(1500);
    expect(s.result()[0].end).toBe(1200);
    expect(s.back()).toBe(0);
    expect(s.index).toBe(1);
  });
  it('pushes or trims the following line', () => {
    const d = doc(),
      s = new TapSession(d, 'l1');
    [2000, 2900, 3400].forEach((t) => s.press(t));
    s.release(3900);
    ok(L.applyTaps(d, s.result()));
  });
  it('subtracts offset and latency', () => {
    const s = new TapSession(L.setOffset(doc(), 200), 'l1', 200, 50);
    s.press(1250);
    expect(s.result()[0].start).toBe(1000);
  });
});

describe('time', () => {
  const v = { t0: 0, scale: 0.1, m1: 72, row: 12 };
  it('zooms around the pointer', () => {
    const z = zoomAt({ ...v, t0: 1e4 }, 300, 2, 1000, 360000);
    expect(msOf(z, 300)).toBeCloseTo(msOf({ ...v, t0: 1e4 }, 300));
    expect(xOf(z, z.t0)).toBe(0);
  });
  it('stays inside the song', () => {
    expect(fit({ ...v, t0: 9e9 }, 1000, 360000).t0).toBeLessThan(360000);
    expect(fit({ ...v, scale: 1e-9 }, 1000, 360000).scale).toBeCloseTo(1 / 360);
  });
  it('finds the first visible item', () => {
    const list = Array.from({ length: 1000 }, (_, i) => ({
      start_ms: i * 100,
      end_ms: i * 100 + 90,
    }));
    expect(firstVisible(list, 5000, longest(list))).toBe(50);
  });
  it('snaps to edges first, then the grid', () => {
    const beats = [0, 500, 1000],
      ctx = { beats, edges: [260], playhead: 700 };
    expect(snap(255, '2', 20, ctx)).toBe(260);
    expect(snap(240, '2', 5, ctx)).toBe(250);
    expect(snap(690, 'edge', 20, ctx)).toBe(700);
    expect(snap(600, 'edge', 20, ctx)).toBe(600);
    expect(snap(255.4, 'off', 20, ctx)).toBe(255);
    expect(gridAt(beats, 1740, 1)).toBe(1500);
  });
  it('collects edges without the dragged item', () => {
    const d = doc(),
      id = at(d, 'l1').tokens[0].id;
    expect(edges(d, 900, 1300, new Set())).toContain(1000);
    expect(edges(d, 900, 1300, new Set([id]))).not.toContain(1000);
  });
});

describe('peaks', () => {
  it('normalises and downsamples', () => {
    const s = Float32Array.from(
        { length: 8000 * 20 },
        (_, i) => 0.5 * Math.sin(i / 3) * (i < 80000 ? 1 : 0.1),
      ),
      p = compute([s], 8000);
    expect(p.levels.length).toBeGreaterThan(2);
    const c = columns(p, 0, 100, 200);
    expect(c[21]).toBeGreaterThan(0.95);
    expect(c[2 * 150 + 1]).toBeCloseTo(0.1, 1);
    expect(columns(p, 5000, 1, 10).every((x) => Math.abs(x) <= 1)).toBe(true);
  });
  it('falls back to loudness', () => {
    const p = fromRms([-60, -10], 10);
    expect(p.levels[0][3]).toBeGreaterThan(p.levels[0][1]);
  });
});

describe('history', () => {
  it('merges repeated nudges, seals, and limits', () => {
    const h = new History(0, 3);
    h.push('a', 1, { key: 'k', at: 0 });
    h.push('a', 2, { key: 'k', at: 100 });
    expect(h.depth).toBe(1);
    h.push('a', 3, { key: 'k', at: 5000 });
    expect(h.depth).toBe(2);
    h.undo();
    expect(h.present).toBe(2);
    h.undo();
    expect(h.present).toBe(0);
    h.redo();
    h.push('b', 9);
    expect(h.canRedo).toBe(false);
    expect(h.push('b', 9)).toBe(false);
    for (let i = 10; i < 20; i++) h.push('c', i);
    expect(h.depth).toBe(3);
  });

  it.each([7, 99, 1234, 777, 31337, 5, 88])(
    '500 random edits keep every rule, never mutate, and undo exactly (seed %i)',
    (seed) => {
      const rnd = () => (seed = (seed * 48271) % 2147483647) / 2147483647,
        int = (n: number) => Math.floor(rnd() * n),
        pick = <T>(a: readonly T[]) => a[int(a.length)];
      const c = chart();
      c.lines.push(
        ...Array.from({ length: 20 }, (_, i) =>
          line(`x${i}`, 8000 + i * 2500, [...'一二三四五六'], 330),
        ),
      );
      c.lines.forEach((l, li) => {
        if (li > 3)
          l.tokens.forEach((t, k) =>
            c.notes.push({
              start_ms: t.start_ms,
              end_ms: t.end_ms,
              midi: 55 + int(12),
              part: 'a',
              line: li,
              token: k,
              confidence: 1,
            }),
          );
      });
      const h = new History<Doc>(
          freeze(
            fromChart(c, [
              {
                id: 'c1',
                line_id: 'x3',
                start_ms: 16160,
                end_ms: 16490,
                source_text: '三',
                heard_text: '山',
                use_heard: false,
                confidence: 0.5,
                resolved: false,
              },
            ]),
          ),
          1000,
        ),
        saved = [h.present],
        json = [JSON.stringify(h.present)];
      const words = [
          '全新的句子',
          '一二四五六',
          'one two three',
          '啊',
          '一 二 三 四 五 六 七 八 九 十',
        ],
        f0: F0Track = {
          hop_ms: 10,
          cents: Array.from({ length: 6000 }, (_, i) => 5500 + (i % 700)),
          rms_db: [],
        };
      for (let i = 0; i < 500; i++) {
        const d = h.present;
        if (d.lines.length < 3) break;
        const l = pick(d.lines),
          t = pick(l.tokens),
          n = Array.from({ length: 1 + int(4) }, () => pick(d.notes)?.id ?? 0),
          ms = int(60000),
          ripple = rnd() > 0.5,
          part = pick(['a', 'b', 'all'] as const);
        const ops: (() => Doc)[] = [
          () =>
            L.moveEdge(
              d,
              l.id,
              t.id,
              pick(['start', 'end'] as const),
              t.start_ms + int(3000) - 1500,
              ripple,
            ),
          () => L.moveToken(d, l.id, t.id, int(2000) - 1000, ripple),
          () => L.moveLines(d, [l.id, pick(d.lines).id], int(8000) - 4000, ripple),
          () =>
            L.splitToken(
              d,
              l.id,
              t.id,
              1 + int(3),
              rnd() > 0.5 ? undefined : t.start_ms + int(400),
            ),
          () => L.mergeTokens(d, l.id, [t.id, pick(l.tokens).id]),
          () => L.splitLine(d, l.id, t.id),
          () => L.mergeLines(d, l.id),
          () => L.setText(d, l.id, pick(words)),
          () => L.setLine(d, [l.id], { part, background: rnd() > 0.8, spoken: rnd() > 0.8 }),
          () => L.addLine(d, ms, pick(words), part)?.doc ?? d,
          () => (rnd() > 0.7 ? L.deleteLines(d, [l.id]) : d),
          () => L.deleteTokens(d, l.id, [t.id]),
          () => L.spread(d, l.id),
          () => L.alignToNotes(d, l.id),
          () => L.resolveConflict(d, 'c1', ripple),
          () => L.setOffset(d, int(200) - 100),
          () => N.moveNotes(d, n, int(3000) - 1500, int(13) - 6),
          () => N.addNote(d, ms, ms + 30 + int(900), 40 + int(40), part).doc,
          () => (n[0] ? N.resizeNote(d, n[0], pick(['start', 'end'] as const), ms) : d),
          () => N.splitNotes(d, n, (d.notes.find((x) => x.id === n[0])?.start_ms ?? 0) + int(300)),
          () => N.mergeNotes(d, n),
          () => N.setPart(d, n, part),
          () => N.snapToF0(d, n, f0),
          () => N.fixOctave(d, n, f0),
          () => N.autoAssign(d, n),
          () => (rnd() > 0.6 ? N.deleteNotes(d, n) : d),
          () => {
            const s = new TapSession(d, l.id);
            let x = l.start_ms + int(500) - 250;
            for (let k = 0; k < 1 + int(9); k++) {
              s.press(x);
              if (rnd() > 0.5) s.release(x + 70);
              x += 40 + int(500);
            }
            return L.applyTaps(d, s.result());
          },
        ];
        const k = int(ops.length),
          next = freeze(ops[k]());
        const bad = problems(next);
        if (bad.length) throw new Error(`step ${i}, op ${k}: ${bad.slice(0, 3).join('; ')}`);
        if (h.push(String(k), next)) {
          saved.push(next);
          json.push(JSON.stringify(next));
        }
      }
      expect(saved.length).toBeGreaterThan(200);
      expect(h.depth).toBe(saved.length - 1);
      for (let i = saved.length - 2; i >= 0; i--) {
        h.undo();
        expect(h.present).toBe(saved[i]);
        expect(JSON.stringify(h.present)).toBe(json[i]);
      }
      for (let i = 1; i < saved.length; i++) {
        h.redo();
        expect(h.present).toBe(saved[i]);
      }
      // The save format must also restore everything exactly.
      const last = toChart(h.present, 's', 1);
      expect(toChart(fromChart(last), 's', 1)).toEqual(last);
    },
  );
});

describe('快捷鍵', () => {
  const k = (code: string, o: Partial<KeyboardEvent> = {}) =>
    action({ code, key: '', ctrlKey: false, metaKey: false, shiftKey: false, altKey: false, ...o });
  it('以實體鍵位判斷，輸入法開著也能用', () => {
    expect(k('KeyS', { key: 'Process' })).toBe('split');
    expect(k('KeyS', { ctrlKey: true })).toBe('save');
    expect(k('KeyZ', { metaKey: true, shiftKey: true })).toBe('redo');
    expect(k('Slash', { shiftKey: true })).toBe('help');
  });
  it('不攔截瀏覽器的 Alt+方向鍵與其他組合', () => {
    expect(k('ArrowLeft', { altKey: true })).toBeNull();
    expect(k('KeyT', { ctrlKey: true })).toBeNull();
    expect(k('KeyS', { shiftKey: true })).toBeNull();
  });
  it('P 演奏音符', () => {
    expect(k('KeyP')).toBe('play_notes');
  });
  it('說明頁每一列都有文案', () => {
    const words = JSON.stringify(copy);
    for (const g of SHEET) for (const [, id] of g.rows) expect(words, id).toContain(`"${id}":`);
  });
});
describe('格式與用詞', () => {
  it('辨識貼上的格式', () => {
    expect(sniff('第一句\n第二句')).toBe('plain');
    expect(sniff('[00:12.30]第一句')).toBe('lrc');
    expect(sniff('[00:12.30]<00:12.30>第<00:12.60>一')).toBe('elrc');
    expect(sniff('<?xml version="1.0"?><tt xmlns="x">')).toBe('ttml');
    expect(sniff('[Script Info]\nTitle: x')).toBe('ass');
    expect(sniff('1\n00:00:12,300 --> 00:00:14,000\n句')).toBe('srt');
    expect(sniff('[1200,3000](1200,300,0)字')).toBe('yrc');
    expect(sniff('#TITLE:x\n#BPM:120')).toBe('ultrastar');
  });
  it('分數低時建議檢查', () => {
    expect(trust(0.5)).toBe('low');
  });
});
describe('版本指紋', () => {
  it('內容相同則相同，任何修改都不同', () => {
    const a = chart(),
      b = structuredClone(a);
    expect(fingerprint(a)).toBe(fingerprint(b));
    b.lines[0].tokens[0].start_ms++;
    expect(fingerprint(a)).not.toBe(fingerprint(b));
    const c = structuredClone(a);
    c.lines[1].translations = { en: 'x' };
    expect(fingerprint(a)).not.toBe(fingerprint(c));
    const d = structuredClone(a);
    d.notes[0].midi += 0.5;
    expect(fingerprint(a)).not.toBe(fingerprint(d));
    const e = structuredClone(a);
    e.offset_ms = 10;
    expect(fingerprint(a)).not.toBe(fingerprint(e));
  });
});

describe('沒有時間的歌詞', () => {
  const flat = () => flatten(fromChart({ ...chart(), notes: [] })),
    words = (d: Doc) => d.lines.map(lineText);
  it('分辨得出來，也不會誤判一般歌詞', () => {
    expect(untimed(flat())).toBe(true);
    expect(untimed(doc())).toBe(false);
    expect(untimed(fromChart({ ...chart(), lines: [], notes: [] }))).toBe(false);
  });
  it('改文字、加一句、合併之後順序不變，時間仍是 0', () => {
    let d = flat();
    const order = words(d),
      id = d.lines[1].id;
    d = flatten(L.setText(d, id, '改過的一句'));
    expect(words(d)).toEqual(order.map((x, i) => (i === 1 ? '改過的一句' : x)));
    const r = L.insertLine(d, id, '新的一句')!;
    expect(words(r.doc)[2]).toBe('新的一句');
    expect(words(L.insertLine(d, null, '最後')!.doc).at(-1)).toBe('最後');
    expect(untimed(r.doc)).toBe(true);
    expect(problems(r.doc)).toEqual([]);
    const back = fromChart(toChart(r.doc, 's', 1));
    expect(words(back)).toEqual(words(r.doc));
    expect(untimed(back)).toBe(true);
  });
  it('沒有敲拍時平均排開，不重疊也不超過歌曲長度', () => {
    for (const ms of [2000, 60000, 240000]) {
      const d = L.layOut(flat(), ms);
      expect(problems(d)).toEqual([]);
      expect(words(d)).toEqual(words(flat()));
      expect(d.lines.at(-1)!.end_ms).toBeLessThanOrEqual(ms);
      for (let i = 1; i < d.lines.length; i++)
        expect(d.lines[i].start_ms).toBeGreaterThanOrEqual(d.lines[i - 1].end_ms);
    }
  });
  it('敲到一半時，敲過的字用敲到的時間，其餘排在後面', () => {
    const d = flat(),
      s = new TapSession(d, d.lines[0].id, 0, 0, true);
    expect(s.items.length).toBe(d.lines.reduce((n, l) => n + l.tokens.length, 0));
    s.press(20000);
    s.press(20500);
    s.press(21000);
    s.press(23000);
    const out = L.layOut(d, 120000, s.result());
    expect(problems(out)).toEqual([]);
    expect(words(out)).toEqual(words(d));
    const all = out.lines.flatMap((l) => l.tokens.map((x) => x.start_ms));
    expect(all.slice(0, 4)).toEqual([20000, 20500, 21000, 23000]);
    expect(all[4]).toBeGreaterThan(23000);
  });
});
