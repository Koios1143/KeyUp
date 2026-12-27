<script lang="ts">
  import { untrack } from 'svelte';
  import { t } from '@/lib/i18n';
  /**
   * Live microphone level, from −60 to 0 dB. The microphone is opened only while this component
   * exists.
   */
  let {
    device,
    gain = 0,
    onready,
  }: {
    device: string;
    gain?: number;
    /** Browsers provide device names only after the microphone is open */
    onready?: () => void;
  } = $props();
  let bar = $state<HTMLElement>(),
    peak = $state<HTMLElement>(),
    level = $state<'none' | 'low' | 'ok' | 'high'>('none'),
    failed = $state(false);
  $effect(() => {
    const id = device;
    let stream: MediaStream | undefined,
      ctx: AudioContext | undefined,
      raf = 0,
      dead = false;
    failed = false;
    navigator.mediaDevices
      .getUserMedia({
        audio: {
          deviceId: id === 'default' ? undefined : { exact: id },
          echoCancellation: false,
          noiseSuppression: false,
          autoGainControl: false,
        },
      })
      .then(
        (s) => {
          if (dead) {
            s.getTracks().forEach((x) => x.stop());
            return;
          }
          stream = s;
          untrack(() => onready?.());
          ctx = new AudioContext();
          const a = ctx.createAnalyser();
          a.fftSize = 2048;
          ctx.createMediaStreamSource(s).connect(a);
          ctx.resume();
          const buf = new Float32Array(a.fftSize);
          let smooth = -60,
            hold = -60,
            loud = -60,
            told = 0;
          const tick = (now: number) => {
            raf = requestAnimationFrame(tick);
            a.getFloatTimeDomainData(buf);
            let max = 0;
            for (const x of buf) max = Math.max(max, Math.abs(x));
            const db = Math.max(-60, 20 * Math.log10(max + 1e-6) + gain);
            smooth = Math.max(db, smooth - 1.2);
            hold = Math.max(db, hold - 0.25);
            loud = Math.max(db, loud - 0.12);
            if (bar) bar.style.transform = `scaleX(${Math.min(1, (smooth + 60) / 60)})`;
            if (peak) peak.style.left = `${Math.min(100, ((hold + 60) / 60) * 100)}%`;
            if (now - told > 400) {
              told = now;
              level = loud > -2 ? 'high' : loud > -26 ? 'ok' : loud > -48 ? 'low' : 'none';
            }
          };
          raf = requestAnimationFrame(tick);
        },
        () => {
          if (!dead) failed = true;
        },
      );
    return () => {
      dead = true;
      cancelAnimationFrame(raf);
      stream?.getTracks().forEach((x) => x.stop());
      ctx?.close();
    };
  });
</script>

<div class="m">
  <div class="track" aria-hidden="true">
    <i bind:this={bar} class={{ high: level === 'high' }}></i><u bind:this={peak}></u>
  </div>
  <small role="status" class={{ bad: level === 'high' || failed }}>
    {failed ? t('error.audio_device_unavailable') : t(`settings.audio.level_${level}`)}
  </small>
</div>

<style>
  .m {
    display: grid;
    gap: 6px;
  }
  .track {
    position: relative;
    height: 10px;
    border-radius: 5px;
    background: linear-gradient(
      90deg,
      var(--fill) 57%,
      var(--fill-2) 57% 96%,
      rgb(255 154 138 / 0.35) 96%
    );
    overflow: hidden;
  }
  i {
    position: absolute;
    inset: 0;
    background: var(--good);
    transform: scaleX(0);
    transform-origin: 0;
  }
  i.high {
    background: var(--bad);
  }
  u {
    position: absolute;
    top: 0;
    bottom: 0;
    width: 2px;
    background: var(--ink);
    left: 0;
  }
  small {
    font-size: var(--t-xs);
    color: var(--ink-2);
  }
  .bad {
    color: var(--bad);
  }
</style>
