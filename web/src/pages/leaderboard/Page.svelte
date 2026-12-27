<script lang="ts">
  import { askAdd } from '@/app/queue/ask.svelte';
  import {
    api,
    ApiFail,
    fileUrl,
    type ErrorCode,
    type Performance,
    type Profile,
    type Song,
  } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { canQueue } from '@/lib/playlists';
  import { session } from '@/lib/state/session.svelte';
  import Avatar from '@/lib/ui/Avatar.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import { badgeName } from '@/lib/ui/card/badges';
  import { markOf } from '@/lib/ui/card/color';
  import Empty from '@/lib/ui/Empty.svelte';
  import { ago } from '@/lib/ui/format';
  import ProfileCard from '@/lib/ui/ProfileCard.svelte';
  import Rank from '@/lib/ui/Rank.svelte';
  import Segmented from '@/lib/ui/Segmented.svelte';
  import { addSong } from '../remote/add';
  import AddButton from '../remote/AddButton.svelte';
  import { board, gapAbove, monthStart, pool } from './ranking';

  let { params }: { params: Record<string, string> } = $props();
  const id = $derived(params.id),
    myId = $derived(session.me?.profile.id ?? null);
  let song = $state.raw<Song | null>(null),
    all = $state.raw<Performance[]>([]),
    month = $state.raw<Performance[] | null>(null),
    people = $state.raw<Map<string, Profile>>(new Map()),
    phase = $state<'load' | 'ok' | ErrorCode>('load'),
    monthPhase = $state<'idle' | 'load' | 'ok' | 'fail'>('idle'),
    period = $state<'all' | 'month'>('all');
  const list = $derived(board(period === 'all' ? all : (month ?? []))),
    mine = $derived(list.find((x) => x.perf.profile_id === myId) ?? null),
    gap = $derived(gapAbove(list, myId)),
    simple = $derived(song?.mode === 'simple'),
    waiting = $derived(period === 'month' && monthPhase !== 'ok');

  async function load(sid: string) {
    phase = 'load';
    song = null;
    all = [];
    month = null;
    monthPhase = 'idle';
    period = 'all';
    try {
      const [s, l] = await Promise.all([api.song(sid), api.leaderboard(sid)]);
      const ids = [...new Set(l.flatMap((x) => x.profile_id ?? []))],
        got = await pool(ids, 8, (x) => api.profile(x));
      if (sid !== id) return;
      people = new Map(got.flatMap((x) => (x ? [[x.id, x] as const] : [])));
      song = s;
      all = l;
      phase = 'ok';
    } catch (e) {
      if (sid === id) phase = e instanceof ApiFail ? e.code : 'internal';
    }
  }
  // The server leaderboard has only all-time bests. This month's scores are compiled from the
  // performance records of everyone on the board: those not on the overall board have no monthly
  // score either.
  async function loadMonth(sid: string) {
    monthPhase = 'load';
    const from = monthStart(new Date()),
      ids = [...new Set(all.flatMap((x) => x.profile_id ?? []))],
      got = await pool(ids, 6, (x) => api.performances(x));
    if (sid !== id) return;
    if (ids.length && got.every((x) => !x)) {
      monthPhase = 'fail';
      return;
    }
    month = [...all, ...got.flatMap((x) => x ?? [])].filter(
      (x) => x.song_id === sid && x.sung_at >= from,
    );
    monthPhase = 'ok';
  }
  /**
   * With no songs queued and a stage open, a request starts right away. Otherwise the same as
   * requesting from the song page.
   */
  $effect(() => {
    void load(id);
  });
  $effect(() => {
    if (period === 'month' && monthPhase === 'idle' && phase === 'ok') void loadMonth(id);
  });
</script>

<svelte:head>
  <title>{song ? `${song.title} ${t('profile.ranking.title')}` : t('profile.ranking.title')}</title>
</svelte:head>

