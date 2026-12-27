<!-- 待唱清單整頁顯示，手機的分頁用。電腦在播放列開啟同一份清單。 -->
<script lang="ts">
  import Queue from '@/app/Queue.svelte';
  import { t } from '@/lib/i18n';
  import { room } from '@/lib/state/room.svelte';
  import Empty from '@/lib/ui/Empty.svelte';
  import Refused from '../room/Refused.svelte';
</script>

<svelte:head><title>{t('common.queue')}</title></svelte:head>

<main class="page">
  {#if room.room}<h1>{t('common.queue')}</h1><Queue />{:else if room.refused}<Refused />{:else}<Empty title={t('common.loading')} />{/if}
</main>

<style>
  .page { max-width: 860px; } h1 { margin-bottom: 14px; }
</style>
