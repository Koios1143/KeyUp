import type { Chart } from '@/lib/api';

export type Sung = { id: string; text: string; start_ms: number; background: boolean };
/**
 * Lyrics shown next to the preview: ordered by time, with the global offset applied and empty lines
 * removed.
 */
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
/**
 * Which line is being sung; -1 before the first. Switches slightly early, consistent with where
 * clicking jumps to.
 */
export const lineAt = (l: Sung[], ms: number) => l.findLastIndex((x) => x.start_ms <= ms + 450);
