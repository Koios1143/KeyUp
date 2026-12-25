import type { Who } from '@/app/queue/ask.svelte';
import { go } from '@/app/router.svelte';
import type { Song } from '@/lib/api';
import { room } from '@/lib/state/room.svelte';
import { t } from '@/lib/i18n';
import { canQueue } from '@/lib/playlists';
import { toast } from '@/lib/state/toast.svelte';
import { stageBack } from '@/app/stage-back.svelte';
import { opensStage, stageOn } from './start';

/** 歌曲、單曲與排行頁共用的點歌。需要時在這台裝置開舞台，`stage` 可以換成有轉場的換頁。 */
export function addSong(song: Song, opts: { next?: boolean; key?: number | null } & Partial<Who> = {}, stage: () => void = () => go('/stage')) {
  if (!canQueue(song)) return;
  // 之前離開過本機房間：點歌就是要回來。等知道房間裡有沒有舞台，再決定要不要開
  if (room.refused === 'left') { room.comeBack(); const end = performance.now() + 5000, wait = () => { if (room.room) addSong(song, opts, stage); else if (!room.refused && performance.now() < end) setTimeout(wait, 50); else toast(t('common.cannot_connect'), 'bad'); }; wait(); return; }
  const open = opensStage(room.room, innerWidth >= 760) || (stageBack.on && innerWidth >= 760 && !stageOn(room.room));
  // 還要下載的歌先留在選歌頁，下載完會自動加入。
  if (room.enqueue(song, opts) && open && !song.away) stage();
}
