/** 匯出哪一段。時間都是歌曲毫秒；長度依成品計算，所以要乘上演唱的速度 `rate`。 */
import type { Section } from '@/lib/api/types';
import type { PLine } from '@/stage/chart/prepare';
import { fadeGain } from './timing';

export type Range = [from: number, to: number];
/** 最短的長度（成品毫秒）。 */
export const MIN_MS = 3000;
/** 剪開的兩端淡入與淡出（成品毫秒），聲音與畫面相同。 */
export const FADE_IN = 400,
  FADE_OUT = 1200;
/** 自動選的長度最多比要求的短這麼多。 */
const SHORT = 0.75;
/** 吸附的位置：可以從哪裡開始、在哪裡結束，才不會切到句子。 */
export type Marks = { starts: number[]; ends: number[] };
type Span = Pick<PLine, 'start_ms' | 'end_ms'>;

/** `lines` 依開始時間排列。前一句還沒唱完時不在那裡剪。 */
export function marksOf(lines: Span[], end: number): Marks {
  const starts = [0],
    ends: number[] = [];
  let last = 0;
  lines.forEach((l, i) => {
    if (last <= l.start_ms + 150)
      starts.push(Math.min(l.start_ms, Math.max(last, l.start_ms - 300)));
    last = Math.max(last, l.end_ms);
    const next = lines[i + 1]?.start_ms ?? Infinity;
    if (last <= next + 150)
      ends.push(Math.min(end, Math.max(Math.min(last, next), Math.min(last + 700, next - 60))));
  });
  ends.push(end);
  return { starts: [...new Set(starts)].filter((x) => x < end), ends: [...new Set(ends)] };
}
const clamp = (v: number, a: number, z: number) => Math.max(a, Math.min(z, v));
/** 最近的位置；都離得太遠時保持原樣。 */
export function snap(list: number[], ms: number, within: number): number {
  let best = ms,
    d = within;
  for (const x of list)
    if (Math.abs(x - ms) <= d) {
      d = Math.abs(x - ms);
      best = x;
    }
  return best;
}
export type Room = {
  marks: Marks;
  end: number;
  /** 最短的長度，歌曲毫秒 */ min: number;
  /** 多近才吸附 */ within: number;
};
export const moveStart = (r: Range, ms: number, o: Room): Range => [
  clamp(snap(o.marks.starts, clamp(ms, 0, o.end), o.within), 0, Math.max(0, r[1] - o.min)),
  r[1],
];
export const moveEnd = (r: Range, ms: number, o: Room): Range => [
  r[0],
  clamp(snap(o.marks.ends, clamp(ms, 0, o.end), o.within), Math.min(o.end, r[0] + o.min), o.end),
];
/** 整段移動，長度不變；開頭會吸附。 */
export function moveAll(r: Range, from: number, o: Room): Range {
  const n = Math.min(o.end, r[1] - r[0]),
    a = clamp(snap(o.marks.starts, clamp(from, 0, o.end - n), o.within), 0, o.end - n);
  return [a, a + n];
}
/** 從 `at` 附近的句子開始，取不超過 `length` 的一段：盡量停在句子之間。靠近歌曲結尾時往前移。 */
export function pick(at: number, length: number, m: Marks, end: number): Range {
  if (length >= end) return [0, end];
  const from = snap(m.starts, clamp(at, 0, end), 2500),
    late = from + length > end,
    a = late
      ? (m.starts.find((x) => x >= end - length && x < end - length * SHORT) ?? end - length)
      : from,
    z = Math.min(end, a + length),
    stop = m.ends.findLast((x) => x <= z + 1);
  return [a, stop !== undefined && stop - a >= length * SHORT ? stop : z];
}
/** 副歌：播放位置之後的第一個，沒有就用第一個。已經選了副歌時換下一個。 */
export function chorusOf(
  sections: Section[],
  m: Marks,
  end: number,
  at: number,
  now: Range | null,
): Range | null {
  const list = sections
    .filter((s) => s.kind === 'chorus' && s.end_ms > s.start_ms && s.start_ms < end)
    .sort((a, b) => a.start_ms - b.start_ms)
    .map((s): Range => [
      snap(m.starts, s.start_ms, 1500),
      snap(m.ends, Math.min(end, s.end_ms), 1500),
    ])
    .filter(([a, b]) => b > a);
  if (!list.length) return null;
  const same = now ? list.findIndex((r) => equal(r, now)) : -1;
  return same >= 0 ? list[(same + 1) % list.length] : (list.find((r) => r[0] >= at) ?? list[0]);
}
const equal = (a: Range, b: Range) => Math.abs(a[0] - b[0]) < 1 && Math.abs(a[1] - b[1]) < 1;
export const sameRange = (a: Range | null, b: Range | null) => (a && b ? equal(a, b) : a === b);
/** 存下來的範圍可能屬於長度不同的檔案；不能用時回傳 null（整首）。 */
export function fit(r: Range | null, end: number, min = 1000): Range | null {
  if (!r) return null;
  const a = clamp(r[0], 0, end),
    b = clamp(r[1], 0, end);
  return b - a < min || (a <= 0 && b >= end) ? null : [a, b];
}

/** 要剪出來的一段；`in`、`out` 是淡入淡出（成品毫秒），歌曲本來的開頭與結尾是 0。 */
export type Cut = {
  from: number;
  to: number;
  in: number;
  out: number;
  /** 結尾有剪掉東西 */ ends: boolean;
};
export function cutOf(range: Range | null, end: number, fade: boolean): Cut | null {
  const r = fit(range, end);
  return (
    r && {
      from: r[0],
      to: r[1],
      in: fade && r[0] > 0 ? FADE_IN : 0,
      out: fade && r[1] < end ? FADE_OUT : 0,
      ends: r[1] < end,
    }
  );
}
/** t 時刻的淡入淡出 0–1。 */
export const levelAt = (c: Cut | null, t: number, rate = 1) =>
  c ? fadeGain((t - c.from) / rate, c.in) * fadeGain((c.to - t) / rate, c.out) : 1;
