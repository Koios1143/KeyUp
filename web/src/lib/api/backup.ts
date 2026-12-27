import { BASE, get, post, upload } from './client';

/**
 * Backup and restore (docs/CONTRACTS.md). Owner only. Only the server defines these types, so they
 * are mirrored here by hand.
 */
export type BackupMode = 'replace' | 'merge';
export type BackupCopy = {
  id: string;
  /** A state created automatically every day, or kept before a restore */
  kind: 'daily' | 'before_restore';
  created_at: number;
  bytes: number;
};
export type BackupEffect = {
  accounts_added: string[];
  accounts_removed: string[];
  accounts_updated: string[];
  renamed: { from: string; to: string }[];
  /** Had a PIN, but the file does not include it: can sign in directly until a new PIN is set */
  needs_pin: string[];
  /** Was an owner, becomes a member after the restore */
  demoted: string[];
  performances_added: number;
  performances_removed: number;
  playlists_added: number;
  playlists_removed: number;
  favorites_added: number;
  favorites_removed: number;
  /** Songs that have results, favorites or playlist entries but are not in this library */
  missing_songs: number;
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
  /** Accounts in the backup that will be merged into the current owner */
  you: string | null;
  replace: BackupEffect;
  merge: BackupEffect;
  /** Names of the settings that will change. `machine` ones belong to that computer */
  settings: {
    party: string[];
    machine: string[];
  };
};
export type Restored = {
  effect: BackupEffect;
  settings: string[];
  /** The copy that can be undone to. */
  undo: BackupCopy | null;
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
