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
import { listFacts, servers, siteName } from '../import/servers.svelte';
import { enqueue, imports as im, isLive } from '../import/store.svelte';
import { lib } from './library.svelte';
import { pick } from './pick.svelte';

/** How long typing must stop before searching online. Library results do not wait for this. */
export const PAUSE = 700;
const known = new Map<string, SearchHit>(),
  PRE = 'web:';
/**
 * Songs from the web also go into the list shaped as a `Song`, so selection, scrolling and
 * background need no special handling. It is not in the library and cannot be used with the song
 * API.
 */
export function asSong(h: SearchHit): Song {
  const id = PRE + h.url;
  known.set(id, h);
  return {
    id,
    title: h.title,
    artist: h.uploader || listFacts(h).join(t('common.sep.comma')),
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
/** Whether this row is a song from the web; null for library songs. */
export const hitOf = (s: Pick<Song, 'id'> | null | undefined): SearchHit | null =>
  s?.id.startsWith(PRE) ? (known.get(s.id) ?? null) : null;
/** Nobody can import longer videos, so they are not listed. */
const LONGEST = 30 * 60_000 + 2000;
/** Songs already listed above are not listed again. */
export const fresh = (hits: SearchHit[], items: Song[]) => {
  const has = new Set(items.map((s) => s.id));
  return hits.filter(
    (h) => h.list || ((h.duration_ms ?? 0) <= LONGEST && (!h.song_id || !has.has(h.song_id))),
  );
};
/**
 * The pasted text is a link: a single video is listed directly; a playlist or several links are
 * checked first.
 */
export const linkOf = (q: string): { list: string[] } | { one: string } | null => {
  const u = urls(q);
  return !u.length ? null : u.length > 1 || listKind(u[0]) === 'list' ? { list: u } : { one: u[0] };
};
/**
 * Text worth searching online: URLs are handled their own way, and results for a single letter are
 * useless.
 */
export const worth = (q: string) =>
  /^https?:\/\//.test(q) ? false : [...q].length > 1 || /[^\x00-\x7f]/.test(q);

export const online = {
  /** Whether songs can be searched online here. */
  get on() {
    return session.info?.features.online_import !== false && canImport();
  },
  /**
   * When filtering by favorites or language, or with multiple songs selected, only the library is
   * shown.
   */
  get shown() {
    return (
      online.on &&
      !lib.picking &&
      lib.filter === 'all' &&
      !lib.lang &&
      (worth(lib.q.trim()) || !!linkOf(lib.q))
    );
  },
  /** The input is a link. */
  get link() {
    return online.shown && !!linkOf(lib.q);
  },
  /** Still typing or searching. */
  get waiting() {
    const q = lib.q.trim();
    return online.shown && (im.searched !== q || im.pending.length > 0) && !online.failed;
  },
  /** Why the link cannot be read; an empty string otherwise. */
  get linkWhy() {
    return online.link && im.searched === lib.q.trim() && !im.pending.length ? im.linkWhy : '';
  },
  /** What is being done while waiting. */
  get doing() {
    return t(
      online.link
        ? 'order.list.reading_link'
        : servers.list.length
          ? 'songs.web.searching_all'
          : 'songs.web.searching',
    );
  },
  /**
   * Names of sites that cannot be searched: a tool is missing or the site is unreachable. An empty
   * string when all are fine.
   */
  get failed() {
    return online.shown && im.searched === lib.q.trim() && !im.pending.length
      ? Object.keys(im.errors).map(siteName).join(t('common.sep.and'))
      : '';
  },
  job: (h: SearchHit): ImportJob | null => {
    const j = im.jobOf(h.url);
    return j && isLive(j) ? j : null;
  },
  /** Position of this song in the queue. */
  spot: (h: SearchHit): Spot | null => spotIn(room.room, (q) => isHit(q, h, im.jobOf(h.url))),
  /** The job preparing this queue item; it can still be found after a reload. */
  jobFor: (s: Spot | null): ImportJob | undefined =>
    s ? im.jobs.find((j) => isFor(s.item, j)) : undefined,
  again() {
    void seek(lib.q.trim());
  },
  /**
   * Being sent, or this song is being added to the library. A song requested and then canceled is
   * still prepared for a while, but can be requested again right away.
   */
  busy: (h: SearchHit) =>
    asking.has(h.url) ||
    (!online.spot(h) && ((j) => !!j && (!j.for_room || ordered.waitsFor(j)))(online.job(h))),
  why: (h: SearchHit): string | null => (h.list ? null : tooLong(h.duration_ms)),
  /** Requesting an album or playlist means choosing songs from it. */
  verb: (h: SearchHit) => t(h.list ? 'import.choose' : 'songs.add'),
  /**
   * Choose this song: add it to the queue immediately and prepare it in the background. For one
   * already requested, open its panel.
   */
  async play(h: SearchHit) {
    if (h.list) return pick.open([h.url]);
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
/** After typing stops, search online for the current input. Returns a cancel function. */
export function wait() {
  const q = lib.q.trim();
  if (!online.shown || im.searched === q) return;
  const id = setTimeout(() => void seek(q), PAUSE);
  return () => clearTimeout(id);
}
/** Append the results after the list; hide them first when the query changes. */
export function place() {
  const list =
    online.shown && im.searched === lib.q.trim()
      ? (online.link ? im.hits : fresh(im.hits, lib.items)).map(asSong)
      : [];
  untrack(() => lib.setWeb(list));
}
/** Follow the search box of the song selection page. Returns a stop function. */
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
