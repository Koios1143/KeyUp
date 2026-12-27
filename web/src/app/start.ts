import { session } from '@/lib/state/session.svelte';
import { isLoopback } from '@/pages/room/invite';
import { go, router } from './router.svelte';

const KEY = 'kara_started';
/**
 * When KeyUp opens, go to the screen chosen by the scenario first. Only on the host computer, once
 * per tab; after that, the request button just opens song requests.
 */
export function firstPage() {
  let again = true;
  try {
    again = !!sessionStorage.getItem(KEY);
    sessionStorage.setItem(KEY, '1');
  } catch {
    /* If it cannot be saved, do not redirect, or every visit would be taken there */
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
