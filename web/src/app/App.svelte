<script lang="ts">
  import { tick, untrack, type Component } from 'svelte';
  import { t } from '@/lib/i18n';
  import { manifest, words } from '@/lib/i18n/state.svelte';
  import { prefs } from '@/lib/state/prefs.svelte';
  import { skin } from '@/lib/state/skin.svelte';
  import { bare } from '@/lib/skin/overlay';
  import { sound } from '@/lib/state/sound.svelte';
  import { toast } from '@/lib/state/toast.svelte';
  import { turn } from '@/lib/ui/motion';
  import { room } from '@/lib/state/room.svelte';
  import { session } from '@/lib/state/session.svelte';
  import { ConnectionCheck } from '@/lib/net-check';
  import Button from '@/lib/ui/Button.svelte';
  import Empty from '@/lib/ui/Empty.svelte';
  import LyricPicker from './lyrics/LyricPicker.svelte';
  import ConfirmAdd from './queue/ConfirmAdd.svelte';
  import OrderedPanel from './queue/OrderedPanel.svelte';
  import WhereSound from './queue/WhereSound.svelte';
  import WhichSong from './queue/WhichSong.svelte';
  import Toasts from '@/lib/ui/Toasts.svelte';
  import { watchBadges } from '@/pages/profile/badge-toast';
  import { watchAccount } from './account.svelte';
  import { watchExports } from '@/lib/take/exports.svelte';
  import { watchSwitches } from './switches.svelte';
  import { go, router } from './router.svelte';
  import { firstPage } from './start';
  import Shell from './Shell.svelte';

  let Page = $state.raw<Component<{ params: Record<string, string> }> | null>(null);
  let params = $state.raw<Record<string, string>>({});
  let chrome = $state<'full' | 'bare'>('bare');
  /** 頁面檔案下載失敗（斷線，或伺服器更新後舊檔案不在了） */ let failed = $state(false),
    tries = $state(0);

  /** 目前畫面上的路徑與頁面 */ let at = '',
    shownPage: unknown = null;

  // 設定、登入與加入房間的頁面用自己的外觀，壞掉的 skin 才關得掉
  const plain = $derived(bare(router.path));
  prefs.shown = () => (plain ? prefs.ui : skin.look);
  $effect.pre(() => {
    const ui = plain ? prefs.ui : skin.look;
    void JSON.stringify([ui.theme]);
    untrack(() => prefs.apply(ui));
  });
  $effect(() => {
    skin.style(router.path);
  });
  $effect(() => skin.loadFont());
  skin.watch();
  sound.watch();
  $effect(() => {
    void session.me?.profile.id;
    if (session.ready && !session.failed) untrack(() => void skin.load());
  });
  $effect.pre(() => {
    document.documentElement.dataset.page = router.path.split('/')[1] || 'songs';
  });
  /** 在任何頁面都能關掉 skin，就算它把整頁都遮住。 */
  function escape(e: KeyboardEvent) {
    if (
      e.key !== 'F9' ||
      !e.ctrlKey ||
      e.altKey ||
      e.shiftKey ||
      e.repeat ||
      (!skin.off && !skin.current)
    )
      return;
    e.preventDefault();
    skin.toggle();
    toast(
      t(skin.off ? 'skin.off_tab' : 'skin.on_tab'),
      'info',
      skin.off ? { label: t('skin.open'), run: () => go('/settings/skins') } : undefined,
    );
  }
  $effect.pre(() => {
    document.documentElement.lang = words.id;
    document.querySelector('link[rel="manifest"]')?.setAttribute('href', manifest(words.id));
  });
  const boot = () =>
    session.load().then(() => {
      if (session.failed) return;
      if (session.info && !session.info.setup_done && router.path !== '/setup') go('/setup', true);
      else firstPage();
      if (import.meta.env.MODE !== 'mock') room.start();
    });
  boot();
  $effect(watchBadges);
  watchAccount();
  watchSwitches();
  watchExports(
    () => router.path.startsWith('/stage') && !!room.current && !!room.transport?.playing,
  );

  $effect(() => {
    const m = router.match,
      to = router.path;
    void tries;
    let live = true;
    failed = false;
    if (!m) {
      Page = null;
      chrome = 'full';
      return;
    }
    m.route
      .load()
      .then((mod) => {
        if (!live) return;
        const swap = async () => {
            if (!live) return;
            Page = mod.default as never;
            params = m.params;
            chrome = m.route.chrome;
            await tick();
            router.settle();
          },
          from = at;
        at = to;
        // 同一頁只換內容，或已經有自己的轉場（帶著封面進舞台）時，不再疊一層。
        if (!from || shownPage === mod.default || document.querySelector('.carry')) void swap();
        else turn(from, to, swap);
        shownPage = mod.default;
      })
      .catch((e: unknown) => {
        if (!live) return;
        console.error('[app] page', e);
        Page = null;
        chrome = 'full';
        failed = true;
      });
    return () => {
      live = false;
    };
  });
  /** 瀏覽器會記住失敗的模組，同一頁再試一次可能仍然失敗，第二次改為重新載入整頁。 */
  const again = () => {
    if (tries++) location.reload();
  };
</script>

<svelte:window onkeydowncapture={escape} />

{#if session.failed}
  <Empty title={t('common.cannot_connect')} hint={t('common.cannot_connect_hint')}>
    <Button onclick={boot}>{t('common.retry')}</Button>
  </Empty>
  <div class="why"><ConnectionCheck auto /></div>
{:else if session.ready}
  <Shell bare={chrome === 'bare'}>
    {#if failed}<Empty title={t('common.page_failed')} hint={t('common.page_failed_hint')}>
        <Button variant="primary" onclick={again}>{t('common.retry')}</Button>
      </Empty>{:else if Page}<Page {params} />{:else if !router.match}<Empty
        title={t('common.not_found')}
      >
        <Button href="/">{t('common.go_songs')}</Button>
      </Empty>{/if}
  </Shell>
{/if}
<ConfirmAdd />
{#if session.ready && chrome === 'full'}<OrderedPanel />{/if}
{#if session.ready}<LyricPicker /><WhichSong /><WhereSound />{/if}
<Toasts />

<style>
  .why {
    display: grid;
    justify-content: center;
    padding: 0 var(--gut) 40px;
  }
</style>
