import type { VocalRange } from '../api/types';
/**
 * What singing a whole octave away costs, in the unit of `suggestKey`. It is more than the largest
 * transposition costs, so a song that fits within 6 semitones is never moved to another octave.
 */
const OCTAVE = 3;
/**
 * Suggest a transposition (-6..6) from the song's usual range and the singer's usual range. Singing
 * an octave lower or higher counts too, as scoring accepts it. No suggestion when the difference is
 * under 2 semitones.
 */
export function suggestKey(song?: VocalRange | null, singer?: VocalRange | null): number | null {
  if (!song || !singer) return null;
  let best = 0,
    cost = Infinity;
  for (const octave of [0, -12, 12])
    for (let k = -6; k <= 6; k++) {
      const by = k + octave,
        c =
          Math.max(0, song.p90 + by - singer.p90) * 1.4 +
          Math.max(0, singer.p10 - song.p10 - by) +
          Math.abs(k) * 0.35 +
          (octave && OCTAVE);
      if (c < cost - 1e-6) {
        cost = c;
        best = k;
      }
    }
  return Math.abs(best) < 2 ? 0 : best;
}
