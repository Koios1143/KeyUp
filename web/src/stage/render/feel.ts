import type { Note } from '@/lib/api/types';
import type { Hit } from '../chart/hits';

/**
 * Voice analysis lags playback a little, so wait this long after singing ends before judging how
 * much was sung.
 */
const SETTLE = 70;
/** Length of the animation when a note is released. */
export const POP = 380;
/** How close in pitch counts as sung; the same threshold as coloring. */
const HIT = 0.35;

export type Feel = {
  /** Fraction sung, 0–1 */
  share: number;
  /** On pitch right now: 0–1 */
  on: number;
  /** How long it has been held continuously; 1 is 1.2 seconds or more */
  held: number;
  /** Release animation progress 0–1; -1 means none */
  pop: number;
  /** Strength of the release, 0–1 */
  power: number;
  /** How much it is dimmed for not being sung, 0–1 */
  miss: number;
};
const clamp = (v: number) => Math.max(0, Math.min(1, v));

/**
 * The feedback a note should show at song time t. It depends only on time and hit ranges, so
 * pausing, rewinding and practice are consistent.
 */
export function feel(
  n: Pick<Note, 'start_ms' | 'end_ms'>,
  hits: Hit[] | undefined,
  t: number,
): Feel {
  const f: Feel = { share: 0, on: 0, held: 0, pop: -1, power: 0, miss: 0 },
    len = Math.max(1, n.end_ms - n.start_ms);
  if (t < n.start_ms) return f;
  let sum = 0,
    from = 0,
    to = -Infinity,
    longest = 0;
  for (const h of hits ?? []) {
    if (h.c <= HIT) continue;
    sum += h.b - h.a;
    if (h.a - to > 60) from = h.a;
    to = h.b;
    longest = Math.max(longest, to - from);
  }
  f.share = clamp(sum / len);
  const age = t - n.end_ms - SETTLE;
  if (age < 0) {
    if (to > 0) {
      f.on = clamp(1 - (t - to - 90) / 110);
      f.held = clamp((to - from) / 1200);
    }
    return f;
  }
  if (f.share >= 0.5) {
    f.power = (0.45 + 0.55 * clamp((f.share - 0.5) / 0.35)) * (0.6 + 0.4 * clamp(longest / 700));
    f.held = clamp(longest / 1200);
    if (age < POP) f.pop = age / POP;
  } else f.miss = clamp(age / 200) * (1 - f.share);
  return f;
}
