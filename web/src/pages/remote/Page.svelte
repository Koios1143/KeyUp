<script lang="ts">
  import {
    ChevronDown,
    Ellipsis,
    FastForward,
    ListMusic,
    Mic,
    MicOff,
    Pause,
    Play,
    RotateCcw,
    SkipForward,
  } from '@lucide/svelte';
  import { onMount, untrack } from 'svelte';
  import Queue from '@/app/Queue.svelte';
  import { queue } from '@/app/queue/state.svelte';
  import { router } from '@/app/router.svelte';
  import { api, ApiFail, fileUrl, type Chart, type ClientMessage } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { rtc } from '@/lib/rtc';
  import { isTogether } from '@/lib/rtc/delays';
  import { room } from '@/lib/state/room.svelte';
  import { session } from '@/lib/state/session.svelte';
  import { socket } from '@/lib/state/socket';
  import { toast } from '@/lib/state/toast.svelte';
  import Avatar from '@/lib/ui/Avatar.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Empty from '@/lib/ui/Empty.svelte';
  import { clock, keyText } from '@/lib/ui/format';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import Sheet from '@/lib/ui/Sheet.svelte';
  import WrongLyrics from '../song/WrongLyrics.svelte';
  import RecordDot from '@/lib/ui/RecordDot.svelte';
  import { recorded } from '@/lib/recorded';
  import Slider from '@/lib/ui/Slider.svelte';
  import Stepper from '@/lib/ui/Stepper.svelte';
  import Toggle from '@/lib/ui/Toggle.svelte';
  import Refused from '../room/Refused.svelte';
  import { tick } from './haptic';
  import { readable } from './lines';
  import Lyrics from './Lyrics.svelte';
  import { mediaStart, mediaStop, mediaSupported, mediaUpdate } from './media';
  import Mix from './Mix.svelte';
  import Mics from './Mics.svelte';
  import { party } from './party.svelte';
  import { canReact, levelOf, reactionLevel } from './permissions';
  import Guard from './Guard.svelte';
  import PhoneMic from './PhoneMic.svelte';
  import { Playhead } from './playhead.svelte';
  import React from './React.svelte';
  import Singers from './Singers.svelte';
  import SingNow from './SingNow.svelte';
  import Turn from './Turn.svelte';
  import { turnsOf } from '@/lib/relay';
  import { applyPlan } from '@/lib/take/plan';
  import { prepare, skippable } from '@/stage/chart/prepare';

  const head = new Playhead(),
    cur = $derived(room.current),
    tr = $derived(room.transport),
    song = $derived(cur?.song ?? null),
    phase = $derived(room.room?.phase ?? 'idle'),
    can = $derived(party.can),
    live = $derived(room.online),
    taped = $derived(
      recorded(room.room, cur, {
        host: session.info?.features.recording !== false,
        native: !!session.info?.native_audio,
      }),
    ),
    named = $derived(cur?.singers.flatMap((s) => s.profile ?? []) ?? []),
    part = $derived(named.filter((p) => taped.has(p.id)));
  let chart = $state.raw<Chart | null>(null),
    chartState = $state<'loading' | 'ok' | 'failed' | 'signin'>('loading'),
    full = $state(false),
    dlg = $state<HTMLDialogElement>(),
    micOpen = $state(router.query.get('mic') === '1'),
    more = $state(false),
    singers = $state(false),
    drag = $state<number | null>(null),
    box = $state<HTMLElement>(),
    lock = $state(readFlag('kara_lockscreen')),
    /** Whether this phone shows the reaction buttons */
    emoji = $state(readFlag('kara_reactions'));
  /**
   * The consecutive lines of each person in a relay; empty when the assignment does not match the
   * lyrics.
   */
  const turns = $derived.by(() => {
    const c = chart && applyPlan(chart, cur?.relay?.plan);
    return c && c !== chart ? turnsOf(c) : [];
  });
  const lines = $derived(song?.hide_lyrics ? [] : readable(chart)),
    ms = $derived(drag ?? head.ms),
    stage = $derived(party.stage);
  const phoneOn = $derived(
    rtc.use.phoneMic &&
      rtc.mic === 'on' &&
      !rtc.muted &&
      (!rtc.direct || (rtc.direct.phase === 'live' && !rtc.direct.muted)),
  );
  const reason = (k: 'adjust' | 'disrupt') =>
    t(`remote.reason.${k}`, {
      who: t(
        `settings.party.level.${levelOf(room.room, k === 'adjust' ? 'can_control' : 'can_skip')}`,
      ),
    });
  const why = $derived(
      !live ? t('remote.reason.offline') : !can.control ? t('remote.reason.viewer') : null,
    ),
    whyTune = $derived(why ?? (can.adjust || !cur ? null : reason('adjust'))),
    whyKey = $derived(why ?? (can.tune || !cur ? null : reason('adjust'))),
    together = $derived(isTogether(room.room)),
    whyPlay = $derived(
      why ?? (can.play ? null : reason(phase === 'result' ? 'disrupt' : 'adjust')),
    ),
    whyCut = $derived(why ?? (can.disrupt ? null : reason('disrupt'))),
    whySing = $derived(why ?? (!cur || can.edit(cur) ? null : reason('adjust')));
  const prep = $derived(chart?.lines ? prepare(chart) : null),
    rest = $derived(
      prep && song && tr && phase === 'singing' && !tr.loop_ms && !whyCut
        ? skippable(prep, head.ms, tr.rate, song.duration_ms)
        : null,
    );
  function readFlag(k: string) {
    try {
      return localStorage.getItem(k) !== '0';
    } catch {
      return true;
    }
  }

  onMount(() => {
    const a = queue.watch(),
      b = head.run();
    const go = () => {
      if (lock) void mediaStart().then(media);
    };
    addEventListener('pointerup', go, { once: true });
    return () => {
      a();
      b();
      removeEventListener('pointerup', go);
      mediaStop();
    };
  });
  // Every operation delivers the whole room, so the song data is a new object each time; clear the
  // lyrics only when the song really changes, otherwise the screen flickers.
  const songId = $derived(song?.id),
    hasLyrics = $derived(!!song?.readiness.lyrics);
  $effect(() => {
    const id = songId;
    chart = null;
    if (!id || !hasLyrics) {
      chartState = 'ok';
      return;
    }
    chartState = 'loading';
    let on = true,
      again: ReturnType<typeof setTimeout> | undefined;
    // Without being signed in it is possible to stay in the room but not to read the lyrics (a
    // guest sign-in expires after a day of disuse), and retrying gives the same result. For other
    // causes, retry after a while.
    const get = () => {
      clearTimeout(again);
      void api.chart(id).then(
        (c) => {
          if (on) {
            chart = c;
            chartState = 'ok';
          }
        },
        (e) => {
          if (!on || chart) return;
          if (e instanceof ApiFail && e.status === 401) {
            chartState = 'signin';
            return;
          }
          chartState = 'failed';
          again = setTimeout(get, 5000);
        },
      );
    };
    get();
    const off = socket.on('song_updated', (m) => {
      if (m.song.id === id) get();
    });
    return () => {
      on = false;
      clearTimeout(again);
      off();
    };
  });
  $effect(() => {
    if (full && !dlg?.open) dlg?.showModal();
    else if (!full) dlg?.close();
  });
  $effect(() => {
    if (!song) full = false;
  });
  $effect(() => {
    void [song, tr?.playing, tr?.rate, tr?.position_ms, whyCut, why];
    untrack(media);
  });

  /** An action the server may refuse: check first, then send. */
  function cut(m: ClientMessage) {
    if (whyCut) {
      toast(whyCut, 'bad');
      return;
    }
    tick();
    room.send(m);
  }
  function act(m: ClientMessage) {
    if (why) {
      toast(why, 'bad');
      return;
    }
    tick();
    room.send(m);
  }
  function tune(m: ClientMessage) {
    if (whyTune) {
      toast(whyTune, 'bad');
      return;
    }
    tick();
    room.send(m);
  }
  function play() {
    if (whyPlay) {
      toast(whyPlay, 'bad');
      return;
    }
    tick();
    room.send({ type: 'play' });
  }
  const toggle = () => (tr?.playing ? tune({ type: 'pause' }) : play()),
    whyToggle = $derived(tr?.playing ? whyTune : whyPlay);
  function seek(v: number) {
    drag = v;
    cut({ type: 'seek', position_ms: v });
    setTimeout(() => (drag = null), 350);
  }
  function media() {
    mediaUpdate(song, !!tr?.playing, room.position(), tr?.rate ?? 1, {
      play,
      pause: () => tune({ type: 'pause' }),
      next: whyCut ? null : () => cut({ type: 'skip' }),
      restart: whyCut ? null : () => cut({ type: 'restart' }),
      seek: whyCut ? null : seek,
    });
  }
  function setEmoji(on: boolean) {
    emoji = on;
    try {
      localStorage.setItem('kara_reactions', on ? '1' : '0');
    } catch {
      /* Ignore */
    }
  }
  function setLock(on: boolean) {
    lock = on;
    try {
      localStorage.setItem('kara_lockscreen', on ? '1' : '0');
    } catch {
      /* Ignore */
    }
    if (on) void mediaStart().then(media);
    else mediaStop();
  }
  function onkeydown(e: KeyboardEvent) {
    if (
      (e.target as Element).closest('input, button, a, select, dialog, [role=radio]') ||
      document.querySelector('dialog[open]')
    )
      return;
    if (e.key === ' ') {
      e.preventDefault();
      toggle();
    } else if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') {
      e.preventDefault();
      seek(Math.max(0, head.ms + (e.key === 'ArrowRight' ? 5000 : -5000)));
    }
  }
  const showEmoji = $derived(emoji && reactionLevel(room.room) !== 'off');
  const calm = () =>
    matchMedia('(prefers-reduced-motion: reduce)').matches ||
    document.documentElement.classList.contains('reduce-motion');
