<script lang="ts">
  import { Flame, Heart, Pencil } from '@lucide/svelte';
  import {
    api,
    ApiFail,
    type Badge,
    type ErrorCode,
    type Performance,
    type Profile,
    type ProfileStats,
  } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { session } from '@/lib/state/session.svelte';
  import { socket } from '@/lib/state/socket';
  import { glide } from '@/lib/ui/motion';
  import Current from '@/lib/scene/Current.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import { markOf } from '@/lib/ui/card/color';
  import { patternUrl } from '@/lib/ui/card/pattern';
  import Level from '@/lib/songs/Level.svelte';
  import Cover from '@/lib/ui/Cover.svelte';
  import Empty from '@/lib/ui/Empty.svelte';
  import { errorText } from '@/lib/api/error';
  import { toast } from '@/lib/state/toast.svelte';
  import { ago, noteName } from '@/lib/ui/format';
  import ProfileCard from '@/lib/ui/ProfileCard.svelte';
  import Abilities from './Abilities.svelte';
  import Badges from './Badges.svelte';
  import Editor from './Editor.svelte';
  import Piano from './Piano.svelte';
  import Prefs from './Prefs.svelte';
  import Row from './Row.svelte';
  import { songOf, wantSongs } from './songs.svelte';
  import { bestPerSong, recentAverages } from './stats';
  import Confirm from '../settings/Confirm.svelte';
  import Weekly from './Weekly.svelte';

  let { params }: { params: Record<string, string> } = $props();
  const id = $derived(params.id ?? session.me?.profile.id ?? null),
    mine = $derived(!!id && id === session.me?.profile.id);
  let other = $state.raw<Profile | null>(null),
    stats = $state.raw<ProfileStats | null>(null),
    perfs = $state.raw<Performance[]>([]),
    badges = $state.raw<Badge[]>([]),
    phase = $state<'load' | 'ok' | ErrorCode>('load'),
    hidden = $state(false),
    editing = $state(false),
    recentN = $state(6),
    bestN = $state(6),
    favN = $state(12);
  const p = $derived(mine ? session.me!.profile : other),
    best = $derived(bestPerSong(perfs)),
    recentAvg = $derived(recentAverages(perfs)),
    favs = $derived(mine ? session.me!.favorites : []);
  const time = $derived.by(() => {
    const h = (stats?.sing_time_ms ?? 0) / 36e5;
    return h >= 1
      ? t('profile.page.hours', { n: h >= 10 ? Math.round(h) : h.toFixed(1) })
      : t('profile.page.minutes', { n: Math.round(h * 60) });
  });

  async function load(who: string, own: boolean) {
    phase = 'load';
    hidden = false;
    stats = null;
    perfs = [];
    badges = [];
    editing = false;
    try {
      other = own ? null : await api.profile(who);
      if (who !== id) return;
      const r = await Promise.all([api.stats(who), api.performances(who), api.badges(who)]).catch(
        (e) => {
          if (e instanceof ApiFail && e.code === 'forbidden') {
            hidden = true;
            return null;
          }
          throw e;
        },
      );
      if (who !== id) return;
      if (r) [stats, perfs, badges] = r;
      phase = 'ok';
    } catch (e) {
      if (who === id) phase = e instanceof ApiFail ? e.code : 'internal';
    }
  }
  $effect(() => {
    if (id) void load(id, mine);
  });
  // A new score or badge arrives while the page is open: update the numbers without clearing the
  // screen or interrupting editing.
  let later: ReturnType<typeof setTimeout> | undefined;
  function renew(who: string) {
    clearTimeout(later);
    later = setTimeout(() => {
      if (who !== id || phase !== 'ok' || hidden) return;
      Promise.all([api.stats(who), api.performances(who), api.badges(who)]).then(
        (r) => {
          if (who === id) [stats, perfs, badges] = r;
        },
        () => {},
      );
    }, 300);
  }
  $effect(() => {
    const off = [
      socket.on('badge_earned', (m) => {
        if (m.profile.id === id) renew(m.profile.id);
      }),
      socket.on('result', (m) => {
        if (id && m.performances.some((x) => x.profile_id === id)) renew(id);
      }),
    ];
    return () => {
      off.forEach((f) => f());
      clearTimeout(later);
    };
  });
  $effect(() =>
    wantSongs(
      [...perfs.slice(0, recentN), ...best.slice(0, bestN)]
        .map((x) => x.song_id)
        .concat(favs.slice(0, favN), p?.card.favorite_song ?? []),
    ),
  );
  let pin = $state(false);
  const fails = $derived(session.me?.failed_logins?.count ? session.me.failed_logins : null);
  async function seen() {
    try {
      const x = await api.patchMe({ failed_logins_seen: true });
      if (session.me) session.me.failed_logins = x.failed_logins ?? null;
    } catch (e) {
      toast(errorText(e), 'bad');
    }
  }
  // Deleting a score: the singer or the owner.
  const canDelete = $derived(mine || session.isOwner);
  let asking = $state(false),
    target = $state.raw<Performance | null>(null);
  const drop = (x: Performance) =>
    canDelete
      ? () => {
          target = x;
          asking = true;
        }
      : undefined;
  async function remove(x: Performance) {
    try {
      await api.deletePerformance(x.id);
    } catch (e) {
      if (!(e instanceof ApiFail && e.code === 'not_found')) {
        toast(errorText(e), 'bad');
        return;
      }
    }
    perfs = perfs.filter((y) => y.id !== x.id);
    toast(t('profile.result.removed'));
    if (id) renew(id);
  }
  const loved = $derived(p?.card.favorite_song ? songOf(p.card.favorite_song) : null);
