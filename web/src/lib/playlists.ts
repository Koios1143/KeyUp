import type { Playlist, PlaylistCover, PlaylistItem, Profile, Song } from './api/types';

/** 權限規則與 kara-server playlists.rs 相同；真正的判斷在伺服器。 */
type Head = Pick<Playlist, 'owner' | 'shared' | 'collaborative'>;
const owns = (l: Head, me?: Profile | null) => !!me && l.owner?.id === me.id;
/** 改名、分享、刪除。 */
export const canManage = (l: Head, me?: Profile | null) =>
  owns(l, me) || (l.shared && me?.role === 'owner');
/** 增減與排序歌曲。 */
export const canEdit = (l: Head, me?: Profile | null) =>
  canManage(l, me) || (l.shared && l.collaborative && !!me && me.role !== 'guest');

export type Visibility = 'private' | 'shared' | 'open';
export const visibility = (l: Head): Visibility =>
  l.collaborative ? 'open' : l.shared ? 'shared' : 'private';
export const sharing = (v: Visibility) => ({
  shared: v !== 'private',
  collaborative: v === 'open',
});

/** 可以點的歌：可以播放，或在歌曲庫那台，點了會先下載。 */
export const canQueue = (s: Pick<Song, 'readiness' | 'away'>) => s.readiness.playable || !!s.away;
/** 可以點的項目。 */
export const isReady = (i: PlaylistItem) => !!i.song && canQueue(i.song);
/** 同一首歌第二次以後出現的項目。 */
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
/** 要加入的歌分成新的與已在歌單的；一次加入的歌之間也不重複計算。 */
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
/** 把新增在最後的項目放回原本的位置，回傳完整順序。 */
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

/** 封面：伺服器有提供就用，沒有就取前四首不同的歌。 */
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
/** 匯出檔的大小估計，與 kara-pipeline 打包的內容相同：只有已分離的歌才能省略原曲。 */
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
