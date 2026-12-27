<script lang="ts" module>
  import type { BackgroundItem } from '@/lib/api/types';
  type Media = HTMLImageElement | HTMLVideoElement;
  type Layer = {
    key: number;
    item: BackgroundItem;
    el: Media | null;
    /** Ready to be shown */
    ready: boolean;
    on: boolean;
    /** How much extra to dim a picture that is too bright */
    veil: number;
    shownMs: number;
    waitMs: number;
    stuckMs: number;
    at: number;
  };
  const FADE_MS = 700,
    TICK_MS = 200,
    /** Longest wait when it is time to switch but the next one has not loaded */
    WAIT_MS = 15_000,
    /**
     * When showing a video as a still, take it at the first second, since many videos start
     * completely black
     */
    STILL_S = 1;
</script>

<script lang="ts">
  import { onMount } from 'svelte';
  import { fade } from 'svelte/transition';
  import { due, glare, type Rotation } from '../render/rotation';
  import Blur from './Blur.svelte';
  /**
   * Background slideshow. At most two images or videos exist at once: the current one, plus the one
   * fading out or the preloaded next one.
   */
  let {
    rotation,
    seconds,
    blurred,
    still,
    smooth,
    paused,
    filled = $bindable(false),
  }: {
    rotation: Rotation<BackgroundItem>;
    seconds: number;
    /** Preparing and result screens */
    blurred: boolean;
    /** Videos show only a still image */
    still: boolean;
    /** Fade in when changing images */
    smooth: boolean;
    /** The song is paused */
    paused: () => boolean;
    /** Already covers the whole screen */
    filled?: boolean;
  } = $props();
  let layers = $state<Layer[]>([]),
    keys = 0,
    last = 0;
  const drop = (l: Layer | undefined) => {
    if (l) layers = layers.filter((x) => x.key !== l.key);
  };
  const failed = (key: number) => {
    const l = layers.find((x) => x.key === key);
    if (!l) return;
    rotation.fail(l.item.id, performance.now());
    if (!l.on) drop(l);
  };
  const ready = (key: number) => {
    const l = layers.find((x) => x.key === key);
    if (!l) return;
    if (l.el && !l.ready) l.veil = glare(sample(l.el));
    l.ready = true;
  };
  /**
   * Shrink the lower half, where the lyrics are, to a few dozen points to judge how bright it is.
   */
  function sample(el: Media): Uint8ClampedArray {
    const c = document.createElement('canvas'),
      [w, h] =
        el instanceof HTMLVideoElement
          ? [el.videoWidth, el.videoHeight]
          : [el.naturalWidth, el.naturalHeight];
    c.width = 16;
    c.height = 6;
    const g = c.getContext('2d', { willReadFrequently: true })!;
    try {
      g.drawImage(el, 0, h * 0.45, w, h * 0.55, 0, 0, 16, 6);
      return g.getImageData(0, 0, 16, 6).data;
    } catch {
      return new Uint8ClampedArray();
    }
  }

  function tick() {
    const now = performance.now(),
      step = now - last;
    last = now;
    const shown = layers.filter((l) => l.on),
      cur = shown.at(-1),
      fadeMs = smooth ? FADE_MS : 0;
    if (cur) {
      cur.shownMs += step;
      if (shown.length > 1 && cur.shownMs > fadeMs) drop(shown[0]);
    }
    let next = layers.find((l) => !l.on);
    if (next && !rotation.has(next.item.id)) {
      drop(next);
      next = undefined;
    }
    if (!next && layers.length < 2) {
      const item = rotation.peek(now, !!cur);
      if (item) {
        layers.push({
          key: ++keys,
          item,
          el: null,
          ready: false,
          on: false,
          veil: 0,
          shownMs: 0,
          waitMs: 0,
          stuckMs: 0,
          at: 0,
        });
        next = layers.at(-1);
      }
    }
    // `current` having been cleared means the current file broke midway through playback; not being
    // in the list means it was deleted.
    const lost = !!cur && (rotation.current !== cur.item.id || !rotation.has(cur.item.id)),
      v = cur?.el instanceof HTMLVideoElement ? cur.el : null;
    if (
      next &&
      (!cur ||
        lost ||
        due({
          kind: cur.item.kind,
          still,
          shownMs: cur.shownMs,
          seconds,
          ended: !!v?.ended,
          stuckMs: cur.stuckMs,
        }))
    ) {
      if (next.ready) {
        next.on = true;
        rotation.take(next.item.id);
        if (cur && !smooth) drop(cur);
        v?.pause();
        play(next, step);
      } else if ((next.waitMs += step) > WAIT_MS) failed(next.key);
      else if (cur && !lost && v?.ended === false) play(cur, step);
    } else if (cur && lost && !next) drop(cur);
    else if (cur) play(cur, step);
    filled = layers.some((l) => l.on);
  }
  function play(l: Layer, step: number) {
    const v = l.el;
    if (!(v instanceof HTMLVideoElement)) return;
    if (still || paused()) {
      if (!v.paused) v.pause();
      l.stuckMs = 0;
      return;
    }
    // When this is the only one, play() after it ends starts from the beginning.
    if (v.paused) void v.play().catch(() => {});
    l.stuckMs = v.currentTime === l.at ? l.stuckMs + step : 0;
    l.at = v.currentTime;
  }
  onMount(() => {
    last = performance.now();
    tick();
    const id = setInterval(tick, TICK_MS);
    return () => {
      clearInterval(id);
      filled = false;
    };
  });

  /**
   * When the browser does not support the video codec (such as HEVC) but supports the audio, no
   * error is raised; there is just no picture.
   */
  function loaded(l: Layer, v: HTMLVideoElement) {
    if (!v.videoWidth) failed(l.key);
    else if (still && v.currentTime < STILL_S && v.duration > STILL_S * 1.5)
      v.currentTime = STILL_S;
    else ready(l.key);
  }
  /** Remember the element; on removal stop downloading and release the decoder. */
  const hold = (l: Layer) => (node: Media) => {
    l.el = node;
    return () => {
      if (node instanceof HTMLVideoElement) {
        node.pause();
        node.removeAttribute('src');
        node.load();
      } else node.removeAttribute('src');
    };
  };
