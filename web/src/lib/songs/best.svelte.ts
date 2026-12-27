import { api, type Performance } from '@/lib/api';
import { session } from '@/lib/state/session.svelte';

/** 自己每首歌的最佳成績，歌曲列的評級都從這裡來。 */
class Mine {
  best = $state.raw(new Map<string, Performance>());
  /** 唱過幾次；紀錄太多時只看得到最近的，次數是下限。 */ sung = $state.raw(
    new Map<string, number>(),
  );
  capped = $state(false);
  /** 每首歌上次唱的 Key。 */ key = $state.raw(new Map<string, number>());
  private who = '';
  private at = 0;
  rank(id: string) {
    return this.best.get(id)?.score?.rank;
  }
  async load() {
    const id = session.me?.profile.id ?? '';
    this.at = Date.now();
    if (!id) {
      this.best = new Map();
      this.sung = new Map();
      this.key = new Map();
      this.who = '';
      return;
    }
    const list = await api.performances(id).catch(() => null);
    if (!list) {
      this.at = 0;
      if (this.who !== id) {
        this.best = new Map();
        this.sung = new Map();
        this.key = new Map();
      }
      return;
    }
    const m = new Map<string, Performance>(),
      n = new Map<string, number>(),
      k = new Map<string, Performance>();
    for (const p of list) {
      n.set(p.song_id, (n.get(p.song_id) ?? 0) + 1);
      if (p.sung_at > (k.get(p.song_id)?.sung_at ?? 0)) k.set(p.song_id, p);
      const b = m.get(p.song_id);
      if (p.score && (!b || p.score.total > (b.score?.total ?? 0))) m.set(p.song_id, p);
    }
    this.who = id;
    this.best = m;
    this.sung = n;
    this.key = new Map([...k].map(([id, p]) => [id, p.key]));
    this.capped = list.length >= 200;
  }
  /** 其他頁面用：換人或超過一分鐘才重新讀取。 */
  want() {
    if ((session.me?.profile.id ?? '') !== this.who || Date.now() - this.at > 60_000)
      void this.load();
  }
}
export const mine = new Mine();