{#if !song}<main class="page">
    {#if phase !== 'load' && phase !== 'ok'}<Empty
        title={phase === 'not_found' ? t('error.not_found') : t('profile.load_failed')}
        hint={phase === 'not_found' ? undefined : t(`error.${phase}`)}
      >
        {#if phase === 'not_found'}<Button href="/">
            {t('common.go_songs')}
          </Button>{:else if phase === 'unauthorized'}<Button variant="primary" href="/login">
            {t('common.sign_in')}
          </Button>{:else}<Button onclick={() => load(id)}>{t('common.retry')}</Button>{/if}
      </Empty>{/if}
  </main>
{:else}
  <main>
    <div
      class="bg"
      aria-hidden="true"
      style:background-image={song.cover ? `url("${fileUrl(song.id, song.cover.path)}")` : ''}
      style:background-color={song.color ?? '#1b1b20'}
    ></div>
    <header>
      <div class="tt">
        <h1><a href="/songs/{song.id}">{song.title}</a></h1>
        <p>{song.artist}</p>
      </div>
      <AddButton
        disabled={!canQueue(song)}
        onclick={() => {
          const s = song!;
          askAdd.want(s, {}, (who) => addSong(s, who));
        }}
      />
    </header>
    <div class="bar">
      <h2>{t('profile.ranking.title')}</h2>
      {#if !simple}<Segmented
          label={t('profile.ranking.title')}
          options={[
            { value: 'all', label: t('profile.ranking.all') },
            { value: 'month', label: t('profile.ranking.month') },
          ]}
          bind:value={period}
        />{/if}
      {#if !waiting && list.length}<p class="you num">
          {#if mine}<b>
              {t('profile.ranking.mine')}　{t('profile.ranking.mine_n', { n: mine.place })}
            </b>{#if gap}<span>
                {t('profile.ranking.mine_gap', { n: gap.place, gap: gap.gap.toFixed(2) })}
              </span>{/if}{:else if myId}<span>{t('profile.ranking.not_yet')}</span>{/if}
        </p>{/if}
    </div>

    {#if simple && !list.length}<Empty
        title={t('profile.ranking.simple')}
        hint={t('profile.ranking.simple_hint')}
      />
    {:else if waiting}{#if monthPhase === 'fail'}<Empty title={t('profile.ranking.month_failed')}>
          <Button onclick={() => loadMonth(id)}>{t('common.retry')}</Button>
        </Empty>{:else}<p class="load" role="status">{t('common.loading')}</p>{/if}
    {:else if !list.length}<Empty
        title={t(period === 'month' ? 'profile.ranking.empty_month' : 'profile.ranking.empty')}
        hint={t('profile.ranking.empty_hint')}
      />
    {:else}
      <ol>
        {#each list as { perf, place } (perf.id)}{const p = $derived(
              people.get(perf.profile_id ?? ''),
            ),
            me = $derived(perf.profile_id === myId),
            top = $derived(place <= 3 && !!p)}
          <li
            class={[top ? `top p${place}` : 'row', { me }]}
            style:--me={markOf(p?.card.color ?? '#9ccaff')}
            aria-current={me ? 'true' : undefined}
          >
            <span class="n num" aria-label={t('profile.ranking.mine_n', { n: place })}>
              {place}
            </span>
            <a class="who" href={me ? '/me' : `/u/${perf.profile_id}`} aria-label={p?.name}>
              {#if top && p}<ProfileCard
                  profile={p}
                  layout="banner"
                  size="md"
                />{:else}{#if p}<Avatar profile={p} size={44} />{/if}<span class="nm">
                  <b>
                    {p?.name ?? t('profile.result.singer_gone')}
                  </b>{#if badgeName(p?.title)}<small>{badgeName(p?.title)}</small>{/if}
                </span>{/if}
            </a>
            <a class="sc num" href="/results/{perf.id}">
              <span>
                <Rank rank={perf.score!.rank} size={0} /><b>{perf.score!.total.toFixed(2)}</b>
              </span><small>
                {#if me}<em>{t('profile.ranking.you')}</em>{/if}{ago(perf.sung_at)}
              </small>
            </a>
          </li>{/each}
      </ol>
      <p class="note">
        {t('profile.ranking.count', { n: list.length })}　{t('profile.ranking.best_note')}
      </p>
    {/if}
  </main>
{/if}

<style>
  main {
    position: relative;
    isolation: isolate;
    min-height: 100dvh;
    max-width: calc(1280px * var(--scale) + var(--gut) * 2);
    margin: 0 auto;
    padding: calc(var(--nav-h) + clamp(28px, 6dvh, 72px)) var(--gut) calc(var(--bar-h) + 64px);
  }
  .bg {
    position: absolute;
    z-index: -1;
    top: 0;
    left: 50%;
    width: 100vw;
    height: clamp(380px, 60dvh, 900px);
    transform: translateX(-50%);
    background-size: cover;
    background-position: center;
    opacity: 0.36;
    -webkit-mask: linear-gradient(#000 20%, transparent);
    mask: linear-gradient(#000 20%, transparent);
  }
  header {
    display: flex;
    align-items: end;
    justify-content: space-between;
    gap: 24px 40px;
  }
  .tt {
    min-width: 0;
    text-shadow: 0 1px 16px rgb(0 0 0 / 0.55);
  }
  h1 {
    font-size: clamp(30px, calc(3.6vw * var(--scale)), calc(60px * var(--scale)));
    letter-spacing: -0.02em;
    overflow-wrap: anywhere;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
    padding-bottom: 0.06em;
  }
  h1 a:hover {
    text-decoration: underline;
    text-decoration-thickness: 3px;
    text-underline-offset: 6px;
  }
  .tt p {
    margin-top: 6px;
    font-size: calc(22px * var(--scale));
    font-weight: 700;
  }
  header > :global(:last-child) {
    flex: none;
  }
  .bar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 12px 20px;
    margin: 44px 0 20px;
  }
  .bar h2 {
    margin: 0;
  }
  .you {
    margin-left: auto;
    display: flex;
    flex-wrap: wrap;
    gap: 2px 16px;
  }
  .you span {
    color: var(--ink-2);
  }
  .load {
    padding: 60px 0;
    color: var(--ink-2);
  }
  li {
    display: grid;
    grid-template-columns: calc(76px * var(--scale)) minmax(0, 1fr) auto;
    align-items: center;
    gap: 0 20px;
  }
  .n {
    font-weight: 900;
    line-height: 1;
  }
  a {
    border-radius: 12px;
  }
  .top {
    padding: 9px 0;
  }
  .top .who {
    width: 100%;
    max-width: var(--cw);
  }
  .top :global(.card) {
    width: 100%;
  }
  .p1 {
    --cw: calc(620px * var(--scale));
    --s: calc(60px * var(--scale));
  }
  .p2 {
    --cw: calc(520px * var(--scale));
    --s: calc(46px * var(--scale));
  }
  .p3 {
    --cw: calc(440px * var(--scale));
    --s: calc(38px * var(--scale));
  }
  .top .n {
    font-size: calc(var(--s) * 1.25);
    letter-spacing: -0.04em;
  }
  .row {
    --s: calc(24px * var(--scale));
    padding: 10px 0;
    border-top: 1px solid var(--line);
  }
  .top + .row {
    margin-top: 18px;
  }
  .row .n {
    font-size: calc(22px * var(--scale));
    color: var(--ink-2);
  }
  .row .who {
    display: flex;
    align-items: center;
    gap: 14px;
    min-width: 0;
  }
  .nm {
    min-width: 0;
  }
  .nm b {
    display: block;
    font-weight: 700;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .row .who:hover .nm b {
    text-decoration: underline;
    text-underline-offset: 4px;
  }
  small {
    font-size: var(--t-xs);
    color: var(--ink-2);
  }
  .sc {
    display: grid;
    justify-items: end;
    gap: 6px;
    min-height: 44px;
    align-content: center;
  }
  .sc span {
    display: flex;
    align-items: baseline;
    gap: 0.3em;
    font-size: var(--s);
    line-height: 1;
    letter-spacing: -0.02em;
  }
  .sc span b {
    font-weight: 900;
  }
  .sc :global(span b:first-child) {
    font-size: 0.62em !important;
  }
  .sc:hover span b:last-child {
    text-decoration: underline;
    text-decoration-thickness: 2px;
    text-underline-offset: 6px;
  }
  .me {
    position: relative;
  }
  .me::before {
    content: '';
    position: absolute;
    z-index: -1;
    inset: 0 calc(var(--gut) * -0.5);
    background: linear-gradient(
      90deg,
      color-mix(in oklab, var(--me) 20%, transparent),
      transparent 75%
    );
    border-radius: 12px;
  }
  .me .n {
    color: var(--me);
  }
  em {
    font-style: normal;
    font-weight: 700;
    color: var(--ink);
    margin-right: 10px;
  }
  .note {
    margin-top: 24px;
    font-size: var(--t-sm);
    color: var(--ink-2);
  }
  @media (max-width: 899px) {
    main {
      padding: calc(32px + var(--top)) var(--gut)
        calc(var(--bar-h) + 120px + env(safe-area-inset-bottom));
    }
    header {
      flex-direction: column;
      align-items: start;
    }
    .bar {
      margin-top: 32px;
    }
    .you {
      margin-left: 0;
      width: 100%;
    }
    li {
      grid-template-columns: 34px minmax(0, 1fr) auto;
      gap: 0 10px;
    }
    .top {
      grid-template-columns: 34px minmax(0, 1fr);
      gap: 8px 10px;
      padding: 12px 0;
    }
    .p1 {
      --s: 34px;
    }
    .p2 {
      --s: 28px;
    }
    .p3 {
      --s: 24px;
    }
    .top .n {
      grid-row: 1 / 3;
      align-self: start;
      padding-top: 8px;
    }
    .top .sc {
      grid-column: 2;
      display: flex;
      align-items: baseline;
      justify-content: space-between;
      min-height: 32px;
    }
    .row {
      --s: 20px;
    }
  }
</style>
