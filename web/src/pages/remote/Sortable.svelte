<script lang="ts" generics="T extends { id: string }">
  import { GripVertical } from '@lucide/svelte';
  import { untrack, type Snippet } from 'svelte';
  import { flip } from 'svelte/animate';
  import { expoOut } from 'svelte/easing';
  import { t } from '@/lib/i18n';
  import { motion } from '@/lib/ui/motion';
  import { tick } from './haptic';

  /**
   * Drag-to-reorder list that also supports swipe left to delete on touch and the up and down keys.
   * The server owns the order; after release the expected result is shown first.
   */
  let {
    items,
    row,
    label,
    onmove,
    canMove = () => true,
    onremove,
    canRemove = () => true,
  }: {
    items: T[];
    row: Snippet<[T, number]>;
    label: (x: T) => string;
    onmove: (x: T, to: number) => void;
    canMove?: (x: T) => boolean;
    onremove?: (x: T) => void;
    canRemove?: (x: T) => boolean;
  } = $props();
  let drag = $state<{ id: string; from: number; to: number; dy: number } | null>(null),
    swipe = $state<{ id: string; dx: number; live: boolean } | null>(null),
    ahead = $state.raw<string[] | null>(null),
    said = $state(''),
    list = $state<HTMLOListElement>();
  const ids = $derived(items.map((x) => x.id).join()),
    shown = $derived(
      ahead
        ? [
            ...ahead.flatMap((id) => items.find((x) => x.id === id) ?? []),
            ...items.filter((x) => !ahead!.includes(x.id)),
          ]
        : items,
    );
  /**
   * At the moment of release the item is already in its new position, so the move is not replayed.
   */
  let settling = false;
  let height = 64;
  // When the server order matches the expected one, wait for the movement to finish before
  // switching back, otherwise the re-sort interrupts the animation.
  $effect(() => {
    const now = ids;
    untrack(() => {
      const o = ahead;
      if (o?.join() === now)
        setTimeout(() => {
          if (ahead === o) ahead = null;
        }, 320);
      else ahead = null;
    });
  });
  const shift = (i: number, id: string) => {
    if (!drag) return 0;
    if (id === drag.id) return drag.dy;
    return drag.from < i && i <= drag.to ? -height : drag.to <= i && i < drag.from ? height : 0;
  };
  function commit(x: T, from: number, to: number) {
    if (from === to) return;
    const o = shown.map((y) => y.id);
    o.splice(from, 1);
    o.splice(to, 0, x.id);
    ahead = o;
    said = t('remote.moved', { n: to + 1 });
    onmove(x, to);
    setTimeout(() => {
      if (ahead === o) ahead = null;
    }, 2500);
  }
  function grab(e: PointerEvent, x: T, i: number) {
    if (e.button) return;
    e.preventDefault();
    const grip = e.currentTarget as HTMLElement,
      li = grip.closest('li')!,
      n = shown.length;
    height = li.offsetHeight;
    grip.focus({ preventScroll: true });
    let scroller: Element = document.scrollingElement!;
    for (let p = li.parentElement; p; p = p.parentElement)
      if (/(auto|scroll)/.test(getComputedStyle(p).overflowY) && p.scrollHeight > p.clientHeight) {
        scroller = p;
        break;
      }
    const y0 = e.clientY,
      s0 = scroller.scrollTop;
    let y = y0,
      raf = 0;
    drag = { id: x.id, from: i, to: i, dy: 0 };
    tick();
    const place = () => {
      if (!drag) return;
      const dy = y - y0 + scroller.scrollTop - s0,
        to = Math.max(0, Math.min(n - 1, i + Math.round(dy / height)));
      if (to !== drag.to) tick(6);
      drag = { ...drag, dy, to };
    };
    const loop = () => {
      raf = requestAnimationFrame(loop);
      const top = 110,
        bottom = innerHeight - 130,
        v = y < top ? (y - top) / 8 : y > bottom ? (y - bottom) / 8 : 0;
      if (v) {
        scroller.scrollTop += Math.max(-14, Math.min(14, v));
        place();
      }
    };
    loop();
    const move = (ev: PointerEvent) => {
      y = ev.clientY;
      place();
    };
    const end = (ev: PointerEvent) => {
      cancelAnimationFrame(raf);
      grip.removeEventListener('pointermove', move);
      grip.removeEventListener('pointerup', end);
      grip.removeEventListener('pointercancel', end);
      const d = drag;
      settling = true;
      setTimeout(() => (settling = false), 60);
      drag = null;
      if (d && ev.type === 'pointerup') commit(x, d.from, d.to);
    };
    grip.setPointerCapture(e.pointerId);
    grip.addEventListener('pointermove', move);
    grip.addEventListener('pointerup', end);
    grip.addEventListener('pointercancel', end);
  }
  function key(e: KeyboardEvent, x: T, i: number) {
    const d = e.key === 'ArrowUp' ? -1 : e.key === 'ArrowDown' ? 1 : 0;
    if (!d) return;
    e.preventDefault();
    e.stopPropagation();
    const to = i + d;
    if (to < 0 || to >= shown.length) return;
    commit(x, i, to);
    requestAnimationFrame(() => list?.querySelectorAll<HTMLElement>('.grip')[to]?.focus());
  }
  function press(e: PointerEvent, x: T) {
    if (
      e.pointerType !== 'touch' ||
      !onremove ||
      !canRemove(x) ||
      (e.target as Element).closest('.grip')
    )
      return;
    const li = e.currentTarget as HTMLElement,
      x0 = e.clientX,
      y0 = e.clientY,
      t0 = performance.now();
    let live = false;
    const move = (ev: PointerEvent) => {
      const dx = ev.clientX - x0,
        dy = ev.clientY - y0;
      if (!live && dx < -12 && Math.abs(dx) > Math.abs(dy) * 1.5) {
        live = true;
        li.setPointerCapture(ev.pointerId);
      }
      if (live) swipe = { id: x.id, dx: Math.min(0, dx + 12), live: true };
    };
    const end = (ev: PointerEvent) => {
      li.removeEventListener('pointermove', move);
      li.removeEventListener('pointerup', end);
      li.removeEventListener('pointercancel', end);
      if (!live) return;
      const dx = ev.clientX - x0,
        fast = dx / Math.max(1, performance.now() - t0) < -0.7 && dx < -70,
        gone = ev.type === 'pointerup' && (dx < -li.offsetWidth * 0.4 || fast);
      if (gone) {
        tick(18);
        swipe = { id: x.id, dx: -li.offsetWidth, live: false };
        setTimeout(() => {
          onremove(x);
          swipe = null;
        }, 160);
      } else swipe = null;
    };
    li.addEventListener('pointermove', move);
    li.addEventListener('pointerup', end);
    li.addEventListener('pointercancel', end);
  }
