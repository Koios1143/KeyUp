import { fileUrl, type Song } from '@/lib/api';
import type { Peaks } from './peaks';

/** 下載音軌、解碼並計算波形；結果存進 IndexedDB，下次開啟不用重算。 */
const DB = 'kara_peaks',
  STORE = 'peaks',
  KEEP = 40;
type Row = { key: string; at: number; peaks: Peaks };
const open = () =>
  new Promise<IDBDatabase>((ok, no) => {
    const r = indexedDB.open(DB, 1);
    r.onupgradeneeded = () =>
      r.result.createObjectStore(STORE, { keyPath: 'key' }).createIndex('at', 'at');
    r.onsuccess = () => ok(r.result);
    r.onerror = () => no(r.error);
  });
const ask = <T>(r: IDBRequest<T>) =>
  new Promise<T>((ok, no) => {
    r.onsuccess = () => ok(r.result);
    r.onerror = () => no(r.error);
  });
async function read(key: string): Promise<Peaks | null> {
  try {
    const db = await open(),
      row = await ask<Row | undefined>(db.transaction(STORE).objectStore(STORE).get(key));
    db.close();
    return row?.peaks ?? null;
  } catch {
    return null;
  }
}
async function write(key: string, peaks: Peaks) {
  try {
    const db = await open(),
      s = db.transaction(STORE, 'readwrite').objectStore(STORE);
    s.put({ key, at: Date.now(), peaks } satisfies Row);
    const n = await ask(s.count());
    if (n > KEEP) {
      let drop = n - KEEP;
      const c = s.index('at').openKeyCursor();
      c.onsuccess = () => {
        if (c.result && drop-- > 0) {
          s.delete(c.result.primaryKey);
          c.result.continue();
        }
      };
    }
    db.close();
  } catch {
    /* 無法使用快取時每次重算 */
  }
}
async function decode(data: ArrayBuffer): Promise<AudioBuffer> {
  // 低取樣率解碼可大幅減少記憶體；不支援的瀏覽器依序往上試。
  for (const sr of [8000, 22050, 44100]) {
    try {
      return await new OfflineAudioContext(1, 1, sr).decodeAudioData(data.slice(0));
    } catch (e) {
      if (sr === 44100) throw e;
    }
  }
  throw new Error('unreachable');
}
export async function loadPeaks(
  song: Song,
  stem: string,
  signal: AbortSignal,
): Promise<Peaks | null> {
  const a = song.stems[stem];
  if (!a) return null;
  const key = `${song.id}/${a.path}/${a.bytes}`,
    hit = await read(key);
  if (hit) return hit;
  const res = await fetch(fileUrl(song.id, a.path), { signal, credentials: 'same-origin' });
  if (!res.ok) throw new Error(String(res.status));
  const buf = await decode(await res.arrayBuffer());
  if (signal.aborted) return null;
  const channels = Array.from({ length: Math.min(2, buf.numberOfChannels) }, (_, i) =>
      buf.getChannelData(i).slice(),
    ),
    w = new Worker(new URL('./peaks.worker.ts', import.meta.url), { type: 'module' });
  try {
    const p = await new Promise<Peaks>((ok, no) => {
      w.onmessage = (e: MessageEvent<Peaks>) => ok(e.data);
      w.onerror = no;
      w.postMessage(
        { channels, sampleRate: buf.sampleRate },
        channels.map((c) => c.buffer),
      );
    });
    void write(key, p);
    return p;
  } finally {
    w.terminate();
  }
}
