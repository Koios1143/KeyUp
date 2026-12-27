import type { Doc } from './model';

/** 畫面座標與吸附。所有 x 以原曲時間（毫秒）計算，已包含整體位移。 */
export type View = { t0: number; scale: number; m1: number; row: number }; // t0 左緣毫秒；scale px/ms；m1 頂端 MIDI；row 每半音 px
export const MIN_SCALE = 0.002,
  MAX_SCALE = 1.2,
  MIN_ROW = 7,
  MAX_ROW = 30;
export const clampRow = (r: number) => Math.min(MAX_ROW, Math.max(MIN_ROW, r));
export const xOf = (v: View, ms: number) => (ms - v.t0) * v.scale;
export const msOf = (v: View, x: number) => v.t0 + x / v.scale;
export const yOf = (v: View, midi: number) => (v.m1 - midi) * v.row;
export const midiOf = (v: View, y: number) => v.m1 - y / v.row;
export function fit(v: View, width: number, duration: number): View {
  const lo = Math.max(MIN_SCALE, Math.min(0.05, width / Math.max(1, duration))),
    scale = Math.min(MAX_SCALE, Math.max(lo, v.scale)),
    span = width / scale,
    max = Math.max(0, duration - span * 0.9);
  const t0 = Math.min(max, Math.max(-Math.min(400, span * 0.03), v.t0));
  return t0 === v.t0 && scale === v.scale ? v : { ...v, t0, scale };
}
/** 以 x 為中心縮放。 */
export const zoomAt = (v: View, x: number, k: number, width: number, duration: number): View => {
  const ms = msOf(v, x),
    a = fit({ ...v, scale: v.scale * k }, width, duration);
  return fit({ ...a, t0: ms - x / a.scale }, width, duration);
};
/** 顯示 [a, b]，左右留邊。 */
export const show = (
  v: View,
  a: number,
  b: number,
  width: number,
  duration: number,
  pad = 0.12,
): View => {
  const span = Math.max(300, b - a) * (1 + pad * 2),
    s = fit({ ...v, scale: width / span }, width, duration).scale;
  return fit({ ...v, scale: s, t0: (a + b) / 2 - width / s / 2 }, width, duration);
};

/** 第一個 `end > ms` 的索引（依 start 排序；`longest` 為最長的項目長度）。 */
export function firstVisible(
  list: readonly { start_ms: number; end_ms: number }[],
  ms: number,
  longest: number,
): number {
  let lo = 0,
    hi = list.length;
  const t = ms - longest;
  while (lo < hi) {
    const m = (lo + hi) >> 1;
    if (list[m].start_ms < t) lo = m + 1;
    else hi = m;
  }
  return lo;
}
const cache = new WeakMap<object, number>();
export const longest = (list: readonly { start_ms: number; end_ms: number }[]) => {
  let v = cache.get(list);
  if (v === undefined) {
    v = 0;
    for (const x of list) v = Math.max(v, x.end_ms - x.start_ms);
    cache.set(list, v);
  }
  return v;
};

export type SnapMode = 'off' | 'edge' | '1' | '2' | '4' | '8';
const near = (list: readonly number[], v: number): number | null => {
  if (!list.length) return null;
  let lo = 0,
    hi = list.length;
  while (lo < hi) {
    const m = (lo + hi) >> 1;
    if (list[m] < v) lo = m + 1;
    else hi = m;
  }
  const a = list[lo - 1],
    b = list[lo];
  return a === undefined ? b : b === undefined ? a : v - a <= b - v ? a : b;
};
/** 最近的格線。超出節拍範圍時，用頭尾的拍長延伸。 */
export function gridAt(beats: readonly number[], ms: number, div: number): number | null {
  if (beats.length < 2) return null;
  let lo = 0,
    hi = beats.length;
  while (lo < hi) {
    const m = (lo + hi) >> 1;
    if (beats[m] <= ms) lo = m + 1;
    else hi = m;
  }
  const i = Math.min(beats.length - 2, Math.max(0, lo - 1)),
    a = beats[i],
    len = beats[i + 1] - a;
  if (len <= 0) return a;
  const s = len / div;
  return Math.round(a + Math.round((ms - a) / s) * s);
}
/** 字與音符的邊界（原曲時間、已排序），略過正在拖曳的項目。 */
export function edges(doc: Doc, a: number, b: number, skip: ReadonlySet<number>): number[] {
  const out: number[] = [],
    o = doc.offset_ms;
  for (
    let i = firstVisible(doc.lines, a - o, longest(doc.lines));
    i < doc.lines.length && doc.lines[i].start_ms <= b - o;
    i++
  )
    for (const t of doc.lines[i].tokens)
      if (!skip.has(t.id)) out.push(t.start_ms + o, t.end_ms + o);
  for (
    let i = firstVisible(doc.notes, a - o, longest(doc.notes));
    i < doc.notes.length && doc.notes[i].start_ms <= b - o;
    i++
  )
    if (!skip.has(doc.notes[i].id)) out.push(doc.notes[i].start_ms + o, doc.notes[i].end_ms + o);
  return out.sort((x, y) => x - y);
}
/** 吸附到最近的目標；超出 `reach` 毫秒則不變。 */
export function snap(
  ms: number,
  mode: SnapMode,
  reach: number,
  ctx: { beats: readonly number[]; edges: readonly number[]; playhead?: number },
): number {
  if (mode === 'off') return Math.round(ms);
  let best: number | null = null;
  const take = (c: number | null | undefined, r = reach) => {
    if (
      c != null &&
      Math.abs(c - ms) <= r &&
      (best === null || Math.abs(c - ms) < Math.abs(best - ms))
    )
      best = c;
  };
  take(near(ctx.edges, ms));
  take(ctx.playhead);
  if (mode !== 'edge' && best === null) take(gridAt(ctx.beats, ms, Number(mode)), Infinity);
  return Math.round(best ?? ms);
}
export const stamp = (ms: number) => {
  const s = Math.max(0, ms),
    m = Math.floor(s / 60000);
  return `${m}:${((s % 60000) / 1000).toFixed(2).padStart(5, '0')}`;
};
