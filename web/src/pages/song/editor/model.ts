import type { Chart, Line, LyricConflict, Note, Part, Token } from '@/lib/api/types';

/**
 * The data being edited. All immutable: each operation returns a new Doc, and unchanged parts keep
 * the same reference, so undo just switches back to the old reference and the result is always
 * exactly the same.
 * Notes are linked by line id and word id, converted back to indexes only on save.
 */
export type EToken = Readonly<Token> & { readonly id: number };
export type ELine = Readonly<Omit<Line, 'tokens'>> & { readonly tokens: readonly EToken[] };
export type ENote = Readonly<Omit<Note, 'line' | 'token'>> & {
  readonly id: number;
  readonly line: string | null;
  readonly tok: number | null;
};
export type Doc = {
  readonly lines: readonly ELine[];
  readonly notes: readonly ENote[];
  readonly offset_ms: number;
  readonly beats_ms: readonly number[];
  readonly conflicts: readonly LyricConflict[];
};

/** The minimum length allowed while editing. Loaded data may be shorter. */
export const MIN_TOKEN = 20,
  MIN_NOTE = 30;
/** The server allows at most 100 characters per word. */
export const MAX_TEXT = 100;

let seq = 0;
export const nextId = () => ++seq;
export const newLineId = (taken: Iterable<string>) => {
  const s = new Set(taken);
  let id: string;
  do id = `u${Math.random().toString(36).slice(2, 10)}`;
  while (s.has(id));
  return id;
};
export const clamp = (v: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, v));
export const lineText = (l: { tokens: readonly { text: string }[] }) =>
  l.tokens.map((t) => t.text).join('');
export const laneOf = (l: { part: Part; background: boolean }) =>
  `${l.part}${l.background ? '*' : ''}`;
export const byStart = <T extends { start_ms: number }>(a: T, b: T) => a.start_ms - b.start_ms;
export const sorted = <T extends { start_ms: number }>(list: readonly T[]): readonly T[] => {
  for (let i = 1; i < list.length; i++)
    if (list[i].start_ms < list[i - 1].start_ms) return [...list].sort(byStart);
  return list;
};

/** When the model's confidence in the timing is below this value, ask the user to listen. */
export const SURE = 0.6;
export const doubtful = (l: ELine) => l.confidence < SURE;

/**
 * Keep words in order, without overlap, and within the line range. Returns the original object when
 * nothing is wrong.
 */
export function repairLine(l: ELine): ELine {
  const start = Math.max(0, Math.round(l.start_ms));
  let cur = 0,
    changed = false;
  const src = sorted(l.tokens);
  if (src !== l.tokens) changed = true;
  const tokens = src.map((t) => {
    const a = Math.max(cur, Math.round(t.start_ms)),
      b = Math.max(a, Math.round(t.end_ms));
    cur = b;
    if (a === t.start_ms && b === t.end_ms) return t;
    changed = true;
    return { ...t, start_ms: a, end_ms: b };
  });
  const s = tokens.length ? Math.min(start, tokens[0].start_ms) : start,
    e = Math.max(s, Math.round(l.end_ms), tokens.at(-1)?.end_ms ?? 0);
  return changed || s !== l.start_ms || e !== l.end_ms
    ? { ...l, start_ms: s, end_ms: e, tokens }
    : l;
}

export function fromChart(chart: Chart, conflicts: readonly LyricConflict[] = []): Doc {
  const raw = chart.lines.map((l) => ({
    ...l,
    tokens: l.tokens.map((t) => ({ ...t, id: nextId() })),
  }));
  const notes = chart.notes
    .filter((n) => n.end_ms > n.start_ms)
    .map((n): ENote => {
      const { line, token, ...rest } = n,
        l = line == null ? undefined : raw[line];
      return {
        ...rest,
        id: nextId(),
        line: l?.id ?? null,
        tok: l && token != null ? (l.tokens[token]?.id ?? null) : null,
      };
    });
  return {
    lines: sorted(raw.map(repairLine)),
    notes: sorted(notes),
    offset_ms: chart.offset_ms,
    beats_ms: chart.beats_ms,
    conflicts,
  };
}

export function toChart(doc: Doc, songId: string, version: number): Chart {
  const at = new Map<string, { i: number; tok: Map<number, number> }>();
  const lines = doc.lines.map((l, i): Line => {
    at.set(l.id, { i, tok: new Map(l.tokens.map((t, k) => [t.id, k])) });
    return {
      ...l,
      translations: { ...l.translations },
      tokens: l.tokens.map(({ id: _, ...t }) => t),
    };
  });
  const notes = doc.notes.map(({ id: _, line, tok, ...n }): Note => {
    const l = line === null ? undefined : at.get(line);
    return { ...n, line: l?.i ?? null, token: tok === null ? null : (l?.tok.get(tok) ?? null) };
  });
  return {
    version,
    song_id: songId,
    lines,
    notes,
    offset_ms: doc.offset_ms,
    beats_ms: [...doc.beats_ms],
    downbeats_ms: [],
    // The editor does not change beats; with identical beats the server keeps the original bar
    // lines.
  };
}

