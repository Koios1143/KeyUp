<script lang="ts">
  import { Plus, RefreshCw } from '@lucide/svelte';
  import { onMount } from 'svelte';
  import { api, type AudioEngine, type MicConfig, type MonitorMode, type Profile } from '@/lib/api';
  import {
    effectsBy,
    monitorFor,
    uses,
    wiringOf,
    wiringPatch,
    type EffectsBy,
    type Wiring,
  } from '@/lib/audio/wiring';
  import { t } from '@/lib/i18n';
  import { room } from '@/lib/state/room.svelte';
  import { session } from '@/lib/state/session.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import GuardChoice from '@/lib/ui/GuardChoice.svelte';
  import MicWiring from '@/lib/ui/MicWiring.svelte';
  import Segmented from '@/lib/ui/Segmented.svelte';
  import Slider from '@/lib/ui/Slider.svelte';
  import { DEFAULT_FX } from '@/lib/ui/voice-fx/fx';
  import Calibrate from './Calibrate.svelte';
  import Choice from './Choice.svelte';
  import { devices } from './devices.svelte';
  import Mic from './Mic.svelte';
  import MicAccess from './MicAccess.svelte';
  import { mirror } from './mirror';
  import Pick from './Pick.svelte';
  import Row from './Row.svelte';
  import { label } from './sections';
  import { store, type SettingsPatch } from './store.svelte';
  import Switch from './Switch.svelte';

  const a = $derived(store.s!.audio),
    native = $derived(
      a.engine === 'native' || (a.engine === 'auto' && !!session.info?.native_audio),
    );
  let people = $state.raw<Profile[]>([]),
    cal = $state(false);
  $effect(() => {
    devices.load(native);
  });
  onMount(() => {
    api.profiles().then(
      (p) => {
        people = p;
      },
      () => {},
    );
    const again = () => devices.load(native);
    navigator.mediaDevices?.addEventListener('devicechange', again);
    return () => navigator.mediaDevices?.removeEventListener('devicechange', again);
  });
  const outs = $derived([
    { value: '', label: t('settings.audio.device_default') },
    ...devices.outputs
      .filter((d) => d.id !== 'default')
      .map((d) => ({
        value: d.id,
        label: d.host
          ? `${d.name}${t('common.sep.open')}${d.host}${t('common.sep.close')}`
          : d.name,
      })),
    ...(a.output_device && !devices.outputs.some((d) => d.id === a.output_device)
      ? [{ value: a.output_device, label: `${label('output')}${t('settings.audio.missing')}` }]
      : []),
  ]);
  const rate = $derived(devices.outputs.find((d) => d.id === a.output_device)?.rates[0] ?? 48000),
    mode = (m: MonitorMode) => ({
      value: m,
      label: t(`settings.audio.monitor_${m}.l`),
      hint: t(`settings.audio.monitor_${m}.h`),
    });
  /**
   * The same setting as howling prevention on the remote page. In a local room the room state is
   * authoritative, so this also updates when someone else changes it.
   */
  const guard = $derived(
    (room.room?.is_local && room.room.feedback ? room.room.feedback.setting : a.feedback_guard) ??
      null,
  );
  /** After saving, sync to this device's browser engine. */
  const save = async (audio: SettingsPatch['audio'], undo?: string) => {
    await store.save({ audio }, { undo });
    if (!native && store.s) mirror($state.snapshot(store.s.audio) as typeof a);
  };
  const setMics = (mics: MicConfig[], undo?: string) => save({ mics }, undo);
  const wiring = $derived(wiringOf(a, store.s!.features)),
    use = $derived(uses(wiring));
  async function wire(w: Wiring) {
    if (w === wiring) return;
    await store.save(wiringPatch(w, store.s!, native), {
      undo: t('wiring.applied', { name: t(`wiring.${w}.l`) }),
    });
    if (!native && store.s) mirror($state.snapshot(store.s.audio) as typeof a);
  }
  function add() {
    const free =
      devices.inputs.find((d) => !a.mics.some((m) => m.device_id === d.id)) ??
      devices.inputs.find((d) => d.isDefault) ??
      devices.inputs[0];
    if (!free) return;
    setMics([
      ...$state.snapshot(a.mics),
      {
        id: `mic-${Math.random().toString(36).slice(2, 10)}`,
        device_id: free.id,
        channel: 0,
        label: t('settings.audio.mic_n', { n: a.mics.length + 1 }),
        gain_db: 0,
        fx: DEFAULT_FX,
        enabled: true,
        profile_id: null,
      },
    ]);
  }
  function remove(m: MicConfig) {
    setMics(
      a.mics.filter((x) => x.id !== m.id),
      t('settings.audio.removed', { name: m.label }),
    );
  }
</script>

<Row id="engine">
  <Segmented
    label={label('engine')}
    value={a.engine}
    options={(['auto', 'native', 'browser'] as AudioEngine[]).map((v) => ({
      value: v,
      label: t(`settings.audio.engine_${v}`),
    }))}
    onchange={(v) => save({ engine: v })}
  />
</Row>

<h3>{t('settings.audio.output_title')}</h3>
<Row id="output" note={devices.failed && native ? t('settings.audio.native_failed') : null}>
  <Pick
    label={label('output')}
    value={a.output_device ?? ''}
    options={outs}
    onchange={(v) => save({ output_device: v || null })}
  />
</Row>
<Row id="master">
  <div class="s">
    <Slider
      label={label('master')}
      hideLabel
      max={1}
      step={0.01}
      value={a.master}
      format={(v) => t('settings.look.percent', { n: Math.round(v * 100) })}
      onchange={(v) => save({ master: v })}
    />
  </div>
