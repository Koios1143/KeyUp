<script lang="ts">
  import { Pause, Play } from '@lucide/svelte';
  import { onMount, untrack } from 'svelte';
  import { fileUrl } from '@/lib/api';
  import { errorText } from '@/lib/api/error';
  import { t } from '@/lib/i18n';
  import { Painter, type Frame, type Scene } from '@/lib/take/paint';
  import type { Cut } from '@/lib/take/range';
  import type { TakeSession } from '@/lib/take/session.svelte';
  import { sizeOf } from '@/lib/take/timing';
  import Cover from '@/lib/ui/Cover.svelte';
  import { clock } from '@/lib/ui/format';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import { videoSync } from '../preview';
  /**
   * Preview identical to the final output. When exporting only a clip, the playback bar covers that
   * clip and repeats from the start.
   */
  let {
    session: s,
    scene,
    pics,
    cut,
    end,
    pos = $bindable(0),
  }: {
    session: TakeSession;
    scene: Scene | null;
    pics: ConstructorParameters<typeof Painter>[1] | null;
    cut: Cut | null;
    end: number;
    pos?: number;
  } = $props();
  const { player, rate, take } = untrack(() => s),
    song = take.song!,
    look = $derived(s.choices.look),
    quiet = $derived(s.choices.kind === 'sound'),
    size = $derived(sizeOf(look.shape, look.res)),
    from = $derived(cut?.from ?? 0),
    to = $derived(cut?.to ?? end),
    playing = $derived(s.state.playing || s.state.waiting);
  let room = $state<HTMLDivElement>(),
    canvas = $state<HTMLCanvasElement>(),
    video = $state<HTMLVideoElement>(),
    W = $state(0),
    H = $state(0),
    ratio = $state<number | null>(null),
    painter = $state.raw<Painter | null>(null),
    dirty = true,
    fitted = false;
  const box = $derived.by(() => {
    const [w, h] = size,
      k = Math.min(W / w, H / h);
    return { w: Math.floor(w * k), h: Math.floor(h * k) };
  });
  onMount(() => {
    pos = player.position;
    const o = new ResizeObserver(() => {
      W = room!.clientWidth;
      H = room!.clientHeight;
    });
    o.observe(room!);
    let raf = 0;
    const tick = () => {
      raf = requestAnimationFrame(tick);
      frame();
    };
    raf = requestAnimationFrame(tick);
    return () => {
      cancelAnimationFrame(raf);
      o.disconnect();
      if (video) {
        video.removeAttribute('src');
        video.load();
      }
    };
  });
  $effect(() => {
    if (!scene || !pics || !canvas) return;
    const p = new Painter(scene, pics, canvas);
    painter = p;
    fitted = false;
    return () => {
      p.dispose();
      painter = null;
    };
  });
  $effect(() => {
    const p = painter,
      { w, h } = box,
      d = Math.min(2, devicePixelRatio || 1);
    if (!p || !w || !h) return;
    p.set(look, Math.round(w * d), Math.round(h * d), ratio);
    fitted = dirty = true;
  });
  $effect(() => {
    painter?.retime(to, cut);
    dirty = true;
  });
  const still = (): Frame | null => {
    const v = video;
    return v && ratio && v.readyState >= 2
      ? { w: v.videoWidth, h: v.videoHeight, draw: (g, ...a) => g.drawImage(v, ...a) }
      : null;
  };
  function frame() {
    const { playing } = s.state,
      at = player.position,
      v = video;
    if (Math.abs(at - pos) > 1) {
      pos = at;
      dirty = true;
    }
    const p = painter;
    if (!p || !fitted) return;
    if (v && ratio && v.readyState >= 1) {
      const want = Math.min(at, v.duration * 1000 - 60);
      if (playing && !quiet && at < v.duration * 1000 - 60) {
        const x = videoSync(v.currentTime * 1000, want, rate);
        if (x.seek !== null && !v.seeking) v.currentTime = x.seek / 1000;
        if (v.playbackRate !== x.rate) v.playbackRate = x.rate;
        if (v.paused) void v.play().catch(() => {});
      } else {
        if (!v.paused) v.pause();
        if (!v.seeking && Math.abs(v.currentTime * 1000 - want) > 20)
          v.currentTime = Math.max(0, want) / 1000;
      }
    }
    if (quiet || (!playing && !dirty)) return;
    dirty = false;
    p.paint(at, still(), playing);
  }
  $effect(() => {
    void quiet;
    dirty = true;
  });
  export function toggle() {
    if (playing) player.pause();
    else player.play();
  }
  /** `ms` is clamped to the export range. */
  export function seek(ms: number) {
    player.seek(Math.max(from, Math.min(cut ? to - 50 : to, ms)));
    pos = player.position;
    dirty = true;
  }