</script>

<svelte:head><title>{p?.name ?? t('profile.title')}</title></svelte:head>

{#if !id}<main class="page">
    <Empty title={t('profile.page.need_login')} hint={t('profile.page.need_login_hint')}>
      <Button variant="primary" href="/login">{t('common.sign_in')}</Button>
    </Empty>
  </main>
{:else if !p}<main class="page">
    {#if phase !== 'load'}<Empty
        title={phase === 'not_found' ? t('profile.not_found') : t('profile.load_failed')}
        hint={phase === 'not_found' ? undefined : t(`error.${phase === 'ok' ? 'internal' : phase}`)}
      >
        {#if phase !== 'not_found'}<Button onclick={() => load(id, mine)}>
            {t('common.retry')}
          </Button>{/if}
      </Empty>{/if}
  </main>
{:else}
  <main style:--me={markOf(p.card.color)}>
    <div
      class={['banner', { photo: p.banner, quiet: editing }]}
      aria-hidden="true"
      style:background-image="url('{p.banner ??
        patternUrl(p.card.pattern, p.card.color, p.id, 4)}')"
    ></div>
    {#if editing && mine}<div class="wrap edit">
        <Editor
          me={p}
          {badges}
          ondone={() => {
            editing = false;
            scrollTo(0, 0);
          }}
        />
      </div>
    {:else}
      <header class="wrap">
        <ProfileCard profile={p} layout="banner" size="lg" />
        <div class="intro">
          <h1 class="sr">{p.name}</h1>
          {#if stats}<div class="xp">
              <p>
                <b>{t('profile.level', { n: p.level })}</b><span class="num">
                  {t('profile.xp', { n: Math.max(0, Math.round(stats.xp_next_level - stats.xp)) })}
                </span>
              </p>
              <span
                class="track"
                role="progressbar"
                aria-label={t('profile.level', { n: p.level })}
                aria-valuemin="0"
                aria-valuemax={stats.xp_next_level}
                aria-valuenow={stats.xp}
              >
                <i style:width="{Math.min(100, (stats.xp / (stats.xp_next_level || 1)) * 100)}%"
                ></i>
              </span>
            </div>
            {#if stats.songs_sung}<p class="facts num">
                <span>{t('profile.page.songs', { n: stats.songs_sung })}</span><span>
                  {t('profile.page.unique', { n: stats.unique_songs })}
                </span><span>{time}</span>{#if stats.average_score}<span>
                    {t('profile.page.average', { n: stats.average_score.toFixed(1) })}
                  </span>{/if}{#if stats.streak_days > 1}<span>
                    <Flame size={17} />{t('profile.page.streak', { n: stats.streak_days })}
                  </span>{/if}
              </p>{/if}{/if}
          {#if p.bio}<p class="bio">{p.bio}</p>{/if}
          {#if loved}<a class="love" href="/songs/{loved.id}">
              <Heart size={17} fill="currentColor" aria-label={t('profile.page.favorite')} /><span
                class="cut"
              >
                {loved.title}　{loved.artist}
              </span>
            </a>{/if}
          {#if mine}<div class="act">
              <Button
                onclick={() => {
                  editing = true;
                  scrollTo({ top: 0 });
                }}
              >
                <Pencil size={18} />{t('profile.page.edit')}
              </Button><Button
                variant="ghost"
                onclick={() =>
                  document.getElementById('prefs')?.scrollIntoView({ behavior: glide() })}
              >
                {t('profile.page.settings')}
              </Button>
            </div>
            {#if session.isOwner}<div class="scene"><Current /></div>{/if}{/if}
        </div>
      </header>

      <div class="wrap body">
        {#if mine && session.isPending}<section class="guest">
            <div>
              <h2>{t('profile.pending.title')}</h2>
              <p class="dim">{t('profile.pending.text')}</p>
            </div>
          </section>{/if}
        {#if mine && fails}<section class="guest">
            <div>
              <h2>{t('profile.safety.failed')}</h2>
              <p class="dim">
                {t('profile.safety.failed_text', { n: fails.count, t: ago(fails.last_at) })}
              </p>
            </div>
            <div class="act">
              <Button onclick={() => (pin = true)}>{t('profile.singer.pin_change')}</Button><Button
                variant="ghost"
                onclick={seen}
              >
                {t('profile.safety.seen')}
              </Button>
            </div>
          </section>{/if}
        {#if mine && session.me?.pin_weak}<section class="guest">
            <div>
              <h2>{t('profile.safety.weak')}</h2>
              <p class="dim">{t('profile.safety.weak_text')}</p>
            </div>
            <Button variant="primary" onclick={() => (pin = true)}>
              {t('profile.singer.pin_change')}
            </Button>
          </section>{/if}
        {#if mine && session.isGuest && !session.isPending}<section class="guest">
            <div>
              <h2>{t('profile.page.guest_title')}</h2>
              <p class="dim">{t('profile.page.guest_text')}</p>
            </div>
            <Button variant="primary" href="/login?convert=1&next=/me">
              {t('profile.page.guest_do')}
            </Button>
          </section>{/if}
        {#if hidden}<Empty title={t('profile.private')} />
        {:else if phase === 'load'}<div
            class="wait"
            role="status"
            aria-label={t('common.loading')}
          ></div>
        {:else if phase !== 'ok'}<Empty title={t('profile.load_failed')} hint={t(`error.${phase}`)}>
            <Button onclick={() => load(id, mine)}>{t('common.retry')}</Button>
          </Empty>
        {:else if stats}
          {#if perfs.length}
            <section class="two">
              <div>
                <h2>{t('profile.page.recent')}</h2>
                <ul class="rows">
                  {#each perfs.slice(0, recentN) as x (x.id)}<Row p={x} ondelete={drop(x)} />{/each}
                </ul>
                {#if perfs.length > recentN}<div class="more">
                    <Button variant="ghost" onclick={() => (recentN += 20)}>
                      {t('profile.page.more')}
                    </Button>
                  </div>{/if}
              </div>
              {#if best.length}<div>
                  <h2>{t('profile.page.best')}</h2>
                  <ul class="rows">
                    {#each best.slice(0, bestN) as x (x.id)}<Row p={x} ondelete={drop(x)} />{/each}
                  </ul>
                  {#if best.length > bestN}<div class="more">
                      <Button variant="ghost" onclick={() => (bestN += 20)}>
                        {t('profile.page.more')}
                      </Button>
                    </div>{/if}
                </div>{/if}
            </section>
            <section class="two">
              <div>
                <h2>{t('profile.page.range')}</h2>
                {#if stats.range}<Piano range={stats.range} />
                  <p class="rt">
                    <b>
                      {t('profile.page.range_ok', {
                        a: noteName(stats.range.p10),
                        b: noteName(stats.range.p90),
                      })}
                    </b><span class="dim">
                      {t('profile.page.range_semi', {
                        n: Math.round(stats.range.p90 - stats.range.p10),
                      })}
                    </span>
                  </p>
                  <p class="dim">
                    {t('profile.page.range_full', {
                      a: noteName(stats.range.low),
                      b: noteName(stats.range.high),
                    })}
                  </p>
                  {#if mine}<p class="dim">{t('profile.page.range_key')}</p>{/if}{:else}<p
                    class="dim"
                  >
                    {t('profile.page.range_none')}
                  </p>{/if}
              </div>
              {#if stats.averages}<div>
                  <h2>{t('profile.page.ability')}</h2>
                  <Abilities avg={stats.averages} recent={recentAvg} />
                </div>{/if}
            </section>
            <section class="two">
              <div>
                <h2>{t('profile.page.weekly')}</h2>
                <Weekly weekly={stats.weekly} />
              </div>
              {#if stats.top_artists.length}{const top = $derived(
                  Math.max(...stats.top_artists.map((a) => a.count)),
                )}
                <div>
                  <h2>{t('profile.page.artists')}</h2>
                  <ol class="art">
                    {#each stats.top_artists as a (a.name)}<li>
                        <a href="/?q={encodeURIComponent(a.name)}">
                          <span class="cut">{a.name}</span><span class="num">
                            {t('profile.page.times', { n: a.count })}
                          </span><i style:width="{(a.count / top) * 100}%"></i>
                        </a>
                      </li>{/each}
                  </ol>
                </div>{/if}
            </section>
          {:else}<section class="none">
              <Empty title={t('profile.page.empty')} hint={t('profile.page.empty_hint')}>
                {#if mine}<Button variant="primary" href="/">{t('common.go_songs')}</Button>{/if}
              </Empty>
            </section>{/if}
          {#if badges.length}<section>
              <h2>{t('profile.page.badges')}</h2>
              <Badges {badges} />
            </section>{/if}
        {/if}
        {#if mine}
          <section>
            <h2>{t('profile.page.favorites')}</h2>
            {#if favs.length}<ul class="favs">
                {#each favs.slice(0, favN) as f (f)}{const s = $derived(songOf(f))}{#if s}<li>
                      <a href="/songs/{s.id}">
                        <Cover song={s} wide /><b class="cut">{s.title}</b><small>
                          <span class="cut">{s.artist}</span><Level song={s} />
                        </small>
                      </a>
                    </li>{/if}{/each}
              </ul>
              {#if favs.length > favN}<div class="more">
                  <Button variant="ghost" onclick={() => (favN += 24)}>
                    {t('profile.page.more')}
                  </Button>
                </div>{/if}{:else}<p class="dim">{t('profile.page.no_favorites')}</p>{/if}
          </section>
          <section id="prefs" style:scroll-margin-top="calc(var(--nav-h) + 24px)">
            <h2>{t('profile.page.settings')}</h2>
            <Prefs me={session.me!} bind:open={pin} />
          </section>
        {/if}
      </div>
    {/if}
  </main>
  <Confirm
    bind:open={asking}
    title={t('profile.result.remove_ask', { title: target?.song_title ?? '' })}
    hint={t('profile.result.remove_hint')}
    action={t('common.delete')}
    onyes={() => {
      if (target) void remove(target);
    }}
  />
{/if}

<style>
  main {
    position: relative;
    isolation: isolate;
    padding-bottom: calc(var(--bar-h) + 64px);
    min-height: 100dvh;
  }
  .wrap {
    max-width: calc(1280px * var(--scale) + var(--gut) * 2);
    margin: 0 auto;
    padding-inline: var(--gut);
  }
  .banner {
    position: absolute;
    z-index: -1;
    inset: 0 0 auto;
    height: clamp(380px, 58dvh, 900px);
    background-size: cover;
    background-position: center;
    opacity: 0.2;
    -webkit-mask: linear-gradient(#000 40%, transparent);
    mask: linear-gradient(#000 40%, transparent);
  }
  .photo {
    opacity: 0.5;
  }
  .quiet {
    opacity: 0.16;
  }
  header {
    display: grid;
    grid-template-columns: minmax(0, calc(640px * var(--scale))) minmax(280px, 1fr);
    align-items: center;
    gap: clamp(28px, 4.5vw, 72px);
    padding-top: calc(var(--nav-h) + clamp(32px, 8dvh, 96px));
  }
  header :global(.card) {
    width: 100%;
    box-shadow: 0 24px 60px rgb(0 0 0 / 0.45);
  }
  .intro {
    display: grid;
    gap: 14px;
    justify-items: start;
    text-shadow: 0 1px 14px rgb(0 0 0 / 0.7);
  }
  .xp {
    width: 100%;
    max-width: 440px;
  }
  .xp p {
    display: flex;
    justify-content: space-between;
    align-items: baseline;
    margin-bottom: 8px;
  }
  .xp b {
    font-size: var(--t-lg);
    font-weight: 900;
  }
  .xp span {
    color: var(--ink-2);
  }
  .track {
    display: block;
    height: 6px;
    border-radius: 3px;
    background: var(--fill-3);
    overflow: hidden;
  }
  .track i {
    display: block;
    height: 100%;
    border-radius: 3px;
    background: var(--me);
  }
  .facts {
    display: flex;
    flex-wrap: wrap;
    gap: 4px 20px;
    color: var(--ink);
  }
  .facts span,
  .love {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .bio {
    max-width: 56ch;
    color: rgb(255 255 255 / 0.84);
    overflow-wrap: anywhere;
    white-space: pre-line;
  }
  .love {
    max-width: 100%;
    font-weight: 700;
    min-height: 44px;
    margin: -6px 0;
  }
  .act {
    display: flex;
    gap: 8px;
    margin-top: 6px;
  }
  .scene {
    display: none;
  }
  @media (max-width: 759px) {
    .scene {
      display: block;
    }
  }
  .edit {
    padding-top: calc(var(--nav-h) + 48px);
  }
  .body {
    padding-top: clamp(48px, 8dvh, 88px);
  }
  section + section {
    margin-top: 56px;
    padding-top: 48px;
    border-top: 1px solid var(--line);
  }
  h2 {
    margin-bottom: 18px;
  }
  .two {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 56px clamp(40px, 6vw, 96px);
  }
  .more {
    margin: 8px 0 0 -20px;
  }
  .rt {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 4px 14px;
    margin-top: 16px;
  }
  .rt b {
    font-size: var(--t-lg);
  }
  .none > :global(div) {
    min-height: 26vh;
  }
  .wait {
    min-height: 60vh;
  }
  .guest {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 24px 48px;
  }
  .guest h2 {
    margin-bottom: 6px;
  }
  .guest p {
    max-width: 62ch;
  }
  .art {
    display: grid;
    gap: 6px;
  }
  .art a {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    gap: 6px 16px;
    padding: 7px 0;
    font-weight: 700;
  }
  .art a:hover {
    color: var(--me);
  }
  .art .num {
    color: var(--ink-2);
    font-weight: 500;
  }
  .art i {
    grid-column: 1 / -1;
    height: 8px;
    border-radius: 0 4px 4px 0;
    background: var(--me);
  }
  .favs {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(calc(180px * var(--scale)), 1fr));
    gap: 24px 18px;
  }
  .favs b,
  .favs small {
    display: block;
  }
  .favs b {
    font-weight: 700;
    margin-top: 8px;
  }
  .favs small {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 10px;
    font-size: var(--t-xs);
    color: var(--ink-2);
  }
  .favs small :global(b) {
    margin: 0;
    font-size: 16px;
    font-weight: 900;
  }
  @media (max-width: 899px) {
    header {
      grid-template-columns: minmax(0, 1fr);
      gap: 22px;
      padding-top: calc(28px + var(--top));
    }
    .banner {
      height: 330px;
    }
    .two {
      grid-template-columns: minmax(0, 1fr);
      gap: 48px;
    }
    .guest {
      flex-direction: column;
      align-items: flex-start;
    }
    main {
      padding-bottom: calc(var(--bar-h) + 120px + env(safe-area-inset-bottom));
    }
    .favs {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
    section + section {
      margin-top: 44px;
      padding-top: 36px;
    }
  }
</style>
