<script lang="ts">
  import {
    Clapperboard,
    Download,
    Headphones,
    LibraryBig,
    LogOut,
    RotateCcw,
    SkipForward,
  } from '@lucide/svelte';
  import { go } from '@/app/router.svelte';
  import { mayHear } from '@/lib/take/hear';
  import { api, type LineScore, type Performance } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { untrack } from 'svelte';
  import { room } from '@/lib/state/room.svelte';
  import { sound } from '@/lib/state/sound.svelte';
  import { trial } from '@/lib/state/trial';
  import Button from '@/lib/ui/Button.svelte';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import { badgeText } from '@/lib/ui/card/badges';
  import BadgeMark from '@/lib/ui/card/BadgeMark.svelte';
  import ProfileCard from '@/lib/ui/ProfileCard.svelte';
  import Rank from '@/lib/ui/Rank.svelte';
  import { keepSong, mayKeep } from '@/pages/import/keep';
  import { MIN_COVERAGE } from '@/pages/leaderboard/ranking';
  import WrongLyrics from '@/pages/song/WrongLyrics.svelte';
  import type { Stage } from '../stage.svelte';
  let { stage, onleave }: { stage: Stage; onleave: () => void } = $props();
  const all = $derived((stage.results ?? []).filter((p) => p.score)),
    joined = $derived(stage.joined && all.length > 1),
    list = $derived(joined ? all.slice(0, 1) : all),
    KEYS = ['pitch', 'stability', 'expression', 'rhythm', 'long_tone', 'technique'] as const,
    COUNT_MS = 1500;
  let picked = $state(0),
    start = $state(0),
    now = $state(0),
    stay = $state(false),
    before = $state.raw<number | null>(null),
    place = $state<number | null>(null),
    known = $state(false);
  const p = $derived<Performance | undefined>(list[Math.min(picked, list.length - 1)]),
    s = $derived(p?.score),
    still =
      matchMedia('(prefers-reduced-motion: reduce)').matches ||
      document.documentElement.classList.contains('reduce-motion');
  const k = $derived(still ? 1 : 1 - (1 - Math.min(1, Math.max(0, now - start) / COUNT_MS)) ** 4),
    left = $derived(Math.ceil((stage.resultMs - (now - stage.resultAt)) / 1000)),
    counting = $derived(stage.autoplay && !stay && !!room.next && left > 0);
  $effect(() => {
    void p?.id;
    start = now = performance.now();
    let raf = requestAnimationFrame(function f(n) {
      now = n;
      if (n - start < COUNT_MS + 50) raf = requestAnimationFrame(f);
    });
    const id = setInterval(() => (now = performance.now()), 250);
    return () => {
      cancelAnimationFrame(raf);
      clearInterval(id);
    };
  });
  // One sound when the score appears; on a new record, another once the score has counted up and
  // the rank appears. The score id changes once after saving, and the sound must not play again.
  const some = $derived(all.length > 0),
    record = $derived(all.some((x) => x.personal_best));
  $effect(() => {
    if (some && stage.role !== 'mirror') untrack(() => sound.play('result'));
  });
  $effect(() => {
    if (!record || stage.role === 'mirror') return;
    const id = setTimeout(() => sound.play('rank_up'), still ? 300 : 1150);
    return () => clearTimeout(id);
  });
  const profile = (x: Performance) =>
      stage.singers.find((v) => v.profile?.id === x.profile_id || v.part === x.part)?.profile ??
      null,
    usable = $derived((s?.coverage ?? 1) >= MIN_COVERAGE),
    badges = $derived(
      stage.badges
        .filter((x) => x.profile === p?.profile_id)
        .map((x) => ({ id: x.badge.id, ...badgeText(x.badge) })),
    );
  // Compare with earlier scores; show nothing if they cannot be found.
  $effect(() => {
    const x = p;
    before = null;
    place = null;
    known = false;
    if (!x?.score) return;
    const total = x.score.total;
    void api
      .leaderboard(x.song_id)
      .then((b) => {
        if (p?.id !== x.id) return;
        const others = b.filter(
          (y) => y.id !== x.id && !(y.profile_id && y.profile_id === x.profile_id),
        );
        place = 1 + others.filter((y) => (y.score?.total ?? 0) > total).length;
      })
      .catch(() => {});
    if (x.profile_id)
      void api
        .performances(x.profile_id)
        .then((l) => {
          if (p?.id !== x.id) return;
          const old = l.filter(
            (y) => y.song_id === x.song_id && y.id !== x.id && y.sung_at < x.sung_at && y.score,
          );
          before = old.length ? Math.max(...old.map((y) => y.score!.total)) : null;
          known = true;
        })
        .catch(() => {});
  });
  /**
   * The score that has a recording. The score page shows everyone in the same performance, and
   * allows listening to the recording and exporting video.
   */
  const taped = $derived(p && mayHear(p) ? p : all.find(mayHear));
  /** The whole team's average score in a relay. */
  const team = $derived(
    all.length > 1 && all.some((x) => x.relay)
      ? all.reduce((n, x) => n + x.score!.total, 0) / all.length
      : null,
  );
  const text = (l: LineScore) =>
      stage.prep?.chart.lines
        .find((y) => y.id === l.line_id)
        ?.tokens.map((y) => y.text)
        .join('') ?? '',
    sorted = $derived(
      [...(s?.lines ?? [])].filter((l) => text(l)).sort((a, b) => b.score - a.score),
    ),
    best = $derived(sorted.filter((l) => l.score >= 70).slice(0, 2)),
    worst = $derived(
      sorted
        .filter((l) => l.score < 90 && !best.includes(l))
        .slice(-3)
        .reverse(),
    );
  const tip = (l: LineScore) =>
      l.tip === 'accurate' && stage.prep?.lines.find((x) => x.id === l.line_id)?.spoken
        ? t('profile.result.tip_said')
        : t(`profile.result.tip.${l.tip}`),
    index = (l: LineScore) => stage.prep?.lines.findIndex((x) => x.id === l.line_id) ?? -1;
  // Unscored songs have no score to look at; show the next song briefly and continue.
  $effect(() => {
    if (
      stage.scored ||
      !stage.disrupt ||
      !stage.autoplay ||
      !room.next ||
      stage.role === 'mirror' ||
      !room.online
    )
      return;
    const id = setTimeout(() => room.send({ type: 'dismiss_result' }), 3000);
    return () => clearTimeout(id);
  });
  const again = () => {
      void stage.unlock();
      room.send({ type: 'restart' });
    },
    hold = () => {
      stay = true;
      room.send({ type: 'pause' });
    };
  /** Stop the countdown first, so it does not jump to the next song after leaving. */
  const film = (id: string, what: 'listen' | 'export') => {
    if (counting && stage.adjust) hold();
    if (document.fullscreenElement) void document.exitFullscreen().catch(() => {});
    go(`/results/${id}?${what}`);
  };
