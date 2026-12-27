<!-- 自己上次唱這首歌的 Key，按一下就套用，再按一下回到原 Key。沒唱過時不顯示。 -->
<script lang="ts">
  import { t } from '@/lib/i18n';
  import Button from '@/lib/ui/Button.svelte';
  import { keyText } from '@/lib/ui/format';
  let {
    last,
    key = $bindable(),
    max = 6,
  }: { last: number | undefined; key: number; /** 這裡最多能調多少 */ max?: number } = $props();
</script>

{#if last !== undefined}<Button
    disabled={Math.abs(last) > max}
    pressed={key === last}
    onclick={() => (key = key === last ? 0 : last)}
  >
    <span class="num">{t('songs.key_last', { key: keyText(last) })}</span>
  </Button>{/if}
