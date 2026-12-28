/**
 * Demo data for music servers. URL options: ?noservers (none connected), ?oneserver. In the form,
 * an address or password containing "offline", "wrong", "kind" or "cert" shows that error. The
 * Plex code counts as entered after six seconds.
 */
import {
  ApiFail,
  type ConnectMusicServer,
  type ErrorCode,
  type MusicServer,
  type SearchHit,
  type Song,
} from '@/lib/api';
import { UNHANDLED } from './mock-profile';

const flag = (k: string) => new URLSearchParams(location.search).has(k),
  wait = (ms: number) => new Promise((r) => setTimeout(r, ms));
const fail = (code: ErrorCode, status = 400) =>
  new ApiFail({ code, message: 'mock', retryable: code === 'music_server_offline' }, status);
let servers: MusicServer[] = flag('noservers')
  ? []
  : [
      {
        id: 'aaaa00000001',
        kind: 'jellyfin' as const,
        name: '客廳 NAS',
        url: 'http://192.168.1.20:8096',
        username: 'karaoke',
      },
      {
        id: 'aaaa00000002',
        kind: 'subsonic' as const,
        name: 'Navidrome',
        url: 'https://music.example.net',
        username: 'mina',
      },
    ].slice(0, flag('oneserver') ? 1 : 2);
let asked = 0;

const hit = (s: MusicServer, x: Song, i: string, o: Partial<SearchHit> = {}): SearchHit => ({
  platform: s.kind,
  external_id: `${s.id}-${i}`,
  url: `library://${s.id}/${i}`,
  title: x.title,
  uploader: x.artist,
  duration_ms: x.duration_ms,
  thumbnail: x.cover?.path ?? null,
  views: null,
  album: x.album ?? '精選集',
  ...o,
});
export async function serversMock(
  songs: Song[],
  method: string,
  p: string,
  q: URLSearchParams,
  body: unknown,
): Promise<unknown> {
  if (p === '/search' && q.get('server')) {
    await wait(500);
    const s = servers.find((x) => x.id === q.get('server')),
      text = q.get('q') ?? '';
    if (!s) throw fail('music_server_gone', 404);
    if (text.includes('離線') && s.kind === 'subsonic') throw fail('music_server_offline', 503);
    if (text.includes('沒有')) return [];
    if (s.kind === 'subsonic') return [hit(s, songs[5], 's5')];
    const list = (kind: 'album' | 'playlist', title: string, x: Song, count: number) =>
      hit(s, x, `${kind}/1`, {
        title,
        album: null,
        duration_ms: null,
        list: { kind, count },
      });
    return [
      hit(s, songs[0], 's0'),
      hit(s, songs[1], 's1'),
      list('album', '精選集', songs[2], 12),
      list('playlist', '週末要唱的歌', songs[3], 24),
    ];
  }
  if (p === '/import/resolve') {
    const m = /^library:\/\/(\w+)\/(album|playlist)\//.exec((body as { text: string }).text),
      s = servers.find((x) => x.id === m?.[1]);
    if (!m) return UNHANDLED;
    if (!s) throw fail('music_server_gone', 404);
    await wait(700);
    return Array.from({ length: m[2] === 'album' ? 12 : 24 }, (_, i) =>
      hit(s, songs[i % songs.length], `t${i}`, {
        song_id: i % 9 === 3 ? songs[i % songs.length].id : null,
      }),
    );
  }
  if (p === '/import/plex') {
    await wait(400);
    asked = Date.now();
    return { id: 'demo', code: 'K7PX', expires_at: Date.now() + 9e5 };
  }
  if (p.startsWith('/import/plex/'))
    return {
      machines:
        Date.now() - asked < 6000
          ? null
          : [
              { id: 'm1', name: '書房的 Plex', owned: true },
              { id: 'm2', name: 'Family', owned: false },
            ],
    };
  if (!p.startsWith('/import/servers')) return UNHANDLED;
  const id = p.split('/')[3];
  if (method === 'GET') return structuredClone(servers);
  await wait(600);
  if (method === 'DELETE') {
    servers = servers.filter((s) => s.id !== id);
    return undefined;
  }
  if (id) {
    if (servers.find((s) => s.id === id)?.kind === 'subsonic')
      throw fail('music_server_offline', 503);
    return undefined;
  }
  const b = body as ConnectMusicServer,
    all = `${b.url} ${b.password} ${b.token}`;
  if (all.includes('offline')) throw fail('music_server_offline', 503);
  if (all.includes('wrong')) throw fail('music_server_login');
  if (all.includes('kind')) throw fail('music_server_kind');
  if (all.includes('cert')) throw fail('music_server_certificate');
  const made: MusicServer = {
    id: Array.from({ length: 12 }, () => Math.floor(Math.random() * 16).toString(16)).join(''),
    kind: b.kind,
    name: b.name || (b.kind === 'plex' ? '書房的 Plex' : 'Demo'),
    url: b.url || 'https://plex.example.net:32400',
    username: b.username ?? null,
  };
  servers.push(made);
  return structuredClone(made);
}
