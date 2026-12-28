<script lang="ts">
  import { t } from '@/lib/i18n';
  import Segmented from './Segmented.svelte';
  /** The howling suppression choice, shared by the remote and audio settings. null is automatic. */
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
