import type { LyricConflict, LyricOrigin, Part } from '@/lib/api/types';
import {
  clamp,
  laneOf,
  lineText,
  MAX_TEXT,
  MIN_NOTE,
  MIN_TOKEN,
  newLineId,
  nextId,
  repairLine,
  sorted,
  type Doc,
  type ELine,
  type ENote,
  type EToken,
} from './model';
import { lcs, segment, tokenize, weight } from './tokenize';

/**
 * All lyric editing operations. Pure functions: `(doc, …) => doc`; returns the same doc when there
 * is no effect.
 */

const swap = (doc: Doc, id: string, line: ELine): Doc => ({
  ...doc,
  lines: sorted(doc.lines.map((l) => (l.id === id ? line : l))),
});
const find = (doc: Doc, id: string) => doc.lines.find((l) => l.id === id);
/**
 * After changing word times, make the line range follow the first and last words. The original
 * leading and trailing slack is kept.
 */
function refit(old: ELine, tokens: readonly EToken[]): ELine {
  if (!tokens.length) return { ...old, tokens };
  const a = tokens[0].start_ms,
    b = tokens.at(-1)!.end_ms,
    oa = old.tokens[0]?.start_ms,
    ob = old.tokens.at(-1)?.end_ms;
  return {
    ...old,
    tokens,
    start_ms: oa === old.start_ms ? a : Math.min(old.start_ms, a),
    end_ms: ob === old.end_ms ? b : Math.max(old.end_ms, b),
  };
}
/**
 * The time range this line can use within the same part (without touching the previous or next
 * line). Data that already overlaps is bounded by its current state.
 */
export function roomOf(
  doc: Doc,
  line: ELine,
  ignore?: ReadonlySet<string>,
): { min: number; max: number } {
  let min = 0,
    max = Infinity;
  const lane = laneOf(line);
  for (const l of doc.lines) {
    if (l.id === line.id || ignore?.has(l.id) || laneOf(l) !== lane) continue;
    if (l.start_ms < line.start_ms || (l.start_ms === line.start_ms && l.end_ms <= line.start_ms))
      min = Math.max(min, l.end_ms);
    else max = Math.min(max, l.start_ms);
  }
  return { min: Math.min(min, line.start_ms), max: Math.max(max, line.end_ms) };
}

export type Edge = 'start' | 'end';
/**
 * Drag a word boundary. Adjacent words share the boundary; with `ripple`, all following words move
 * too.
 */
export function moveEdge(
  doc: Doc,
  lineId: string,
  tokId: number,
  edge: Edge,
  to: number,
  ripple = false,
): Doc {
  const line = find(doc, lineId);
  if (!line) return doc;
  let i = line.tokens.findIndex((t) => t.id === tokId);
  if (i < 0) return doc;
  const T = line.tokens,
    room = roomOf(doc, line);
  to = Math.round(to);
  if (edge === 'start' && i > 0 && T[i - 1].end_ms === T[i].start_ms) {
    i--;
    edge = 'end';
  }
  const t = T[i],
    next = T[i + 1],
    prev = T[i - 1],
    out = [...T];
  if (edge === 'end') {
    const lo = t.start_ms + Math.min(MIN_TOKEN, t.end_ms - t.start_ms);
    if (ripple && next) {
      const d = clamp(to, lo, room.max - (T.at(-1)!.end_ms - t.end_ms)) - t.end_ms;
      if (!d) return doc;
      for (let k = i; k < T.length; k++)
        out[k] = { ...T[k], start_ms: T[k].start_ms + (k > i ? d : 0), end_ms: T[k].end_ms + d };
    } else {
      const joined = next && next.start_ms === t.end_ms,
        hi = joined
          ? next.end_ms - Math.min(MIN_TOKEN, next.end_ms - next.start_ms)
          : (next?.start_ms ?? room.max),
        at = clamp(to, lo, Math.max(lo, hi));
      if (at === t.end_ms) return doc;
      out[i] = { ...t, end_ms: at };
      if (joined) out[i + 1] = { ...next, start_ms: at };
    }
  } else {
    const lo = prev?.end_ms ?? room.min,
      at = clamp(
        to,
        lo,
        ripple ? Infinity : Math.max(lo, t.end_ms - Math.min(MIN_TOKEN, t.end_ms - t.start_ms)),
      );
    if (ripple) {
      const d = Math.min(at - t.start_ms, room.max - T.at(-1)!.end_ms);
      if (!d) return doc;
      for (let k = i; k < T.length; k++)
        out[k] = { ...T[k], start_ms: T[k].start_ms + d, end_ms: T[k].end_ms + d };
    } else {
      if (at === t.start_ms) return doc;
      out[i] = { ...t, start_ms: at };
    }
  }
  return swap(doc, lineId, refit(line, out));
}

