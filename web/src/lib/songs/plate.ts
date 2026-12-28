/**
 * Rounded outline for slanted song rows. The corner radius follows the appearance settings; 0 is
 * sharp.
 */
type Point = [number, number];
const n = (v: number) => String(Math.round(v * 100) / 100);
/**
 * Replace each corner of a convex polygon with an arc of radius r; points are given clockwise. The
 * sharper the corner, the farther the arc is from it, so no spikes remain.
 */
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
/**
 * However large the radius, it must still read as a slanted plate, so it is at most one fifth of
 * the height.
 */
export const corner = (h: number, r: number) => Math.min(Math.max(0, r), h / 5);
/** Slanted on the left, straight on the right. The right side extends off screen. */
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
