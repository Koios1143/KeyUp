<!-- 直接寫在深色底上的難度數字。簡易模式的歌沒有難度，寫「簡易」；其他沒有難度的不顯示。 -->
<script lang="ts">
  import type { Song } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { difficulty, levelText } from './level';
  let { song: s }: { song: Song } = $props();
  const diff = $derived(difficulty(s));
</script>

{#if diff}<span class="sr">{t('songs.difficulty')} </span><b
    class="num"
    title={t('songs.difficulty')}
    style:color="rgb({levelText(s.difficulty!).join(' ')})"
  >
    {diff.text}
  </b>{:else if s.mode === 'simple'}<b class="plain" title={t('import.simple_hint')}>
    {t('import.simple_tag')}
  </b>{/if}

<style>
  b {
    font-weight: 900;
    line-height: 1;
    letter-spacing: -0.01em;
  }
  .plain {
    font-size: 0.8em;
    letter-spacing: 0;
    white-space: nowrap;
  }
</style>
