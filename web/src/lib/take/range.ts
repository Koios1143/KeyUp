/**
 * Which segment to export. All times are song milliseconds; lengths are computed on the output, so
 * multiply by the performance speed `rate`.
 */
import type { Section } from '@/lib/api/types';
import type { PLine } from '@/stage/chart/prepare';
import { fadeGain } from './timing';

export type Range = [from: number, to: number];
/** Minimum length (output milliseconds). */
export const MIN_MS = 3000;
/** Fade in and out at the cut ends (output milliseconds), the same for audio and video. */
export const FADE_IN = 400,
  FADE_OUT = 1200;
/** An automatically chosen length is shorter than requested by at most this much. */
const SHORT = 0.75;
/** Snap positions: where a cut can start and end without cutting a line. */
export type Marks = { starts: number[]; ends: number[] };
type Span = Pick<PLine, 'start_ms' | 'end_ms'>;

/** `lines` are ordered by start time. No cut where the previous line has not finished. */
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
/** The nearest position; unchanged if all are too far. */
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
  /** Minimum length, song milliseconds */
  min: number;
  /** How close before snapping */
  within: number;
};
export const moveStart = (r: Range, ms: number, o: Room): Range => [
  clamp(snap(o.marks.starts, clamp(ms, 0, o.end), o.within), 0, Math.max(0, r[1] - o.min)),
  r[1],
];
export const moveEnd = (r: Range, ms: number, o: Room): Range => [
  r[0],
  clamp(snap(o.marks.ends, clamp(ms, 0, o.end), o.within), Math.min(o.end, r[0] + o.min), o.end),
];
/** Move the whole segment without changing its length; the start snaps. */
export function moveAll(r: Range, from: number, o: Room): Range {
  const n = Math.min(o.end, r[1] - r[0]),
    a = clamp(snap(o.marks.starts, clamp(from, 0, o.end - n), o.within), 0, o.end - n);
  return [a, a + n];
}
/**
 * Starting from a line near `at`, take a segment no longer than `length`, stopping between lines
 * where possible. Near the end of the song, shift earlier.
 */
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
/**
 * Chorus: the first one after the playback position, or the first one if none. If a chorus is
 * already selected, move to the next.
 */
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
/**
 * A saved range may belong to a file of a different length; returns null (the whole song) when
 * unusable.
 */
export function fit(r: Range | null, end: number, min = 1000): Range | null {
  if (!r) return null;
  const a = clamp(r[0], 0, end),
    b = clamp(r[1], 0, end);
  return b - a < min || (a <= 0 && b >= end) ? null : [a, b];
}

/**
 * A segment to cut out; `in` and `out` are the fades (output milliseconds), 0 at the song's own
 * start and end.
 */
export type Cut = {
  from: number;
  to: number;
  in: number;
  out: number;
  /** Something was cut off at the end */
  ends: boolean;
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
/** Fade level 0 to 1 at time t. */
export const levelAt = (c: Cut | null, t: number, rate = 1) =>
  c ? fadeGain((t - c.from) / rate, c.in) * fadeGain((c.to - t) / rate, c.out) : 1;