</script>

<div class="room" bind:this={room}>
  <canvas
    bind:this={canvas}
    class={{ gone: quiet }}
    style:width="{box.w}px"
    style:height="{box.h}px"
    onclick={toggle}
    aria-hidden="true"
  ></canvas>
  {#if quiet}<div class="art" aria-hidden="true">
      <Cover {song} size={Math.max(80, Math.min(420, Math.min(W, H) * 0.62))} /><b class="cut">
        {song.title}
      </b><span class="cut">{song.artist}</span>
    </div>{/if}
</div>
{#if song.video}<video
    bind:this={video}
    src={fileUrl(song.id, song.video.path)}
    muted
    playsinline
    preload="auto"
    aria-hidden="true"
    onloadedmetadata={(e) => {
      const v = e.currentTarget;
      ratio = v.videoWidth ? v.videoWidth / v.videoHeight : null;
    }}
    onloadeddata={() => (dirty = true)}
    onseeked={() => (dirty = true)}
    onerror={() => (ratio = null)}
  ></video>{/if}
<div class="bar">
  <IconButton label={t(playing ? 'take.pause' : 'take.play')} onclick={toggle}>
    {#if playing}<Pause />{:else}<Play />{/if}
  </IconButton>
  <input
    type="range"
    min={from}
    max={to}
    step="100"
    value={pos}
    aria-label={t('take.seek')}
    aria-valuetext={clock((pos - from) / rate)}
    style:--v="{Math.max(0, Math.min(1, (pos - from) / (to - from))) * 100}%"
    oninput={(e) => seek(e.currentTarget.valueAsNumber)}
  /><span class="num tm">
    {clock(Math.max(0, pos - from) / rate)} / {clock((to - from) / rate)}
  </span>
</div>
{#if s.state.error || !s.state.ready}<p class="note" role="status">
    {#if s.state.error}<span class="bad">
        {t('take.load_failed')}{t('common.sep.colon')}{errorText(s.state.error)}
      </span>
      <button type="button" class="link" onclick={() => player.retry()}>
        {t('common.retry')}
      </button>{:else}{t('take.loading', { n: Math.floor(s.state.progress * 100) })}{/if}
  </p>{/if}

<style>
  .room {
    position: relative;
    flex: 1;
    min-height: 0;
    display: grid;
    place-items: center;
  }
  canvas {
    display: block;
    border-radius: 6px;
    background: #000;
    cursor: pointer;
  }
  .gone {
    visibility: hidden;
  }
  video {
    position: absolute;
    width: 1px;
    height: 1px;
    opacity: 0;
    pointer-events: none;
  }
  .art {
    position: absolute;
    display: grid;
    justify-items: center;
    gap: 4px;
    max-width: 80%;
  }
  .art b {
    max-width: 100%;
    margin-top: 16px;
    font-size: var(--t-lg);
    font-weight: 900;
  }
  .art span:last-child {
    max-width: 100%;
    color: var(--ink-2);
  }
  .bar {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .tm {
    color: var(--ink-2);
    font-size: var(--t-sm);
    white-space: nowrap;
  }
  .note {
    font-size: var(--t-sm);
    color: var(--ink-2);
  }
  .bad {
    color: var(--bad);
  }
  .link {
    font-size: var(--t-sm);
    color: var(--ink-2);
    text-decoration: underline;
    text-underline-offset: 4px;
    min-height: 32px;
  }
  .link:hover {
    color: var(--ink);
  }
  input {
    flex: 1;
    min-width: 0;
    appearance: none;
    height: 44px;
    background: none;
    cursor: pointer;
  }
  input::-webkit-slider-runnable-track {
    height: 4px;
    border-radius: 2px;
    background: linear-gradient(90deg, var(--ink) var(--v), var(--fill-3) var(--v));
  }
  input::-webkit-slider-thumb {
    appearance: none;
    width: 18px;
    height: 18px;
    margin-top: -7px;
    border-radius: 50%;
    background: var(--ink);
  }
  input::-moz-range-track {
    height: 4px;
    border-radius: 2px;
    background: var(--fill-3);
  }
  input::-moz-range-progress {
    height: 4px;
    border-radius: 2px;
    background: var(--ink);
  }
  input::-moz-range-thumb {
    width: 18px;
    height: 18px;
    border: 0;
    border-radius: 50%;
    background: var(--ink);
  }
  @media (max-width: 759px) {
    .room {
      flex: none;
      height: var(--room, calc(100vw * 9 / 16));
    }
    canvas {
      border-radius: 0;
    }
    .bar {
      padding-inline: 6px 16px;
      gap: 6px;
    }
    .note {
      padding-inline: 16px;
    }
  }
</style>
