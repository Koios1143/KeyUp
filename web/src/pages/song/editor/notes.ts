import type { F0Track, Part } from '@/lib/api/types';
import { trimMoved } from './lyrics';
import { clamp, MIN_NOTE, nextId, sorted, type Doc, type ENote } from './model';

/**
 * All note editing operations. Pure functions; notes of the same part never overlap, and moved
 * notes cover unmoved ones.
 */

const LO = 12,
  HI = 120;
/**
 * Which notes to play: the selected ones first, otherwise those within this time range (original
 * song time).
 */
export const heard = (
  doc: Doc,
  ids: ReadonlySet<number>,
  span: { a: number; b: number } | null,
): readonly ENote[] =>
  ids.size
    ? doc.notes.filter((n) => ids.has(n.id))
    : span
      ? doc.notes.filter(
          (n) => n.end_ms + doc.offset_ms > span.a + 20 && n.start_ms + doc.offset_ms < span.b - 20,
        )
      : [];
const change = (doc: Doc, notes: readonly ENote[]): Doc =>
  notes.length === doc.notes.length && notes.every((n, i) => n === doc.notes[i])
    ? doc
    : { ...doc, notes };
const setOf = (ids: Iterable<number>) => new Set(ids);
const each = (doc: Doc, ids: Iterable<number>, f: (n: ENote) => ENote): Doc => {
  const s = setOf(ids);
  return change(
    doc,
    doc.notes.map((n) => (s.has(n.id) ? f(n) : n)),
  );
};
const withMidi = (n: ENote, midi: number): ENote => {
  const m = Math.round(clamp(midi, LO, HI) * 100) / 100;
  return m === n.midi ? n : { ...n, midi: m, confidence: 1 };
};

/** Which word the exact middle of a note falls in. */
export function tokenAt(doc: Doc, ms: number, part?: Part): { line: string; tok: number } | null {
  for (const l of doc.lines) {
    if (l.start_ms > ms) break;
    if (
      l.end_ms <= ms ||
      l.background ||
      (part && l.part !== part && l.part !== 'all' && part !== 'all')
    )
      continue;
    const t = l.tokens.find((x) => x.start_ms <= ms && ms < x.end_ms);
    if (t) return { line: l.id, tok: t.id };
  }
  return null;
}
export function addNote(
  doc: Doc,
  a: number,
  b: number,
  midi: number,
  part: Part = 'a',
): { doc: Doc; id: number } {
  const start_ms = Math.max(0, Math.round(Math.min(a, b))),
    end_ms = Math.max(start_ms + MIN_NOTE, Math.round(Math.max(a, b))),
    at = tokenAt(doc, (start_ms + end_ms) / 2, part);
  const n: ENote = {
    id: nextId(),
    start_ms,
    end_ms,
    midi: Math.round(clamp(midi, LO, HI) * 100) / 100,
    part,
    confidence: 1,
    line: at?.line ?? null,
    tok: at?.tok ?? null,
  };
  return {
    id: n.id,
    doc: {
      ...doc,
      notes: trimMoved(
        [...doc.notes, n],
        (x) => x === n,
        (x) => x,
      ),
    },
  };
}
export function moveNotes(doc: Doc, ids: Iterable<number>, dt: number, dm: number): Doc {
  const s = setOf(ids),
    sel = doc.notes.filter((n) => s.has(n.id));
  if (!sel.length) return doc;
  const d = Math.round(Math.max(dt, -sel[0].start_ms)),
    m = clamp(
      dm,
      LO - Math.min(...sel.map((n) => n.midi)),
      HI - Math.max(...sel.map((n) => n.midi)),
    );
  if (!d) return m ? each(doc, s, (n) => withMidi(n, n.midi + m)) : doc;
  return change(
    doc,
    trimMoved(
      doc.notes,
      (n) => s.has(n.id),
      (n) => ({
        ...(m ? withMidi(n, n.midi + m) : n),
        start_ms: n.start_ms + d,
        end_ms: n.end_ms + d,
      }),
    ),
  );
}
/**
 * Drag an edge. When only one note is selected, the adjacent note stretches or shrinks with it;
 * with `push` false it is covered instead.
 */
