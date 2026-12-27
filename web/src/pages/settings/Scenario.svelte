<script lang="ts">
  import type { Features, StartPage } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import Button from '@/lib/ui/Button.svelte';
  import { ICON } from '@/lib/scene/scene';
  import { FEATURES, flipped } from './features';
  import Pick from './Pick.svelte';
  import Row from './Row.svelte';
  import { label } from './sections';
  import { store } from './store.svelte';
  import Switch from './Switch.svelte';
  import TextRow from './TextRow.svelte';

  const s = $derived(store.s!),
    Icon = $derived(ICON[s.scenario]);
</script>

<Row id="scenario">
  <span class="now"><Icon size={20} />{t(`scene.name.${s.scenario}`)}</span><Button href="/scene">
    {t('scene.change_it')}
  </Button>
</Row>
<Row id="start">
  <Pick
    label={label('start')}
    value={s.start}
    options={(['songs', 'stage', 'room'] as StartPage[]).map((v) => ({
      value: v,
      label: t(`scene.start.${v}`),
    }))}
    onchange={(start) => store.save({ start })}
  />
</Row>
<TextRow
  id="host_name"
  value={s.party.host_name}
  placeholder={t('settings.scenario.host_ph')}
  check={(v) => (v.length > 40 ? t('settings.scenario.host_long') : null)}
  onsave={(v) => store.save({ party: { host_name: v } })}
/>

<h3>{t('settings.scenario.features')}</h3>
{#each FEATURES as f (f)}<Switch
    id={`f_${f}`}
    checked={s.features[f] !== flipped(f)}
    onchange={(v) => store.save({ features: { [f]: v !== flipped(f) } as Partial<Features> })}
  />{/each}

<style>
  .now {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    font-weight: 700;
  }
</style>
