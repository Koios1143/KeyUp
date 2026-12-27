<script lang="ts">
  import { GripVertical, Trash2 } from '@lucide/svelte';
  import type { BackgroundItem } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { bytes, clock } from '@/lib/ui/format';
  import { at, shown, step, target, type Cell } from './grid';
  /**
   * Thumbnail grid. With `sortable`, items can be dragged, or moved with the arrow keys on the
   * handle.
   */
  let {
    items,
    sortable,
    onmove,
    onremove,
  }: {
    items: BackgroundItem[];
    sortable: boolean;
    onmove: (from: number, to: number) => void;
    onremove: (b: BackgroundItem) => void;
  } = $props();
  let ul = $state<HTMLUListElement>(),
    drag = $state<{ from: number; to: number; dx: number; dy: number; c: Cell } | null>(null),
    said = $state('');
  function cell(): Cell {
    const li = ul!.children[0] as HTMLElement,
      s = getComputedStyle(ul!);
    return {
      cols: s.gridTemplateColumns.split(' ').length,
      w: li.offsetWidth + parseFloat(s.columnGap),
      h: li.offsetHeight + parseFloat(s.rowGap),
    };
  }
  function shift(i: number) {
    if (!drag) return undefined;
    if (i === drag.from) return `translate(${drag.dx}px, ${drag.dy}px)`;
    const a = at(i, drag.c),
      b = at(shown(i, drag.from, drag.to), drag.c);
    return `translate(${b.x - a.x}px, ${b.y - a.y}px)`;
  }
  function go(from: number, to: number) {
    if (from === to) return;
    said = t('settings.bg.moved', { n: to + 1 });
    onmove(from, to);
  }
  function grab(e: PointerEvent, i: number) {
    if (e.button || !sortable || items.length < 2) return;
    const el = e.currentTarget as HTMLElement,
      mouse = e.pointerType === 'mouse',
      c = cell(),
      page = document.scrollingElement!,
      x0 = e.clientX,
      y0 = e.clientY,
      s0 = page.scrollTop,
      d = document;
    if (mouse) e.preventDefault();
    (el.closest('li')!.querySelector('.grip') as HTMLElement).focus({ preventScroll: true });
    let x = x0,
      y = y0,
      raf = 0,
      on = false;
    const place = () => {
      const dx = x - x0,
        dy = y - y0 + page.scrollTop - s0;
      if (!on && Math.hypot(dx, dy) < 5) return;
      on = true;
      drag = { from: i, to: target(i, dx, dy, items.length, c), dx, dy, c };
    };
    // Scroll when near the top or bottom edge of the screen, faster the closer it gets.
    const loop = () => {
      raf = requestAnimationFrame(loop);
      if (!on) return;
      const top = innerHeight * 0.2,
        low = innerHeight * 0.82,
        v = y < top ? (y - top) / 9 : y > low ? (y - low) / 9 : 0;
      if (v) {
        page.scrollTop += Math.max(-14, Math.min(14, v));
        place();
      }
    };
    loop();
    const move = (ev: PointerEvent) => {
      x = ev.clientX;
      y = ev.clientY;
      place();
    };
    const end = (ev: Event) => {
      if (ev instanceof KeyboardEvent && ev.key !== 'Escape') return;
      cancelAnimationFrame(raf);
      el.removeEventListener('pointermove', move);
      for (const k of ['pointerup', 'pointercancel']) el.removeEventListener(k, end);
      d.removeEventListener('keydown', end, true);
      const g = drag;
      drag = null;
      if (g && ev.type === 'pointerup') go(g.from, g.to);
    };
    el.setPointerCapture(e.pointerId);
    el.addEventListener('pointermove', move);
    for (const k of ['pointerup', 'pointercancel']) el.addEventListener(k, end);
    d.addEventListener('keydown', end, true);
  }
  function key(e: KeyboardEvent, i: number) {
    if (drag || !/^(Arrow|Home|End)/.test(e.key)) return;
    e.preventDefault();
    const to = step(e.key, i, items.length, cell().cols);
    if (to === i) return;
    go(i, to);
    requestAnimationFrame(() => {
      const g = ul?.children[to]?.querySelector<HTMLElement>('.grip');
      g?.focus({ preventScroll: true });
      g?.closest('li')?.scrollIntoView({ block: 'nearest' });
    });
  }
  /** Load a video's first frame only once it enters the screen. */
  const lazy = (src: string) => (v: HTMLVideoElement) => {
    const o = new IntersectionObserver(
      (s) => {
        if (s.some((x) => x.isIntersecting)) {
          v.src = `${src}#t=0.1`;
          o.disconnect();
        }
      },
      { rootMargin: '200px' },
    );
    o.observe(v);
    return () => {
      o.disconnect();
      v.removeAttribute('src');
      v.load();
    };
  };
  /**
   * Files this browser cannot decode, such as HEVC video. The server only checks the format, not
   * whether it can be played.
   */
  let broken = $state.raw<string[]>([]);
  const lost = (id: string) => {
    if (!broken.includes(id)) broken = [...broken, id];
  };
  const kind = (b: BackgroundItem) =>
    b.kind === 'image' ? t('settings.bg.image') : t('settings.bg.video');
