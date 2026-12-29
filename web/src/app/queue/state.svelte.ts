import type { ImportJob, QueueItem, Song } from '@/lib/api/types';
import { api } from '@/lib/api';
import { errorText } from '@/lib/api/error';
import { t } from '@/lib/i18n';
import { room } from '@/lib/state/room.svelte';
import { session } from '@/lib/state/session.svelte';
import { socket } from '@/lib/state/socket';
import { toast } from '@/lib/state/toast.svelte';
import { go } from '@/app/router.svelte';
import { countAdded, queueCan, working } from './queue';
import { isFor, leftFor } from './spots';

/** Failed ones are kept too: a song holding a place must explain why and can be retried. */
const kept = (j: ImportJob) => working(j) || j.state === 'failed';

class QueueState {
  /** This device has done something that can be undone. Guests can only undo their own. */
  acted = $state(false);
  can = $derived(queueCan(room.room, room.memberId, room.online));
  /** How many more songs can be requested; null means unlimited. */
  left = $derived.by(() => {
    const r = room.room,
      self = r?.members.find((m) => m.id === room.memberId),
      role = self?.profile?.role;
    return leftFor(
      r,
      session.me?.profile,
      !!r &&
        (r.host === room.memberId || (self?.kind === 'stage' && r.is_local && role !== 'member')),
    );
  });
  /** Import jobs in progress or failed. */
  jobs = $state.raw<ImportJob[]>([]);
  private users = 0;

  playNow(id: string) {
    room.send({ type: 'play_now', item_id: id });
  }
  move(id: string, index: number) {
    this.acted = true;
    room.send({ type: 'move_item', item_id: id, index });
  }
  remove(id: string) {
    this.acted = true;
    room.send({ type: 'dequeue', item_id: id });
  }
  undo() {
    this.acted = false;
    room.send({ type: 'undo_queue' });
  }

  watch() {
    if (!this.users++)
      api
        .imports()
        .then((l) => {
          this.jobs = l.filter(kept);
        })
        .catch(() => {});
    const a = socket.on('job', (m) => {
      const rest = this.jobs.filter((j) => j.id !== m.job.id);
      this.jobs = kept(m.job) ? [...rest, m.job].sort((x, y) => x.created_at - y.created_at) : rest;
    });
    return () => {
      this.users--;
      a();
    };
  }
  /** The job preparing this item. When the same song was reprocessed, use the latest. */
  jobOf(q: QueueItem) {
    return this.jobs.findLast((j) => isFor(q, j));
  }
  /** The song for display. Songs not yet downloaded use the search result's cover first. */
  songOf(q: QueueItem): Song {
    const u = q.job_id && !q.song.cover ? this.jobOf(q)?.thumbnail : null;
    return u && /^(data|https?):/.test(u)
      ? { ...q.song, cover: { path: u, mime: '', bytes: 0, gain_db: 0 } }
      : q.song;
  }
  /** Retry a song that failed to prepare, keeping its place. */
  async retry(j: ImportJob) {
    try {
      const n = await api.retryImport(j.id);
      this.jobs = [...this.jobs.filter((x) => x.id !== j.id && x.id !== n.id), n];
    } catch (e) {
      toast(errorText(e), 'bad');
    }
  }

  /**
   * Save as a playlist; returns the playlist id on success. The server announces completion with
   * playlist_changed.
   */
  save(name: string, history: boolean): Promise<string | null> {
    return new Promise((done) => {
      const end = (id: string | null) => {
          clearTimeout(timer);
          a();
          b();
          done(id);
        },
        timer = setTimeout(() => end(null), 8000),
        me = session.me?.profile.id,
        flat = (x: string) => x.replace(/\s+/g, '');
      // Others may be changing playlists at the same time, so confirm the name and owner before
      // treating it as done.
      const a = socket.on('playlist_changed', (m) => {
          void api
            .playlist(m.playlist_id)
            .then((l) => {
              if (flat(l.name) === flat(name) && l.owner?.id === me) end(l.id);
            })
            .catch(() => {});
        }),
        b = room.onerror(() => end(null));
      room.send({ type: 'save_queue', name, history });
    });
  }
  /**
   * Add several songs at once, then report how many were actually added. `want` is how many should
   * be added.
   */
  addMany(want: number, send: () => void) {
    const before = new Set([room.current, ...room.queue].flatMap((q) => (q ? [q.id] : []))),
      idle = !room.current && !room.queue.length,
      t0 = Date.now();
    let failed = false,
      seen = 0,
      steady = 0;
    const off = room.onerror(() => {
      failed = true;
    });
    send();
    return new Promise<number>((done) => {
      const id = setInterval(() => {
        const n = countAdded(before, room.room);
        steady = n === seen ? steady + 1 : 0;
        seen = n;
        const late = Date.now() - t0 > 6000;
        if (n < want && !late && !(failed && steady > 4) && !(n && steady > 8)) return;
        clearInterval(id);
        off();
        done(n);
        if (!n) {
          if (!failed) toast(t('playlists.queued_none'), 'bad');
          return;
        }
        toast(
          n < want
            ? t('playlists.queued_some', { n, m: want - n })
            : t('playlists.queued_n', { n }),
          'info',
          idle && innerWidth >= 760
            ? { label: t('common.open_stage'), run: () => go('/stage') }
            : undefined,
        );
      }, 120);
    });
  }
}
export const queue = new QueueState();
