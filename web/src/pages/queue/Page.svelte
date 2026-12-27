<!--
  The queue as a full page, used by the phone tab. On a computer the playback bar opens the same
  list.
-->
<script lang="ts">
  import { onMount } from 'svelte';
  import Queue from '@/app/Queue.svelte';
  import { go, router } from '@/app/router.svelte';
  import { t } from '@/lib/i18n';
  import { room } from '@/lib/state/room.svelte';
  import Empty from '@/lib/ui/Empty.svelte';
  import Refused from '../room/Refused.svelte';
  /** When coming from "choose singers" in the request panel, open that song directly. */
  const item = router.query.get('item'),
    n = $derived(room.queue.length),
    max = $derived(room.room?.party?.max_queue ?? null);
  onMount(() => {
    if (item) go('/queue', true);
  });
</script>

<svelte:head><title>{t('common.queue')}</title></svelte:head>

<main class="page">
  {#if room.room}<header>
      <h1>{t('common.queue')}</h1>
      {#if n}<p class="num">
          {max === null ? t('common.songs_count', { n }) : t('order.count', { n, m: max })}
        </p>{/if}
    </header>
    <Queue count={false} {item} />{:else if room.refused}<Refused />{:else}<Empty
      title={t('common.loading')}
    />{/if}
</main>

<style>
  .page {
    max-width: 860px;
    --dock: calc(var(--bar-h) + 0px);
    --dock-out: var(--gut);
    --dock-bg: var(--bg);
    --dock-under: 0 64px var(--bg), 0 128px var(--bg);
  }
  header {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 16px;
    margin-bottom: 14px;
  }
  p {
    font-weight: 700;
  }
  /* On phones the tab bar and playback bar are at the bottom. */
  @media (max-width: 759px) {
    .page {
      --dock: calc(68px + env(safe-area-inset-bottom));
    }
    .page:has(~ :global(aside.bar)) {
      --dock: calc(136px + var(--job-h, 0px) + env(safe-area-inset-bottom));
    }
  }
</style>
