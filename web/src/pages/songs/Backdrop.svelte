<script lang="ts">
  import { untrack } from 'svelte';
  import { fileUrl, type Song } from '@/lib/api';
  import { motion } from '@/lib/ui/motion';
  import { skin } from '@/lib/state/skin.svelte';
  /** 選中歌曲的封面。換歌時新的淡入，舊的留在下面，畫面不會變黑。畫面會跟著滑鼠稍微移動，不跟拍子動。 */
  let {
    song,
    quiet = false,
    el = $bindable(),
  }: { el?: HTMLElement; song: Song | null; /** 效能不足時不移動 */ quiet?: boolean } = $props();
  type Layer = {
    id: string;
    url: string | null;
    color: string;
    /** 亮的封面先壓暗，上面的文字才看得清楚 */ dim: number;
  };
  /** 封面平均有多亮（0 到 1）；別的網站的圖讀不到像素，當成偏亮來壓暗。 */
  function bright(i: HTMLImageElement) {
    try {
      const c = document.createElement('canvas');
      c.width = 16;
      c.height = 9;
      const g = c.getContext('2d', { willReadFrequently: true })!;
      g.drawImage(i, 0, 0, 16, 9);
      const d = g.getImageData(0, 0, 16, 9).data;
      let n = 0;
      for (let k = 0; k < d.length; k += 4) n += 0.3 * d[k] + 0.59 * d[k + 1] + 0.11 * d[k + 2];
      return n / (d.length / 4) / 255;
    } catch {
      return 0.8;
    }
  }
  let layers = $state.raw<Layer[]>([]),
    made = 0;
  /** skin 有自己的列表背景時，換歌不換背景 */ const own = $derived(skin.look.draw.list);
  const id = $derived(own ?? song?.id ?? '');
  $effect(() => {
    if (!id) return;
    const mine = own,
      s = untrack(() => song);
    if (!mine && !s) return;
    let on = true;
    void (async () => {
      const url = mine ?? (s?.cover ? fileUrl(s.id, s.cover.path) : null);
      let dim = 0;
      if (url) {
        const i = new Image();
        i.src = url;
        await i.decode().then(
          () => (dim = Math.max(0, Math.min(0.58, (bright(i) - 0.5) * 1.2))),
          () => {},
        );
      }
      if (!on) return;
      // 沒有封面時這裡會同步執行，不能讓 effect 依賴 layers，否則會一直重跑
      layers = [
        ...untrack(() => layers).slice(-1),
        { id: `${++made}`, url, color: (!mine && s?.color) || '#141418', dim },
      ];
    })();
    return () => {
      on = false;
    };
  });
  // 滑鼠離中心越遠，背景往同方向移動越多，最多約畫面的百分之一；放大百分之二，邊緣不會露出來。
  $effect(() => {
    const e = el;
    if (!e || quiet) return;
    let raf = 0,
      last = 0,
      x = 0,
      y = 0,
      tx = 0,
      ty = 0;
    const step = (now: number) => {
      const k = 1 - Math.exp(-Math.min(50, now - last) / 90);
      last = now;
      x += (tx - x) * k;
      y += (ty - y) * k;
      e.style.transform = `translate3d(${x.toFixed(2)}px, ${y.toFixed(2)}px, 0) scale(1.02)`;
      raf = Math.abs(tx - x) + Math.abs(ty - y) > 0.05 ? requestAnimationFrame(step) : 0;
    };
    const move = (m: PointerEvent) => {
      if (m.pointerType !== 'mouse' || motion() !== 'full') return;
      tx = (m.clientX / innerWidth - 0.5) * innerWidth * 0.018;
      ty = (m.clientY / innerHeight - 0.5) * innerHeight * 0.018;
      if (!raf) {
        last = performance.now();
        raf = requestAnimationFrame(step);
      }
    };
    e.style.transform = motion() === 'full' ? 'scale(1.02)' : '';
    addEventListener('pointermove', move, { passive: true });
    return () => {
      removeEventListener('pointermove', move);
      cancelAnimationFrame(raf);
      e.style.transform = '';
    };
  });
</script>

<div class="all" bind:this={el}>
  {#each layers as l (l.id)}<div
      class="bg"
      style:background-color={l.color}
      style:background-image={l.url
        ? `linear-gradient(rgb(6 6 7 / ${l.dim}), rgb(6 6 7 / ${l.dim})), url("${l.url}")`
        : `linear-gradient(200deg, ${l.color}, #0c0c0f 78%)`}
      onanimationend={() => {
        const i = layers.indexOf(l);
        if (i > 0) layers = layers.slice(i);
      }}
    ></div>{/each}
</div>

<style>
  .all {
    position: absolute;
    inset: 0;
    will-change: transform;
  }
  .bg {
    position: absolute;
    inset: 0;
    background-size: cover;
    background-position: center;
    animation: show 0.5s var(--ease) both;
  }
  @keyframes show {
    from {
      opacity: 0;
    }
  }
</style>
