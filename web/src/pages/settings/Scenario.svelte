<script lang="ts">
  import type { Features, Scenario } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { session } from '@/lib/state/session.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Choice from './Choice.svelte';
  import { changes } from './patch';
  import PinSheet from './PinSheet.svelte';
  import { FEATURES, flipped, preset, presetItems } from './presets';
  import Row from './Row.svelte';
  import { label } from './sections';
  import { store } from './store.svelte';
  import Switch from './Switch.svelte';
  import TextRow from './TextRow.svelte';

  const s = $derived(store.s!), all: Scenario[] = ['console', 'personal', 'server'];
  let ask = $state(false), wanted = $state<Scenario>('personal');
  const custom = $derived(presetItems(s.scenario, s).filter((x) => x.on !== x.now));
  const names = (v: Scenario, on: boolean) => presetItems(v).filter((x) => x.on === on).map((x) => (x.id === 'fair_queue' ? t('settings.scenario.fair') : label(x.id))).join(t('common.sep.and'));
  function use(v: Scenario) {
    const p = preset(v); if (!changes(s, p).length) return; wanted = v;
    if (p.network!.lan && !s.network.lan && (!session.me?.profile.has_pin || session.me.pin_weak)) { ask = true; return; }
    store.save(p, { undo: t('settings.scenario.applied', { name: t(`settings.scenario.${v}.l`) }) });
  }
</script>

<Row id="scenario" stack>
  <Choice label={label('scenario')} value={s.scenario} options={all.map((v) => ({ value: v, label: t(`settings.scenario.${v}.l`), hint: t(`settings.scenario.${v}.h`) }))} onchange={use}>
    {#snippet extra(v)}<dl><dt>{t('settings.scenario.turns_on')}</dt><dd>{names(v, true)}</dd><dt>{t('settings.scenario.turns_off')}</dt><dd>{names(v, false)}</dd></dl>{/snippet}
  </Choice>
  {#if custom.length}<p class="diff"><span>{t('settings.scenario.changed', { n: custom.length, list: custom.map((x) => label(x.id)).join(t('common.sep.and')) })}</span><Button onclick={() => use(s.scenario)}>{t('settings.scenario.reapply')}</Button></p>{/if}
</Row>
<TextRow id="host_name" value={s.party.host_name} placeholder={t('settings.scenario.host_ph')} check={(v) => (v.length > 40 ? t('settings.scenario.host_long') : null)} onsave={(v) => store.save({ party: { host_name: v } })} />

<h3>{t('settings.scenario.features')}</h3>
{#each FEATURES as f (f)}<Switch id={`f_${f}`} checked={s.features[f] !== flipped(f)} onchange={(v) => store.save({ features: { [f]: v !== flipped(f) } as Partial<Features> })} />{/each}
<PinSheet bind:open={ask} title={t('settings.net.need_pin')} hint={t('settings.net.need_pin_hint')} ondone={() => use(wanted)} />

<style>
  dl { display: grid; grid-template-columns: auto minmax(0, 1fr); gap: 2px 12px; margin-top: 8px; font-size: var(--t-xs); } dt { color: var(--ink-2); } dd { color: var(--ink); } dd:last-child { color: var(--ink-2); }
  .diff { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 10px 24px; margin-top: 14px; font-size: var(--t-sm); color: var(--ink-2); } .diff span { flex: 1 1 280px; }
</style>
