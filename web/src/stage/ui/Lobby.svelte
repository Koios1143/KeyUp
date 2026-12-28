<!--
  Waiting room of an online room: what the song is, who will sing, and whether each person is ready.
  The countdown starts when everyone is.
-->
<script lang="ts">
  import {
    ArrowLeft,
    Check,
    Crown,
    Eye,
    Headphones,
    Hourglass,
    Mic,
    MicOff,
    Minus,
    Plus,
    Settings2,
    SkipForward,
    UserPlus,
    X,
  } from '@lucide/svelte';
  import { api, fileUrl, type Member, type VocalRange } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { suggestKey } from '@/lib/state/keyfit';
  import { untrack } from 'svelte';
  import { room } from '@/lib/state/room.svelte';
  import { sound } from '@/lib/state/sound.svelte';
  import { session } from '@/lib/state/session.svelte';
  import { socket } from '@/lib/state/socket';
  import { difficulty, levelText } from '@/lib/songs/level';
  import Avatar from '@/lib/ui/Avatar.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Cover from '@/lib/ui/Cover.svelte';
  import { clock, keyText } from '@/lib/ui/format';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import Toggle from '@/lib/ui/Toggle.svelte';
  import type { Part } from '@/lib/api/types';
  import type { Stage } from '../stage.svelte';
  import { face, lineup, spectators, stateOf, unready } from './lobby';
  import Meter from './Meter.svelte';
  import Plank from './Plank.svelte';
  import './together.css';

  /**
   * `early`: you came back from the result screen first while others are still looking, so the next
   * song cannot be prepared yet.
   */
  let {
    stage,
    colors,
    early = false,
    onleave,
    onmic,
    onsongs,
    oninvite,
    onroom,
  }: {
    stage: Stage;
    colors: Record<Part, string>;
    early?: boolean;
    onleave: () => void;
    onmic: () => void;
    onsongs: () => void;
    oninvite: () => void;
    onroom: () => void;
  } = $props();
  const MAX = 8;
  const r = $derived(room.room!),
    item = $derived(early ? room.next : room.current),
    song = $derived(item?.song),
    me = $derived(room.self),
    open = $derived(!early && r.phase === 'ready' && !!item);
  const singers = $derived(lineup(r, open)),
    watchers = $derived(spectators(r, singers)),
    left = $derived(unready(singers)),
    waiting = $derived(
      singers.filter((p) => !left.includes(p) && (p.member?.loaded ?? 0) < 100).length,
    ),
    upNext = $derived(room.queue.filter((x) => x !== item)),
    mine = $derived(!!item?.requested_by && item.requested_by.id === me?.profile?.id);
  const host = $derived(stage.adjust),
    level = $derived(song && difficulty(song)),
    key = $derived(room.transport?.key ?? 0),
    art = $derived(song?.cover ? fileUrl(song.id, song.cover.path) : null),
    long = $derived(
      [...(song?.title ?? '')].reduce((n, c) => n + (c.charCodeAt(0) > 0x2e7f ? 2 : 1), 0) > 22,
    );
  let now = $state(socket.now()),
    bad = $state(false),
    range = $state.raw<VocalRange | null>(null);
  $effect(() => {
    if (r.starts_at == null) return;
    now = socket.now();
    const id = setInterval(() => (now = socket.now()), 100);
    return () => clearInterval(id);
  });
  $effect(() => {
    void art;
    bad = false;
  });
  $effect(() => {
    const id = me?.profile?.id;
    if (id)
      api
        .stats(id)
        .then((s) => (range = s?.range ?? null))
        .catch(() => {});
  });
  // The cover and title carried over from the song page land here.
  $effect(() => {
    const id = song?.id;
    if (id) dispatchEvent(new CustomEvent('kara:ready-shown', { detail: { song_id: id } }));
  });
  const count = $derived(
      r.starts_at == null ? null : Math.max(1, Math.ceil((r.starts_at - now) / 1000)),
    ),
    tip = $derived(stage.watching ? null : suggestKey(song?.range, range));
  /** One sound per second for the last three seconds (the skin's sound effect). */
  const beep = $derived(count !== null && count <= 3 ? count : 0);
  $effect(() => {
    if (beep) untrack(() => sound.play('countdown'));
  });
  const mic = $derived(stage.st.mics[0]),
    db = $derived(stage.levels[0]?.db),
    heard = $derived(
      mic?.status !== 'on'
        ? null
        : db === undefined || db < -50
          ? 'mic_quiet'
          : db > -4
            ? 'mic_loud'
            : 'mic_ok',
    );
  const tell = (x: { ready?: boolean; watching?: boolean }) =>
    room.send({ type: 'set_member', mic: null, order: null, latency_ms: null, ...x });
  async function ready() {
    if (me?.ready) {
      tell({ ready: false });
      return;
    }
    await stage.unlock();
    tell({ ready: true });
  }
  /** Watchers must press once too before the browser will produce sound. */
  function watch(on: boolean) {
    void stage.allowSound();
    tell({ watching: on });
  }
  const setKey = (k: number) => room.send({ type: 'set_key', key: Math.max(-12, Math.min(12, k)) });
  const recordable = $derived(
      open &&
        !stage.watching &&
        !!me?.profile &&
        session.info?.features.recording !== false &&
        (!song?.temporary || r.party.keep_requests),
    ),
    recorded = $derived(!!item?.record && !item.unrecorded.includes(me?.profile?.id ?? ''));
  /**
   * The room host may be the person holding a phone as remote, so the crown goes on the device they
   * sing on
   */
  const boss = $derived(r.members.find((m) => m.id === r.host)?.profile?.id);
  const keyOf = (k: number) => (k ? t('together.key', { key: keyText(k) }) : keyText(0));
  const name = (m: Member | null | undefined) => m?.profile?.name ?? t('room.kind.singer'),
    score = (m: Member | null | undefined) =>
      r.tonight.find((x) => x.profile.id === m?.profile?.id);
