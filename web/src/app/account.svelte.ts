import { patch, type Profile } from '@/lib/api';
import { errorText } from '@/lib/api/error';
import { t } from '@/lib/i18n';
import { room } from '@/lib/state/room.svelte';
import { session } from '@/lib/state/session.svelte';
import { toast } from '@/lib/state/toast.svelte';
import { go, router } from '@/app/router.svelte';

/**
 * The owner approves a new account. On success the room state is broadcast and their screen updates
 * itself.
 */
export async function approve(p: Pick<Profile, 'id' | 'name'>): Promise<Profile | null> {
  try {
    const x = await patch<Profile>(`/profiles/${p.id}`, { approve: true });
    toast(t('settings.users.approved', { name: p.name }));
    return x;
  } catch (e) {
    toast(errorText(e), 'bad');
    return null;
  }
}
const quiet = () => /^\/(stage|setup|login)/.test(router.path);

/** Account status notices, started once by App. Not shown on the stage. */
export function watchAccount() {
  // Your own account was approved or its permissions changed: reread it.
  $effect(() => {
    const me = session.me?.profile,
      now = room.room?.members.find((m) => m.profile && m.profile.id === me?.id)?.profile;
    if (!me || !now || (now.role === me.role && now.pending === me.pending)) return;
    const done = me.pending && !now.pending;
    void session.refresh().then(
      () => {
        if (done && !session.isPending) toast(t('profile.pending.done'));
      },
      () => {},
    );
  });
  // Broadcasts are not received outside a room: check again when returning to this tab.
  $effect(() => {
    if (!session.isPending) return;
    const f = () => {
      if (!document.hidden) void session.refresh().catch(() => {});
    };
    document.addEventListener('visibilitychange', f);
    return () => document.removeEventListener('visibilitychange', f);
  });
  // Owner: someone in the room is waiting for approval; remind only once per person.
  const told = new Set<string>();
  $effect(() => {
    if (!session.isOwner || quiet() || /^\/(settings\/users|room)/.test(router.path)) return;
    for (const m of room.room?.members ?? []) {
      const p = m.profile;
      if (!p?.pending || told.has(p.id)) continue;
      told.add(p.id);
      toast(t('settings.users.wants', { name: p.name }), 'info', {
        label: t('settings.users.approve'),
        run: () => void approve(p),
      });
    }
  });
  // Someone entered a wrong PIN, or the owner's PIN is too short: remind once after sign-in, with
  // details on the "Me" page.
  let last = '';
  $effect(() => {
    const me = session.me;
    if (!me || quiet() || router.path === '/me') return;
    const f = me.failed_logins?.count ? me.failed_logins : null,
      key = `${me.profile.id}:${f?.last_at ?? ''}:${me.pin_weak}`;
    if (key === last || (!f && !me.pin_weak)) return;
    last = key;
    toast(t(f ? 'profile.safety.failed' : 'profile.safety.weak'), 'bad', {
      label: t('profile.safety.view'),
      run: () => go('/me'),
    });
  });
}
