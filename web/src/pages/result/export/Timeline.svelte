<script lang="ts">
  import type { Section } from '@/lib/api/types';
  import { t } from '@/lib/i18n';
  import {
    chorusOf,
    MIN_MS,
    moveAll,
    moveEnd,
    moveStart,
    pick,
    sameRange,
    type Marks,
    type Range,
    type Room,
  } from '@/lib/take/range';
  import { stamp } from '@/lib/take/timing';
  /**
   * Timeline of the whole song: drag either end to change the range, drag the middle to move it,
   * click to jump there. Times are song milliseconds; the times displayed are those of the output.
   */
  let {
    range,
    end,
    rate,
    marks,
    lines,
    sections,
    pos,
    best,
    onrange,
    onedge,
    ondrag,
    onseek,
  }: {
    /** null means the whole song */
    range: Range | null;
    end: number;
    rate: number;
    marks: Marks;
    lines: { start_ms: number; end_ms: number }[];
    sections: Section[];
    pos: number;
    /** Where to start when no range has been chosen yet */
    best: number;
    onrange: (r: Range | null) => void;
    /** The end just changed, so the preview can follow it */
    onedge: (ms: number) => void;
    ondrag: (on: boolean, side: 'a' | 'b') => void;
    onseek: (ms: number) => void;
  } = $props();
  type Grip = 'a' | 'b' | 'all';
  let el = $state<HTMLDivElement>(),
    w = $state(1),
    hold = $state<Grip | null>(null);
  const r = $derived<Range>(range ?? [0, end]),
    pc = (ms: number) => `${(Math.max(0, Math.min(end, ms)) / end) * 100}%`,
    px = (ms: number) => (ms / end) * w,
    room = (within: number): Room => ({ marks, end, min: Math.min(end, MIN_MS * rate), within });
  const put = (n: Range, side: 'a' | 'b') => {
      onrange(n[0] <= 0 && n[1] >= end ? null : n);
      onedge(side === 'a' ? n[0] : n[1]);
    },
    change = (g: Grip, from: Range, to: number, within: number) =>
      put(
        g === 'a'
          ? moveStart(from, to, room(within))
          : g === 'b'
            ? moveEnd(from, to, room(within))
            : moveAll(from, to, room(within)),
        g === 'b' ? 'b' : 'a',
      );

  // ── Mouse and touch ──
  let start: { id: number; x: number; from: Range; grip: Grip | null; moved: boolean } | null =
    null;
  /**
   * When the range is very narrow, the handles extend outward so that the middle is left for
   * moving.
   */
  function grip(x: number): Grip | null {
    const a = px(r[0]),
      b = px(r[1]),
      out = 26,
      inside = Math.min(12, (b - a) / 4);
    if (x >= b - inside && x <= b + out) return 'b';
    if (x >= a - out && x <= a + inside) return 'a';
    return range && x > a && x < b ? 'all' : null;
  }
  function down(e: PointerEvent) {
    if (e.button || start) return;
    const x = e.clientX - el!.getBoundingClientRect().left;
    el!.setPointerCapture(e.pointerId);
    start = { id: e.pointerId, x, from: r, grip: grip(x), moved: false };
    hold = start.grip;
  }
  function move(e: PointerEvent) {
    const s = start;
    if (!s || s.id !== e.pointerId) return;
    const x = e.clientX - el!.getBoundingClientRect().left,
      by = ((x - s.x) / w) * end;
    if (!s.moved) {
      if (Math.abs(x - s.x) < 4) return;
      s.moved = true;
      if (s.grip) ondrag(true, s.grip === 'b' ? 'b' : 'a');
    }
    if (!s.grip) {
      onseek((x / w) * end);
      return;
    }
    change(
      s.grip,
      s.from,
      (s.grip === 'b' ? s.from[1] : s.from[0]) + by,
      Math.max(300, Math.min(1800, (14 / w) * end)),
    );
  }
  function up(e: PointerEvent) {
    const s = start;
    if (!s || s.id !== e.pointerId) return;
    start = null;
    hold = null;
    if (s.moved) {
      if (s.grip) ondrag(false, s.grip === 'b' ? 'b' : 'a');
    } else if (e.type === 'pointerup') {
      const ms = (s.x / w) * end;
      if (range && (ms < r[0] || ms > r[1]))
        put(moveAll(r, ms - (r[1] - r[0]) / 2, room(1500)), 'a');
      else onseek(ms);
    }
  }
  function keys(e: KeyboardEvent, g: Grip) {
    const d = (
        {
          ArrowLeft: -1,
          ArrowDown: -1,
          ArrowRight: 1,
          ArrowUp: 1,
          PageDown: -10,
          PageUp: 10,
        } as Record<string, number>
      )[e.key],
      at = g === 'b' ? r[1] : r[0],
      to = d ? at + d * 500 * rate : e.key === 'Home' ? 0 : e.key === 'End' ? end : null;
    if (to === null || e.ctrlKey || e.metaKey || e.altKey) return;
    e.preventDefault();
    e.stopPropagation();
    if (g !== 'all' || range) change(g, r, to, 240);
  }

  // ── Common ranges ──
  const chorus = $derived(chorusOf(sections, marks, end, 0, null)),
    anchor = $derived(range ? range[0] : pos > 1000 ? pos : best),
    quick = $derived(
      [15, 30, 60].map((n) => ({
        n,
        range: pick(anchor, n * 1000 * rate, marks, end),
        long: n * 1000 * rate >= end,
      })),
    ),
    isChorus = $derived(
      !!range &&
        sections.some(
          (s) =>
            s.kind === 'chorus' &&
            Math.abs(s.start_ms - r[0]) <= 1500 &&
            Math.abs(s.end_ms - r[1]) <= 1500,
        ),
    );
