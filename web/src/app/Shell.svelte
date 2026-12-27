<script lang="ts">
  import {
    Download,
    ListMusic,
    ListVideo,
    MicVocal,
    Music2,
    Settings,
    SlidersHorizontal,
    User,
    Users,
  } from '@lucide/svelte';
  import type { Snippet } from 'svelte';
  import { scrollY } from 'svelte/reactivity/window';
  import { t } from '@/lib/i18n';
  import { motion } from '@/lib/ui/motion';
  import { room } from '@/lib/state/room.svelte';
  import { session, single } from '@/lib/state/session.svelte';
  import { desktop, updates } from '@/lib/state/updates.svelte';
  import Avatar from '@/lib/ui/Avatar.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Logo from '@/lib/ui/Logo.svelte';
  import { canKeep } from '@/pages/import/allowed';
  import { reviews } from '@/pages/import/reviews.svelte';
  import { exports } from '@/lib/take/exports.svelte';
  import Current from '@/lib/scene/Current.svelte';
  import ExportRow from './ExportRow.svelte';
  import NowBar from './NowBar.svelte';
  import UpdateSheet from './UpdateSheet.svelte';
  import { go, router } from './router.svelte';
  import { quiet } from '@/lib/state/where.svelte';
  import { away } from './away.svelte';
  import { stageBack } from './stage-back.svelte';

  let { bare = false, children }: { bare?: boolean; children: Snippet } = $props();
  /** Imports waiting for this person to review. */
  const ask = $derived(reviews.mine.length);
  $effect(() => reviews.watch({ path: () => router.path, go }));
  $effect(() => updates.watch(() => router.path));
  $effect(() => quiet.watch());
  $effect(() => away.watch(() => router.path));
  $effect(() => stageBack.watch({ path: () => router.path, go }));
  type Link = {
    href: string;
    label: string;
    icon: typeof Music2;
    on: boolean;
    n?: number;
    /** How n is read aloud; by default, imports to confirm */
    say?: string;
    /** A new version is available */
    dot?: boolean;
  };
  /** Single-room mode only has inviting people to join, not called a room. */
  const roomName = $derived(t(single() ? 'room.nav_single' : 'common.room'));
  const links = $derived<Link[]>([
    {
      href: '/',
      label: t('order.title'),
      icon: Music2,
      on: router.path === '/' || router.path.startsWith('/songs'),
    },
    {
      href: '/playlists',
      label: t('playlists.title'),
      icon: ListVideo,
      on: router.path.startsWith('/playlists'),
    },
    ...(canKeep()
      ? [
          {
            href: '/import',
            label: t('common.import'),
            icon: Download,
            on: router.path.startsWith('/import'),
            n: ask,
          },
        ]
      : []),
    // The remote is needed only while a song is playing or queued.
    ...(room.current || room.queue.length || router.path === '/remote'
      ? [
          {
            href: '/remote',
            label: t('common.remote'),
            icon: SlidersHorizontal,
            on: router.path === '/remote',
          },
        ]
      : []),
    { href: '/room', label: roomName, icon: Users, on: router.path.startsWith('/room') },
    ...(session.isOwner || !session.me
      ? [
          {
            href: '/settings',
            label: t('common.settings'),
            icon: Settings,
            on: router.path.startsWith('/settings'),
            dot: !!updates.waiting,
          },
        ]
      : []),
  ]);
  /**
   * Phones show only what is used often while singing; playlists are reached from the songs page.
   */
  const tabs = $derived<Link[]>([
    {
      href: '/',
      label: t('order.title'),
      icon: Music2,
      on:
        router.path === '/' ||
        ['/songs', '/import', '/playlists'].some((p) => router.path.startsWith(p)),
      n: ask,
    },
    {
      href: '/queue',
      label: t('common.queue'),
      icon: ListMusic,
      on: router.path === '/queue',
      n: room.queue.length,
      say: t('queue.open_n', { n: room.queue.length }),
    },
    {
      href: '/remote',
      label: t('common.remote'),
      icon: SlidersHorizontal,
      on: router.path === '/remote',
    },
    { href: '/room', label: roomName, icon: Users, on: router.path.startsWith('/room') },
    {
      href: session.me ? '/me' : '/login',
      label: t('common.me'),
      icon: User,
      on: ['/me', '/login', '/settings'].some((p) => router.path.startsWith(p)),
    },
  ]);
</script>

