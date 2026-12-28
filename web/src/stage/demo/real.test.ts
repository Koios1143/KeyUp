import { expect, it } from 'vitest';
import type { Chart } from '@/lib/api/types';
import { invent } from './real';

it('replaces every lyric with the same number of characters and keeps the timing', () => {
  const line = (n: number, i: number) => ({
      id: `l${i}`,
      start_ms: i * 1000,
      end_ms: i * 1000 + 900,
      part: 'all',
      background: false,
      translations: { 'zh-Hans': '原' },
      tokens: Array.from({ length: n }, (_, k) => ({
        text: '原',
        ruby: 'げん',
        roman: 'gen',
        start_ms: i * 1000 + k,
        end_ms: i * 1000 + k + 1,
      })),
    }),
    src = { lines: [4, 7, 7, 9, 10, 11, 11, 23].map(line), notes: [] } as unknown as Chart,
    out = invent(src);
  expect(out.lines.map((l) => l.tokens.map((k) => k.text).join('').length)).toEqual([
    4, 7, 7, 9, 10, 11, 11, 23,
  ]);
  expect(JSON.stringify(out)).not.toMatch(/原|げん|gen/);
  expect(out.lines.map((l) => l.tokens.map((k) => [k.start_ms, k.end_ms]))).toEqual(
    src.lines.map((l) => l.tokens.map((k) => [k.start_ms, k.end_ms])),
  );
  expect(out.lines[1].tokens[0].text).not.toBe(out.lines[2].tokens[0].text);
});