/**
 * Move a word without changing its length; the adjacent words on both sides stretch or shrink
 * automatically. With `ripple`, the following words move too.
 */
export function moveToken(
  doc: Doc,
  lineId: string,
  tokId: number,
  delta: number,
  ripple = false,
): Doc {
  const line = find(doc, lineId);
  if (!line) return doc;
  const T = line.tokens,
    i = T.findIndex((t) => t.id === tokId);
  if (i < 0) return doc;
  const room = roomOf(doc, line),
    t = T[i],
    prev = T[i - 1],
    next = T[i + 1],
    out = [...T];
  const keep = (x: EToken) => Math.min(MIN_TOKEN, x.end_ms - x.start_ms),
    pj = prev && prev.end_ms === t.start_ms,
    nj = next && next.start_ms === t.end_ms;
  const lo = (prev ? (pj ? prev.start_ms + keep(prev) : prev.end_ms) : room.min) - t.start_ms;
  const hi = ripple
    ? room.max - T.at(-1)!.end_ms
    : (next ? (nj ? next.end_ms - keep(next) : next.start_ms) : room.max) - t.end_ms;
  const d = Math.round(clamp(delta, Math.min(lo, 0), Math.max(hi, 0)));
  if (!d) return doc;
  for (let k = i; k < (ripple ? T.length : i + 1); k++)
    out[k] = { ...T[k], start_ms: T[k].start_ms + d, end_ms: T[k].end_ms + d };
  if (pj) out[i - 1] = { ...prev, end_ms: out[i].start_ms };
  if (nj && !ripple) out[i + 1] = { ...next, start_ms: out[i].end_ms };
  return swap(doc, lineId, refit(line, out));
}

/**
 * Shift whole lines, never past other lines of the same part. With `withNotes`, the matching notes
 * move too.
 */
export function moveLines(doc: Doc, ids: Iterable<string>, delta: number, withNotes = false): Doc {
  const set = new Set(ids),
    list = doc.lines.filter((l) => set.has(l.id));
  if (!list.length) return doc;
  let lo = -Infinity,
    hi = Infinity;
  for (const l of list) {
    const r = roomOf(doc, l, set);
    lo = Math.max(lo, r.min - l.start_ms);
    hi = Math.min(hi, r.max - l.end_ms);
  }
  if (withNotes)
    for (const n of doc.notes)
      if (n.line !== null && set.has(n.line)) lo = Math.max(lo, -n.start_ms);
  const d = Math.round(clamp(delta, Math.min(0, lo), Math.max(0, hi)));
  if (!d) return doc;
  const sh = <T extends { start_ms: number; end_ms: number }>(x: T): T => ({
    ...x,
    start_ms: x.start_ms + d,
    end_ms: x.end_ms + d,
  });
  const lines = sorted(
    doc.lines.map((l) => (set.has(l.id) ? { ...sh(l), tokens: l.tokens.map(sh) } : l)),
  );
  return {
    ...doc,
    lines,
    notes: withNotes
      ? trimMoved(doc.notes, (n) => n.line !== null && set.has(n.line), sh)
      : doc.notes,
  };
}
/** When notes of the same part overlap, shorten the earlier one; remove it if it gets too short. */
function untangle(list: readonly ENote[]): readonly ENote[] {
  const last = new Map<Part, number>(),
    out: ENote[] = [];
  let changed = false;
  for (const n of list) {
    const i = last.get(n.part),
      p = i === undefined ? undefined : out[i];
    if (p && p.end_ms > n.start_ms) {
      changed = true;
      if (n.start_ms - p.start_ms < MIN_NOTE) {
        out[i!] = { ...n, start_ms: p.start_ms, end_ms: Math.max(p.end_ms, n.end_ms) };
        continue;
      }
      out[i!] = { ...p, end_ms: n.start_ms };
    }
    last.set(n.part, out.push(n) - 1);
  }
  return changed ? out : list;
}
/** Move some of the notes; where they cover notes that did not move, trim the covered ones. */
export function trimMoved(
  notes: readonly ENote[],
  pick: (n: ENote) => boolean,
  move: (n: ENote) => ENote,
): readonly ENote[] {
  const moved = notes.filter(pick).map(move);
  if (!moved.length) return notes;
  const ms = untangle(sorted(moved)),
    out: ENote[] = [...ms];
  for (const n of notes) {
    if (pick(n)) continue;
    let a = n.start_ms,
      b = n.end_ms,
      gone = false;
    for (const m of ms) {
      if (m.part !== n.part || m.end_ms <= a || m.start_ms >= b) continue;
      if (m.start_ms > a) b = m.start_ms;
      else if (m.end_ms < b) a = m.end_ms;
      else {
        gone = true;
        break;
      }
    }
    if (gone || (b - a < MIN_NOTE && (a !== n.start_ms || b !== n.end_ms))) continue;
    out.push(a === n.start_ms && b === n.end_ms ? n : { ...n, start_ms: a, end_ms: b });
  }
  return sorted(out);
}

