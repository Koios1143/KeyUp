<!-- 全曲或只唱副歌，附上實際會唱多久。沒有副歌資料的歌不顯示。 -->
<script lang="ts">
  import { hasChorus, playMs } from '@/app/queue/queue';
  import type { Song } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { clock } from '@/lib/ui/format';
  import Segmented from '@/lib/ui/Segmented.svelte';
  let { song, chorus = $bindable() }: { song: Song; chorus: boolean } = $props();
</script>

{#if hasChorus(song)}<span class="num"><Segmented label={t('songs.length.label')} bind:value={() => (chorus ? 'c' : 'f'), (v) => (chorus = v === 'c')} options={[{ value: 'f', label: `${t('songs.length.full')} ${clock(song.duration_ms)}` }, { value: 'c', label: `${t('songs.length.chorus')} ${clock(playMs({ song, rate: 1, chorus_only: true }))}` }]} /></span>{/if}
