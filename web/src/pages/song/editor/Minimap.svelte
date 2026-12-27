<script lang="ts">
  import { t } from '@/lib/i18n';
  import { clock } from '@/lib/ui/format';
  import { columns } from './peaks';
  import type { Editor } from './store.svelte';

  let { ed }: { ed: Editor } = $props();
  let host = $state<HTMLDivElement>(),
    cv = $state<HTMLCanvasElement>(),
    w = $state(0);
  const H = 40;
  const k = $derived(w / Math.max(1, ed.duration)),
    a = $derived(Math.max(0, ed.view.t0 * k)),
    b = $derived(Math.min(w, (ed.view.t0 + ed.width / ed.view.scale) * k)),
    o = $derived(ed.doc.offset_ms);
  let raf = 0;
  $effect(() => {
    const doc = ed.doc,
      p = ed.shownPeaks,
      conf = ed.pending,
      sec = ed.song?.sections ?? [];
    if (!cv || !w) return;
    cancelAnimationFrame(raf);
    raf = requestAnimationFrame(() => {
      if (!cv) return;
      const d = Math.min(3, devicePixelRatio || 1);
      cv.width = Math.round(w * d);
      cv.height = Math.round(H * d);
      const g = cv.getContext('2d')!;
      g.scale(d, d);
      if (p) {
        const n = Math.ceil(w),
          c = columns(p, 0, ed.duration / w, n);
        g.fillStyle = 'rgb(255 255 255 / .3)';
        g.beginPath();
        for (let x = 0; x < n; x++)
          g.rect(x, 24 - c[x * 2 + 1] * 11, 1, Math.max(1, (c[x * 2 + 1] - c[x * 2]) * 11));
        g.fill();
      }
      g.fillStyle = 'rgb(255 255 255 / .75)';
      for (const l of doc.lines)
        g.fillRect(
          (l.start_ms + o) * k,
          l.background ? 9 : 5,
          Math.max(1, (l.end_ms - l.start_ms) * k - 0.5),
          3,
        );
      for (const s of sec)
        if (s.kind === 'chorus') {
          g.fillStyle = 'rgb(255 255 255 / .1)';
          g.fillRect(s.start_ms * k, 0, (s.end_ms - s.start_ms) * k, H);
        }
      g.fillStyle = getComputedStyle(cv).getPropertyValue('--warn');
      for (const c of conf) {
        g.beginPath();
        g.arc((c.start_ms + o) * k, 6, 3.5, 0, 7);
        g.fill();
      }
    });
  });
  $effect(() => () => cancelAnimationFrame(raf));
  let grab = -1;
  const x = (e: PointerEvent) => e.clientX - host!.getBoundingClientRect().left;
  function to(px: number) {
    ed.setView({ ...ed.view, t0: px / k - ed.width / ed.view.scale / 2 });
  }
  function down(e: PointerEvent) {
    if (e.button) return;
    host!.setPointerCapture(e.pointerId);
    const p = x(e);
    if (p < a || p > b) to(p);
    grab = p - (a + b) / 2;
  }
  function move(e: PointerEvent) {
    if (grab !== -1 && e.buttons) to(x(e) - grab);
  }
  function keys(e: KeyboardEvent) {
    const s = ed.width / ed.view.scale;
    const d = { ArrowLeft: -s / 4, ArrowRight: s / 4, PageUp: -s, PageDown: s }[e.key];
    if (d === undefined) return;
    e.preventDefault();
    e.stopPropagation();
    ed.setView({ ...ed.view, t0: ed.view.t0 + d });
  }
</script>

<div
  class="m"
  bind:this={host}
  bind:clientWidth={w}
  role="slider"
  tabindex="0"
  aria-label={t('editor.minimap')}
  aria-valuemin={0}
  aria-valuemax={Math.round(ed.duration / 1000)}
  aria-valuenow={Math.max(0, Math.round(ed.view.t0 / 1000))}
  aria-valuetext={clock(Math.max(0, ed.view.t0))}
  onpointerdown={down}
  onpointermove={move}
  onpointerup={() => (grab = -1)}
  onpointercancel={() => (grab = -1)}
  onkeydown={keys}
>
  <canvas bind:this={cv} style:width="{w}px" style:height="{H}px"></canvas>
  {#if ed.range}<i
      class="r"
      style:left="{ed.range.a * k}px"
      style:width="{(ed.range.b - ed.range.a) * k}px"
    ></i>{/if}
  <i class="v" style:left="{a}px" style:width="{Math.max(10, b - a)}px"></i><i
    class="p"
    style:left="{ed.player.at * k}px"
  ></i>
</div>

<style>
  .m {
    position: relative;
    height: 44px;
    touch-action: none;
    cursor: pointer;
  }
  i {
    position: absolute;
    top: 0;
    bottom: 0;
    pointer-events: none;
  }
  .v {
    border: 2px solid rgb(255 255 255 / 0.85);
    border-radius: 6px;
  }
  .r {
    background: rgb(255 255 255 / 0.16);
  }
  .p {
    width: 2px;
    background: var(--bad);
  }
</style>
