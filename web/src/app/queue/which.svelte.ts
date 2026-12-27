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
 * 點歌後確認是哪首歌。只在送出點歌的這台裝置詢問，歌還在下載時就出現；不回答也會照常處理。
 * 一次加入很多首時不問，一首一首跳出來會妨礙使用。
 */
class WhichSong {
  now = $state.raw<ImportJob | null>(null);
  /** 開始選擇或輸入之後，歌先處理完也不關掉畫面。 */
  held = false;
  private mine = new Set(read());
  private seen = new Map<string, ImportJob>();
  private save() {
    try {
      sessionStorage.setItem(KEY, JSON.stringify([...this.mine].slice(-30)));
    } catch {
      /* 略 */
    }
  }
  expect(j: ImportJob) {
    this.mine.add(j.id);
    this.save();
    this.take(j);
  }
  /** 歌名已經確定：曲庫裡原本就有，或已經處理完。 */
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
  /** 之後再說。歌名照目前讀到的，匯入頁仍然可以改。 */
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
  /** 重新整理或斷線期間送出的詢問。 */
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
