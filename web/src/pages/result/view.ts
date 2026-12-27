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
/** 逐句成績對上歌詞。歌詞重新對時後可能少了某些句子，對不上的略過。 */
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
/** 某個時間點對應的句子；句子之間取最近、相差不超過 slack 的。 */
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
const median = (v: number[]) => {
  const s = [...v].sort((a, b) => a - b);
  return s[s.length >> 1];
};
/** 評分每句統一移一次八度，畫面也照做，歌聲才會落在目標音旁邊。回傳 MIDI，NaN 為沒唱。`notes` 需已加上 Key 並依時間排序。 */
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
/** 顯示的音高範圍：涵蓋目標音，上下各留 3 個半音，至少 14 個半音。 */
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
/** 同一首歌、同一人的歷次成績，由舊到新。 */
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
