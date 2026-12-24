import { room } from '@/lib/state/room.svelte';

/** 依房間時鐘推算的播放位置。只在畫面可見且播放中時更新。 */
export class Playhead {
  ms = $state(0);
  run() {
    let raf = 0, last = 0;
    const step = (now: number) => { raf = requestAnimationFrame(step); if (now - last < 40) return; last = now; const p = Math.max(0, Math.min(room.position(), room.current?.song.duration_ms ?? 0)); if (Math.abs(p - this.ms) > 8) this.ms = p; };
    raf = requestAnimationFrame(step); return () => cancelAnimationFrame(raf);
  }
}
