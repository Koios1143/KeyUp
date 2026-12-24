<script lang="ts">
  import { Plus, Trash2 } from '@lucide/svelte';
  import { t } from '@/lib/i18n';
  import { room } from '@/lib/state/room.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import Sheet from '@/lib/ui/Sheet.svelte';
  import Segmented from '@/lib/ui/Segmented.svelte';
  import Slider from '@/lib/ui/Slider.svelte';
  import Toggle from '@/lib/ui/Toggle.svelte';
  import { fullFx } from '@/lib/ui/voice-fx/fx';
  import VoiceFxPanel from '@/lib/ui/voice-fx/VoiceFxPanel.svelte';
  import { BrowserEngine } from '../engine/browser';
  import { defaultMic, MAX_MICS, micDevices, type MicOptions, type MicSetup } from '../engine/mics';
  import type { Stage } from '../stage.svelte';
  import { party } from '@/pages/remote/party.svelte';
  import GuardChoice from '@/lib/ui/GuardChoice.svelte';
  import Meter from './Meter.svelte';
  let { stage, open = $bindable(false) }: { stage: Stage; open?: boolean } = $props();
  let devs = $state.raw<{ id: string; label: string }[]>([]), busy = $state(false), bad = $state(false), wait: ReturnType<typeof setTimeout> | undefined;
  const o = $derived(stage.micOpts), engine = $derived(stage.engine instanceof BrowserEngine ? stage.engine : null), secure = window.isSecureContext, denied = $derived(stage.st.mics.some((m) => m.status === 'denied')), ms = (v: number) => `${Math.round(v)} ms`, db = (v: number) => `${v > 0 ? '+' : ''}${v} dB`;
  const served = $derived((room.room?.mics ?? []).filter((m) => m.enabled)), /** 本機房間的第二個舞台可以接手播放 */ takeable = $derived(stage.role === 'mirror' && room.room?.mode === 'local' && room.room.members.some((m) => m.id === room.memberId && m.kind === 'stage'));
  const save = (p: Partial<MicOptions>, later = false) => { const next = { ...o, ...p }; clearTimeout(wait); if (later) { stage.micOpts = next; wait = setTimeout(() => void stage.setMics(next), 120); } else void stage.setMics(next); }, edit = (i: number, p: Partial<MicSetup>, later = false) => save({ mics: o.mics.map((m, k) => (k === i ? { ...m, ...p } : m)) }, later);
  // 授權後才拿得到裝置名稱，所以狀態改變時重讀
  $effect(() => { if (!open) return; void stage.st.mics.map((m) => m.status).join(); void micDevices().then((d) => (devs = d.filter((x) => x.id))); });
  $effect(() => { if (open && engine && secure && o.mics.length && !stage.st.mics.length) void engine.setMics(o); });
  async function calibrate() { if (!engine) return; busy = true; bad = false; await stage.unlock(); const r = await engine.calibrate(0).catch(() => null); busy = false; if (!r || r.confidence < 0.5) { bad = true; return; } save({ roundTripMs: Math.round(r.roundTripMs) }); }
</script>