const lettersMeet = (a: string, b: string) =>
  /[\p{L}\p{N}]$/u.test(a) && /^[\p{L}\p{N}]/u.test(b) && /[a-zà-ɏ가-힣]$/iu.test(a);
/** Split into two cells at character `at`. Without `ms`, time is divided by character count. */
export function splitToken(doc: Doc, lineId: string, tokId: number, at: number, ms?: number): Doc {
  const line = find(doc, lineId),
    i = line?.tokens.findIndex((t) => t.id === tokId) ?? -1;
  if (!line || i < 0) return doc;
  const t = line.tokens[i],
    chars = [...t.text];
  if (!chars.slice(0, at).join('').trim() || at <= 0 || !chars.slice(at).join('').trim())
    return doc;
  const x = Math.round(
    clamp(ms ?? t.start_ms + ((t.end_ms - t.start_ms) * at) / chars.length, t.start_ms, t.end_ms),
  );
  const [r1, r2] = halves(t.roman),
    a: EToken = { ...t, text: chars.slice(0, at).join(''), end_ms: x, roman: r1 },
    b: EToken = {
      ...t,
      id: nextId(),
      text: chars.slice(at).join(''),
      start_ms: x,
      ruby: null,
      roman: r2,
    };
  const notes = doc.notes.map((n) =>
    n.tok === t.id && (n.start_ms + n.end_ms) / 2 >= x ? { ...n, tok: b.id } : n,
  );
  return {
    ...swap(doc, lineId, {
      ...line,
      tokens: [...line.tokens.slice(0, i), a, b, ...line.tokens.slice(i + 1)],
    }),
    notes,
  };
}
const halves = (r?: string | null): [string | null, string | null] => {
  if (!r) return [null, null];
  const p = r.split(' ');
  return p.length < 2
    ? [r, null]
    : [p.slice(0, Math.ceil(p.length / 2)).join(' '), p.slice(Math.ceil(p.length / 2)).join(' ')];
};

/** Merge a consecutive run of words (by id, in any order). */
export function mergeTokens(doc: Doc, lineId: string, ids: Iterable<number>): Doc {
  const line = find(doc, lineId);
  if (!line) return doc;
  const set = new Set(ids),
    at = line.tokens.flatMap((t, i) => (set.has(t.id) ? [i] : []));
  if (at.length < 2) return doc;
  const a = at[0],
    b = at.at(-1)!,
    run = line.tokens.slice(a, b + 1),
    text = run.map((t) => t.text).join('');
  if ([...text].length > MAX_TEXT) return doc;
  const one: EToken = {
    ...run[0],
    text,
    end_ms: run.at(-1)!.end_ms,
    ruby: run.some((t) => t.ruby)
      ? run.map((t) => t.ruby ?? t.text.trim()).join('')
      : (run[0].ruby ?? null),
    roman: run.some((t) => t.roman)
      ? run
          .map((t) => t.roman)
          .filter(Boolean)
          .join(' ')
      : (run[0].roman ?? null),
    confidence: Math.min(...run.map((t) => t.confidence)),
  };
  const gone = new Set(run.map((t) => t.id));
  return {
    ...swap(doc, lineId, {
      ...line,
      tokens: [...line.tokens.slice(0, a), one, ...line.tokens.slice(b + 1)],
    }),
    notes: doc.notes.map((n) =>
      n.tok !== null && n.tok !== one.id && gone.has(n.tok) ? { ...n, tok: one.id } : n,
    ),
  };
}

