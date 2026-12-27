/** 由使用者選的一個顏色推出整張名片的色階。用 OKLCH，換任何顏色亮度都一致。 */
type Lch = [l: number, c: number, h: number];
const lin = (v: number) => (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4),
  gam = (v: number) => (v <= 0.0031308 ? v * 12.92 : 1.055 * v ** (1 / 2.4) - 0.055);
export const isHex = (s: string | null | undefined): s is string => /^#[0-9a-f]{6}$/i.test(s ?? '');
const rgb = (hex: string) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255);

export function toLch(hex: string): Lch {
  const [r, g, b] = rgb(hex).map(lin);
  const l = Math.cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b),
    m = Math.cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b),
    s = Math.cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
  const A = 1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s,
    B = 0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s;
  return [
    0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s,
    Math.hypot(A, B),
    Math.atan2(B, A),
  ];
}
export function toHex([L, C, h]: Lch): string {
  // 超出 sRGB 時降彩度，不改亮度與色相。
  for (let c = C; ; c *= 0.9) {
    const a = c * Math.cos(h),
      b = c * Math.sin(h),
      l = (L + 0.3963377774 * a + 0.2158037573 * b) ** 3,
      m = (L - 0.1055613458 * a - 0.0638541728 * b) ** 3,
      s = (L - 0.0894841775 * a - 1.291485548 * b) ** 3;
    const v = [
      4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
      -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
      -0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s,
    ];
    if (c < 0.002 || v.every((x) => x > -0.002 && x < 1.002))
      return `#${v
        .map((x) =>
          Math.round(gam(Math.min(1, Math.max(0, x))) * 255)
            .toString(16)
            .padStart(2, '0'),
        )
        .join('')}`;
  }
}
const lum = (hex: string) => {
  const [r, g, b] = rgb(hex).map(lin);
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
};
/** OKLab 色差 ×100。 */
export const distance = (a: string, b: string) => {
  const [L, c, h] = toLch(a),
    [M, d, k] = toLch(b);
  return (
    100 * Math.hypot(L - M, c * Math.cos(h) - d * Math.cos(k), c * Math.sin(h) - d * Math.sin(k))
  );
};
export const contrast = (a: string, b: string) => {
  const x = lum(a),
    y = lum(b);
  return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05);
};

export type Tones = {
  deep: string;
  dark: string;
  mid: string;
  soft: string;
  base: string;
  light: string;
  ink: string;
};
/** deep 接近黑，是底；base 是使用者選的顏色；ink 是放在 base 上的字。 */
export function tones(color: string | null | undefined): Tones {
  const hex = isHex(color) ? color : '#c6c6cc',
    [, c, h] = toLch(hex),
    at = (L: number, k: number) => toHex([L, c * k, h]);
  return {
    deep: at(0.17, 0.32),
    dark: at(0.27, 0.55),
    mid: at(0.41, 0.85),
    soft: at(0.58, 1),
    base: hex,
    light: at(0.93, 0.45),
    ink: contrast(hex, '#0b0b0d') >= contrast(hex, '#ffffff') ? '#0b0b0d' : '#ffffff',
  };
}
/** 圖表與強調用：保留色相，亮度提高到在黑底上清楚。 */
export const markOf = (color: string) => {
  const hex = isHex(color) ? color : '#c6c6cc',
    [L, c, h] = toLch(hex);
  return L >= 0.72 ? hex : toHex([0.72, c, h]);
};
/** 名片可選顏色；也能自訂。順序與伺服器預設一致，後面補上較深的顏色。 */
export const CARD_COLORS = [
  '#9ccaff',
  '#ffc9d6',
  '#ffd99c',
  '#b8e0c8',
  '#d3c4ff',
  '#ffb89e',
  '#a8dfe8',
  '#d9d9d9',
  '#ff6f61',
  '#f2b33d',
  '#4fae8c',
  '#5a84e8',
];
