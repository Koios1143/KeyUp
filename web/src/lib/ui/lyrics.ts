/** 貼上的歌詞最多 512 KB（UTF-8），與 `kara_lyrics::formats::limits::MAX_BYTES` 相同。 */
export const LYRICS_MAX = 512 * 1024;
/** 中文一個字佔 3 個位元組，所以不能只看字數。 */
export const lyricsTooBig = (s: string) =>
  s.length > LYRICS_MAX ||
  (s.length * 3 > LYRICS_MAX && new TextEncoder().encode(s).length > LYRICS_MAX);