</script>

<div class="tl" role="group" aria-label={t('take.range')}>
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class={['strip', hold]}
    bind:this={el}
    bind:clientWidth={w}
    onpointerdown={down}
    onpointermove={move}
    onpointerup={up}
    onpointercancel={up}
  >
    <div class="track">
      {#each sections as s, i (i)}{#if s.kind === 'chorus'}<i
            class="ch"
            style:left={pc(s.start_ms)}
            style:width={pc(s.end_ms - s.start_ms)}
          ></i>{/if}{/each}{#each lines as l, i (i)}<i
          class="ln"
          style:left={pc(l.start_ms)}
          style:width={pc(l.end_ms - l.start_ms)}
        ></i>{/each}<i class="out" style:left="0" style:width={pc(r[0])}></i><i
        class="out"
        style:right="0"
        style:width={pc(end - r[1])}
      ></i>
    </div>
    <div
      class={['win', { all: !range }]}
      style:left={pc(r[0])}
      style:width={pc(r[1] - r[0])}
      role="slider"
      tabindex={range ? 0 : -1}
      aria-label={t('take.move')}
      aria-valuemin="0"
      aria-valuemax={Math.round(end / rate / 1000)}
      aria-valuenow={Math.round(r[0] / rate / 1000)}
      aria-valuetext="{stamp(r[0] / rate)} – {stamp(r[1] / rate)}"
      onkeydown={(e) => keys(e, 'all')}
    ></div>
    <i class="now" style:left={pc(pos)}></i>
    {#each ['a', 'b'] as const as g (g)}<div
        class={['h', g]}
        style:left={pc(r[g === 'a' ? 0 : 1])}
        role="slider"
        tabindex="0"
        aria-label={t(g === 'a' ? 'take.from' : 'take.to')}
        aria-valuemin="0"
        aria-valuemax={Math.round(end / rate / 1000)}
        aria-valuenow={Math.round(r[g === 'a' ? 0 : 1] / rate / 1000)}
        aria-valuetext={stamp(r[g === 'a' ? 0 : 1] / rate)}
        onkeydown={(e) => keys(e, g)}
      ></div>{/each}
  </div>
  <div class="row">
    <p class="num">
      <span>{t('take.from')} <b>{stamp(r[0] / rate)}</b></span><span>
        {t('take.to')} <b>{stamp(r[1] / rate)}</b>
      </span><span>{t('take.length')} <b>{stamp((r[1] - r[0]) / rate)}</b></span>
    </p>
    <div class="quick">
      {#if chorus}<button
          type="button"
          aria-pressed={isChorus}
          onclick={() => put(chorusOf(sections, marks, end, pos, range)!, 'a')}
        >
          {t('take.chorus')}
        </button>{/if}{#each quick as q (q.n)}{#if !q.long}<button
            type="button"
            aria-pressed={sameRange(range, q.range)}
            onclick={() => put(q.range, 'a')}
          >
            {t('take.seconds', { n: q.n })}
          </button>{/if}{/each}<button
        type="button"
        aria-pressed={!range}
        onclick={() => onrange(null)}
      >
        {t('take.whole')}
      </button>
    </div>
  </div>
</div>

<style>
  .strip {
    position: relative;
    height: 48px;
    margin: 0 12px;
    touch-action: none;
    cursor: pointer;
    user-select: none;
    -webkit-user-select: none;
  }
  .strip i {
    position: absolute;
    pointer-events: none;
  }
  .track {
    position: absolute;
    inset: 8px 0;
    border-radius: 6px;
    background: var(--fill);
    overflow: hidden;
  }
  .ch {
    inset-block: 0;
    background: var(--fill-2);
  }
  .ln {
    top: 13px;
    height: 6px;
    border-radius: 3px;
    background: rgb(255 255 255 / 0.5);
    box-shadow: inset -1px 0 var(--bg);
  }
  .out {
    inset-block: 0;
    background: rgb(6 6 7 / 0.72);
  }
  .win {
    position: absolute;
    inset-block: 8px;
    border-block: 2px solid var(--accent);
    cursor: grab;
  }
  .win.all {
    cursor: inherit;
  }
  .strip.all,
  .strip.all .win {
    cursor: grabbing;
  }
  .now {
    inset-block: 4px;
    width: 2px;
    margin-left: -1px;
    background: var(--ink);
    box-shadow: 0 0 0 1px rgb(0 0 0 / 0.5);
  }
  .h {
    position: absolute;
    inset-block: 8px;
    width: 12px;
    background: var(--accent);
    cursor: ew-resize;
  }
  .h::after {
    content: '';
    position: absolute;
    left: 5px;
    top: 10px;
    bottom: 10px;
    width: 2px;
    border-radius: 1px;
    background: var(--on-accent);
    opacity: 0.7;
  }
  .a {
    translate: -100%;
    border-radius: 6px 0 0 6px;
  }
  .b {
    border-radius: 0 6px 6px 0;
  }
  .strip:is(.a, .b) {
    cursor: ew-resize;
  }
  .strip:is(.a, .b) {
    translate: none;
  }
  .h:focus-visible,
  .win:focus-visible {
    outline: 2px solid #fff;
    outline-offset: 2px;
    z-index: 1;
  }
  .row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 2px 20px;
  }
  p {
    display: flex;
    flex-wrap: wrap;
    gap: 0 18px;
    font-size: var(--t-sm);
    color: var(--ink-2);
  }
  b {
    font-weight: 700;
    color: var(--ink);
  }
  .quick {
    display: flex;
    flex-wrap: wrap;
    gap: 2px;
    margin-right: -4px;
  }
  button {
    min-width: 44px;
    min-height: 44px;
    padding: 0 14px;
    border-radius: 99px;
    font-size: var(--t-sm);
    font-weight: 700;
    color: var(--ink-2);
    white-space: nowrap;
    transition:
      background 0.18s,
      color 0.18s;
  }
  button:hover {
    color: var(--ink);
    background: var(--fill);
  }
  button[aria-pressed='true'] {
    color: var(--ink);
    background: var(--fill-3);
  }
  @media (max-width: 759px) {
    .row {
      padding-inline: 12px;
    }
    .row p {
      width: 100%;
      justify-content: space-between;
    }
    .quick {
      width: 100%;
      justify-content: space-between;
      margin: 0;
    }
    button {
      padding: 0 11px;
    }
  }
</style>
