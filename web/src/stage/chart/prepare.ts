import type { Chart, Line, Note, Part, Token } from '@/lib/api/types';

export type PLine = Line & {
  index: number;
  /** Top (0) or lower (1, 2…) in the two-line layout */
  slot: number;
  paragraph: number;
  /** Backing vocals that appear at the same time */
  under: Line[];
  /** The time it finishes being sung, including backing vocals */
  until: number;
  lastNote: number;
};
export type Paragraph = {
  start: number;
  end: number;
  first: number;
  last: number;
  low: number;
  high: number;
};
export type Prepared = {
  chart: Chart;
  lines: PLine[];
  notes: Note[];
  paragraphs: Paragraph[];
  parts: Part[];
  /** Whether each part has passages that are simultaneous but at different pitches */
  overlapping: boolean;
  /**
   * When one person sings everything, the notes that are simultaneous with another part but differ
   */
  rivals: Map<Note, Rival>;
  /** Times of spoken lines: there is no pitch to hit, only rhythm */
  said: [number, number][];
  /** Untimed lyrics, listed in full to be scrolled by hand; lines is empty in this case */
  text: Line[] | null;
  end: number;
  ends: Float64Array;
};

/**
 * Notes where only one can be chosen: `own` are those of the same line (or just this note),
 * `others` are of the other simultaneous lines.
 */
export type Rival = { own: Note[]; others: Note[][] };

/** A gap longer than this counts as a break, and the lyrics are hidden for the time being. */
export const GAP_MS = 5000;
const MIN_SPAN = 14;

/** Apply the global offset, so no later module has to deal with offset_ms. */
export function shifted(c: Chart): Chart {
  const o = c.offset_ms;
  if (!o) return c;
  const f = <T extends { start_ms: number; end_ms: number }>(x: T): T => ({
    ...x,
    start_ms: Math.max(0, x.start_ms + o),
    end_ms: Math.max(0, x.end_ms + o),
  });
  return {
    ...c,
    offset_ms: 0,
    notes: c.notes.map(f),
    lines: c.lines.map((l) => ({ ...f(l), tokens: l.tokens.map(f) })),
    beats_ms: c.beats_ms.map((b) => Math.max(0, b + o)),
  };
}
/** Plain-text lyrics: all lines have the same start time. */
export const isUntimed = (c: Chart) => {
  const l = c.lines;
  return (
    l.length > 0 &&
    l.every((x) => x.start_ms === l[0].start_ms) &&
    (l.length > 1 || l[0].end_ms <= l[0].start_ms)
  );
};
const CJK = /[\u3040-\u30ff\u3400-\u9fff\uf900-\ufaff]/,
  unit = (s: string) =>
    s.match(
      /[\u3040-\u30ff\u3400-\u9fff\uf900-\ufaff]|[^\s\u3040-\u30ff\u3400-\u9fff\uf900-\ufaff]+\s*|\s+/g,
    ) ?? [];
/** Line timing only: the whole line is one token, or every word has the same time and no length. */
export function lineTimed(l: Line): boolean {
  const k = l.tokens;
  if (!k.length) return false;
  if (k.length === 1)
    return (
      k[0].end_ms <= k[0].start_ms || unit(k[0].text.trim()).length > (CJK.test(k[0].text) ? 2 : 1)
    );
  return (
    k.every((x) => x.end_ms <= x.start_ms) ||
    k.every((x) => x.start_ms === k[0].start_ms && x.end_ms === k[0].end_ms)
  );
}
/**
 * Lines with line timing only: split into units that can wrap, all lighting up together at the
 * start; without an end time it runs to the next line.
 */
