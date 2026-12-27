import { del, get, post, upload } from './client';
import type { ApiError, DownloadPlan, MonitorMode } from './types';

/** 設定頁的維護端點（docs/CONTRACTS.md「Maintenance endpoints for the settings page」）。這些型別只有伺服器有定義，在這裡手動對應。 */
export type ToolId = 'yt-dlp' | 'ffmpeg' | 'js-runtime' | 'uv';
export type ToolInfo = {
  id: ToolId;
  state: 'ready' | 'outdated' | 'missing' | 'broken';
  version: string | null;
  origin: 'managed' | 'system' | 'custom' | null;
  path: string | null;
  /** 可以換回的版本 */ previous: string | null;
  /** 查到的新版本 */ latest: string | null;
  updating: {
    phase: 'resolving' | 'downloading' | 'checking' | 'installing';
    bytes_done: number;
    bytes_total: number | null;
  } | null;
  error: ApiError | null;
};
export type StorageUse = {
  categories: { id: string; bytes: number }[];
  total: number;
  library_free: number | null;
  data_free: number | null;
};
export type TokenScope = 'read' | 'control';
export type ApiToken = {
  id: string;
  name: string;
  scope: TokenScope;
  created_at: number;
  last_used_at: number | null;
  expires_at: number | null;
};
/** `monitor` 可能不存在：較舊的伺服器只有 `voice_change_audible`。 */
export type AudioStatus = {
  voice_change_audible: boolean;
  monitor?: MonitorMode;
  /** 每支麥克風目前的音量 */ levels?: { mic_id: string; rms_db: number }[];
};

export type CookieSite = 'youtube' | 'bilibili';
/** 只有狀態，沒有內容。`signed_in` 為 false 表示檔案裡沒有登入資訊。 */
export type Cookies = {
  platform: CookieSite;
  added_at: number | null;
  signed_in: boolean;
  expires_at: number | null;
};

export const upkeep = {
  cookies: () => get<Cookies[]>('/import/cookies'),
  putCookies: (p: CookieSite, file: Blob) =>
    upload<Cookies[]>('PUT', `/import/cookies/${p}`, file, 'text/plain'),
  deleteCookies: (p: CookieSite) => del<Cookies[]>(`/import/cookies/${p}`),
  tools: (check = false) => get<ToolInfo[]>('/tools', check ? { check: true } : undefined),
  updateTool: (id: ToolId) => post<ToolInfo[]>(`/tools/${id}/update`),
  rollbackTool: (id: ToolId) => post<ToolInfo[]>(`/tools/${id}/rollback`),
  storage: () => get<StorageUse>('/storage'),
  rescan: () => post<{ songs: number }>('/library/rescan'),
  tokens: () => get<ApiToken[]>('/tokens'),
  /** `token` 只有這一次看得到。 */
  createToken: (b: { name: string; scope: TokenScope; expires_days?: number }) =>
    post<ApiToken & { token: string }>('/tokens', b),
  deleteToken: (id: string) => del(`/tokens/${id}`),
  /** 刪除並重新安裝 Python 環境。進度在 `modelPlan` 的 `python-env`。 */
  repairPython: () => post<DownloadPlan>('/models/python-env/repair'),
  /** 主機沒有使用原生音訊引擎時為 null。 */
  audioStatus: () => get<AudioStatus | null>('/audio/status'),
};
