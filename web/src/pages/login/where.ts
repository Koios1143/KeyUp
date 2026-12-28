import { go } from '@/app/router.svelte';
import { safeNext } from './next';
/** Return to the previous page after signing in. Without an in-site previous page, go to songs. */
export function leave(next: string | null) {
  const to = safeNext(next);
  if (to) return go(to, true);
  const nav = (window as { navigation?: { canGoBack: boolean } }).navigation;
  if (nav ? nav.canGoBack : history.length > 1) history.back();
  else go('/', true);
}
