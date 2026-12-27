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
/** 等位置出現最多多久。 */
const WAIT_MS = 10_000;

/** 點歌之後從底部出現的面板：排在第幾首、要不要留在曲庫、取消。清單仍然看得到，也能繼續點下一首。 */
class Ordered {
  private id = $state<string | null>(null);
  private job = $state.raw<ImportJob | null>(null);
  private until = 0;
  /** 每次重新打開都會換，讓倒數重新開始。 */
  turn = $state(0);
  /** 使用者從清單上打開的，不是剛點的 */ asked = $state(false);
  /** 上次選的「唱完留在曲庫」，下一首沿用。 */
  private keeps = $state(load());
  item = $derived.by((): QueueItem | null => {
    const { id, job } = this;
    return room.queue.find((q) => (id ? q.id === id : !!job && isFor(q, job))) ?? null;
  });
  /** 找到位置後只認那一項，歌準備好、換上真的歌之後仍然是它。 */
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
  /** 剛送出，位置還沒出現 */ waitsFor(job: Pick<ImportJob, 'id'>) {
    return this.waiting && this.job?.id === job.id;
  }
  show(item: Pick<QueueItem, 'id'>, asked = false) {
    this.job = null;
    this.id = item.id;
    this.asked = asked;
    this.turn++;
  }
  /** 網路上的歌：送出後位置隨後才會出現。 */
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
  /** 點歌時要不要留在曲庫。不能匯入的人點的歌唱完都會刪除。 */
  get keep() {
    return canKeep() && this.keeps;
  }
  setKeep(item: QueueItem, on: boolean) {
    this.keeps = on;
    try {
      localStorage.setItem(KEY, on ? '1' : '0');
    } catch {
      /* 私密瀏覽 */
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
/** 舞台上只用提示，不擋住畫面。 */
room.onqueued = (item) => {
  if (location.pathname.startsWith('/stage')) return false;
  ordered.show(item);
  return true;
};
