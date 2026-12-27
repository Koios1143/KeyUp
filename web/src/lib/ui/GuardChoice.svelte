<script lang="ts">
  import { t } from '@/lib/i18n';
  import Segmented from './Segmented.svelte';
  /** 防嘯叫的選擇，遙控與音訊設定共用。null 為自動。 */
  type V = 'auto' | 'on' | 'off';
  let {
    value,
    readonly = false,
    onchange,
  }: {
    value: boolean | null;
    readonly?: boolean;
    onchange: (on: boolean | null) => void;
  } = $props();
  const v = $derived<V>(value === null ? 'auto' : value ? 'on' : 'off');
</script>

{#if readonly}<b>{t(`remote.guard.${v}`)}</b>
{:else}<Segmented
    label={t('remote.guard.title')}
    options={(['auto', 'on', 'off'] as const).map((x) => ({
      value: x,
      label: t(`remote.guard.${x}`),
    }))}
    bind:value={() => v, (x) => onchange(x === 'auto' ? null : x === 'on')}
  />{/if}
