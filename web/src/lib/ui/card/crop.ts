/** 裁切計算。`x`、`y` 是圖片中心相對畫面中心的位移，以畫面寬度為 1，所以預覽和輸出可用不同解析度。 */
export type Crop = { zoom: number; x: number; y: number; turns: number };
export type Size = { w: number; h: number };
export const MAX_ZOOM = 5;
export const START: Crop = { zoom: 1, x: 0, y: 0, turns: 0 };
const mod4 = (n: number) => ((n % 4) + 4) % 4;
/** 旋轉後的外框大小。 */
export const turned = (i: Size, turns: number): Size => (mod4(turns) % 2 ? { w: i.h, h: i.w } : i);
/** 圖片剛好蓋滿畫面時的縮放（畫面寬度為 1、高度為 1/aspect）。 */
export const coverScale = (i: Size, turns: number, aspect: number) => {
  const t = turned(i, turns);
  return Math.max(1 / t.w, 1 / aspect / t.h);
};
/** 限制縮放與位移，畫面內不會露出空白。 */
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
/** 以 (px, py) 為不動點縮放；座標以畫面中心為原點、寬度為 1。 */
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
/** 轉 90 度，畫面中心看到的位置不變。 */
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
/** 預覽和輸出共用同一段繪圖。 */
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
