/**
 * Demo data for the maintenance endpoints. URL options: ?toolfail (update fails), ?tooluser
 * (user-specified yt-dlp), ?busy (the Python environment is in use), ?hardware, ?software, ?silent
 * (the host's monitoring method), ?nodisk, ?fixedfolder (model folder), ?nocopies, ?same, ?noyou, ?badfile, ?newer (backup).
 */
import {
  ApiFail,
  type ApiToken,
  type BackupCopy,
  type BackupEffect,
  type BackupPreview,
  type AudioStatus,
  type Cookies,
  type ErrorCode,
  type ModelFolder,
  type StorageUse,
  type ToolInfo,
} from '@/lib/api';
import { UNHANDLED } from './mock-profile';

const flag = (k: string) => new URLSearchParams(location.search).has(k),
  GB = 1e9,
  DAY = 864e5;
const fail = (code: ErrorCode, status = 400) =>
  new ApiFail({ code, message: 'mock', retryable: false }, status);
const yt: ToolInfo = {
  id: 'yt-dlp',
  state: 'ready',
  version: '2026.11.12',
  origin: flag('tooluser') ? 'custom' : 'managed',
  path: null,
  previous: '2026.10.22',
  latest: null,
  updating: null,
  error: null,
};
const folder: ModelFolder = {
  path: 'C:\\Users\\Owen\\AppData\\Local\\karaoke',
  default_path: 'C:\\Users\\Owen\\AppData\\Local\\karaoke',
  fixed: flag('fixedfolder'),
  missing: false,
  free_bytes: 38.6 * GB,
  moving: null,
  error: null,
};
if (flag('nodisk')) Object.assign(folder, { path: 'E:\\KeyUp', missing: true, free_bytes: null });
const cookies: Cookies[] = [
  {
    platform: 'youtube',
    added_at: Date.now() - 3 * DAY,
    signed_in: true,
    expires_at: Date.now() + 200 * DAY,
  },
  { platform: 'bilibili', added_at: null, signed_in: false, expires_at: null },
];
let tokens: ApiToken[] = [
  {
    id: 'k1',
    name: '直播控制台',
    scope: 'control',
    created_at: Date.now() - 40 * DAY,
    last_used_at: Date.now() - 3 * 36e5,
    expires_at: Date.now() + 50 * DAY,
  },
  {
    id: 'k2',
    name: '客廳平板上的歌詞顯示程式，名稱特別長的那一個',
    scope: 'read',
    created_at: Date.now() - 90 * DAY,
    last_used_at: null,
    expires_at: Date.now() - 2 * DAY,
  },
];
const storage: StorageUse = {
  categories: Object.entries({
    video: 31.2,
    stems: 12.4,
    original: 6.1,
    song_data: 0.4,
    models: 15.6,
    worker: 6.8,
    tools: 0.21,
    cache: 1.9,
    uploads: 0,
    recordings: 2.3,
    backgrounds: 0.35,
    database: 0.012,
  }).map(([id, n]) => ({ id, bytes: n * GB })),
  total: 77.272 * GB,
  library_free: 214 * GB,
  data_free: 41 * GB,
};

const none: BackupEffect = {
  accounts_added: [],
  accounts_removed: [],
  accounts_updated: [],
  renamed: [],
  needs_pin: [],
  demoted: [],
  performances_added: 0,
  performances_removed: 0,
  playlists_added: 0,
  playlists_removed: 0,
  favorites_added: 0,
  favorites_removed: 0,
  missing_songs: 0,
};
let copies: BackupCopy[] = flag('nocopies')
  ? []
  : [
      ...Array.from({ length: 4 }, (_, i): BackupCopy => ({
        id: `d${i}`,
        kind: 'daily',
        created_at: Date.now() - i * DAY - 36e5,
        bytes: 3.1e6 - i * 4e4,
      })),
    ];
const preview = (id: string): BackupPreview => ({
  id,
  created_at: Date.now() - 6 * DAY,
  app_version: '0.1.0',
  private: false,
  counts: { accounts: 8, performances: 412, favorites: 96, playlists: 7, badges: 31 },
  accounts: [
    { id: 'b1', name: '小恩', here: true, performances: 214 },
    { id: 'b2', name: '小葵', here: false, performances: 40 },
  ],
  you: flag('noyou') ? null : 'b1',
  replace: {
    ...none,
    accounts_added: ['小葵', '林曉東'],
    accounts_removed: ['Mika'],
    accounts_updated: ['阿哲'],
    needs_pin: ['小葵'],
    demoted: ['林曉東'],
    performances_added: 58,
    performances_removed: 12,
    favorites_added: 9,
    playlists_removed: 1,
    missing_songs: 3,
  },
  merge: flag('same')
    ? none
    : {
        ...none,
        accounts_added: ['小葵', '林曉東'],
        renamed: [{ from: '小葵', to: '小葵 2' }],
        needs_pin: ['小葵'],
        performances_added: 58,
        favorites_added: 9,
        playlists_added: 2,
        missing_songs: 3,
      },
  settings: {
    party: ['party.fair_queue', 'party.can_skip', 'difficulty'],
    machine: ['audio.output_device', 'library_path'],
  },
});