/** Start a new line at the given word. The translation stays with the first line. */
export function splitLine(doc: Doc, lineId: string, tokId: number): Doc {
  const line = find(doc, lineId),
    i = line?.tokens.findIndex((t) => t.id === tokId) ?? -1;
  if (!line || i <= 0) return doc;
  const head = line.tokens.slice(0, i),
    tail = line.tokens.slice(i),
    id = newLineId(doc.lines.map((l) => l.id)),
    moved = new Set(tail.map((t) => t.id)),
    cut = tail[0].start_ms;
  const a: ELine = { ...line, tokens: head, end_ms: head.at(-1)!.end_ms },
    b: ELine = { ...line, id, tokens: tail, start_ms: cut, translations: {} };
  return {
    ...doc,
    lines: sorted(doc.lines.flatMap((l) => (l === line ? [a, b] : [l]))),
    notes: doc.notes.map((n) =>
      n.line === lineId && (n.tok !== null ? moved.has(n.tok) : (n.start_ms + n.end_ms) / 2 >= cut)
        ? { ...n, line: id }
        : n,
    ),
  };
}
/** Merge with the next line of the same part. */
export const nextInLane = (doc: Doc, line: ELine) =>
  doc.lines.slice(doc.lines.indexOf(line) + 1).find((l) => laneOf(l) === laneOf(line));
export function mergeLines(doc: Doc, lineId: string): Doc {
  const a = find(doc, lineId),
    b = a && nextInLane(doc, a);
  if (!a || !b) return doc;
  const head = [...a.tokens],
    end = head.at(-1);
  if (end && b.tokens[0] && lettersMeet(end.text, b.tokens[0].text))
    head[head.length - 1] = { ...end, text: `${end.text} ` };
  const tr = { ...a.translations };
  for (const [k, v] of Object.entries(b.translations)) tr[k] = tr[k] ? `${tr[k]} ${v}` : v;
  const one = repairLine({
    ...a,
    tokens: [...head, ...b.tokens],
    end_ms: Math.max(a.end_ms, b.end_ms),
    translations: tr,
    confidence: Math.min(a.confidence, b.confidence),
  });
  return {
    ...doc,
    lines: doc.lines.flatMap((l) => (l === a ? [one] : l === b ? [] : [l])),
    notes: doc.notes.map((n) => (n.line === b.id ? { ...n, line: a.id } : n)),
    conflicts: doc.conflicts.map((c) => (c.line_id === b.id ? { ...c, line_id: a.id } : c)),
  };
}

/** Fit `texts` into [a, b] in proportion to their sung length. */
function spreadTexts(
  texts: readonly string[],
  a: number,
  b: number,
  make: (text: string, i: number) => EToken,
): EToken[] {
  const w = texts.map(weight),
    sum = w.reduce((x, y) => x + y, 0) || 1;
  let acc = 0;
  return texts.map((text, i) => {
    const s = Math.floor(a + ((b - a) * acc) / sum);
    acc += w[i];
    return {
      ...make(text, i),
      start_ms: s,
      end_ms: i === texts.length - 1 ? b : Math.floor(a + ((b - a) * acc) / sum),
    };
  });
}
/**
 * Replace with new words: unchanged words keep their timing and readings, changed ones are placed
 * where the originals were.
 */
