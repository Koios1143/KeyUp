<script lang="ts">
  import {
    Clapperboard,
    Download,
    MicVocal,
    Pause,
    Play,
    RotateCcw,
    Share2,
    Trash2,
    Trophy,
  } from '@lucide/svelte';
  import { tick, untrack } from 'svelte';
  import {
    api,
    ApiFail,
    fileUrl,
    type Chart,
    type ErrorCode,
    type ImportJob,
    type Performance,
    type Profile,
    type Song,
  } from '@/lib/api';
  import { go, router } from '@/app/router.svelte';
  import { errorText } from '@/lib/api/error';
  import { lang, t } from '@/lib/i18n';
  import { session } from '@/lib/state/session.svelte';
  import { socket } from '@/lib/state/socket';
  import { toast } from '@/lib/state/toast.svelte';
  import { glide } from '@/lib/ui/motion';
  import Avatar from '@/lib/ui/Avatar.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import { markOf } from '@/lib/ui/card/color';
  import Empty from '@/lib/ui/Empty.svelte';
  import { clock, keyText } from '@/lib/ui/format';
  import { mayHear } from '@/lib/take/hear';
  import { TakeSession } from '@/lib/take/session.svelte';
  import ProfileCard from '@/lib/ui/ProfileCard.svelte';
  import Rank from '@/lib/ui/Rank.svelte';
  import { quiet } from '@/lib/state/where.svelte';
  import Segmented from '@/lib/ui/Segmented.svelte';
  import { PARTS, WEIGHT } from '../profile/stats';
  import Confirm from '../settings/Confirm.svelte';
  import WrongLyrics from '../song/WrongLyrics.svelte';
  import Attempts from './Attempts.svelte';
  import ExportView from './ExportView.svelte';
  import PitchMap from './PitchMap.svelte';
  import ShareSheet from './ShareSheet.svelte';
  import { attempts, countTechniques, lineAt, rows as rowsOf, type Row } from './view';

  let { params }: { params: Record<string, string> } = $props();
  const id = $derived(params.id);
  let perf = $state.raw<Performance | null>(null),
    song = $state.raw<Song | null>(null),
    chart = $state.raw<Chart | null>(null),
    who = $state.raw<Profile | null>(null),
    mates = $state.raw<Profile[]>([]),
    /** Everyone in the same performance; empty when only one person sang */
    crew = $state.raw<{ p: Performance; who: Profile | null }[]>([]),
    history = $state.raw<Performance[]>([]),
    phase = $state<'load' | 'ok' | ErrorCode>('load');
  let selected = $state<string | null>(null),
    filter = $state<'all' | 'weak'>('all'),
    sharing = $state(false),
    songGone = $state(false),
    audio = $state<HTMLAudioElement>(),
    playing = $state(false),
    head = $state<number | null>(null),
    stopAt: number | null = null,
    /** From this time on, the selection goes along with the playback */
    since = 0,
    map = $state<ReturnType<typeof PitchMap>>();
  // With separately stored vocals, the music plays together with each person's voice; older
  // recordings already contain the music and play as before.
  let take = $state.raw<TakeSession | null>(null),
    lost = $state(false),
    ready = $state(false),
    exporting = $state(false),
    /** Loading the backing track failed; only the singing is left */
    alone = $state(false);
  const live = $derived(take ? take.state.playing : playing),
    busy = $derived(!!take && take.state.waiting);
  const hear = $derived(!!perf && mayHear(perf));
  const score = $derived(perf?.score ?? null),
    list = $derived(rowsOf(chart, score)),
    shown = $derived(
      filter === 'weak'
        ? list.filter((r) => r.score.judge === 'good' || r.score.judge === 'miss')
        : list,
    ),
    cur = $derived(list.find((r) => r.line.id === selected) ?? null),
    techs = $derived(score ? countTechniques(score) : []);
  const mine = $derived(!!perf?.profile_id && perf.profile_id === session.me?.profile.id),
    me = $derived(markOf(who?.card.color ?? '#9ccaff')),
    rate = $derived(perf?.rate || 1),
    maxTech = $derived(Math.max(1, ...techs.map((x) => x.at.length)));
  const facts = $derived(
    !perf
      ? []
      : [
          new Date(perf.sung_at).toLocaleString(lang(), {
            dateStyle: 'medium',
            timeStyle: 'short',
          }),
          perf.key ? t('queue.key_tag', { k: keyText(perf.key) }) : keyText(0),
          perf.rate !== 1 ? t('profile.result.rate', { n: perf.rate }) : '',
          score
            ? t('profile.result.scoring', { d: t(`profile.result.difficulty.${score.difficulty}`) })
            : '',
          score?.max_combo ? t('profile.result.combo', { n: score.max_combo }) : '',
          score && score.bonus >= 0.05
            ? t('profile.result.bonus', { n: score.bonus.toFixed(1) })
            : '',
          score && score.coverage < 0.95
            ? t('profile.result.coverage', { n: Math.round(score.coverage * 100) })
            : '',
        ].filter(Boolean),
  );

  /** The whole team's average score in a relay. */
  const team = $derived.by(() => {
    const n = crew.flatMap((x) => (x.p.relay && x.p.score ? [x.p.score.total] : []));
    return n.length > 1 ? n.reduce((a, b) => a + b, 0) / n.length : null;
  });

  async function load(pid: string) {
    phase = 'load';
    songGone = false;
    perf = null;
    song = null;
    chart = null;
    who = null;
    mates = [];
    crew = [];
    history = [];
    selected = null;
    head = null;
    since = 0;
    playing = false;
    filter = 'all';
    take?.dispose();
    take = null;
    lost = false;
    ready = false;
    exporting = false;
    alone = false;
    try {
      const p = await api.performance(pid);
      if (pid !== id) return;
      perf = p;
      phase = 'ok';
      const quiet = <T,>(x: Promise<T>) => x.catch(() => null),
        put = <T,>(x: Promise<T>, f: (v: NonNullable<T>) => void) =>
          quiet(x).then((v) => {
            if (pid === id && v) f(v);
          });
      api.song(p.song_id).then(
        (v) => {
          if (pid === id) song = v;
        },
        (e) => {
          if (pid === id && e instanceof ApiFail && e.code === 'not_found') songGone = true;
        },
      );
      if (p.score) put(api.chart(p.song_id), (v) => (chart = v.lines ? v : null));
      if (p.profile_id) {
        put(api.profile(p.profile_id), (v) => (who = v));
        if (p.score) put(api.performances(p.profile_id), (v) => (history = attempts(v, p.song_id)));
      }
      if (mayHear(p) && p.voice)
        void open(p).then(() => {
          if (pid === id) begin();
        });
      else {
        ready = true;
        begin();
      }
      if (p.take && p.partners.length)
        put(
          api.take(p.id),
          (x) =>
            (crew =
              x.performances.length > 1
                ? x.performances.map((y) => ({
                    p: y,
                    who: x.profiles.find((z) => z.id === y.profile_id) ?? null,
                  }))
                : []),
        );
      if (p.partners.length)
        put(
          Promise.all(p.partners.map((x) => quiet(api.profile(x)))),
          (v) => (mates = v.filter((x) => x !== null)),
        );
    } catch (e) {
      if (pid === id) phase = e instanceof ApiFail ? e.code : 'internal';
    }
  }
  /**
   * Get the backing track and each person's vocals. On failure only the vocals can play, so say so
   * and allow a retry.
   */
  async function open(p: Performance) {
    const pid = p.id;
    ready = false;
    alone = false;
    try {
      const x = await TakeSession.open(p);
      if (pid !== id) {
        x.session?.dispose();
        return;
      }
      take = x.session;
      lost = !x.take.song;
      alone = !x.session && !lost;
    } catch {
      if (pid === id) alone = true;
    }
    if (pid === id) ready = true;
  }
  /**
   * Start right away when arriving from "Listen to recording" or "Export video" on the result or
   * profile page.
   */
  function begin() {
    const q = router.query,
      listen = q.has('listen'),
      make = q.has('export');
    if (!listen && !make) return;
    go(`/results/${id}`, true);
    if (!perf || !mayHear(perf)) return;
    if (make && take) exporting = true;
    else if (listen && take) take.player.play();
  }
  // When automatic cleanup has removed the song files, download them again from the library; reload
  // this page when done.
  let fetching = $state(false);
  async function bring() {
    const pid = id,
      s = song;
    if (!s || fetching) return;
    fetching = true;
    let off = () => {},
      timer: ReturnType<typeof setInterval> | undefined;
    try {
      const j = await api.importSong({
        source: { type: 'library', song_id: s.id },
        mode: 'full',
        temporary: false,
      });
      await new Promise<void>((ok, no) => {
        const see = (x: ImportJob) => {
          if (x.state === 'done') ok();
          else if (x.state === 'failed' || x.state === 'cancelled') no(new Error(x.state));
        };
        off = socket.on('job', (m) => {
          if (m.job.id === j.id) see(m.job);
        });
        timer = setInterval(() => {
          if (pid !== id) ok();
          else
            api.song(s.id).then(
              (x) => {
                if (!x.away) ok();
              },
              () => {},
            );
        }, 3000);
        see(j);
      });
      if (pid === id) await load(pid);
    } catch {
      if (pid === id) toast(t('take.fetch_failed'), 'bad');
    } finally {
      off();
      clearInterval(timer);
      fetching = false;
    }
  }
  $effect(() => {
    const pid = id;
    untrack(() => void load(pid));
  });
  $effect(() => () => untrack(() => take)?.dispose());

  // Recording times are playback times; multiply by the speed to convert back to song time.
  $effect(() => {
    const s = take;
    if (!s?.state.playing) return;
    let raf = 0;
    const tick = () => {
      head = s.player.position;
      raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  });
  $effect(() => {
    if (take?.state.error && !exporting) fail();
  });
  $effect(() => {
    if (!playing) return;
    let raf = 0;
    const tick = () => {
      if (audio) {
        head = audio.currentTime * 1000 * rate;
        if (stopAt !== null && head >= stopAt) {
          audio.pause();
          stopAt = null;
        }
      }
      raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  });
  $effect(() => {
    if (!live || head === null || head < since) return;
    const r = lineAt(list, head);
    if (r) selected = r.line.id;
  });
  const fail = () => toast(t('profile.result.record_failed'), 'bad');
  /** No other sound while the host is playing a song. */
  const hush = () => {
    audio?.pause();
    take?.player.pause();
  };
  function toggle() {
    since = 0;
    if (take) {
      if (live || busy) take.player.pause();
      else {
        map?.follow();
        take.player.play();
      }
      return;
    }
    if (!audio) return;
    stopAt = null;
    if (audio.paused) {
      map?.follow();
      audio.play().catch(fail);
    } else audio.pause();
  }
  /** Play from this line on, or only this line. */
  function playFrom(r: Row, only = false) {
    const at = Math.max(0, r.line.start_ms - 400),
      end = only ? r.line.end_ms + 300 : null;
    // The run-up and the end can touch the lines next to it, which must not be selected.
    since = only ? Infinity : r.line.start_ms;
    map?.follow();
    if (take) take.player.play(at, end);
    else if (audio) {
      audio.currentTime = at / 1000 / rate;
      stopAt = end;
      audio.play().catch(fail);
    }
  }
  // Delete: the singer or the owner.
  const canDelete = $derived(mine || session.isOwner);
  let askAll = $state(false),
    askRecord = $state(false);
  async function remove(p: Performance) {
    try {
      await api.deletePerformance(p.id);
      toast(t('profile.result.removed'));
      go(mine || !p.profile_id ? '/me' : `/u/${p.profile_id}`, true);
    } catch (e) {
      toast(errorText(e), 'bad');
    }
  }
  async function removeRecord(p: Performance) {
    audio?.pause();
    take?.player.pause();
    try {
      await api.deleteRecording(p.id);
      if (perf?.id === p.id) {
        perf = { ...perf, recording: null };
        playing = false;
        head = null;
        take?.dispose();
        take = null;
        exporting = false;
      }
      toast(t('profile.result.record_removed'));
    } catch (e) {
      toast(errorText(e), 'bad');
    }
  }
  const stage = (line?: string) =>
    `/stage?song=${encodeURIComponent(perf!.song_id)}${line ? `&practice=${encodeURIComponent(line)}` : ''}`;
  const cents = (r: Row) => {
    const n = Math.round(r.score.cents_offset);
    return Math.abs(n) <= 15
      ? t('profile.result.cents_ok', { n: 15 })
      : t(n > 0 ? 'profile.result.cents_high' : 'profile.result.cents_low', { n: Math.abs(n) });
  };
  const tipOf = (r: Row) =>
    r.line.spoken && r.score.tip === 'accurate'
      ? t('profile.result.tip_said')
      : r.line.spoken && r.score.tip === 'short_note'
        ? t('profile.result.tip_said_short')
        : t(`profile.result.tip.${r.score.tip}`);
  const timing = (r: Row) => {
    const n = Math.round(r.score.timing_ms / 10) * 10;
    return Math.abs(n) <= 40
      ? t('profile.result.on_time')
      : t(n > 0 ? 'profile.result.late' : 'profile.result.early', { n: Math.abs(n) });
  };
  /** The pitch map and the selected line, just above the player. */
  async function toMap() {
    // The details of the line can make the section taller.
    await tick();
    document.getElementById('map')?.scrollIntoView({ behavior: glide(), block: 'end' });
  }
  let techAt = 0;
  function jump(at: number[]) {
    const ms = at[techAt++ % at.length];
    map?.show(ms);
    void toMap();
  }
  /**
   * With a recording, a line plays from there. Looking through the lines with the previous and next
   * buttons does not start the sound, but takes it along when it is on. While the host plays a song
   * on this computer, a line is only shown.
   */
  function pick(r: Row, step = false) {
    selected = r.line.id;
    if (hear && ready && !quiet.on && (!step || live || busy)) playFrom(r);
    else map?.show((r.line.start_ms + r.line.end_ms) / 2);
  }
  /** The list also brings the pitch map into view. */
  function pickInList(r: Row) {
    pick(r);
    void toMap();
  }
</script>

<svelte:head>
  <title
    >{perf
      ? t('profile.result.file', { title: perf.song_title })
      : t('profile.result.title')}</title
  >
</svelte:head>

{#if !perf}<main class="page">
    {#if phase !== 'load' && phase !== 'ok'}<Empty
        title={phase === 'not_found'
          ? t('profile.result.gone')
          : phase === 'forbidden'
            ? t('profile.result.private')
            : t('profile.load_failed')}
        hint={phase === 'not_found' || phase === 'forbidden' ? undefined : t(`error.${phase}`)}
      >
        {#if phase === 'not_found' || phase === 'forbidden'}<Button href="/">
            {t('common.go_songs')}
          </Button>{:else if phase === 'unauthorized'}<Button variant="primary" href="/login">
            {t('common.sign_in')}
          </Button>{:else}<Button onclick={() => load(id)}>{t('common.retry')}</Button>{/if}
      </Empty>{/if}
  </main>
{:else}
  <main data-skin="result" style:--me={me}>
    <div
      class="bg"
      aria-hidden="true"
      style:background-image={song?.cover ? `url("${fileUrl(song.id, song.cover.path)}")` : ''}
      style:background-color={song?.color ?? '#1b1b20'}
    ></div>
    <header class="wrap">
      <div class="sum">
        <h1>
          {#if songGone}{perf.song_title}{:else}<a href="/songs/{perf.song_id}">
              {perf.song_title}
            </a>{/if}
        </h1>
        <p class="artist">{perf.song_artist}</p>
        {#if score}<div class="score" data-skin="score">
            <Rank rank={score.rank} size={0} /><span>
              {score.total.toFixed(2)}
            </span>{#if perf.personal_best}<em>{t('profile.result.best')}</em>{/if}
          </div>{:else}<div class="noscore">
            <b>{t('profile.result.no_score')}</b>
            <p class="dim">
              {t(
                song?.mode === 'simple'
                  ? 'profile.result.simple_hint'
                  : 'profile.result.no_score_hint',
              )}
            </p>
          </div>{/if}
        <p class="facts num">
          {#each facts as f (f)}<span>{f}</span>{/each}{#if mates.length && !crew.length}<span>
              {t('profile.result.with', {
                names: mates.map((x) => x.name).join(t('common.sep.and')),
              })}
            </span>{/if}
        </p>
        {#if crew.length}<div class="crew">
            {#if team !== null}<p>{t('take.average')} <b class="num">{team.toFixed(2)}</b></p>{/if}
            <ul>
              {#each crew as x (x.p.id)}<li>
                  <a
                    href="/results/{x.p.id}"
                    aria-current={x.p.id === perf.id ? 'page' : undefined}
                  >
                    <Avatar profile={x.who} size={28} /><span class="cut">
                      {x.who?.name ?? x.p.part.toUpperCase()}
                    </span>{#if x.p.score}<b class="num">{x.p.score.total.toFixed(1)}</b>{/if}
                  </a>
                </li>{/each}
            </ul>
          </div>{/if}
        {#if score && score.coverage < 0.3}<p class="warn">{t('profile.result.partial')}</p>{/if}
        {#if songGone}<p class="dim gone">{t('profile.result.song_gone')}</p>
          {#if hear && lost}<p class="dim">{t('take.voice_only')}</p>{/if}{/if}
        {#if perf.recording && !hear}<p class="dim gone">{t('take.private')}</p>{/if}
        {#if alone && !songGone && !song?.away}<div class="away" role="alert">
            <p>{t('take.no_music')}</p>
            <Button onclick={() => void open(perf!)}>
              <RotateCcw size={20} />{t('common.retry')}
            </Button>
          </div>{/if}
        {#if song?.away && hear}<div class="away">
            <p>{t('take.away')}</p>
            <Button busy={fetching} onclick={bring}>
              <Download size={20} />{t(fetching ? 'take.fetching' : 'take.fetch')}
            </Button>
          </div>{/if}
        <div class="act">
          {#if !songGone}<Button variant="primary" href={stage()}>
              <MicVocal size={20} />{t('profile.result.again')}
            </Button>{/if}{#if hear && take}<Button onclick={() => (exporting = true)}>
              <Clapperboard size={20} />{t('take.open')}
            </Button>{/if}{#if score}<Button onclick={() => (sharing = true)}>
              <Share2 size={20} />{t('profile.result.share')}
            </Button>{#if !songGone}<Button variant="ghost" href="/songs/{perf.song_id}/ranking">
                <Trophy size={20} />{t('profile.result.ranking')}
              </Button>{/if}{/if}{#if song && !songGone}<WrongLyrics {song} />{/if}
        </div>
        {#if canDelete}<div class="act">
            {#if perf.recording}<Button variant="ghost" onclick={() => (askRecord = true)}>
                <Trash2 size={18} />{t('profile.result.record_remove')}
              </Button>{/if}<Button variant="ghost" onclick={() => (askAll = true)}>
              <Trash2 size={18} />{t('profile.result.remove')}
            </Button>
          </div>{/if}
      </div>
      <div class="side">
        {#if who}<a href={mine ? '/me' : `/u/${who.id}`} aria-label={who.name}>
            <ProfileCard profile={who} layout="banner" size="md" />
          </a>{/if}
        {#if score}<h2 class="sr">{t('profile.result.breakdown')}</h2>
          <ul class="parts">
            {#each PARTS as k (k)}<li>
                <span class="nm">
                  <b>{t(`profile.part.${k}`)}</b><small>{t(`profile.result.explain.${k}`)}</small>
                </span><span class="bar" aria-hidden="true">
                  <i style:width="{score.breakdown[k]}%"></i>
                </span><b class="num">{Math.round(score.breakdown[k])}</b><small class="num wt">
                  {t('profile.page.weight', { n: WEIGHT[k] })}
                </small>
              </li>{/each}
          </ul>{/if}
      </div>
    </header>

    {#if score}<div class="body">
        {#if chart && chart.notes.length && song}
          <section id="map" class="wide">
            <h2>{t('profile.result.map')}</h2>
            {#key perf.id}<PitchMap
                bind:this={map}
                {chart}
                {score}
                part={perf.part}
                key={perf.key}
                duration={song.duration_ms}
                rows={list}
                {me}
                voice={mine || !who
                  ? t('profile.result.voice')
                  : t('profile.result.voice_of', { name: who.name })}
                bind:selected
                playhead={head}
                onpick={pick}
              />{/key}
            <div class="cur" aria-live={live ? 'off' : 'polite'}>
              {#if cur}<div>
                  <p class="dim num">
                    {t('profile.result.line_n', { n: cur.n })}　{clock(cur.line.start_ms)}
                  </p>
                  <p class="lt">{cur.text}</p>
                  <p class="num">
                    <b class="j {cur.score.judge}">
                      {t(`profile.result.judge.${cur.score.judge}`)}
                    </b><span>{Math.round(cur.score.score)}</span><span>
                      {tipOf(cur)}
                    </span>{#if cur.score.tip !== 'not_sung'}<span class="dim">
                        {cur.line.spoken ? t('profile.result.said') : cents(cur)}
                      </span><span class="dim">{timing(cur)}</span>{/if}
                  </p>
                </div>
                <div class="act">
                  {#if hear}<Button onclick={() => playFrom(cur, true)} disabled={!ready}>
                      <Play size={18} />{t('profile.result.play_line')}
                    </Button>{/if}<Button href={stage(cur.line.id)}>
                    <MicVocal size={18} />{t('profile.result.practice')}
                  </Button>
                </div>{:else}<p class="dim">
                  {t(hear ? 'profile.result.map_hint_play' : 'profile.result.map_hint')}
                </p>{/if}
            </div>
          </section>
        {:else if chart}<section class="wrap">
            <h2>{t('profile.result.map')}</h2>
            <p class="dim">{t('profile.result.no_chart')}</p>
          </section>{/if}

        {#if history.length}<section class="wrap">
            <h2>{t('profile.result.compare')}</h2>
            {#if history.length > 1 && history.some((x) => x.id === perf!.id)}<Attempts
                list={history}
                now={perf.id}
              />{:else}<p class="dim">{t('profile.result.first')}</p>{/if}
          </section>{/if}

        <section class="wrap cols">
          {#if list.length}<div>
              <div class="lh">
                <h2>{t('profile.result.lines')}</h2>
                <Segmented
                  label={t('profile.result.lines')}
                  options={[
                    { value: 'all', label: t('profile.result.all') },
                    { value: 'weak', label: t('profile.result.weak') },
                  ]}
                  bind:value={filter}
                />
              </div>
              {#if shown.length}<ol class="lines">
                  {#each shown as r (r.line.id)}<li class={{ on: selected === r.line.id }}>
                      <button
                        type="button"
                        title={hear ? t('profile.result.play_from') : undefined}
                        onclick={() => pickInList(r)}
                      >
                        <span class="num tm">{clock(r.line.start_ms)}</span><span class="tx">
                          <b>{r.text}</b><small>{tipOf(r)}</small>
                        </span><span class="sc num">
                          <b class="j {r.score.judge}">
                            {t(`profile.result.judge.${r.score.judge}`)}
                          </b>{Math.round(r.score.score)}
                        </span>
                      </button><a
                        href={stage(r.line.id)}
                        aria-label="{t('profile.result.practice')}{t('common.sep.colon')}{r.text}"
                        title={t('profile.result.practice')}
                      >
                        <MicVocal size={20} />
                      </a>
                    </li>{/each}
                </ol>{:else}<p class="dim">{t('profile.result.no_weak')}</p>{/if}
            </div>{/if}
          <div>
            <h2>{t('profile.result.techniques')}</h2>
            {#if techs.length}<ul class="tech">
                {#each techs as x (x.kind)}<li>
                    <button
                      type="button"
                      title={t('profile.result.technique_go')}
                      onclick={() => jump(x.at)}
                    >
                      <b>{t(`profile.result.technique.${x.kind}`)}</b><span class="num">
                        {t('profile.page.times', { n: x.at.length })}
                      </span><i style:width="{(x.at.length / maxTech) * 100}%"></i>
                    </button>
                  </li>{/each}
              </ul>{:else}<p class="dim">{t('profile.result.no_techniques')}</p>{/if}
          </div>
        </section>
      </div>{/if}
    {#if hear}<div class="player glass">
        <Button onclick={toggle} disabled={!ready}>
          {#if live || busy}<Pause size={20} />{t('profile.result.pause')}{:else}<Play
              size={20}
            />{t('profile.result.play')}{/if}
        </Button>{#if busy && take}<span class="num" role="status">
            {t('take.loading', { n: Math.floor(take.state.progress * 100) })}
          </span>{:else}<span class="num">
            {clock(head ?? 0)}{#if song}<small>{` / ${clock(song.duration_ms)}`}</small>{/if}
          </span>{/if}
      </div>{/if}
    {#if hear && perf.recording && !take && ready}<audio
        bind:this={audio}
        src={perf.recording}
        preload="metadata"
        onplay={() => {
          if (quiet.ask(hush)) playing = true;
          else hush();
        }}
        onpause={() => {
          playing = false;
          quiet.done(hush);
        }}
        onended={() => (playing = false)}
      ></audio>{/if}
  </main>
  <Confirm
    bind:open={askAll}
    title={t('profile.result.remove_ask', { title: perf.song_title })}
    hint={t('profile.result.remove_hint')}
    action={t('common.delete')}
    onyes={() => {
      if (perf) void remove(perf);
    }}
  />
  <Confirm
    bind:open={askRecord}
    title={t('profile.result.record_ask')}
    hint={t('profile.result.record_remove_hint')}
    action={t('common.delete')}
    onyes={() => {
      if (perf) void removeRecord(perf);
    }}
  />
  {#if exporting && take}<ExportView
      session={take}
      {chart}
      onclose={() => (exporting = false)}
    />{/if}
  {#if score}<ShareSheet bind:open={sharing} {perf} {song} profile={who} />{/if}
{/if}

<style>
  main {
    position: relative;
    isolation: isolate;
    min-height: 100dvh;
    padding-bottom: calc(var(--bar-h) + 64px);
  }
  .wrap {
    max-width: calc(1280px * var(--scale) + var(--gut) * 2);
    margin: 0 auto;
    padding-inline: var(--gut);
  }
  .wide {
    padding-inline: var(--gut);
  }
  #map {
    scroll-margin-bottom: calc(var(--bar-h) + 94px);
  }
  .bg {
    position: absolute;
    z-index: -1;
    inset: 0 0 auto;
    height: clamp(460px, 82dvh, 1300px);
    background-size: cover;
    background-position: center;
    opacity: 0.42;
    -webkit-mask: linear-gradient(#000 30%, transparent);
    mask: linear-gradient(#000 30%, transparent);
  }
  header {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, calc(500px * var(--scale)));
    gap: 40px clamp(40px, 6vw, 110px);
    align-items: end;
    padding-top: calc(var(--nav-h) + clamp(28px, 6dvh, 72px));
    text-shadow: 0 1px 16px rgb(0 0 0 / 0.55);
  }
  h1 {
    font-size: clamp(30px, calc(3.6vw * var(--scale)), calc(60px * var(--scale)));
    letter-spacing: -0.02em;
    overflow-wrap: anywhere;
    display: -webkit-box;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    -webkit-box-orient: vertical;
    overflow: hidden;
    padding-bottom: 0.06em;
  }
  h1 a:hover {
    text-decoration: underline;
    text-decoration-thickness: 3px;
    text-underline-offset: 6px;
  }
  .artist {
    margin-top: 8px;
    font-size: calc(22px * var(--scale));
    font-weight: 700;
  }
  .score {
    display: flex;
    align-items: baseline;
    flex-wrap: wrap;
    gap: 0 0.22em;
    margin-top: 28px;
    font-size: clamp(64px, calc(8vw * var(--scale)), calc(136px * var(--scale)));
    font-weight: 900;
    line-height: 1;
    letter-spacing: -0.03em;
  }
  .score :global(b) {
    font-size: inherit !important;
  }
  .score em {
    font-style: normal;
    font-size: var(--t-lg);
    letter-spacing: 0;
    padding-bottom: 0.4em;
  }
  .crew {
    margin-top: 20px;
  }
  .crew p {
    margin-bottom: 10px;
    font-size: var(--t-lg);
  }
  .crew ul {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  .crew a {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: var(--ctl);
    max-width: 260px;
    padding: 0 16px 0 8px;
    border-radius: 99px;
    font-weight: 700;
  }
  .crew a:hover {
    background: var(--fill);
  }
  .crew [aria-current] {
    background: var(--fill-3);
  }
  .away {
    display: grid;
    justify-items: start;
    gap: 12px;
    margin-top: 20px;
    max-width: 560px;
  }
  .noscore {
    margin-top: 28px;
  }
  .noscore b {
    font-size: var(--t-xl);
    font-weight: 900;
  }
  .facts {
    display: flex;
    flex-wrap: wrap;
    gap: 4px 20px;
    margin-top: 20px;
  }
  .gone {
    margin-top: 10px;
  }
  .warn {
    margin-top: 10px;
    color: var(--warn);
  }
  .act {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
  }
  .sum .act {
    margin-top: 26px;
  }
  header :global(:is(.btn, button, .card)),
  .act > :global(a) {
    text-shadow: none;
  }
  .side {
    display: grid;
    gap: 26px;
  }
  .side > a {
    border-radius: 12px;
  }
  .side :global(.card) {
    width: 100%;
  }
  .parts {
    display: grid;
    gap: 13px;
  }
  .parts li {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 34px minmax(62px, auto);
    gap: 5px 10px;
    align-items: baseline;
  }
  .parts b {
    font-weight: 700;
  }
  .parts small {
    font-size: var(--t-xs);
    color: rgb(255 255 255 / 0.78);
  }
  .nm small {
    margin-left: 12px;
  }
  .parts .num {
    text-align: right;
  }
  .wt {
    white-space: nowrap;
  }
  .bar {
    grid-row: 2;
    grid-column: 1 / -1;
    height: 6px;
    border-radius: 0 3px 3px 0;
    background: rgb(255 255 255 / 0.16);
  }
  .bar i {
    display: block;
    height: 100%;
    border-radius: 0 3px 3px 0;
    background: var(--me);
  }
  .body {
    padding-top: 72px;
  }
  .body > section + section {
    margin-top: 72px;
  }
  h2 {
    margin-bottom: 18px;
  }
  .player {
    position: sticky;
    z-index: 10;
    bottom: calc(var(--bar-h) + 16px);
    display: flex;
    align-items: center;
    gap: 16px;
    width: fit-content;
    margin: 40px auto 0;
    padding: 8px 24px 8px 8px;
    border-radius: 99px;
    background: rgb(14 14 17 / max(0.9, var(--glass-alpha)));
    font-weight: 700;
  }
  .player small {
    font-size: inherit;
    white-space: pre;
  }
  .cols {
    display: grid;
    grid-template-columns: minmax(0, 1.9fr) minmax(0, 1fr);
    gap: 56px clamp(40px, 6vw, 96px);
    align-items: start;
  }
  .cur {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 14px 32px;
    min-height: 116px;
    margin-top: 14px;
  }
  .lt {
    font-size: calc(24px * var(--scale));
    font-weight: 900;
    line-height: 1.35;
  }
  .cur p:last-child {
    display: flex;
    flex-wrap: wrap;
    gap: 2px 16px;
  }
  .j {
    font-weight: 900;
  }
  .perfect {
    color: #ffd75e;
  }
  .great {
    color: #7fd0ff;
  }
  .good {
    color: #8fe3b0;
  }
  .miss {
    color: #ff9a8a;
  }
  .lh {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-bottom: 8px;
  }
  .lh h2 {
    margin: 0;
  }
  .lines li {
    display: flex;
    align-items: center;
    border-bottom: 1px solid var(--line);
  }
  .lines li.on {
    background: linear-gradient(90deg, transparent, var(--fill) 8%, var(--fill) 92%, transparent);
  }
  .lines button {
    flex: 1;
    display: grid;
    grid-template-columns: 44px minmax(0, 1fr) auto;
    gap: 14px;
    align-items: center;
    padding: 11px 0;
    text-align: left;
  }
  .lines button:hover .tx b {
    text-decoration: underline;
    text-underline-offset: 4px;
  }
  .tm {
    color: var(--ink-3);
    font-size: var(--t-xs);
  }
  .tx b,
  .tx small {
    display: block;
  }
  .tx b {
    font-weight: 700;
  }
  small {
    font-size: var(--t-xs);
    color: var(--ink-2);
  }
  .sc {
    display: flex;
    align-items: baseline;
    gap: 12px;
    font-weight: 700;
  }
  .sc .j {
    font-size: var(--t-xs);
  }
  .lines a {
    display: grid;
    place-items: center;
    width: 44px;
    height: 44px;
    margin-left: 8px;
    border-radius: 50%;
    color: var(--ink-2);
  }
  .lines a:hover {
    background: var(--fill-2);
    color: var(--ink);
  }
  .tech {
    display: grid;
    gap: 4px;
  }
  .tech button {
    width: 100%;
    display: grid;
    grid-template-columns: 1fr auto;
    gap: 6px 16px;
    padding: 8px 0;
    text-align: left;
  }
  .tech b {
    font-weight: 700;
  }
  .tech span {
    color: var(--ink-2);
  }
  .tech i {
    grid-column: 1 / -1;
    height: 8px;
    border-radius: 0 4px 4px 0;
    background: var(--me);
  }
  .tech button:hover b {
    text-decoration: underline;
    text-underline-offset: 4px;
  }
  @media (max-width: 899px) {
    main {
      padding-bottom: calc(var(--bar-h) + 120px + env(safe-area-inset-bottom));
    }
    header {
      grid-template-columns: minmax(0, 1fr);
      padding-top: calc(32px + var(--top));
    }
    .bg {
      height: 420px;
    }
    #map {
      scroll-margin-bottom: calc(var(--bar-h) + 162px + env(safe-area-inset-bottom));
    }
    .player {
      bottom: calc(var(--bar-h) + 84px + env(safe-area-inset-bottom));
    }
    .cols {
      grid-template-columns: minmax(0, 1fr);
    }
    .body {
      padding-top: 48px;
    }
    .body > section + section {
      margin-top: 52px;
    }
    .lines button {
      grid-template-columns: 38px minmax(0, 1fr) auto;
      gap: 8px;
    }
    .sc {
      flex-direction: column-reverse;
      align-items: flex-end;
      gap: 0;
    }
  }
</style>
