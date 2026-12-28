import { describe, expect, it } from 'vitest';
import type { Playlist, PlaylistItem, Profile, Song } from './api/types';
import {
  canEdit,
  canManage,
  coversOf,
  duplicates,
  exportBytes,
  moved,
  putBack,
  sharing,
  split,
  visibility,
} from './playlists';

const p = (id: string, role = 'member') => ({ id, role }) as Profile,
  song = (id: string, o: Partial<Song> = {}) =>
    ({ id, stems: {}, readiness: { playable: true }, ...o }) as unknown as Song;
const it_ = (id: string, s?: string) =>
    ({ id, song: s ? song(s, { color: '#fff' }) : null }) as PlaylistItem,
  list = (o: Partial<Playlist>) =>
    ({
      items: [],
      covers: [],
      owner: p('me'),
      shared: false,
      collaborative: false,
      ...o,
    }) as unknown as Playlist;

describe('playlist permissions mirror the server', () => {
  it('owner, member, guest, server owner', () => {
    expect(canManage(list({}), p('me'))).toBe(true);
    expect(canManage(list({ shared: true }), p('x'))).toBe(false);
    expect(canManage(list({}), p('x', 'owner'))).toBe(false);
    expect(canManage(list({ shared: true }), p('x', 'owner'))).toBe(true);
    const open = list({ shared: true, collaborative: true });
    expect(canEdit(open, p('x'))).toBe(true);
    expect(canEdit(open, p('x', 'guest'))).toBe(false);
    expect(canEdit(open, null)).toBe(false);
    expect(canEdit(list({ shared: true }), p('x'))).toBe(false);
  });
  it('visibility round trip', () => {
    for (const v of ['private', 'shared', 'open'] as const)
      expect(visibility(list(sharing(v)))).toBe(v);
  });
});
describe('items', () => {
  const items = [it_('1', 'a'), it_('2', 'b'), it_('3', 'a'), it_('4'), it_('5'), it_('6', 'a')];
  it('duplicates keep the first and ignore songs still importing', () => {
    expect(duplicates(items).map((i) => i.id)).toEqual(['3', '6']);
  });
  it('splits songs to add, also within the batch', () => {
    const r = split([song('b'), song('c'), song('c')], items);
    expect([r.fresh.map((s) => s.id), r.dup.map((s) => s.id)]).toEqual([['c'], ['b', 'c']]);
  });
  it('moves and restores positions', () => {
    expect(moved(items, '1', 2).map((i) => i.id)).toEqual(['2', '3', '1', '4', '5', '6']);
    expect(moved(items, 'zz', 0)).toHaveLength(6);
    expect(putBack(items, '6', 0)[0]).toBe('6');
    expect(putBack(items, '1', 99).at(-1)).toBe('1');
  });
  it('covers: four different songs, or what the list API sends', () => {
    expect(coversOf(list({ items })).map((c) => c.song_id)).toEqual(['a', 'b']);
    expect(coversOf(list({ covers: [{ song_id: 'z' }] }))).toEqual([{ song_id: 'z' }]);
    expect(coversOf(list({ covers: undefined as never }))).toEqual([]);
  });
});
it('export size leaves out optional files once per song', () => {
  const a = (bytes: number) => ({ path: '', mime: '', bytes, gain_db: 0 }),
    s = song('a', {
      stems: { original: a(100), instrumental: a(10), lead: a(5) },
      video: a(1000),
      cover: a(1),
    }),
    raw = song('b', { stems: { original: a(100) } });
  expect(exportBytes([s, s], true, true)).toBe(1116);
  expect(exportBytes([s], false, false)).toBe(16);
  expect(exportBytes([raw], false, false)).toBe(100);
});
