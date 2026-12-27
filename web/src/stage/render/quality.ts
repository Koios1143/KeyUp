/**
 * Effects are reduced step by step when rendering cannot keep up: 1 turns off frosted glass, 2
 * lowers the resolution of lyrics and pitch, 3 lowers it further. Video and text content are
 * unchanged.
 */
export const MAX_LEVEL = 3;
export const canvasScale = (level: number) => (level >= 3 ? 0.5 : level === 2 ? 0.72 : 1);
/**
 * The target is 60, or the screen's rate when the screen is slower; while the screen's speed is
 * unknown, only handle obvious stutter.
 */
const UNKNOWN = 46,
  WINDOW_MS = 2000,
  SKIP_MS = 400;

/**
 * Looks only at actual frame intervals. When reducing effects does not help (for example a 30 Hz
 * screen or browser throttling), restore and stop trying.
 */
export class Governor {
  level = 0;
  private hz = 0;
  private all: number[] = [];
  private sum = 0;
  private bad = 0;
  private first = 0;
  private settle = 0;
  private stop = false;
  private floor = 0;
  private tried = new Set<number>();
  get enough() {
    return Math.max(UNKNOWN, Math.min(60, this.hz) * 0.92);
  }
  /**
   * Call once per frame; returns true when the level changes. With `active` false (idle, preparing)
   * it only observes the screen's refresh rate.
   */
  frame(ms: number, active = true): boolean {
    if (this.stop || ms <= 0) return false;
    if (ms > SKIP_MS) {
      this.reset();
      return false;
    } // The tab is in the background or loading.
    if (this.settle > 0) {
      this.settle -= ms;
      return false;
    }
    this.all.push(ms);
    this.sum += ms;
    if (this.sum < WINDOW_MS) return false;
    const l = this.all.sort((a, b) => a - b),
      fps = (l.length * 1000) / this.sum;
    this.hz = Math.max(this.hz, 1000 / l[Math.floor(l.length * 0.2)]);
    this.all = [];
    this.sum = 0;
    if (!active || fps >= this.enough) {
      this.bad = 0;
      return false;
    }
    if (++this.bad < 2) return false;
    this.bad = 0;
    if (this.level === 0) this.first = fps;
    if (this.level < MAX_LEVEL) {
      this.level++;
      if (this.tried.has(this.level - 1)) this.floor = this.level;
      this.settle = 500;
      return true;
    }
    this.stop = true;
    if (fps > this.first * 1.12) return false;
    this.level = 0;
    return true;
  }
  /**
   * Try restoring one level on a song change, since the slowness may have been temporary; if it
   * slows again after restoring, do not retry.
   */
  relax(): boolean {
    this.reset();
    if (this.stop || this.level <= this.floor) return false;
    this.level--;
    this.tried.add(this.level);
    return true;
  }
  reset() {
    this.all = [];
    this.sum = this.bad = 0;
    this.settle = 500;
  }
}
