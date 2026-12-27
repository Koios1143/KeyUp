<!--
  Skin preview. It sits in a frame, so the skin's CSS applies fully without reaching the management
  page itself. It uses the stage's real rendering and components.
-->
<script lang="ts">
  import { onMount } from 'svelte';
  import { api, fileUrl, type Song } from '@/lib/api';
  import { JUDGES, RANKS } from '@/lib/skin/overlay';
  import { preload } from '@/lib/skin/pictures';
  import { t } from '@/lib/i18n';
  import { words } from '@/lib/i18n/state.svelte';
  import { prefs } from '@/lib/state/prefs.svelte';
  import { skin } from '@/lib/state/skin.svelte';
  import { fontStack } from '@/lib/ui/lyricFont';
  import Rank from '@/lib/ui/Rank.svelte';
  import { Track } from '@/stage/chart/hits';
  import { prepare } from '@/stage/chart/prepare';
  import { singerColors } from '@/stage/render/colors';
  import { LaneView, type Flash } from '@/stage/render/lane';
  import { LyricsView } from '@/stage/render/lyrics';
  import { loadFonts } from '@/stage/render/text';
  import { shade } from '@/stage/ui/shade';
  import SongRow from '../songs/Row.svelte';
  import { read, send, type ToPreview } from './link';
  import { LOOP_MS, MARKS, sampleChart, sung } from './sample';

  const prep = prepare(sampleChart()),
    ui = $derived(skin.look),
    STILL = 5000,
    calm = matchMedia('(prefers-reduced-motion: reduce)');
  let shown = $state(false),
    box = $state<HTMLElement>(),
    W = $state(0),
    laneEl = $state<HTMLCanvasElement>(),
    lyricEl = $state<HTMLCanvasElement>(),
    rowW = $state(0),
    songs = $state.raw<Song[]>([]),
    tick = $state(0),
    score = $state(0);
  const H = $derived((W * 9) / 16),
    portrait = $derived(W < 480),
    song = $derived(
      songs.find((s) => s.cover && s.difficulty) ?? songs.find((s) => s.cover) ?? songs[0] ?? null,
    ),
    colors = $derived(singerColors(ui.theme.colors, 1)),
    still = $derived(ui.theme.reduce_motion || calm.matches);
  const cover = $derived(song?.cover ? fileUrl(song.id, song.cover.path) : null),
    back = $derived(ui.draw.stage[tick % Math.max(1, ui.draw.stage.length)] ?? cover),
    list = $derived(ui.draw.list ?? cover);
  const laneAt = $derived({ y: 0.13, h: ui.pitch.height }),
    words_ = $derived(portrait ? 0.5 : 0.56),
    veil = $derived(
      shade({ dim: ui.stage.dim, lane: ui.pitch.style === 'off' ? null : laneAt, strip: null }),
    );

  onMount(() => {
    void api.songs({ limit: 24 }).then(
      (r) => (songs = r.items),
      () => {},
    );
    const hear = (e: MessageEvent) => {
      const m = read<ToPreview>(e, parent);
      if (m?.ku !== 'skin-show') return;
      prefs.ui = m.ui;
      skin.forced = { skin: m.skin, off: m.off };
      void words.use(m.ui.language);
      shown = true;
    };
    addEventListener('message', hear);
    send(parent, { ku: 'skin-ready' });
    return () => removeEventListener('message', hear);
  });
  $effect(() => {
    const el = box;
    if (!el) return;
    const o = new ResizeObserver(() => send(parent, { ku: 'skin-size', height: el.offsetHeight }));
    o.observe(el);
    return () => o.disconnect();
  });
  $effect.pre(() => {
    document.documentElement.lang = words.id;
    prefs.apply(skin.look);
  });
  $effect(() => {
    skin.loadFont();
    skin.style('/stage');
  });
  let lane = $state.raw<LaneView>(),
    lyrics = $state.raw<LyricsView>(),
    fonts = $state(0);
  const track = new Track('a', 'a', prep);
  $effect(() => {
    if (!laneEl) return;
    lane = new LaneView(laneEl);
    return () => (lane = undefined);
  });
  $effect(() => {
    if (!lyricEl) return;
    const v = (lyrics = new LyricsView(lyricEl));
    return () => {
      v.dispose();
      lyrics = undefined;
    };
  });
  $effect(() => {
    void preload([...Object.values(ui.draw.judges), ...Object.values(ui.draw.ranks)]).then(
      () => fonts++,
    );
    const f = ui.theme.font;
    void loadFonts(prep.chart.lines, 'ja', f).then(() => fonts++);
  });
  const judges = $derived({
    perfect: t('stage.judge.perfect'),
    great: t('stage.judge.great'),
    good: t('stage.judge.good'),
    miss: t('stage.judge.miss'),
  });
  $effect(() => {
    void fonts;
    if (!W) return;
    const dpr = Math.min(2, devicePixelRatio),
      u = Math.max(0.5, W / 1500) * (portrait ? 1.3 : 1);
    lane?.resize(W, H * laneAt.h, dpr);
    lane?.set(prep, [track], {
      prefs: {
        ...ui.pitch,
        seconds_ahead: portrait ? Math.min(5, ui.pitch.seconds_ahead) : ui.pitch.seconds_ahead,
      },
      colors,
      solo: true,
      stack: fontStack('ja', ui.theme.font),
      words: ui.lyrics.layout === 'on_pitch',
      scale: u,
      judges,
      still,
      draw: ui.draw,
    });
    lyrics?.resize(W * 0.92, H * (0.95 - words_), dpr);
    lyrics?.set(prep, {
      prefs: ui.lyrics,
      colors,
      solo: true,
      lang: 'ja',
      font: ui.theme.font,
      portrait,
      draw: ui.draw,
    });
    // Redraw from the current position when the content changes; in still mode draw only this once.
    if (still) {
      feed(0, STILL);
      paint(STILL, 1e6);
    }
  });
  function feed(from: number, to: number) {
    const f = [];
    for (let x = Math.ceil(from / 16) * 16; x < to; x += 16)
      f.push({ t_ms: x, midi: sung(x), confidence: 1, rms_db: -20 });
    track.push(f, 0);
  }
  function paint(at: number, dt: number) {
    const flashes: Flash[] = MARKS.filter((m) => at >= m.at && at - m.at < 1200).map((m) => ({
      part: 'a',
      text: judges[m.judge],
      weak: false,
      at: m.at,
      judge: m.judge,
      run: 0,
    }));
    lane?.show(ui.pitch.show_judge ? flashes : []);
    lane?.draw(at, dt, at);
    lyrics?.draw(at, dt, 1, still);
  }
  $effect(() => {
    if (still || !shown) {
      score = 93.24;
      return;
    }
    let raf = 0,
      was = performance.now(),
      at = 2600;
    track.clearFrom(0);
    feed(0, at);
    const f = (now: number) => {
      raf = requestAnimationFrame(f);
      if (document.hidden) {
        was = now;
        return;
      }
      const dt = Math.min(100, now - was),
        to = at + dt;
      was = now;
      if (to >= LOOP_MS) {
        at = 0;
        tick++;
        track.clearFrom(0);
        return;
      }
      feed(at, to);
      at = to;
      paint(at, dt);
      score = 88.1 + (at / LOOP_MS) * 5.14;
    };
    raf = requestAnimationFrame(f);
    return () => cancelAnimationFrame(raf);
  });
  const rem = $derived.by(() => {
    void rowW;
    return parseFloat(getComputedStyle(document.documentElement).getPropertyValue('--scale')) || 1;
  });
