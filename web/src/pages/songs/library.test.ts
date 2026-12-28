import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { Song } from '@/lib/api';
const net = vi.hoisted(() => ({ songs: vi.fn() }));
vi.mock('@/lib/api', async (o) => ({
  ...(await o<object>()),
  api: { songs: net.songs, stats: vi.fn(), bests: vi.fn().mockResolvedValue([]) },
}));
vi.mock('@/lib/songs/best.svelte', () => ({ mine: { load: vi.fn(), best: new Map() } }));
import { lib } from './library.svelte';
const song = (id: string, o: object = {}) =>
    ({ id, title: id, temporary: false, away: false, ...o }) as unknown as Song,
  page = (...items: Song[]) => ({ items, total: items.length, next_cursor: null });

describe('song list updates', () => {
  beforeEach(async () => {
    vi.useFakeTimers();
    net.songs.mockReset().mockResolvedValue(page(song('a', { away: true }), song('b')));
    lib.q = '';
    await lib.load();
    lib.index = 1;
  });
  it('replaces a song in place, for example once it is downloaded', () => {
    lib.changed(song('a'));
    expect(lib.items.map((s) => [s.id, s.away])).toEqual([
      ['a', false],
      ['b', false],
    ]);
    expect(net.songs).toHaveBeenCalledTimes(1);
  });
  it('adds new songs together and keeps the selected one', async () => {
    net.songs.mockResolvedValue(page(song('c'), song('d'), song('a'), song('b')));
    lib.changed(song('c'));
    lib.changed(song('d'));
    await vi.advanceTimersByTimeAsync(900);
    expect(net.songs).toHaveBeenCalledTimes(2);
    expect(lib.items).toHaveLength(4);
    expect(lib.song?.id).toBe('b');
  });
  it('leaves search results and one-time songs alone', async () => {
    lib.changed(song('x', { temporary: true }));
    lib.q = 'b';
    lib.changed(song('y'));
    await vi.advanceTimersByTimeAsync(900);
    expect(net.songs).toHaveBeenCalledTimes(1);
  });
});
