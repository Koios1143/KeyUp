import type { LyricCandidate, ReviewLyrics, SongReview } from '@/lib/api/types';

export type Choice = Pick<
  LyricCandidate,
  | 'origin'
  | 'external_id'
  | 'title'
  | 'artist'
  | 'duration_ms'
  | 'has_line_sync'
  | 'has_word_sync'
  | 'match_score'
  | 'preview'
> & { /** The one currently in use */ now: boolean };
export const keyOf = (c: Pick<Choice, 'origin' | 'external_id'>) => `${c.origin}:${c.external_id}`;
/**
 * The current one has no id when it did not come from a website (pasted, transcribed or bundled
 * with the file).
 */
const current = (l: ReviewLyrics): Choice => ({ ...l, now: true });
/**
 * Seconds; positive means longer than the song. Under 2 seconds counts as the same; null when the
 * length is unknown.
 */
export const gapOf = (c: Pick<Choice, 'duration_ms'>, song: number) => {
  if (!c.duration_ms || !song) return null;
  const s = Math.round((c.duration_ms - song) / 1000);
  return Math.abs(s) < 2 ? 0 : s;
};

/**
 * Lyrics that can be switched to, closest first: ones checked against the singing by match, others
 * by length difference. The one in use is sorted the same way.
 */
export function choices(
  r: Pick<SongReview, 'lyrics' | 'others' | 'duration_ms'>,
  found: readonly LyricCandidate[] = [],
): Choice[] {
  const all = new Map<string, Choice>();
  if (r.lyrics && r.lyrics.origin !== 'none') all.set(keyOf(r.lyrics), current(r.lyrics));
  for (const c of [...r.others, ...found]) {
    const k = keyOf(c),
      old = all.get(k);
    if (!old) all.set(k, { ...c, now: false });
    else if (old.match_score == null && c.match_score != null)
      all.set(k, { ...old, match_score: c.match_score });
  }
  const far = (c: Choice) => Math.abs(gapOf(c, r.duration_ms) ?? 9999),
    score = (c: Choice) => c.match_score ?? -1;
  return [...all.values()].sort(
    (a, b) =>
      score(b) - score(a) ||
      far(a) - far(b) ||
      Number(b.now) - Number(a.now) ||
      Number(b.has_word_sync) - Number(a.has_word_sync),
  );
}
