<!-- 待唱清單整頁顯示，手機的分頁用。電腦在播放列開啟同一份清單。 -->
<script lang="ts">
  import { onMount } from 'svelte';
  import Queue from '@/app/Queue.svelte';
  import { go, router } from '@/app/router.svelte';
  import { t } from '@/lib/i18n';
  import { room } from '@/lib/state/room.svelte';
  import Empty from '@/lib/ui/Empty.svelte';
  import Refused from '../room/Refused.svelte';
  /** 從點歌面板的「選演唱者」過來時，直接打開那一首。 */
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
  /* 手機的分頁列與播放列在下面 */
  @media (max-width: 759px) {
    .page {
      --dock: calc(68px + env(safe-area-inset-bottom));
    }
    .page:has(~ :global(aside.bar)) {
      --dock: calc(136px + var(--job-h, 0px) + env(safe-area-inset-bottom));
    }
  }
</style>
