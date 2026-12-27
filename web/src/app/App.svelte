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
  /** A page file failed to download (offline, or the old files are gone after a server update) */
  let failed = $state(false),
    tries = $state(0);

  /** The path and page currently on screen */
  let at = '',
    shownPage: unknown = null;

  // The settings, sign-in and join room pages use their own appearance, so a broken skin can still
  // be turned off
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
  /** A skin can be turned off on any page, even if it covers the whole page. */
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
        // Do not add another transition when only the content of the same page changes, or it
        // already has its own (entering the stage while carrying the cover).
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
  /**
   * The browser remembers a failed module, so retrying on the same page may still fail; the second
   * time, reload the whole page instead.
   */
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
