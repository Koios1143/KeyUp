import { room } from '@/lib/state/room.svelte';

/** 校時會讓推算的位置小幅倒退。跟著退的話，剛換句的歌詞會上下來回，所以停在原處等它追上。 */
export const steady = (now: number, next: number, playing: boolean): number =>
  (playing && next < now && now - next < 600) || Math.abs(next - now) <= 8 ? now : next;

/** 依房間時鐘推算的播放位置。只在畫面可見且播放中時更新。 */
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