</script>

<div class="pv" bind:this={box} style:visibility={shown ? null : 'hidden'}>
  <main
    class="stage"
    data-skin="stage"
    data-phase="singing"
    bind:clientWidth={W}
    style:height="{H}px"
    aria-label={t('skin.preview')}
  >
    {#if back}<img class="back" src={back} alt="" />{/if}<i class="veil" style:background={veil}
    ></i>
    {#if ui.pitch.style !== 'off'}<canvas
        bind:this={laneEl}
        style:top="{laneAt.y * 100}%"
        style:height="{laneAt.h * 100}%"
      ></canvas>{/if}
    <canvas
      bind:this={lyricEl}
      class="ly"
      style:top="{words_ * 100}%"
      style:height="{(0.95 - words_) * 100}%"
    ></canvas>
    <div class="song" data-skin="stage-song">
      <b class="cut">{song?.title ?? t('skin.preview_song')}</b><span class="cut">
        {song?.artist ?? t('skin.preview_artist')}
      </span>
    </div>
    <strong class="num" data-skin="score">{score.toFixed(2)}</strong>
  </main>
  <div class="ranks">
    {#each RANKS as r (r)}<Rank rank={r} size={0} />{/each}
  </div>
  <div class="judges">
    {#each JUDGES as j (j)}{#if ui.draw.judges[j]}<img
          src={ui.draw.judges[j]}
          alt={judges[j]}
        />{:else}<b style:color={ui.draw.judge[j]}>{judges[j]}</b>{/if}{/each}
  </div>
  {#if song}<div class="list">
      <!-- The list background is behind, to show whether the text is legible -->
      {#if list}<img src={list} alt="" />{/if}
      <ul data-skin="song-list" bind:clientWidth={rowW} style:height="{176 * rem}px">
        {#each [song, songs.find((s) => s !== song && s.cover) ?? song] as s, i (i)}<SongRow
            song={s}
            sample
            on={!i}
            open={false}
            narrow={rowW / rem < 540}
            place={{
              x: i ? 18 : 0,
              y: (i ? 132 : 48) * rem,
              h: (i ? 70 : 88) * rem,
              near: i ? 0 : 1,
              far: i ? 0.4 : 0,
            }}
            {rem}
            at={undefined}
            today={0}
          />{/each}
      </ul>
    </div>{/if}
</div>

<style>
  :global(html, body, #app) {
    height: auto;
    overflow: hidden;
  }
  .pv {
    display: grid;
    gap: 28px;
    padding: 0 0 4px;
  }
  .stage {
    position: relative;
    overflow: hidden;
    border-radius: 12px;
    background: #000;
    container-type: inline-size;
  }
  .back,
  .veil {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  canvas {
    position: absolute;
    left: 0;
    width: 100%;
  }
  .ly {
    left: 4%;
    width: 92%;
  }
  .song {
    position: absolute;
    left: 3%;
    top: 3.4%;
    max-width: 60%;
    text-shadow: 0 1px 8px rgb(0 0 0 / 0.6);
    line-height: 1.35;
  }
  .song b,
  .song span {
    display: block;
  }
  .song b {
    font-weight: 700;
    font-size: max(14px, 2.5cqi);
  }
  .song span {
    font-size: max(12px, 1.8cqi);
    color: var(--ink-2);
  }
  strong {
    position: absolute;
    right: 3%;
    top: 3%;
    font-size: max(20px, 4.6cqi);
    font-weight: 900;
    line-height: 1.1;
    letter-spacing: -0.02em;
    text-shadow: 0 2px 14px rgb(0 0 0 / 0.55);
  }
  .ranks {
    display: grid;
    grid-template-columns: repeat(10, auto);
    justify-content: space-between;
    align-items: center;
    gap: 14px 10px;
    font-size: clamp(24px, 5.6vw, 40px);
  }
  .ranks :global(img) {
    max-width: 100%;
  }
  .judges {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 14px 40px;
    font-size: 30px;
    font-weight: 900;
    line-height: 1;
  }
  .judges img {
    height: 48px;
    width: auto;
    max-width: 200px;
    object-fit: contain;
  }
  .list {
    position: relative;
    overflow: hidden;
    border-radius: 12px;
    padding: 14px 0 14px 14px;
    background: #0b0b0e;
  }
  .list > img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
    opacity: 0.55;
  }
  ul {
    position: relative;
  }
  ul :global(li) {
    animation: none;
    left: 0;
  }
  @media (max-width: 560px) {
    .ranks {
      grid-template-columns: repeat(5, 1fr);
      justify-items: center;
      font-size: 30px;
    }
    .judges {
      gap: 14px 24px;
      font-size: 24px;
    }
    .judges img {
      height: 38px;
      max-width: 30vw;
    }
  }
</style>
