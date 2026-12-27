/** 畫布用的 skin 圖片。第一次用到時載入，載入前先畫內建的樣子，所以演唱中不會等圖片。 */
const pics = new Map<string, HTMLImageElement>();
/** 載入好的圖；還沒好或讀不到時是 null。 */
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
/** 先載入，演唱時才不會第一次出現就來不及。 */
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
/** 放進一個方框裡的大小，維持比例。 */
export function within(i: { naturalWidth: number; naturalHeight: number }, w: number, h: number) {
  const k = Math.min(w / i.naturalWidth, h / i.naturalHeight);
  return { w: i.naturalWidth * k, h: i.naturalHeight * k };
}