</Row>
{#if native}
  <Switch id="exclusive" checked={a.exclusive} onchange={(v) => save({ exclusive: v })} />
  <Row id="buffer">
    <Pick
      label={label('buffer')}
      value={String(a.buffer_frames ?? '')}
      options={[
        { value: '', label: t('settings.auto') },
        ...[64, 128, 256, 512, 1024].map((n) => ({
          value: String(n),
          label: t('settings.audio.frames', { n, ms: ((n / rate) * 1000).toFixed(1) }),
        })),
      ]}
      onchange={(v) => save({ buffer_frames: v ? Number(v) : null })}
    />
  </Row>
{/if}

<h3>{t('settings.audio.mic_title')}</h3>
<Row id="wiring" stack>
  <MicWiring value={wiring} onchange={wire} />{#if use.amp}<p class="dim small tip">
      {t('wiring.level')}{#if wiring === 'room'}{t('wiring.room_tips')}{/if}
    </p>{/if}
</Row>
{#if use.effects}<Row id="wiring_fx">
    <Segmented
      label={label('wiring_fx')}
      value={effectsBy(a.monitor)}
      options={(['amp', 'keyup'] as EffectsBy[]).map((v) => ({
        value: v,
        label: t(`wiring.effects.${v}`),
      }))}
      onchange={(v) => save({ monitor: monitorFor(v) })}
    />
  </Row>{/if}
{#if use.mic}
  <Row id="mics" stack>
    {#if wiring === 'room'}<p class="small">{t('wiring.phone')}</p>{/if}
    {#if !native}<p class="dim small">{t('settings.audio.here')}</p>{/if}
    <MicAccess />
    {#each a.mics as m, i (m.id)}<Mic
        mic={m}
        {people}
        monitor={a.monitor}
        first={i === 0}
        onsave={(p) =>
          setMics($state.snapshot(a.mics).map((x) => (x.id === m.id ? { ...x, ...p } : x)))}
        onremove={() => remove(m)}
      />{:else}<p class="none dim">{t('settings.audio.empty')}</p>{/each}
    <div class="act">
      <Button disabled={!devices.inputs.length} onclick={add}>
        <Plus size={20} />{t('settings.audio.add')}
      </Button><Button variant="ghost" onclick={() => devices.load(native)}>
        <RefreshCw size={18} />{t('settings.audio.refresh')}
      </Button>
    </div>
  </Row>
  <Switch id="bleed" checked={a.cancel_bleed} onchange={(v) => save({ cancel_bleed: v })} />
  {#if use.monitor}<Row id="guard">
      <GuardChoice value={guard} onchange={(on) => save({ feedback_guard: on })} />
    </Row>
    <Row
      id="monitor"
      stack
      note={a.monitor === 'software' && (a.round_trip_ms ?? 0) > 25
        ? t('settings.audio.monitor_slow', { ms: Math.round(a.round_trip_ms!) })
        : null}
    >
      <Choice
        label={label('monitor')}
        value={a.monitor}
        options={[mode('hardware'), mode('software'), mode('off')]}
        onchange={(v) => save({ monitor: v })}
      />
    </Row>{:else}<p class="dim small">{t('wiring.no_monitor')}</p>{/if}
{/if}

<h3>{t('settings.audio.latency_title')}</h3>
{#if use.mic}<Row id="latency">
    <span class="num">
      {a.round_trip_ms == null
        ? t('settings.audio.cal_none')
        : t('settings.audio.cal_now', { ms: Math.round(a.round_trip_ms) })}
    </span>{#if a.round_trip_ms != null}<Button
        variant="ghost"
        onclick={() => save({ round_trip_ms: null }, t('settings.audio.cal_cleared'))}
      >
        {t('settings.audio.cal_reset')}
      </Button>{/if}<Button onclick={() => (cal = true)}>{t('settings.audio.cal_start')}</Button>
  </Row>{/if}
<Row id="sound_delay" note={use.mic ? null : t('wiring.cal.none')}>
  <div class="s">
    <Slider
      label={label('sound_delay')}
      hideLabel
      max={500}
      step={5}
      value={a.round_trip_ms ?? 0}
      format={(v) => (a.round_trip_ms == null && !v ? t('settings.auto') : `${Math.round(v)} ms`)}
      onchange={(v) => save({ round_trip_ms: v || null })}
    />
  </div>
</Row>
<Row id="screen_delay">
  <div class="s">
    <Slider
      label={label('screen_delay')}
      hideLabel
      max={400}
      step={10}
      value={a.screen_delay_ms}
      format={(v) => `${v} ms`}
      onchange={(v) => save({ screen_delay_ms: v })}
    />
  </div>
</Row>
<Row id="video_offset">
  <div class="s">
    <Slider
      label={label('video_offset')}
      hideLabel
      min={-500}
      max={500}
      step={10}
      value={a.video_offset_ms}
      format={(v) => `${v > 0 ? '+' : ''}${v} ms`}
      onchange={(v) => save({ video_offset_ms: v })}
    />
  </div>
</Row>
<Calibrate
  bind:open={cal}
  {native}
  {wiring}
  ondone={(ms) => {
    if (native) store.load();
    else save({ round_trip_ms: ms });
  }}
/>

<style>
  .tip {
    margin-top: 10px;
    max-width: 60ch;
  }
  .s {
    width: min(calc(320px * var(--scale)), calc(100vw - 32px));
  }
  .s :global(output) {
    grid-column: 2;
  }
  .small {
    font-size: var(--t-xs);
    margin-bottom: 10px;
  }
  .none {
    padding: 10px 0;
  }
  .act {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
    margin-top: 14px;
  }
</style>
