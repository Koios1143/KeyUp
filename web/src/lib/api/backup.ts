import { BASE, get, post, upload } from './client';

/** 備份與還原（docs/CONTRACTS.md）。限擁有者。這些型別只有伺服器有定義，在這裡手動對應。 */
export type BackupMode = 'replace' | 'merge';
export type BackupCopy = {
  id: string;
  /** 每天自動建立，或還原前保留的狀態 */ kind: 'daily' | 'before_restore';
  created_at: number;
  bytes: number;
};
export type BackupEffect = {
  accounts_added: string[];
  accounts_removed: string[];
  accounts_updated: string[];
  renamed: { from: string; to: string }[];
  /** 原本有 PIN、但檔案裡沒有：設定新的 PIN 之前可以直接登入 */ needs_pin: string[];
  /** 原本是擁有者，還原後成為成員 */ demoted: string[];
  performances_added: number;
  performances_removed: number;
  playlists_added: number;
  playlists_removed: number;
  favorites_added: number;
  favorites_removed: number;
  /** 有成績、收藏或歌單，但不在這個曲庫的歌 */ missing_songs: number;
};
export type BackupPreview = {
  id: string;
  created_at: number;
  app_version: string;
  private: boolean;
  counts: {
    accounts: number;
    performances: number;
    favorites: number;
    playlists: number;
    badges: number;
  };
  accounts: { id: string; name: string; here: boolean; performances: number }[];
  /** 備份裡會併入目前擁有者的帳號 */ you: string | null;
  replace: BackupEffect;
  merge: BackupEffect;
  /** 會改變的設定名稱。`machine` 是屬於那台電腦的 */ settings: {
    party: string[];
    machine: string[];
  };
};
export type Restored = {
  effect: BackupEffect;
  settings: string[];
  /** 可以復原的那一份 */ undo: BackupCopy | null;
};

export const backup = {
  url: `${BASE}/backup`,
  copies: () => get<BackupCopy[]>('/backup/copies'),
  read: (file: Blob) =>
    upload<BackupPreview>('POST', '/backup/preview', file, 'application/octet-stream'),
  open: (id: string) => get<BackupPreview>(`/backup/preview/${id}`),
  restore: (b: {
    id: string;
    mode: BackupMode;
    settings: boolean;
    machine_settings: boolean;
    you?: string;
    pin?: string;
  }) => post<Restored>('/backup/restore', b),
  undo: (pin?: string) => post<Restored>('/backup/undo', { pin }),
};