/**
 * Lyrics with text only and no timing (when simple mode finds no synced lyrics). The stage shows
 * them as scrollable static lyrics.
 */
export const untimed = (doc: Doc) => doc.lines.length > 0 && doc.lines.every((l) => l.end_ms === 0);
/**
 * Reset times to 0, keeping the order. Used after editing untimed lyrics, to avoid leaving stray
 * fake times.
 */
export const flatten = (doc: Doc): Doc =>
  untimed(doc)
    ? doc
    : {
        ...doc,
        lines: doc.lines.map((l) =>
          l.end_ms === 0
            ? l
            : {
                ...l,
                start_ms: 0,
                end_ms: 0,
                tokens: l.tokens.map((t) => ({ ...t, start_ms: 0, end_ms: 0 })),
              },
        ),
      };

/** List rule violations; normally empty. Used before saving and in tests. */
export function problems(doc: Doc): string[] {
  const out: string[] = [],
    ids = new Set<string>(),
    toks = new Map<number, string>();
  doc.lines.forEach((l, i) => {
    if (ids.has(l.id)) out.push(`line ${i}: duplicate id`);
    ids.add(l.id);
    if (l.start_ms < 0 || l.start_ms > l.end_ms) out.push(`line ${i}: bad range`);
    if (i && l.start_ms < doc.lines[i - 1].start_ms) out.push(`line ${i}: not sorted`);
    let prev = l.start_ms;
    l.tokens.forEach((t, k) => {
      if (toks.has(t.id)) out.push(`line ${i} token ${k}: duplicate id`);
      toks.set(t.id, l.id);
      if (!Number.isInteger(t.start_ms) || !Number.isInteger(t.end_ms))
        out.push(`line ${i} token ${k}: not integer`);
      if (t.start_ms > t.end_ms) out.push(`line ${i} token ${k}: negative`);
      if (t.start_ms < prev) out.push(`line ${i} token ${k}: overlaps`);
      prev = t.end_ms;
      if (!t.text || [...t.text].length > MAX_TEXT) out.push(`line ${i} token ${k}: bad text`);
    });
    if (prev > l.end_ms) out.push(`line ${i}: token past end`);
  });
  const last = new Map<Part, number>(),
    seen = new Set<number>();
  doc.notes.forEach((n, i) => {
    if (seen.has(n.id)) out.push(`note ${i}: duplicate id`);
    seen.add(n.id);
    if (
      !Number.isInteger(n.start_ms) ||
      !Number.isInteger(n.end_ms) ||
      n.start_ms < 0 ||
      n.start_ms >= n.end_ms
    )
      out.push(`note ${i}: bad range`);
    if (!(n.midi >= 0 && n.midi <= 127)) out.push(`note ${i}: bad pitch`);
    if (i && n.start_ms < doc.notes[i - 1].start_ms) out.push(`note ${i}: not sorted`);
    if ((last.get(n.part) ?? 0) > n.start_ms) out.push(`note ${i}: overlaps`);
    last.set(n.part, n.end_ms);
    if (n.line !== null && !ids.has(n.line)) out.push(`note ${i}: missing line`);
    if (n.tok !== null && toks.get(n.tok) !== n.line) out.push(`note ${i}: missing token`);
  });
  return out;
}

/**
 * Lines have the same content (ignoring editing ids). Used to count how much two versions differ.
 */
const plain = (l: ELine) => JSON.stringify({ ...l, tokens: l.tokens.map(({ id: _, ...t }) => t) });
export function difference(a: Doc, b: Doc): { lines: number; notes: number } {
  const A = new Map(a.lines.map((l) => [l.id, l]));
  let lines = 0;
  for (const l of b.lines) {
    const o = A.get(l.id);
    if (!o || (o !== l && plain(o) !== plain(l))) lines++;
    A.delete(l.id);
  }
  const key = (n: ENote) => `${n.start_ms},${n.end_ms},${n.midi.toFixed(2)},${n.part}`,
    N = new Map<string, number>();
  let notes = 0;
  for (const n of a.notes) N.set(key(n), (N.get(key(n)) ?? 0) + 1);
  for (const n of b.notes) {
    const c = N.get(key(n)) ?? 0;
    if (c) N.set(key(n), c - 1);
    else notes++;
  }
  return {
    lines: lines + A.size,
    notes: Math.max(
      notes,
      [...N.values()].reduce((x, y) => x + y, 0),
    ),
  };
}
