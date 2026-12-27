/**
 * Shading over the background. Overall dimming, top and bottom edges, pitch area and video
 * subtitles are combined into one gradient layer, so blending happens only once.
 */
export type ShadeOptions = {
  /** Overall dimming 0–1 */
  dim: number;
  /** Top edge and height of the pitch area (fractions of the screen), null when not shown */
  lane: {
    y: number;
    h: number;
  } | null;
  /**
   * Dim subtitles already in the video: from this height (usually the top of the lyrics) to the
   * bottom of the screen
   */
  strip: number | null;
};
const EDGE = [
  [0, 0.42],
  [0.3, 0.1],
  [0.46, 0.1],
  [0.72, 0.34],
  [1, 0.58],
] as const;
/** Video subtitles usually fall in roughly the lowest fifth. */
export const STRIP = 0.77;
const smooth = (a: number, b: number, x: number) => {
  const k = Math.min(1, Math.max(0, (x - a) / (b - a)));
  return k * k * (3 - 2 * k);
};
function edge(y: number): number {
  for (let i = 1; i < EDGE.length; i++) {
    const [a, u] = EDGE[i - 1],
      [b, v] = EDGE[i];
    if (y <= b) return u + ((v - u) * (y - a)) / (b - a);
  }
  return EDGE[EDGE.length - 1][1];
}
/** Opacity at a given height (0 top edge, 1 bottom edge). */
export function shadeAt(o: ShadeOptions, y: number): number {
  const l = o.lane,
    band = l
      ? 0.32 *
        smooth(l.y - 0.1, l.y + l.h * 0.3, y) *
        (1 - smooth(l.y + l.h * 0.6, l.y + l.h + 0.24, y))
      : 0,
    top = Math.min(STRIP, o.strip ?? STRIP),
    strip = o.strip !== null ? 0.88 * smooth(top - 0.07, top + 0.03, y) : 0;
  return 1 - (1 - o.dim) * (1 - edge(y)) * (1 - band) * (1 - strip);
}
export function shade(o: ShadeOptions): string {
  const n = 40;
  return `linear-gradient(${Array.from({ length: n + 1 }, (_, i) => `rgb(0 0 0 / ${shadeAt(o, i / n).toFixed(3)}) ${((i / n) * 100).toFixed(1)}%`).join(',')})`;
}
