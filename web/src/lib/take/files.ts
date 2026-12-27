import { ApiFail, extraHeaders, getToken } from '@/lib/api/client';

export const aborted = (e: unknown) => (e as Error | null)?.name === 'AbortError';
/** 帶登入資訊下載檔案；`onprogress` 是 0–1，伺服器沒有說長度時停在 0。 */
export async function getFile(
  url: string,
  signal?: AbortSignal,
  onprogress?: (ratio: number) => void,
): Promise<ArrayBuffer> {
  const token = getToken(),
    own = /^(blob|data):/.test(url);
  let res: Response;
  try {
    res = await fetch(url, {
      signal,
      credentials: 'same-origin',
      headers: own
        ? {}
        : { ...extraHeaders, ...(token ? { authorization: `Bearer ${token}` } : {}) },
    });
  } catch (e) {
    if (aborted(e)) throw e;
    throw new ApiFail({ code: 'offline', message: String(e), retryable: true });
  }
  if (!res.ok) {
    const err = await res.json().catch(() => null);
    throw new ApiFail(
      err?.code
        ? err
        : {
            code: res.status === 404 ? 'not_found' : 'internal',
            message: res.statusText,
            retryable: false,
          },
      res.status,
    );
  }
  const size = Number(res.headers.get('content-length')) || 0;
  if (!res.body || !size || !onprogress) {
    const b = await res.arrayBuffer();
    onprogress?.(1);
    return b;
  }
  const reader = res.body.getReader(),
    out = new Uint8Array(size),
    more: Uint8Array[] = [];
  let at = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    if (at + value.length <= size && !more.length) out.set(value, at);
    else more.push(value);
    at += value.length;
    onprogress(Math.min(1, at / size));
  }
  // 內容經過壓縮傳送時會比標頭說的長
  if (!more.length) return at === size ? out.buffer : out.slice(0, at).buffer;
  const n = more.reduce((a, x) => a + x.length, 0),
    kept = at - n,
    all = new Uint8Array(at);
  all.set(out.subarray(0, kept));
  let p = kept;
  for (const x of more) {
    all.set(x, p);
    p += x.length;
  }
  return all.buffer;
}
/** 一直拿著同名的鎖，同一個瀏覽器的其他分頁也看得到；分頁關掉就自動放開。 */
export const hold = (name: string) => {
  let free = () => {};
  const until = new Promise<void>((ok) => {
    free = ok;
  });
  void navigator.locks?.request(name, { mode: 'shared' }, () => until).catch(() => {});
  return () => free();
};
export const held = async (name: string) =>
  !!(await navigator.locks?.query().catch(() => null))?.held?.some((x) => x.name === name);
/** 把檔案存到下載資料夾。 */
export function saveFile(f: File) {
  const u = URL.createObjectURL(f),
    a = document.createElement('a');
  a.href = u;
  a.download = f.name;
  a.click();
  setTimeout(() => URL.revokeObjectURL(u), 60_000);
}
