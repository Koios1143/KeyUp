import type { VocalRange } from '../api/types';
/**
 * Suggest a transposition (-6..6) from the song's usual range and the singer's usual range. No
 * suggestion when the difference is under 2 semitones.
 */
export function suggestKey(song?: VocalRange | null, singer?: VocalRange | null): number | null {
  if (!song || !singer) return null;
  let best = 0,
    cost = Infinity;
  for (let k = -6; k <= 6; k++) {
    const c =
      Math.max(0, song.p90 + k - singer.p90) * 1.4 +
      Math.max(0, singer.p10 - song.p10 - k) +
      Math.abs(k) * 0.35;
    if (c < cost - 1e-6) {
      cost = c;
      best = k;
    }
  }
  return Math.abs(best) < 2 ? 0 : best;
}
