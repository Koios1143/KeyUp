import type { TechniqueStyle } from '@/lib/api/types';
import type { Shown } from '../chart/hits';

/**
 * Shapes of the technique symbols, centered at 0,0 and extending 12 to each side. Shared by canvas
 * and SVG.
 */
export const GLYPH: Record<Shown, string> = {
  vibrato: 'M-12 0Q-9.6 -10 -7.2 0T-2.4 0T2.4 0T7.2 0T12 0',
  scoop: 'M-10 7Q1 7 8.5 -7M1.5 -5L8.5 -7.2L10 0',
  kobushi: 'M-12 6C11 6 9 -10 0 -9C-9 -10 -11 6 12 6',
  fall: 'M-10 -7Q1 -7 8.5 7M1.5 5L8.5 7.2L10 0',
};
export const HUE: Record<Shown, string> = {
  vibrato: '#7fd4ff',
  scoop: '#ffd24a',
  kobushi: '#9ff0b0',
  fall: '#ff9db5',
};
/** Radius of the round badge, and how much the symbol inside is scaled down. */
export const DISC = 17,
  INNER = 0.8,
  INK = '#111113';

const paths = new Map<Shown, Path2D>();
/** Draw one symbol on the canvas centered at x, y. `k` is the scale. */
export function drawMark(
  g: CanvasRenderingContext2D,
  kind: Shown,
  style: TechniqueStyle,
  x: number,
  y: number,
  k: number,
  voice: string,
) {
  let p = paths.get(kind);
  if (!p) paths.set(kind, (p = new Path2D(GLYPH[kind])));
  g.save();
  g.translate(x, y);
  g.scale(k, k);
  g.lineCap = g.lineJoin = 'round';
  if (style === 'badge') {
    g.beginPath();
    g.arc(0, 0, DISC, 0, 7);
    g.fillStyle = HUE[kind];
    g.fill();
    g.scale(INNER, INNER);
    g.strokeStyle = INK;
    g.lineWidth = 3.6;
    g.stroke(p);
  } else {
    const own = g.globalAlpha;
    g.globalAlpha = own * 0.55;
    g.strokeStyle = '#000';
    g.lineWidth = 7.4;
    g.stroke(p);
    g.globalAlpha = own;
    g.strokeStyle = style === 'line' ? voice : HUE[kind];
    g.lineWidth = 3.4;
    g.stroke(p);
  }
  g.restore();
}
