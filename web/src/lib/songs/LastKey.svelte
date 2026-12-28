<!--
  The key you used last time you sang this song: one click applies it, another returns to the
  original key. Hidden if never sung.
-->
<script lang="ts">
  import { t } from '@/lib/i18n';
  import Button from '@/lib/ui/Button.svelte';
  import { keyText } from '@/lib/ui/format';
  let {
    last,
    key = $bindable(),
    max = 6,
  }: {
    last: number | undefined;
    key: number;
    /** How far the key can be shifted here */
    max?: number;
  } = $props();
</script>

{#if last !== undefined}<Button
    disabled={Math.abs(last) > max}
    pressed={key === last}
    onclick={() => (key = key === last ? 0 : last)}
  >
    <span class="num">{t('songs.key_last', { key: keyText(last) })}</span>
  </Button>{/if}