export function retime(
  old: readonly EToken[],
  texts: readonly string[],
  a: number,
  b: number,
): EToken[] {
  const fresh = (text: string): EToken => ({
    id: nextId(),
    text,
    start_ms: 0,
    end_ms: 0,
    ruby: null,
    roman: null,
    confidence: 1,
  });
  if (!old.length) return spreadTexts(texts, a, b, fresh);
  const pairs = lcs(
      old,
      texts as readonly unknown[] as readonly EToken[],
      (x, y) => x.text.trim() === (y as unknown as string).trim(),
    ),
    out: EToken[] = [];
  let i = 0,
    j = 0;
  for (const [pi, pj] of [...pairs, [old.length, texts.length] as [number, number]]) {
    const gone = old.slice(i, pi),
      add = texts.slice(j, pj);
    if (gone.length && gone.length === add.length)
      gone.forEach((t, k) =>
        out.push({ ...t, text: add[k], ruby: null, roman: null, confidence: 1 }),
      );
    else if (add.length) {
      let s = gone[0]?.start_ms ?? out.at(-1)?.end_ms ?? a,
        e = gone.at(-1)?.end_ms ?? old[pi]?.start_ms ?? b;
      const need = add.length * MIN_TOKEN * 4,
        last = out.at(-1);
      // With no free room, borrow half from the previous word; before the first word, borrow from
      // the next one.
      if (!gone.length && e - s < need) {
        if (last) {
          const mid = Math.floor((last.start_ms + last.end_ms) / 2);
          out[out.length - 1] = { ...last, end_ms: mid };
          s = mid;
        } else if (old[pi]) {
          const t = old[pi],
            mid = Math.floor((t.start_ms + t.end_ms) / 2);
          old = old.map((x, k) => (k === pi ? { ...x, start_ms: mid } : x));
          e = mid;
        }
      }
      out.push(...spreadTexts(add, s, Math.max(s, e), fresh));
    }
    if (pi < old.length)
      out.push(old[pi].text === texts[pj] ? old[pi] : { ...old[pi], text: texts[pj] });
    i = pi + 1;
    j = pj + 1;
  }
  return out;
}
const relink = (doc: Doc, line: ELine): readonly ENote[] => {
  const ids = new Set(line.tokens.map((t) => t.id));
  if (!doc.notes.some((n) => n.line === line.id && n.tok !== null && !ids.has(n.tok)))
    return doc.notes;
  return doc.notes.map((n) => {
    if (n.line !== line.id || n.tok === null || ids.has(n.tok)) return n;
    const mid = (n.start_ms + n.end_ms) / 2;
    return { ...n, tok: line.tokens.find((t) => t.start_ms <= mid && mid < t.end_ms)?.id ?? null };
  });
};
export function setText(doc: Doc, lineId: string, text: string, origin: LyricOrigin = 'user'): Doc {
  const line = find(doc, lineId);
  if (!line) return doc;
  const texts = segment(
    line.tokens.map((t) => t.text),
    text,
  );
  if (!texts.length || texts.some((x) => !x || [...x].length > MAX_TEXT)) return doc;
  if (texts.join('') === lineText(line).replace(/\s+/gu, ' ').trim()) return doc;
  const next = repairLine({
      ...line,
      tokens: retime(line.tokens, texts, line.start_ms, line.end_ms),
      origin,
      confidence: 1,
    }),
    d = swap(doc, lineId, next);
  return { ...d, notes: relink(d, next) };
}
/** The user has listened; the timing is fine. */
export const confirmLine = (doc: Doc, lineId: string): Doc => {
  const l = find(doc, lineId);
  return !l || (l.confidence === 1 && l.tokens.every((t) => t.confidence === 1))
    ? doc
    : swap(doc, lineId, {
        ...l,
        confidence: 1,
        tokens: l.tokens.map((t) => (t.confidence === 1 ? t : { ...t, confidence: 1 })),
      });
};
export type TokenPatch = { text?: string; ruby?: string | null; roman?: string | null };
export function setToken(doc: Doc, lineId: string, tokId: number, p: TokenPatch): Doc {
  const line = find(doc, lineId),
    t = line?.tokens.find((x) => x.id === tokId);
  if (!line || !t) return doc;
  if (p.text !== undefined && (!p.text.trim() || [...p.text].length > MAX_TEXT)) return doc;
  const q: TokenPatch = { ...p };
  if (q.ruby !== undefined) q.ruby = q.ruby?.trim() || null;
  if (q.roman !== undefined) q.roman = q.roman?.trim() || null;
  if ((Object.keys(q) as (keyof TokenPatch)[]).every((k) => (t[k] ?? null) === (q[k] ?? null)))
    return doc;
  return swap(doc, lineId, {
    ...line,
    tokens: line.tokens.map((x) =>
      x === t
        ? { ...x, ...q, confidence: q.text !== undefined && q.text !== t.text ? 1 : x.confidence }
        : x,
    ),
  });
}
export function setLine(
  doc: Doc,
  ids: Iterable<string>,
  p: { part?: Part; background?: boolean; spoken?: boolean },
): Doc {
  const set = new Set(ids),
    hit = doc.lines.some(
      (l) =>
        set.has(l.id) &&
        ((p.part !== undefined && l.part !== p.part) ||
          (p.background !== undefined && l.background !== p.background) ||
          (p.spoken !== undefined && !!l.spoken !== p.spoken)),
    );
  if (!hit) return doc;
  const own = (n: ENote) =>
    p.part !== undefined && n.line !== null && set.has(n.line) && n.part !== p.part;
  return {
    ...doc,
    lines: doc.lines.map((l) => (set.has(l.id) ? { ...l, ...p } : l)),
    notes: doc.notes.some(own)
      ? trimMoved(doc.notes, own, (n) => ({ ...n, part: p.part! }))
      : doc.notes,
  };
}
export function setTranslation(doc: Doc, lineId: string, lang: string, text: string): Doc {
  const line = find(doc, lineId),
    v = text.trim();
  if (!line || (line.translations[lang] ?? '') === v) return doc;
  const tr = { ...line.translations };
  if (v) tr[lang] = v;
  else delete tr[lang];
  return swap(doc, lineId, { ...line, translations: tr });
}
/** Add a line in an empty spot. Returns null when it does not fit. */
export function addLine(
  doc: Doc,
  start: number,
  text: string,
  part: Part = 'a',
  length = 3000,
): { doc: Doc; id: string } | null {
  const texts = tokenize(text);
  if (!texts.length) return null;
  const lane = laneOf({ part, background: false });
  let a = Math.max(0, Math.round(start)),
    b = a + length;
  for (const l of doc.lines) {
    if (laneOf(l) !== lane) continue;
    if (l.start_ms <= a && l.end_ms > a) a = l.end_ms;
    else if (l.start_ms > a) {
      b = Math.min(b, l.start_ms);
      break;
    }
  }
  b = Math.min(Math.max(b, a), a + length);
  if (b - a < texts.length * MIN_TOKEN) return null;
  const id = newLineId(doc.lines.map((l) => l.id)),
    line: ELine = {
      id,
      start_ms: a,
      end_ms: b,
      part,
      background: false,
      translations: {},
      origin: 'user',
      confidence: 1,
      tokens: retime([], texts, a, b),
    };
  return { id, doc: { ...doc, lines: sorted([...doc.lines, line]) } };
}
export function deleteLines(doc: Doc, ids: Iterable<string>): Doc {
  const set = new Set(ids),
    lines = doc.lines.filter((l) => !set.has(l.id));
  if (lines.length === doc.lines.length) return doc;
  return {
    ...doc,
    lines,
    notes: doc.notes.map((n) =>
      n.line !== null && set.has(n.line) ? { ...n, line: null, tok: null } : n,
    ),
    conflicts: doc.conflicts.map((c) =>
      set.has(c.line_id) && !c.resolved ? { ...c, resolved: true } : c,
    ),
  };
}
export function deleteTokens(doc: Doc, lineId: string, ids: Iterable<number>): Doc {
  const line = find(doc, lineId);
  if (!line) return doc;
  const set = new Set(ids),
    tokens = line.tokens.filter((t) => !set.has(t.id));
  if (tokens.length === line.tokens.length) return doc;
  if (!tokens.length) return deleteLines(doc, [lineId]);
  return {
    ...swap(doc, lineId, refit(line, tokens)),
    notes: doc.notes.map((n) => (n.tok !== null && set.has(n.tok) ? { ...n, tok: null } : n)),
  };
}
/** Distribute the words evenly within the line range. */
export function spread(doc: Doc, lineId: string): Doc {
  const line = find(doc, lineId);
  if (!line || line.tokens.length < 2) return doc;
  const a = line.tokens[0].start_ms,
    b = line.tokens.at(-1)!.end_ms;
  const tokens = spreadTexts(
    line.tokens.map((t) => t.text),
    a,
    b,
    (_, i) => line.tokens[i],
  );
  return tokens.every(
    (t, i) => t.start_ms === line.tokens[i].start_ms && t.end_ms === line.tokens[i].end_ms,
  )
    ? doc
    : swap(doc, lineId, { ...line, tokens });
}
/** Align words to note onsets. Words without a matching note are left as they are. */
export function alignToNotes(doc: Doc, lineId: string): Doc {
  const line = find(doc, lineId);
  if (!line) return doc;
  const span = new Map<number, [number, number]>();
  for (const n of doc.notes)
    if (n.line === lineId && n.tok !== null) {
      const s = span.get(n.tok);
      span.set(
        n.tok,
        s ? [Math.min(s[0], n.start_ms), Math.max(s[1], n.end_ms)] : [n.start_ms, n.end_ms],
      );
    }
  if (!span.size) return doc;
  const room = roomOf(doc, line);
  let cur = room.min;
  const tokens = line.tokens.map((t, i) => {
    const own = span.get(t.id),
      nx =
        line.tokens[i + 1] && (span.get(line.tokens[i + 1].id)?.[0] ?? line.tokens[i + 1].start_ms);
    const a = clamp(own?.[0] ?? t.start_ms, cur, room.max),
      b = clamp(own?.[1] ?? t.end_ms, a, Math.max(a, Math.min(room.max, nx ?? Infinity)));
    cur = b;
    return a === t.start_ms && b === t.end_ms ? t : { ...t, start_ms: a, end_ms: b };
  });
  return tokens.every((t, i) => t === line.tokens[i])
    ? doc
    : swap(doc, lineId, refit(line, tokens));
}
export const setOffset = (doc: Doc, ms: number): Doc => {
  const v = Math.round(clamp(ms, -30000, 30000));
  return v === doc.offset_ms ? doc : { ...doc, offset_ms: v };
};

