<script lang="ts">
  import { ChevronLeft, ChevronRight, LocateFixed } from '@lucide/svelte';
  import { untrack } from 'svelte';
  import type { Chart, Part, ScoreResult } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { glide } from '@/lib/ui/motion';
  import { distance } from '@/lib/ui/card/color';
  import { skin } from '@/lib/state/skin.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import Slider from '@/lib/ui/Slider.svelte';
  import { clock } from '@/lib/ui/format';
  import { hasWords } from '@/stage/chart/prepare';
  import { foldTrace, isMine, pitchSpan, rowAt, type Row } from './view';

  /**
   * Pitch map of the whole song. Scrolling is left to the browser (touch inertia, keyboard and
   * scrollbar all work), and the canvas draws only the visible part.
   */
  let {
    chart,
    score,
    part,
    key,
    duration,
    rows,
    me,
    voice,
    selected = $bindable(),
    playhead = null,
    onpick,
  }: {
    chart: Chart;
    score: ScoreResult;
    part: Part;
    key: number;
    duration: number;
    rows: Row[];
    me: string;
    voice: string;
    selected: string | null;
    playhead?: number | null;
    /** A line was chosen, by pressing it or with the previous and next buttons (`step`) */
    onpick: (r: Row, step: boolean) => void;
  } = $props();
  let box = $state<HTMLDivElement>(),
    cv = $state<HTMLCanvasElement>(),
    strip = $state<HTMLCanvasElement>(),
    W = $state(800),
    H = $state(300),
    left = $state(0),
    zoom = $state(0.11),
    font = $state(0),
    /** Whether the view goes along with the playback; moving the view by hand turns it off */
    along = $state(true);
  const words = $derived(hasWords(chart));
  const pitched = $derived(
    chart.notes.filter((n) => words(n) && !(n.line != null && chart.lines[n.line]?.spoken)),
  );
  const notes = $derived(
      pitched
        .filter((n) => isMine(n, part))
        .map((n) => ({ ...n, midi: n.midi + key }))
        .sort((a, b) => a.start_ms - b.start_ms),
    ),
    others = $derived(
      pitched.filter((n) => !isMine(n, part)).map((n) => ({ ...n, midi: n.midi + key })),
    );
  const folded = $derived(foldTrace(score.trace, score.trace_hop_ms, notes, chart)),
    span = $derived(pitchSpan(notes)),
    total = $derived(Math.max(W, duration * zoom)),
    minZoom = $derived(Math.max(0.005, W / duration));
  // When the user's color is too close to the "off pitch" color, the singing is drawn in white
  // instead.
  const HUE = $derived(skin.look.draw.judge);
  const line = $derived(distance(me, HUE.miss) < 18 ? '#ffffff' : me);
  const LYRIC = 40,
    y = (m: number) => {
      const [lo, hi] = span;
      return 14 + (1 - (m - lo) / (hi - lo)) * (H - LYRIC - 28);
    };

  $effect(() => {
    const el = box;
    if (!el) return;
    const o = new ResizeObserver(() => {
      W = el.clientWidth;
      H = el.clientHeight;
    });
    o.observe(el);
    document.fonts
      .load('700 16px "Noto Sans TC Variable"', rows[0]?.text ?? '字')
      .then(() => font++);
    return () => o.disconnect();
  });
  /** Where the last jump put the view. Scrolling to any other place was done by hand. */
  let put = 0;
  function jump(to: number) {
    if (!box) return;
    box.scrollTo({ left: to, behavior: 'instant' });
    put = box.scrollLeft;
  }
  function scrolled() {
    // The last scroll event can come after the page was left
    if (!box) return;
    left = box.scrollLeft;
    if (Math.abs(left - put) > 1) along = false;
  }
  /** Go back to the playback position and along with it. */
  export function follow() {
    along = true;
  }
  /** Move a given time to the middle of the view. */
  export function show(ms: number, smooth = true) {
    box?.scrollTo({ left: ms * zoom - W / 2, behavior: smooth ? glide() : 'instant' });
  }
  // The intro has no content, so start at the first line.
  let placed = false;
  $effect(() => {
    if (placed || !rows.length || !box || total <= W) return;
    placed = true;
    const ms = rows[0].line.start_ms;
    requestAnimationFrame(() => {
      if (!selected) jump(ms * zoom - Math.min(40, W * 0.06));
    });
  });
  // Reads the view without depending on it: scrolling must not bring the view back.
  $effect(() => {
    if (playhead === null || !along) return;
    const at = playhead;
    untrack(() => {
      const x = at * zoom - left;
      if (x < 0 || x > W * 0.8) jump(at * zoom - W * 0.2);
    });
  });
  function setZoom(z: number, at = W / 2) {
    const v = Math.min(0.4, Math.max(minZoom, z)),
      ms = (left + at) / zoom;
    zoom = v;
    requestAnimationFrame(() => jump(ms * v - at));
  }

  function fit(c: HTMLCanvasElement, w: number, h: number) {
    const d = Math.min(3, devicePixelRatio || 1);
    if (c.width !== Math.round(w * d) || c.height !== Math.round(h * d)) {
      c.width = Math.round(w * d);
      c.height = Math.round(h * d);
    }
    const g = c.getContext('2d')!;
    g.setTransform(d, 0, 0, d, 0, 0);
    g.clearRect(0, 0, w, h);
    return g;
  }
  $effect(() => {
    void font;
    if (!cv || !W) return;
    const g = fit(cv, W, H),
      x = (ms: number) => ms * zoom - left,
      t0 = left / zoom,
      t1 = (left + W) / zoom,
      unit = (H - LYRIC - 28) / (span[1] - span[0]),
      bar = Math.min(16, Math.max(5, unit * 1.1));
    const sel = rows.find((r) => r.line.id === selected);
    if (sel) {
      g.fillStyle = 'rgba(255,255,255,.07)';
      g.fillRect(x(sel.line.start_ms) - 8, 0, (sel.line.end_ms - sel.line.start_ms) * zoom + 16, H);
    }
    const [lo, hi] = span;
    g.fillStyle = 'rgba(255,255,255,.07)';
    for (let m = Math.ceil(lo); m <= hi; m++)
      if (m % 12 === 0) g.fillRect(0, Math.round(y(m)), W, 1);
    const draw = (list: typeof notes, fill: string) => {
      g.fillStyle = fill;
      for (const n of list) {
        if (n.end_ms < t0 || n.start_ms > t1) continue;
        g.beginPath();
        g.roundRect(
          x(n.start_ms),
          y(n.midi) - bar / 2,
          Math.max(2, (n.end_ms - n.start_ms) * zoom - 1.5),
          bar,
          bar / 2,
        );
        g.fill();
      }
    };
    draw(others, 'rgba(255,255,255,.1)');
    draw(notes, 'rgba(255,255,255,.3)');
    // Singing: the user's color when close to the target, another color when off by more than 1
    // semitone; the position itself already shows how far off.
    const { midi } = folded,
      hop = score.trace_hop_ms,
      a = Math.max(0, Math.floor(t0 / hop) - 1),
      b = Math.min(midi.length, Math.ceil(t1 / hop) + 1);
    let ni = notes.findIndex((n) => n.end_ms >= t0 - 500),
      pen = false,
      off = false;
    if (ni < 0) ni = notes.length;
    g.lineWidth = Math.min(3.2, Math.max(1.6, bar * 0.28));
    g.lineJoin = g.lineCap = 'round';
    g.beginPath();
    g.strokeStyle = line;
    for (let k = a; k < b; k++) {
      const m = midi[k];
      if (Number.isNaN(m)) {
        if (pen) {
          g.stroke();
          g.beginPath();
          pen = false;
        }
        continue;
      }
      const ms = k * hop;
      while (ni < notes.length - 1 && notes[ni].end_ms < ms) ni++;
      const n = notes[ni],
        bad = !!n && ms > n.start_ms + 80 && ms < n.end_ms && Math.abs(m - n.midi) > 1,
        px = x(ms),
        py = Math.min(H - LYRIC - 4, Math.max(4, y(m)));
      if (pen && bad !== off) {
        g.lineTo(px, py);
        g.stroke();
        g.beginPath();
        pen = false;
      }
      if (!pen) {
        g.strokeStyle = bad ? HUE.miss : line;
        g.moveTo(px, py);
        pen = true;
      } else g.lineTo(px, py);
      off = bad;
    }
    if (pen) g.stroke();
    const base = H - 14;
    g.textBaseline = 'alphabetic';
    for (const r of rows) {
      if (r.line.end_ms < t0 - 500 || r.line.start_ms > t1 + 500) continue;
      const w = (r.line.end_ms - r.line.start_ms) * zoom;
      g.fillStyle = HUE[r.score.judge];
      g.fillRect(x(r.line.start_ms), H - 5, Math.max(1, w - 2), 3);
      g.font =
        '700 16px "Noto Sans TC Variable","Noto Sans SC Variable","Noto Sans JP Variable","Noto Sans KR Variable",sans-serif';
      const text = g.measureText(r.text).width;
      g.fillStyle = r === sel ? '#fff' : 'rgba(255,255,255,.74)';
      if (text > w * 1.25) {
        if (w > 60) {
          g.save();
          g.beginPath();
          g.rect(x(r.line.start_ms), 0, w - 8, H);
          g.clip();
          g.fillText(r.text, x(r.line.start_ms), base);
          g.restore();
        }
      } else {
        // Per-character text aligns with the notes; Latin words are wider and would overlap, so the
        // whole line is shown continuously.
        let end = -1e9,
          clash = false;
        for (const k of r.line.tokens) {
          const s = x(k.start_ms);
          if (s < end) {
            clash = true;
            break;
          }
          end = s + g.measureText(k.text.trimEnd()).width;
        }
        if (clash) g.fillText(r.text, x(r.line.start_ms), base);
        else for (const k of r.line.tokens) g.fillText(k.text, x(k.start_ms), base);
      }
    }
    if (playhead !== null) {
      g.fillStyle = '#fff';
      g.fillRect(x(playhead) - 1, 0, 2, H - LYRIC + 8);
    }
  });
  $effect(() => {
    if (!strip || !W) return;
    const h = 44,
      g = fit(strip, W, h),
      k = W / duration;
    for (const r of rows) {
      const bh = Math.max(3, (r.score.score / 100) * (h - 8));
      g.fillStyle =
        r.score.judge === 'miss'
          ? HUE.miss
          : r.score.judge === 'good'
            ? HUE.good
            : 'rgba(255,255,255,.42)';
      g.fillRect(
        r.line.start_ms * k,
        h - bh,
        Math.max(1.5, (r.line.end_ms - r.line.start_ms) * k - 1.5),
        bh,
      );
    }
    if (total > W + 1) {
      g.strokeStyle = '#fff';
      g.lineWidth = 2;
      g.fillStyle = 'rgba(255,255,255,.12)';
      g.beginPath();
      g.roundRect((left / total) * W + 1, 1, Math.max(8, (W / total) * W - 2), h - 2, 6);
      g.fill();
      g.stroke();
    }
  });
  let down: [number, number, number] | null = null;
  function drag(e: PointerEvent) {
    if (e.type === 'pointerdown') {
      (e.currentTarget as Element).setPointerCapture(e.pointerId);
    } else if (!e.buttons) return;
    const r = strip!.getBoundingClientRect();
    box?.scrollTo({ left: ((e.clientX - r.left) / W) * total - W / 2, behavior: 'instant' });
  }
  function pointer(e: PointerEvent) {
    if (e.type === 'pointerdown') down = [e.clientX, e.clientY, box!.scrollLeft];
    else if (!down) return;
    // Touch is scrolled by the browser; mouse dragging is handled here.
    else if (e.type === 'pointermove') {
      if (e.pointerType === 'mouse' && e.buttons) box!.scrollLeft = down[2] - (e.clientX - down[0]);
    } else {
      if (e.type === 'pointerup' && Math.hypot(e.clientX - down[0], e.clientY - down[1]) < 6) {
        const r = rowAt(
          rows,
          (e.clientX - box!.getBoundingClientRect().left + box!.scrollLeft) / zoom,
        );
        if (r) onpick(r, false);
        else selected = null;
      }
      down = null;
    }
  }
  const step = (d: number) => {
    const i = rows.findIndex((r) => r.line.id === selected),
      at = i >= 0 ? i + d : rows.findIndex((r) => r.line.end_ms > (left + W / 2) / zoom);
    const r = rows[Math.min(rows.length - 1, Math.max(0, at))];
    if (r) onpick(r, true);
  };
