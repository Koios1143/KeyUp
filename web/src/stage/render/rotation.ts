/** 輪播背景的規則：什麼時候輪播、下一張是哪一張、什麼時候換。不碰畫面與網路。 */
export type Artwork = {
  /** 使用者選的背景 */ backdrop: 'video' | 'cover' | 'color' | 'black';
  /** 目前有歌曲 */ song: boolean;
  /** 歌曲的影片：沒有、載不出來、可以用 */ video: 'none' | 'bad' | 'ok';
  /** 歌曲的封面可以用 */ cover: boolean;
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
  // 有影片但使用者選了封面，就照他選的顯示封面
  return !a.cover || (r.when === 'no_video' && a.video !== 'ok');
}

/** 主機關閉影片時只輪播圖片。 */
export const playable = <T extends { kind: 'image' | 'video' }>(
  items: readonly T[],
  video: boolean,
): readonly T[] => (video ? items : items.filter((x) => x.kind === 'image'));

/** 載不出來的檔案先跳過；可能只是網路暫時中斷，所以過一陣子再試。 */
export const RETRY_MS = 300_000;
/** 每一輪每個項目各出現一次，換輪時不會連續出現同一張。`peek` 可以重複問，`take` 才算數。 */
export class Rotation<T extends { id: string }> {
  current: string | null = null;
  private items: T[] = [];
  private queue: string[] = [];
  private failed = new Map<string, number>();
  private at = -1;
  private shuffle = true;
  constructor(private rand: () => number = Math.random) {}
  /** 更新清單。依順序播放時從目前的位置接下去；不影響正在顯示的項目，也不重排還沒播完的這一輪。 */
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
  /** 接下來要顯示的項目；沒有別的可以換時是 null。`shown` 為假代表畫面上沒有東西（例如剛切回來），這時唯一的項目也可以再用。 */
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
  /** 影片只當靜態畫面用（準備、成績、降低效果時） */ still: boolean;
  shownMs: number;
  seconds: number;
  ended: boolean;
  /** 影片應該在播放卻沒有前進的時間 */ stuckMs: number;
};
export const STUCK_MS = 10_000;
/** 該不該換下一個：圖片看時間，影片看有沒有播完。 */
export const due = (p: Playing): boolean =>
  p.kind === 'video' && !p.still ? p.ended || p.stuckMs >= STUCK_MS : p.shownMs >= p.seconds * 1000;

/** 平均亮度超過這個值（0–1）的畫面再壓暗到這裡，尚未唱到的灰色歌詞才看得清楚。 */
export const BRIGHT = 0.55;
/** 由 RGBA 像素算出要加上的黑色不透明度；不夠亮時是 0。 */
export function glare(px: ArrayLike<number>): number {
  let sum = 0;
  for (let i = 0; i + 3 < px.length; i += 4)
    sum += (px[i] * 0.299 + px[i + 1] * 0.587 + px[i + 2] * 0.114) / 255;
  const mean = px.length ? sum / (px.length / 4) : 0;
  return mean > BRIGHT ? 1 - BRIGHT / mean : 0;
}