export function resizeNote(doc: Doc, id: number, edge: 'start' | 'end', to: number): Doc {
  const n = doc.notes.find((x) => x.id === id);
  if (!n) return doc;
  to = Math.round(to);
  const v =
    edge === 'start' ? clamp(to, 0, n.end_ms - MIN_NOTE) : Math.max(to, n.start_ms + MIN_NOTE);
  if (v === (edge === 'start' ? n.start_ms : n.end_ms)) return doc;
  const mate = doc.notes.find(
    (x) =>
      x !== n &&
      x.part === n.part &&
      (edge === 'start' ? x.end_ms === n.start_ms : x.start_ms === n.end_ms),
  );
  const next = { ...n, [edge === 'start' ? 'start_ms' : 'end_ms']: v },
    joined =
      mate &&
      (edge === 'start'
        ? v - mate.start_ms >= MIN_NOTE && v > n.start_ms
        : mate.end_ms - v >= MIN_NOTE && v < n.end_ms);
  const list = joined
    ? doc.notes.map((x) =>
        x === mate ? { ...x, [edge === 'start' ? 'end_ms' : 'start_ms']: v } : x,
      )
    : doc.notes;
  return change(
    doc,
    trimMoved(
      list,
      (x) => x.id === id,
      () => next,
    ),
  );
}
export function splitNotes(doc: Doc, ids: Iterable<number>, at: number): Doc {
  const s = setOf(ids),
    x = Math.round(at);
  let hit = false;
  const notes = doc.notes.flatMap((n) => {
    if (!s.has(n.id) || x - n.start_ms < MIN_NOTE || n.end_ms - x < MIN_NOTE) return [n];
    hit = true;
    const b: ENote = { ...n, id: nextId(), start_ms: x },
      t = tokenAt(doc, (x + n.end_ms) / 2, n.part);
    return [{ ...n, end_ms: x }, t && t.line === n.line ? { ...b, ...t } : b];
  });
  return hit ? { ...doc, notes: sorted(notes) } : doc;
}
/**
 * Merge notes of the same part: the range spans the first to the last, the pitch is the
 * length-weighted median; notes in between are merged too.
 */
export function mergeNotes(doc: Doc, ids: Iterable<number>): Doc {
  const s = setOf(ids),
    first = doc.notes.find((n) => s.has(n.id));
  if (!first) return doc;
  const mine = doc.notes.filter((n) => s.has(n.id) && n.part === first.part);
  if (mine.length < 2) return doc;
  const a = first.start_ms,
    b = Math.max(...mine.map((n) => n.end_ms)),
    byPitch = [...mine].sort((x, y) => x.midi - y.midi),
    total = mine.reduce((t, n) => t + n.end_ms - n.start_ms, 0);
  let acc = 0;
  const mid = byPitch.find((n) => (acc += n.end_ms - n.start_ms) >= total / 2)!;
  const one: ENote = { ...first, start_ms: a, end_ms: b, midi: mid.midi, confidence: 1 };
  return {
    ...doc,
    notes: doc.notes.flatMap((n) =>
      n === first ? [one] : n.part === first.part && n.start_ms >= a && n.start_ms < b ? [] : [n],
    ),
  };
}
export const deleteNotes = (doc: Doc, ids: Iterable<number>): Doc => {
  const s = setOf(ids);
  return change(
    doc,
    doc.notes.filter((n) => !s.has(n.id)),
  );
};
export const transpose = (doc: Doc, ids: Iterable<number>, semis: number): Doc =>
  moveNotes(doc, ids, 0, semis);
