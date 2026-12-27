import { words } from '../i18n/state.svelte';
import type { ApiError, CssProblem, ErrorCode, LimitHit, NeededItem } from './types';

export class ApiFail extends Error {
  code: ErrorCode;
  retryable: boolean;
  status: number;
  /** `tools_missing` 時要先下載的項目。 */
  items: NeededItem[];
  /** `song_too_long` 時 `max` 是幾分鐘。 */
  limit: LimitHit | undefined;
  /** `skin_css` 時每一處不接受的寫法。 */
  css: CssProblem[];
  /** 匯入 skin 時，裡面的哪個檔案有問題。 */
  file: string | undefined;
  constructor(e: ApiError, status = 0) {
    super(e.message);
    this.code = e.code;
    this.retryable = e.retryable;
    this.status = status;
    this.items = e.items ?? [];
    this.limit = e.limit;
    this.css = e.css ?? [];
    this.file = e.file;
  }
}
export type Page<T> = { items: T[]; next_cursor?: string | null; total: number };
type Query = Record<string, string | number | boolean | null | undefined>;

export const BASE = '/api/v1';
let token: string | null = null;
try {
  token = localStorage.getItem('kara_token');
} catch {
  /* 私密瀏覽 */
}
export const getToken = () => token;
export function setToken(t: string | null) {
  token = t;
  try {
    if (t) localStorage.setItem('kara_token', t);
    else localStorage.removeItem('kara_token');
  } catch {
    /* 同上 */
  }
}

/** 每次要求都附上的標頭。首次設定時用來帶設定碼。 */
export const extraHeaders: Record<string, string> = {};

/** 內容與它的版本（ETag）。版本原樣送回 `If-Match`，伺服器據此發現別人已改過。 */
export type Tagged<T> = { data: T; tag: string | null };
/** `tag` 傳入時是 If-Match；模擬伺服器把新版本寫回同一個欄位。 */
export type MockIo = { tag: string | null };
type Handler = (method: string, path: string, body: unknown, io: MockIo) => Promise<unknown>;
let mock: Handler | null = null;
/** 只供 `pnpm mock` 使用。 */
export const useMock = (h: Handler) => {
  mock = h;
};

type Opts = {
  body?: unknown;
  query?: Query;
  raw?: BodyInit;
  type?: string;
  signal?: AbortSignal;
  ifMatch?: string | null;
};
export const request = async <T>(method: string, path: string, opts: Opts = {}): Promise<T> =>
  (await tagged<T>(method, path, opts)).data;
/** 同 `request`，另外回傳版本。 */
export async function tagged<T>(method: string, path: string, opts: Opts = {}): Promise<Tagged<T>> {
  const q = new URLSearchParams();
  for (const [k, v] of Object.entries(opts.query ?? {}))
    if (v !== null && v !== undefined && v !== '') q.set(k, String(v));
  const url = `${path}${q.size ? `?${q}` : ''}`;
  if (mock) {
    const io: MockIo = { tag: opts.ifMatch ?? null };
    return { data: (await mock(method, url, opts.body ?? opts.raw, io)) as T, tag: io.tag };
  }
  const headers: Record<string, string> = { 'accept-language': words.id, ...extraHeaders };
  if (token) headers.authorization = `Bearer ${token}`;
  if (opts.body !== undefined) headers['content-type'] = 'application/json';
  else if (opts.type) headers['content-type'] = opts.type;
  if (opts.ifMatch) headers['if-match'] = opts.ifMatch;
  let res: Response;
  const send = () =>
    fetch(BASE + url, {
      method,
      headers,
      signal: opts.signal,
      credentials: 'same-origin',
      body: opts.raw ?? (opts.body === undefined ? undefined : JSON.stringify(opts.body)),
    });
  // 改了網路設定或換了使用情境後，主機會重新開啟連線埠，中間約 0.1 秒連不上。讀取可以安全地再試。
  const again = async (e: unknown, waits: number[]): Promise<Response> => {
    if ((e as Error).name === 'AbortError' || !waits.length) throw e;
    await new Promise((r) => setTimeout(r, waits[0]));
    opts.signal?.throwIfAborted();
    return send().catch((x) => again(x, waits.slice(1)));
  };
  try {
    res = await send().catch((e) => again(e, method === 'GET' ? [150, 400] : []));
  } catch (e) {
    if ((e as Error).name === 'AbortError') throw e;
    throw new ApiFail({ code: 'offline', message: String(e), retryable: true });
  }
  if (!res.ok) {
    const err = (await res.json().catch(() => null)) as ApiError | null;
    throw new ApiFail(
      err?.code ? err : { code: 'internal', message: res.statusText, retryable: false },
      res.status,
    );
  }
  const tag = res.headers.get('etag');
  return { data: (res.status === 204 ? undefined : await res.json()) as T, tag };
}
export const get = <T>(p: string, query?: Query, signal?: AbortSignal) =>
  request<T>('GET', p, { query, signal });
export const post = <T>(p: string, body: unknown = {}) => request<T>('POST', p, { body });
export const patch = <T>(p: string, body: unknown) => request<T>('PATCH', p, { body });
export const put = <T>(p: string, body: unknown) => request<T>('PUT', p, { body });
export const del = <T = void>(p: string) => request<T>('DELETE', p);
export const upload = <T>(method: 'POST' | 'PUT', p: string, raw: BodyInit, type?: string) =>
  request<T>(method, p, { raw, type });
/** 歌曲包內檔案的網址。 */
export const fileUrl = (songId: string, path: string) =>
  /^(data|blob|https?):/.test(path) ? path : `${BASE}/songs/${songId}/files/${path}`;
