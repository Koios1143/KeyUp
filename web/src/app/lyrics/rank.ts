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
> & { /** 目前使用的這份 */ now: boolean };
export const keyOf = (c: Pick<Choice, 'origin' | 'external_id'>) => `${c.origin}:${c.external_id}`;
/** 目前這份不是從網站來的（貼上、聽寫或檔案內附）時沒有編號。 */
const current = (l: ReviewLyrics): Choice => ({ ...l, now: true });
/** 秒數，正的是比歌曲長。差不到 2 秒當作相同；不知道長度時是 null。 */
export const gapOf = (c: Pick<Choice, 'duration_ms'>, song: number) => {
  if (!c.duration_ms || !song) return null;
  const s = Math.round((c.duration_ms - song) / 1000);
  return Math.abs(s) < 2 ? 0 : s;
};

/** 可以換的歌詞，最像的排前面：聽過歌聲的照相符程度，還沒聽過的照長度差多少。目前使用的那份也照同樣的順序排。 */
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
