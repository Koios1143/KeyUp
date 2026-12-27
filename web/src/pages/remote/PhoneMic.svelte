<script lang="ts">
  import { Mic, MicOff } from '@lucide/svelte';
  import { t } from '@/lib/i18n';
  import { isOnline, rtc } from '@/lib/rtc';
  import Meter from '@/lib/rtc/Meter.svelte';
  import { room } from '@/lib/state/room.svelte';
  import { session } from '@/lib/state/session.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Segmented from '@/lib/ui/Segmented.svelte';
  import Toggle from '@/lib/ui/Toggle.svelte';
  import Sheet from '@/lib/ui/Sheet.svelte';
  import { lanUrl, outside } from './address';
  import { tick } from './haptic';

  let mode = $state<'always' | 'hold'>('always'),
    held = $state(false),
    waited = $state(false);
  const peer = $derived(rtc.peers.find((p) => p.id === rtc.target?.id) ?? null),
    on = $derived(rtc.use.phoneMic && rtc.mic === 'on'),
    direct = $derived(rtc.directOn),
    line = $derived(rtc.direct),
    linked = $derived(direct ? line?.phase === 'live' : peer?.state === 'connected'),
    heard = $derived(direct ? (line?.latencyMs ?? null) : rtc.heardMs),
    ms = $derived(heard === null ? null : Math.round(heard));
  const mine = $derived(room.room?.phone_mics.find((p) => p.member_id === room.memberId) ?? null),
    hushed = $derived(direct ? !!(mine?.muted ?? line?.muted) : rtc.silenced),
    live = $derived(!hushed && (mode === 'hold' ? held : !rtc.muted));
  const CLOSED = [
      'unauthorized',
      'audio_device_unavailable',
      'too_many_microphones',
      'replaced',
      'unsupported',
      'not_local',
      'feature_disabled',
      'invalid',
    ] as const,
    closed = $derived(
      line?.phase === 'closed' ? (CLOSED.find((x) => x === line.error) ?? 'invalid') : null,
    );
  // Switching to HTTPS is a different origin, so the sign-in may not carry over; the name goes
  // after the #, which is not sent to the server.
  const far = $derived(outside(location.hostname) && !isOnline(room.room));
  const secure = $derived.by(() => {
    const base =
      lanUrl(session.info) ?? (isOnline(room.room) ? session.info?.secure_urls[0] : null);
    if (!base || !room.room) return null;
    const name = session.me?.profile.name;
    return `${base.replace(/\/$/, '')}/r/${room.room.code}?mic=1${name ? `#n=${encodeURIComponent(name)}` : ''}`;
  });
  $effect(() => {
    if (!on || linked) {
      waited = false;
      return;
    }
    const id = setTimeout(() => (waited = true), 9000);
    return () => clearTimeout(id);
  });
  // Warn about howling before playing through the speakers; until confirmed the switch shows as on,
  // and canceling returns it to off.
  let warn = $state(false),
    wait = $state(false);
  $effect(() => {
    if (!wait) return;
    if (mine?.speaker) {
      wait = false;
      return;
    }
    const id = setTimeout(() => (wait = false), 2000);
    return () => clearTimeout(id);
  });
  function speaker(on: boolean) {
    if (mine) room.send({ type: 'set_phone_mic', mic_id: mine.mic_id, speaker: on, muted: null });
  }
  function setMode(m: 'always' | 'hold') {
    mode = m;
    held = false;
    rtc.setMuted(m === 'hold');
  }
  function hold(down: boolean) {
    if (held === down) return;
    held = down;
    rtc.setMuted(!down);
    tick(down ? 14 : 8);
  }
</script>

<svelte:window
  onblur={() => {
    if (mode === 'hold') hold(false);
  }}
/>

