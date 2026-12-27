<script lang="ts">
  import { Mic, MicOff, Plus } from '@lucide/svelte';
  import { onDestroy, onMount } from 'svelte';
  import { api } from '@/lib/api';
  import type { VoiceFx } from '@/lib/api/types';
  import { t } from '@/lib/i18n';
  import { room } from '@/lib/state/room.svelte';
  import { session } from '@/lib/state/session.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Segmented from '@/lib/ui/Segmented.svelte';
  import Toggle from '@/lib/ui/Toggle.svelte';
  import { fullFx } from '@/lib/ui/voice-fx/fx';
  import Meter from '@/pages/settings/Meter.svelte';
  import {
    DEFAULT_MICS,
    defaultMic,
    loadMics,
    MAX_MICS,
    micDevices,
    type MicOptions,
    type MicSetup,
    savedMics,
    saveMics,
    serverMics,
  } from '@/stage/engine/mics';
  import { WEB_FX } from '@/stage/engine/voice';
  import MicRow from '@/stage/ui/MicRow.svelte';

  /**
   * Set up this device's microphones before singing. Stored locally and reused when the stage
   * opens; for microphones shared with the host, the host settings are updated too.
   */
  const served = (room.room?.mics ?? []).filter((m) => m.enabled).slice(0, MAX_MICS),
    mine = session.me?.singer.fx ?? null;
  const start = savedMics()
    ? loadMics()
    : { ...structuredClone(DEFAULT_MICS), ...(served.length ? { mics: serverMics(served) } : {}) };
  // Same order as the stage: host settings, the signed-in user's own effects, this device's
  // settings.
  start.mics = start.mics.map((m, i) =>
    served[i]
      ? { ...m, gainDb: served[i].gain_db, fx: fullFx(served[i].fx) }
      : i === 0 && mine
        ? { ...m, fx: fullFx(mine) }
        : m,
  );
  let o = $state.raw<MicOptions>(start),
    devs = $state.raw<{ id: string; label: string }[]>([]),
    test = $state<number | null>(null),
    late: ReturnType<typeof setTimeout> | undefined,
    own: (() => void) | null = null;
  const secure = window.isSecureContext,
    read = () => void micDevices().then((d) => (devs = d.filter((x) => x.id)));
  onMount(() => {
    read();
    navigator.mediaDevices?.addEventListener?.('devicechange', read);
    return () => navigator.mediaDevices?.removeEventListener?.('devicechange', read);
  });
  onDestroy(() => {
    clearTimeout(late);
    own?.();
  });
  const save = (p: Partial<MicOptions>) => {
    o = { ...o, ...p };
    saveMics(o);
  };
  function edit(i: number, p: Partial<MicSetup>) {
    save({ mics: o.mics.map((m, k) => (k === i ? { ...m, ...p } : m)) });
    if (p.gainDb !== undefined && served[i])
      room.send({ type: 'set_mic_gain', mic_id: served[i].id, gain_db: p.gainDb });
  }
  function fx(i: number, v: VoiceFx) {
    save({ mics: o.mics.map((m, k) => (k === i ? { ...m, fx: v } : m)) });
    if (served[i]) {
      room.send({ type: 'set_mic_fx', mic_id: served[i].id, fx: v });
      return;
    }
    // When the account has its own effects the stage uses the account's, so update them too.
    if (i === 0 && mine) {
      clearTimeout(late);
      own = () => {
        own = null;
        if (session.me) session.me.singer.fx = v;
        api.patchMe({ singer: { fx: v } }).catch(() => {});
      };
      late = setTimeout(() => own?.(), 400);
    }
  }
  function remove(i: number) {
    test = null;
    served.splice(i, 1);
    save({ mics: o.mics.filter((_, k) => k !== i) });
  }
</script>

{#if !secure}<p>{t('stage.mic.insecure')}</p>
{:else}
  {#each o.mics as m, i (i)}
    <MicRow
      index={i}
      mic={m}
      {devs}
      fx={fullFx(m.fx)}
      available={WEB_FX}
      monitor={o.monitor}
      compact
      onedit={(p) => edit(i, p)}
      onfx={(v) => fx(i, v)}
      onremove={() => remove(i)}
    >
      {#snippet meter()}{#if test === i}{#key m.deviceId}<Meter
              device={m.deviceId || 'default'}
              gain={m.gainDb}
              onready={read}
            />{/key}{/if}
        <div>
          <Button onclick={() => (test = test === i ? null : i)}>
            {#if test === i}<MicOff size={20} />{t('songs.side.test_stop')}{:else}<Mic
                size={20}
              />{t('songs.side.test')}{/if}
          </Button>
        </div>{/snippet}
    </MicRow>
  {:else}<p class="dim">{t('stage.mic.none')}</p>{/each}
  {#if o.mics.length < MAX_MICS}<Button
      wide
      onclick={() => save({ mics: [...o.mics, defaultMic()] })}
    >
      <Plus size={20} />{t('stage.mic.add')}
    </Button>{/if}
  <section>
    <Toggle
      label={t('stage.mic.bleed')}
      hint={t('stage.mic.bleed_hint')}
      checked={o.cancelBleed}
      onchange={(cancelBleed) => save({ cancelBleed })}
    />
    <h3>{t('stage.mic.monitor')}</h3>
    <Segmented
      label={t('stage.mic.monitor')}
      value={o.monitor}
      options={(['off', 'software', 'hardware'] as const).map((value) => ({
        value,
        label: t(`stage.mic.monitors.${value}`),
      }))}
      onchange={(monitor) => save({ monitor })}
    />
    <p class="dim">{t(`stage.mic.monitor_hints.${o.monitor}`)}</p>
  </section>
{/if}

<style>
  section {
    display: grid;
    justify-items: start;
    gap: 10px;
    margin-top: 20px;
    padding-top: 14px;
    border-top: 1px solid var(--line);
  }
  section > :global(:first-child) {
    width: 100%;
  }
  h3 {
    font-size: var(--t);
    font-weight: 700;
  }
  p {
    font-size: var(--t-sm);
  }
</style>
