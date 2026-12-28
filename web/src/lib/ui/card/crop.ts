/**
 * Crop calculation. `x` and `y` are the offset of the image center from the frame center, with the
 * frame width as 1, so preview and output can use different resolutions.
 */
export type Crop = { zoom: number; x: number; y: number; turns: number };
export type Size = { w: number; h: number };
export const MAX_ZOOM = 5;
export const START: Crop = { zoom: 1, x: 0, y: 0, turns: 0 };
const mod4 = (n: number) => ((n % 4) + 4) % 4;
/** Bounding box size after rotation. */
export const turned = (i: Size, turns: number): Size => (mod4(turns) % 2 ? { w: i.h, h: i.w } : i);
/** Scale at which the image exactly covers the frame (frame width 1, height 1/aspect). */
export const coverScale = (i: Size, turns: number, aspect: number) => {
  const t = turned(i, turns);
  return Math.max(1 / t.w, 1 / aspect / t.h);
};
/** Limit zoom and offset so no blank area shows inside the frame. */
export function clampCrop(c: Crop, i: Size, aspect: number): Crop {
  const zoom = Math.min(MAX_ZOOM, Math.max(1, c.zoom)),
    t = turned(i, c.turns),
    s = coverScale(i, c.turns, aspect) * zoom,
    mx = Math.max(0, (t.w * s - 1) / 2),
    my = Math.max(0, (t.h * s - 1 / aspect) / 2);
  return {
    zoom,
    turns: mod4(c.turns),
    x: Math.min(mx, Math.max(-mx, c.x)) || 0,
    y: Math.min(my, Math.max(-my, c.y)) || 0,
  };
}
export const pan = (c: Crop, dx: number, dy: number, i: Size, aspect: number) =>
  clampCrop({ ...c, x: c.x + dx, y: c.y + dy }, i, aspect);
/**
 * Zoom with (px, py) as the fixed point; coordinates have the frame center as origin and the width
 * as 1.
 */
export function zoomAt(
  c: Crop,
  zoom: number,
  px: number,
  py: number,
  i: Size,
  aspect: number,
): Crop {
  const z = Math.min(MAX_ZOOM, Math.max(1, zoom)),
    k = z / c.zoom;
  return clampCrop({ ...c, zoom: z, x: px - (px - c.x) * k, y: py - (py - c.y) * k }, i, aspect);
}
/** Rotate 90 degrees, keeping the same spot at the frame center. */
export function rotate(c: Crop, dir: 1 | -1, i: Size, aspect: number): Crop {
  const before = coverScale(i, c.turns, aspect) * c.zoom,
    turns = mod4(c.turns + dir),
    k = (coverScale(i, turns, aspect) * c.zoom) / before;
  return clampCrop(
    { ...c, turns, x: (dir === 1 ? -c.y : c.y) * k, y: (dir === 1 ? c.x : -c.x) * k },
    i,
    aspect,
  );
}
/** Preview and output share the same drawing code. */
export function paint(
  g: CanvasRenderingContext2D,
  img: CanvasImageSource,
  i: Size,
  c: Crop,
  W: number,
  H: number,
) {
  const s = coverScale(i, c.turns, W / H) * c.zoom * W;
  g.save();
  g.imageSmoothingQuality = 'high';
  g.clearRect(0, 0, W, H);
  g.translate(W / 2 + c.x * W, H / 2 + c.y * W);
  g.rotate((c.turns * Math.PI) / 2);
  g.drawImage(img, (-i.w * s) / 2, (-i.h * s) / 2, i.w * s, i.h * s);
  g.restore();
}
export async function exportCrop(
  img: CanvasImageSource,
  i: Size,
  c: Crop,
  W: number,
  H: number,
): Promise<Blob> {
  const el = document.createElement('canvas');
  el.width = W;
  el.height = H;
  paint(el.getContext('2d')!, img, i, c, W, H);
  return new Promise((ok, no) =>
    el.toBlob((b) => (b ? ok(b) : no(new Error('encode failed'))), 'image/jpeg', 0.9),
  );
}