{#snippet where()}
  {#if secure}<p class="addr num">{secure.split('?')[0]}</p>
    <div class="go">
      <Button variant="primary" wide href={secure}>{t('remote.mic.insecure_go')}</Button>
    </div>
    <p class="dim">{t('remote.mic.insecure_step')}</p>
  {:else}<p class="warn">{t('remote.mic.insecure_none')}</p>{/if}
{/snippet}

{#snippet away()}<p>{t('remote.mic.far_away')}</p>
  <div class="go"><Button wide href="/room">{t('remote.mic.far_go')}</Button></div>{/snippet}

{#if !session.phoneMic && !rtc.use.phoneMic}<p>{t('remote.mic.off_by_host')}</p>
{:else if session.info?.native_audio && !isOnline(room.room) && !direct}<p>
    {t('remote.mic.native')}
  </p>
{:else if !isSecureContext}
  <h3>{t('remote.mic.insecure')}</h3>
  <p class="dim">{t('remote.mic.insecure_why')}</p>
  {#if !isOnline(room.room)}<p>{t('remote.mic.same_net')}</p>{/if}
  {@render where()}
{:else if on && closed}
  <p class="bad" role="alert">{t(`remote.mic.direct.closed.${closed}`)}</p>
  {#if closed === 'not_local'}{@render where()}{@render away()}{/if}
  <div class="go">
    <Button
      variant={closed === 'not_local' ? 'soft' : 'primary'}
      wide
      onclick={() => {
        rtc.stopPhoneMic();
        void rtc.startPhoneMic();
      }}
    >
      {t('common.retry')}
    </Button>
  </div>
  <Button wide onclick={() => rtc.stopPhoneMic()}>{t('remote.mic.disable')}</Button>
{:else if !on}
  {#if far}<h3>{t('remote.mic.far')}</h3>
    <p>{t('remote.mic.far_why')}</p>
    {@render where()}{@render away()}
    <hr />{/if}
  <p class="dim">{t(direct ? 'remote.mic.direct.what' : 'remote.mic.what')}</p>
  {#if rtc.mic === 'error' && rtc.micError}<p class="bad" role="alert">
      {t(`remote.mic.error.${rtc.micError}`)}
    </p>{:else if rtc.mic === 'asking'}<p role="status">
      {t('remote.mic.asking')}
    </p>{:else if !direct && !rtc.target}<p class="warn">
      {t(isOnline(room.room) ? 'remote.mic.no_stage' : 'remote.mic.early')}
    </p>{/if}
  <div class="go">
    <Button
      variant={far ? 'soft' : 'primary'}
      wide
      busy={rtc.mic === 'asking'}
      disabled={!direct && !rtc.target && isOnline(room.room)}
      onclick={() => {
        rtc.setMuted(mode === 'hold');
        void rtc.startPhoneMic();
      }}
    >
      <Mic size={20} />{t('remote.mic.enable')}
    </Button>
  </div>
{:else}
  <p class={['state', { warn: !linked || hushed || line?.weak }]} role="status">
    {#if hushed}{t(
        direct ? 'remote.mic.direct.muted' : 'room.muted_by_host',
      )}{:else if direct && linked}{line?.weak
        ? t('remote.mic.direct.weak')
        : ms === null
          ? t('remote.mic.latency_wait')
          : t('remote.mic.direct.latency', { ms })}{:else if direct}{line?.phase === 'reconnecting'
        ? t('remote.mic.reconnecting')
        : t('remote.mic.direct.connecting')}{:else if !rtc.target && !linked}{t(
        'remote.mic.early_on',
      )}{:else if linked}{ms === null
        ? t('remote.mic.latency_wait')
        : t(ms > 120 ? 'remote.mic.latency_high' : 'remote.mic.latency', {
            ms,
          })}{:else if waited}{t(
        'remote.mic.no_answer',
      )}{:else if peer?.state === 'reconnecting'}{t('remote.mic.reconnecting')}{:else}{t(
        'remote.mic.waiting',
      )}{/if}
  </p>
  <Meter level={rtc.level} label={t('remote.mic.level')} />
  {#if mode === 'hold'}
    <button
      type="button"
      class={['big', { live }]}
      disabled={direct && hushed}
      aria-pressed={held}
      onpointerdown={(e) => {
        e.currentTarget.setPointerCapture(e.pointerId);
        hold(true);
      }}
      onpointerup={() => hold(false)}
      onpointercancel={() => hold(false)}
      oncontextmenu={(e) => e.preventDefault()}
      onkeydown={(e) => {
        if (e.key === ' ' || e.key === 'Enter') {
          e.preventDefault();
          hold(true);
        }
      }}
      onkeyup={() => hold(false)}
    >
      <Mic size={40} />{held ? t('remote.mic.holding') : t('remote.mic.hold')}
    </button>
  {:else}
    <button
      type="button"
      class={['big', { live }]}
      disabled={direct && hushed}
      aria-pressed={live}
      onclick={() => {
        rtc.setMuted(!rtc.muted);
        tick();
      }}
    >
      {#if !live}<MicOff size={40} />{t('remote.mic.muted')}{:else}<Mic size={40} />{t(
          'remote.mic.on',
        )}{/if}
    </button>
  {/if}
  <div class="mode">
    <Segmented
      value={mode}
      label={t('remote.mic.mode')}
      options={[
        { value: 'always', label: t('remote.mic.always') },
        { value: 'hold', label: t('remote.mic.hold') },
      ]}
      onchange={setMode}
    />
  </div>
  {#if mode === 'hold'}<p class="dim small">{t('remote.mic.hold_hint')}</p>{/if}
  {#if direct && mine && room.room?.shared_mic}<p class="dim small">
      {t('remote.mic.score_only')}
    </p>{:else if direct && mine}<div class="spk">
      <Toggle
        label={t('remote.mic.direct.speaker')}
        hint="{ms === null ? '' : t('remote.mic.direct.speaker_ms', { ms })}{t(
          'remote.mic.direct.speaker_hint',
        )}"
        bind:checked={
          () => mine.speaker || warn || wait,
          (on) => {
            if (on) warn = true;
            else speaker(false);
          }
        }
      />
    </div>{/if}
  {#if rtc.mics.length > 1}<label class="dev">
      <b>{t('remote.mic.device')}</b><select
        value={rtc.micId}
        onchange={(e) => rtc.chooseMic(e.currentTarget.value)}
      >
        {#if !rtc.mics.some((d) => d.id === rtc.micId)}<option value={rtc.micId}>
            {t('room.mic_default')}
          </option>{/if}{#each rtc.mics as d (d.id)}<option value={d.id}>{d.label}</option>{/each}
      </select>
    </label>{/if}
  <div class="go">
    <Button wide onclick={() => rtc.stopPhoneMic()}>{t('remote.mic.disable')}</Button>
  </div>
{/if}

<Sheet bind:open={warn} title={t('remote.mic.direct.speaker')} center>
  <p>{t('remote.mic.direct.howl')}</p>
  {#snippet footer()}<Button variant="ghost" onclick={() => (warn = false)}>
      {t('common.cancel')}
    </Button><Button
      variant="primary"
      onclick={() => {
        wait = true;
        warn = false;
        speaker(true);
      }}
    >
      {t('remote.mic.direct.howl_ok')}
    </Button>{/snippet}
</Sheet>

<style>
  .addr {
    margin-top: 14px;
    font-weight: 700;
    overflow-wrap: anywhere;
    user-select: all;
  }
  hr {
    margin: 24px 0;
    border: 0;
    border-top: 1px solid var(--line);
  }
  h3 {
    font-size: var(--t-lg);
    margin-bottom: 6px;
  }
  p + p {
    margin-top: 10px;
  }
  .go {
    margin: 20px 0 16px;
  }
  .warn {
    color: var(--warn);
  }
  .bad {
    color: var(--bad);
  }
  .state {
    margin-bottom: 14px;
    min-height: 3em;
  }
  .small {
    font-size: var(--t-xs);
    text-align: center;
    margin-top: 10px;
  }
  .big {
    display: grid;
    justify-items: center;
    align-content: center;
    gap: 10px;
    width: min(220px, 60vw);
    aspect-ratio: 1;
    margin: 24px auto;
    border-radius: 50%;
    background: var(--fill-2);
    font-weight: 700;
    touch-action: none;
    user-select: none;
    -webkit-user-select: none;
    transition:
      background 0.18s,
      color 0.18s,
      transform 0.18s var(--ease);
  }
  .big:active {
    transform: scale(0.97);
  }
  .big:focus-visible {
    border-radius: 50%;
  }
  .live {
    background: var(--accent);
    color: var(--on-accent);
  }
  .big:disabled {
    opacity: 0.5;
  }
  .spk {
    margin-top: 16px;
    border-top: 1px solid var(--line);
  }
  .mode {
    display: grid;
    justify-items: center;
  }
  .dev {
    display: grid;
    gap: 6px;
    margin-top: 20px;
  }
  select {
    min-height: 48px;
    padding: 0 14px;
    border: 1px solid var(--line);
    border-radius: 12px;
    background: #17171b;
    width: 100%;
  }
  select::picker-icon {
    display: block;
    content: '▾';
    font-size: var(--t);
    color: var(--ink-2);
  }
</style>
