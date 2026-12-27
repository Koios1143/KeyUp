import { go } from '@/app/router.svelte';
import { safeNext } from './next';
/** 登入後回到原本的頁面。沒有站內上一頁時回歌曲。 */
export function leave(next: string | null) {
  const to = safeNext(next);
  if (to) return go(to, true);
  const nav = (window as { navigation?: { canGoBack: boolean } }).navigation;
  if (nav ? nav.canGoBack : history.length > 1) history.back();
  else go('/', true);
}
