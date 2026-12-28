import type { SongRow } from '@/lib/api/types';
/**
 * The four song row styles. Text, rank and status are shared; only the cover and difficulty are
 * drawn differently.
 */
export const LOOKS = ['tinted', 'block', 'number', 'cover'] as const satisfies readonly SongRow[];
/**
 * Width of the block left of the text, excluding the slant, in px before scaling. `near` is how
 * close to the center, `h` is the row height.
 */
export function lead(look: SongRow, near: number, narrow: boolean, h: number): number {
  if (look === 'tinted') return narrow ? 60 + 8 * near : 78 + 16 * near;
  if (look === 'number') return narrow ? 58 + 8 * near : 80 + 20 * near;
  if (look === 'cover') return (narrow ? 100 + 30 * near : 138 + 98 * near) - h * 0.2;
  return narrow ? 54 + 8 * near : 66 + 16 * near;
}
/** The ten difficulty ticks: how much of each is filled, 0 to 1. */
export const ticks = (d: number) =>
  Array.from({ length: 10 }, (_, i) => Math.max(0, Math.min(1, d - i)));
