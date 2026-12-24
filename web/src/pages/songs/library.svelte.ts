import { api, ApiFail, type ErrorCode, type Performance, type ProfileStats, type Song, type SongQuery } from '@/lib/api';
import { SvelteMap } from 'svelte/reactivity';
import { session } from '@/lib/state/session.svelte';


export type Filter = 'all' | 'favorites' | 'unsung' | 'review';
const store = (k: string, v?: string) => { try { if (v === undefined) return localStorage.getItem(k); localStorage.setItem(k, v); } catch { /* 略 */ } return null; };

/** 選歌頁狀態；離開頁面後保留，回來時停在同一首。 */
class Library {
  items = $state.raw<Song[]>([]); total = $state(0); loading = $state(true); /** 載入失敗的錯誤代碼。 */ failed = $state<ErrorCode | null>(null);
  q = $state(''); lang = $state(''); filter = $state<Filter>('all'); sort = $state<NonNullable<SongQuery['sort']>>((store('kara_sort') as never) || 'recent');
  index = $state(0); preview = $state(store('kara_preview') !== '0');
  best = $state.raw(new Map<string, Performance>()); /** 自己唱過幾次；紀錄太多時只看得到最近的，次數是下限。 */ sung = $state.raw(new Map<string, number>()); capped = $state(false); stats = $state.raw<ProfileStats | null>(null);
  /** 上一次選取移動的方向，背景依此移動。 */ dir = $state(1);
  /** 多選：保留整首歌，換頁或篩選後仍在。 */ picking = $state(false); picked = new SvelteMap<string, Song>();
  private cursor: string | null = null; private abort?: AbortController; private who = '';
  toggle(s: Song) { if (!this.picked.delete(s.id)) this.picked.set(s.id, s); }
  endPick() { this.picking = false; this.picked.clear(); }
  go(i: number) { if (i === this.index) return; this.dir = i > this.index ? 1 : -1; this.index = i; if (i > this.items.length - 40) void this.more(); }
  get song(): Song | undefined { return this.items[this.index]; }
  async load() {
    this.abort?.abort(); const a = (this.abort = new AbortController()), keep = this.song?.id; this.loading = true; this.failed = null; store('kara_sort', this.sort);
    try {
      const r = await api.songs({ q: this.q.trim(), lang: this.lang, sort: this.sort, filter: this.filter === 'all' ? undefined : this.filter, limit: 200 }, a.signal);
      if (a.signal.aborted) return; this.items = r.items; this.total = r.total; this.cursor = r.next_cursor ?? null;
      const at = this.q ? 0 : r.items.findIndex((s) => s.id === keep); this.index = Math.max(0, at);
    } catch (e) { if ((e as Error).name === 'AbortError') return; this.failed = e instanceof ApiFail ? e.code : 'internal'; }
    this.loading = false; this.loadMe();
  }
  async more() {
    if (!this.cursor || this.loading) return; const c = this.cursor; this.cursor = null;
    try { const r = await api.songs({ q: this.q.trim(), lang: this.lang, sort: this.sort, filter: this.filter === 'all' ? undefined : this.filter, limit: 200, cursor: c }); const seen = new Set(this.items.map((s) => s.id)); this.items = [...this.items, ...r.items.filter((s) => !seen.has(s.id))]; this.cursor = r.next_cursor ?? null; } catch { this.cursor = c; }
  }
  /** 自己的最佳成績與音域。 */
  private async loadMe() {
    const id = session.me?.profile.id ?? ''; if (!id) { this.best = new Map(); this.sung = new Map(); this.stats = null; this.who = ''; return; }
    const [list, stats] = await Promise.all([api.performances(id).catch(() => []), this.who === id && this.stats ? this.stats : api.stats(id).catch(() => null)]); this.who = id;
    const m = new Map<string, Performance>(); const n = new Map<string, number>(); for (const p of list) { n.set(p.song_id, (n.get(p.song_id) ?? 0) + 1); const b = m.get(p.song_id); if (p.score && (!b || p.score.total > (b.score?.total ?? 0))) m.set(p.song_id, p); }
    this.best = m; this.sung = n; this.capped = list.length >= 200; this.stats = stats;
  }
  move(d: number) { if (!this.items.length) return; this.go(Math.min(this.items.length - 1, Math.max(0, this.index + d))); }
  random() { if (this.items.length > 1) { let n = this.index; while (n === this.index) n = Math.floor(Math.random() * this.items.length); this.go(n); } }
  togglePreview() { this.preview = !this.preview; store('kara_preview', this.preview ? '1' : '0'); }
}
export const lib = new Library();
