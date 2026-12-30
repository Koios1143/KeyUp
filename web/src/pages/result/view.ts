import type {
  Chart,
  Line,
  LineScore,
  Note,
  Part,
  Performance,
  ScoreResult,
  Technique,
} from '@/lib/api/types';

export type Row = { line: Line; score: LineScore; n: number; text: string };
export const lineText = (l: Line) =>
  l.tokens
    .map((x) => x.text)
    .join('')
    .trim();
/**
 * Match per-line scores to the lyrics. Some lines may be missing after the lyrics are realigned;
 * skip those that do not match.
 */
export function rows(chart: Chart | null, score: ScoreResult | null | undefined): Row[] {
  if (!chart || !score) return [];
  const by = new Map(score.lines.map((x) => [x.line_id, x]));
  let n = 0;
  return chart.lines.flatMap((line) => {
    const s = by.get(line.id);
    return s ? [{ line, score: s, n: ++n, text: lineText(line) }] : [];
  });
}
export const isMine = (n: { part: Part }, part: Part) =>
  part === 'all' || n.part === 'all' || n.part === part;
/** The line for a given time; between lines, the nearest one within slack. */
export function rowAt(list: Row[], ms: number, slack = 1500): Row | null {
  let best: Row | null = null,
    d = slack;
  for (const r of list) {
    const x =
      ms < r.line.start_ms ? r.line.start_ms - ms : ms > r.line.end_ms ? ms - r.line.end_ms : 0;
    if (x === 0) return r;
    if (x < d) {
      d = x;
      best = r;
    }
  }
  return best;
}
/** The line being sung at a given time. Where lines overlap, the one that started last. */
export function lineAt(list: Row[], ms: number): Row | null {
  let best: Row | null = null;
  for (const r of list)
    if (ms >= r.line.start_ms && ms <= r.line.end_ms)
      if (!best || r.line.start_ms >= best.line.start_ms) best = r;
  return best;
}
const median = (v: number[]) => {
  const s = [...v].sort((a, b) => a - b);
  return s[s.length >> 1];
};
/**
 * Scoring shifts each line by a single octave, and the display does the same so the singing lands
 * next to the target notes. Returns MIDI, NaN where nothing was sung. `notes` must already include
 * the key and be sorted by time.
 */
export function foldTrace(
  trace: number[],
  hop: number,
  notes: Note[],
  chart: Chart,
): { midi: Float32Array; moved: boolean } {
  const midi = new Float32Array(trace.length).fill(NaN);
  let moved = false,
    shift = 0,
    from = 0;
  const groups = new Map<number, Note[]>();
  for (const n of notes) {
    const k = n.line ?? -1,
      g = groups.get(k);
    if (g) g.push(n);
    else groups.set(k, [n]);
  }
  const spans = [...groups]
    .map(([k, g]) => ({ g, end: Math.max(chart.lines[k]?.end_ms ?? 0, g[g.length - 1].end_ms) }))
    .sort((a, b) => a.end - b.end);
  spans.forEach(({ g, end }, i) => {
    const d: number[] = [];
    for (const n of g)
      for (let k = Math.ceil(n.start_ms / hop); k * hop < n.end_ms && k < trace.length; k++)
        if (trace[k]) d.push(trace[k] / 100 - n.midi);
    if (d.length) shift = Math.round(median(d) / 12) * 12;
    if (shift) moved = true;
    const to =
      i === spans.length - 1 ? trace.length : Math.min(trace.length, Math.ceil((end + 400) / hop));
    for (let k = from; k < to; k++) if (trace[k]) midi[k] = trace[k] / 100 - shift;
    from = Math.max(from, to);
  });
  return { midi, moved };
}
/**
 * Displayed pitch range: covers the target notes with 3 semitones of margin above and below, at
 * least 14 semitones.
 */
export function pitchSpan(notes: Note[]): [number, number] {
  let lo = Infinity,
    hi = -Infinity;
  for (const n of notes) {
    lo = Math.min(lo, n.midi);
    hi = Math.max(hi, n.midi);
  }
  if (lo > hi) return [53, 67];
  lo -= 3;
  hi += 3;
  const pad = Math.max(0, 14 - (hi - lo)) / 2;
  return [lo - pad, hi + pad];
}
/** Past scores of the same person on the same song, oldest first. */
export const attempts = (list: Performance[], song: string) =>
  list.filter((p) => p.song_id === song && p.score).sort((a, b) => a.sung_at - b.sung_at);
export function countTechniques(s: ScoreResult): { kind: Technique; at: number[] }[] {
  const m = new Map<Technique, number[]>();
  for (const h of s.techniques) m.set(h.kind, [...(m.get(h.kind) ?? []), h.start_ms]);
  return [...m].map(([kind, at]) => ({ kind, at })).sort((a, b) => b.at.length - a.at.length);
}
export const signed = (n: number, digits = 1) => {
  const v = Number(n.toFixed(digits));
  return v > 0
    ? `+${v.toFixed(digits)}`
    : v < 0
      ? `−${(-v).toFixed(digits)}`
      : `±${(0).toFixed(digits)}`;
};
