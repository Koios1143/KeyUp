import type { SongRow } from '@/lib/api/types';
/** 歌曲列的四種樣式。文字、評級與狀態共用，只有封面和難度的畫法不同。 */
export const LOOKS = ['tinted', 'block', 'number', 'cover'] as const satisfies readonly SongRow[];
/** 文字左邊的區塊寬度，不含斜邊；單位是縮放前的 px。`near` 是離中央多近，`h` 是列高。 */
export function lead(look: SongRow, near: number, narrow: boolean, h: number): number {
  if (look === 'tinted') return narrow ? 60 + 8 * near : 78 + 16 * near;
  if (look === 'number') return narrow ? 58 + 8 * near : 80 + 20 * near;
  if (look === 'cover') return (narrow ? 100 + 30 * near : 138 + 98 * near) - h * 0.2;
  return narrow ? 54 + 8 * near : 66 + 16 * near;
}
/** 難度的十格刻度，每格填滿多少，0 到 1。 */
export const ticks = (d: number) =>
  Array.from({ length: 10 }, (_, i) => Math.max(0, Math.min(1, d - i)));
