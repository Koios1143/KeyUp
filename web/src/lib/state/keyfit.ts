import type { VocalRange } from '../api/types';
/** 依歌曲常用音域與演唱者常用音域，回傳建議移調（−6..6）。差距小於 2 半音時不建議。 */
export function suggestKey(song?: VocalRange | null, singer?: VocalRange | null): number | null {
  if (!song || !singer) return null;
  let best = 0,
    cost = Infinity;
  for (let k = -6; k <= 6; k++) {
    const c =
      Math.max(0, song.p90 + k - singer.p90) * 1.4 +
      Math.max(0, singer.p10 - song.p10 - k) +
      Math.abs(k) * 0.35;
    if (c < cost - 1e-6) {
      cost = c;
      best = k;
    }
  }
  return Math.abs(best) < 2 ? 0 : best;
}
