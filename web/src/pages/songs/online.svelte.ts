import { untrack } from 'svelte';
import { SvelteSet } from 'svelte/reactivity';
import type { ImportJob, SearchHit, Song } from '@/lib/api';
import { t } from '@/lib/i18n';
import { room } from '@/lib/state/room.svelte';
import { session } from '@/lib/state/session.svelte';
import { toast } from '@/lib/state/toast.svelte';
import { ordered } from '@/app/queue/ordered.svelte';
import { isFor, isHit, spotIn, type Spot } from '@/app/queue/spots';
import { canImport, tooLong } from '../import/allowed';
import { listKind, urls } from '../import/parse';
import { enqueue, imports as im, isLive } from '../import/store.svelte';
import { lib } from './library.svelte';
import { pick } from './pick.svelte';

/** 停下打字多久才上網找。曲庫的結果不等這個。 */
export const PAUSE = 700;
const known = new Map<string, SearchHit>(),
  PRE = 'web:';
/** 網路上的歌也用 `Song` 的樣子放進清單，選取、捲動和背景都不必另外處理。它不在曲庫，不能拿去呼叫歌曲的 API。 */
export function asSong(h: SearchHit): Song {
  const id = PRE + h.url;
  known.set(id, h);
  return {
    id,
    title: h.title,
    artist: h.uploader,
    lang: 'unknown',
    duration_ms: h.duration_ms ?? 0,
    tags: [],
    source: { platform: h.platform, url: h.url, external_id: h.external_id },
    stems: {},
    cover: h.thumbnail ? ({ path: h.thumbnail } as Song['cover']) : null,
    color: '#1c1c22',
    preview_ms: 0,
    sections: [],
    parts: 1,
    readiness: {
      playable: false,
      stems: false,
      lyrics: false,
      timing: false,
      melody: false,
      video: false,
    },
    quality: { needs_review: false } as Song['quality'],
    added_at: 0,
    play_count: 0,
    mode: 'full',
    temporary: true,
    confirmed: true,
    away: false,
    hide_lyrics: false,
  };
}
/** 這一列是不是網路上的歌；曲庫的歌回 null。 */
export const hitOf = (s: Pick<Song, 'id'> | null | undefined): SearchHit | null =>
  s?.id.startsWith(PRE) ? (known.get(s.id) ?? null) : null;
export const siteName = (p: string) =>
  t(`import.${p === 'youtube' || p === 'bilibili' ? p : 'other'}`);
/** 任何人都不能匯入更長的影片，所以不列出來。 */
const LONGEST = 30 * 60_000 + 2000;
/** 上面已經列出來的歌不再列一次。 */
export const fresh = (hits: SearchHit[], items: Song[]) => {
  const has = new Set(items.map((s) => s.id));
  return hits.filter((h) => (h.duration_ms ?? 0) <= LONGEST && (!h.song_id || !has.has(h.song_id)));
};
/** 貼上的是連結：單一影片直接列出來，播放清單或好幾個連結先勾選。 */
export const linkOf = (q: string): { list: string[] } | { one: string } | null => {
  const u = urls(q);
  return !u.length ? null : u.length > 1 || listKind(u[0]) === 'list' ? { list: u } : { one: u[0] };
};
/** 值得上網找的字：網址有自己的處理方式，一個字母的結果沒有用。 */
export const worth = (q: string) =>
  /^https?:\/\//.test(q) ? false : [...q].length > 1 || /[^\x00-\x7f]/.test(q);

export const online = {
  /** 這裡能不能上網找歌。 */
  get on() {
    return session.info?.features.online_import !== false && canImport();
  },
  /** 篩選收藏、語言或選取多首時只看曲庫。 */
  get shown() {
    return (
      online.on &&
      !lib.picking &&
      lib.filter === 'all' &&
      !lib.lang &&
      (worth(lib.q.trim()) || !!linkOf(lib.q))
    );
  },
  /** 輸入的是連結。 */
  get link() {
    return online.shown && !!linkOf(lib.q);
  },
  /** 還在打字或正在搜尋。 */
  get waiting() {
    const q = lib.q.trim();
    return online.shown && (im.searched !== q || im.pending.length > 0) && !online.failed;
  },
  /** 連結讀不到的原因；其他時候是空字串。 */
  get linkWhy() {
    return online.link && im.searched === lib.q.trim() && !im.pending.length ? im.linkWhy : '';
  },
  /** 搜尋不了的網站名稱：少了工具，或網站連不上。都正常時是空字串。 */
  get failed() {
    return online.shown && im.searched === lib.q.trim() && !im.pending.length
      ? Object.keys(im.errors).map(siteName).join(t('common.sep.and'))
      : '';
  },
  job: (h: SearchHit): ImportJob | null => {
    const j = im.jobOf(h.url);
    return j && isLive(j) ? j : null;
  },
  /** 這首在待唱清單的位置。 */
  spot: (h: SearchHit): Spot | null => spotIn(room.room, (q) => isHit(q, h, im.jobOf(h.url))),
  /** 替待唱清單裡這一項準備的工作；重新整理之後也找得到。 */
  jobFor: (s: Spot | null): ImportJob | undefined =>
    s ? im.jobs.find((j) => isFor(s.item, j)) : undefined,
  again() {
    void seek(lib.q.trim());
  },
  /** 正在送出，或這首正在加入曲庫。點了又取消的歌還會再準備一下，但可以馬上重新點。 */
  busy: (h: SearchHit) =>
    asking.has(h.url) ||
    (!online.spot(h) && ((j) => !!j && (!j.for_room || ordered.waitsFor(j)))(online.job(h))),
  why: (h: SearchHit): string | null => tooLong(h.duration_ms),
  /** 點這首：馬上排進待唱清單，在背景準備。已經點過的打開它的面板。 */
  async play(h: SearchHit) {
    const at = online.spot(h);
    if (at) {
      if (at.at) ordered.show(at.item, true);
      return;
    }
    if (online.busy(h)) return;
    const long = online.why(h);
    if (long) {
      toast(long, 'bad');
      return;
    }
    if (h.song_id) {
      enqueue(h.song_id, h.title);
      return;
    }
    if (room.refused === 'left') room.comeBack();
    asking.add(h.url);
    try {
      await im.playOnce(h);
    } finally {
      asking.delete(h.url);
    }
  },
};
const asking = new SvelteSet<string>();

function seek(q: string) {
  const l = linkOf(q);
  if (l && 'list' in l) {
    lib.q = '';
    void lib.load();
    return pick.open(l.list);
  }
  im.q = l ? '' : q;
  return l ? im.link(q, l.one) : im.search(q);
}
/** 停下打字後上網找目前輸入的歌。回傳取消函式。 */
export function wait() {
  const q = lib.q.trim();
  if (!online.shown || im.searched === q) return;
  const id = setTimeout(() => void seek(q), PAUSE);
  return () => clearTimeout(id);
}
/** 把結果接到清單後面；換了字就先收起來。 */
export function place() {
  const list =
    online.shown && im.searched === lib.q.trim()
      ? (online.link ? im.hits : fresh(im.hits, lib.items)).map(asSong)
      : [];
  untrack(() => lib.setWeb(list));
}
/** 跟著選歌頁的搜尋框。回傳停止函式。 */
export function follow() {
  const stop = $effect.root(() => {
      $effect(wait);
      $effect(place);
    }),
    off = session.me ? im.use() : undefined;
  return () => {
    stop();
    off?.();
    lib.setWeb([]);
  };
}
