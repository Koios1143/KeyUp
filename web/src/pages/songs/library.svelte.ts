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
    /* Ignore */
  }
  return null;
};

/** State of the song selection page; kept after leaving, so returning stops at the same song. */
class Library {
  items = $state.raw<Song[]>([]);
  total = $state(0);
  loading = $state(true);
  /** Error code of a failed load. */
  failed = $state<ErrorCode | null>(null);
  q = $state('');
  lang = $state('');
  filter = $state<Filter>('all');
  sort = $state<NonNullable<SongQuery['sort']>>((store('kara_sort') as never) || 'recent');
  index = $state(0);
  /** Incremented on every list reload */
  stamp = $state(0);
  preview = $state(store('kara_preview') !== '0');
  stats = $state.raw<ProfileStats | null>(null);
  /** Direction of the last selection move; the background moves accordingly. */
  dir = $state(1);
  /** Multi-select: keeps the whole song, so it survives page changes and filtering. */
  picking = $state(false);
  picked = new SvelteMap<string, Song>();
  /** Songs found online, appended after the library. Only present while searching. */
  web = $state.raw<Song[]>([]);
  /** The whole list on screen. */
  get rows() {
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
  /**
   * The server reports a song change: download finished, renamed, newly added. Songs in the list
   * are replaced in place; new songs are added together once notifications stop, and the selection
   * does not change.
   */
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
  /**
   * A song was deleted. The selection does not change; if it was the deleted one, select the next.
   */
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
      /* Added on the next load. */
    }
  }
  /** The user's own best scores and vocal range. */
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
  /**
   * Songs already picked at random are not repeated; start over only after all have been picked.
   */
  private drawn = new Set<string>();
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
  /** Return to the previous randomly picked song. */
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
