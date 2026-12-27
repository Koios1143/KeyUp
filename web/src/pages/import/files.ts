import { ApiFail, BASE, getToken, request, type ApiError } from '@/lib/api';

export type Picked = { name: string; path: string; file: File };
export const fromList = (l: FileList | null): Picked[] =>
  [...(l ?? [])].map((file) => ({
    name: file.name,
    path: file.webkitRelativePath || file.name,
    file,
  }));
/** 拖進來的項目，資料夾會往下展開。必須在 drop 事件內同步呼叫。 */
export async function fromDrop(d: DataTransfer): Promise<Picked[]> {
  const roots = [...d.items]
      .filter((i) => i.kind === 'file')
      .map((i) => i.webkitGetAsEntry?.() ?? null),
    plain = fromList(d.files);
  if (!roots.some((r) => r?.isDirectory)) return plain;
  const out: Picked[] = [];
  const walk = async (e: FileSystemEntry): Promise<void> => {
    if (out.length >= 2000) return;
    if (e.isFile) {
      const file = await new Promise<File | null>((ok) =>
        (e as FileSystemFileEntry).file(ok, () => ok(null)),
      );
      if (file) out.push({ name: file.name, path: e.fullPath, file });
      return;
    }
    const r = (e as FileSystemDirectoryEntry).createReader();
    for (;;) {
      const part = await new Promise<FileSystemEntry[]>((ok) => r.readEntries(ok, () => ok([])));
      if (!part.length) break;
      for (const x of part) await walk(x);
    }
  };
  for (const r of roots) if (r) await walk(r);
  return out;
}
export const upload = (file: File, onprogress: (p: number) => void, signal: AbortSignal) =>
  sendFile<{ upload_id: string }>('/uploads', file, onprogress, signal);
/** 以 multipart 上傳一個檔案並回報進度。fetch 沒有上傳進度，所以用 XHR。 */
export function sendFile<T>(
  path: string,
  file: File,
  onprogress: (p: number) => void,
  signal: AbortSignal,
): Promise<T> {
  if (import.meta.env.MODE === 'mock')
    return (async () => {
      for (let i = 1; i <= 20; i++) {
        await new Promise((r) => setTimeout(r, 120));
        if (signal.aborted) throw new DOMException('', 'AbortError');
        onprogress(i / 20);
      }
      const d = new FormData();
      d.append('file', file);
      return request<T>('POST', path, { raw: d });
    })();
  return new Promise((ok, no) => {
    const x = new XMLHttpRequest(),
      form = new FormData();
    form.append('file', file);
    x.open('POST', BASE + path);
    x.responseType = 'json';
    const token = getToken();
    if (token) x.setRequestHeader('authorization', `Bearer ${token}`);
    x.upload.onprogress = (e) => {
      if (e.lengthComputable) onprogress(e.loaded / e.total);
    };
    x.onload = () => {
      if (x.status < 300 && x.response) ok(x.response as T);
      else {
        const e = x.response as ApiError | null;
        no(
          new ApiFail(
            e?.code ? e : { code: 'internal', message: x.statusText, retryable: false },
            x.status,
          ),
        );
      }
    };
    x.onerror = () => no(new ApiFail({ code: 'offline', message: 'upload', retryable: true }));
    x.onabort = () => no(new DOMException('', 'AbortError'));
    signal.addEventListener('abort', () => x.abort());
    x.send(form);
  });
}
/** 歌詞檔多半是 UTF-8；失敗時依序嘗試常見的舊編碼。 */
export async function readText(f: File): Promise<string> {
  const b = await f.arrayBuffer(),
    h = new Uint8Array(b.slice(0, 2));
  if (h[0] === 0xff && h[1] === 0xfe) return new TextDecoder('utf-16le').decode(b);
  for (const enc of ['utf-8', 'big5', 'gb18030', 'shift_jis']) {
    try {
      return new TextDecoder(enc, { fatal: true }).decode(b);
    } catch {
      /* 換下一種 */
    }
  }
  return new TextDecoder().decode(b);
}