</script>

<ol bind:this={list}>
  {#each shown as x, i (x.id)}
    <li
      animate:flip={{ duration: () => (settling || motion() === 'off' ? 0 : 260), easing: expoOut }}
      class={{ drag: drag?.id === x.id, busy: !!drag, swipe: swipe?.id === x.id }}
      style:transform={drag ? `translateY(${shift(i, x.id)}px)` : undefined}
      onpointerdown={(e) => press(e, x)}
    >
      {#if swipe?.id === x.id}<span class="under" aria-hidden="true">
          {t('remote.swipe_delete')}
        </span>{/if}
      <div
        class="in"
        style:transform={swipe?.id === x.id ? `translateX(${swipe.dx}px)` : undefined}
        style:transition={swipe?.id === x.id && swipe.live ? 'none' : undefined}
      >
        {#if canMove(x)}<button
            type="button"
            class="grip"
            aria-label={label(x)}
            onpointerdown={(e) => grab(e, x, i)}
            onkeydown={(e) => key(e, x, i)}
          >
            <GripVertical size={20} />
          </button>{/if}
        {@render row(x, i)}
      </div>
    </li>
  {/each}
</ol>
<p class="sr" aria-live="polite">{said}</p>

<style>
  li {
    position: relative;
    touch-action: pan-y;
    user-select: none;
    -webkit-user-select: none;
  }
  li.busy {
    transition: transform 0.2s var(--ease);
  }
  li.drag {
    z-index: 2;
    transition: none;
  }
  .in {
    position: relative;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 0;
    transition: transform 0.16s var(--ease);
  }
  .drag .in {
    background: #1b1b20;
    border-radius: 12px;
    box-shadow: 0 10px 30px rgb(0 0 0 / 0.5);
  }
  .swipe .in {
    background: var(--bg);
  }
  .grip {
    display: grid;
    place-items: center;
    flex: none;
    width: 44px;
    height: 48px;
    margin-left: -12px;
    margin-right: -4px;
    color: var(--ink-3);
    cursor: grab;
    touch-action: none;
  }
  .grip:hover {
    color: var(--ink);
  }
  .drag .grip {
    cursor: grabbing;
    color: var(--ink);
    margin-left: 0;
  }
  .under {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: center;
    justify-content: flex-end;
    padding-right: 20px;
    background: #b3372a;
    font-weight: 700;
  }
</style>
