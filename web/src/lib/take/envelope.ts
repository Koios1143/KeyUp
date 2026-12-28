/** When the voice sounds. All times are song milliseconds. */
export type Span = [from: number, to: number];
/** Fade in and out at entry and exit, same as the server mix. */
export const FADE_MS = 60;

/** Sort by time and merge overlapping or touching spans. */
export function merge(list: Span[], gap = 0): Span[] {
  const out: Span[] = [];
  for (const [a, b] of [...list].filter(([a, b]) => b > a).sort((x, y) => x[0] - y[0])) {
    const l = out[out.length - 1];
    if (l && a <= l[1] + gap) l[1] = Math.max(l[1], b);
    else out.push([a, b]);
  }
  return out;
}
/** Volume 0 to 1 at time t. No spans at all means it sounds for the whole song. */
export function gainAt(spans: Span[], t: number, fade = FADE_MS): number {
  if (!spans.length) return 1;
  let g = 0;
  for (const [a, b] of spans) {
    const f = Math.min(fade, (b - a) / 2) || 1;
    g = Math.max(g, Math.min(1, (t - a) / f, (b - t) / f));
  }
  return Math.max(0, g);
}
/**
 * A polyline starting at `from`, with the first point exactly at `from`. Feeding the points in
 * order to `linearRampToValueAtTime` gives the shape of `gainAt`. `spans` must already be merged.
 */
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