{#snippet count(n?: number, say?: string)}{#if n}<i class="num" aria-hidden="true">
      {n > 99 ? '99+' : n}
    </i><span class="sr">{say ?? t('import.review.count', { n })}</span>{/if}{/snippet}
{#if bare}
  {@render children()}
{:else}
  <header data-skin="nav" class={{ over: (scrollY.current ?? 0) > 8 }}>
    <nav aria-label={t('common.nav')}>
      <span class="logo"><Logo size={22} /></span>
      {#each links as l (l.href)}<a href={l.href} aria-current={l.on ? 'page' : undefined}>
          <span>
            {l.label}{@render count(l.n)}{#if l.dot}<i class="dot" aria-hidden="true"></i><span
                class="sr"
              >
                {t('settings.update.found', { v: updates.waiting ?? '' })}
              </span>{/if}
          </span>
        </a>{/each}
    </nav>
    <div class="right">
      {#if !room.online && import.meta.env.MODE !== 'mock'}<span class="dim" role="status">
          {room.refused ? room.why : t('common.offline')}
        </span>{/if}
      <Current />
      <Button href="/stage" variant="soft"><MicVocal size={20} />{t('common.open_stage')}</Button>
      {#if session.me}<a class="who" href="/me">
          <Avatar profile={session.me.profile} size={36} /><span class="cut">
            {session.me.profile.name}
          </span>
        </a>
      {:else}<Button href="/login" variant="ghost">{t('common.sign_in')}</Button>{/if}
    </div>
  </header>
  {@render children()}
  {#if router.path !== '/remote'}<NowBar />{/if}
  {#if exports.items.length || away.playing}<ExportRow />{/if}
  <nav class="tabs" data-skin="tabs" aria-label={t('common.nav')}>
    {#each tabs as l (l.href)}<a
        href={l.href}
        aria-current={l.on ? 'page' : undefined}
        onclick={() => {
          if (router.path === l.href)
            scrollTo({ top: 0, behavior: motion() === 'off' ? 'auto' : 'smooth' });
        }}
      >
        <l.icon size={24} /><span>{l.label}{@render count(l.n, l.say)}</span>
      </a>{/each}
  </nav>
{/if}
{#if desktop?.update && desktop.window === 'main'}<UpdateSheet />{/if}

<style>
  /* The navigation bar slides up and the player bar down when entering and leaving the stage */
  header,
  .tabs {
    transition:
      translate 0.5s var(--ease),
      opacity 0.3s;
  }
  header {
    view-transition-name: site-nav;
    animation: drop 0.5s var(--ease);
  }
  .tabs {
    view-transition-name: site-tabs;
  }
  @keyframes drop {
    from {
      translate: 0 -100%;
    }
  }
  :global(.no-chrome) header {
    translate: 0 -100%;
    opacity: 0;
  }
  :global(.no-chrome) .tabs {
    translate: 0 100%;
  }
  header {
    position: fixed;
    z-index: 20;
    inset: 0 0 auto;
    height: var(--nav-h);
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 24px;
    padding: 0 var(--gut);
    background: linear-gradient(rgb(6 6 7 / 0.82), transparent);
  }
  /* Add the glass only when content scrolls under the navigation bar, so text does not pile up. */
  header::before {
    content: '';
    position: absolute;
    z-index: -1;
    inset: 0;
    background: rgb(9 9 11 / max(var(--glass-alpha), 0.72));
    -webkit-backdrop-filter: blur(var(--glass-blur));
    backdrop-filter: blur(var(--glass-blur));
    border-bottom: 1px solid rgb(255 255 255 / 0.08);
    opacity: 0;
    transition: opacity 0.18s;
  }
  header.over::before {
    opacity: 1;
  }
  header nav {
    display: flex;
    margin-left: -14px;
  }
  header nav a {
    display: grid;
    place-items: center;
    min-height: 44px;
    padding: 0 14px;
    font-weight: 700;
    color: var(--ink-2);
    background: linear-gradient(var(--accent), var(--accent)) center calc(100% - 4px) / 0 2px
      no-repeat;
    transition: color 0.18s;
  }
  header nav a:hover {
    color: var(--ink);
  }
  header nav a[aria-current] {
    color: var(--ink);
    background-size: calc(100% - 28px) 2px;
  }
  i {
    display: inline-grid;
    place-items: center;
    min-width: 20px;
    height: 20px;
    margin-left: 7px;
    padding: 0 6px;
    border-radius: 10px;
    background: var(--fill-3);
    color: var(--ink);
    font-size: 13px;
    font-style: normal;
    font-weight: 700;
    line-height: 1;
    vertical-align: 2px;
  }
  i.dot {
    min-width: 8px;
    width: 8px;
    height: 8px;
    padding: 0;
    background: var(--accent);
    vertical-align: 6px;
  }
  .right {
    display: flex;
    align-items: center;
    gap: 16px;
  }
  .who {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 44px;
    font-weight: 700;
    max-width: 200px;
  }
  /* Show only icons when the navigation bar is not wide enough; names are still read aloud. */
  @media (min-width: 760px) and (max-width: 1119px) {
    .right :global(.nm) {
      display: none;
    }
  }
  @media (min-width: 760px) and (max-width: 959px) {
    .who span {
      display: none;
    }
  }
  .logo {
    display: none;
  }
  @media (min-width: 1024px) {
    .logo {
      display: grid;
      place-items: center;
      margin: 0 14px;
    }
  }
  .tabs {
    display: none;
  }
  @media (max-width: 759px) {
    header {
      display: none;
    }
    .tabs {
      position: fixed;
      z-index: 21;
      inset: auto 0 0;
      display: grid;
      grid-template-columns: repeat(5, 1fr);
      padding: 6px 8px calc(6px + env(safe-area-inset-bottom));
      background: #0b0b0d;
    }
    .tabs a {
      white-space: nowrap;
      display: grid;
      justify-items: center;
      gap: 2px;
      font-size: 14px;
      color: var(--ink-3);
      padding: 4px;
    }
    .tabs a {
      position: relative;
    }
    .tabs i {
      position: absolute;
      top: 0;
      left: calc(50% + 8px);
      margin: 0;
    }
    .tabs a[aria-current] {
      color: var(--ink);
      font-weight: 700;
    }
  }
</style>
