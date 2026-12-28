<!--
  Results of singing together: this song's ranking, tonight's total, listening to the ensemble
  together, then back to the waiting room.
-->
<script lang="ts">
  import {
    ArrowLeft,
    ArrowRight,
    ChevronDown,
    ChevronUp,
    Clapperboard,
    Pause,
    Play,
    RotateCcw,
  } from '@lucide/svelte';
  import { untrack } from 'svelte';
  import { api, fileUrl, type Part, type Performance, type QueueItem } from '@/lib/api';
  import type { Standing } from '@/lib/api/types';
  import { go } from '@/app/router.svelte';
  import { t } from '@/lib/i18n';
  import Emblem from '@/lib/songs/Emblem.svelte';
  import { room } from '@/lib/state/room.svelte';
  import { session } from '@/lib/state/session.svelte';
  import { sound } from '@/lib/state/sound.svelte';
  import { TakeSession } from '@/lib/take/session.svelte';
  import Avatar from '@/lib/ui/Avatar.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Cover from '@/lib/ui/Cover.svelte';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import type { Stage } from '../stage.svelte';
  import Plank from './Plank.svelte';
  import { board } from './rank';
  import './together.css';

  export type Round = {
    item: QueueItem;
    results: Performance[] | null;
    tonight: Standing[];
    round: number;
    until: number;
  };
  let {
    stage,
    round,
    colors,
    onback,
    onleave,
  }: {
    stage: Stage;
    round: Round;
    colors: Record<Part, string>;
    onback: () => void;
    onleave: () => void;
  } = $props();
  const BARS = 84,
    item = $derived(round.item),
    song = $derived(item.song),
    list = $derived(board(round.results ?? [])),
    me = $derived(session.me?.profile.id ?? room.self?.profile?.id),
    next = $derived(room.next),
    art = $derived(song.cover ? fileUrl(song.id, song.cover.path) : null),
    done = $derived(room.room?.phase !== 'result');
  const slot = (p: Performance) =>
      item.singers.find((s) => s.profile && s.profile.id === p.profile_id) ??
      item.singers.find((s) => s.part === p.part),
    name = (p: Performance) => slot(p)?.profile?.name ?? t('room.kind.singer');
  let now = $state(performance.now()),
    bad = $state(false);
  $effect(() => {
    const id = setInterval(() => (now = performance.now()), 250);
    return () => clearInterval(id);
  });
  const left = $derived(Math.max(0, Math.ceil((round.until - now) / 1000)));

  $effect(() => {
    if (round.results?.length) untrack(() => sound.play('result'));
  });

  // ---- Listening to the ensemble together ----
  let take = $state.raw<TakeSession | null>(null),
    looking = $state(false),
    peaks = $state.raw<number[] | null>(null),
    at = $state(0);
  const taped = $derived(
      Math.min(
        round.results?.length || 8,
        item.singers.filter(
          (s) => s.profile && item.record && !item.unrecorded.includes(s.profile.id),
        ).length,
      ),
    ),
    own = $derived(round.results?.find((p) => p.profile_id === me) ?? null),
    playing = $derived(take?.state.playing || take?.state.waiting);
  /**
   * Recordings are uploaded after singing, and each person's speed differs: wait for all of them,
   * up to a while, then play however many have arrived.
   */
  $effect(() => {
    const id = own?.id,
      want = taped;
    if (!id || !want) return;
    let on = true,
      timer: ReturnType<typeof setTimeout>;
    const from = performance.now();
    looking = true;
    const ask = async () => {
      const x = await api.take(id).catch(() => null);
      if (!on) return;
      const late = performance.now() - from > 20_000;
      if (x?.song && x.voices.length && (x.voices.length >= want || late)) {
        looking = false;
        take = new TakeSession(x, id);
        if (!matchMedia('(pointer: coarse)').matches) take.player.load();
        return;
      }
      if (late && performance.now() - from > 45_000) {
        looking = false;
        return;
      }
      timer = setTimeout(ask, 1500);
    };
    void ask();
    return () => {
      on = false;
      clearTimeout(timer);
      untrack(() => {
        take?.dispose();
        take = null;
      });
    };
  });
  $effect(() => {
    const x = take;
    if (!x || !playing) return;
    const id = setInterval(() => {
      peaks ??= x.player.peaks(BARS);
      at = x.seconds ? x.player.position / (x.seconds * 1000 * x.rate) : 0;
    }, 120);
    return () => clearInterval(id);
  });
  function chorus() {
    const x = take;
    if (!x) return;
    if (playing) x.player.pause();
    else x.player.play(at > 0.995 ? 0 : undefined);
  }
  const jump = (e: MouseEvent) => {
    const x = take;
    if (!x?.seconds) return;
    const r = (e.currentTarget as Element).getBoundingClientRect(),
      k = (e.clientX - r.left) / r.width;
    at = k;
    x.player.seek(k * x.seconds * 1000 * x.rate);
  };
  /** While listening, stay here even if the server moves on to the next song. */
  export const busy = () => !!playing;