<Sheet bind:open title={t('stage.mic.title')}>
  {#if !engine}<p class="dim">{t(stage.role === 'native' ? 'stage.mic.native' : served.length ? 'stage.mic.elsewhere' : 'stage.mic.elsewhere_none')}</p>
    {#if takeable}<div class="take"><Button variant="primary" onclick={() => room.send({ type: 'make_main_stage' })}>{t('stage.mic.take')}</Button><small class="dim">{t('stage.mic.take_hint')}</small></div>{/if}
    {#each served as m (m.id)}<section><h3>{m.label}</h3>
      <Slider label={t('stage.mic.gain')} min={-24} max={24} step={1} value={m.gain_db} format={db} onchange={(gain_db) => room.send({ type: 'set_mic_gain', mic_id: m.id, gain_db })} />
      <h3>{t('stage.fx.title')}</h3><VoiceFxPanel value={fullFx(m.fx)} monitor={stage.nativeMonitor} onchange={(fx) => room.send({ type: 'set_mic_fx', mic_id: m.id, fx })} /></section>{/each}
  {:else if !secure}<p>{t('stage.mic.insecure')}</p>
  {:else}
    {#if denied}<p class="bad">{t('stage.mic.denied_hint')}</p><div><Button wide onclick={() => void engine.setMics(o)}>{t('stage.ready.mic_on')}</Button></div>{/if}
    {#each o.mics as m, i (i)}{const st = $derived(stage.st.mics[i]?.status ?? 'off')}
      <section>
        <header><h3>{t('stage.mic.singer_n', { n: i + 1 })}</h3><span class={['dim', { bad: st !== 'on' && st !== 'starting' && st !== 'off' }]}>{t(`stage.mic.${st}`)}</span><IconButton label={t('stage.mic.remove')} onclick={() => save({ mics: o.mics.filter((_, k) => k !== i) })}><Trash2 size={20} /></IconButton></header>
        <Meter db={stage.levels[i]?.db} label={t('stage.mic.gain')} />
        <label class="dev"><span>{t('stage.mic.device')}</span><select value={m.deviceId} onchange={(e) => edit(i, { foreign: false, deviceId: e.currentTarget.value, label: devs.find((d) => d.id === e.currentTarget.value)?.label ?? '' })}><option value="">{t('stage.mic.fallback')}</option>{#each devs as d (d.id)}<option value={d.id}>{d.label || t('stage.mic.device')}</option>{/each}{#if m.deviceId && !devs.some((d) => d.id === m.deviceId)}<option value={m.deviceId}>{m.label || t('stage.mic.missing')}</option>{/if}</select></label>
        <Slider label={t('stage.mic.gain')} min={-24} max={24} step={1} value={m.gainDb} format={db} oninput={(v) => edit(i, { gainDb: v }, true)} />
        <h3>{t('stage.fx.title')}</h3><VoiceFxPanel value={stage.fxOf(i)} available={engine.fx} monitor={stage.role === 'singer' ? undefined : o.monitor} onchange={(fx) => stage.setFx(i, fx)} />
        <details><summary>{t('stage.mic.capture')}</summary><p class="dim">{t('stage.mic.process_hint')}</p><Toggle label={t('stage.mic.echo')} checked={m.echoCancellation} onchange={(on) => edit(i, { echoCancellation: on })} /><Toggle label={t('stage.mic.noise')} checked={m.noiseSuppression} onchange={(on) => edit(i, { noiseSuppression: on })} /><Toggle label={t('stage.mic.agc')} checked={m.autoGainControl} onchange={(on) => edit(i, { autoGainControl: on })} /><Slider label={t('stage.mic.channel')} min={1} max={8} step={1} value={m.channel + 1} format={String} onchange={(v) => edit(i, { channel: v - 1 })} /></details>
      </section>
    {:else}<p class="dim">{t('stage.mic.none')}</p>{/each}
    {#if o.mics.length < MAX_MICS}<Button wide onclick={() => save({ mics: [...o.mics, defaultMic()] })}><Plus size={20} />{t('stage.mic.add')}</Button>{/if}
    <section class="all">
      <Toggle label={t('stage.mic.bleed')} hint={t('stage.mic.bleed_hint')} checked={o.cancelBleed} onchange={(on) => save({ cancelBleed: on })} />
      {#if stage.roomMic}<p class="dim">{t('wiring.no_monitor')}</p>{:else}<h3>{t('stage.mic.monitor')}</h3><Segmented label={t('stage.mic.monitor')} value={o.monitor} options={(['off', 'software', 'hardware'] as const).map((value) => ({ value, label: t(`stage.mic.monitors.${value}`) }))} onchange={(monitor) => save({ monitor })} /><p class="dim">{t(`stage.mic.monitor_hints.${o.monitor}`)}</p>
      {#if o.monitor !== 'off'}<Slider label={t('stage.mic.monitor_level')} value={o.monitorLevel} oninput={(v) => save({ monitorLevel: v }, true)} />
        <h3>{t('remote.guard.title')}</h3>{#if stage.role === 'host' && room.room?.feedback}<GuardChoice value={room.room.feedback.setting ?? null} readonly={!party.can.admin} onchange={(on) => room.send({ type: 'set_feedback_guard', on })} />{:else}<GuardChoice value={room.room?.feedback?.setting ?? o.feedbackGuard} readonly={(room.room?.feedback?.setting ?? null) !== null} onchange={(feedbackGuard) => save({ feedbackGuard })} />{/if}<p class="dim">{t('stage.mic.guard_hint')}</p>{/if}{/if}
    </section>
    <section>
      <h3>{t('stage.mic.latency')}</h3><p class="dim" role="status">{busy ? t('stage.mic.calibrating') : bad ? t('stage.mic.calibrate_bad') : o.roundTripMs === null ? t('stage.mic.latency_auto', { n: Math.round(engine.roundTrip()) }) : t('stage.mic.latency_set', { n: Math.round(o.roundTripMs) })}</p>
      <Slider label={t('stage.mic.adjust')} min={0} max={400} step={5} value={o.roundTripMs ?? Math.round(engine.roundTrip())} format={ms} onchange={(v) => save({ roundTripMs: v })} />
      <div class="act"><Button {busy} disabled={stage.st.mics[0]?.status !== 'on' || stage.engine?.playing} onclick={calibrate}>{t('stage.mic.calibrate')}</Button>{#if o.roundTripMs !== null}<Button variant="ghost" onclick={() => save({ roundTripMs: null })}>{t('stage.mic.reset')}</Button>{/if}</div><p class="dim">{t('stage.mic.calibrate_hint')}</p>
    </section>
  {/if}
</Sheet>

<style>
  section { padding: 6px 0 18px; display: grid; gap: 10px; } section + section, .all { border-top: 1px solid var(--line); padding-top: 14px; } header { display: flex; align-items: center; gap: 12px; } h3 { font-size: var(--t); font-weight: 700; } header h3 { flex: 1; } p { font-size: var(--t-sm); } .bad { color: var(--bad); } .act { display: flex; gap: 8px; } .take { display: grid; justify-items: start; gap: 8px; padding: 14px 0 18px; } .take small { font-size: var(--t-sm); }
  .dev { display: grid; gap: 6px; font-weight: 700; font-size: var(--t-sm); } select { width: 100%; height: var(--ctl); padding: 0 14px; border: 0; border-radius: var(--radius); background: var(--fill); font-weight: 500; } option { background: #17171a; } summary { min-height: 44px; display: flex; align-items: center; font-weight: 700; font-size: var(--t-sm); cursor: pointer; color: var(--ink-2); }
</style>
