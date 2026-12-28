<script lang="ts">
  import { Globe, LoaderCircle, Plus } from '@lucide/svelte';
  import { untrack } from 'svelte';
  import { innerWidth } from 'svelte/reactivity/window';
  import type { Song } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { skin } from '@/lib/state/skin.svelte';
  import { room } from '@/lib/state/room.svelte';
  import { motion } from '@/lib/ui/motion';
  import { canKeep } from '../import/allowed';
  import Decide from './Decide.svelte';
  import { heads, nameOf } from './groups';
  import KeyPick from './KeyPick.svelte';
  import { lib } from './library.svelte';
  import { lead } from './look';
  import { hitOf, online } from './online.svelte';
  import Row from './Row.svelte';

  let {
    onconfirm,
    song,
    leaving = false,
    key = $bindable(0),
    roomy = $bindable(false),
    cover = $bindable(),
  }: {
    onconfirm: (s: Song) => void;
    song: Song | undefined;
    /** Start singing: other rows exit, leaving only the selected one */
    leaving?: boolean;
    key?: number;
    /** The selected row is expanded */
    roomy?: boolean;
    /** Cover of the selected song, which moves to the stage when singing starts */
    cover?: HTMLElement;
  } = $props();
  let h = $state(800),
    w = $state(900),
    rem = $state(1),
    pos = $state(lib.index),
    foc = $state(lib.index);
  const today = Date.now();
  const low = $derived(h < 420),
    open = $derived(!low && w / rem >= 640 && !lib.picking && !hitOf(lib.song));
  $effect(() => {
    roomy = open;
  });
  const H = $derived((low ? 60 : 80) * rem),
    ROW = $derived(H + 7 * rem),
    BIG = $derived((low ? 84 : open ? 212 : 132) * rem),
    HEAD = $derived((low ? 34 : 46) * rem);
  const look = $derived(skin.look.theme.song_row),
    pad = $derived(lead(look, 1, false, BIG / rem) + 6);
  /**
   * The round bottom-right button starts here, so the difficulty and rank on the right must give
   * way. On narrow screens the list ends above the button.
   */
  const button = $derived(
    lib.picking || (innerWidth.current ?? 0) <= 1400 ? Infinity : h - 160 * rem,
  );
  const half = $derived(Math.ceil(h / 2 / ROW) + 2);
  const from = $derived(Math.max(0, Math.round(pos) - half)),
    to = $derived(Math.min(lib.rows.length, Math.round(pos) + half + 1));
  /**
   * Group headings, and how many headings precede each row. Search results are ordered by relevance
   * and not grouped.
   */
  const titles = $derived(lib.q.trim() ? [] : heads(lib.items, lib.sort, today)),
    before = $derived.by(() => {
      let n = 0;
      return titles.map((x) => (x ? ++n : n));
    });

  /** Position in the queue; 0 is now playing. */
  const queued = $derived.by(() => {
    const m = new Map<string, number>();
    room.queue.forEach((q, i) => {
      if (!m.has(q.song.id)) m.set(q.song.id, i + 1);
    });
    if (room.current) m.set(room.current.song.id, 0);
    return m;
  });

  // Scroll position (pos) and selection (foc) are separate: the wheel and dragging only browse
  // without changing songs; clicking or pressing arrow keys does.
  // Both chase their targets like springs; when following the selection they overshoot slightly and
  // come back, but not while browsing.
  let raf = 0,
    last = 0,
    speed = 0,
    turn = 0,
    aim = lib.index,
    free = false,
    drag = $state(false);
  const clampPos = (p: number) => Math.max(-0.4, Math.min(lib.rows.length - 0.6, p)),
    wakeUp = () => {
      if (!raf) {
        last = performance.now();
        raf = requestAnimationFrame(step);
      }
    };
  /** Return to the selected song. */
  export function home() {
    free = false;
    aim = lib.index;
    wakeUp();
  }
  /** Flash the pressed row. */
  export function flash(id: string) {
    document
      .getElementById(`opt-${id}`)
      ?.querySelector('.fl')
      ?.animate([{ opacity: 0.42 }, { opacity: 0 }], {
        duration: 500,
        easing: 'cubic-bezier(.22, 1, .36, 1)',
      });
  }
  function step(now: number) {
    let dt = Math.min(0.05, (now - last) / 1000 || 0.016);
    last = now;
    const m = motion(),
      still = (a: number, b: number, v: number) => Math.abs(a - b) < 0.002 && Math.abs(v) < 0.02;
    if (m === 'off') {
      if (!drag) pos = aim;
      foc = lib.index;
      speed = turn = raf = 0;
      return;
    }
    let p = pos,
      f = foc;
    const damp = m === 'full' && !free ? 25 : 34;
    if (drag) speed = 0;
    for (; dt > 0; dt -= 0.004) {
      const d = Math.min(dt, 0.004);
      if (!drag) {
        speed += ((aim - p) * 290 - speed * damp) * d;
        p += speed * d;
      }
      turn += ((lib.index - f) * 290 - turn * (m === 'full' ? 25 : 34)) * d;
      f += turn * d;
    }
    const done = (drag || still(aim, p, speed)) && still(lib.index, f, turn);
    if (done) {
      if (!drag) p = aim;
      f = lib.index;
      speed = turn = 0;
    }
    pos = p;
    foc = f;
    raf = done ? 0 : requestAnimationFrame(step);
  }
  $effect(() => {
    void lib.index;
    void lib.stamp;
    untrack(home);
  });
  // Load more when browsing reaches the end of the list.
  $effect(() => {
    if (to > lib.items.length - 30) untrack(() => void lib.more());
  });
  $effect(() => () => cancelAnimationFrame(raf));
  $effect(() => {
    rem = parseFloat(getComputedStyle(document.documentElement).getPropertyValue('--scale')) || 1;
  });

  const above = (i: number) => before[Math.max(0, Math.min(before.length - 1, i))] ?? 0;
  /**
   * How far the center of row p is from the start of the list. The selected row is taller and
   * pushes the later ones down.
   */
  const depth = (p: number) => {
      const i = Math.floor(p),
        k = p - i;
      return (
        p * ROW +
        (above(i) * (1 - k) + above(i + 1) * k) * HEAD +
        (Math.max(-1, Math.min(1, p - foc)) * (BIG - H)) / 2
      );
    },
    at0 = $derived(depth(pos));
  function place(i: number) {
    const near = Math.max(0, 1 - Math.abs(i - foc)),
      dy = depth(i) - at0,
      y = h / 2 + dy,
      off = Math.min(1.2, Math.abs(dy) / (h / 2));
    const high = H + near * (BIG - H);
    return {
      y,
      x: off * off * 84 * rem + (1 - near) * 26 * rem,
      h: high,
      far: Math.min(1, off * (1 - near)),
      near,
      dodge: Math.max(0, Math.min(1, (y + high / 2 - button) / (60 * rem) + 1)) * 156 * rem,
    };
  }
  const here = $derived(place(lib.index)),
    settled = $derived(Math.abs(lib.index - foc) < 0.3);
  function onwheel(e: WheelEvent) {
    e.preventDefault();
    if (e.ctrlKey) return;
    free = true;
    aim = clampPos(aim + (e.deltaY * (e.deltaMode ? 33 : 1) * 1.4) / ROW);
    wakeUp();
  }
  let y0 = 0,
    p0 = 0,
    moved = false,
    vy = 0,
    ly = 0,
    y1 = 0,
    /** Right-button dragged, so no menu opens on release */
    swept = false;
  /**
   * Right-button drag: the whole list maps to the screen height, so with many songs any place can
   * be reached at once.
   */
  function jump(e: PointerEvent) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect(),
      k = Math.max(0, Math.min(1, (e.clientY - r.top - r.height * 0.2) / (r.height * 0.6)));
    free = true;
    aim = clampPos(k * (lib.rows.length - 1));
    wakeUp();
  }
  function down(e: PointerEvent) {
    if (e.button === 2) {
      y1 = e.clientY;
      swept = false;
      return;
    }
    if (e.button) return;
    y0 = ly = e.clientY;
    p0 = pos;
    moved = false;
    vy = 0;
  }
  function moveP(e: PointerEvent) {
    if (e.buttons === 2) {
      if (!swept && Math.abs(e.clientY - y1) < 6) return;
      if (!swept) {
        swept = true;
        (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
      }
      jump(e);
      return;
    }
    if (e.buttons !== 1) return;
    if (!moved && Math.abs(e.clientY - y0) < 6) return;
    if (!moved) {
      moved = true;
      drag = true;
      (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    }
    vy = vy * 0.6 + (e.clientY - ly) * 0.4;
    ly = e.clientY;
    pos = aim = clampPos(p0 - (e.clientY - y0) / ROW);
  }
  function up() {
    if (!moved) return;
    drag = false;
    free = true;
    aim = clampPos(pos - (vy * 8) / ROW);
    wakeUp();
    setTimeout(() => (moved = false));
  }
  function pick(i: number) {
    if (moved || leaving) return;
    if (lib.picking) {
      if (hitOf(lib.rows[i])) return;
      lib.toggle(lib.rows[i]);
      lib.go(i);
    } else if (i === lib.index) onconfirm(lib.rows[i]);
    else lib.go(i);
  }
</script>

<div data-skin="song-list" class={['w', { leaving }]} {onwheel} bind:clientWidth={w}>
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <ul
    bind:clientHeight={h}
    role="listbox"
    aria-label={t('common.songs')}
    aria-multiselectable={lib.picking}
    tabindex="0"
    aria-activedescendant={lib.song ? `opt-${lib.song.id}` : undefined}
    onpointerdown={down}
    onpointermove={moveP}
    onpointerup={up}
    onpointercancel={up}
    oncontextmenu={(e) => {
      if (swept) e.preventDefault();
    }}
  >
    {#each lib.rows.slice(from, to) as s, k (s.id)}{const i = $derived(from + k)}
      <Row
        song={s}
        on={i === lib.index}
        {open}
        narrow={w / rem < (look === 'cover' ? 640 : 540)}
        place={place(i)}
        {rem}
        at={queued.get(s.id)}
        {today}
        onclick={() => pick(i)}
        bind:cover
      />
    {/each}
  </ul>
  {#each titles.slice(from, to) as x, k (from + k)}{#if x}{const p = $derived(place(from + k))}
      <p
        class="head"
        aria-hidden="true"
        style:height="{HEAD}px"
        style:transform="translate3d({p.x}px, {p.y - p.h / 2 - HEAD}px, 0)"
      >
        <span>{nameOf(x)}</span>
      </p>{/if}{/each}
  {#if open && song && settled}<div
      class={['open', look]}
      style:transform="translate3d({here.x}px, {here.y - here.h / 2}px, 0)"
      style:--h="{BIG}px"
      style:--lead={pad}
    >
      <Decide
        {song}
        size={50 * rem}
        slim={look === 'number' || (look === 'cover' && w / rem < 760)}
      />
      <div class="set"><KeyPick {song} bind:key room={w} /></div>
    </div>{/if}
  {#if to === lib.rows.length && !lib.q && lib.filter === 'all' && !lib.lang && !lib.picking && canKeep()}{const p =
      $derived(place(lib.rows.length))}
    <a
      class="more"
      href="/import"
      draggable="false"
      style:height="{H}px"
      style:transform="translate3d({p.x}px, calc({p.y}px - 50%), 0)"
    >
      <span><Plus size={24 * rem} /></span>{t('songs.more_songs')}
    </a>{/if}
  <!-- During search, the end of the list reports how the online search is going -->
  {#if to === lib.rows.length && (online.waiting || online.failed)}{const p = $derived(
      place(lib.rows.length),
    )}
    {#if online.failed}<button
        type="button"
        class="more"
        onclick={() => online.again()}
        style:height="{H}px"
        style:transform="translate3d({p.x}px, calc({p.y}px - 50%), 0)"
      >
        <span><Globe size={24 * rem} /></span>{t('order.search_failed', { p: online.failed })}
      </button>
    {:else}<p
        class="more"
        role="status"
        style:height="{H}px"
        style:transform="translate3d({p.x}px, calc({p.y}px - 50%), 0)"
      >
        <span><LoaderCircle class="spin" size={24 * rem} /></span>{t(
          online.link ? 'order.list.reading_link' : 'songs.web.searching',
        )}
      </p>{/if}{/if}
</div>

<style>
  .w {
    position: relative;
    height: 100%;
    overflow: hidden;
  }
  ul {
    height: 100%;
    overflow: hidden;
    touch-action: none;
    user-select: none;
    outline: none;
    cursor: grab;
  }
  ul:active {
    cursor: grabbing;
  }
  /*
   * Headings sit directly on the cover background and need their own dark backing; slanted like the
   * song rows.
   */
  .head {
    position: absolute;
    top: 0;
    left: calc(36px + 16px * var(--scale));
    display: flex;
    align-items: flex-end;
    padding-bottom: calc(7px * var(--scale));
    font-size: var(--t-sm);
    font-weight: 700;
    pointer-events: none;
  }
  .head span {
    position: relative;
    padding: 2px calc(20px * var(--scale));
  }
  .head span::before {
    content: '';
    position: absolute;
    z-index: -1;
    inset: 0;
    background: #0c0c0f;
    border-radius: min(7px, calc(var(--radius) * 0.7));
    transform: skewX(-11.3deg);
  }
  /* The expanded content goes in the lower half of the selected row. */
  .open {
    position: absolute;
    top: 0;
    left: calc(24px + var(--lead) * 1px * var(--scale) + var(--h) * 0.2);
    padding-top: calc(94px * var(--scale));
    display: grid;
    gap: calc(12px * var(--scale));
    pointer-events: none;
    animation: in 0.2s var(--ease);
  }
  .open > :global(*) {
    pointer-events: auto;
    width: fit-content;
  }
  @keyframes in {
    from {
      opacity: 0;
    }
  }
  .open :global(:is([role='group'], [role='radiogroup'])) {
    background: rgb(34 34 40 / 0.94);
  }
  .open :global(.dim) {
    padding: 5px 12px;
    border-radius: 99px;
    background: rgb(12 12 15 / 0.8);
  }
  .open.number .set :global(.b:not([aria-pressed='true'])) {
    background: rgb(34 34 40 / 0.94);
  }
  .open:is(.tinted, .cover) :global(:is([role='group'], [role='radiogroup'])) {
    background: rgb(62 62 70 / 0.92);
  }
  .set {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px calc(16px * var(--scale));
  }
  /* Start singing: other rows exit to the right, and the selected one stays until last. */
  .w :global(li),
  .head,
  .more,
  .open {
    transition:
      translate 0.5s var(--ease),
      opacity 0.22s;
  }
  .leaving :global(li[aria-selected='false']),
  .leaving :is(.head, .more) {
    translate: 180px 0;
    opacity: 0;
  }
  .leaving .open {
    opacity: 0;
  }
  .more {
    position: absolute;
    top: 0;
    left: 64px;
    display: flex;
    align-items: center;
    gap: calc(16px * var(--scale));
    padding: 0 calc(16px * var(--scale)) 0 calc(8px * var(--scale));
    color: var(--ink);
    font-weight: 700;
    text-shadow: 0 1px 12px rgb(0 0 0 / 0.6);
  }
  .more span {
    display: grid;
    place-items: center;
    height: calc(52px * var(--scale));
    aspect-ratio: 1;
    border-radius: var(--radius);
    background: rgb(7 7 9 / 0.62);
  }
  a.more:hover {
    text-decoration: underline;
    text-underline-offset: 4px;
  }
</style>
