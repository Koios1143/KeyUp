import { api, type Performance } from '@/lib/api';
import { session } from '@/lib/state/session.svelte';

/** Your best result for every song; all ranks on song rows come from here. */
class Mine {
  best = $state.raw(new Map<string, Performance>());
  /**
   * Times sung; with very many records only the latest are visible, so the count is a lower bound.
   */
  sung = $state.raw(new Map<string, number>());
  capped = $state(false);
  /** Key used the last time each song was sung. */
  key = $state.raw(new Map<string, number>());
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
  /** For other pages: reload only when the user changes or after more than a minute. */
  want() {
    if ((session.me?.profile.id ?? '') !== this.who || Date.now() - this.at > 60_000)
      void this.load();
  }
}
export const mine = new Mine();
