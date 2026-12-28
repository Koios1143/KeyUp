<!--
  Preview controls and lyrics: choose where to start listening, or tap a line to start from it.
-->
<script lang="ts">
  import { Pause, Play } from '@lucide/svelte';
  import { api, type Chart, type Song } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { hushPreview, noListening } from '@/lib/state/where.svelte';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import { motion } from '@/lib/ui/motion';
  import Seek from '@/stage/ui/Seek.svelte';
  import { previewer } from './preview.svelte';
  import { lineAt, sungLines, type Sung } from './lines';

  let {
    song,
    key = 0,
    fill = false,
  }: {
    song: Song;
    key?: number;
    /** Fill the remaining height; otherwise use a fixed height */
    fill?: boolean;
  } = $props();
  let lines = $state.raw<Sung[]>([]),
    pos = $state(0),
    box = $state<HTMLElement>(),
    touched = 0;
  const mine = $derived(previewer.heard === song.id),
    playing = $derived(mine && !previewer.paused),
    timed = $derived(song.readiness.timing),
    now = $derived(timed ? lineAt(lines, pos) : -1);
  const note = $derived.by(() => {
    if (playing) return '';
    const no = noListening();
    return no === 'host'
      ? t('common.host_playing')
      : no === 'mic'
        ? t('songs.listen.mic')
        : hushPreview()
          ? t('songs.listen.busy')
          : '';
  });

  $effect(() => {
    const id = song.id;
    lines = [];
    pos = song.preview_ms;
    touched = 0;
    if (!song.readiness.lyrics || song.hide_lyrics) return;
    let live = true;
    api.chart(id).then(
      (c: Chart) => {
        if (live) lines = sungLines(c);
      },
      () => {},
    );
    return () => {
      live = false;
    };
  });
  $effect(() => {
    if (!mine) return;
    const f = () => {
      pos = previewer.position() ?? pos;
    };
    f();
    const id = setInterval(f, 150);
    return () => clearInterval(id);
  });
  $effect(() => {
    previewer.tune(key);
  });
  // Once a microphone is open, the preview would be picked up by it.
  $effect(() => {
    if (previewer.asked && noListening()) previewer.stop();
  });
  $effect(() => {
    const id = song.id;
    return () => {
      if (previewer.asked === id) previewer.stop();
    };
  });
  // Scroll along with the current line; do not take over while the lyrics are being scrolled by
  // hand.
  $effect(() => {
    const e = box,
      l = e?.children[now] as HTMLElement | undefined;
    if (!e || !l || Date.now() - touched < 4000) return;
    e.scrollTo({
      top: l.offsetTop - (e.clientHeight - l.offsetHeight) / 2,
      behavior: playing && motion() !== 'off' ? 'smooth' : 'auto',
    });
  });
  const hold = () => (touched = Date.now());
  function from(ms: number) {
    touched = 0;
    if (previewer.listen(song, ms)) pos = ms;
  }
</script>

<svelte:document onvisibilitychange={() => previewer.hush(document.hidden)} />

<section class={{ fill }} aria-label={t('songs.listen.title')}>
  {#if lines.length}
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <ol bind:this={box} ontouchmove={hold} onwheel={hold}>
      {#each lines as l, i (l.id)}<li class={{ now: i === now, soft: l.background }}>
          {#if timed}<button
              aria-current={i === now ? 'true' : undefined}
              onclick={() => from(Math.max(0, l.start_ms - 400))}
            >
              {l.text}
            </button>{:else}{l.text}{/if}
        </li>{/each}
    </ol>
  {/if}
  <div class="bar">
    <IconButton
      label={t(playing ? 'songs.listen.pause' : 'songs.listen.play')}
      onclick={() => {
        if (playing) previewer.pause();
        else previewer.listen(song, mine ? undefined : pos);
      }}
    >
      {#if playing}<Pause fill="currentColor" />{:else}<Play fill="currentColor" />{/if}
    </IconButton><Seek
      {pos}
      duration={song.duration_ms}
      sections={song.sections}
      loop={null}
      from={null}
      onseek={from}
    />
  </div>
  {#if note}<p>{note}</p>{/if}
</section>

<style>
  section {
    display: flex;
    flex-direction: column;
    min-height: 0;
  }
  .fill {
    flex: 1 1 0;
    min-height: 220px;
    margin-bottom: 14px;
    justify-content: flex-end;
  }
  ol {
    position: relative;
    max-height: 340px;
    overflow-y: auto;
    overscroll-behavior: contain;
    padding: 28px 0;
    scrollbar-width: none;
    -webkit-mask: linear-gradient(transparent, #000 32px, #000 calc(100% - 32px), transparent);
    mask: linear-gradient(transparent, #000 32px, #000 calc(100% - 32px), transparent);
  }
  .fill ol {
    flex: 0 1 auto;
    max-height: none;
    min-height: 0;
  }
  li {
    color: var(--ink-2);
    font-weight: 700;
    line-height: 1.4;
    overflow-wrap: anywhere;
    transition: color 0.2s;
  }
  li:not(:has(button)) {
    padding: 6px 0;
  }
  .soft {
    font-size: var(--t-sm);
    font-weight: 500;
  }
  .now {
    color: var(--ink);
  }
  li button {
    width: 100%;
    min-height: 40px;
    padding: 6px 0;
    text-align: left;
    font-weight: inherit;
    color: inherit;
  }
  li button:hover {
    color: var(--ink);
  }
  .now button {
    font-size: 1.12em;
    font-weight: 900;
  }
  .bar {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    align-items: center;
    gap: 8px;
    margin-left: -10px;
  }
  p {
    font-size: var(--t-sm);
    color: var(--ink-2);
  }
</style>