</script>

<div class="head">
  <p class="legend">
    <span><i class="n"></i>{t('profile.result.target')}</span>{#if score.trace.length}<span>
        <i class="v" style:background={line}></i>{voice}
      </span><span><i class="v o"></i>{t('profile.result.off')}</span>{/if}
  </p>
  <div class="z">
    {#if playhead !== null && !along}<Button variant="ghost" onclick={follow}>
        <LocateFixed size={18} />{t('profile.result.follow')}
      </Button>{/if}<IconButton label={t('profile.result.prev')} onclick={() => step(-1)}>
      <ChevronLeft />
    </IconButton><IconButton label={t('profile.result.next')} onclick={() => step(1)}>
      <ChevronRight />
    </IconButton>
    <div class="s">
      <Slider
        label={t('profile.result.zoom')}
        hideLabel
        min={0}
        max={1}
        step={0.01}
        value={Math.log(zoom / minZoom) / Math.log(0.4 / minZoom)}
        oninput={(v) => setZoom(minZoom * (0.4 / minZoom) ** v)}
      />
    </div>
  </div>
</div>
<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
<div
  class="map"
  bind:this={box}
  tabindex="0"
  role="region"
  aria-label={t('profile.result.map_label')}
  onscroll={scrolled}
  onpointerdown={pointer}
  onpointermove={pointer}
  onpointerup={pointer}
  onpointercancel={pointer}
  onwheel={(e) => {
    if (e.ctrlKey) {
      e.preventDefault();
      setZoom(zoom * Math.exp(-e.deltaY / 300), e.offsetX);
    }
  }}
>
  <canvas bind:this={cv} style:width="{W}px" style:height="{H}px"></canvas>
  <div style:width="{total}px"></div>
</div>
<canvas class="strip" bind:this={strip} aria-hidden="true" onpointerdown={drag} onpointermove={drag}
></canvas>
<p class="foot num">
  <span>0:00</span><span>
    {folded.moved
      ? t('profile.result.octave')
      : score.trace.length
        ? ''
        : t('profile.result.no_trace')}
  </span><span>{clock(duration)}</span>
</p>

<style>
  .head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 8px 24px;
  }
  .legend {
    display: flex;
    flex-wrap: wrap;
    gap: 4px 20px;
    font-size: var(--t-sm);
    color: var(--ink-2);
  }
  .legend span {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .n {
    width: 20px;
    height: 10px;
    border-radius: 5px;
    background: rgb(255 255 255 / 0.3);
  }
  .v {
    width: 18px;
    height: 3px;
    border-radius: 2px;
  }
  .o {
    background: #ff9a8a;
  }
  .z {
    display: flex;
    align-items: center;
  }
  .z > :global(button) {
    flex: none;
  }
  .s {
    width: 150px;
    min-width: 60px;
    margin-left: 10px;
  }
  .map {
    position: relative;
    display: flex;
    height: clamp(240px, 38dvh, 620px);
    overflow-x: auto;
    overflow-y: hidden;
    scrollbar-width: none;
    cursor: grab;
    user-select: none;
    -webkit-user-select: none;
  }
  .map:active {
    cursor: grabbing;
  }
  .map canvas {
    position: sticky;
    left: 0;
    flex: none;
    margin-right: -100%;
  }
  .map > div {
    flex: none;
    height: 1px;
  }
  .strip {
    width: 100%;
    height: 44px;
    margin-top: 14px;
    cursor: pointer;
    touch-action: none;
  }
  .foot {
    display: flex;
    justify-content: space-between;
    gap: 16px;
    margin-top: 6px;
    font-size: var(--t-xs);
    color: var(--ink-3);
  }
</style>
