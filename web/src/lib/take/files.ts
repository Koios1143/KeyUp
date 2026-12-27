import { ApiFail, extraHeaders, getToken } from '@/lib/api/client';

export const aborted = (e: unknown) => (e as Error | null)?.name === 'AbortError';
/**
 * Download a file with the sign-in information; `onprogress` is 0 to 1 and stays at 0 when the
 * server does not state the length.
 */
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
  // Content sent compressed can be longer than the header says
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
/**
 * Keep holding a lock of the same name, which other tabs of the same browser can also see; it is
 * released automatically when the tab closes.
 */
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
/** Save the file to the downloads folder. */
export function saveFile(f: File) {
  const u = URL.createObjectURL(f),
    a = document.createElement('a');
  a.href = u;
  a.download = f.name;
  a.click();
  setTimeout(() => URL.revokeObjectURL(u), 60_000);
}
