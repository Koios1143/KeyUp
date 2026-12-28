import { go, router } from '@/app/router.svelte';
import { t } from '@/lib/i18n';
import { session } from '@/lib/state/session.svelte';
import { socket } from '@/lib/state/socket';
import { toast } from '@/lib/state/toast.svelte';
import { badgeText } from '@/lib/ui/card/badges';
import { collect } from './notice';

/**
 * Shows a notification on any page (except the stage) when a badge is earned. Started once by App.
 */
export function watchBadges() {
  const c = collect((names) =>
    toast(
      names.length > 3
        ? t('profile.page.badge_many', { n: names.length })
        : t('profile.page.badge_got', { names: names.join(t('common.sep.and')) }),
      'info',
      { label: t('profile.page.badge_open'), run: () => go('/me') },
    ),
  );
  const off = socket.on('badge_earned', (m) => {
    c.add(m, session.me?.profile.id, router.path.startsWith('/stage'), (b) => badgeText(b).name);
    if (session.me?.profile.id === m.profile.id) session.me.profile = m.profile;
  });
  return () => {
    off();
    c.stop();
  };
}
