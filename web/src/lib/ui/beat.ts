/** 跟著聽得到的聲音走的拍點時鐘。時間每個畫面都從播放器讀取，所以跳段後仍然準。沒有來源時停止，不耗電。 */
export type Beats = { beats_ms: readonly number[]; downbeats_ms: readonly number[] };
export type Source = {
  id: string;
  /** 現在聽到的位置（毫秒）；沒有在播放時為 null */ time: () => number | null;
  beats: Beats | null;
};
export type Tick = {
  id: string;
  ms: number;
  /** 0–1，拍點上最大，之後衰減 */ pulse: number;
  /** 第幾拍，沒有拍點時為 -1 */ beat: number;
  strong: boolean;
};

/** 每一拍是不是小節第一拍。沒有小節資料時全部是 false，不猜。 */
export const strongs = (b: Beats) => {
  const d = b.downbeats_ms;
  let j = 0;
  return b.beats_ms.map((t) => {
    while (j < d.length - 1 && Math.abs(d[j + 1] - t) <= Math.abs(d[j] - t)) j++;
    return d.length > 0 && Math.abs(d[j] - t) <= 70;
  });
};
/** 最後一個不晚於 ms 的拍點，沒有則為 -1。 */
export function beatAt(beats: readonly number[], ms: number) {
  let a = 0,
    b = beats.length;
  while (a < b) {
    const m = (a + b) >> 1;
    if (beats[m] <= ms) a = m + 1;
    else b = m;
  }
  return a - 1;
}
const DECAY = 150;
export const pulseOf = (age: number, level: number) =>
  age < 0 || age > 900 ? 0 : level * Math.exp(-age / DECAY);

class BeatClock {
  private src: Source | null = null;
  private strong: boolean[] = [];
  private bars = false;
  private subs = new Set<(t: Tick | null) => void>();
  private raf = 0;
  private last = 0;
  private gap = 16.7;
  set(s: Source | null) {
    if (!s && !this.src) return;
    this.src = s;
    this.strong = s?.beats ? strongs(s.beats) : [];
    this.bars = this.strong.includes(true);
    if (s) this.run();
    else this.rest();
  }
  on(f: (t: Tick | null) => void) {
    this.subs.add(f);
    this.run();
    return () => {
      this.subs.delete(f);
    };
  }
  private rest() {
    cancelAnimationFrame(this.raf);
    this.raf = 0;
    for (const f of this.subs) f(null);
  }
  private run() {
    if (!this.raf && this.src && this.subs.size) {
      this.last = 0;
      this.raf = requestAnimationFrame(this.frame);
    }
  }
  private frame = (at: number) => {
    this.raf = 0;
    const s = this.src;
    if (!s || !this.subs.size) return;
    this.raf = requestAnimationFrame(this.frame);
    if (this.last && at - this.last < 60) this.gap += (at - this.last - this.gap) * 0.1;
    this.last = at;
    const heard = s.time();
    if (heard === null) {
      for (const f of this.subs) f(null);
      return;
    }
    // 這個畫面要到下一次更新才看得到，所以用那時候的位置。
    const ms = heard + this.gap,
      b = s.beats?.beats_ms ?? [],
      i = beatAt(b, ms),
      strong = !!this.strong[i];
    const tick: Tick = {
      id: s.id,
      ms,
      pulse: i < 0 ? 0 : pulseOf(ms - b[i], !this.bars ? 0.75 : strong ? 1 : 0.55),
      beat: i,
      strong,
    };
    for (const f of this.subs) f(tick);
  };
}
export const beat = new BeatClock();
