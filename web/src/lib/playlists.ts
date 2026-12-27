import type { Playlist, PlaylistCover, PlaylistItem, Profile, Song } from './api/types';

/**
 * Permission rules are the same as in kara-server playlists.rs; the real decision is made by the
 * server.
 */
type Head = Pick<Playlist, 'owner' | 'shared' | 'collaborative'>;
const owns = (l: Head, me?: Profile | null) => !!me && l.owner?.id === me.id;
/** Rename, share, delete. */
export const canManage = (l: Head, me?: Profile | null) =>
  owns(l, me) || (l.shared && me?.role === 'owner');
/** Add, remove and reorder songs. */
export const canEdit = (l: Head, me?: Profile | null) =>
  canManage(l, me) || (l.shared && l.collaborative && !!me && me.role !== 'guest');

export type Visibility = 'private' | 'shared' | 'open';
export const visibility = (l: Head): Visibility =>
  l.collaborative ? 'open' : l.shared ? 'shared' : 'private';
export const sharing = (v: Visibility) => ({
  shared: v !== 'private',
  collaborative: v === 'open',
});

/**
 * A song that can be requested: playable, or on the library computer, in which case requesting it
 * downloads it first.
 */
export const canQueue = (s: Pick<Song, 'readiness' | 'away'>) => s.readiness.playable || !!s.away;
/** An entry that can be requested. */
export const isReady = (i: PlaylistItem) => !!i.song && canQueue(i.song);
/** Entries that are the second or later occurrence of the same song. */
export function duplicates(items: PlaylistItem[]): PlaylistItem[] {
  const seen = new Set<string>();
  return items.filter((i) => {
    const id = i.song?.id;
    if (!id) return false;
    if (seen.has(id)) return true;
    seen.add(id);
    return false;
  });
}
/**
 * Split the songs to add into new ones and ones already in the playlist; repeats within one batch
 * are not counted twice either.
 */
export function split(songs: Song[], items: PlaylistItem[]): { fresh: Song[]; dup: Song[] } {
  const have = new Set(items.map((i) => i.song?.id)),
    fresh: Song[] = [],
    dup: Song[] = [];
  for (const s of songs) {
    (have.has(s.id) ? dup : fresh).push(s);
    have.add(s.id);
  }
  return { fresh, dup };
}
/** Put the entry added at the end back in its original position and return the complete order. */
export function putBack(items: PlaylistItem[], id: string, index: number): string[] {
  const o = items.map((i) => i.id).filter((x) => x !== id);
  o.splice(Math.min(index, o.length), 0, id);
  return o;
}
export function moved(items: PlaylistItem[], id: string, to: number): PlaylistItem[] {
  const o = items.filter((i) => i.id !== id),
    it = items.find((i) => i.id === id);
  if (it) o.splice(to, 0, it);
  return o;
}

/** Covers: use what the server provides, otherwise take the first four different songs. */
export function coversOf(l: Playlist): PlaylistCover[] {
  if (l.items.length || !l.covers?.length) {
    const m = new Map<string, PlaylistCover>();
    for (const i of l.items) {
      if (i.song && !m.has(i.song.id))
        m.set(i.song.id, {
          song_id: i.song.id,
          path: i.song.cover?.path ?? null,
          color: i.song.color ?? null,
        });
      if (m.size === 4) break;
    }
    return [...m.values()];
  }
  return l.covers.slice(0, 4);
}
/**
 * Size estimate of the export file, matching what kara-pipeline packs: only separated songs can
 * omit the original.
 */
export function exportBytes(songs: Song[], video: boolean, original: boolean) {
  const seen = new Set<string>();
  let n = 0;
  for (const s of songs) {
    if (seen.has(s.id)) continue;
    seen.add(s.id);
    for (const [k, a] of Object.entries(s.stems))
      if (k !== 'original' || original || !s.stems.instrumental) n += a.bytes;
    if (video) n += s.video?.bytes ?? 0;
    n += s.cover?.bytes ?? 0;
  }
  return n;
}
