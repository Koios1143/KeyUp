import { untrack } from 'svelte';
import type { ImportJob, SearchHit, Song } from '@/lib/api';
import { t } from '@/lib/i18n';
import { room } from '@/lib/state/room.svelte';
import { session } from '@/lib/state/session.svelte';
import { toast } from '@/lib/state/toast.svelte';
import { canImport, canKeep, importClosed, tooLong } from '../import/allowed';
import { enqueue, imports as im, isLive } from '../import/store.svelte';
import { lib } from './library.svelte';

/** 停下打字多久才上網找。曲庫的結果不等這個。 */
export const PAUSE = 700;
const known = new Map<string, SearchHit>(), PRE = 'web:';
/** 網路上的歌也用 `Song` 的樣子放進清單，選取、捲動和背景都不必另外處理。它不在曲庫，不能拿去呼叫歌曲的 API。 */
export function asSong(h: SearchHit): Song {
  const id = PRE + h.url; known.set(id, h);
  return { id, title: h.title, artist: h.uploader, lang: 'unknown', duration_ms: h.duration_ms ?? 0, tags: [], source: { platform: h.platform, url: h.url, external_id: h.external_id }, stems: {}, cover: h.thumbnail ? ({ path: h.thumbnail } as Song['cover']) : null, color: '#1c1c22', preview_ms: 0, sections: [], parts: 1, readiness: { playable: false, stems: false, lyrics: false, timing: false, melody: false, video: false }, quality: { needs_review: false } as Song['quality'], added_at: 0, play_count: 0, mode: 'full', temporary: true, confirmed: true, away: false };
}
/** 這一列是不是網路上的歌；曲庫的歌回 null。 */
export const hitOf = (s: Pick<Song, 'id'> | null | undefined): SearchHit | null => (s?.id.startsWith(PRE) ? (known.get(s.id) ?? null) : null);
export const siteName = (p: string) => t(`import.${p === 'youtube' || p === 'bilibili' ? p : 'other'}`);
/** 任何人都不能匯入更長的影片，所以不列出來。 */
const LONGEST = 30 * 60_000 + 2000;
/** 上面已經列出來的歌不再列一次。 */
export const fresh = (hits: SearchHit[], items: Song[]) => { const has = new Set(items.map((s) => s.id)); return hits.filter((h) => (h.duration_ms ?? 0) <= LONGEST && (!h.song_id || !has.has(h.song_id))); };
/** 值得上網找的字：網址有自己的處理方式，一個字母的結果沒有用。 */
export const worth = (q: string) => (/^https?:\/\//.test(q) ? false : [...q].length > 1 || /[^\x00-\x7f]/.test(q));

export const online = {
  /** 這裡能不能上網找歌。 */
  get on() { return session.info?.features.online_import !== false && canImport() && !importClosed(); },
  /** 篩選收藏、語言或選取多首時只看曲庫。 */
  get shown() { return online.on && !lib.picking && lib.filter === 'all' && !lib.lang && worth(lib.q.trim()); },
  /** 還在打字或正在搜尋。 */
  get waiting() { const q = lib.q.trim(); return online.shown && (im.searched !== q || im.pending.length > 0) && !online.failed; },
  /** 搜尋不了的網站名稱，要到匯入頁處理：少了工具，或網站連不上。都正常時是空字串。 */
  get failed() { return online.shown && im.searched === lib.q.trim() && !im.pending.length ? Object.keys(im.errors).map(siteName).join(t('common.sep.and')) : ''; },
  job: (h: SearchHit): ImportJob | null => { const j = im.jobOf(h.url); return j && isLive(j) ? j : null; },
  why: (h: SearchHit): string | null => tooLong(h.duration_ms),
  /** 點這首：在背景準備，可以唱時自動排進待唱清單，唱完不留。 */
  async play(h: SearchHit) { if (online.job(h) || asking.has(h.url)) return; const long = online.why(h); if (long) { toast(long, 'bad'); return; } if (h.song_id) { enqueue(h.song_id, h.title); return; } if (room.refused === 'left') room.comeBack(); asking.add(h.url); try { await im.playOnce(h); } finally { asking.delete(h.url); } },
  /** 新增到曲庫，不排進待唱。 */
  async keep(h: SearchHit) { if (!canKeep() || h.song_id || online.job(h)) return; const d = $state(im.fromHit(h)); d.once = false; d.enqueue = false; if (await im.start(d)) toast(t('import.started', { title: h.title })); },
};
const asking = new Set<string>();

/** 停下打字後上網找目前輸入的歌。回傳取消函式。 */
export function wait() {
  const q = lib.q.trim(); if (!online.shown || im.searched === q) return;
  const id = setTimeout(() => { im.q = q; void im.search(q); }, PAUSE); return () => clearTimeout(id);
}
/** 把結果接到清單後面；換了字就先收起來。 */
export function place() { const list = online.shown && im.searched === lib.q.trim() ? fresh(im.hits, lib.items).map(asSong) : []; untrack(() => lib.setWeb(list)); }
/** 跟著選歌頁的搜尋框。回傳停止函式。 */
export function follow() {
  const stop = $effect.root(() => { $effect(wait); $effect(place); }), off = session.me ? im.use() : undefined;
  return () => { stop(); off?.(); lib.setWeb([]); };
}