export async function mockUpkeep(
  method: string,
  p: string,
  body: unknown,
  on: boolean,
): Promise<unknown> {
  if (p === '/backup/copies') return structuredClone(copies);
  if (p === '/backup/preview') {
    await new Promise((r) => setTimeout(r, 500));
    if (flag('badfile')) throw fail('invalid_input');
    if (flag('newer')) throw fail('unsupported_format', 415);
    return preview('file');
  }
  if (p.startsWith('/backup/preview/')) return preview(p.split('/')[3]);
  if (p === '/backup/restore' || p === '/backup/undo') {
    await new Promise((r) => setTimeout(r, 600));
    if ((body as { pin?: string }).pin !== '1234') throw fail('forbidden', 403);
    const undo: BackupCopy = {
      id: `u${copies.length}`,
      kind: 'before_restore',
      created_at: Date.now(),
      bytes: 3.2e6,
    };
    copies = [undo, ...copies];
    return { effect: none, settings: [], undo };
  }
  if (p.startsWith('/import/cookies')) {
    const x = cookies.find((c) => c.platform === p.split('/')[3]);
    if (x && method === 'PUT') {
      const text = await (body as Blob).text();
      if (!text.includes(x.platform)) throw fail('invalid_input');
      Object.assign(x, {
        added_at: Date.now(),
        signed_in: /LOGIN_INFO|SESSDATA/.test(text),
        expires_at: Date.now() + 180 * DAY,
      });
    }
    if (x && method === 'DELETE')
      Object.assign(x, { added_at: null, signed_in: false, expires_at: null });
    return structuredClone(cookies);
  }
  if (p === '/tools') return [structuredClone(yt)];
  if (p === '/tools/yt-dlp/update') {
    if (yt.updating) throw fail('conflict', 409);
    Object.assign(yt, {
      error: null,
      updating: { phase: 'resolving', bytes_done: 0, bytes_total: null },
    });
    let n = 0;
    const id = setInterval(() => {
      n += 4e6;
      if (n < 24e6) {
        yt.updating = { phase: 'downloading', bytes_done: n, bytes_total: 24e6 };
        return;
      }
      if (flag('held')) {
        yt.updating = { phase: 'checking', bytes_done: 0, bytes_total: null };
        return;
      }
      clearInterval(id);
      yt.updating = null;
      if (flag('toolfail')) yt.error = { code: 'offline', message: 'mock', retryable: true };
      else if (yt.version !== '2026.12.10') {
        yt.previous = yt.version;
        yt.version = '2026.12.10';
      }
    }, 500);
    return [structuredClone(yt)];
  }
  if (p === '/tools/yt-dlp/rollback') {
    [yt.version, yt.previous] = [yt.previous, yt.version];
    return [structuredClone(yt)];
  }
  if (p === '/models/folder/check') {
    const { path } = body as { path: string };
    if (!/^([a-z]:[\\/]|\/)/i.test(path)) throw fail('invalid_input');
    const to = /^.:.?$/.test(path) ? `${path.slice(0, 2)}\\KeyUp` : path;
    const free = (/^c/i.test(to) ? 38.6 : /^f/i.test(to) ? 9 : 812) * GB,
      bytes = to === folder.path || location.pathname === '/setup' ? 0 : 14.8 * GB;
    return { path: to, bytes, free_bytes: free, fits: bytes < free };
  }
  if (p === '/models/folder') {
    if (method === 'DELETE') {
      folder.moving = null;
      return undefined;
    }
    if (method === 'PUT') {
      const to = (body as { path: string | null }).path ?? folder.default_path;
      folder.moving = { path: to, progress: 0, cleaning: false };
      const end = () =>
        Object.assign(folder, { path: to, free_bytes: 797 * GB, moving: null, missing: false });
      if (location.pathname === '/setup') end();
      else {
        const step = setInterval(() => {
          if (!folder.moving) return clearInterval(step);
          folder.moving.progress = Math.min(1, folder.moving.progress + 0.04);
          if (folder.moving.cleaning) {
            clearInterval(step);
            end();
          } else folder.moving.cleaning = folder.moving.progress >= 1;
        }, 400);
      }
    }
    return structuredClone(folder);
  }
  if (p === '/storage') {
    await new Promise((r) => setTimeout(r, 600));
    return storage;
  }
  if (p === '/library/rescan') {
    await new Promise((r) => setTimeout(r, 900));
    return { songs: 24 };
  }
  if (p === '/audio/status')
    return flag('hardware') || flag('software') || flag('silent')
      ? ({
          voice_change_audible: flag('software'),
          monitor: flag('silent') ? 'off' : flag('software') ? 'software' : 'hardware',
        } satisfies AudioStatus)
      : null;
  if (p === '/tokens' && method === 'GET') return structuredClone(tokens);
  if (p === '/tokens') {
    if (!on) throw fail('feature_disabled', 403);
    const b = body as { name: string; scope: ApiToken['scope']; expires_days?: number },
      x: ApiToken = {
        id: `k${Math.random()}`,
        name: b.name,
        scope: b.scope,
        created_at: Date.now(),
        last_used_at: null,
        expires_at: b.expires_days ? Date.now() + b.expires_days * DAY : null,
      };
    tokens = [x, ...tokens];
    return { ...x, token: `kara_${'0123456789abcdef'.repeat(4)}` };
  }
  if (p.startsWith('/tokens/')) {
    tokens = tokens.filter((x) => x.id !== p.split('/')[2]);
    return undefined;
  }
  return UNHANDLED;
}
