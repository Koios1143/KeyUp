import type { Part } from '@/lib/api/types';
import { distance, isHex } from '@/lib/ui/card/color';

const THEMED = ['a', 'b', 'c', 'd', 'all'] as const,
  MORE = ['e', 'f', 'g', 'h'] as const;
/**
 * Candidate colors for relay places 5 to 8: all clearly visible on dark backgrounds, choosing those
 * that differ most from the theme colors.
 */
const EXTRA = [
  '#7ee08a',
  '#b78cff',
  '#ff7a70',
  '#45d6c8',
  '#f0e04a',
  '#5f9bff',
  '#ff7fd0',
  '#bfe34d',
];
/**
 * Unsung notes are white. With several people, a singer whose color is close to white does not show
 * whether notes were sung, so use this color instead.
 */
const FIRST = '#ffae7d';
const pale = (c: string) =>
  /^#[0-9a-f]{6}$/i.test(c) && [1, 3, 5].every((i) => parseInt(c.slice(i, i + 2), 16) >= 225);
/**
 * The colors of the parts on the stage. One singer follows the theme; with several, every singer is
 * guaranteed a color.
 */
export function singerColors(theme: string[], singers: number): Record<Part, string> {
  const own = THEMED.map((k, i) => {
      const c = theme[i] ?? '#ffffff';
      return [k, k === 'a' && singers > 1 && pale(c) ? FIRST : c] as const;
    }),
    used = own.map(([, c]) => c).filter(isHex),
    left = [...EXTRA];
  const more = MORE.map((k) => {
    const far = (c: string) => Math.min(...used.map((u) => distance(u, c)), Infinity),
      c = left.reduce((a, b) => (far(b) > far(a) ? b : a));
    left.splice(left.indexOf(c), 1);
    used.push(c);
    return [k, c] as const;
  });
  return Object.fromEntries([...own, ...more]) as Record<Part, string>;
}
/**
 * When two people's dots are close they merge into one, split at `mid` into top and bottom halves,
 * one color per person. When the difference is less than `room` they are fully merged with the
 * first on top, consistent with the lines behind; only when the difference is large enough does the
 * order follow the actual heights, without swapping back and forth in between.
 */
export function halves(
  ys: (number | null)[],
  up: number,
  room: number,
): { up: number; mid: number; ys: [number, number] } | null {
  const [a, b] = ys;
  if (ys.length !== 2 || a === null || b === null) return null;
  const d = Math.abs(a - b),
    mid = (a + b) / 2,
    k = Math.max(0, Math.min(1, (d / room - 1) / 1.4));
  return {
    up: d < room ? 0 : d > room * 1.4 ? (a < b ? 0 : 1) : up,
    mid,
    ys: [mid + (a - mid) * k, mid + (b - mid) * k],
  };
}
