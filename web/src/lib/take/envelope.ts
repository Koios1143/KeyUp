/** 歌聲什麼時候出聲。時間都是歌曲毫秒。 */
export type Span = [from: number, to: number];
/** 進出時的淡入淡出，和伺服器混音相同。 */
export const FADE_MS = 60;

/** 依時間排列，合併重疊或相接的時間。 */
export function merge(list: Span[], gap = 0): Span[] {
  const out: Span[] = [];
  for (const [a, b] of [...list].filter(([a, b]) => b > a).sort((x, y) => x[0] - y[0])) {
    const l = out[out.length - 1];
    if (l && a <= l[1] + gap) l[1] = Math.max(l[1], b);
    else out.push([a, b]);
  }
  return out;
}
/** t 時刻的音量 0–1。沒有任何時間表示整首都出聲。 */
export function gainAt(spans: Span[], t: number, fade = FADE_MS): number {
  if (!spans.length) return 1;
  let g = 0;
  for (const [a, b] of spans) {
    const f = Math.min(fade, (b - a) / 2) || 1;
    g = Math.max(g, Math.min(1, (t - a) / f, (b - t) / f));
  }
  return Math.max(0, g);
}
/** 從 `from` 起的折線，第一點就在 `from`。依序交給 `linearRampToValueAtTime` 就是 `gainAt` 的形狀。`spans` 要先合併過。 */
export function ramps(spans: Span[], from: number, fade = FADE_MS): { t: number; v: number }[] {
  const out = [{ t: from, v: gainAt(spans, from, fade) }];
  for (const [a, b] of spans) {
    const f = Math.min(fade, (b - a) / 2);
    for (const [t, v] of [
      [a, 0],
      [a + f, 1],
      [b - f, 1],
      [b, 0],
    ] as const)
      if (t > from) out.push({ t, v });
  }
  return out;
}
export const fromDb = (db: number) => 10 ** (db / 20);
