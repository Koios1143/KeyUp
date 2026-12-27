import type { ImportJob, QueueItem, Song } from '@/lib/api/types';
import { api } from '@/lib/api';
import { errorText } from '@/lib/api/error';
import { t } from '@/lib/i18n';
import { room } from '@/lib/state/room.svelte';
import { session } from '@/lib/state/session.svelte';
import { socket } from '@/lib/state/socket';
import { toast } from '@/lib/state/toast.svelte';
import { go } from '../router.svelte';
import { countAdded, queueCan, working } from './queue';
import { isFor, leftFor } from './spots';

/** 失敗的也留著：佔著位置的歌要說明原因，也能再試一次。 */
const kept = (j: ImportJob) => working(j) || j.state === 'failed';

class QueueState {
  /** 這個裝置做過可以復原的操作。訪客只能復原自己的。 */
  acted = $state(false);
  can = $derived(queueCan(room.room, room.memberId, room.online));
  /** 還可以點幾首；null 是不受限制。 */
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
  /** 正在處理或失敗的匯入工作。 */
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
  /** 替這一項準備的工作。同一首重新處理過時用最新的。 */
  jobOf(q: QueueItem) {
    return this.jobs.findLast((j) => isFor(q, j));
  }
  /** 顯示用的歌曲。還沒下載的歌先用搜尋結果的封面。 */
  songOf(q: QueueItem): Song {
    const u = q.job_id && !q.song.cover ? this.jobOf(q)?.thumbnail : null;
    return u && /^(data|https?):/.test(u)
      ? { ...q.song, cover: { path: u, mime: '', bytes: 0, gain_db: 0 } }
      : q.song;
  }
  /** 準備失敗的歌再試一次，位置不變。 */
  async retry(j: ImportJob) {
    try {
      const n = await api.retryImport(j.id);
      this.jobs = [...this.jobs.filter((x) => x.id !== j.id && x.id !== n.id), n];
    } catch (e) {
      toast(errorText(e), 'bad');
    }
  }

  /** 存成歌單，成功時回傳歌單 id。伺服器以 playlist_changed 通知完成。 */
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
      // 同時可能有別人在改歌單，確認名稱與擁有者才算完成。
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
  /** 一次加入多首，完成後依實際加入的數量提示。`want` 為應該加入的首數。 */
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
