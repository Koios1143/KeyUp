<script lang="ts" module>
  import type { BackgroundItem } from '@/lib/api/types';
  type Media = HTMLImageElement | HTMLVideoElement;
  type Layer = {
    key: number;
    item: BackgroundItem;
    el: Media | null;
    /** 可以顯示了 */ ready: boolean;
    on: boolean;
    /** 太亮的畫面要多壓暗多少 */ veil: number;
    shownMs: number;
    waitMs: number;
    stuckMs: number;
    at: number;
  };
  const FADE_MS = 700,
    TICK_MS = 200,
    /** 該換了但下一個還沒載入，最多等這麼久 */ WAIT_MS = 15_000,
    /** 靜態顯示影片時取第一秒，許多影片開頭是全黑 */ STILL_S = 1;
</script>

<script lang="ts">
  import { onMount } from 'svelte';
  import { fade } from 'svelte/transition';
  import { due, glare, type Rotation } from '../render/rotation';
  import Blur from './Blur.svelte';
  /** 輪播背景。最多同時有兩個圖片或影片：目前的，加上正在淡出的或預先載入的下一個。 */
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
    /** 準備與成績畫面 */ blurred: boolean;
    /** 影片只顯示靜態畫面 */ still: boolean;
    /** 換圖時淡入 */ smooth: boolean;
    /** 歌曲暫停 */ paused: () => boolean;
    /** 已經蓋住整個畫面 */ filled?: boolean;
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
  /** 歌詞所在的下半部縮成幾十個點，用來看亮不亮。 */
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
    // `current` 被清掉代表目前的檔案播到一半壞了；不在清單上代表已被刪除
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
    if (v.paused) void v.play().catch(() => {}); // 只有這一部時，播完後 play() 會從頭開始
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

  /** 瀏覽器不支援影像編碼（例如 HEVC）但支援聲音時不會報錯，只是沒有畫面。 */
  function loaded(l: Layer, v: HTMLVideoElement) {
    if (!v.videoWidth) failed(l.key);
    else if (still && v.currentTime < STILL_S && v.duration > STILL_S * 1.5)
      v.currentTime = STILL_S;
    else ready(l.key);
  }
  /** 記住元素；離開時停止下載並釋放解碼器。 */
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
