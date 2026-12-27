import { queue } from '@/app/queue/state.svelte';
import { spotIn, isHit } from '@/app/queue/spots';
import { api, type SearchHit } from '@/lib/api';
import { errorText } from '@/lib/api/error';
import { t } from '@/lib/i18n';
import { room } from '@/lib/state/room.svelte';
import { session } from '@/lib/state/session.svelte';
import { toast } from '@/lib/state/toast.svelte';
import { ordered } from '@/app/queue/ordered.svelte';
import { tooLong } from '../import/allowed';
import { imports as im } from '../import/store.svelte';

/** A pasted playlist or several links: check songs first, then add them to the queue. */
class Pick {
  shown = $state(false);
  phase = $state<'reading' | 'ready' | 'sending'>('ready');
  hits = $state.raw<SearchHit[]>([]);
  why = $state('');
  picked = $state.raw<Set<string>>(new Set());
  private abort?: AbortController;
  private urls: string[] = [];
  /** The per-batch limit set by the owner; null is unlimited. */
  get atOnce() {
    return session.isOwner ? null : (room.room?.party?.max_list_songs ?? null);
  }
  /**
   * How many can be selected this time: the smaller of the per-batch limit and the number of
   * requests still allowed.
   */
  get max() {
    const l = [this.atOnce, queue.left].filter((n) => n !== null);
    return l.length ? Math.min(...l) : null;
  }
  get full() {
    return this.max !== null && this.picked.size >= this.max;
  }
  async open(urls: string[]) {
    this.abort?.abort();
    const a = (this.abort = new AbortController());
    this.urls = urls;
    this.shown = true;
    this.phase = 'reading';
    this.hits = [];
    this.why = '';
    this.picked = new Set();
    try {
      const r = await api.resolveLinks(urls.join('\n'), a.signal);
      if (a.signal.aborted) return;
      this.hits = [...new Map(r.map((h) => [h.url, h])).values()];
      if (!r.length) this.why = t('order.list.none');
    } catch (e) {
      if (a.signal.aborted) return;
      im.lack(e, 'pick', () => (this.shown && !a.signal.aborted ? this.open(urls) : undefined));
      this.why = errorText(e);
    }
    this.phase = 'ready';
  }
  again() {
    return this.open(this.urls);
  }
  close() {
    this.abort?.abort();
    this.shown = false;
  }
  /** Why it cannot be selected. Songs already queued are not added again. */
  off(h: SearchHit): string | null {
    return (
      tooLong(h.duration_ms) ?? (spotIn(room.room, (q) => isHit(q, h)) ? t('order.list.dup') : null)
    );
  }
  toggle(h: SearchHit) {
    const s = new Set(this.picked);
    if (!s.delete(h.url)) {
      if (this.full || this.off(h)) return;
      s.add(h.url);
    }
    this.picked = s;
  }
  /**
   * Add in list order. Songs already in the library are requested directly; the rest are sent in
   * batches and prepared in the background.
   */
  async send() {
    const list = this.hits.filter((h) => this.picked.has(h.url));
    if (!list.length || this.phase === 'sending') return;
    this.phase = 'sending';
    this.why = '';
    if (room.refused === 'left') room.comeBack();
    const runs: SearchHit[][] = [];
    for (const h of list) {
      const last = runs.at(-1);
      if (last && !last[0].song_id === !h.song_id) last.push(h);
      else runs.push([h]);
    }
    let sent = 0;
    try {
      for (const r of runs) {
        if (r[0].song_id)
          for (const h of r)
            room.send({
              type: 'enqueue',
              song_id: h.song_id!,
              key: null,
              next: false,
              singers: [],
              relay: null,
              record: null,
              reactions: null,
            });
        else
          for (const j of await api.importBatch(
            r.map((h) => ({
              source: { type: 'url' as const, url: h.url },
              enqueue_room: room.room?.id ?? 'local',
              mode: 'full' as const,
              temporary: true,
              duration_ms: h.duration_ms ?? null,
              shown_title: h.title,
              keep: ordered.keep,
            })),
            null,
          ))
            im.put(j);
        sent += r.length;
        const gone = new Set(r.map((h) => h.url));
        this.picked = new Set([...this.picked].filter((u) => !gone.has(u)));
      }
      this.close();
      toast(t('order.list.added', { n: sent }));
    } catch (e) {
      this.why = errorText(e);
      if (sent) toast(t('order.list.added', { n: sent }));
    }
    this.phase = 'ready';
  }
}
export const pick = new Pick();
