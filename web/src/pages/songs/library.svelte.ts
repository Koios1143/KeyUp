import {
  api,
  ApiFail,
  type ErrorCode,
  type ProfileStats,
  type Song,
  type SongQuery,
} from '@/lib/api';
import { SvelteMap } from 'svelte/reactivity';
import { mine } from '@/lib/songs/best.svelte';
import { session } from '@/lib/state/session.svelte';
import { sound } from '@/lib/state/sound.svelte';

export type Filter = 'all' | 'favorites' | 'unsung' | 'review';
const store = (k: string, v?: string) => {
  try {
    if (v === undefined) return localStorage.getItem(k);
    localStorage.setItem(k, v);
  } catch {
    /* 略 */
  }
  return null;
};

/** 選歌頁狀態；離開頁面後保留，回來時停在同一首。 */
class Library {
  items = $state.raw<Song[]>([]);
  total = $state(0);
  loading = $state(true);
  /** 載入失敗的錯誤代碼。 */ failed = $state<ErrorCode | null>(null);
  q = $state('');
  lang = $state('');
  filter = $state<Filter>('all');
  sort = $state<NonNullable<SongQuery['sort']>>((store('kara_sort') as never) || 'recent');
  index = $state(0);
  /** 每次重新載入清單加一 */ stamp = $state(0);
  preview = $state(store('kara_preview') !== '0');
  stats = $state.raw<ProfileStats | null>(null);
  /** 上一次選取移動的方向，背景依此移動。 */ dir = $state(1);
  /** 多選：保留整首歌，換頁或篩選後仍在。 */ picking = $state(false);
  picked = new SvelteMap<string, Song>();
  /** 網路上找到的歌，接在曲庫的後面。只有搜尋時才有。 */ web = $state.raw<Song[]>([]);
  /** 畫面上的整份清單。 */ get rows() {
    return this.web.length ? [...this.items, ...this.web] : this.items;
  }
  setWeb(list: Song[]) {
    if (!list.length && !this.web.length) return;
    const keep = this.song?.id;
    this.web = list;
    const at = this.rows.findIndex((s) => s.id === keep);
    this.index = at >= 0 ? at : Math.max(0, Math.min(this.index, this.items.length - 1));
  }
  private cursor: string | null = null;
  private abort?: AbortController;
  private who = '';
  toggle(s: Song) {
    if (!this.picked.delete(s.id)) this.picked.set(s.id, s);
  }
  endPick() {
    this.picking = false;
    this.picked.clear();
  }
  go(i: number) {
    if (i === this.index) return;
    this.dir = i > this.index ? 1 : -1;
    this.index = i;
    sound.play('select');
    if (i > this.items.length - 40) void this.more();
  }
  get song(): Song | undefined {
    return this.items[this.index] ?? this.web[this.index - this.items.length];
  }
  async load() {
    this.abort?.abort();
    const a = (this.abort = new AbortController()),
      keep = this.song?.id;
    this.loading = true;
    this.failed = null;
    store('kara_sort', this.sort);
    try {
      const r = await api.songs(
        {
          q: this.q.trim(),
          lang: this.lang,
          sort: this.sort,
          filter: this.filter === 'all' ? undefined : this.filter,
          limit: 200,
        },
        a.signal,
      );
      if (a.signal.aborted) return;
      this.items = r.items;
      this.total = r.total;
      this.cursor = r.next_cursor ?? null;
      const at = this.q ? 0 : r.items.findIndex((s) => s.id === keep);
      this.index = Math.max(0, at);
      this.stamp++;
    } catch (e) {
      if ((e as Error).name === 'AbortError') return;
      this.failed = e instanceof ApiFail ? e.code : 'internal';
    }
    this.loading = false;
    this.loadMe();
  }
  async more() {
    if (!this.cursor || this.loading) return;
    const c = this.cursor;
    this.cursor = null;
    try {
      const r = await api.songs({
        q: this.q.trim(),
        lang: this.lang,
        sort: this.sort,
        filter: this.filter === 'all' ? undefined : this.filter,
        limit: 200,
        cursor: c,
      });
      const seen = new Set(this.items.map((s) => s.id));
      this.items = [...this.items, ...r.items.filter((s) => !seen.has(s.id))];
      this.cursor = r.next_cursor ?? null;
    } catch {
      this.cursor = c;
    }
  }
  private later?: ReturnType<typeof setTimeout>;
  /** 伺服器通知歌曲有變動：下載完成、改名、新加入。清單裡的歌原地換掉；新歌等通知停下來再一起補上，選取的歌不變。 */
  changed(s: Song) {
    const i = this.items.findIndex((x) => x.id === s.id);
    if (this.picked.has(s.id)) this.picked.set(s.id, s);
    if (i >= 0) {
      this.items = this.items.with(i, s);
      return;
    }
    if (s.temporary || this.q || this.lang || this.filter !== 'all' || this.cursor) return;
    clearTimeout(this.later);
    this.later = setTimeout(() => void this.refill(), 800);
  }
  /** 歌曲被刪除。選取的歌不變；刪掉的正是它時選下一首。 */
  removed(id: string) {
    this.picked.delete(id);
    const i = this.items.findIndex((x) => x.id === id);
    if (i < 0) return;
    this.items = this.items.toSpliced(i, 1);
    this.total = Math.max(0, this.total - 1);
    if (i < this.index || this.index >= this.rows.length) this.index = Math.max(0, this.index - 1);
  }
  private async refill() {
    if (this.loading || this.q || this.lang || this.filter !== 'all') return;
    const at = this.stamp;
    try {
      const r = await api.songs({ q: '', lang: '', sort: this.sort, limit: 200 });
      if (at !== this.stamp || this.loading || this.q || this.lang || this.filter !== 'all') return;
      const keep = this.song?.id;
      this.items = r.items;
      this.total = r.total;
      this.cursor = r.next_cursor ?? null;
      this.index = Math.max(
        0,
        r.items.findIndex((x) => x.id === keep),
      );
    } catch {
      /* 下次載入時會補上 */
    }
  }
  /** 自己的最佳成績與音域。 */
  private async loadMe() {
    void mine.load();
    const id = session.me?.profile.id ?? '';
    if (!id) {
      this.stats = null;
      this.who = '';
      return;
    }
    if (this.who === id && this.stats) return;
    const stats = await api.stats(id).catch(() => null);
    this.who = id;
    this.stats = stats;
  }
  move(d: number) {
    const n = this.items.length + this.web.length;
    if (!n) return;
    this.go(Math.min(n - 1, Math.max(0, this.index + d)));
  }
  /** 隨機選過的歌先不重複；全部輪過一次才重來。 */ private drawn = new Set<string>();
  private trail: string[] = [];
  random() {
    const now = this.song;
    if (!now || this.items.length < 2) return;
    this.drawn.add(now.id);
    let left = this.items.flatMap((s, i) => (this.drawn.has(s.id) ? [] : [i]));
    if (!left.length) {
      this.drawn = new Set([now.id]);
      left = this.items.flatMap((s, i) => (s.id === now.id ? [] : [i]));
    }
    this.trail.push(now.id);
    if (this.trail.length > 200) this.trail.shift();
    this.go(left[Math.floor(Math.random() * left.length)]);
  }
  /** 回到上一首隨機選到的歌。 */
  unrandom() {
    for (let id = this.trail.pop(); id; id = this.trail.pop()) {
      const i = this.items.findIndex((s) => s.id === id);
      if (i >= 0 && i !== this.index) {
        this.drawn.delete(this.song!.id);
        this.go(i);
        return;
      }
    }
  }
  togglePreview() {
    this.preview = !this.preview;
    store('kara_preview', this.preview ? '1' : '0');
  }
}
export const lib = new Library();