</script>

<svelte:head><title>{t('remote.title')}</title></svelte:head>
<svelte:window {onkeydown} />

{#if !room.room}
  <main class="page">
    {#if room.refused}<Refused />{:else}<Empty title={t('common.loading')} />{/if}
  </main>
{:else}
  <main class={['remote', { idle: !song }]}>
    {#if song}{#key song.id}<div
          class="bg"
          style:background-image={song.cover ? `url("${fileUrl(song.id, song.cover.path)}")` : ''}
          style:background-color={song.color ?? '#1a1a1f'}
        ></div>{/key}
      <div class="shade"></div>{/if}
    <section class="now">
      <header>
        <a class="cut" href="/room">{room.room.name}<span class="num">{room.room.code}</span></a>
        {#if session.phoneMic || rtc.use.phoneMic || room.room.mics.length}<button
            type="button"
            class={['mic', { on: phoneOn }]}
            aria-label={t('remote.mic.open')}
            onclick={() => (micOpen = true)}
          >
            <i style:transform="scaleY({rtc.use.phoneMic ? rtc.level : 0})"
            ></i>{#if rtc.use.phoneMic && !phoneOn}<MicOff size={20} />{:else}<Mic
                size={20}
              />{/if}<span>{t('common.mic')}</span>
          </button>{/if}
        {#if mediaSupported || (song && session.me)}<IconButton
            label={t('remote.more')}
            onclick={() => (more = true)}
          >
            <Ellipsis />
          </IconButton>{/if}
      </header>
      {#if !live}<p class="note" role="status">
          {t('common.offline')}
        </p>{:else if room.room.feedback?.active.length}<p class="note" role="status">
          {t('remote.guard.active')}
        </p>{:else if !stage}<p class="note" role="status">
          {t('remote.no_stage')}
        </p>{:else if why}<p class="note">{why}</p>{/if}

      {#if song && cur && tr}
        {#if chartState === 'signin'}<div class="ly">
            <div class="ask">
              <p class="dim">{t('remote.lyrics_sign_in')}</p>
              <Button href="/login?next=/remote">{t('common.sign_in')}</Button>
            </div>
          </div>
        {:else}<button
            type="button"
            class="ly"
            aria-label={t('remote.lyrics_open')}
            disabled={!lines.length}
            onclick={() => (full = true)}
          >
            {#if lines.length}<Lyrics
                {lines}
                {ms}
                lang={song.lang}
              />{:else if chartState !== 'loading'}<p class="dim">
                {chartState === 'failed'
                  ? t('remote.lyrics_failed')
                  : song.hide_lyrics
                    ? t('order.lyrics.hidden')
                    : t('remote.no_lyrics')}
              </p>{/if}
          </button>{/if}
        {#if rest}<div class="jump">
            <Button onclick={() => cut({ type: 'seek', position_ms: rest.to })}>
              <FastForward size={20} />{t(`common.skip_rest.${rest.kind}`)}
            </Button>
          </div>{/if}
        <div class="ctl">
          {#if turns.length && phase === 'singing'}<Turn
              item={cur}
              {turns}
              ms={head.ms}
              rate={tr.rate}
              playing={tr.playing}
            />{/if}
          <div class="title">
            <h1>{song.title}</h1>
            <p class="dim cut">{song.artist}</p>
            <button
              type="button"
              class="who"
              disabled={together}
              aria-disabled={!!whySing}
              onclick={() => {
                if (whySing) toast(whySing, 'bad');
                else singers = true;
              }}
            >
              <span class="faces">
                {#each cur.singers.slice(0, 5) as s (s.part + (s.profile?.id ?? ''))}<Avatar
                    profile={s.profile}
                    size={28}
                  />{/each}
              </span><span class="cut">
                {t('remote.singing')}
                {cur.singers
                  .map((s) => s.profile?.name)
                  .filter(Boolean)
                  .join(t('common.sep.and')) || t('remote.singers_none')}
              </span>{#if taped.size}<span class="rec">
                  <RecordDot /><span class="cut">
                    {part.length < named.length
                      ? t('queue.record.only', {
                          name: part.map((p) => p.name).join(t('common.sep.and')),
                        })
                      : t('queue.record.now')}
                  </span>
                </span>{/if}
            </button>
            <SingNow />
          </div>
          {#if phase === 'result'}<div class="mid">
              <p role="status">{t('remote.result')}</p>
              <Button variant="primary" onclick={() => cut({ type: 'dismiss_result' })}>
                {t('remote.next_song')}<SkipForward size={20} />
              </Button>
            </div>
          {:else}
            <div class="seek">
              <Slider
                hideLabel
                label={t('remote.seek')}
                value={ms}
                max={song.duration_ms}
                step={500}
                disabled={!!whyCut}
                oninput={(v) => (drag = v)}
                onchange={seek}
              />
              <p class="num dim">
                <span>{clock(ms)}</span>{#if phase === 'ready'}<span role="status">
                    {t('remote.ready')}
                  </span>{/if}<span>{clock(song.duration_ms)}</span>
              </p>
            </div>
            <div class="keys">
              <button
                type="button"
                class="side"
                aria-disabled={!!whyCut}
                onclick={() => cut({ type: 'restart' })}
              >
                <RotateCcw size={26} />{t('common.restart')}
              </button>
              <button
                type="button"
                class="play"
                aria-label={tr.playing ? t('common.pause') : t('common.play')}
                aria-disabled={!!whyToggle}
                onclick={toggle}
              >
                {#if tr.playing}<Pause size={32} fill="currentColor" />{:else}<Play
                    size={32}
                    fill="currentColor"
                  />{/if}
              </button>
              <button
                type="button"
                class="side"
                aria-disabled={!!whyCut}
                onclick={() => cut({ type: 'skip' })}
              >
                <SkipForward size={26} />{t('common.skip')}
              </button>
            </div>
            <div class="tune">
              <div class={{ off: !!whyKey }} inert={!!whyKey}>
                <b>{t('common.key')}</b><Stepper
                  value={tr.key}
                  min={-12}
                  max={12}
                  label={t('common.key')}
                  format={keyText}
                  onchange={(key) => act({ type: 'set_key', key })}
                />
              </div>
              <div class={{ off: !!whyTune }} inert={!!whyTune}>
                <b>{t('common.rate')}</b><Stepper
                  value={tr.rate}
                  min={0.5}
                  max={1.5}
                  step={0.05}
                  label={t('common.rate')}
                  format={(v) => `${Math.round(v * 100)}%`}
                  onchange={(rate) => act({ type: 'set_rate', rate })}
                />
              </div>
            </div>
          {/if}
          <div class={['react', { bare: !showEmoji }]}>
            {#if showEmoji}<React
                why={!live
                  ? t('remote.reason.offline')
                  : canReact(room.room)
                    ? null
                    : t('remote.reason.reactions')}
                onsend={(id) => room.send({ type: 'reaction', emoji: id })}
                onblocked={(w) => toast(w, 'bad')}
              />{/if}<button
              type="button"
              class="q"
              onclick={() => box?.scrollIntoView({ behavior: calm() ? 'auto' : 'smooth' })}
            >
              <ListMusic size={22} /><span class="lb">{t('common.queue')}</span><b class="num">
                {room.queue.length}
              </b>
            </button>
          </div>
          {#if whyTune && !why}<p class="why dim">{whyTune}</p>{:else if whyCut && !why}<p
              class="why dim"
            >
              {whyCut}
            </p>{/if}
        </div>
      {:else}
        <div class="none">
          <h1>{t('remote.idle')}</h1>
          <p class="dim">
            {room.queue.length
              ? t('remote.idle_queue', { n: room.queue.length })
              : t('remote.idle_hint')}
          </p>
          <div class="go">
            {#if room.next}<Button
                variant="primary"
                disabled={!!why}
                onclick={() => act({ type: 'play' })}
              >
                <Play size={20} fill="currentColor" />{t('remote.start_queue')}
              </Button>{/if}<Button variant={room.next ? 'soft' : 'primary'} href="/">
              {t('remote.to_songs')}
            </Button>
          </div>
        </div>
      {/if}
    </section>
    {#if song || room.queue.length}<div class="more">
        <section class="qbox" bind:this={box}>
          <header>
            <h2>{t('common.queue')}</h2>
            <Button href="/" variant="ghost">{t('remote.to_songs')}</Button>
          </header>
          <Queue />
        </section>
        {#if song && !together}<section><Mix disabled={!!whyTune} /></section>{/if}<Mics />
      </div>{/if}
  </main>

  <dialog
    bind:this={dlg}
    class="full"
    aria-label={t('remote.lyrics')}
    onclose={() => (full = false)}
  >
    {#if full && song}<div class="fbg" style:background-color={song.color ?? '#1a1a1f'}></div>
      <div class="fcol">
        <header>
          <IconButton label={t('common.close')} onclick={() => (full = false)}>
            <ChevronDown size={28} />
          </IconButton><span class="cut">
            <b class="cut">{song.title}</b><small class="cut">{song.artist}</small>
          </span><IconButton
            label={tr?.playing ? t('common.pause') : t('common.play')}
            onclick={toggle}
          >
            {#if tr?.playing}<Pause fill="currentColor" />{:else}<Play fill="currentColor" />{/if}
          </IconButton>
        </header>
        <div class="fly">
          <Lyrics {lines} {ms} lang={song.lang} full onseek={whyCut ? undefined : seek} />
        </div>
      </div>{/if}
  </dialog>
{/if}

<Sheet bind:open={micOpen} title={t('remote.mic.title')}>
  <PhoneMic />
  <div class="hostmics"><Mics /><Guard /></div>
</Sheet>
<Sheet bind:open={singers} title={t('remote.singers')}><Singers /></Sheet>
<Sheet bind:open={more} title={t('remote.more')} center>
  {#if song}<div class="wrong">
      <WrongLyrics {song} onpick={() => (more = false)} />
    </div>{/if}{#if reactionLevel(room.room) !== 'off'}<Toggle
      label={t('remote.react_show')}
      hint={t('remote.react_show_hint')}
      checked={emoji}
      onchange={setEmoji}
    />{/if}{#if mediaSupported}<Toggle
      label={t('remote.lockscreen')}
      hint={t('remote.lockscreen_hint')}
      checked={lock}
      onchange={setLock}
    />{/if}
</Sheet>

<style>
  .wrong {
    margin: 0 0 8px calc(-20px * var(--scale));
  }
  .hostmics {
    margin-top: 24px;
    border-top: 1px solid var(--line);
  }
  .hostmics :global(h2) {
    margin: 18px 0 4px;
    font-size: var(--t-lg);
  }
  .remote {
    position: relative;
    min-height: 100%;
    padding: 0 var(--gut) calc(84px + env(safe-area-inset-bottom));
    overflow: clip;
  }
  .bg {
    position: absolute;
    inset: 0 0 auto;
    height: min(62svh, 560px);
    background-size: cover;
    background-position: center;
    -webkit-mask: linear-gradient(#000 45%, transparent);
    mask: linear-gradient(#000 45%, transparent);
    animation: show 0.5s var(--ease);
  }
  @keyframes show {
    from {
      opacity: 0;
    }
  }
  .shade {
    position: absolute;
    inset: 0 0 auto;
    height: min(62svh, 560px);
    background: linear-gradient(
      rgb(6 6 7 / 0.55),
      rgb(6 6 7 / 0.35) 30%,
      rgb(6 6 7 / 0.72) 75%,
      rgb(6 6 7 / 0)
    );
  }
  .now {
    position: relative;
    display: flex;
    flex-direction: column;
    min-height: calc(100svh - 72px - env(safe-area-inset-bottom));
    padding: calc(8px + env(safe-area-inset-top)) 0 12px;
  }
  header {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  header > a {
    flex: 1;
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 44px;
    font-weight: 700;
  }
  header > a span {
    color: var(--ink-2);
    font-weight: 500;
  }
  .mic {
    position: relative;
    display: flex;
    align-items: center;
    gap: 8px;
    height: 44px;
    padding: 0 16px;
    border-radius: 99px;
    background: rgb(255 255 255 / 0.16);
    font-weight: 700;
    overflow: hidden;
  }
  .mic i {
    position: absolute;
    inset: 0;
    background: rgb(255 255 255 / 0.28);
    transform-origin: bottom;
    transition: transform 0.09s linear;
  }
  .mic :global(svg),
  .mic span {
    position: relative;
  }
  .mic.on {
    background: rgb(143 227 176 / 0.3);
  }
  .note {
    margin-top: 8px;
    color: var(--warn);
    font-size: var(--t-sm);
  }
  /*
   * This block's height and the position of the current line must not change with lyric length,
   * otherwise the buttons below jump up and down.
   */
  .ly {
    --tall: 216px;
    position: relative;
    flex: 1;
    min-height: 160px;
    text-align: left;
  }
  .ly:disabled {
    cursor: default;
  }
  .ly > .dim,
  .ly > .ask {
    position: absolute;
    left: 0;
    bottom: 20px;
  }
  .ly > :global(.near) {
    position: absolute;
    inset: auto 0 12px;
    height: min(100% - 20px, var(--tall));
    overflow: hidden;
    -webkit-mask: linear-gradient(#000 calc(100% - 36px), transparent);
    mask: linear-gradient(#000 calc(100% - 36px), transparent);
  }
  .ask {
    display: grid;
    justify-items: start;
    gap: 12px;
  }
  /*
   * Overlaid on the bottom right of the lyrics area and takes no height, so other buttons do not
   * move when it appears.
   */
  .jump {
    position: relative;
    z-index: 1;
    height: 0;
  }
  .jump > :global(*) {
    position: absolute;
    right: 0;
    bottom: 8px;
    background: #2c2c31;
  }
  .title h1 {
    font-size: 24px;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  .who {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 44px;
    max-width: 100%;
    font-size: var(--t-sm);
    font-weight: 700;
  }
  .rec {
    display: flex;
    align-items: center;
    flex: 0 1 auto;
    min-width: 5.5em;
    gap: 6px;
  }
  .faces {
    display: flex;
    flex: none;
  }
  .faces > :global(* + *) {
    margin-left: -8px;
  }
  .seek {
    margin-top: 4px;
  }
  .seek p {
    display: flex;
    justify-content: space-between;
    font-size: 14px;
    margin-top: -4px;
  }
  .keys {
    display: grid;
    grid-template-columns: 1fr auto 1fr;
    align-items: center;
    justify-items: center;
    margin: 8px 0 14px;
  }
  .play {
    display: grid;
    place-items: center;
    width: 72px;
    height: 72px;
    border-radius: 50%;
    background: var(--accent);
    color: var(--on-accent);
    transition: transform 0.18s var(--ease);
  }
  .play:active,
  .side:active {
    transform: scale(0.94);
  }
  .play:focus-visible,
  .side:focus-visible {
    border-radius: 40px;
  }
  .side {
    display: grid;
    justify-items: center;
    gap: 4px;
    min-width: 84px;
    padding: 8px;
    font-size: 14px;
    font-weight: 700;
    transition: transform 0.18s var(--ease);
  }
  [aria-disabled='true'] {
    opacity: 0.4;
  }
  .who:disabled,
  .who[aria-disabled='true'] {
    opacity: 1;
    cursor: default;
  }
  .tune {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 10px;
  }
  .tune > div {
    display: grid;
    gap: 4px;
  }
  .tune b {
    font-size: 14px;
    color: var(--ink-2);
    text-align: center;
  }
  .tune .off {
    opacity: 0.4;
  }
  .react {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 12px 0 0 -8px;
  }
  .react .q {
    display: flex;
    align-items: center;
    flex: none;
    height: 48px;
    gap: 8px;
    margin-left: auto;
    padding: 0 12px;
    border-radius: 99px;
    font-size: 14px;
    font-weight: 700;
    color: var(--ink-2);
  }
  .react .q:hover {
    background: var(--fill);
    color: var(--ink);
  }
  @media (max-width: 479px) {
    .react:not(.bare) .lb {
      display: none;
    }
    .react:not(.bare) .q {
      padding: 0 8px;
    }
  }
  .why {
    font-size: 14px;
    text-align: center;
    margin-top: 6px;
  }
  .mid {
    display: grid;
    justify-items: center;
    gap: 14px;
    padding: 24px 0;
  }
  .none {
    flex: 1;
    display: grid;
    align-content: center;
    justify-items: start;
    gap: 8px;
  }
  .go {
    display: flex;
    gap: 10px;
    margin-top: 14px;
  }
  .more {
    position: relative;
    display: grid;
    gap: 32px;
    margin-top: 20px;
  }
  .more > :global(section) {
    scroll-margin-top: 12px;
    border-top: 1px solid var(--line);
    padding-top: 24px;
  }
  .qbox header {
    justify-content: space-between;
    margin-bottom: 8px;
  }
  .qbox :global(.queue) {
    min-height: 0;
  }
  .qbox :global(.queue > .now) {
    display: none;
  }
  .idle .now {
    min-height: 48dvh;
  }
  .full {
    width: 100vw;
    height: 100dvh;
    max-width: none;
    max-height: none;
    margin: 0;
    padding: 0;
    border: 0;
    background: var(--bg);
    color: inherit;
    overflow: hidden;
  }
  .full[open] {
    animation: up 0.32s var(--ease);
  }
  @keyframes up {
    from {
      transform: translateY(100%);
    }
  }
  .fbg {
    position: absolute;
    inset: 0;
    opacity: 0.38;
  }
  .fcol {
    position: relative;
    height: 100%;
    max-width: 860px;
    margin: 0 auto;
    display: flex;
    flex-direction: column;
    padding: calc(8px + env(safe-area-inset-top)) var(--gut) 0;
  }
  .fcol header span {
    flex: 1;
  }
  .fcol b,
  .fcol small {
    display: block;
  }
  .fcol small {
    font-size: 14px;
    color: var(--ink-2);
  }
  .fly {
    position: relative;
    flex: 1;
  }
  /* On phones, the tabs already include the queue */
  @media (max-width: 759px) {
    .qbox,
    .react .q {
      display: none;
    }
  }
  @media (max-width: 759px) and (max-height: 700px) {
    .play {
      width: 64px;
      height: 64px;
    }
    .react {
      margin-top: 6px;
    }
    .keys {
      margin: 4px 0 8px;
    }
    .ly {
      min-height: 128px;
    }
  }
  @media (min-width: 760px) {
    .remote {
      padding-top: var(--nav-h);
      padding-bottom: 40px;
    }
    .bg,
    .shade {
      height: 100%;
      -webkit-mask: none;
      mask: none;
    }
    .bg {
      position: fixed;
    }
    .shade {
      position: fixed;
      background:
        linear-gradient(90deg, rgb(6 6 7 / 0.5), rgb(6 6 7 / 0.82) 60%),
        linear-gradient(0deg, rgb(6 6 7 / 0.8), transparent 60%);
    }
    .now {
      min-height: calc(100svh - var(--nav-h) - 40px);
    }
    .title h1 {
      font-size: var(--t-xl);
    }
  }
  @media (min-width: 1100px) {
    .remote:not(.idle) {
      display: grid;
      grid-template-columns: minmax(0, 1.1fr) minmax(0, 1fr);
      gap: clamp(48px, 6vw, 120px);
      align-items: start;
    }
    .now {
      position: sticky;
      top: var(--nav-h);
      max-width: 720px;
    }
    .more {
      margin-top: 12px;
    }
    .more section:first-child {
      border: 0;
      padding-top: 0;
    }
    .ly {
      --tall: calc(330px * var(--scale));
    }
    .ly :global(.near .l) {
      font-size: calc(26px * var(--scale));
    }
    .ly :global(.near .l.on) {
      font-size: calc(40px * var(--scale));
    }
    .tune {
      max-width: 420px;
    }
    .react .q {
      display: none;
    }
    .keys {
      max-width: 420px;
    }
  }
  /* Phone held in landscape */
  @media (min-width: 560px) and (max-height: 520px) {
    .jump {
      grid-area: 3 / 1;
      align-self: end;
    }
    .now {
      display: grid;
      grid-template: auto auto minmax(0, 1fr) / 1fr 1fr;
      column-gap: 32px;
      min-height: calc(100svh - var(--nav-h));
      padding: 0 0 8px;
    }
    .now > header {
      grid-area: 1 / 1;
    }
    .note {
      grid-area: 2 / 1;
      margin-top: 0;
    }
    .ly {
      grid-area: 3 / 1;
      min-height: 0;
    }
    .ly > :global(.near) {
      inset: 0 0 auto;
    }
    .ctl {
      grid-area: 1 / 2 / -1;
      align-self: start;
    }
    .none {
      grid-area: 3 / 1 / auto / -1;
    }
    .title h1 {
      font-size: 20px;
      -webkit-line-clamp: 1;
      line-clamp: 1;
    }
    .play {
      width: 60px;
      height: 60px;
    }
    .keys {
      margin: 0 0 6px;
    }
    .react {
      margin-top: 4px;
    }
    .tune b {
      display: none;
    }
    .ly :global(.near .l.on) {
      font-size: 24px;
    }
    .ly :global(.near .l) {
      font-size: 18px;
    }
  }
</style>
