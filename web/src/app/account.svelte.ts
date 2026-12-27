import { patch, type Profile } from '@/lib/api';
import { errorText } from '@/lib/api/error';
import { t } from '@/lib/i18n';
import { room } from '@/lib/state/room.svelte';
import { session } from '@/lib/state/session.svelte';
import { toast } from '@/lib/state/toast.svelte';
import { go, router } from './router.svelte';

/** 擁有者核准新帳號。成功後房間狀態會廣播，對方的畫面自己更新。 */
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

/** 帳號狀態的通知，由 App 啟動一次。舞台上不顯示。 */
export function watchAccount() {
  // 自己的帳號被核准，或權限改變：重新讀取。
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
  // 沒有加入房間時收不到廣播：回到這個分頁再查一次。
  $effect(() => {
    if (!session.isPending) return;
    const f = () => {
      if (!document.hidden) void session.refresh().catch(() => {});
    };
    document.addEventListener('visibilitychange', f);
    return () => document.removeEventListener('visibilitychange', f);
  });
  // 擁有者：房間裡有人在等核准，每人只提醒一次。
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
  // 有人輸入錯誤的 PIN，或擁有者的 PIN 太短：登入後提醒一次，詳情在「我的」。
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
