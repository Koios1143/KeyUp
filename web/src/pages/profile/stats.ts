import type { Performance, ScoreBreakdown, VocalRange } from '@/lib/api/types';

/** Scoring areas and weights (kara-core ScoreBreakdown). The order is fixed, heaviest first. */
export const PARTS = [
  'pitch',
  'stability',
  'expression',
  'rhythm',
  'long_tone',
  'technique',
] as const satisfies readonly (keyof ScoreBreakdown)[];
export type PartKey = (typeof PARTS)[number];
export const WEIGHT: Record<PartKey, number> = {
  pitch: 45,
  stability: 15,
  expression: 15,
  rhythm: 10,
  long_tone: 10,
  technique: 5,
};

/** Keep only the highest score for each song, then sort from high to low. */
export function bestPerSong(list: Performance[]): Performance[] {
  const m = new Map<string, Performance>();
  for (const p of list)
    if (p.score && p.score.total > (m.get(p.song_id)?.score?.total ?? -1)) m.set(p.song_id, p);
  return [...m.values()].sort((a, b) => b.score!.total - a.score!.total || a.sung_at - b.sung_at);
}
/**
 * Per-area average of the last n scored performances. Returns null with fewer than n, to avoid
 * comparing against too little data.
 */
export function recentAverages(list: Performance[], n = 5): ScoreBreakdown | null {
  const last = list
    .filter((p) => p.score && p.score.coverage >= 0.3)
    .sort((a, b) => b.sung_at - a.sung_at)
    .slice(0, n);
  if (last.length < n) return null;
  return Object.fromEntries(
    PARTS.map((k) => [k, last.reduce((s, p) => s + p.score!.breakdown[k], 0) / n]),
  ) as ScoreBreakdown;
}
/** The area that loses the most points after weighting. */
export const costliest = (b: ScoreBreakdown): PartKey =>
  PARTS.reduce((a, k) => ((100 - b[k]) * WEIGHT[k] > (100 - b[a]) * WEIGHT[a] ? k : a));
/**
 * The Monday of each of the last n weeks, ending with the current week. Aligned with the server's
 * weekly data.
 */
export function weekStarts(now: Date, n: number): Date[] {
  const d = new Date(now.getFullYear(), now.getMonth(), now.getDate() - ((now.getDay() + 6) % 7));
  return Array.from(
    { length: n },
    (_, i) => new Date(d.getFullYear(), d.getMonth(), d.getDate() - (n - 1 - i) * 7),
  );
}
/** A readable axis maximum whose half is also an integer. */
export function niceMax(v: number): number {
  for (let k = 1; ; k *= 10)
    for (const m of [4, 6, 8, 10, 12, 16, 20, 30]) if (m * k >= v) return m * k;
}

export type PianoKey = { midi: number; black: boolean; x: number; w: number };
const BLACK = new Set([1, 3, 6, 8, 10]);
/**
 * Piano key positions, with a white key 1 wide. The range is at least C2–B5 and extends by whole
 * octaves beyond that.
 */
export function piano(r?: VocalRange | null): { keys: PianoKey[]; width: number; from: number } {
  const from = Math.min(36, Math.floor((r?.low ?? 36) / 12) * 12),
    to = Math.max(83, Math.ceil(((r?.high ?? 83) + 1) / 12) * 12 - 1),
    keys: PianoKey[] = [];
  let x = 0;
  for (let m = from; m <= to; m++) {
    const black = BLACK.has(m % 12);
    keys.push(black ? { midi: m, black, x: x - 0.3, w: 0.6 } : { midi: m, black, x, w: 1 });
    if (!black) x++;
  }
  return { keys, width: x, from };
}
export const zone = (m: number, r: VocalRange) =>
  m >= Math.round(r.p10) && m <= Math.round(r.p90)
    ? 'ok'
    : m >= Math.round(r.low) && m <= Math.round(r.high)
      ? 'full'
      : 'out';
