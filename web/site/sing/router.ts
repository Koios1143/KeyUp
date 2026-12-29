/**
 * Replaces `@/app/router.svelte` on the trial page. The stage only ever leaves to song select,
 * which here means going back to the website.
 */
import { trialLang } from './lang';

const home = () => (trialLang() === 'zh-Hant' ? '../zh/' : '../');
export const go = (_to: string, _replace?: boolean) => location.assign(home());
export const router = {
  path: '/stage',
  query: new URLSearchParams(),
  match: null,
  go,
  back: () => go('/'),
  settle: () => {},
};
