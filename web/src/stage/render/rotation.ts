/**
 * Rules of the background slideshow: when to rotate, which image is next and when to change. Does
 * not touch the screen or the network.
 */
export type Artwork = {
  /** The background the user chose */
  backdrop: 'video' | 'cover' | 'color' | 'black';
  /** There is a current song */
  song: boolean;
  /** The song's video: none, fails to load, or usable */
  video: 'none' | 'bad' | 'ok';
  /** The song's cover is usable */
  cover: boolean;
};
export type Rules = { enabled: boolean; when: 'no_artwork' | 'no_video' };
export function wants(a: Artwork, r: Rules): boolean {
  if (
    !r.enabled ||
    !a.song ||
    a.backdrop === 'color' ||
    a.backdrop === 'black' ||
    (a.backdrop === 'video' && a.video === 'ok')
  )
    return false;
  // When there is a video but the user chose the cover, show the cover as chosen.
  return !a.cover || (r.when === 'no_video' && a.video !== 'ok');
}

/** When the host has videos turned off, rotate images only. */
export const playable = <T extends { kind: 'image' | 'video' }>(
  items: readonly T[],
  video: boolean,
): readonly T[] => (video ? items : items.filter((x) => x.kind === 'image'));

/**
 * Skip files that fail to load for now; it may just be a temporary network outage, so retry after a
 * while.
 */
export const RETRY_MS = 300_000;
/**
 * Each item appears once per round, and the same image never appears twice in a row across rounds.
 * `peek` can be asked repeatedly; only `take` counts.
 */
export class Rotation<T extends { id: string }> {
  current: string | null = null;
  private items: T[] = [];
  private queue: string[] = [];
  private failed = new Map<string, number>();
  private at = -1;
  private shuffle = true;
  constructor(private rand: () => number = Math.random) {}
  /**
   * Update the list. In sequential order, continue from the current position; the item being shown
   * is unaffected, and the unfinished round is not reshuffled.
   */
  set(items: readonly T[], shuffle: boolean) {
    const had = this.items.map((x) => x.id),
      has = new Set(items.map((x) => x.id)),
      same = shuffle === this.shuffle,
      before = had
        .slice(0, this.at + 1)
        .reverse()
        .find((id) => has.has(id));
    this.items = [...items];
    this.shuffle = shuffle;
    this.at = items.findIndex((x) => x.id === before);
    for (const id of this.failed.keys()) if (!has.has(id)) this.failed.delete(id);
    if (!shuffle || !same) {
      this.queue = [];
      return;
    }
    this.queue = this.queue.filter((id) => has.has(id));
    if (this.queue.length)
      for (const x of items)
        if (!had.includes(x.id))
          this.queue.splice(Math.floor(this.rand() * (this.queue.length + 1)), 0, x.id);
  }
  has(id: string) {
    return this.items.some((x) => x.id === id);
  }
  /**
   * The next item to show; null when there is nothing else to switch to. `shown` false means
   * nothing is on screen (such as just after switching back), in which case the only item can be
   * reused.
   */
  peek(now: number, shown = true): T | null {
    const works = (id: string) => now - (this.failed.get(id) ?? -Infinity) >= RETRY_MS,
      usable = (id: string) => id !== this.current && works(id),
      find = () => this.queue.find(usable);
    if (!this.shuffle) this.queue = this.round();
    let id = find();
    if (id === undefined) {
      this.queue = this.round();
      id = find();
    }
    if (id === undefined && !shown && this.current !== null && works(this.current))
      id = this.current;
    return this.items.find((x) => x.id === id) ?? null;
  }
  take(id: string) {
    this.current = id;
    this.at = this.items.findIndex((x) => x.id === id);
    this.queue = this.queue.filter((x) => x !== id);
  }
  fail(id: string, now: number) {
    this.failed.set(id, now);
    if (this.current === id) this.current = null;
  }
  private round(): string[] {
    const ids = this.items.map((x) => x.id);
    if (!this.shuffle) return [...ids.slice(this.at + 1), ...ids.slice(0, this.at + 1)];
    for (let i = ids.length - 1; i > 0; i--) {
      const j = Math.floor(this.rand() * (i + 1));
      [ids[i], ids[j]] = [ids[j], ids[i]];
    }
    if (ids.length > 1 && ids[0] === this.current) ids.push(ids.shift()!);
    return ids;
  }
}

export type Playing = {
  kind: 'image' | 'video';
  /** The video is used only as a still image (preparing, results, reduced effects) */
  still: boolean;
  shownMs: number;
  seconds: number;
  ended: boolean;
  /** How long the video should have been playing but did not advance */
  stuckMs: number;
};
export const STUCK_MS = 10_000;
/** Whether it is time for the next one: images go by time, videos by whether playback has ended. */
export const due = (p: Playing): boolean =>
  p.kind === 'video' && !p.still ? p.ended || p.stuckMs >= STUCK_MS : p.shownMs >= p.seconds * 1000;

/**
 * Pictures with average brightness above this (0–1) are dimmed down to it, so that the gray unsung
 * lyrics stay legible.
 */
export const BRIGHT = 0.55;
/** Compute from RGBA pixels the black opacity to add; 0 when not bright enough. */
export function glare(px: ArrayLike<number>): number {
  let sum = 0;
  for (let i = 0; i + 3 < px.length; i += 4)
    sum += (px[i] * 0.299 + px[i + 1] * 0.587 + px[i + 2] * 0.114) / 255;
  const mean = px.length ? sum / (px.length / 4) : 0;
  return mean > BRIGHT ? 1 - BRIGHT / mean : 0;
}
