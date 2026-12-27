import type { Who } from '@/app/queue/ask.svelte';
import { go } from '@/app/router.svelte';
import type { Song } from '@/lib/api';
import { room } from '@/lib/state/room.svelte';
import { t } from '@/lib/i18n';
import { canQueue } from '@/lib/playlists';
import { toast } from '@/lib/state/toast.svelte';
import { opensStage } from './start';

/**
 * Song request shared by the song, single song and leaderboard pages. Opens the stage on this
 * device when needed; `stage` can be replaced with a navigation that has a transition.
 */
export function addSong(
  song: Song,
  opts: { next?: boolean; key?: number | null } & Partial<Who> = {},
  stage: () => void = () => go('/stage'),
) {
  if (!canQueue(song)) return;
  // Left the local room earlier: requesting a song means coming back. Wait until it is known
  // whether the room has a stage before deciding whether to open one.
  if (room.refused === 'left') {
    room.comeBack();
    const end = performance.now() + 5000,
      wait = () => {
        if (room.room) addSong(song, opts, stage);
        else if (!room.refused && performance.now() < end) setTimeout(wait, 50);
        else toast(t('common.cannot_connect'), 'bad');
      };
    wait();
    return;
  }
  const open = opensStage(room.room, innerWidth >= 760);
  // Songs that still need downloading stay on the song selection page and are added automatically
  // when the download finishes.
  if (room.enqueue(song, opts) && open && !song.away) stage();
}
