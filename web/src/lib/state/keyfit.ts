import type { VocalRange } from '../api/types';

/** The melody as written, or sung an octave lower or higher over the same music. */
const OCTAVES = [0, -12, 12];
/** Moving the voice by an octave is a last resort: it costs as much as this many semitones. */
const OCTAVE_COST = 1.5;

/**
 * Suggest a transposition (-6..6) from the song's usual range and the singer's usual range. Singing
 * a whole octave away needs no other key, and scoring accepts it. No suggestion when the difference
 * is under 2 semitones.
 */
export function suggestKey(song?: VocalRange | null, singer?: VocalRange | null): number | null {
  if (!song || !singer) return null;
  let best = 0,
    cost = Infinity;
  for (const octave of OCTAVES)
    for (let k = -6; k <= 6; k++) {
      const by = k + octave,
        c =
          Math.max(0, song.p90 + by - singer.p90) * 1.4 +
          Math.max(0, singer.p10 - song.p10 - by) +
          Math.abs(k) * 0.35 +
          (octave ? OCTAVE_COST : 0);
      if (c < cost - 1e-6) {
        cost = c;
        best = k;
      }
    }
  return Math.abs(best) < 2 ? 0 : best;
}
