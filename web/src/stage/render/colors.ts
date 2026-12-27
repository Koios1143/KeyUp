import type { Part } from '@/lib/api/types';
import { distance, isHex } from '@/lib/ui/card/color';

const THEMED = ['a', 'b', 'c', 'd', 'all'] as const,
  MORE = ['e', 'f', 'g', 'h'] as const;
/** 接力第 5 到第 8 位的候選顏色：在深色背景上都看得清楚，從中挑和主題顏色差最多的。 */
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
/** 還沒唱的音符是白色。多人時，接近白色的歌手看不出唱了沒有，改用這個顏色。 */
const FIRST = '#ffae7d';
const pale = (c: string) =>
  /^#[0-9a-f]{6}$/i.test(c) && [1, 3, 5].every((i) => parseInt(c.slice(i, i + 2), 16) >= 225);
/** 舞台上各分部的顏色。一個人唱時照主題，多人時保證每位歌手都有顏色。 */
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
/** 兩個人的圓點靠近時合成一顆，從 `mid` 分成上下兩半，各是一個人的顏色。差不到 `room` 時完全合一，第一位在上面，和後面的線一致；差得夠多才照實際高低，中間不來回換。 */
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
