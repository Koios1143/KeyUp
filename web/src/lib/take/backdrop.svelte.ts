/** 影片自己的背景圖片。只留在這個瀏覽器（IndexedDB），不上傳；每首歌共用同一張。 */
const DB = 'kara_export',
  STORE = 'pictures',
  KEY = 'back';
/** 長邊最多這麼大，影片用不到更多。 */
export const MAX_SIDE = 2560;
const MAX_BYTES = 80e6;
export type PicFail =
  /** 不是瀏覽器看得懂的圖片，或檔案壞了 */ 'unreadable' | /** 太大，打不開 */ 'big';
export class PicError extends Error {
  constructor(
    public code: PicFail,
    cause?: unknown,
  ) {
    super(code, { cause });
  }
}
/** 縮小到長邊不超過 `max`；本來就小的不放大。 */
export function shrink(w: number, h: number, max = MAX_SIDE): [number, number] {
  const k = Math.min(1, max / Math.max(w, h));
  return [Math.max(1, Math.round(w * k)), Math.max(1, Math.round(h * k))];
}

const open = () =>
  new Promise<IDBDatabase>((ok, no) => {
    const r = indexedDB.open(DB, 1);
    r.onupgradeneeded = () => r.result.createObjectStore(STORE);
    r.onsuccess = () => ok(r.result);
    r.onerror = () => no(r.error);
  });
async function store<T>(
  mode: IDBTransactionMode,
  f: (s: IDBObjectStore) => IDBRequest<T>,
): Promise<T> {
  const db = await open();
  try {
    return await new Promise<T>((ok, no) => {
      const x = db.transaction(STORE, mode),
        r = f(x.objectStore(STORE));
      x.oncomplete = () => ok(r.result);
      x.onerror = x.onabort = () => no(x.error);
    });
  } finally {
    db.close();
  }
}

/** 解碼、轉正、縮小，存成 JPEG；透明的地方變成黑色。 */
async function convert(file: Blob): Promise<Blob> {
  if (file.size > MAX_BYTES) throw new PicError('big');
  const src = await createImageBitmap(file).catch((e) => {
      throw new PicError('unreadable', e);
    }),
    c = document.createElement('canvas');
  try {
    [c.width, c.height] = shrink(src.width, src.height);
    const g = c.getContext('2d', { alpha: false })!;
    g.imageSmoothingQuality = 'high';
    g.fillStyle = '#000';
    g.fillRect(0, 0, c.width, c.height);
    g.drawImage(src, 0, 0, c.width, c.height);
    const b = await new Promise<Blob | null>((ok) => c.toBlob(ok, 'image/jpeg', 0.92));
    if (!b) throw new PicError('big');
    return b;
  } finally {
    src.close();
    c.width = c.height = 0;
  }
}
class Backdrop {
  pic = $state.raw<ImageBitmap | null>(null);
  private asked = false;
  /** 第一次打開匯出畫面時讀取。 */
  async load() {
    if (this.asked) return;
    this.asked = true;
    try {
      const b = await store<Blob | undefined>('readonly', (s) => s.get(KEY));
      if (b && !this.pic) this.pic = await createImageBitmap(b);
    } catch {
      /* 沒有存過，或私密瀏覽 */
    }
  }
  /** 看不懂時丟出 `PicError`。回傳有沒有存下來；存不下來時這次還是能用。 */
  async choose(file: Blob): Promise<boolean> {
    const b = await convert(file);
    this.asked = true;
    this.pic = await createImageBitmap(b);
    try {
      await store('readwrite', (s) => s.put(b, KEY));
      return true;
    } catch {
      return false;
    }
  }
  async remove() {
    this.pic = null;
    await store('readwrite', (s) => s.delete(KEY)).catch(() => {});
  }
}
export const backdrop = new Backdrop();