</script>

<!--
  It does not fit in the bottom row on portrait screens, so it goes at the end of the content; video
  export is also on the recording page
-->
{#snippet wrong()}{#if !trial && room.current && !room.current.song.temporary}<WrongLyrics
      song={room.current.song}
      mark
    />{/if}{/snippet}
<div class="res" data-skin="result">
  {#if s && p}
    <section class="main">
      <header>
        <p class="cut">{p.song_title}</p>
        {#if joined}<p class="cut">
            {stage.singers.map((x) => stage.name(x)).join(t('stage.ready.and'))}
          </p>{/if}{#if list.length > 1}<div class="tabs" role="tablist">
            {#each list as x, i (x.id)}<button
                role="tab"
                aria-selected={x === p}
                onclick={() => (picked = i)}
              >
                <span class="cut">{profile(x)?.name ?? t('stage.singer_n', { n: i + 1 })}</span><b
                  class="num"
                >
                  {x.score!.total.toFixed(1)}
                </b>
              </button>{/each}
          </div>{/if}{#if team !== null}<p class="team">
            {t('take.average')} <b class="num">{team.toFixed(2)}</b>
          </p>{/if}
      </header>
      <div class="big">
        <span class={['rank', { on: k > 0.92 }]}><Rank rank={s.rank} size={0} /></span><strong
          class="num"
          data-skin="score"
          aria-label={s.total.toFixed(2)}
        >
          {(s.total * k).toFixed(2)}
        </strong>
      </div>
      <p class="cmp">
        {#if !usable}{t('stage.result.coverage', { n: Math.round(s.coverage * 100) })}{:else}{[
            p.personal_best
              ? t('stage.result.best_new')
              : before !== null && before > s.total
                ? t('stage.result.best_diff', { n: (before - s.total).toFixed(2) })
                : known && before === null
                  ? t('stage.result.first')
                  : '',
            place ? t('stage.result.board', { n: place }) : '',
          ]
            .filter(Boolean)
            .join(t('common.sep.comma'))}{/if}
      </p>
      {#if joined}<p class="dim">{t('stage.ready.shared')}</p>{/if}
      {#if badges.length}<ul
          class={{ lots: badges.length > 3 }}
          aria-label={t('stage.result.badges')}
        >
          {#if badges.length > 3}<li class="new">
              {t('stage.result.badges')}
            </li>{/if}{#each badges as b (b.id)}<li class="bdg">
              <span class="mark"><BadgeMark id={b.id} /></span><span>
                <b>
                  {badges.length > 3 ? b.name : t('stage.result.badge', { name: b.name })}
                </b>{#if badges.length <= 3}<small>{b.desc}</small>{/if}
              </span>
            </li>{/each}
        </ul>{/if}
      <dl data-skin="breakdown">
        {#each KEYS as key (key)}<div>
            <dt>{t(`stage.result.breakdown.${key}`)}</dt>
            <dd class="num">{Math.round(s.breakdown[key] * k)}</dd>
            <i style:--v={(s.breakdown[key] / 100) * k}></i>
          </div>{/each}
      </dl>
      <p class="dim num">
        {[
          s.max_combo ? t('stage.result.combo', { n: s.max_combo }) : '',
          s.bonus > 0 ? t('stage.result.bonus', { n: s.bonus.toFixed(2) }) : '',
        ]
          .filter(Boolean)
          .join(t('common.sep.comma'))}
      </p>
      {#if profile(p) && all.length < 2}<div class="card">
          <ProfileCard profile={profile(p)!} layout="compact" size="stage" animate={false} />
        </div>{/if}
    </section>
    <section class="lines">
      {#each [['best', best], ['improve', worst]] as const as [name, ls] (name)}{#if ls.length}<h2>
            {t(`stage.result.${name}`)}
          </h2>
          <ol>
            {#each ls as l (l.line_id)}<li>
                <b
                  class="num"
                  style:color={l.score >= 75
                    ? 'var(--good)'
                    : l.score >= 55
                      ? 'var(--warn)'
                      : 'var(--bad)'}
                >
                  {Math.round(l.score)}
                </b><span>
                  <span class="ly">{text(l)}</span><small>{tip(l)}</small>
                </span>{#if name === 'improve' && index(l) >= 0}<Button
                    disabled={!stage.disrupt}
                    onclick={() => {
                      void stage.unlock();
                      stage.practise(index(l), true);
                    }}
                  >
                    {t('stage.result.practise')}
                  </Button>{/if}
              </li>{/each}
          </ol>{/if}{/each}
      <div class="tall">{@render wrong()}</div>
    </section>
  {:else if !stage.scored}<section class="main">
      {#if room.next}<p class="dim">{t('stage.result.next')}</p>
        <h1>{room.next.song.title}</h1>
        <p class="cut">{room.next.song.artist}</p>{:else}<h1>{t('stage.result.end')}</h1>{/if}
    </section>
  {:else}<section class="main">
      <h1>{stage.results ? t('stage.result.none') : t('stage.result.saving')}</h1>
    </section>{/if}
  <footer>
    <div class="nx">
      {#if room.next}<small class="dim">
          {t('stage.result.next')}{#if counting}　<span class="num">
              {t('stage.result.next_in', { n: left })}
            </span>{/if}
        </small><b class="cut">{room.next.song.title}</b>{:else if !trial}<span class="dim">
          {t('stage.result.end')}
        </span>{/if}
    </div>
    {#if counting && stage.adjust}<Button variant="ghost" onclick={hold}>
        {t('stage.result.stay')}
      </Button>{/if}
    <span class="wide">{@render wrong()}</span>
    {#if stage.role !== 'mirror' && room.current && mayKeep(room.current.song)}<Button
        onclick={() => keepSong(room.current!.song)}
      >
        <LibraryBig size={20} />{t('songs.web.keep_now')}
      </Button>{/if}
    {#if taped && stage.role !== 'mirror'}<Button onclick={() => film(taped.id, 'listen')}>
        <Headphones size={20} />{t('take.listen')}
      </Button><span class="wide">
        <Button onclick={() => film(taped.id, 'export')}>
          <Clapperboard size={20} />{t('take.open')}
        </Button>
      </span>{/if}
    <Button disabled={!stage.disrupt} onclick={again}>
      <RotateCcw size={20} />{t('stage.result.again')}
    </Button><span data-primary>
      {#if room.next}<Button
          variant="primary"
          disabled={!stage.disrupt}
          onclick={() => {
            void stage.unlock();
            room.send({ type: 'dismiss_result' });
          }}
        >
          <SkipForward size={20} />{t('stage.result.next')}
        </Button>{:else if trial}<Button
          variant="primary"
          href="https://github.com/owenliu0924/KeyUp/releases/latest"
        >
          <Download size={20} />{t('stage.result.get')}
        </Button>{:else}<Button variant="primary" href="/">{t('stage.idle.choose')}</Button>{/if}
    </span><IconButton label={t('stage.leave')} onclick={onleave}><LogOut /></IconButton>
  </footer>
</div>

<style>
  .res {
    position: absolute;
    inset: 0;
    overflow: auto;
    display: grid;
    grid-template-columns: minmax(0, 1.05fr) minmax(0, 1fr);
    grid-template-rows: 1fr auto;
    gap: clamp(20px, 3.4vh, 60px) clamp(28px, 6vw, 160px);
    padding: clamp(20px, 5vh, 90px) clamp(20px, 6vw, 200px) clamp(18px, 3.4vh, 60px);
  }
  section {
    align-content: safe center;
    display: grid;
    gap: clamp(10px, 1.6vh, 28px);
  }
  header {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px 24px;
  }
  header p {
    font-size: clamp(18px, 1.7vw, 46px);
    font-weight: 700;
  }
  header .team {
    color: var(--ink-2);
    font-size: var(--t-lg);
  }
  .team b {
    color: var(--ink);
  }
  /* With long names use two per row, truncating what does not fit. */
  .tabs {
    display: flex;
    gap: 4px;
    flex-wrap: wrap;
    max-width: 100%;
  }
  .tabs button {
    min-width: 0;
    max-width: calc(50% - 2px);
    min-height: var(--ctl);
    padding: 0 16px;
    border-radius: 99px;
    font-weight: 700;
    color: var(--ink-2);
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .tabs button:hover {
    background: var(--fill);
  }
  .tabs [aria-selected='true'] {
    background: var(--fill-3);
    color: var(--ink);
  }
  .big {
    display: flex;
    align-items: baseline;
    gap: clamp(16px, 2vw, 60px);
    flex-wrap: wrap;
  }
  strong {
    font-size: clamp(60px, 8.6vw, 300px);
    font-weight: 700;
    line-height: 1;
    letter-spacing: -0.03em;
  }
  .rank {
    font-size: clamp(52px, 7.4vw, 260px);
    line-height: 1;
    opacity: 0;
    transform: scale(1.18);
    transition:
      opacity 0.22s,
      transform 0.3s var(--ease);
  }
  .rank :global(b) {
    font-size: inherit !important;
  }
  .on {
    opacity: 1;
    transform: none;
  }
  .cmp {
    font-size: var(--t-lg);
    font-weight: 700;
    min-height: 1.5em;
  }
  dl {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: clamp(10px, 1.6vh, 28px) clamp(16px, 2vw, 48px);
    max-width: calc(620px * var(--scale));
  }
  dl div {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    column-gap: 8px;
  }
  @media (max-width: 480px) {
    dl:is(:global(:root:lang(en) *, :root:lang(ja) *)) {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
  }
  dt {
    color: var(--ink-2);
  }
  dd {
    font-weight: 700;
  }
  dl i {
    grid-column: 1 / -1;
    height: 4px;
    margin-top: 4px;
    border-radius: 2px;
    background: linear-gradient(90deg, var(--accent) calc(var(--v) * 100%), var(--fill-2) 0);
  }
  ul {
    display: flex;
    flex-wrap: wrap;
    gap: 10px 28px;
  }
  ul .bdg {
    display: flex;
    padding: 0;
    animation: badge 0.25s var(--ease) both;
    animation-delay: 1.5s;
  }
  .lots {
    gap: 8px 22px;
  }
  .lots .new {
    display: block;
    flex-basis: 100%;
    padding: 0;
    color: var(--ink-2);
  }
  .lots .bdg {
    gap: 8px;
  }
  .lots .mark {
    font-size: calc(28px * var(--scale));
  }
  .mark {
    font-size: calc(40px * var(--scale));
    display: flex;
  }
  .bdg b {
    display: block;
    font-size: var(--t);
  }
  @keyframes badge {
    from {
      opacity: 0;
      transform: translateY(6px);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    ul .bdg {
      animation: none;
    }
  }
  h2:not(:first-child) {
    margin-top: 10px;
  }
  ol {
    display: grid;
  }
  li {
    display: grid;
    grid-template-columns: 2.4em minmax(0, 1fr) auto;
    align-items: center;
    gap: 12px;
    padding: calc(9px * var(--scale)) 0;
  }
  li b {
    font-size: var(--t-xl);
    font-weight: 700;
  }
  .ly {
    display: block;
    font-size: var(--t-lg);
    font-weight: 700;
    line-height: 1.35;
    overflow-wrap: anywhere;
  }
  small {
    color: var(--ink-2);
    font-size: var(--t-xs);
  }
  footer {
    grid-column: 1 / -1;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 10px;
    border-top: 1px solid var(--line);
    padding-top: clamp(12px, 2vh, 28px);
  }
  .nx {
    flex: 1 1 200px;
  }
  .nx b {
    display: block;
    font-size: var(--t-lg);
    font-weight: 700;
  }
  .card {
    margin-top: 6px;
  }
  .tall {
    display: none;
    margin-left: calc(-20px * var(--scale));
  }
  @media (max-width: 899px), (max-aspect-ratio: 1) {
    .tall {
      display: block;
    }
    .wide {
      display: none;
    }
    .res {
      grid-template-columns: minmax(0, 1fr);
      grid-template-rows: none;
      align-content: start;
      padding-bottom: 0;
    }
    footer {
      position: sticky;
      bottom: 0;
      margin-inline: -20px;
      padding: 12px 20px max(12px, env(safe-area-inset-bottom));
      background: #0b0b0d;
    }
    .card {
      display: none;
    }
  }
  @media (min-width: 600px) and (max-aspect-ratio: 1) {
    .nx {
      flex-basis: 100%;
    }
  }
  @media (max-height: 500px) and (min-width: 700px) {
    .res {
      grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
      padding-top: 14px;
      gap: 12px 28px;
    }
    footer {
      padding-block: 6px;
      flex-wrap: nowrap;
    }
    .nx {
      display: flex;
      align-items: baseline;
      gap: 12px;
      min-width: 0;
    }
    section {
      align-content: start;
    }
    strong {
      font-size: 52px;
    }
    .rank {
      font-size: 44px;
    }
    .card {
      display: none;
    }
  }
</style>
