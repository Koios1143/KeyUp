import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { SearchHit, Song } from '@/lib/api';
const net = vi.hoisted(() => ({ songs: vi.fn(), search: vi.fn(), importSong: vi.fn(), imports: vi.fn() }));
const may = vi.hoisted(() => ({ on: true, keep: false }));
vi.mock('@/lib/api', async (o) => ({ ...(await o<object>()), api: { ...net, stats: vi.fn(), bests: vi.fn().mockResolvedValue([]) } }));
vi.mock('@/lib/songs/best.svelte', () => ({ mine: { load: vi.fn(), best: new Map() } }));
vi.mock('../import/allowed', () => ({ canImport: () => may.on, canKeep: () => may.keep, importClosed: () => false, tooLong: (ms: number) => (ms > 600000 ? 'long' : null) }));
import { imports as im } from '../import/store.svelte';
import { lib } from './library.svelte';
import { hitOf, online, PAUSE, place, wait, worth } from './online.svelte';
const song = (id: string) => ({ id, title: id }) as unknown as Song, hit = (n: string, o: object = {}): SearchHit => ({ platform: 'youtube', external_id: n, url: `https://y/${n}`, title: n, uploader: 'u', duration_ms: 1000, ...o });
// 測試環境不會執行 $effect，這裡照同樣的順序自己呼叫。
let cancel: (() => void) | undefined; const type = async (q: string) => { cancel?.(); lib.q = q; place(); cancel = wait(); await vi.advanceTimersByTimeAsync(1); }, rest = async (ms: number) => { await vi.advanceTimersByTimeAsync(ms); place(); };

describe('songs found online', () => {
  beforeEach(async () => { vi.useFakeTimers(); Object.assign(may, { on: true, keep: false }); net.songs.mockReset().mockResolvedValue({ items: [song('a'), song('b')], total: 2, next_cursor: null }); net.search.mockReset().mockImplementation(async (_q: string, p: string) => (p === 'youtube' ? [hit('x'), hit('a', { song_id: 'a' }), hit('c', { song_id: 'c' }), hit('stream', { duration_ms: 3 * 3600_000 })] : [])); net.importSong.mockReset().mockResolvedValue({ id: 'j', state: 'running', temporary: true, title: 'x', stages: [], progress: 0 }); lib.q = ''; im.clear(); await lib.load(); lib.setWeb([]); });
  afterEach(() => { cancel?.(); vi.useRealTimers(); });
  it('searches once, after typing stops', async () => {
    await type('晴'); await vi.advanceTimersByTimeAsync(PAUSE / 2); await type('晴天'); await vi.advanceTimersByTimeAsync(PAUSE / 2); expect(net.search).not.toHaveBeenCalled(); expect(online.waiting).toBe(true);
    await rest(PAUSE); expect(net.search.mock.calls.map((c) => c.slice(0, 2))).toEqual([['晴天', 'youtube'], ['晴天', 'bilibili']]); expect(online.waiting).toBe(false);
    expect(lib.rows.map((s) => hitOf(s)?.title ?? s.id)).toEqual(['a', 'b', 'x', 'c']);
  });
  it('keeps the selected song when results arrive and goes on into them', async () => { await type('晴天'); lib.index = 1; await rest(PAUSE + 10); expect(lib.song?.id).toBe('b'); lib.move(1); expect(hitOf(lib.song)?.title).toBe('x'); lib.move(9); expect(lib.index).toBe(3); await type(''); expect(lib.rows).toHaveLength(2); expect(lib.song).toBeTruthy(); });
  it('does not search links, single letters, filtered lists, or for people who cannot add songs', async () => {
    expect(['https://youtu.be/x', 'a', '晴', 'ab'].map(worth)).toEqual([false, false, true, true]); lib.filter = 'favorites'; await type('晴天'); await vi.advanceTimersByTimeAsync(PAUSE * 2); lib.filter = 'all'; may.on = false; await type('七里香'); await vi.advanceTimersByTimeAsync(PAUSE * 2); expect(net.search).not.toHaveBeenCalled();
  });
  it('requests once and refuses songs that are too long', async () => {
    await online.play(hit('l', { duration_ms: 700000 })); expect(net.importSong).not.toHaveBeenCalled(); const h = hit('x'); await Promise.all([online.play(h), online.play(h)]); await online.play(h); expect(net.importSong).toHaveBeenCalledTimes(1); expect(net.importSong.mock.calls[0][0]).toMatchObject({ temporary: true, source: { type: 'url', url: h.url } });
    await online.keep(h); expect(net.importSong).toHaveBeenCalledTimes(1);
  });
});
