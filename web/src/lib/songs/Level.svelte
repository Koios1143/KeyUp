<!-- 直接寫在深色底上的難度數字。沒有難度時不顯示。 -->
<script lang="ts">
  import type { Song } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { difficulty, levelText } from './level';
  let { song: s }: { song: Song } = $props();
  const diff = $derived(difficulty(s));
</script>

{#if diff}<span class="sr">{t('songs.difficulty')} </span><b class="num" title={t('songs.difficulty')} style:color="rgb({levelText(s.difficulty!).join(' ')})">{diff.text}</b>{/if}

<style>b { font-weight: 900; line-height: 1; letter-spacing: -.01em; }</style>
