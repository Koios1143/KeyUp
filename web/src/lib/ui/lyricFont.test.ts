import { expect, it } from 'vitest';
import { fontStack, LYRIC_FONTS } from './lyricFont';

it('keeps the usual fonts for unknown and default values', () => {
  expect(fontStack('zh')).toMatch(/^"Noto Sans TC Variable"/);
  expect(fontStack('ja', 'noto-sans')).toMatch(/^"Noto Sans JP Variable"/);
  expect(fontStack('ko', 'Comic Sans')).toBe(fontStack('ko'));
});
it('uses the font of the song language first and always falls back', () => {
  expect(fontStack('ja', 'serif')).toMatch(/^"Noto Serif JP"/);
  expect(fontStack('zh', 'serif')).toMatch(/^"Noto Serif TC"/);
  expect(fontStack('zh', 'kai')).toMatch(/^"DFKai-SB"/);
  for (const f of LYRIC_FONTS)
    for (const l of ['zh', 'ja', 'ko', 'en'] as const)
      expect(fontStack(l, f)).toContain('"Noto Sans TC Variable"');
});
