<!-- 自己上次唱這首歌的 Key，按一下就套用。沒唱過時不顯示。 -->
<script lang="ts">
  import { t } from '@/lib/i18n';
  import Button from '@/lib/ui/Button.svelte';
  import { keyText } from '@/lib/ui/format';
  let { last, key = $bindable(), max = 6 }: { last: number | undefined; key: number; /** 這裡最多能調多少 */ max?: number } = $props();
</script>

{#if last !== undefined}{const text = $derived(t('songs.key_last', { key: keyText(last) }))}{#if last === key || Math.abs(last) > max}<span class="dim num">{text}</span>{:else}<Button variant="ghost" onclick={() => (key = last)}><span class="num">{text}</span></Button>{/if}{/if}

<style>.dim { font-size: var(--t-sm); white-space: nowrap; }</style>
