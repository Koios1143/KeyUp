import { room } from '@/lib/state/room.svelte';

/**
 * Clock sync can move the estimated position back slightly. Following it would make lyrics that
 * just changed line bounce up and down, so it holds in place until time catches up.
 */
export const steady = (now: number, next: number, playing: boolean): number =>
  (playing && next < now && now - next < 600) || Math.abs(next - now) <= 8 ? now : next;

/**
 * Playback position estimated from the room clock. Updates only while the screen is visible and
 * playing.
 */
export class Playhead {
  ms = $state(0);
  run() {
    let raf = 0,
      last = 0;
    const step = (now: number) => {
      raf = requestAnimationFrame(step);
      if (now - last < 40) return;
      last = now;
      const p = Math.max(0, Math.min(room.position(), room.current?.song.duration_ms ?? 0));
      this.ms = steady(this.ms, p, !!room.transport?.playing);
    };
    raf = requestAnimationFrame(step);
    return () => cancelAnimationFrame(raf);
  }
}
