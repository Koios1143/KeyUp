import { session } from '@/lib/state/session.svelte';
import { isLoopback } from '@/pages/room/invite';
import { go, router } from './router.svelte';

const KEY = 'kara_started';
/** 打開 KeyUp 時先到情境指定的畫面。只在主機這台、每個分頁一次；之後按「點歌」就是點歌。 */
export function firstPage() {
  let again = true;
  try {
    again = !!sessionStorage.getItem(KEY);
    sessionStorage.setItem(KEY, '1');
  } catch {
    /* 存不了就不轉頁，免得每次都被帶走 */
  }
  const start = session.info?.start;
  if (
    again ||
    router.path !== '/' ||
    location.search ||
    !session.isOwner ||
    !isLoopback(location.hostname)
  )
    return;
  if (start === 'stage' || start === 'room') go(`/${start}`, true);
}
