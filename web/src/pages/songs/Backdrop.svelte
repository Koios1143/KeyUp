<script lang="ts">
  import { untrack } from 'svelte';
  import { fileUrl, type Song } from '@/lib/api';
  import { beat } from '@/lib/ui/beat';
  import { motion } from '@/lib/ui/motion';
  /** 選中歌曲的封面。換歌時新的淡入並朝選取方向微移，舊的留在下面，畫面不會變黑。 */
  let { song, dir, quiet = false, el = $bindable() }: { el?: HTMLElement; song: Song | null; /** 選取往下是 1、往上是 -1 */ dir: number; /** 效能不足時不跟拍 */ quiet?: boolean } = $props();
  type Layer = { id: string; url: string | null; color: string; dir: number; /** 亮的封面先壓暗，上面的文字才看得清楚 */ dim: number };
  /** 封面平均有多亮（0 到 1）；讀不到像素時當成中等。 */
  function bright(i: HTMLImageElement) { try { const c = document.createElement('canvas'); c.width = 16; c.height = 9; const g = c.getContext('2d', { willReadFrequently: true })!; g.drawImage(i, 0, 0, 16, 9); const d = g.getImageData(0, 0, 16, 9).data; let n = 0; for (let k = 0; k < d.length; k += 4) n += 0.3 * d[k] + 0.59 * d[k + 1] + 0.11 * d[k + 2]; return n / (d.length / 4) / 255; } catch { return 0.5; } }
  let layers = $state.raw<Layer[]>([]);
  const id = $derived(song?.id ?? '');
  $effect(() => {
    if (!id) return; const [s, d, first] = untrack(() => [song!, dir, !layers.length] as const); let on = true;
    // 快速捲動時只載入停下來的那一首。
    const wait = setTimeout(async () => {
      const url = s.cover ? fileUrl(s.id, s.cover.path) : null; let dim = 0; if (url) { const i = new Image(); i.src = url; await i.decode().then(() => (dim = Math.max(0, Math.min(0.58, (bright(i) - 0.5) * 1.2))), () => {}); } if (!on) return;
      layers = [...layers.slice(-1), { id: `${s.id}:${performance.now()}`, url, color: s.color ?? '#141418', dir: d, dim }];
    }, first ? 0 : 90);
    return () => { on = false; clearTimeout(wait); };
  });
  $effect(() => { const e = el; if (!e || quiet) return; let was = 0; const off = beat.on((t) => { const k = t && motion() === 'full' ? t.pulse : 0; if (Math.abs(k - was) < 0.004) return; was = k; e.style.transform = k ? `scale(${1 + k * 0.012})` : ''; }); return () => { off(); e.style.transform = ''; }; });
</script>

<div class="all" bind:this={el}>
  {#each layers as l (l.id)}<div class="bg" style:--d="{l.dir * 2.2}%" style:background-color={l.color} style:background-image={l.url ? `linear-gradient(rgb(6 6 7 / ${l.dim}), rgb(6 6 7 / ${l.dim})), url("${l.url}")` : `linear-gradient(200deg, ${l.color}, #0c0c0f 78%)`} onanimationend={() => { const i = layers.indexOf(l); if (i > 0) layers = layers.slice(i); }}></div>{/each}
</div>

<style>
  .all { position: absolute; inset: 0; will-change: transform; } .bg { position: absolute; inset: -2% 0; background-size: cover; background-position: center; animation: show .42s var(--ease) both; }
  @keyframes show { from { opacity: 0; transform: translateY(var(--d)); } } :global(.calm-motion) .bg { --d: 0% !important; }
</style>
