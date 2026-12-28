<script lang="ts">
  import { RotateCcw, X } from '@lucide/svelte';
  import { onMount, tick, untrack } from 'svelte';
  import { api, type Chart } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { skin } from '@/lib/state/skin.svelte';
  import {
    blocked,
    exportSound,
    exportStill,
    exportVideo,
    tidy,
    type Blocked,
  } from '@/lib/take/export';
  import { backdrop } from '@/lib/take/backdrop.svelte';
  import { exports } from '@/lib/take/exports.svelte';
  import { saveFile } from '@/lib/take/files';
  import { loadPics, Painter, sceneOf, type Pics, type Scene } from '@/lib/take/paint';
  import { chorusOf, cutOf, fit, marksOf, pick, type Range } from '@/lib/take/range';
  import type { TakeSession } from '@/lib/take/session.svelte';
  import { toMix, type Kind, type Still } from '@/lib/take/settings';
  import { fileName } from '@/lib/take/timing';
  import Button from '@/lib/ui/Button.svelte';
  import { clock } from '@/lib/ui/format';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import Segmented from '@/lib/ui/Segmented.svelte';
  import Toggle from '@/lib/ui/Toggle.svelte';
  import JobLine from './export/JobLine.svelte';
  import Kinds from './export/Kinds.svelte';
  import Picture from './export/Picture.svelte';
  import Preview from './export/Preview.svelte';
  import Sound from './export/Sound.svelte';
  import StillImage from './export/Still.svelte';
  import Timeline from './export/Timeline.svelte';
  import { JUDGES } from './preview';

  /**
   * Export: choose the whole song, a clip or audio only and export right away; other settings are
   * tucked below. Preview and timeline are on the left, stacked vertically on phones. The export is
   * handed to `exports` and continues after this screen is closed.
   */
  let {
    session,
    chart: given,
    onclose,
  }: { session: TakeSession; chart: Chart | null; onclose: () => void } = $props();
  const s = untrack(() => session),
    { take, id, player, rate } = s,
    song = take.song!,
    me = take.performances.find((p) => p.id === id) ?? take.performances[0],
    names = take.performances.map(
      (p) => take.profiles.find((x) => x.id === p.profile_id)?.name ?? t('profile.guest'),
    );
  const c = $derived(s.choices),
    look = $derived(c.look),
    sound = $derived(c.kind === 'sound'),
    end = $derived(s.seconds ? s.seconds * 1000 * rate : song.duration_ms);
  let el = $state<HTMLDialogElement>(),
    view = $state<ReturnType<typeof Preview>>(),
    scene = $state.raw<Scene | null>(null),
    loaded = $state.raw<Pics | null>(null),
    pos = $state(0),
    why = $state<Blocked | null>(null),
    checking = $state(true),
    gone = false;

  const pics = $derived(loaded && { ...loaded, own: backdrop.pic });

  // ── Range ──
  const lines = $derived(scene?.prep.lines ?? []),
    marks = $derived(marksOf(lines, end)),
    best = $derived(
      chorusOf(song.sections, marks, end, 0, null)?.[0] ?? Math.min(song.preview_ms, end),
    );
  const rangeOf = (k: Kind): Range | null =>
      fit(
        k in c.ranges ? c.ranges[k]! : k === 'clip' ? pick(best, 30_000 * rate, marks, end) : null,
        end,
      ),
    range = $derived(rangeOf(c.kind)),
    cut = $derived.by(() => {
      const x = cutOf(range, end, c.fade);
      return JSON.stringify(x);
    }),
    piece = $derived(JSON.parse(cut) as ReturnType<typeof cutOf>);
  const hints = $derived.by(() => {
    const about = (k: 'song' | 'clip') => {
      const r = rangeOf(k);
      return [t(`take.${c.forms[k].shape}`), ...(r ? [clock((r[1] - r[0]) / rate)] : [])].join(
        t('common.sep.comma'),
      );
    };
    return { song: about('song'), clip: about('clip') };
  });
  $effect(() => player.loop(piece));
  let resume = false;
  function drag(on: boolean, side: 'a' | 'b') {
    if (on) {
      resume = s.state.playing || s.state.waiting;
      player.pause();
      return;
    }
    if (resume)
      void tick().then(() =>
        player.play(
          side === 'b' && piece ? Math.max(piece.from, piece.to - 3000 * rate) : undefined,
        ),
      );
  }
  const edge = (ms: number) => void tick().then(() => view?.seek(ms));

  onMount(() => {
    el?.showModal();
    el?.focus();
    player.load();
    void tidy();
    void backdrop.load();
    void prepare();
    return () => {
      gone = true;
      player.pause();
      player.loop(null);
    };
  });
  async function prepare() {
    const [chart] = await Promise.all([
      given ?? api.chart(song.id).catch(() => null),
      s.loadTraces(),
    ]);
    const words = {
      next: t('take.next'),
      together: t('take.together'),
      average: t('take.average'),
      judges: Object.fromEntries(JUDGES.judge.map((x) => [x, t(`stage.judge.${x}`)])),
    } as Scene['words'];
    const x = sceneOf({
        take,
        id,
        song,
        chart,
        traces: s.traces ?? [],
        end,
        ui: $state.snapshot(skin.look),
        words,
        nameless: t('profile.guest'),
      }),
      y = await loadPics(x);
    if (!gone) {
      loaded = y;
      scene = x;
    }
  }
  function keys(e: KeyboardEvent) {
    const on = e.target as HTMLElement;
    if (e.key === 'Escape') {
      if (on.closest('dialog') !== el) return;
      e.preventDefault();
      el?.close();
      return;
    }
    if (e.ctrlKey || e.metaKey || e.altKey || on.closest('dialog') !== el) return;
    if (
      e.key === ' ' &&
      !on.closest('button, a, select, summary, input:not([type=range]), textarea')
    ) {
      e.preventDefault();
      if (!e.repeat) view?.toggle();
    } else if (
      (e.key === 'ArrowLeft' || e.key === 'ArrowRight') &&
      !on.closest('input, select, [role=slider]')
    ) {
      e.preventDefault();
      view?.seek(player.position + (e.key === 'ArrowLeft' ? -5000 : 5000));
    }
  }

  // ── Export ──
  $effect(() => {
    if (sound) {
      why = null;
      checking = false;
      return;
    }
    const { shape, res, fps } = look;
    let on = true;
    checking = true;
    void blocked({ shape, res, fps }).then((x) => {
      if (on) {
        why = x;
        checking = false;
      }
    });
    return () => {
      on = false;
    };
  });
  const jobs = $derived(exports.items.filter((x) => x.take === take.id)),
    part = (r: Range | null) => (r ? `${clock(r[0] / rate)}-${clock(r[1] / rate)}` : ''),
    nameOf = (ext: string, p: string) => fileName(me.song_artist, me.song_title, names, ext, p);
  function make() {
    const base = scene,
      art = pics,
      cut = piece;
    if (!base || !art) return;
    player.pause();
    const at = part(cut && [cut.from, cut.to]),
      seconds = ((cut?.to ?? end) - (cut?.from ?? 0)) / 1000 / rate,
      about = { take: take.id, title: me.song_title, sound };
    if (sound) {
      const mix = toMix(take, c, c.format, cut),
        name = nameOf(c.format, at);
      exports.add(about, (k) => exportSound({ id, mix, name, seconds, ...k }));
      return;
    }
    const mix = toMix(take, c, 'm4a', cut),
      chosen = c.look,
      name = nameOf('mp4', at);
    exports.add(about, (k) =>
      exportVideo({
        id,
        song,
        look: chosen,
        mix,
        name,
        title: me.song_title,
        artist: me.song_artist,
        rate,
        cut,
        painter: () => new Painter(base, art),
        ...k,
      }),
    );
  }
  async function still(type: Still) {
    if (!scene || !pics) return;
    const at = player.position;
    saveFile(
      await exportStill({
        song,
        painter: new Painter(scene, pics),
        look: c.look,
        cut: piece,
        end,
        at,
        type,
        name: nameOf(type === 'png' ? 'png' : 'jpg', clock(at / rate)),
      }),
    );
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions, a11y_no_noninteractive_tabindex -->
<dialog
  bind:this={el}
  class={['export', sound ? 'wide' : look.shape]}
  aria-label={t('take.title')}
  tabindex="-1"
  closedby="closerequest"
  onkeydown={keys}
  onclose={(e) => {
    if (e.target === el) onclose();
  }}
>
  <header>
    <h2>{t('take.title')}</h2>
    <IconButton label={t('common.close')} onclick={() => el?.close()}><X /></IconButton>
  </header>
  <div class="kinds"><Kinds value={c.kind} {hints} onchange={(k) => s.kind(k)} /></div>
  <section class="view" aria-label={t('take.preview')}>
    <Preview bind:this={view} session={s} {scene} {pics} cut={piece} {end} bind:pos />
    <Timeline
      {range}
      {end}
      {rate}
      {marks}
      {lines}
      sections={song.sections}
      {pos}
      {best}
      onrange={(r) => s.range(r)}
      onedge={edge}
      ondrag={drag}
      onseek={(ms) => view?.seek(ms)}
    />
  </section>

  <div class="set">
    {#if sound}<div class="line">
        <span>{t('take.format')}</span><Segmented
          label={t('take.format')}
          options={[
            { value: 'm4a', label: 'M4A' },
            { value: 'flac', label: 'FLAC' },
          ]}
          value={c.format}
          onchange={(format) => s.choose({ format })}
        />
      </div>{/if}
    {#if piece}<Toggle
        label={t('take.fade')}
        checked={c.fade}
        onchange={(fade) => s.choose({ fade })}
      />{/if}
    {#if !sound}<Picture session={s} {lines} lang={song.lang} stuck={why === 'h264'} />{/if}<Sound
      session={s}
    />{#if !sound}<StillImage session={s} disabled={!scene} make={still} />{/if}
    <div class="more">
      <Button variant="ghost" disabled={!s.changed} onclick={() => s.reset()}>
        <RotateCcw size={18} />{t('take.reset')}
      </Button>
      <p>{t('take.rights')}</p>
    </div>
  </div>

  <footer>
    {#each jobs as x (x.id)}<JobLine
        item={x}
        named={false}
      />{/each}{#if jobs.some((x) => x.state === 'run' || x.state === 'wait')}<p>
        {t('take.keep')}
      </p>{/if}
    {#if why}<p role="alert">{t(`take.fail.${why}`)} {t('take.audio_ok')}</p>{:else}<Button
        variant="primary"
        wide
        disabled={checking || !scene}
        onclick={make}
      >
        {checking
          ? t('take.checking')
          : t('take.make', { f: sound ? c.format.toUpperCase() : 'MP4' })}
      </Button>{/if}
  </footer>
</dialog>

<style>
  :global(html:has(dialog.export[open])) {
    overflow: hidden;
  }
  dialog {
    width: 100%;
    height: 100dvh;
    max-width: none;
    max-height: none;
    margin: 0;
    padding: 0;
    border: 0;
    background: var(--bg);
    color: inherit;
    outline: none;
    overflow: clip;
    grid-template: auto auto minmax(0, 1fr) auto / minmax(0, 1fr) calc(420px * var(--scale));
    grid-template-areas: 'view head' 'view kinds' 'view set' 'view foot';
  }
  dialog[open] {
    display: grid;
    animation: in 0.24s var(--ease);
  }
  @keyframes in {
    from {
      opacity: 0;
      transform: translateY(16px);
    }
  }
  dialog::backdrop {
    background: var(--bg);
  }
  header {
    grid-area: head;
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 16px 16px 8px 24px;
  }
  h2 {
    font-size: var(--t-lg);
  }
  .kinds {
    grid-area: kinds;
    padding: 4px 24px 12px;
  }
  .view {
    grid-area: view;
    display: flex;
    flex-direction: column;
    gap: 10px;
    min-height: 0;
    padding: clamp(16px, 2.6vw, 40px);
    padding-bottom: 18px;
  }
  .set {
    position: relative;
    grid-area: set;
    overflow: auto;
    overscroll-behavior: contain;
    scrollbar-gutter: stable;
    padding: 4px 24px 24px;
  }
  .line {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding-bottom: 12px;
    font-weight: 700;
  }
  .more {
    display: grid;
    gap: 10px;
    justify-items: start;
    padding-top: 14px;
    border-top: 1px solid var(--line);
  }
  .more > :global(:first-child) {
    margin-left: calc(-20px * var(--scale));
  }
  .more p {
    font-size: var(--t-xs);
    color: var(--ink-2);
  }
  footer {
    grid-area: foot;
    display: grid;
    gap: 10px;
    max-height: 46dvh;
    overflow: auto;
    padding: 14px 24px calc(18px + env(safe-area-inset-bottom));
    border-top: 1px solid var(--line);
  }
  footer p {
    font-size: var(--t-sm);
    color: var(--ink-2);
  }
  @media (max-width: 759px) {
    dialog {
      grid-template: auto auto auto minmax(0, 1fr) auto / minmax(0, 1fr);
      grid-template-areas: 'head' 'kinds' 'view' 'set' 'foot';
    }
    header {
      padding: calc(4px + env(safe-area-inset-top)) 8px 0 16px;
    }
    .kinds {
      padding: 4px 12px 10px;
    }
    .view {
      padding: 0 0 6px;
      gap: 0;
      border-bottom: 1px solid var(--line);
    }
    .tall .view,
    .square .view {
      --room: 34dvh;
    }
    .set {
      padding: 8px 16px 20px;
    }
    footer {
      gap: 6px;
      padding: 8px 16px calc(10px + env(safe-area-inset-bottom));
    }
  }
  @media (prefers-reduced-motion: reduce) {
    dialog[open] {
      animation: none;
    }
  }
</style>