function whole(lines: Line[]): Line[] {
  return lines.map((l, i) => {
    if (!lineTimed(l)) return l;
    const next =
        lines.slice(i + 1).find((x) => x.start_ms > l.start_ms && !x.background)?.start_ms ??
        l.start_ms + 5000,
      end_ms =
        l.end_ms > l.start_ms + 200
          ? l.end_ms
          : Math.max(l.start_ms + 500, Math.min(next - 50, l.start_ms + 8000));
    const tokens =
      l.tokens.length > 1
        ? l.tokens
        : unit(l.tokens[0].text).map((text): Token => ({
            ...l.tokens[0],
            text,
            ruby: null,
            roman: null,
          }));
    return {
      ...l,
      end_ms,
      tokens: tokens.map((x) => ({ ...x, start_ms: l.start_ms, end_ms: l.start_ms })),
    };
  });
}
export function prepare(raw: Chart): Prepared {
  const text = isUntimed(raw) ? raw.lines : null,
    moved = shifted(raw),
    chart = text ? { ...moved, lines: [] } : { ...moved, lines: whole(moved.lines) },
    all = chart.lines
      .filter((l) => l.tokens.length)
      .sort((a, b) => a.start_ms - b.start_ms || a.end_ms - b.end_ms),
    main = all.filter((l) => !l.background),
    back = all.filter((l) => l.background);
  const lines: PLine[] = main.map((l, index) => ({
    ...l,
    index,
    slot: 0,
    paragraph: 0,
    under: [],
    until: 0,
    lastNote: 0,
  }));
  const loose: Line[] = [];
  for (const b of back) {
    let best: PLine | null = null,
      score = 0;
    for (const l of lines) {
      const o = Math.min(b.end_ms, l.end_ms + 1500) - Math.max(b.start_ms, l.start_ms - 200);
      if (o > score) {
        score = o;
        best = l;
      }
    }
    if (best) best.under.push(b);
    else loose.push(b);
  }
  for (const b of loose)
    lines.push({ ...b, index: 0, slot: 0, paragraph: 0, under: [], until: 0, lastNote: 0 });
  lines
    .sort((a, b) => a.start_ms - b.start_ms)
    .forEach((l, i) => {
      l.index = i;
      l.until = l.under.reduce((a, u) => Math.max(a, u.end_ms), l.end_ms);
    });
  const said = chart.lines
    .filter((l) => l.spoken && !l.background)
    .map((l): [number, number] => [l.start_ms, l.end_ms]);
  const words = hasWords(moved),
    notes = chart.notes
      .filter(
        (n) =>
          n.end_ms > n.start_ms && words(n) && !(n.line != null && chart.lines[n.line]?.spoken),
      )
      .sort((a, b) => a.start_ms - b.start_ms),
    paragraphs: Paragraph[] = [];
  let end = -Infinity,
    prev = -1;
  const busy: number[] = [];
  for (const l of lines) {
    if (l.start_ms - end >= GAP_MS || !paragraphs.length) {
      paragraphs.push({
        start: l.start_ms,
        end: l.end_ms,
        first: l.index,
        last: l.index,
        low: 0,
        high: 0,
      });
      prev = -1;
      busy.length = 0;
    }
    const p = paragraphs[paragraphs.length - 1];
    end = Math.max(end, l.until);
    p.end = end;
    p.last = l.index;
    l.paragraph = paragraphs.length - 1;
    // Alternate between top and bottom; overlapping lines (two people singing different words at
    // once) must not share a slot.
    let s = prev === 0 ? 1 : 0;
    if ((busy[s] ?? -1) > l.start_ms)
      s = [0, 1, 2, 3].find((k) => (busy[k] ?? -1) <= l.start_ms) ?? 3;
    l.slot = s;
    busy[s] = l.end_ms;
    prev = s > 1 ? 1 : s;
  }
  for (const p of paragraphs) {
    let lo = Infinity,
      hi = -Infinity;
    for (const n of notes)
      if (n.end_ms > p.start - 500 && n.start_ms < p.end + 500) {
        lo = Math.min(lo, n.midi);
        hi = Math.max(hi, n.midi);
      }
    if (lo > hi) {
      lo = 57;
      hi = 69;
    }
    const pad = Math.max(2, (MIN_SPAN - (hi - lo)) / 2);
    p.low = lo - pad;
    p.high = hi + pad;
  }
  const ends = new Float64Array(notes.length);
  let m = 0;
  notes.forEach((n, i) => {
    m = Math.max(m, n.end_ms);
    ends[i] = m;
  });
  let overlapping = false;
  for (let i = 1; i < notes.length && !overlapping; i++)
    for (let j = i - 1; j >= Math.max(0, i - 4); j--)
      if (
        notes[j].part !== notes[i].part &&
        notes[j].end_ms > notes[i].start_ms + 60 &&
        Math.abs(notes[j].midi - notes[i].midi) > 0.5
      ) {
        overlapping = true;
        break;
      }
  const last = lines.reduce((a, l) => Math.max(a, l.end_ms), 0);
  return {
    chart,
    lines,
    notes,
    paragraphs,
    parts: [...new Set([...lines.map((l) => l.part), ...notes.map((n) => n.part)])],
    overlapping,
    rivals: rivalsOf(chart, notes),
    said,
    text,
    end: Math.max(last, m),
    ends,
  };
}

