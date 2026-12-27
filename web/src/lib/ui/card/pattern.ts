/**
 * Card pattern. A pure function: the same person (seed) always gets the same drawing. Outputs an
 * SVG string, shared by the card, profile page and share images.
 */
import { tones, type Tones } from './color';

export const PATTERNS = [
  'plain',
  'waves',
  'grooves',
  'notes',
  'beams',
  'tiles',
  'scales',
  'facets',
  'discs',
] as const;
export type PatternId = (typeof PATTERNS)[number];
/** The angle shared by all slants on the card: a height of 1 corresponds to 0.24 horizontally. */
export const SLANT = 0.24;

type Ctx = { w: number; h: number; c: Tones; r: () => number };
const f = (n: number) => String(Math.round(n * 10) / 10),
  pts = (p: [number, number][]) => p.map(([x, y]) => `${f(x)},${f(y)}`).join(' ');
export function rng(seed: string) {
  let s = 2166136261;
  for (const ch of seed) s = Math.imul(s ^ ch.codePointAt(0)!, 16777619);
  return () => {
    s |= 0;
    s = (s + 0x6d2b79f5) | 0;
    let t = Math.imul(s ^ (s >>> 15), 1 | s);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}
const plane = (x: number, width: number, h: number, fill: string) =>
  `<polygon points="${pts([
    [x + h * SLANT, 0],
    [x + width + h * SLANT, 0],
    [x + width, h],
    [x, h],
  ])}" fill="${fill}"/>`;

const DRAW: Record<PatternId, (x: Ctx) => string> = {
  plain: ({ w, h, c, r }) => {
    const x = w * (0.6 + r() * 0.08);
    return (
      plane(x, w, h, c.mid) +
      plane(x + h * 0.62, w, h, c.soft) +
      plane(x + h * 0.98, h * 0.2, h, c.base)
    );
  },
  waves: ({ w, h, c, r }) => {
    const rows = 13,
      mid = w * (0.66 + r() * 0.08),
      bumps = Array.from(
        { length: 7 },
        () => [mid + (r() - 0.5) * h * 2.2, h * (0.07 + r() * 0.2), r() * 9] as const,
      );
    let out = '';
    for (let k = 0; k < rows; k++) {
      const y0 = h * (0.24 + (k / (rows - 1)) * 0.84),
        p: [number, number][] = [];
      for (let x = -4; x <= w + 4; x += h / 48) {
        let a = 0;
        for (const [cx, sd, ph] of bumps)
          a +=
            Math.exp(-(((x - cx - Math.sin(k * 0.9 + ph) * h * 0.12) / sd) ** 2)) *
            (0.45 + 0.55 * Math.sin(k * 1.7 + ph) ** 2);
        p.push([x, y0 - a * h * 0.17 - Math.sin((x / h) * 23 + k) * h * 0.004]);
      }
      const line = pts(p);
      out += `<polygon points="${line} ${f(w + 4)},${f(h + 9)} -4,${f(h + 9)}" fill="${c.deep}"/><polyline points="${line}" fill="none" stroke="${k % 4 === 1 ? c.light : k % 2 ? c.base : c.soft}" stroke-width="${f(h * 0.011)}" stroke-linejoin="round"/>`;
    }
    return out;
  },
  grooves: ({ w, h, c, r }) => {
    const cx = w - h * (0.42 + r() * 0.3),
      cy = h * (0.5 + r() * 0.16),
      a0 = -0.9 + r() * 0.5;
    let rings = '',
      shine = '';
    for (let q = h * 0.36; q < h * 1.5; q += h * (0.026 + r() * 0.02)) {
      const s = h * (0.006 + r() * 0.012);
      rings += `<circle cx="${f(cx)}" cy="${f(cy)}" r="${f(q)}" stroke-width="${f(s)}"/>`;
    }
    for (const [d, op] of [
      [0, 1],
      [Math.PI, 0.75],
    ] as const)
      for (const [spread, o] of [
        [0.34, 0.45],
        [0.16, 0.8],
      ] as const)
        shine += `<path d="M${f(cx)} ${f(cy)}L${f(cx + Math.cos(a0 + d - spread) * h * 3)} ${f(cy + Math.sin(a0 + d - spread) * h * 3)}L${f(cx + Math.cos(a0 + d + spread) * h * 3)} ${f(cy + Math.sin(a0 + d + spread) * h * 3)}Z" fill="#fff" fill-opacity="${o * op}"/>`;
    return `<circle cx="${f(cx)}" cy="${f(cy)}" r="${f(h * 1.52)}" fill="${c.dark}"/><g fill="none" stroke="${c.mid}">${rings}</g><mask id="m">${shine}</mask><g fill="none" stroke="${c.light}" mask="url(#m)">${rings}</g><circle cx="${f(cx)}" cy="${f(cy)}" r="${f(h * 0.3)}" fill="${c.base}"/><circle cx="${f(cx)}" cy="${f(cy)}" r="${f(h * 0.2)}" fill="none" stroke="${c.mid}" stroke-width="${f(h * 0.008)}"/><circle cx="${f(cx)}" cy="${f(cy)}" r="${f(h * 0.035)}" fill="${c.deep}"/>`;
  },
  notes: ({ w, h, c, r }) => {
    const rows = 9,
      gap = h / rows,
      bar = gap * 0.5;
    let out = '';
    for (let k = 1; k < rows; k++)
      out += `<rect y="${f(k * gap - 0.4)}" width="${f(w)}" height=".8" fill="${c.dark}"/>`;
    for (const [n, op, from, lo, hi] of [
      [0, 0.6, 0.2, 0, 4],
      [0, 0.6, 0.3, 4, 8],
      [1, 1, 0.38, 1, 7],
    ] as const) {
      let x = w * from,
        y = lo + Math.floor(r() * (hi - lo));
      while (x < w) {
        const len = gap * (0.9 + Math.floor(r() * 4) * 0.9);
        out += `<rect x="${f(x)}" y="${f(y * gap + (gap - bar) / 2)}" width="${f(len)}" height="${f(bar)}" rx="${f(bar / 2)}" fill="${n ? (r() > 0.78 ? c.light : r() > 0.3 ? c.base : c.soft) : c.mid}" fill-opacity="${op}"/>`;
        x += len + gap * (r() > 0.8 ? 1.4 : 0.28);
        const step = Math.round((r() - 0.5) * 5);
        y = y + step < lo || y + step > hi ? y - step : y + step;
        y = Math.min(hi, Math.max(lo, y));
      }
    }
    return out;
  },
  beams: ({ w, h, c, r }) => {
    let out = '';
    const n = 6;
    for (let k = 0; k < n; k++) {
      const x = w * (0.4 + (k / (n - 1)) * 0.56),
        to = x + (r() - 0.5) * h * 2.4,
        half = h * (0.14 + r() * 0.16);
      out += `<polygon points="${pts([
        [x - h * 0.015, -2],
        [x + h * 0.015, -2],
        [to + half, h * 1.02],
        [to - half, h * 1.02],
      ])}" fill="${k % 3 === 1 ? c.light : c.base}" fill-opacity="${f(0.22 + r() * 0.2)}"/><rect x="${f(x - h * 0.045)}" y="-1" width="${f(h * 0.09)}" height="${f(h * 0.05)}" fill="${c.light}"/>`;
    }
    return (
      out +
      `<rect y="${f(h * 0.93)}" width="${f(w)}" height="${f(h * 0.07)}" fill="${c.deep}" fill-opacity=".7"/>`
    );
  },
  tiles: ({ w, h, c, r }) => {
    const s = h / 4,
      k = s * 0.3;
    let out = '';
    for (let x = Math.floor((w * 0.24) / s) * s; x < w; x += s)
      for (let y = 0; y < h - 1; y += s) {
        const a = r() > 0.5,
          col = r() > 0.84 ? c.light : r() > 0.45 ? c.base : c.soft,
          q = s / 2;
        out += `<path d="${a ? `M${f(x + q)} ${f(y)}A${f(q)} ${f(q)} 0 0 1 ${f(x)} ${f(y + q)}M${f(x + s)} ${f(y + q)}A${f(q)} ${f(q)} 0 0 0 ${f(x + q)} ${f(y + s)}` : `M${f(x + q)} ${f(y)}A${f(q)} ${f(q)} 0 0 0 ${f(x + s)} ${f(y + q)}M${f(x)} ${f(y + q)}A${f(q)} ${f(q)} 0 0 1 ${f(x + q)} ${f(y + s)}`}" stroke="${col}"/>`;
      }
    return `<g fill="none" stroke-width="${f(k)}">${out}</g>`;
  },
  scales: ({ w, h, c, r }) => {
    const R = h * 0.21;
    let out = '';
    for (let row = -1; row * R * 0.5 < h + R; row++)
      for (let x = (row % 2 ? R : 0) - R; x < w + R * 2; x += R * 2) {
        const y = row * R * 0.5 + R,
          hot = r(),
          a = hot > 0.93 ? c.light : hot > 0.72 ? c.base : c.mid,
          g = (q: number, fill: string) =>
            `<circle cx="${f(x)}" cy="${f(y)}" r="${f(R * q)}" fill="${fill}"/>`;
        out +=
          g(1, c.deep) + g(0.93, a) + g(0.72, c.deep) + g(0.6, a) + g(0.4, c.deep) + g(0.26, a);
      }
    return out;
  },
  facets: ({ w, h, c, r }) => {
    const s = h / 2.6,
      cols = Math.ceil(w / s) + 2,
      rows = 5,
      ramp = [c.deep, c.dark, c.mid, c.soft, c.base, c.light],
      P = Array.from({ length: rows }, (_, y) =>
        Array.from(
          { length: cols },
          (_, x) =>
            [(x - 0.5 + (r() - 0.5) * 0.7) * s, (y - 0.6 + (r() - 0.5) * 0.7) * s] as [
              number,
              number,
            ],
        ),
      );
    let out = '';
    const tri = (p: [number, number][]) => {
      const x = p.reduce((a, q) => a + q[0], 0) / 3 / w,
        v = Math.min(5, Math.max(0, Math.round((x - 0.22) * 5.2 + (r() - 0.55) * 2.4)));
      out += `<polygon points="${pts(p)}" fill="${ramp[v]}" stroke="${ramp[v]}" stroke-width=".6"/>`;
    };
    for (let y = 0; y < rows - 1; y++)
      for (let x = 0; x < cols - 1; x++) {
        const [a, b, d, e] = [P[y][x], P[y][x + 1], P[y + 1][x], P[y + 1][x + 1]];
        if ((x + y) % 2) {
          tri([a, b, d]);
          tri([b, e, d]);
        } else {
          tri([a, b, e]);
          tri([a, e, d]);
        }
      }
    return out;
  },
  discs: ({ w, h, c, r }) => {
    const ring = (x: number, y: number, q: number) =>
      `M${f(x - q)} ${f(y)}a${f(q)} ${f(q)} 0 1 0 ${f(q * 2)} 0a${f(q)} ${f(q)} 0 1 0 ${f(-q * 2)} 0Z`;
    let a = '',
      b = '';
    for (let k = 0; k < 6; k++)
      a += ring(
        w * 0.42 + k * h * 0.5 + r() * h * 0.2,
        h * (0.15 + r() * 0.75),
        h * (0.28 + r() * 0.34),
      );
    for (let k = 0; k < 2; k++)
      b += ring(
        w - h * (0.3 + k * 0.9 + r() * 0.4),
        h * (0.25 + r() * 0.5),
        h * (0.13 + r() * 0.14),
      );
    return `<path d="${a}" fill="${c.mid}" fill-rule="evenodd"/><path d="${a}" fill="none" stroke="${c.soft}" stroke-width="${f(h * 0.008)}"/><path d="${b}" fill="${c.base}"/>`;
  },
};
export const isPattern = (s: string): s is PatternId => (PATTERNS as readonly string[]).includes(s);

/**
 * `ratio` = width / height. The pattern uses the height as its unit and is not distorted at any
 * ratio.
 */
export function patternSvg(id: string, color: string, seed: string, ratio = 3.4): string {
  const h = 200,
    w = Math.round(h * ratio),
    c = tones(color),
    p = isPattern(id) ? id : 'plain';
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="0 0 ${w} ${h}" preserveAspectRatio="xMaxYMid slice"><rect width="${w}" height="${h}" fill="${c.deep}"/>${DRAW[p]({ w, h, c, r: rng(`${seed}:${p}`) })}</svg>`;
}
const cache = new Map<string, string>();
export function patternUrl(id: string, color: string, seed: string, ratio = 3.4): string {
  const k = `${id}|${color}|${seed}|${ratio}`;
  let u = cache.get(k);
  if (!u) {
    if (cache.size > 200) cache.clear();
    u = `data:image/svg+xml,${encodeURIComponent(patternSvg(id, color, seed, ratio))}`;
    cache.set(k, u);
  }
  return u;
}
