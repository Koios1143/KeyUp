<script lang="ts">
  import { AudioLines, Mic, Volume2 } from '@lucide/svelte';
  import { onDestroy } from 'svelte';
  import { t } from '@/lib/i18n';
  import { rtc } from '@/lib/rtc';
  import { DEFAULT_ICE, loadIce, managedIce, saveIce, validUrls } from '@/lib/rtc/ice';
  import Meter from '@/lib/rtc/Meter.svelte';
  import { Mic as MicInput, listMics, micError, type MicError } from '@/lib/rtc/mic';
  import { room } from '@/lib/state/room.svelte';
  import { session } from '@/lib/state/session.svelte';
  import { toast } from '@/lib/state/toast.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Field from '@/lib/ui/Field.svelte';
  import { quiet } from '@/lib/state/where.svelte';
  import Segmented from '@/lib/ui/Segmented.svelte';
  import Slider from '@/lib/ui/Slider.svelte';
  import Toggle from '@/lib/ui/Toggle.svelte';

  /**
   * Check the microphone and speakers without joining the call. During a call, the call's
   * microphone is used directly.
   */
  const own = new MicInput();
  let on = $state(false),
    busy = $state(false),
    error = $state<MicError | null>(null),
    level = $state(0),
    peak = $state(0),
    id = $state<string | null>(null),
    list = $state.raw<{ id: string; label: string }[]>([]),
    rec = $state<'idle' | 'recording' | 'playing'>('idle'),
    tone = $state(false),
    ice = $state(loadIce());
  const calling = $derived(rtc.mic === 'on'),
    active = $derived(calling || on),
    verdict = $derived(peak > 0.95 ? 'mic_loud' : peak > 0.3 ? 'mic_ok' : 'mic_quiet'),
    managed = $derived(managedIce(room.ice, session.info).length > 0);
  own.ondevices = async () => {
    list = await listMics();
  };
  async function open(deviceId: string | null = rtc.micId) {
    busy = true;
    error = null;
    try {
      if (calling) {
        if (deviceId) await rtc.chooseMic(deviceId);
      } else {
        await own.open({ deviceId, speakers: rtc.speakers });
        on = true;
      }
      id = calling ? rtc.micId : own.deviceId;
      peak = 0;
      list = await listMics();
    } catch (e) {
      error = micError(e);
      on = false;
    }
    busy = false;
  }
  $effect(() => {
    if (!active) return;
    if (calling && on) {
      own.close();
      on = false;
    }
    if (calling) {
      id = rtc.micId;
      list = rtc.mics;
    }
    const n = setInterval(() => {
      level = calling ? rtc.level : own.level;
      peak = Math.max(level, peak * 0.985);
    }, 80);
    return () => clearInterval(n);
  });
  function record() {
    if (quiet.on) {
      toast(t('common.host_playing'));
      return;
    }
    const s = calling ? rtc.micStream : own.stream;
    if (!s) return;
    const r = new MediaRecorder(s),
      parts: Blob[] = [];
    rec = 'recording';
    r.ondataavailable = (e) => parts.push(e.data);
    r.onstop = () => {
      const url = URL.createObjectURL(new Blob(parts, { type: r.mimeType })),
        a = new Audio(url),
        done = () => {
          URL.revokeObjectURL(url);
          rec = 'idle';
        };
      rec = 'playing';
      a.onended = done;
      a.onerror = done;
      a.play().catch(done);
    };
    r.start();
    setTimeout(() => r.state === 'recording' && r.stop(), 3000);
  }
  async function beep() {
    if (quiet.on) {
      toast(t('common.host_playing'));
      return;
    }
    tone = true;
    const c = new AudioContext(),
      g = c.createGain();
    g.connect(c.destination);
    g.gain.value = 0;
    [523.25, 659.25, 783.99].forEach((f, i) => {
      const o = c.createOscillator(),
        at = c.currentTime + 0.05 + i * 0.28;
      o.frequency.value = f;
      o.connect(g);
      o.start(at);
      o.stop(at + 0.26);
      g.gain.setTargetAtTime(0.18, at, 0.01);
      g.gain.setTargetAtTime(0, at + 0.2, 0.02);
    });
    setTimeout(() => {
      tone = false;
      void c.close();
    }, 1100);
  }
  const stunOk = $derived(validUrls(ice.stun, 'stun')),
    turnOk = $derived(validUrls(ice.turn, 'turn'));
  onDestroy(() => own.close());
</script>