</script>

<div class="together res" data-skin="round-result">
  {#if art && !bad}<img class="bg" src={art} alt="" onerror={() => (bad = true)} />{/if}<i
    class="dim"
  ></i>
  <header class="top">
    <IconButton label={t('stage.leave')} onclick={onleave}><ArrowLeft /></IconButton>
    <h1 class="cut">{room.room?.name}</h1>
    <span class="soft num">{t('together.song_n', { n: Math.max(1, round.round) })}</span><span
      class="push"
    ></span>{#if stage.adjust && !done}<span class="wide">
        <Button variant="ghost" onclick={() => room.send({ type: 'restart' })}>
          <RotateCcw size={20} />{t('together.again')}
        </Button>
      </span>{/if}{#if own?.recording}<Button
        variant="ghost"
        onclick={() => go(`/results/${own!.id}?export`)}
      >
        <Clapperboard size={20} />{t('together.film')}
      </Button>{/if}
  </header>

  <section class="left">
    <h2>{song.title}</h2>
    <p class="soft sub">
      {#if song.artist}<span class="cut">{song.artist}</span>{/if}<span class="num">
        {t('together.sang', { n: item.singers.length })}
      </span>
    </p>
    {#if round.tonight.length}<h3>{t('together.total')}</h3>
      <ol>
        {#each round.tonight.slice(0, 8) as s (s.profile.id)}{const mv = $derived(
            s.was == null ? 0 : s.was - s.rank,
          )}
          <li
            style:color={s.profile.id === me
              ? colors[item.singers.find((x) => x.profile?.id === me)?.part ?? 'a']
              : undefined}
          >
            <b class="num n">{s.rank}</b><Avatar profile={s.profile} size={34} /><b class="cut who">
              {s.profile.name}
            </b><b class="num">{s.total.toFixed(1)}</b><span class="mv num soft">
              {#if mv > 0}<ChevronUp size={18} aria-hidden="true" /><span aria-hidden="true">
                  {mv}
                </span><span class="sr">
                  {t('together.up', { n: mv })}
                </span>{:else if mv < 0}<ChevronDown size={18} aria-hidden="true" /><span
                  aria-hidden="true"
                >
                  {-mv}
                </span><span class="sr">{t('together.down', { n: -mv })}</span>{/if}
            </span>
          </li>{/each}
      </ol>{/if}
  </section>

  <section class="right">
    <ul style:--n={list.length}>
      {#each list as e, i (e.x.id)}{const p = $derived(e.x)}{const s = $derived(p.score!)}
        <Plank name="round-row" color={colors[slot(p)?.part ?? p.part]}>
          {#snippet mark()}<span class="rk num">{e.rank}</span>{/snippet}
          <span class="name">
            <b class="cut">{name(p)}</b><small class="soft num">
              {#each ['pitch', 'rhythm', 'stability'] as const as k (k)}<span>
                  {t(`together.${k}`)}
                  {Math.round(s.breakdown[k])}
                </span>{/each}
            </small>
          </span>
          <span class="em"><Emblem rank={s.rank} size={i ? 42 : 68} /></span><b class="num pts">
            {s.total.toFixed(2)}
          </b>
        </Plank>{:else}<li class="soft none">
          {t(round.results ? 'together.no_scores' : 'together.saving')}
        </li>{/each}
    </ul>
    {#if taped && own}<div class="chorus">
        <button
          type="button"
          class="play"
          disabled={!take}
          aria-label={t(playing ? 'together.stop' : 'together.chorus')}
          onclick={chorus}
        >
          {#if playing}<Pause size={24} fill="currentColor" />{:else}<Play
              size={24}
              fill="currentColor"
            />{/if}
        </button>
        <div class="lab">
          <b>{t('together.chorus')}</b><small class="soft">
            {take?.state.waiting
              ? t('together.loading', { n: Math.round(take.state.progress * 100) })
              : take
                ? t('together.chorus_hint', { n: take.take.voices.length })
                : looking
                  ? t('together.chorus_wait')
                  : t('together.chorus_none')}
          </small>
        </div>
        {#if take}<button
            type="button"
            class="wave"
            tabindex="-1"
            aria-hidden="true"
            onclick={jump}
          >
            {#each Array(BARS) as _, i (i)}<i
                class={{ past: i / BARS < at }}
                style:height="{12 + 88 * (peaks?.[i] ?? 0)}%"
              ></i>{/each}
          </button>{/if}
      </div>{/if}
  </section>

  <footer class="bar">
    {#if next}<b>{t('together.next_song')}</b><span class="cov">
        <Cover song={next.song} />
      </span><span class="txt">
        <b class="cut">{next.song.title}</b><small class="soft cut">
          {next.requested_by
            ? next.requested_by.id === me
              ? t('together.by_you')
              : t('together.by', { name: next.requested_by.name })
            : next.song.artist}
        </small>
      </span>{:else}<span class="soft">{t('together.no_next')}</span>{/if}
  </footer>
  <div class="big">
    <span data-primary>
      <button type="button" onclick={onback}>
        <ArrowRight size={40} />{t('together.back')}{#if left && !done}<small class="num">
            {t('together.secs', { n: left })}
          </small>{/if}
      </button>
    </span>
  </div>
</div>

<style>
  .dim {
    position: absolute;
    inset: 0;
    background:
      linear-gradient(0deg, rgb(6 6 7 / 0.94) 6%, rgb(6 6 7 / 0.55) 60%, rgb(6 6 7 / 0.65)),
      linear-gradient(90deg, rgb(6 6 7 / 0.94) 26%, rgb(6 6 7 / 0.4) 52%);
  }
  .res {
    display: grid;
    grid-template-columns: minmax(0, 560fr) minmax(0, 900fr);
    gap: calc(88 * var(--u));
    padding: calc(112 * var(--u)) var(--gap) calc(84 * var(--u));
    overflow: hidden;
  }
  section {
    position: relative;
    min-width: 0;
    min-height: 0;
  }
  h2 {
    font-size: calc(64 * var(--u));
    line-height: 1.2;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
    overflow-wrap: anywhere;
  }
  .sub {
    display: flex;
    gap: 1em;
    font-size: calc(20 * var(--u));
    font-weight: 700;
  }
  .sub .num {
    flex: none;
  }
  h3 {
    font-size: calc(20 * var(--u));
    margin: calc(36 * var(--u)) 0 calc(8 * var(--u));
  }
  ol li {
    display: flex;
    align-items: center;
    gap: calc(14 * var(--u));
    height: calc(52 * var(--u));
    font-size: calc(20 * var(--u));
  }
  .n {
    width: calc(22 * var(--u));
  }
  .who {
    flex: 1;
  }
  .mv {
    width: calc(46 * var(--u));
    display: flex;
    align-items: center;
    justify-content: flex-end;
    font-size: var(--t-xs);
  }
  .right {
    display: flex;
    flex-direction: column;
  }
  ul {
    display: grid;
    gap: calc(10 * var(--u));
    align-content: start;
    min-height: 0;
    overflow: auto;
    --row: calc(84 * var(--u));
    --mark: calc(104 * var(--u));
    --mark-size: calc(44 * var(--u));
  }
  ul > :global(li:first-child) {
    --row: calc(168 * var(--u));
    --mark: calc(190 * var(--u));
    --mark-size: calc(92 * var(--u));
  }
  ul > :global(li:nth-child(n + 2)) {
    margin-left: calc(34 * var(--u));
  }
  ul:has(> :global(li:nth-child(6))) {
    --row: calc(66 * var(--u));
    --mark-size: calc(34 * var(--u));
  }
  ul:has(> :global(li:nth-child(6))) > :global(li:first-child) {
    --row: calc(120 * var(--u));
    --mark-size: calc(68 * var(--u));
  }
  ul > :global(li) {
    animation: in 0.5s var(--ease) both;
  }
  ul > :global(li:nth-child(1)) {
    animation-delay: 0.5s;
  }
  ul > :global(li:nth-child(2)) {
    animation-delay: 0.34s;
  }
  ul > :global(li:nth-child(3)) {
    animation-delay: 0.22s;
  }
  ul > :global(li:nth-child(4)) {
    animation-delay: 0.12s;
  }
  @keyframes in {
    from {
      opacity: 0;
      translate: 80px 0;
    }
  }
  :global(.calm-motion) ul > :global(li) {
    animation: none;
  }
  @media (prefers-reduced-motion: reduce) {
    ul > :global(li) {
      animation: none;
    }
  }
  .none {
    padding: 24px 0;
    font-size: calc(24 * var(--u));
    font-weight: 700;
  }
  .name {
    flex: 1;
    min-width: 0;
    line-height: 1.35;
  }
  .name b {
    display: block;
    font-size: calc(22 * var(--u));
    font-weight: 900;
  }
  :global(li:first-child) .name b {
    font-size: calc(34 * var(--u));
  }
  .name small {
    display: flex;
    flex-wrap: wrap;
    gap: 0 1em;
    font-size: var(--t-xs);
  }
  :global(li:first-child) .name small {
    font-size: var(--t);
  }
  .em {
    flex: none;
  }
  .em > :global(svg) {
    height: calc(42 * var(--u));
    width: auto;
  }
  :global(li:first-child) .em > :global(svg) {
    height: calc(68 * var(--u));
  }
  .pts {
    font-weight: 900;
    font-size: calc(30 * var(--u));
    width: calc(122 * var(--u));
    text-align: right;
    line-height: 1;
    flex: none;
  }
  :global(li:first-child) .pts {
    font-size: calc(60 * var(--u));
    width: calc(214 * var(--u));
  }
  .chorus {
    display: flex;
    align-items: center;
    gap: calc(18 * var(--u));
    margin: calc(20 * var(--u)) 0 0 calc(34 * var(--u));
    padding-right: calc(160 * var(--u));
    min-height: calc(60 * var(--u));
  }
  .play {
    width: calc(56 * var(--u));
    height: calc(56 * var(--u));
    border-radius: 50%;
    background: #fff;
    color: #0c0c0f;
    display: grid;
    place-items: center;
    flex: none;
  }
  .play:disabled {
    background: rgb(255 255 255 / 0.28);
  }
  .lab {
    white-space: nowrap;
    line-height: 1.35;
  }
  .lab b,
  .lab small {
    display: block;
  }
  small {
    font-size: var(--t-xs);
  }
  .wave {
    flex: 1;
    min-width: 0;
    height: calc(40 * var(--u));
    display: flex;
    align-items: center;
    gap: 2px;
  }
  .wave i {
    flex: 1;
    min-width: 1px;
    border-radius: 2px;
    background: rgb(255 255 255 / 0.4);
    transition: height 0.3s;
  }
  .wave .past {
    background: #fff;
  }
  .cov {
    width: calc(72 * var(--u));
    height: calc(44 * var(--u));
    border-radius: calc(8 * var(--u));
    overflow: hidden;
    flex: none;
  }
  .cov > :global(span) {
    width: 100% !important;
    height: 100% !important;
    border-radius: 0;
    aspect-ratio: auto;
  }
  .txt {
    min-width: 0;
    line-height: 1.35;
    margin-left: calc(-14 * var(--u));
  }
  .txt b,
  .txt small {
    display: block;
  }
  @media (max-width: 1199px) {
    :global(li:first-child) .pts {
      font-size: calc(42 * var(--u));
      width: calc(150 * var(--u));
    }
    :global(li:first-child) .em > :global(svg) {
      height: calc(52 * var(--u));
    }
    .right ul > :global(li:first-child) {
      --row: calc(120 * var(--u));
      --mark: calc(130 * var(--u));
      --mark-size: calc(64 * var(--u));
    }
  }
  @media (max-width: 899px), (orientation: portrait) {
    .res {
      display: block;
      overflow: auto;
      background: #08080a;
      padding: 200px var(--gap) 170px;
    }
    .bg {
      height: 300px !important;
    }
    .dim {
      height: 302px;
      background: linear-gradient(0deg, #08080a 2%, rgb(8 8 10 / 0.35) 55%, rgb(8 8 10 / 0.55));
    }
    .top {
      left: 8px !important;
      right: 8px !important;
      top: max(8px, env(safe-area-inset-top)) !important;
      gap: 4px !important;
    }
    .top h1 {
      font-size: 17px !important;
    }
    .wide {
      display: none;
    }
    h2 {
      font-size: 32px;
    }
    .sub {
      font-size: 16px;
    }
    h3 {
      font-size: 18px;
      margin: 24px 0 4px;
    }
    .right {
      margin-top: 20px;
    }
    .left {
      display: contents;
    }
    .res {
      display: flex;
      flex-direction: column;
      gap: 0;
    }
    .right {
      order: 1;
      display: block;
      flex: none;
    }
    h2,
    .sub {
      order: 0;
      position: relative;
      flex: none;
    }
    h3,
    ol {
      order: 2;
      position: relative;
      flex: none;
    }
    ol li {
      font-size: 17px;
      height: 48px;
    }
    ul,
    ul:has(> :global(li:nth-child(6))) {
      overflow: visible;
      gap: 8px;
      --row: 68px;
      --mark: 58px;
      --mark-size: 26px;
    }
    ul > :global(li:first-child),
    ul:has(> :global(li:nth-child(6))) > :global(li:first-child) {
      --row: 92px;
      --mark: 76px;
      --mark-size: 44px;
    }
    ul > :global(li:nth-child(n + 2)) {
      margin-left: 0;
    }
    .name b {
      font-size: 17px;
    }
    .name small span:nth-child(3) {
      display: none;
    }
    :global(li:first-child) .name b {
      font-size: 21px;
    }
    .em > :global(svg) {
      height: 30px;
    }
    :global(li:first-child) .em > :global(svg) {
      height: 38px;
    }
    .pts {
      font-size: 20px;
      width: 72px;
    }
    :global(li:first-child) .pts {
      font-size: 28px;
      width: 92px;
    }
    .chorus {
      margin: 16px 0 0;
      padding: 0;
      gap: 14px;
    }
    .play {
      width: 52px;
      height: 52px;
    }
    .bar {
      position: fixed !important;
      height: auto !important;
      padding: 10px 20px calc(80px + env(safe-area-inset-bottom)) !important;
      background: linear-gradient(0deg, #08080a 70%, rgb(8 8 10 / 0.96)) !important;
      z-index: 2;
      gap: 12px !important;
      white-space: normal !important;
    }
    .txt {
      margin: 0;
    }
    .big {
      z-index: 3;
      position: fixed !important;
      left: 20px;
      right: 20px !important;
      bottom: calc(14px + env(safe-area-inset-bottom)) !important;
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
    .big :global(svg) {
      width: 24px !important;
      height: 24px !important;
    }
  }
</style>
