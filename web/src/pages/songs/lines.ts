import type { Chart } from '@/lib/api';

export type Sung = { id: string; text: string; start_ms: number; background: boolean };
/** 試聽旁邊的歌詞：依時間排列，套用整體位移，去掉空白的句子。 */
export const sungLines = (c: Chart): Sung[] =>
  (c.lines ?? [])
    .map((l) => ({
      id: l.id,
      text: l.tokens
        .map((x) => x.text)
        .join('')
        .trim(),
      start_ms: Math.max(0, l.start_ms + (c.offset_ms ?? 0)),
      background: l.background,
    }))
    .filter((l) => l.text)
    .sort((a, b) => a.start_ms - b.start_ms);
/** 唱到哪一句；第一句之前是 -1。提早一點換，和點下去的位置一致。 */
export const lineAt = (l: Sung[], ms: number) => l.findLastIndex((x) => x.start_ms <= ms + 450);
