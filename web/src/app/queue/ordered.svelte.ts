import type { ImportJob, QueueItem } from '@/lib/api/types';
import { room } from '@/lib/state/room.svelte';
import { canKeep } from '@/pages/import/allowed';
import { isFor } from './spots';

const KEY = 'kara_keep';
const load = () => {
  try {
    return localStorage.getItem(KEY) !== '0';
  } catch {
    return true;
  }
};
/** The longest to wait for the place to appear. */
const WAIT_MS = 10_000;

/**
 * The panel that slides up from the bottom after a request: position in the queue, whether to keep
 * in the library, cancel. The list stays visible and more songs can be requested.
 */
class Ordered {
  private id = $state<string | null>(null);
  private job = $state.raw<ImportJob | null>(null);
  private until = 0;
  /** Changes on every reopen, so the countdown restarts. */
  turn = $state(0);
  /** Opened by the user from the list, not just requested */
  asked = $state(false);
  /** The last "keep in library after singing" choice, reused for the next song. */
  private keeps = $state(load());
  item = $derived.by((): QueueItem | null => {
    const { id, job } = this;
    return room.queue.find((q) => (id ? q.id === id : !!job && isFor(q, job))) ?? null;
  });
  /**
   * Once the place is found, track only that item; it remains the same after the song is ready and
   * replaced by the real one.
   */
  settle() {
    const i = this.item;
    if (i && !this.id) {
      this.id = i.id;
      this.job = null;
    } else if (!i && (this.id || performance.now() > this.until)) this.close();
  }
  get waiting() {
    return !!this.job && !this.item;
  }
  /** Just sent; the place has not appeared yet */
  waitsFor(job: Pick<ImportJob, 'id'>) {
    return this.waiting && this.job?.id === job.id;
  }
  show(item: Pick<QueueItem, 'id'>, asked = false) {
    this.job = null;
    this.id = item.id;
    this.asked = asked;
    this.turn++;
  }
  /** A song from the web: its place appears shortly after sending. */
  expect(job: ImportJob) {
    this.id = null;
    this.job = job;
    this.asked = false;
    this.until = performance.now() + WAIT_MS;
    this.turn++;
  }
  close() {
    this.id = null;
    this.job = null;
  }
  /**
   * Whether to keep the song in the library when requesting. Songs requested by someone who cannot
   * import are all deleted after singing.
   */
  get keep() {
    return canKeep() && this.keeps;
  }
  setKeep(item: QueueItem, on: boolean) {
    this.keeps = on;
    try {
      localStorage.setItem(KEY, on ? '1' : '0');
    } catch {
      /* Private browsing */
    }
    room.send({
      type: 'update_item',
      item_id: item.id,
      key: null,
      rate: null,
      scoring: null,
      singers: null,
      keep: on,
    });
  }
}
export const ordered = new Ordered();
/** On the stage, only show a toast without blocking the screen. */
room.onqueued = (item) => {
  if (location.pathname.startsWith('/stage')) return false;
  ordered.show(item);
  return true;
};
