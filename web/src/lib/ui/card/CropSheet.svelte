<script lang="ts">
  import { RotateCcw, RotateCw } from '@lucide/svelte';
  import { t } from '@/lib/i18n';
  import Button from '../Button.svelte';
  import IconButton from '../IconButton.svelte';
  import Sheet from '../Sheet.svelte';
  import Slider from '../Slider.svelte';
  import {
    clampCrop,
    exportCrop,
    MAX_ZOOM,
    paint,
    pan,
    rotate,
    START,
    zoomAt,
    type Crop,
    type Size,
  } from './crop';

  /**
   * Crop an image. Opens when given a file; `onsave` receives a JPEG already scaled to the output
   * size.
   */
  let {
    file = $bindable(null),
    width,
    height,
    round = false,
    onsave,
  }: {
    file?: File | null;
    width: number;
    height: number;
    round?: boolean;
    onsave: (b: Blob) => Promise<void>;
  } = $props();
  let img = $state.raw<ImageBitmap | null>(null),
    bad = $state(false),
    busy = $state(false),
    crop = $state.raw<Crop>(START),
    canvas = $state<HTMLCanvasElement>();
  const aspect = $derived(width / height),
    size = $derived<Size>(img ? { w: img.width, h: img.height } : { w: 1, h: 1 });
  let open = $derived(!!file);
  $effect(() => {
    const f = file;
    let live = true;
    img = null;
    bad = false;
    crop = START;
    if (f)
      createImageBitmap(f, { imageOrientation: 'from-image' }).then(
        (b) => {
          if (live) img = b;
          else b.close();
        },
        () => {
          if (live) bad = true;
        },
      );
    return () => {
      live = false;
    };
  });
  $effect(() => {
    const g = canvas?.getContext('2d');
    if (g && img) paint(g, img, size, crop, width, height);
  });

  const pts = new Map<number, [number, number]>();
  const at = (e: { clientX: number; clientY: number }): [number, number] => {
    const r = canvas!.getBoundingClientRect();
    return [
      (e.clientX - r.left) / r.width - 0.5,
      (e.clientY - r.top) / r.width - r.height / r.width / 2,
    ];
  };
  function down(e: PointerEvent) {
    canvas!.setPointerCapture(e.pointerId);
    pts.set(e.pointerId, at(e));
  }
  function move(e: PointerEvent) {
    const old = pts.get(e.pointerId);
    if (!old) return;
    const now = at(e),
      other = [...pts].find(([k]) => k !== e.pointerId)?.[1];
    if (other) {
      const d = (a: number[], b: number[]) => Math.hypot(a[0] - b[0], a[1] - b[1]) || 1e-3;
      crop = zoomAt(
        crop,
        (crop.zoom * d(now, other)) / d(old, other),
        (now[0] + other[0]) / 2,
        (now[1] + other[1]) / 2,
        size,
        aspect,
      );
    }
    crop = pan(
      crop,
      (now[0] - old[0]) / (other ? 2 : 1),
      (now[1] - old[1]) / (other ? 2 : 1),
      size,
      aspect,
    );
    pts.set(e.pointerId, now);
  }
  const up = (e: PointerEvent) => pts.delete(e.pointerId);
  function key(e: KeyboardEvent) {
    const step = 0.03,
      dir: Record<string, [number, number]> = {
        ArrowLeft: [step, 0],
        ArrowRight: [-step, 0],
        ArrowUp: [0, step],
        ArrowDown: [0, -step],
      };
    if (dir[e.key]) crop = pan(crop, ...dir[e.key], size, aspect);
    else if (e.key === '+' || e.key === '=')
      crop = zoomAt(crop, crop.zoom * 1.1, 0, 0, size, aspect);
    else if (e.key === '-') crop = zoomAt(crop, crop.zoom / 1.1, 0, 0, size, aspect);
    else return;
    e.preventDefault();
  }
  async function save() {
    if (!img) return;
    busy = true;
    try {
      await onsave(await exportCrop(img, size, crop, width, height));
      file = null;
    } finally {
      busy = false;
    }
  }
</script>

<Sheet
  bind:open={
    () => open,
    (v) => {
      if (!v) file = null;
    }
  }
  title={t('profile.crop.title')}
  center
>
  {#if bad}<p role="alert">{t('profile.crop.bad')}</p>
  {:else}
    <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions, a11y_no_interactive_element_to_noninteractive_role -->
    <canvas
      bind:this={canvas}
      {width}
      {height}
      class={{ round, wait: !img }}
      tabindex="0"
      role="application"
      aria-label={t('profile.crop.hint')}
      onpointerdown={down}
      onpointermove={move}
      onpointerup={up}
      onpointercancel={up}
      onkeydown={key}
      onwheel={(e) => {
        e.preventDefault();
        crop = zoomAt(crop, crop.zoom * Math.exp(-e.deltaY / 500), ...at(e), size, aspect);
      }}
    ></canvas>
    <p class="hint">{t('profile.crop.hint')}</p>
    <div class="tools">
      <IconButton
        label={t('profile.crop.left')}
        onclick={() => (crop = rotate(crop, -1, size, aspect))}
      >
        <RotateCcw />
      </IconButton>
      <div class="z">
        <Slider
          label={t('profile.crop.zoom')}
          hideLabel
          min={1}
          max={MAX_ZOOM}
          step={0.01}
          value={crop.zoom}
          oninput={(v) => (crop = zoomAt(crop, v, 0, 0, size, aspect))}
          onchange={() => (crop = clampCrop(crop, size, aspect))}
        />
      </div>
      <IconButton
        label={t('profile.crop.right')}
        onclick={() => (crop = rotate(crop, 1, size, aspect))}
      >
        <RotateCw />
      </IconButton>
    </div>
  {/if}
  {#snippet footer()}<Button variant="ghost" onclick={() => (file = null)}>
      {t('common.cancel')}
    </Button><Button variant="primary" disabled={!img} {busy} onclick={save}>
      {t('profile.crop.use')}
    </Button>{/snippet}
</Sheet>

<style>
  canvas {
    width: 100%;
    height: auto;
    max-height: 52dvh;
    object-fit: contain;
    border-radius: 12px;
    background: var(--fill);
    touch-action: none;
    cursor: grab;
  }
  canvas:active {
    cursor: grabbing;
  }
  .round {
    border-radius: 50%;
    width: min(100%, 340px);
    margin: 0 auto;
  }
  .wait {
    opacity: 0.4;
  }
  .hint {
    margin-top: 12px;
    color: var(--ink-2);
    font-size: var(--t-xs);
    text-align: center;
  }
  .tools {
    display: flex;
    align-items: center;
    gap: 12px;
    margin-top: 8px;
  }
  .z {
    flex: 1;
  }
</style>
