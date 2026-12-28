import type { Song, SongQuery } from '@/lib/api';
import { t } from '@/lib/i18n';

export type Group = 'today' | 'yesterday' | 'week' | 'month' | 'older' | 'never';
/**
 * List headings: songs with the same `key` are grouped together. No groups when sorting by title or
 * play count.
 */
export type Head = { key: string; name?: string; level?: number; when?: Group };
function when(at: number | null | undefined, now: number): Group {
  if (!at) return 'never';
  const day = new Date(now).setHours(0, 0, 0, 0);
  return at >= day
    ? 'today'
    : at >= day - 864e5
      ? 'yesterday'
      : at >= day - 6 * 864e5
        ? 'week'
        : at >= day - 29 * 864e5
          ? 'month'
          : 'older';
}
export function headOf(s: Song, sort: SongQuery['sort'], now: number): Head | null {
  if (sort === 'artist') return { key: s.artist, name: s.artist };
  if (sort === 'difficulty') {
    const n = s.difficulty ? Math.max(1, Math.floor(s.difficulty)) : 0;
    return { key: `${n}`, level: n };
  }
  if (sort === 'recent' || sort === 'added') {
    const w = when(sort === 'added' ? s.added_at : s.last_played_at, now);
    return { key: w, when: w };
  }
  return null;
}
/** Whether to put a heading before each row. */
export function heads(items: Song[], sort: SongQuery['sort'], now: number): (Head | null)[] {
  let last: string | null = null;
  return items.map((s) => {
    const h = headOf(s, sort, now);
    if (!h || h.key === last) return null;
    last = h.key;
    return h;
  });
}
export const nameOf = (x: Head) =>
  x.when
    ? t(`songs.group.${x.when}`)
    : x.level !== undefined
      ? x.level
        ? t('songs.group.level', { n: x.level })
        : t('songs.group.no_level')
      : x.name || t('songs.no_artist');