</script>

{#snippet keys()}
  {#if song && !stage.watching}
    <div class="key">
      <span class="step" role="group" aria-label={t('common.key')}>
        <button
          type="button"
          aria-label={t('stage.dock.key_down')}
          disabled={key <= -12}
          onclick={() => setKey(key - 1)}
        >
          <Minus size={20} />
        </button><span class="v num">
          <output>{keyOf(key)}</output>{#each [0, -12] as k (k)}<i aria-hidden="true">{keyOf(k)}</i>
          {/each}
        </span><button
          type="button"
          aria-label={t('stage.dock.key_up')}
          disabled={key >= 12}
          onclick={() => setKey(key + 1)}
        >
          <Plus size={20} />
        </button>
      </span>
      <span class="soft note">
        <span class="own">{t('together.key_own')}</span>{#if tip && tip !== key}<button
            type="button"
            class="tip"
            onclick={() => setKey(tip)}
          >
            {t('together.suggest', { key: keyText(tip) })}
          </button>{/if}
      </span>
      {#if open && (host || mine)}<IconButton
          label={t('together.skip')}
          onclick={() => room.send({ type: 'skip' })}
        >
          <SkipForward />
        </IconButton>{/if}
    </div>
  {/if}
{/snippet}

<div class="together lobby" data-skin="lobby">
  {#if art && !bad}<img class="bg" src={art} alt="" onerror={() => (bad = true)} />{/if}<i
    class="dim"
  ></i>
  <header class="top">
    <IconButton label={t('stage.leave')} onclick={onleave}><ArrowLeft /></IconButton>
    <h1 class="cut">{r.name}</h1>
    <span class="soft num code">{t('room.code')} {r.code}</span><span class="push"></span><span
      class="wide"
    >
      <Button onclick={oninvite}><UserPlus size={20} />{t('together.invite')}</Button>
    </span><span class="slim">
      <IconButton label={t('together.invite')} onclick={oninvite}><UserPlus /></IconButton>
    </span><span class="wide">
      <Button variant="ghost" onclick={onroom}>
        <Settings2 size={20} />{t('together.settings')}
      </Button>
    </span><span class="slim">
      <IconButton label={t('together.settings')} onclick={onroom}><Settings2 /></IconButton>
    </span>
  </header>

  <section class="song">
    {#if song && item}
      <p class="soft by">
        {t('together.nth', {
          n: early ? r.round + 1 : Math.max(1, r.round),
        })}{#if item.requested_by}<span>
            {mine ? t('together.by_you') : t('together.by', { name: item.requested_by.name })}
          </span>{/if}
      </p>
      <h2 class={{ long }}>{song.title}</h2>
      <p class="artist cut">{song.artist}</p>
      <p class="facts soft num">
        {#if song.lang !== 'unknown'}<span>{t(`common.lang.${song.lang}`)}</span>{/if}<span>
          {clock(song.duration_ms)}
        </span>{#if song.bpm}<span class="own">{Math.round(song.bpm)} BPM</span>{/if}{#if level}<b
            style:color="rgb({levelText(song.difficulty ?? 1).join(' ')})"
          >
            {t('songs.difficulty')}
            {level.text}
          </b>{/if}
      </p>
      {@render keys()}
      {#if recordable}<div class="rec">
          <Toggle
            label={t('together.record')}
            hint={t('together.record_hint')}
            checked={recorded}
            onchange={(on) => room.send({ type: 'set_record', item_id: item!.id, on })}
          />
        </div>{/if}
    {:else}<h2>{t('together.empty')}</h2>
      <p class="soft hint">{t('together.empty_hint')}</p>
      <div class="first">
        <span data-primary>
          <Button variant="primary" onclick={onsongs}><Plus size={20} />{t('together.add')}</Button>
        </span>
      </div>{/if}
  </section>

  <section class="who">
    <header>
      <h3>
        {t('together.singing')}<span class="num">
          {t('together.people', { n: singers.length })}
        </span>
      </h3>
      <span class="soft">{t('together.about')}</span>
    </header>
    <ul>
      {#each singers as p, i (p.member?.id ?? i)}{const m = $derived(p.member)}{const s = $derived(
          open ? stateOf(p) : null,
        )}{const total = $derived(score(m))}
        <Plank name="lobby-member" color={colors[p.part]} load={typeof s === 'number' ? s : null}>
          {#snippet mark()}{#if m?.profile?.avatar}<img
                src={m.profile.avatar}
                alt=""
              />{:else}{face(name(m))}{/if}{/snippet}
          <span class="name">
            <b>
              <span class="cut">
                {name(m)}
              </span>{#if m && (m.id === r.host || (m.profile && m.profile.id === boss))}<Crown
                  size={18}
                  aria-label={t('together.host')}
                />{/if}{#if m?.id === room.memberId}<em>{t('together.you')}</em>{/if}
            </b><small class="soft num">
              {#if total}<span class="own">
                  {t('together.tonight', { n: total.total.toFixed(1) })}
                </span>{/if}<span class={{ slim: open || !!total }}>{keyOf(m?.key ?? 0)}</span>
            </small>
          </span>
          {#if open}<span class="k soft num">{keyOf(m?.key ?? 0)}</span>
            <span class={['st num', { ok: s === 'ready' }]}>
              {#if s === 'ready'}<Check size={20} aria-hidden="true" />{/if}{typeof s === 'number'
                ? t('together.loading', { n: s })
                : t(`together.${s!}`)}
            </span>{/if}
        </Plank>
      {:else}<li class="none soft">{t('together.nobody')}</li>{/each}
    </ul>
    <div class="aud">
      {#if watchers.length}<Eye size={20} aria-hidden="true" /><b class="num">
          {t('together.watchers', { n: watchers.length })}
        </b><span class="faces">
          {#each watchers.slice(0, 5) as m (m.id)}<Avatar profile={m.profile} size={28} />{/each}
        </span><span class="soft cut own">
          {watchers.map(name).join(t('common.sep.and'))}
        </span>{/if}<span class="push"></span>
      {#if me && me.kind !== 'viewer'}<span class="wide">
          {#if me.watching}<Button
              variant="ghost"
              disabled={singers.length >= MAX}
              onclick={() => watch(false)}
            >
              <Mic size={20} />{t('together.sing')}
            </Button>{:else}<Button variant="ghost" onclick={() => watch(true)}>
              {t('together.watch')}
            </Button>{/if}
        </span>{/if}
    </div>
  </section>

  <section class="queue">
    <header>
      <h3>{t('together.next')}</h3>
      <span class="push"></span><Button variant="ghost" onclick={onsongs}>
        <Plus size={20} />{t('together.add')}
      </Button>
    </header>
    {#if upNext.length}<ol>
        {#each upNext.slice(0, 3) as x (x.id)}<li>
            <span class="cov"><Cover song={x.song} /></span><span class="txt">
              <b class="cut">{x.song.title}</b><small class="cut soft">{x.song.artist}</small>
            </span>{#if x.requested_by}<Avatar profile={x.requested_by} size={28} />{/if}
          </li>{/each}
      </ol>
      {#if upNext.length > 3}<p class="soft num more">
          {t('together.more', { n: upNext.length - 3 })}
        </p>{/if}{:else}<p class="soft more">{t('together.none_next')}</p>{/if}
  </section>

  <footer class="bar">
    {#if me && !stage.watching && !me.watching && me.kind !== 'viewer' && stage.micAllowed}
      {#if heard}<button type="button" class="mic" onclick={onmic}>
          <Mic size={20} aria-hidden="true" /><Meter {db} label={t('common.mic')} /><span
            class="soft own"
          >
            {t(`together.${heard}`)}
          </span>
        </button>
      {:else}<Button onclick={() => (stage.micDenied ? onmic() : void stage.unlock())}>
          <MicOff size={20} />{t(stage.micDenied ? 'together.mic_blocked' : 'together.mic_ask')}
        </Button>{/if}
      <span class="phones soft">
        <Headphones size={20} aria-hidden="true" />{t('together.headphones')}
      </span>
    {/if}
    <span class="push"></span>
    {#if open && host && count === null && left.length && left.length < singers.length}<span
        class="force"
      >
        <Button
          variant="ghost"
          title={t('together.force_hint')}
          onclick={() => room.send({ type: 'play' })}
        >
          {t('together.force')}
        </Button>
      </span>{/if}
    <b class="num say" role="status">
      {#if early}{t(
          'together.others',
        )}{:else if !open || !singers.length}{''}{:else if left.length}{t(
          me?.watching ? 'together.watching_wait' : 'together.waiting',
          { n: left.length },
        )}{:else if waiting}{t('together.load_wait', { n: waiting })}{:else}{t(
          'together.starting',
        )}{/if}
    </b>
  </footer>
  {#if open && me && me.kind !== 'viewer'}
    <div class="big">
      {#if count !== null}<button
          type="button"
          class="on"
          aria-label={t('together.undo')}
          onclick={() => (me.watching ? undefined : tell({ ready: false }))}
        >
          {#key count}<b class="num">{count}</b>{/key}<small>
            {t(me.watching ? 'together.count' : 'together.undo')}
          </small>
        </button>
      {:else if me.watching}<button
          type="button"
          class="on"
          disabled={singers.length >= MAX}
          title={singers.length >= MAX ? t('together.full', { n: MAX }) : undefined}
          onclick={() => watch(false)}
        >
          <Mic size={40} />{t('together.sing')}
        </button>
      {:else}<span data-primary>
          <button type="button" class={{ on: me.ready }} aria-pressed={me.ready} onclick={ready}>
            {#if me.ready}<X size={40} />{t('together.undo')}{:else}<Check size={40} />{t(
                'together.go',
              )}{/if}
          </button>
        </span>{/if}
    </div>
    <span class="swap">
      {#if !me.watching}<Button variant="ghost" wide onclick={() => watch(true)}>
          {t('together.watch')}
        </Button>{/if}
    </span>
  {:else if early}<div class="big">
      <button type="button" disabled><Hourglass size={40} />{t('together.go')}</button>
    </div>{/if}
</div>

<style>
  .dim {
    position: absolute;
    inset: 0;
    background:
      linear-gradient(0deg, rgb(6 6 7 / 0.94) 4%, rgb(6 6 7 / 0.5) 46%, rgb(6 6 7 / 0.45)),
      linear-gradient(
        90deg,
        rgb(6 6 7 / 0.95) 14%,
        rgb(6 6 7 / 0.86) 26%,
        rgb(6 6 7 / 0.15) 48%,
        rgb(6 6 7 / 0.5)
      );
  }
  .lobby {
    display: grid;
    grid-template: 'song who' auto 'queue who' minmax(0, 1fr) / minmax(0, 660fr) minmax(0, 740fr);
    gap: calc(26 * var(--u)) calc(96 * var(--u));
    padding: calc(108 * var(--u)) var(--gap) calc(84 * var(--u));
    overflow: hidden;
  }
  section {
    position: relative;
    min-width: 0;
  }
  .song {
    grid-area: song;
  }
  .who {
    grid-area: who;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .queue {
    grid-area: queue;
    max-width: calc(560 * var(--u));
    min-height: 0;
    overflow: hidden;
  }
  .slim {
    display: none;
  }
  .by {
    font-weight: 700;
    display: flex;
    gap: 1em;
  }
  h2 {
    font-size: calc(84 * var(--u));
    line-height: 1.16;
    margin-top: calc(4 * var(--u));
    overflow-wrap: anywhere;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
    padding-bottom: 0.06em;
    view-transition-name: song-title;
  }
  h2.long {
    font-size: calc(52 * var(--u));
  }
  .artist {
    font-size: calc(24 * var(--u));
    font-weight: 700;
    margin-top: calc(4 * var(--u));
  }
  .hint {
    font-size: var(--t-lg);
    margin-top: calc(8 * var(--u));
  }
  .first {
    margin-top: calc(24 * var(--u));
  }
  .facts {
    display: flex;
    flex-wrap: wrap;
    gap: 0 calc(20 * var(--u));
    margin-top: calc(12 * var(--u));
    font-weight: 700;
  }
  .facts b {
    font-weight: 900;
  }
  .key {
    display: flex;
    align-items: center;
    gap: calc(14 * var(--u));
    margin-top: calc(24 * var(--u));
    min-height: var(--ctl);
  }
  .rec {
    max-width: calc(420 * var(--u));
    margin-top: calc(6 * var(--u));
  }
  .step {
    display: inline-flex;
    align-items: center;
    border-radius: 99px;
    background: rgb(255 255 255 / 0.13);
    font-weight: 700;
    flex: none;
  }
  .step button {
    width: var(--ctl);
    height: var(--ctl);
    display: grid;
    place-items: center;
    border-radius: 50%;
  }
  .step button:hover {
    background: rgb(255 255 255 / 0.12);
  }
  .step button:disabled {
    opacity: 0.35;
  }
  /* Room for the widest key, so + and − do not move while the key changes. */
  .v {
    display: grid;
    justify-items: center;
    min-width: calc(72 * var(--u));
  }
  .v > i {
    visibility: hidden;
    height: 0;
    font-style: normal;
  }
  .note {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 0 0.8em;
    min-width: 0;
  }
  .tip {
    font-weight: 700;
    color: #fff;
    text-decoration: underline;
    text-underline-offset: 4px;
    min-height: 32px;
  }
  section > header {
    display: flex;
    align-items: center;
    min-height: var(--ctl);
  }
  h3 {
    font-size: calc(20 * var(--u));
  }
  h3 span {
    margin-left: 0.8em;
  }
  .who > header {
    justify-content: space-between;
    gap: 20px;
    padding-left: calc(18 * var(--u));
  }
  .who ul {
    display: grid;
    gap: calc(10 * var(--u));
    margin-top: calc(8 * var(--u));
    align-content: start;
    min-height: 0;
    overflow: auto;
  }
  .who ul > :global(li:nth-child(2)) {
    margin-left: calc(14 * var(--u));
  }
  .who ul > :global(li:nth-child(3)) {
    margin-left: calc(28 * var(--u));
  }
  .who ul > :global(li:nth-child(4)) {
    margin-left: calc(42 * var(--u));
  }
  .who ul > :global(li:nth-child(n + 5)) {
    margin-left: calc(56 * var(--u));
  }
  .who ul:has(> :global(li:nth-child(6))) {
    --row: calc(70 * var(--u));
    --mark: calc(88 * var(--u));
    --mark-size: calc(32 * var(--u));
  }
  .who ul:has(> :global(li:nth-child(7))) {
    --row: calc(62 * var(--u));
    gap: calc(7 * var(--u));
  }
  .none {
    padding: 20px;
  }
  .name {
    flex: 1;
    min-width: 0;
    line-height: 1.35;
  }
  .name b {
    display: flex;
    align-items: center;
    gap: 0.45em;
    font-size: calc(22 * var(--u));
    font-weight: 900;
  }
  .name b :global(svg) {
    color: #e9c46a;
    flex: none;
  }
  em {
    font-style: normal;
    font-size: var(--t-xs);
    font-weight: 700;
    color: rgb(255 255 255 / 0.84);
    flex: none;
  }
  .name small {
    display: flex;
    gap: 0.8em;
    font-size: var(--t-xs);
  }
  .k {
    width: calc(104 * var(--u));
    font-weight: 700;
    flex: none;
    white-space: nowrap;
  }
  .st {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 0.4em;
    min-width: calc(140 * var(--u));
    font-weight: 700;
    color: rgb(255 255 255 / 0.76);
    white-space: nowrap;
    flex: none;
  }
  .ok {
    color: #fff;
  }
  .aud {
    display: flex;
    align-items: center;
    gap: calc(12 * var(--u));
    min-height: var(--ctl);
    margin: calc(8 * var(--u)) 0 0 calc(56 * var(--u));
    padding-right: calc(140 * var(--u));
    min-width: 0;
  }
  .faces {
    display: flex;
    flex: none;
  }
  .faces > :global(* + *) {
    margin-left: -8px;
  }
  ol {
    display: grid;
  }
  .queue li {
    display: flex;
    align-items: center;
    gap: calc(14 * var(--u));
    height: calc(58 * var(--u));
  }
  .cov {
    width: calc(78 * var(--u));
    height: calc(46 * var(--u));
    border-radius: calc(8 * var(--u));
    overflow: hidden;
    flex: none;
    display: block;
  }
  .cov > :global(span) {
    width: 100% !important;
    height: 100% !important;
    border-radius: 0;
    aspect-ratio: auto;
  }
  .txt {
    flex: 1;
    min-width: 0;
    line-height: 1.35;
  }
  .txt b,
  .txt small {
    display: block;
  }
  small {
    font-size: var(--t-xs);
  }
  .more {
    font-size: var(--t-sm);
    padding: 4px 0;
  }
  .mic {
    display: flex;
    align-items: center;
    gap: calc(12 * var(--u));
    min-height: var(--ctl);
    font-weight: 500;
  }
  .mic > :global([role='meter']) {
    width: calc(120 * var(--u));
  }
  .phones {
    display: flex;
    align-items: center;
    gap: calc(10 * var(--u));
    min-width: 0;
  }
  .swap {
    display: none;
  }
  .big b {
    animation: tick 0.3s var(--ease);
  }
  @keyframes tick {
    from {
      transform: scale(1.35);
      opacity: 0.2;
    }
  }
  .lobby > :is(.song, .queue, .who) {
    animation: in 0.55s var(--ease) both;
  }
  .who {
    animation-delay: 0.08s !important;
  }
  .queue {
    animation-delay: 0.14s !important;
  }
  @keyframes in {
    from {
      opacity: 0;
      translate: 40px 0;
    }
  }
  :global(.calm-motion) .lobby > * {
    animation: none !important;
  }
  @media (prefers-reduced-motion: reduce) {
    .lobby > *,
    .big b {
      animation: none !important;
    }
  }
  @media (max-width: 1199px) {
    .phones {
      display: none;
    }
  }
  /* Phone: cover on top, members below, and the ready button fixed at the bottom. */
  @media (max-width: 899px), (orientation: portrait) {
    .bg {
      height: calc(330 * var(--u)) !important;
      object-position: 50% 20% !important;
    }
    .dim {
      height: calc(332 * var(--u));
      background: linear-gradient(0deg, #08080a 2%, rgb(8 8 10 / 0.35) 55%, rgb(8 8 10 / 0.55));
    }
    .lobby {
      display: block;
      overflow: auto;
      background: #08080a;
      padding: calc(150 * var(--u)) var(--gap) 190px;
    }
    .top {
      position: absolute;
      left: 8px !important;
      right: 8px !important;
      top: max(8px, env(safe-area-inset-top)) !important;
      gap: 4px !important;
    }
    .top h1 {
      font-size: 17px !important;
    }
    .wide,
    .code,
    .own,
    .k,
    .phones {
      display: none;
    }
    .slim {
      display: inline;
    }
    h2,
    h2.long {
      font-size: 36px;
    }
    h2.long {
      font-size: 28px;
    }
    .artist {
      font-size: 17px;
    }
    .key {
      margin-top: 14px;
    }
    .who {
      margin-top: 18px;
      --row: 64px;
      --mark: 58px;
      --mark-size: 22px;
    }
    .who > header {
      padding: 0;
    }
    .who ul {
      overflow: visible;
      gap: 8px;
    }
    .who ul > :global(li) {
      margin-left: 0 !important;
    }
    .name b {
      font-size: 17px;
    }
    .st {
      min-width: 0;
      font-size: 14px;
    }
    .aud {
      margin: 8px 0 0;
      padding: 0;
    }
    .queue {
      max-width: none;
      margin-top: 22px;
    }
    .queue li {
      height: 60px;
    }
    .cov {
      width: 72px;
      height: 44px;
      border-radius: 8px;
    }
    .bar {
      position: fixed !important;
      height: auto !important;
      padding: 10px 20px calc(126px + env(safe-area-inset-bottom)) !important;
      background: linear-gradient(0deg, #08080a 70%, rgb(8 8 10 / 0.96)) !important;
      gap: 12px !important;
      font-size: 14px;
    }
    .say {
      font-size: 14px;
    }
    .mic > :global([role='meter']) {
      width: 72px;
    }
    .big {
      position: fixed !important;
      left: 20px;
      right: 20px !important;
      bottom: calc(66px + env(safe-area-inset-bottom)) !important;
    }
    .big button {
      width: 100% !important;
      height: 56px !important;
      border-radius: 99px !important;
      display: flex !important;
      align-items: center;
      justify-content: center;
      gap: 10px !important;
      font-size: 18px !important;
    }
    .big b {
      font-size: 28px !important;
    }
    .big :global(svg) {
      width: 24px !important;
      height: 24px !important;
    }
    .swap {
      display: block;
      position: fixed;
      left: 20px;
      right: 20px;
      bottom: calc(12px + env(safe-area-inset-bottom));
    }
  }
</style>
