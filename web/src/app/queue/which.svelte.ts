import { api, type ImportJob } from '@/lib/api';
import { socket } from '@/lib/state/socket';
import { isLive } from '@/pages/import/progress';

const KEY = 'kara_asked_songs';
const read = (): string[] => {
  try {
    return JSON.parse(sessionStorage.getItem(KEY) ?? '[]') as string[];
  } catch {
    return [];
  }
};
/**
 * Confirm which song it is after a request. Only asked on the device that sent the request,
 * appearing while the song is still downloading; processing continues without an answer.
 * Not asked when many songs are added at once, because popping up one by one would get in the way.
 */
class WhichSong {
  now = $state.raw<ImportJob | null>(null);
  /**
   * Once choosing or typing has started, do not close the screen even if the song finishes
   * processing.
   */
  held = false;
  private mine = new Set(read());
  private seen = new Map<string, ImportJob>();
  private save() {
    try {
      sessionStorage.setItem(KEY, JSON.stringify([...this.mine].slice(-30)));
    } catch {
      /* Ignore */
    }
  }
  expect(j: ImportJob) {
    this.mine.add(j.id);
    this.save();
    this.take(j);
  }
  /** The title is settled: it was already in the library, or processing has finished. */
  take(j: ImportJob) {
    if (!this.mine.has(j.id)) return;
    if (j.asks_name) this.seen.set(j.id, j);
    else this.seen.delete(j.id);
    if (!isLive(j)) {
      this.mine.delete(j.id);
      this.save();
    }
    if (this.now?.id === j.id) {
      if (j.asks_name) this.now = j;
      else if (!this.held) this.now = null;
    }
    this.next();
  }
  private next() {
    if (!this.now) {
      this.held = false;
      this.now = [...this.seen.values()].sort((a, b) => a.created_at - b.created_at)[0] ?? null;
    }
  }
  private close(id: string) {
    this.seen.delete(id);
    this.mine.delete(id);
    this.save();
    this.now = null;
    this.next();
  }
  /** Later. The title stays as read for now and can still be changed on the import page. */
  later() {
    const j = this.now;
    if (!j) return;
    this.close(j.id);
    api.nameImport(j.id, { dismiss: true }).catch(() => {});
  }
  async answer(title: string, artist: string) {
    const j = this.now;
    if (!j) return;
    await api.nameImport(j.id, { title, artist });
    this.close(j.id);
  }
  /** Questions sent during a reload or disconnect. */
  sync() {
    if (this.mine.size)
      api
        .imports()
        .then((l) => l.forEach((j) => this.take(j)))
        .catch(() => {});
  }
  watch() {
    this.sync();
    const a = socket.on('job', (m) => this.take(m.job)),
      back = () => {
        if (!document.hidden) this.sync();
      };
    document.addEventListener('visibilitychange', back);
    return () => {
      a();
      document.removeEventListener('visibilitychange', back);
    };
  }
}
export const which = new WhichSong();