export const assign = (
  doc: Doc,
  ids: Iterable<number>,
  line: string | null,
  tok: number | null,
): Doc => each(doc, ids, (n) => (n.line === line && n.tok === tok ? n : { ...n, line, tok }));
export const setPart = (doc: Doc, ids: Iterable<number>, part: Part): Doc => {
  const s = setOf(ids);
  return doc.notes.some((n) => s.has(n.id) && n.part !== part)
    ? {
        ...doc,
        notes: trimMoved(
          doc.notes,
          (n) => s.has(n.id) && n.part !== part,
          (n) => ({ ...n, part }),
        ),
      }
    : doc;
};

/** Assign automatically to the word with the most time overlap. */
export function autoAssign(doc: Doc, ids: Iterable<number>): Doc {
  return each(doc, ids, (n) => {
    let best = 0,
      line: string | null = null,
      tok: number | null = null;
    for (const l of doc.lines) {
      if (l.start_ms >= n.end_ms) break;
      if (
        l.end_ms <= n.start_ms ||
        l.background ||
        (l.part !== n.part && l.part !== 'all' && n.part !== 'all')
      )
        continue;
      for (const t of l.tokens) {
        const o = Math.min(t.end_ms, n.end_ms) - Math.max(t.start_ms, n.start_ms);
        if (o > best) {
          best = o;
          line = l.id;
          tok = t.id;
        }
      }
    }
    return n.line === line && n.tok === tok ? n : { ...n, line, tok };
  });
}

/**
 * Median pitch (MIDI) of the voiced frames in [a, b); null when there are no vocals. `f0` uses
 * original song time, so notes match only after adding the global offset.
 */
export function f0Median(f0: F0Track | null, a: number, b: number): number | null {
  if (!f0 || !(f0.hop_ms > 0)) return null;
  const i = Math.max(0, Math.ceil(a / f0.hop_ms)),
    j = Math.min(f0.cents.length, Math.ceil(b / f0.hop_ms)),
    v: number[] = [];
  for (let k = i; k < j; k++) if (f0.cents[k] > 0) v.push(f0.cents[k]);
  if (!v.length) return null;
  v.sort((x, y) => x - y);
  return v[v.length >> 1] / 100;
}
/**
 * Trim the slides at both ends before taking the median, which is closer to the pitch actually
 * intended.
 */
const settled = (f0: F0Track | null, n: ENote, off: number) => {
  const a = n.start_ms + off,
    b = n.end_ms + off,
    cut = Math.min(80, (b - a) * 0.2);
  return f0Median(f0, a + cut, b - cut) ?? f0Median(f0, a, b);
};
export const snapToF0 = (doc: Doc, ids: Iterable<number>, f0: F0Track | null): Doc =>
  each(doc, ids, (n) => {
    const m = settled(f0, n, doc.offset_ms);
    return m === null ? n : withMidi(n, m);
  });
/**
 * Octave errors: move the note to the octave nearest the original singer's pitch; without pitch
 * data, go by the neighboring notes.
 */
export function fixOctave(doc: Doc, ids: Iterable<number>, f0: F0Track | null): Doc {
  const s = setOf(ids);
  return each(doc, s, (n) => {
    let ref = settled(f0, n, doc.offset_ms);
    if (ref === null) {
      const i = doc.notes.indexOf(n),
        near = doc.notes
          .slice(Math.max(0, i - 6), i + 7)
          .filter((x) => x !== n && x.part === n.part && !s.has(x.id))
          .map((x) => x.midi)
          .sort((x, y) => x - y);
      if (!near.length) return n;
      ref = near[near.length >> 1];
    }
    const k = Math.round((ref - n.midi) / 12);
    return k ? withMidi(n, n.midi + 12 * k) : n;
  });
}
/** Notes an octave or more away from their neighbors, possibly octave errors. */
export function suspects(notes: readonly ENote[]): number[] {
  return notes.flatMap((n, i) => {
    const near = notes
      .slice(Math.max(0, i - 5), i + 6)
      .filter((x) => x !== n && x.part === n.part)
      .map((x) => x.midi)
      .sort((a, b) => a - b);
    return near.length >= 4 && Math.abs(n.midi - near[near.length >> 1]) > 9.5 ? [n.id] : [];
  });
}
