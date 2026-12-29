import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ApiFail, type SearchHit, type Song } from '@/lib/api';
const net = vi.hoisted(() => ({
  songs: vi.fn(),
  search: vi.fn(),
  searchServer: vi.fn(),
  musicServers: vi.fn(),
  importSong: vi.fn(),
  imports: vi.fn(),
  resolveLinks: vi.fn(),
}));
const may = vi.hoisted(() => ({ on: true, keep: false }));
vi.mock('@/lib/api', async (o) => ({
  ...(await o<object>()),
  api: { ...net, stats: vi.fn(), bests: vi.fn().mockResolvedValue([]) },
}));
vi.mock('@/lib/songs/best.svelte', () => ({ mine: { load: vi.fn(), best: new Map() } }));
vi.mock('../import/allowed', () => ({
  canImport: () => may.on,
  canKeep: () => may.keep,
  importClosed: () => false,
  tooLong: (ms: number) => (ms > 600000 ? 'long' : null),
}));
const panel = vi.hoisted(() => ({
  show: vi.fn(),
  expect: vi.fn(),
  keep: true,
  waits: true,
  waitsFor: () => panel.waits,
}));
const list = vi.hoisted(() => ({ open: vi.fn() }));
const at = vi.hoisted(() => ({ room: null as unknown }));
vi.mock('@/app/queue/ordered.svelte', () => ({ ordered: panel }));
vi.mock('./pick.svelte', () => ({ pick: list }));
vi.mock('@/lib/state/room.svelte', () => ({ room: at }));
import { servers } from '../import/servers.svelte';
import { imports as im } from '../import/store.svelte';
import { lib } from './library.svelte';
import { hitOf, online, PAUSE, place, wait, worth } from './online.svelte';
const song = (id: string) => ({ id, title: id }) as unknown as Song,
  hit = (n: string, o: object = {}): SearchHit => ({
    platform: 'youtube',
    external_id: n,
    url: `https://y/${n}`,
    title: n,
    uploader: 'u',
    duration_ms: 1000,
    ...o,
  });
// The test environment does not run $effect, so call them here in the same order.
let cancel: (() => void) | undefined;
const type = async (q: string) => {
    cancel?.();
    lib.q = q;
    place();
    cancel = wait();
    await vi.advanceTimersByTimeAsync(1);
  },
  rest = async (ms: number) => {
    await vi.advanceTimersByTimeAsync(ms);
    place();
  };

