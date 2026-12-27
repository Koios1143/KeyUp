<script lang="ts">
  /** 模糊的封面，或（`media`）已經載入的圖片與影片目前的畫面。只在載入時縮小、平滑放大一次，之後是一張靜態小圖，不使用每個畫面都要重算的 CSS filter。 */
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
  /** 縮到 128 格寬，做三次方框模糊（接近高斯），由 GPU 放大到整個畫面。 */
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
  /** 沿一個方向的方框模糊；邊緣重複最外面的顏色。 */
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
  /* 影片完全蓋住之後才拿掉 */
  .hidden {
    visibility: hidden;
    transition: visibility 0s 0.7s;
  }
</style>
