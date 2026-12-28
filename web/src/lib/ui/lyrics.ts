/**
 * Pasted lyrics are at most 512 KB (UTF-8), the same as `kara_lyrics::formats::limits::MAX_BYTES`.
 */
export const LYRICS_MAX = 512 * 1024;
/** A Chinese character takes 3 bytes, so counting characters alone is not enough. */
export const lyricsTooBig = (s: string) =>
  s.length > LYRICS_MAX ||
  (s.length * 3 > LYRICS_MAX && new TextEncoder().encode(s).length > LYRICS_MAX);
