<script lang="ts">
  import { Eye, EyeOff } from '@lucide/svelte';
  import { t } from '@/lib/i18n';
  import { prefs } from '@/lib/state/prefs.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import {
    defaults,
    fit,
    ITEMS,
    preset,
    snap,
    store,
    type Box,
    type ItemId,
    type Layout,
    type Preset,
    type Shape,
  } from './layout';
  /**
   * Drag elements directly on the stage. The parent applies `layout` to the real screen, so what
   * you see while adjusting is the result.
   */
  let {
    layout = $bindable(),
    shape,
    onclose,
  }: { layout: Layout; shape: Shape; onclose: () => void } = $props();
  let moving = $state(false),
    w = $state(1),
    h = $state(1),
    sel = $state<ItemId | null>(null),
    guide = $state<{ x: number | null; y: number | null }>({ x: null, y: null }),
    drag: { id: ItemId; x: number; y: number; from: Box; size: boolean } | null = null;
  const save = () => {
      prefs.ui.stage.items = store(
        $state.snapshot(prefs.ui.stage.items),
        shape,
        $state.snapshot(layout),
      );
      prefs.save();
    },
    set = (id: ItemId, v: Box) => {
      layout = { ...layout, [id]: v };
    };
  const PRESETS: Preset[] = ['standard', 'minimal', 'lower'];
  function down(e: PointerEvent, id: ItemId, size: boolean) {
    e.stopPropagation();
    moving = true;
    sel = id;
    drag = { id, x: e.clientX, y: e.clientY, from: { ...layout[id] }, size };
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  }
  function pan(e: PointerEvent) {
    if (!drag) return;
    const dx = (e.clientX - drag.x) / w,
      dy = (e.clientY - drag.y) / h,
      f = drag.from;
    if (drag.size) {
      set(drag.id, fit({ ...f, w: Math.min(1 - f.x, f.w + dx), h: Math.min(1 - f.y, f.h + dy) }));
      return;
    }
    const id = drag.id,
      r = snap(
        fit({ ...f, x: f.x + dx, y: f.y + dy }),
        ITEMS.filter((i) => i !== id && layout[i].visible).map((i) => layout[i]),
        { w, h },
      );
    guide = { x: r.gx, y: r.gy };
    set(id, r.box);
  }
  function up() {
    moving = false;
    if (drag) save();
    drag = null;
    guide = { x: null, y: null };
  }
  function key(e: KeyboardEvent, id: ItemId) {
    const d = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }[
      e.key
    ];
    if (d) {
      e.preventDefault();
      e.stopPropagation();
      const v = layout[id],
        [x, y] = [d[0] * 0.01, d[1] * 0.01];
      set(
        id,
        fit(e.shiftKey ? { ...v, w: v.w + x, h: v.h + y } : { ...v, x: v.x + x, y: v.y + y }),
      );
      save();
    } else if (e.key === 'Delete' || e.key === 'Backspace') {
      e.preventDefault();
      toggle(id);
    }
  }
  function toggle(id: ItemId) {
    set(id, { ...layout[id], visible: !layout[id].visible });
    save();
  }
</script>

<div
  class="ed"
  bind:clientWidth={w}
  bind:clientHeight={h}
  role="application"
  aria-label={t('stage.layout.title')}
>
  {#each ITEMS as id (id)}{const v = $derived(layout[id])}{#if v.visible}
      <div
        class={['box', { sel: sel === id, thin: v.h * h < 30 }]}
        style:left="{v.x * 100}%"
        style:top="{v.y * 100}%"
        style:width="{v.w * 100}%"
        style:height="{v.h * 100}%"
        role="button"
        tabindex="0"
        aria-label={t(`stage.layout.items.${id}`)}
        onfocus={() => (sel = id)}
        onpointerdown={(e) => down(e, id, false)}
        onpointermove={pan}
        onpointerup={up}
        onpointercancel={up}
        onkeydown={(e) => key(e, id)}
      >
        <b>{t(`stage.layout.items.${id}`)}</b><span
          class="grip"
          role="presentation"
          onpointerdown={(e) => down(e, id, true)}
          onpointermove={pan}
          onpointerup={up}
          onpointercancel={up}
        ></span>
      </div>
    {/if}{/each}
  {#if guide.x !== null}<i class="gx" style:left="{guide.x * 100}%"
    ></i>{/if}{#if guide.y !== null}<i class="gy" style:top="{guide.y * 100}%"></i>{/if}
  <div class={['tools glass', { moving }]}>
    <p class="dim">{t('stage.layout.hint')}</p>
    <div class="r" role="group" aria-label={t('stage.layout.presets')}>
      {#each PRESETS as p (p)}<Button
          onclick={() => {
            layout = preset(p, shape);
            save();
          }}
        >
          {t(`stage.layout.preset.${p}`)}
        </Button>{/each}
    </div>
    <div class="r">
      {#each ITEMS as id (id)}<Button
          variant="ghost"
          pressed={layout[id].visible}
          onclick={() => toggle(id)}
        >
          {#if layout[id].visible}<Eye size={18} />{:else}<EyeOff size={18} />{/if}{t(
            `stage.layout.items.${id}`,
          )}
        </Button>{/each}
    </div>
    <div class="r end">
      <Button
        variant="ghost"
        onclick={() => {
          layout = defaults(shape);
          save();
        }}
      >
        {t('stage.layout.reset')}
      </Button><Button variant="primary" onclick={onclose}>{t('stage.layout.done')}</Button>
    </div>
  </div>
</div>

<style>
  .ed {
    position: absolute;
    inset: 0;
    z-index: 10;
  }
  .box {
    position: absolute;
    outline: 1px dashed rgb(255 255 255 / 0.5);
    outline-offset: -1px;
    cursor: grab;
    touch-action: none;
  }
  .box:active {
    cursor: grabbing;
  }
  .box:hover,
  .sel {
    outline: 2px solid #fff;
    background: rgb(255 255 255 / 0.05);
  }
  .box b {
    position: absolute;
    left: 50%;
    top: 0;
    translate: -50%;
    white-space: nowrap;
    padding: 2px 10px;
    background: #fff;
    color: #0b0b0d;
    font-size: var(--t-xs);
    pointer-events: none;
  }
  .thin b {
    top: auto;
    bottom: 100%;
  }
  .thin::before {
    content: '';
    position: absolute;
    inset: -16px 0 0;
  }
  .grip {
    position: absolute;
    right: 0;
    bottom: 0;
    width: 44px;
    height: 44px;
    cursor: nwse-resize;
    touch-action: none;
  }
  .grip::after {
    content: '';
    position: absolute;
    right: 6px;
    bottom: 6px;
    width: 14px;
    height: 14px;
    border: solid #fff;
    border-width: 0 3px 3px 0;
  }
  .thin .grip {
    height: 22px;
    bottom: 0;
  }
  i {
    position: absolute;
    background: var(--accent);
    pointer-events: none;
  }
  .gx {
    top: 0;
    bottom: 0;
    width: 1px;
  }
  .gy {
    left: 0;
    right: 0;
    height: 1px;
  }
  .tools {
    position: absolute;
    left: 50%;
    top: 50%;
    translate: -50% -50%;
    width: min(calc(620px * var(--scale)), calc(100vw - 24px));
    border-radius: var(--radius-lg);
    padding: 14px 18px;
    display: grid;
    gap: 8px;
  }
  .tools {
    transition: opacity 0.18s;
  }
  .moving {
    opacity: 0.12;
    pointer-events: none;
  }
  .tools p {
    font-size: var(--t-sm);
  }
  .r {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .end {
    justify-content: flex-end;
  }
</style>