/** The text of this line after adopting one of the two lyric versions. */
export function resolvedText(line: ELine, c: LyricConflict, useHeard: boolean): string {
  const old = lineText(line);
  if (c.use_heard === useHeard) return old;
  const [from, to] = useHeard ? [c.source_text, c.heard_text] : [c.heard_text, c.source_text];
  if (from && old.includes(from)) return old.replace(from, () => to);
  // The original text has been changed, or it is a missed word: find the position by time.
  let before = '',
    after = '';
  for (const t of line.tokens) {
    const mid = (t.start_ms + t.end_ms) / 2;
    if (mid < c.start_ms) before += t.text;
    else if (mid >= c.end_ms || !from) after += t.text;
  }
  return before + to + after;
}
export function resolveConflict(
  doc: Doc,
  id: string,
  useHeard: boolean,
  sourceOrigin: LyricOrigin = 'none',
): Doc {
  const c = doc.conflicts.find((x) => x.id === id);
  if (!c || (c.resolved && c.use_heard === useHeard)) return doc;
  let d = doc;
  const line = find(doc, c.line_id);
  if (line) {
    const text = resolvedText(line, c, useHeard);
    d = text.trim()
      ? setText(doc, line.id, text, useHeard ? 'model' : sourceOrigin)
      : deleteLines(doc, [line.id]);
  }
  return {
    ...d,
    conflicts: d.conflicts.map((x) =>
      x.id === id ? { ...x, use_heard: useHeard, resolved: true } : x,
    ),
  };
}
export const resolveAll = (doc: Doc, useHeard: boolean, origin?: LyricOrigin): Doc =>
  doc.conflicts
    .filter((c) => !c.resolved)
    .reduce((d, c) => resolveConflict(d, c.id, useHeard, origin), doc);
