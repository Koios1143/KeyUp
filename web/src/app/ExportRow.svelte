<script lang="ts">
  import { t } from '@/lib/i18n';
  import { exports } from '@/lib/take/exports.svelte';
  import AwayLine from './AwayLine.svelte';
  import { away } from './away.svelte';
  import JobLine from '@/pages/result/export/JobLine.svelte';
  /**
   * The song the host's room is still playing, and progress after leaving the export screen. Pinned
   * to the bottom; the player bar and page content move up by its height (--job-h).
   */
  const shown = $derived.by(() => {
      const { items } = exports,
        list = items.filter((x) => x.state !== 'wait');
      return (list.length ? list : items.slice(0, 1)).slice(-3);
    }),
    more = $derived(exports.items.filter((x) => x.state === 'wait' && !shown.includes(x)).length);
  let h = $state(0);
  $effect(() => {
    const s = document.documentElement.style;
    s.setProperty('--job-h', `${h}px`);
    return () => s.removeProperty('--job-h');
  });
</script>

<aside
  aria-label={t(exports.items.length ? 'take.exports' : 'common.now_playing')}
  bind:offsetHeight={h}
>
  {#if away.playing}<AwayLine />{/if}{#each shown as x, i (x.id)}<JobLine
      item={x}
      more={i === shown.length - 1 ? more : 0}
    />{/each}
</aside>

<style>
  aside {
    view-transition-name: export-row;
    position: fixed;
    z-index: 20;
    inset: auto 0 0;
    padding: 0 var(--gut);
    background: #0b0b0d;
    border-top: 1px solid var(--line);
    transition: translate 0.5s var(--ease);
  }
  :global(.no-chrome) aside {
    translate: 0 100%;
  }
  @media (max-width: 759px) {
    aside {
      inset: auto 0 calc(60px + env(safe-area-inset-bottom));
      padding: 0 6px 0 16px;
    }
  }
</style>
