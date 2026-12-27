<script lang="ts">
  import type { GuideVoice } from '@/lib/api/types';
  import { t } from '@/lib/i18n';
  import { room } from '@/lib/state/room.svelte';
  import Segmented from './Segmented.svelte';

  /** 男女分得開的對唱歌：原唱只播其中一人，另一個人的句子自己唱。 */
  let { disabled = false }: { disabled?: boolean } = $props();
  const stems = $derived(room.current?.song.stems),
    can = $derived(!!(stems?.instrumental && stems.male && stems.female)),
    now = $derived(room.transport?.guide_voice ?? 'all');
</script>

{#if can}
  <fieldset {disabled}>
    <legend>{t('stage.dock.voice')}</legend>
    <Segmented
      label={t('stage.dock.voice')}
      value={now as GuideVoice | 'all'}
      options={(['all', 'male', 'female'] as const).map((v) => ({
        value: v,
        label: t(`stage.dock.voices.${v}`),
      }))}
      onchange={(v) => room.send({ type: 'set_guide_voice', voice: v === 'all' ? null : v })}
    />
  </fieldset>
{/if}

<style>
  fieldset {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 6px 16px;
    min-width: 0;
    margin: 0;
    padding: 8px 0;
    border: 0;
  }
  fieldset:disabled {
    opacity: 0.45;
  }
  legend {
    float: left;
    padding: 0;
    font-weight: 700;
  }
</style>
