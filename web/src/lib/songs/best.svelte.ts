import { api, type Performance } from '@/lib/api';
import { session } from '@/lib/state/session.svelte';

/** 自己每首歌的最佳成績，歌曲列的評級都從這裡來。 */
class Mine {
  best = $state.raw(new Map<string, Performance>()); /** 唱過幾次；紀錄太多時只看得到最近的，次數是下限。 */ sung = $state.raw(new Map<string, number>()); capped = $state(false);
  private who = ''; private at = 0;
  rank(id: string) { return this.best.get(id)?.score?.rank; }
  async load() {
    const id = session.me?.profile.id ?? ''; this.at = Date.now(); if (!id) { this.best = new Map(); this.sung = new Map(); this.who = ''; return; }
    const list = await api.performances(id).catch(() => null); if (!list) { this.at = 0; if (this.who !== id) { this.best = new Map(); this.sung = new Map(); } return; }
    const m = new Map<string, Performance>(), n = new Map<string, number>(); for (const p of list) { n.set(p.song_id, (n.get(p.song_id) ?? 0) + 1); const b = m.get(p.song_id); if (p.score && (!b || p.score.total > (b.score?.total ?? 0))) m.set(p.song_id, p); }
    this.who = id; this.best = m; this.sung = n; this.capped = list.length >= 200;
  }
  /** 其他頁面用：換人或超過一分鐘才重新讀取。 */
  want() { if ((session.me?.profile.id ?? '') !== this.who || Date.now() - this.at > 60_000) void this.load(); }
}
export const mine = new Mine();