</script>

<ul bind:this={ul} class={{ moving: !!drag }}>
  {#each items as b, i (b.id)}
    <li class={{ drag: drag?.from === i }} style:transform={shift(i)}>
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div
        class={['pic', { sortable: sortable && items.length > 1 }]}
        onpointerdown={(e) => {
          if (e.pointerType === 'mouse') grab(e, i);
        }}
      >
        {#if broken.includes(b.id)}<p>
            {t(b.kind === 'video' ? 'settings.bg.no_play' : 'settings.bg.no_show')}
          </p>{:else if b.kind === 'image'}<img
            src={b.url}
            alt=""
            loading="lazy"
            decoding="async"
            draggable="false"
            onerror={() => lost(b.id)}
          />{:else}<video
            {@attach lazy(b.url)}
            muted
            playsinline
            preload="metadata"
            tabindex="-1"
            aria-hidden="true"
            onloadedmetadata={(e) => {
              if (!e.currentTarget.videoWidth) lost(b.id);
            }}
            onerror={() => lost(b.id)}
          ></video>{/if}
        {#if b.kind === 'video' && b.duration_ms && !broken.includes(b.id)}<span class="num">
            {clock(b.duration_ms)}
          </span>{/if}
      </div>
      {#if sortable && items.length > 1}<button
          type="button"
          class="grip"
          aria-label={t('settings.bg.move', { name: b.name, n: i + 1, total: items.length })}
          title={t('settings.bg.drag')}
          onpointerdown={(e) => grab(e, i)}
          onkeydown={(e) => key(e, i)}
        >
          <i><GripVertical size={18} /></i>
        </button>{/if}
      <button
        type="button"
        class="del"
        aria-label={t('settings.bg.remove', { name: b.name })}
        title={t('common.delete')}
        onclick={() => onremove(b)}
      >
        <i><Trash2 size={18} /></i>
      </button>
      <b title={b.name}>{b.name}</b><small class="num">
        {kind(b)}{t('common.sep.comma')}{bytes(b.bytes)}
      </small>
    </li>
  {/each}
</ul>
<p class="sr" aria-live="polite">{said}</p>

<style>
  ul {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(calc(150px * var(--scale)), 1fr));
    gap: 20px 14px;
    margin-top: 18px;
  }
  .moving {
    user-select: none;
    -webkit-user-select: none;
  }
  li {
    position: relative;
    min-width: 0;
  }
  .moving li {
    transition: transform 0.2s var(--ease);
  }
  .moving li.drag {
    z-index: 2;
    transition: none;
  }
  .drag .pic {
    box-shadow: 0 12px 28px rgb(0 0 0 / 0.6);
    cursor: grabbing;
  }
  .pic {
    position: relative;
    aspect-ratio: 16 / 9;
    border-radius: var(--radius);
    overflow: hidden;
    background: var(--fill);
  }
  .sortable {
    cursor: grab;
  }
  img,
  video {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: cover;
    pointer-events: none;
  }
  .pic p {
    position: absolute;
    inset: auto 8px 8px;
    font-size: 14px;
    line-height: 1.4;
    text-align: center;
    color: var(--warn);
  }
  .pic span {
    position: absolute;
    right: 6px;
    bottom: 6px;
    padding: 0 6px;
    border-radius: 5px;
    background: rgb(0 0 0 / 0.78);
    font-size: 14px;
    font-weight: 700;
  }
  button {
    position: absolute;
    top: 0;
    display: grid;
    place-items: center;
    width: 44px;
    height: 44px;
  }
  .grip {
    left: 0;
    cursor: grab;
    touch-action: none;
  }
  .drag .grip {
    cursor: grabbing;
  }
  .del {
    right: 0;
  }
  i {
    display: grid;
    place-items: center;
    width: 32px;
    height: 32px;
    border-radius: 50%;
    background: rgb(0 0 0 / 0.72);
    transition: background 0.18s;
  }
  button:hover i {
    background: #000;
  }
  button:focus-visible {
    outline: 0;
  }
  button:focus-visible i {
    outline: 2px solid #fff;
    outline-offset: 1px;
  }
  b,
  small {
    display: block;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  b {
    margin-top: 8px;
    font-size: var(--t-sm);
    font-weight: 700;
  }
  small {
    font-size: var(--t-xs);
    color: var(--ink-2);
  }
</style>
