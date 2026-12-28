<script lang="ts">
  import { t } from '@/lib/i18n';
  import Segmented from '@/lib/ui/Segmented.svelte';
  import Slider from '@/lib/ui/Slider.svelte';
  import Stepper from '@/lib/ui/Stepper.svelte';
  import Permissions from './Permissions.svelte';
  import QueueOrder from './QueueOrder.svelte';
  import Row from './Row.svelte';
  import { label } from './sections';
  import { store } from './store.svelte';
  import Switch from './Switch.svelte';
  const p = $derived(store.s!.party);
</script>

<Row id="fair_queue" stack>
  <QueueOrder fair={p.fair_queue} onchange={(v) => store.save({ party: { fair_queue: v } })} />
</Row>
<Switch
  id="autoplay"
  checked={p.autoplay}
  onchange={(v) => store.save({ party: { autoplay: v } })}
/>
<Row id="countdown">
  <Stepper
    label={label('countdown')}
    value={p.start_countdown_s}
    min={0}
    max={15}
    format={(v) => (v ? t('settings.party.seconds', { n: v }) : t('settings.party.press_start'))}
    onchange={(v) => store.save({ party: { start_countdown_s: v } })}
  />
</Row>
<Row id="max_queue">
  <Stepper
    label={label('max_queue')}
    value={p.max_queue ?? 0}
    min={0}
    max={100}
    format={(v) => (v ? t('settings.party.songs', { n: v }) : t('settings.party.unlimited'))}
    onchange={(v) => store.save({ party: { max_queue: v || null } })}
  />
</Row>
<Row id="max_per_person">
  <Stepper
    label={label('max_per_person')}
    value={p.max_per_person ?? 0}
    min={0}
    max={20}
    format={(v) => (v ? t('settings.party.songs', { n: v }) : t('settings.party.unlimited'))}
    onchange={(v) => store.save({ party: { max_per_person: v || null } })}
  />
</Row>
<Row id="max_list_songs">
  <Stepper
    label={label('max_list_songs')}
    value={p.max_list_songs ?? 0}
    min={0}
    max={50}
    format={(v) => (v ? t('settings.party.songs', { n: v }) : t('settings.party.unlimited'))}
    onchange={(v) => store.save({ party: { max_list_songs: v || null } })}
  />
</Row>
<Row id="max_song_minutes">
  <Stepper
    label={label('max_song_minutes')}
    value={p.max_song_minutes}
    min={5}
    max={30}
    format={(v) => t('settings.party.minutes', { n: v })}
    onchange={(v) => store.save({ party: { max_song_minutes: v } })}
  />
</Row>
<Switch
  id="keep_requests"
  checked={p.keep_requests}
  onchange={(v) => store.save({ party: { keep_requests: v } })}
/>
<Switch
  id="allow_duplicates"
  checked={p.allow_duplicates}
  onchange={(v) => store.save({ party: { allow_duplicates: v } })}
/>
<Row id="show_result">
  <div class="s">
    <Slider
      label={label('show_result')}
      hideLabel
      max={60}
      step={1}
      value={p.show_result_ms / 1000}
      format={(v) => (v ? t('settings.party.seconds', { n: v }) : t('settings.party.skip_result'))}
      onchange={(v) => store.save({ party: { show_result_ms: v * 1000 } })}
    />
  </div>
</Row>
<Row id="stage_tuning">
  <Segmented
    label={label('stage_tuning')}
    value={p.stage_tuning}
    options={(['person', 'stage'] as const).map((v) => ({
      value: v,
      label: t(`settings.party.tuning.${v}`),
    }))}
    onchange={(v) => store.save({ party: { stage_tuning: v } })}
  />
  <p class="dim tun">{t(`settings.party.tuning_h.${p.stage_tuning}`)}</p>
</Row>
<Row id="reactions">
  <Segmented
    label={label('reactions')}
    value={p.reactions}
    options={(['off', 'float', 'full'] as const).map((v) => ({
      value: v,
      label: t(`settings.party.reactions.${v}`),
    }))}
    onchange={(v) => store.save({ party: { reactions: v } })}
  />
</Row>

<h3>{t('settings.party.who')}</h3>
<Permissions party={p} onchange={(rule, level) => store.save({ party: { [rule]: level } })} />

<style>
  .s {
    width: min(calc(320px * var(--scale)), calc(100vw - 32px));
  }
  .s :global(output) {
    grid-column: 2;
  }
</style>