/**
 * Whether this note has words to sing, with the same rules as `Chart::has_words` in kara-core:
 * passages without lyrics are often chopped vocals used as an instrument, and are neither shown nor
 * scored. When the whole song has no lyrics or is not yet aligned, every note counts as having
 * them.
 */
export function hasWords(c: Pick<Chart, 'lines'>): (n: Note) => boolean {
  const main = c.lines.filter((l) => !l.background),
    known = main.length > 0 && main.every((l) => l.end_ms > l.start_ms);
  return (n) =>
    !known || n.line != null || c.lines.some((l) => n.start_ms < l.end_ms && l.start_ms < n.end_ms);
}

/** How many semitones apart two pitches are, ignoring octaves. */
const apart = (a: number, b: number) => {
  const d = Math.abs(a - b) % 12;
  return Math.min(d, 12 - d);
};
/**
 * When different parts sing different notes at once, one person can sing only one of the lines.
 * Same conditions as scoring (`find_rivals` in kara-dsp): the overlap exceeds 35% of the shorter
 * line and they differ for at least 25% of that time; with less overlap only the notes that touch
 * are considered. In a line sung together, two people with their own melodies also count as two
 * lines.
 */
function rivalsOf(c: Chart, notes: Note[]): Map<Note, Rival> {
  type Voice = object;
  const out = new Map<Note, Rival>(),
    of = (n: Note) => (n.line == null ? undefined : c.lines[n.line]),
    touch: [Note, Note, number][] = [],
    lines = new Map<Voice, Note[]>(),
    pairs = new Map<Voice, Map<Voice, number>>(),
    split = new Map<Line, Map<Part, Voice>>();
  const long = notes.reduce((a, n) => Math.max(a, n.end_ms - n.start_ms), 0);
  notes.forEach((n, i) => {
    if (of(n)?.background) return;
    for (let j = i - 1; j >= 0 && notes[j].start_ms + long > n.start_ms; j--) {
      const o = notes[j],
        ms = Math.min(o.end_ms, n.end_ms) - n.start_ms;
      if (o.part !== n.part && ms >= 60 && apart(o.midi, n.midi) > 0.5 && !of(o)?.background)
        touch.push([o, n, ms]);
    }
  });
  if (!touch.length) return out;
  for (const [a, b] of touch) {
    const l = of(a);
    if (l && l === of(b)) split.set(l, new Map());
  }
  const voice = (n: Note): Voice | undefined => {
    const l = of(n),
      m = l && split.get(l);
    if (!m) return l;
    let v = m.get(n.part);
    if (!v) m.set(n.part, (v = {}));
    return v;
  };
  for (const n of notes) {
    const v = voice(n);
    if (!v || of(n)!.background) continue;
    const l = lines.get(v);
    if (l) l.push(n);
    else lines.set(v, [n]);
  }
  for (const [a, b, ms] of touch) {
    const x = voice(a),
      y = voice(b);
    if (x && y && x !== y)
      for (const [p, q] of [
        [x, y],
        [y, x],
      ]) {
        const m = pairs.get(p) ?? new Map<Voice, number>();
        m.set(q, (m.get(q) ?? 0) + ms);
        pairs.set(p, m);
      }
  }
  const range = (l: Note[]): [number, number] => [
    l[0].start_ms,
    l.reduce((a, n) => Math.max(a, n.end_ms), 0),
  ];
  for (const [l, m] of pairs)
    for (const [o, ms] of m) {
      const own = lines.get(l)!,
        other = lines.get(o)!,
        [a, b] = range(own),
        [x, y] = range(other),
        from = Math.max(a, x),
        to = Math.min(b, y),
        short = b - a <= y - x ? own : other,
        len = Math.min(b - a, y - x),
        sung = short.reduce(
          (s, n) => s + Math.max(0, Math.min(n.end_ms, to) - Math.max(n.start_ms, from)),
          0,
        );
      if (to - from >= 0.35 * len && ms >= 0.25 * sung)
        for (const n of own) {
          const r = out.get(n);
          if (r) r.others.push(other);
          else out.set(n, { own, others: [other] });
        }
    }
  for (const [a, b] of touch)
    for (const [n, o] of [
      [a, b],
      [b, a],
    ]) {
      const r = out.get(n);
      if (!r) out.set(n, { own: [n], others: [[o]] });
      else if (r.own.length === 1) r.others.push([o]);
    }
  return out;
}

