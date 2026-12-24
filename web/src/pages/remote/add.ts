import { go } from '@/app/router.svelte';
import type { Song } from '@/lib/api';
import { room } from '@/lib/state/room.svelte';
import { opensStage } from './start';

/** 歌曲、單曲與排行頁共用的點歌。需要時在這台裝置開舞台，`stage` 可以換成有轉場的換頁。 */
export function addSong(song: Song, opts: { next?: boolean; key?: number | null; chorus?: boolean } = {}, stage: () => void = () => go('/stage')) {
  if (!song.readiness.playable) return; const open = opensStage(room.room, innerWidth >= 760);
  if (room.enqueue(song, opts) && open) stage();
}
