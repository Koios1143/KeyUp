/** 斜切的歌曲列用的圓角外框。圓角跟著外觀設定，0 就是尖角。 */
type Point = [number, number];
const n = (v: number) => String(Math.round(v * 100) / 100);
/** 把凸多邊形的每個角換成半徑 r 的圓弧，順時針給點。角越尖，圓弧離角越遠，所以不會留下尖刺。 */
export function rounded(points: Point[], r: number): string {
  if (r <= 0) return `M${points.map((p) => p.map(n).join(' ')).join('L')}Z`;
  const out = points.map((p, i) => {
    const a = points[(i + points.length - 1) % points.length],
      b = points[(i + 1) % points.length],
      u = unit(p, a),
      v = unit(p, b),
      half = Math.acos(Math.max(-1, Math.min(1, u.x * v.x + u.y * v.y))) / 2;
    const cut = Math.min(r / Math.tan(half), u.len / 2, v.len / 2),
      q = cut * Math.tan(half);
    return `${n(p[0] + u.x * cut)} ${n(p[1] + u.y * cut)}A${n(q)} ${n(q)} 0 0 1 ${n(p[0] + v.x * cut)} ${n(p[1] + v.y * cut)}`;
  });
  return `M${out.join('L')}Z`;
}
function unit(from: Point, to: Point) {
  const x = to[0] - from[0],
    y = to[1] - from[1],
    len = Math.hypot(x, y) || 1;
  return { x: x / len, y: y / len, len };
}
/** 圓角再大也要看得出是斜切的板子，所以不超過高度的五分之一。 */
export const corner = (h: number, r: number) => Math.min(Math.max(0, r), h / 5);
/** 左邊斜切、右邊是直的。右邊會超出畫面。 */
export const strip = (w: number, h: number, slant: number, r: number) =>
  rounded(
    [
      [slant, 0],
      [w, 0],
      [w, h],
      [0, h],
    ],
    corner(h, r),
  );
