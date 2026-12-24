import type { Part } from '@/lib/api/types';

const PARTS = ['a', 'b', 'c', 'd', 'all'] as const;
/** 還沒唱的音符是白色。多人時，接近白色的歌手看不出唱了沒有，改用這個顏色。 */
const FIRST = '#ffae7d';
const pale = (c: string) => /^#[0-9a-f]{6}$/i.test(c) && [1, 3, 5].every((i) => parseInt(c.slice(i, i + 2), 16) >= 225);
/** 舞台上各分部的顏色。一個人唱時照主題，多人時保證每位歌手都有顏色。 */
export function singerColors(theme: string[], singers: number): Record<Part, string> {
  return Object.fromEntries(PARTS.map((k, i) => { const c = theme[i] ?? '#ffffff'; return [k, k === 'a' && singers > 1 && pale(c) ? FIRST : c]; })) as Record<Part, string>;
}
/** 兩顆圓點疊在一起時各自往旁邊移多少（-1 到 1）；高低差超過 `room` 就不移。 */
export function sideways(ys: (number | null)[], i: number, room: number): number {
  const y = ys[i]; if (y === null) return 0; let k = 0, left = 0, right = 0;
  ys.forEach((o, j) => { if (j === i || o === null) return; const near = Math.max(0, 1 - Math.abs(o - y) / room); k = Math.max(k, near); if (near > 0) j < i ? left++ : right++; });
  return k ? (Math.min(1, k * 1.6) * (left - right)) / Math.max(1, left + right) : 0;
}
