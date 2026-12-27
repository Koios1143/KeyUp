import type { Song } from '@/lib/api';
/** 難度的顏色：越難越深也越紅。明度一路遞減，分不出色相的人仍然看得出順序；數字永遠寫在旁邊。 */
const STOPS: [number, number, number, number][] = [
  [1, 190, 245, 208],
  [3, 118, 222, 212],
  [5, 96, 178, 245],
  [7, 166, 134, 244],
  [8.5, 216, 62, 140],
  [10, 172, 22, 66],
];
const lin = (c: number) => ((c /= 255) <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4);
export const luminance = ([r, g, b]: number[]) =>
  0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b);
export const contrast = (a: number, b: number) => (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
/** 直接寫在深色底上的數字：順序相同，但最難的也夠亮。 */
const TEXT: typeof STOPS = [
  [1, 190, 245, 208],
  [3, 118, 222, 212],
  [5, 104, 188, 250],
  [6, 146, 166, 250],
  [7, 174, 146, 250],
  [7.75, 212, 122, 214],
  [8.5, 244, 90, 164],
  [10, 255, 70, 98],
];
export const levelText = (d: number) => levelRgb(d, TEXT);
export function levelRgb(d: number, stops = STOPS): number[] {
  const x = Math.min(10, Math.max(1, d)),
    i = Math.max(
      1,
      stops.findIndex((s) => s[0] >= x),
    ),
    a = stops[i - 1],
    b = stops[i],
    k = (x - a[0]) / (b[0] - a[0]);
  return [1, 2, 3].map((n) => Math.round(a[n] + (b[n] - a[n]) * k));
}
/** 底色與看得清楚的數字顏色。 */
export function levelColor(d: number) {
  const c = levelRgb(d),
    l = luminance(c),
    dark = contrast(l, 0),
    light = contrast(l, 1);
  return {
    bg: `rgb(${c.join(' ')})`,
    ink: dark >= light ? '#000' : '#fff',
    ratio: Math.max(dark, light),
  };
}
/** 染在封面上的顏色：壓到白色數字放在哪裡都看得清楚，比它暗的顏色不變。 */
export function levelTint(d: number): string {
  const c = levelRgb(d, TEXT);
  let k = 1;
  while (contrast(luminance(c.map((v) => v * k)), 1) < 4.6) k -= 0.01;
  return `rgb(${c.map((v) => Math.floor(v * k)).join(' ')})`;
}
/** 難度的文字；旋律辨識把握低時取整數。 */
export const difficulty = (s: Song) =>
  !s.difficulty
    ? null
    : (s.difficulty_parts?.estimated ?? (s.readiness.melody && s.quality.melody < 0.8))
      ? { text: String(Math.round(s.difficulty)), estimated: true }
      : { text: s.difficulty.toFixed(1), estimated: false };