export const pending = (doc: Doc) => doc.conflicts.filter((c) => !c.resolved);

/** In untimed lyrics, place a new line after the given line (at the end when omitted). */
export function insertLine(
  doc: Doc,
  after: string | null,
  text: string,
  part: Part = 'a',
): { doc: Doc; id: string } | null {
  const texts = tokenize(text);
  if (!texts.length) return null;
  const id = newLineId(doc.lines.map((l) => l.id)),
    at = after === null ? -1 : doc.lines.findIndex((l) => l.id === after);
  const line: ELine = {
    id,
    start_ms: 0,
    end_ms: 0,
    part,
    background: false,
    translations: {},
    origin: 'user',
    confidence: 1,
    tokens: texts.map((x) => ({
      id: nextId(),
      text: x,
      start_ms: 0,
      end_ms: 0,
      ruby: null,
      roman: null,
      confidence: 1,
    })),
  };
  const lines = [...doc.lines];
  lines.splice(at < 0 ? lines.length : at + 1, 0, line);
  return { id, doc: { ...doc, lines } };
}
/**
 * Lay out times for untimed lyrics: tapped words use the tapped time, the rest are spread by
 * character count to the end of the song.
 */
export function layOut(doc: Doc, duration: number, taps: readonly Tap[] = []): Doc {
  const by = new Map(taps.map((t) => [t.tok, t])),
    rest = doc.lines.filter((l) => !l.tokens.some((t) => by.has(t.id))),
    SLOW = 450;
  let cur = taps.length ? 0 : Math.round(duration * 0.03);
  const place = (l: ELine, make: (t: EToken) => [number, number]): ELine => {
    const tokens = l.tokens.map((t) => {
      const [a, b] = make(t);
      return { ...t, start_ms: a, end_ms: b };
    });
    return {
      ...l,
      tokens,
      start_ms: tokens[0]?.start_ms ?? cur,
      end_ms: tokens.at(-1)?.end_ms ?? cur,
    };
  };
  const lines = new Map<string, ELine>();
  for (const l of doc.lines)
    if (!rest.includes(l))
      lines.set(
        l.id,
        place(l, (t) => {
          const x = by.get(t.id),
            a = Math.max(cur, x ? Math.round(x.start) : cur),
            b = Math.max(a + MIN_TOKEN, x ? Math.round(x.end) : a + SLOW);
          cur = b;
          return [a, b];
        }),
      );
  const size = (l: ELine) => l.tokens.length + 2,
    total = rest.reduce((n, l) => n + size(l), 0),
    unit = Math.max(MIN_TOKEN, (duration * 0.97 - cur) / Math.max(1, total)),
    len = Math.max(MIN_TOKEN, Math.min(SLOW, Math.floor(unit)));
  let at = cur;
  for (const l of rest) {
    let c = Math.round(at);
    lines.set(
      l.id,
      place(l, () => {
        const a = c;
        c += len;
        return [a, c];
      }),
    );
    at = Math.max(at + size(l) * unit, c);
  }
  return { ...doc, lines: sorted(doc.lines.map((l) => lines.get(l.id)!)) };
}