</script>

{#each layers as l (l.key)}
  <div class={['layer', { on: l.on }]} style:--fade="{smooth ? FADE_MS : 0}ms">
    {#if l.item.kind === 'video'}<!-- svelte-ignore a11y_media_has_caption --><video
        {@attach hold(l)}
        src={l.item.url}
        muted
        playsinline
        preload="auto"
        disablepictureinpicture
        disableremoteplayback
        onloadeddata={(e) => loaded(l, e.currentTarget)}
        onseeked={() => ready(l.key)}
        onerror={() => failed(l.key)}
      ></video>
    {:else}<img
        {@attach hold(l)}
        src={l.item.url}
        alt=""
        decoding="async"
        onload={() => {
          const el = l.el;
          if (el instanceof HTMLImageElement)
            void el
              .decode()
              .catch(() => {})
              .then(() => ready(l.key));
        }}
        onerror={() => failed(l.key)}
      />{/if}
    {#if blurred && l.ready && l.el}<div class="blur" out:fade={{ duration: smooth ? 400 : 0 }}>
        <Blur media={l.el} onerror={() => {}} />
      </div>{/if}
    {#if l.veil > 0.01}<i style:opacity={l.veil}></i>{/if}
  </div>
{/each}

<style>
  .layer,
  .blur,
  img,
  video,
  i {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
  }
  .layer {
    opacity: 0;
    background: #08090b;
    overflow: hidden;
  }
  img,
  video {
    object-fit: cover;
  }
  i {
    background: #000;
  }
  .on {
    opacity: 1;
    transition: opacity var(--fade) ease-in-out;
  }
  .layer:not(.on) :global(canvas) {
    transition: none;
  }
</style>