describe('songs found online', () => {
  beforeEach(async () => {
    vi.useFakeTimers();
    Object.assign(may, { on: true, keep: false });
    net.songs
      .mockReset()
      .mockResolvedValue({ items: [song('a'), song('b')], total: 2, next_cursor: null });
    net.search
      .mockReset()
      .mockImplementation(async (_q: string, p: string) =>
        p === 'youtube'
          ? [
              hit('x'),
              hit('a', { song_id: 'a' }),
              hit('c', { song_id: 'c' }),
              hit('stream', { duration_ms: 3 * 3600_000 }),
            ]
          : [],
      );
    net.musicServers.mockReset().mockResolvedValue([]);
    net.searchServer.mockReset().mockResolvedValue([]);
    servers.set([]);
    net.importSong.mockReset().mockResolvedValue({
      id: 'j',
      state: 'running',
      temporary: true,
      for_room: true,
      title: 'x',
      stages: [],
      progress: 0,
    });
    lib.q = '';
    im.clear();
    await lib.load();
    lib.setWeb([]);
  });
  afterEach(() => {
    cancel?.();
    vi.useRealTimers();
  });
  it('searches once, after typing stops', async () => {
    await type('晴');
    await vi.advanceTimersByTimeAsync(PAUSE / 2);
    await type('晴天');
    await vi.advanceTimersByTimeAsync(PAUSE / 2);
    expect(net.search).not.toHaveBeenCalled();
    expect(online.waiting).toBe(true);
    await rest(PAUSE);
    expect(net.search.mock.calls.map((c) => c.slice(0, 2))).toEqual([
      ['晴天', 'youtube'],
      ['晴天', 'bilibili'],
    ]);
    expect(online.waiting).toBe(false);
    expect(lib.rows.map((s) => hitOf(s)?.title ?? s.id)).toEqual(['a', 'b', 'x', 'c']);
  });
  it('keeps the selected song when results arrive and goes on into them', async () => {
    await type('晴天');
    lib.index = 1;
    await rest(PAUSE + 10);
    expect(lib.song?.id).toBe('b');
    lib.move(1);
    expect(hitOf(lib.song)?.title).toBe('x');
    lib.move(9);
    expect(lib.index).toBe(3);
    await type('');
    expect(lib.rows).toHaveLength(2);
    expect(lib.song).toBeTruthy();
  });
  it('does not search single letters, filtered lists, or for people who cannot add songs', async () => {
    expect(['https://youtu.be/x', 'a', '晴', 'ab'].map(worth)).toEqual([false, false, true, true]);
    lib.filter = 'favorites';
    await type('晴天');
    await vi.advanceTimersByTimeAsync(PAUSE * 2);
    lib.filter = 'all';
    may.on = false;
    await type('七里香');
    await vi.advanceTimersByTimeAsync(PAUSE * 2);
    expect(net.search).not.toHaveBeenCalled();
  });
  it('requests once and refuses songs that are too long', async () => {
    await online.play(hit('l', { duration_ms: 700000 }));
    expect(net.importSong).not.toHaveBeenCalled();
    const h = hit('x');
    await Promise.all([online.play(h), online.play(h)]);
    await online.play(h);
    expect(net.importSong).toHaveBeenCalledTimes(1);
    expect(net.importSong.mock.calls[0][0]).toMatchObject({
      temporary: true,
      mode: 'full',
      keep: true,
      shown_title: 'x',
      duration_ms: 1000,
      source: { type: 'url', url: h.url },
    });
    expect(panel.expect).toHaveBeenCalledTimes(1);
  });
  it('can request a song again right after it was taken out', async () => {
    const h = hit('z');
    await online.play(h);
    expect(online.busy(h)).toBe(true);
    panel.waits = false;
    expect(online.busy(h)).toBe(false);
    await online.play(h);
    expect(net.importSong).toHaveBeenCalledTimes(2);
    panel.waits = true;
  });
  it('opens the panel for a song that is already in the queue instead of adding it again', async () => {
    const h = hit('x'),
      item = {
        id: 'q1',
        job_id: 'j',
        song: { id: 'j', source: { platform: 'youtube', url: h.url, external_id: null } },
      };
    at.room = { current: null, queue: [item], phase: 'idle' };
    await online.play(h);
    expect(net.importSong).not.toHaveBeenCalled();
    expect(panel.show).toHaveBeenCalledWith(item, true);
    expect(online.spot(h)?.at).toBe(1);
    at.room = null;
  });
  it('lists the video of a pasted link, even when the library already has it', async () => {
    net.resolveLinks.mockReset().mockResolvedValue([hit('a', { song_id: 'a' })]);
    await type('https://youtu.be/abcdefghijk');
    await rest(PAUSE + 10);
    expect(net.search).not.toHaveBeenCalled();
    expect(lib.rows.map((s) => hitOf(s)?.title ?? s.id)).toEqual(['a', 'b', 'a']);
    expect(online.link).toBe(true);
    net.resolveLinks.mockRejectedValue(new Error('down'));
    await type('https://youtu.be/bbbbbbbbbbb');
    await rest(PAUSE + 10);
    expect(online.linkWhy).not.toBe('');
    expect(lib.rows).toHaveLength(2);
  });
  it('opens the list to choose from for a playlist or several links', async () => {
    list.open.mockReset();
    await type('https://www.youtube.com/playlist?list=PL1');
    await rest(PAUSE + 10);
    expect(list.open).toHaveBeenCalledWith(['https://www.youtube.com/playlist?list=PL1']);
    expect(lib.q).toBe('');
    await type('https://youtu.be/abcdefghijk https://youtu.be/bbbbbbbbbbb');
    await rest(PAUSE + 10);
    expect(list.open.mock.lastCall![0]).toHaveLength(2);
  });
  it('searches connected music servers too, and says which one does not answer', async () => {
    const at = 'library://0123456789ab/',
      nas = { id: '0123456789ab', kind: 'jellyfin' as const, name: 'NAS' };
    servers.set([nas, { ...nas, id: 'ffffffffffff', name: 'Away' }]);
    net.search.mockResolvedValue([]);
    net.searchServer.mockImplementation(async (_q: string, id: string) => {
      if (id !== nas.id) throw new ApiFail({ code: 'music_server_offline' } as never, 503);
      return [
        hit('s', { platform: 'jellyfin', url: `${at}1` }),
        hit('al', {
          platform: 'jellyfin',
          url: `${at}album/2`,
          duration_ms: 3 * 3600_000,
          list: { kind: 'album', count: 12 },
        }),
      ];
    });
    await type('晴天');
    await rest(PAUSE + 10);
    expect(lib.web.map((s) => hitOf(s)!.title)).toEqual(['s', 'al']);
    expect(online.failed).toBe('Away');
    // An album is no song: it opens the list to choose from.
    list.open.mockReset();
    const album = hitOf(lib.web[1])!;
    expect(online.why(album)).toBe(null);
    await online.play(album);
    expect(list.open).toHaveBeenCalledWith([`${at}album/2`]);
    expect(net.importSong).not.toHaveBeenCalled();
  });
});
