/** 背景上的明暗。整體壓暗、上下緣、音高區與影片字幕合成同一層漸層，只需要混色一次。 */
export type ShadeOptions = {
  /** 整體壓暗 0–1 */ dim: number;
  /** 音高區的上緣與高度（畫面比例），沒有顯示時為 null */ lane: { y: number; h: number } | null;
  /** 壓暗影片裡原有的字幕：從這個高度（通常是歌詞的上緣）到畫面底部 */ strip: number | null;
};
const EDGE = [
  [0, 0.42],
  [0.3, 0.1],
  [0.46, 0.1],
  [0.72, 0.34],
  [1, 0.58],
] as const;
/** 影片字幕通常落在最下面約五分之一。 */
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
/** 某個高度（0 上緣，1 下緣）的不透明度。 */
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