<h2>{t('room.check')}</h2>
<p class="dim">{t('room.headphones')}</p>
<div class="grid">
  <div>
    <h3>{t('room.mic')}</h3>
    {#if error}<p class="bad" role="alert">{t(`remote.mic.error.${error}`)}</p>{/if}
    {#if !active}<Button {busy} onclick={() => open()}>
        <Mic size={20} />{t('remote.mic.enable')}
      </Button>
    {:else}
      <select
        aria-label={t('remote.mic.device')}
        value={id ?? ''}
        onchange={(e) => open(e.currentTarget.value || null)}
      >
        {#if !list.some((d) => d.id === id)}<option value={id ?? ''}>
            {t('room.mic_default')}
          </option>{/if}{#each list as d (d.id)}<option value={d.id}>{d.label}</option>{/each}
      </select>
      <Meter {level} label={t('remote.mic.level')} />
      <p class={['say', { warn: verdict !== 'mic_ok' }]} role="status">{t(`room.${verdict}`)}</p>
      <Button disabled={rec !== 'idle'} onclick={record}>
        <AudioLines size={20} />{rec === 'recording'
          ? t('room.recording')
          : rec === 'playing'
            ? t('room.playing')
            : t('room.record')}
      </Button>
    {/if}
  </div>
  <div>
    <h3>{t('room.output')}</h3>
    <Button disabled={tone} onclick={beep}><Volume2 size={20} />{t('room.output_test')}</Button>
    <Toggle
      label={t('room.speakers')}
      hint={t('room.speakers_hint')}
      checked={rtc.speakers}
      onchange={async (v) => {
        await rtc.setSpeakers(v);
        if (on && !calling) await open(id);
      }}
    />
    <Slider
      label={t('room.volume')}
      value={rtc.volume}
      max={1.5}
      format={(v) => `${Math.round(v * 100)}%`}
      oninput={(v) => rtc.setVolume(v)}
    />
  </div>
</div>
<details>
  <summary>{t('room.advanced')}</summary>
  <div class="adv">
    <div class="q">
      <b>{t('room.quality_label')}</b><Segmented
        value={String(rtc.maxKbps) as '128' | '510'}
        label={t('room.quality_label')}
        options={[
          { value: '128', label: t('room.quality_std') },
          { value: '510', label: t('room.quality_max') },
        ]}
        onchange={(v) => rtc.setMaxKbps(Number(v))}
      />
    </div>
    {#if managed}<p class="dim">{t('room.ice_managed')}</p>
    {:else}
      <form
        onsubmit={(e) => {
          e.preventDefault();
          if (stunOk && turnOk) {
            saveIce($state.snapshot(ice));
            toast(t('room.ice_saved'));
          }
        }}
      >
        <Field
          bind:value={ice.stun}
          label={t('room.stun')}
          hint={t('room.stun_hint')}
          error={stunOk ? null : t('room.ice_bad', { kind: 'stun' })}
          placeholder={DEFAULT_ICE.stun}
          spellcheck={false}
          autocapitalize="off"
        />
        <Field
          bind:value={ice.turn}
          label={t('room.turn')}
          hint={t('room.turn_hint')}
          error={turnOk ? null : t('room.ice_bad', { kind: 'turn' })}
          spellcheck={false}
          autocapitalize="off"
        />
        {#if ice.turn.trim()}<Field
            bind:value={ice.username}
            label={t('room.turn_user')}
            autocomplete="off"
            autocapitalize="off"
          /><Field
            bind:value={ice.credential}
            label={t('room.turn_pass')}
            type="password"
            autocomplete="off"
          />{/if}
        <p class="dim">{t('room.ice_scope')}</p>
        <Button type="submit" disabled={!stunOk || !turnOk}>{t('common.save')}</Button>
      </form>
    {/if}
  </div>
</details>

<style>
  h2 + p {
    margin-top: 4px;
    max-width: 60ch;
  }
  .grid {
    display: grid;
    gap: 28px 64px;
    margin-top: 20px;
  }
  h3 {
    font-size: var(--t);
    font-weight: 700;
    margin-bottom: 10px;
  }
  select {
    width: 100%;
    min-height: 48px;
    padding: 0 14px;
    margin-bottom: 14px;
    border: 1px solid var(--line);
    border-radius: 12px;
    background: #17171b;
  }
  .say {
    margin: 8px 0 14px;
    font-size: var(--t-sm);
    min-height: 1.5em;
  }
  .warn {
    color: var(--warn);
  }
  .bad {
    color: var(--bad);
    margin-bottom: 12px;
  }
  details {
    margin-top: 24px;
  }
  summary {
    min-height: 44px;
    display: flex;
    align-items: center;
    cursor: pointer;
    font-weight: 700;
    color: var(--ink-2);
    width: fit-content;
  }
  summary::before {
    content: '+';
    width: 22px;
    font-weight: 500;
  }
  details[open] summary::before {
    content: '−';
  }
  summary:hover {
    color: var(--ink);
  }
  .adv,
  form {
    display: grid;
    gap: 18px;
    justify-items: start;
    max-width: 520px;
  }
  form {
    width: 100%;
  }
  form > :global(div) {
    width: 100%;
  }
  .q {
    display: grid;
    gap: 8px;
  }
  @media (min-width: 900px) {
    .grid {
      grid-template-columns: 1fr 1fr;
    }
  }
  select::picker-icon {
    display: block;
    content: '▾';
    font-size: var(--t);
    color: var(--ink-2);
  }
</style>