/** The index of the first `a[i] > v`; a must be increasing. */
export function above(a: ArrayLike<number>, v: number): number {
  let lo = 0,
    hi = a.length;
  while (lo < hi) {
    const m = (lo + hi) >> 1;
    if (a[m] > v) hi = m;
    else lo = m + 1;
  }
  return lo;
}
/**
 * The range of notes [i, j) intersecting [from, to]. The range may include a few short notes that
 * already ended; skip them when drawing.
 */
export function visibleNotes(p: Prepared, from: number, to: number): [number, number] {
  const i = above(p.ends, from);
  let lo = i,
    hi = p.notes.length;
  while (lo < hi) {
    const m = (lo + hi) >> 1;
    if (p.notes[m].start_ms > to) hi = m;
    else lo = m + 1;
  }
  return [i, lo];
}
/**
 * The note at time t (or the next upcoming one), used to decide which octave to fold the singing
 * into. With several notes at once, take the one closest to `midi`.
 */
export function noteNear(p: Prepared, t: number, part: Part, reach = 400, midi = NaN): Note | null {
  const [a, b] = visibleNotes(p, t - reach, t + reach);
  let best: Note | null = null,
    d = Infinity;
  for (let i = a; i < b; i++) {
    const n = p.notes[i];
    if (part !== 'all' && n.part !== 'all' && n.part !== part) continue;
    let g = t < n.start_ms ? n.start_ms - t : t >= n.end_ms ? t - n.end_ms + 1 : 0;
    /* While singing one of the lines, a short pause within it does not switch to the other line. */
    if (part === 'all' && p.rivals.has(n)) g = Math.max(0, g - 200);
    if (g < d || (g === 0 && best && apart(n.midi, midi) < apart(best.midi, midi))) {
      d = g;
      best = n;
    }
  }
  return d <= reach ? best : null;
}
export function paragraphAt(p: Prepared, t: number): Paragraph | null {
  for (const x of p.paragraphs) if (t < x.end + 600) return x;
  return p.paragraphs[p.paragraphs.length - 1] ?? null;
}
/** The line being sung; otherwise the next one. Returns −1 when all have been sung. */
export function lineAt(p: Prepared, t: number, tail = 0): number {
  for (const l of p.lines) if (t < l.end_ms + tail) return l.index;
  return -1;
}

export type Interlude = { start: number; end: number; intro: boolean };
/** Whether this is currently an intro or a break. */
export function interlude(p: Prepared, t: number): Interlude | null {
  let end = 0;
  for (let i = 0; i < p.paragraphs.length; i++) {
    const q = p.paragraphs[i];
    if (t < q.start)
      return t >= end && q.start - end >= GAP_MS
        ? { start: end, end: q.start, intro: i === 0 }
        : null;
    if (t < q.end) return null;
    end = q.end;
  }
  return null;
}

/**
 * After skipping, how much time is left to get ready before the next line (real time, not song
 * time).
 */
const READY_MS = 4000;
/**
 * Wait a moment after singing before a skip is allowed, so that the tail of the note can still be
 * scored.
 */
const TAIL_MS = 1000;
/** No need to skip if it saves less than this. */
const WORTH_MS = 3000;
export type Rest = { kind: 'intro' | 'interlude' | 'outro'; /** Where to skip to */ to: number };
/**
 * A stretch where nobody has to sing and that is worth skipping. Untimed lyrics cannot tell, so
 * never skip.
 */
export function skippable(p: Prepared, t: number, rate: number, duration: number): Rest | null {
  if (!p.paragraphs.length) return null;
  const i = p.paragraphs.findIndex((q) => t < q.end + TAIL_MS * rate),
    q = p.paragraphs[i];
  const rest: Rest = q
    ? { kind: i ? 'interlude' : 'intro', to: q.start - READY_MS * rate }
    : { kind: 'outro', to: duration };
  return rest.to - t >= WORTH_MS * rate ? rest : null;
}