export type Tap = { line: string; tok: number; start: number; end: number };
/**
 * Apply the tap results. Word order does not change; when a line runs past the next, shorten its
 * last word, and if it still does not fit push the following lines back.
 */
export function applyTaps(doc: Doc, taps: readonly Tap[]): Doc {
  if (!taps.length) return doc;
  const by = new Map<string, Map<number, Tap>>();
  for (const t of taps) {
    let m = by.get(t.line);
    if (!m) by.set(t.line, (m = new Map()));
    m.set(t.tok, t);
  }
  const lines = doc.lines.map((l) => {
    const m = by.get(l.id);
    if (!m) return l;
    let cur = 0;
    const T = l.tokens.map((t) => {
      const x = m.get(t.id);
      return x
        ? {
            ...t,
            start_ms: Math.max(0, Math.round(x.start)),
            end_ms: Math.max(0, Math.round(x.end)),
            confidence: 1,
          }
        : t;
    });
    // Words that were not tapped and lie between tapped ones are squeezed into the gap.
    const tokens = T.map((t, i) => {
      const nx = T.slice(i + 1).find((_, k) => m.has(T[i + 1 + k].id)),
        hi = m.has(t.id) ? Infinity : (nx?.start_ms ?? Infinity),
        a = Math.max(cur, Math.min(t.start_ms, hi)),
        b = Math.max(a, Math.min(t.end_ms, nx?.start_ms ?? Infinity));
      cur = b;
      return { ...t, start_ms: a, end_ms: b };
    });
    // The confidence of the whole line updates with the tapped words; once all are tapped it is no
    // longer listed as uncertain.
    const confidence = Math.max(
      l.confidence,
      tokens.reduce((n, x) => n + x.confidence, 0) / Math.max(1, tokens.length),
    );
    return repairLine({
      ...l,
      tokens,
      confidence,
      start_ms: tokens[0]?.start_ms ?? l.start_ms,
      end_ms: tokens.at(-1)?.end_ms ?? l.end_ms,
    });
  });
  const lanes = new Map<string, ELine>(),
    out: ELine[] = [];
  for (let l of doc.lines.map((_, i) => lines[i])) {
    const lane = laneOf(l),
      p = lanes.get(lane);
    if (p && l.start_ms < p.end_ms && (by.has(p.id) || by.has(l.id))) {
      const last = p.tokens.at(-1);
      if (last && l.start_ms - last.start_ms >= MIN_TOKEN) {
        const fixed = {
          ...p,
          end_ms: l.start_ms,
          tokens: [
            ...p.tokens.slice(0, -1),
            { ...last, end_ms: Math.min(last.end_ms, l.start_ms) },
          ],
        };
        out[out.indexOf(p)] = fixed;
      } else {
        const d = p.end_ms - l.start_ms;
        l = {
          ...l,
          start_ms: l.start_ms + d,
          end_ms: l.end_ms + d,
          tokens: l.tokens.map((t) => ({ ...t, start_ms: t.start_ms + d, end_ms: t.end_ms + d })),
        };
      }
    }
    lanes.set(lane, l);
    out.push(l);
  }
  return { ...doc, lines: sorted(out) };
}
