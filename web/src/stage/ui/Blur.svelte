<script lang="ts">
  /**
   * A blurred cover, or (`media`) the current frame of an already loaded image or video. Downscaled
   * and smoothly upscaled only once on load, after which it is a static small image, without a CSS
   * filter that must be recomputed every frame.
   */
  let {
    src = '',
    media = null,
    hidden = false,
    onerror,
  }: {
    src?: string;
    media?: HTMLImageElement | HTMLVideoElement | null;
    hidden?: boolean;
    onerror: () => void;
  } = $props();
  let el = $state<HTMLCanvasElement>(),
    ready = $state(false);
  const surface = (w: number, h: number) => {
    const c = document.createElement('canvas');
    c.width = Math.max(1, Math.round(w));
    c.height = Math.max(1, Math.round(h));
    return c;
  };
  /**
   * Shrink to 128 cells wide, apply three box blurs (close to Gaussian), and let the GPU scale it
   * to the whole screen.
   */
  function paint(img: HTMLImageElement | HTMLVideoElement, out: HTMLCanvasElement) {
    const [iw, ih] =
        img instanceof HTMLVideoElement
          ? [img.videoWidth, img.videoHeight]
          : [img.naturalWidth, img.naturalHeight],
      w = 128,
      h = Math.max(1, Math.min(256, Math.round((w * ih) / (iw || 1)))),
      half = surface(w * 3, h * 3),
      s = half.getContext('2d')!;
    s.imageSmoothingQuality = 'high';
    s.drawImage(img, 0, 0, half.width, half.height);
    out.width = w;
    out.height = h;
    const g = out.getContext('2d', { alpha: false })!;
    g.imageSmoothingQuality = 'high';
    g.drawImage(half, 0, 0, w, h);
    const px = g.getImageData(0, 0, w, h);
    for (let i = 0; i < 3; i++) {
      box(px.data, w, h, 4, w * 4, 3);
      box(px.data, h, w, w * 4, 4, 3);
    }
    g.putImageData(px, 0, 0);
  }
  /** Box blur along one direction; edges repeat the outermost color. */
  function box(
    d: Uint8ClampedArray,
    n: number,
    lines: number,
    step: number,
    next: number,
    r: number,
  ) {
    const row = new Float32Array(n);
    for (let l = 0; l < lines; l++)
      for (let c = 0; c < 3; c++) {
        const o = l * next + c;
        for (let i = 0; i < n; i++) row[i] = d[o + i * step];
        let sum = 0;
        for (let k = -r; k <= r; k++) sum += row[Math.min(n - 1, Math.max(0, k))];
        for (let i = 0; i < n; i++) {
          d[o + i * step] = sum / (2 * r + 1);
          sum += row[Math.min(n - 1, i + r + 1)] - row[Math.max(0, i - r)];
        }
      }
  }
  $effect(() => {
    const out = el,
      url = src;
    if (!out) return;
    if (media) {
      try {
        paint(media, out);
        ready = true;
      } catch {
        onerror();
      }
      return;
    }
    let gone = false;
    ready = false;
    const img = new Image();
    img.decoding = 'async';
    img.onload = () => {
      if (!gone) {
        paint(img, out);
        ready = true;
      }
    };
    img.onerror = () => {
      if (!gone) onerror();
    };
    img.src = url;
    return () => {
      gone = true;
    };
  });
</script>

<canvas bind:this={el} class={{ ready, hidden }}></canvas>

<style>
  canvas {
    position: absolute;
    inset: -4%;
    width: 108%;
    height: 108%;
    object-fit: cover;
    opacity: 0;
    transition: opacity 0.3s;
  }
  .ready {
    opacity: 1;
  }
  /* Removed only after the video fully covers it. */
  .hidden {
    visibility: hidden;
    transition: visibility 0s 0.7s;
  }
</style>
