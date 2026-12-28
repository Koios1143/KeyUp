<script lang="ts">
  import { ApiFail, post } from '@/lib/api';
  import type { Wiring } from '@/lib/audio/wiring';
  import { t } from '@/lib/i18n';
  import { room } from '@/lib/state/room.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Sheet from '@/lib/ui/Sheet.svelte';
  import { measure } from './calibrate';
  import Pick from './Pick.svelte';
  import { errorText, store } from './store.svelte';

  let {
    open = $bindable(false),
    native,
    wiring = null,
    ondone,
  }: {
    open?: boolean;
    native: boolean;
    wiring?: Wiring | null;
    ondone: (ms: number) => void;
  } = $props();
  type Result = { round_trip_ms: number; confidence: number };
  let phase = $state<'intro' | 'run' | 'good' | 'bad'>('intro'),
    result = $state<Result | null>(null),
    failed = $state<string | null>(null),
    ctl: AbortController | null = null;
  /**
   * Microphones usable for calibration. When capturing room sound, phones come first because
   * scoring uses them. A phone can only be calibrated while the host is playing.
   */
  const phones = $derived(
    native && room.room?.is_local
      ? room.room.phone_mics.map((p) => {
          const name = room.room!.members.find((m) => m.id === p.member_id)?.profile?.name;
          return {
            value: p.mic_id,
            label: name ? t('wiring.cal.phone_of', { name }) : t('wiring.cal.phone'),
          };
        })
      : [],
  );
  const own = $derived(
      store.s!.audio.mics.filter((m) => m.enabled).map((m) => ({ value: m.id, label: m.label })),
    ),
    list = $derived(wiring === 'room' ? [...phones, ...own] : [...own, ...phones]);
  let chosen = $state<string | null>(null);
  const mic = $derived(list.find((x) => x.value === chosen)?.value ?? list[0]?.value ?? null);
  const first = $derived(
      wiring === 'channels' || wiring === 'mixed' || wiring === 'room'
        ? t(`wiring.cal.${wiring}`)
        : t('settings.audio.cal_1'),
    ),
    empty = $derived(
      list.length || wiring !== 'room'
        ? null
        : t(native ? 'wiring.cal.no_phone' : 'wiring.cal.browser_phone'),
    );
  $effect(() => {
    if (open) {
      phase = 'intro';
      result = null;
      failed = null;
    } else ctl?.abort();
  });
  async function run() {
    const a = store.s!.audio,
      id = mic,
      dev = a.mics.find((m) => m.id === id) ?? a.mics[0],
      phone = phones.some((p) => p.value === id);
    phase = 'run';
    failed = null;
    ctl = new AbortController();
    const mine = ctl;
    try {
      const r = native
        ? await post<Result>(
            '/audio/calibrate',
            phone
              ? { mic_id: id }
              : {
                  input_device: dev?.device_id,
                  output_device: a.output_device ?? undefined,
                  channel: dev?.channel ?? 0,
                },
          )
        : await measure(
            dev?.device_id === 'default' ? undefined : dev?.device_id,
            a.output_device ?? undefined,
            mine.signal,
          );
      if (mine.signal.aborted) return;
      result = r;
      phase = r.confidence >= 0.5 ? 'good' : 'bad';
      if (phase === 'good') ondone(Math.round(r.round_trip_ms * 10) / 10);
    } catch (e) {
      if (mine.signal.aborted) return;
      phase = 'intro';
      failed = e instanceof ApiFail ? errorText(e) : t('error.audio_device_unavailable');
    }
  }
</script>

<Sheet bind:open title={t('settings.audio.cal_title')} center>
  <div class="c" aria-live="polite">
    {#if phase === 'intro'}<ol>
        <li>{first}</li>
        <li>{t('settings.audio.cal_2')}</li>
        <li>{t('settings.audio.cal_3')}</li>
      </ol>
      {#if empty}<p class="err">{empty}</p>{:else if list.length > 1}<Pick
          label={t('wiring.cal.mic')}
          value={mic ?? ''}
          options={list}
          onchange={(v) => (chosen = v)}
        />{/if}{#if failed}<p class="err" role="alert">{failed}</p>{/if}
    {:else if phase === 'run'}<h3>{t('settings.audio.cal_run')}</h3>
      <div class="bar"><i></i></div>
    {:else if phase === 'good'}<h3 class="num">
        {t('settings.audio.cal_done', { ms: Math.round(result!.round_trip_ms) })}
      </h3>
      <p class="dim">{t('settings.audio.cal_done_hint')}</p>
      <p class="dim num">
        {t('settings.audio.cal_rough', { n: Math.round(result!.confidence * 100) })}
      </p>
    {:else}<h3>{t('settings.audio.cal_bad')}</h3>
      <p class="dim">{t('settings.audio.cal_bad_hint')}</p>{/if}
  </div>
  {#snippet footer()}
    {#if phase === 'good'}<Button variant="ghost" onclick={run}>
        {t('settings.audio.cal_again')}
      </Button><Button variant="primary" onclick={() => (open = false)}>
        {t('settings.audio.cal_finish')}
      </Button>
    {:else}<Button variant="ghost" onclick={() => (open = false)}>
        {t('common.cancel')}
      </Button><Button variant="primary" busy={phase === 'run'} disabled={!!empty} onclick={run}>
        {phase === 'bad' ? t('settings.audio.cal_again') : t('settings.audio.cal_start')}
      </Button>{/if}
  {/snippet}
</Sheet>

<style>
  .c {
    display: grid;
    gap: 12px;
    min-height: 150px;
    align-content: center;
  }
  ol {
    list-style: decimal;
    padding-left: 1.4em;
    display: grid;
    gap: 10px;
  }
  h3 {
    font-size: var(--t-lg);
  }
  .err {
    color: var(--bad);
  }
  .bar {
    height: 4px;
    border-radius: 2px;
    background: var(--fill-2);
    overflow: hidden;
  }
  .bar i {
    display: block;
    height: 100%;
    background: var(--accent);
    transform-origin: 0;
    animation: go 4.6s linear both;
  }
  @keyframes go {
    from {
      transform: scaleX(0);
    }
  }
</style>
