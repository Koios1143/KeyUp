/**
 * Skin images for the canvas. Loaded on first use, with the built-in look drawn until then, so
 * singing never waits for an image.
 */
const pics = new Map<string, HTMLImageElement>();
/** The loaded image; null while not ready or if it cannot be read. */
export function picture(url: string | null | undefined): HTMLImageElement | null {
  if (!url) return null;
  let i = pics.get(url);
  if (!i) {
    i = new Image();
    i.decoding = 'async';
    i.src = url;
    pics.set(url, i);
  }
  return i.complete && i.naturalWidth > 0 ? i : null;
}
/** Load in advance, so the first appearance during singing is not too late. */
export const preload = (urls: Iterable<string | undefined>) =>
  Promise.all(
    [...urls].map((u) => {
      if (!u) return;
      picture(u);
      return pics
        .get(u)
        ?.decode()
        .catch(() => {});
    }),
  );
/** Size when fitted into a box, keeping the aspect ratio. */
export function within(i: { naturalWidth: number; naturalHeight: number }, w: number, h: number) {
  const k = Math.min(w / i.naturalWidth, h / i.naturalHeight);
  return { w: i.naturalWidth * k, h: i.naturalHeight * k };
}
