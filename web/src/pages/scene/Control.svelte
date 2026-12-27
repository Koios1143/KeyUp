<script lang="ts">
  import type { AudioEngine, HttpsMode, MonitorMode, SceneSettings, StartPage } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { flag, isFlag, word, type Item, type Side } from '@/lib/scene/scene';
  import Stepper from '@/lib/ui/Stepper.svelte';
  import Pick from '../settings/Pick.svelte';
  /** Change one of them before switching. */
  let {
    item,
    value,
    onchange,
  }: { item: Item; value: Side; onchange: (p: Partial<SceneSettings>) => void } = $props();
  const s = $derived(value.settings),
    label = $derived(t(`scene.item.${item}`));
</script>

{#if item === 'play'}<Pick
    {label}
    value={value.native ? 'native' : 'browser'}
    options={(['native', 'browser'] as AudioEngine[]).map((v) => ({
      value: v,
      label: word('play', { ...value, native: v === 'native' }),
    }))}
    onchange={(engine) => onchange({ engine })}
  />
{:else if item === 'start'}<Pick
    {label}
    value={s.start}
    options={(['songs', 'stage', 'room'] as StartPage[]).map((v) => ({
      value: v,
      label: t(`scene.start.${v}`),
    }))}
    onchange={(start) => onchange({ start })}
  />
{:else if item === 'monitor'}<Pick
    {label}
    value={s.monitor}
    options={(['software', 'hardware', 'off'] as MonitorMode[]).map((v) => ({
      value: v,
      label: t(`scene.monitor.${v}`),
    }))}
    onchange={(monitor) => onchange({ monitor })}
  />
{:else if item === 'https'}<Pick
    {label}
    value={s.https}
    options={[...new Set<HttpsMode>(['self_signed', 'off', s.https])].map((v) => ({
      value: v,
      label: t(`scene.https.${v}`),
    }))}
    onchange={(https) => onchange({ https })}
  />
{:else if item === 'max_per_person'}<Stepper
    {label}
    value={s.max_per_person ?? 0}
    min={0}
    max={20}
    format={(v) => (v ? t('settings.party.songs', { n: v }) : t('settings.party.unlimited'))}
    onchange={(v) => onchange({ max_per_person: v || null })}
  />
{:else if item === 'show_result_ms'}<Stepper
    {label}
    value={s.show_result_ms / 1000}
    min={0}
    max={60}
    format={(v) => (v ? t('settings.party.seconds', { n: v }) : t('settings.party.skip_result'))}
    onchange={(v) => onchange({ show_result_ms: v * 1000 })}
  />
{:else if isFlag(item)}<Pick
    {label}
    value={s[item] ? 'on' : 'off'}
    options={(['on', 'off'] as const).map((v) => ({ value: v, label: flag(item, v === 'on') }))}
    onchange={(v) => onchange({ [item]: v === 'on' })}
  />{/if}
