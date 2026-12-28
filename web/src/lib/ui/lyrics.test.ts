import { expect, test } from 'vitest';
import { LYRICS_MAX, lyricsTooBig } from './lyrics';

test('歌詞上限以 UTF-8 位元組計算', () => {
  expect(lyricsTooBig('a'.repeat(LYRICS_MAX))).toBe(false);
  expect(lyricsTooBig('a'.repeat(LYRICS_MAX + 1))).toBe(true);
  const n = Math.floor(LYRICS_MAX / 3);
  expect(lyricsTooBig('歌'.repeat(n))).toBe(false);
  expect(lyricsTooBig('歌'.repeat(n + 1))).toBe(true);
});
