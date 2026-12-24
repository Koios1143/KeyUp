import type { Song } from '@/lib/api';
import { prefs } from '@/lib/state/prefs.svelte';

const REPEAT_MS = 600;
type Ask = { song: Pick<Song, 'id' | 'title'> & Partial<Song>; next: boolean; key: number | null; run: () => void };
/** 點歌前確認，避免誤點。關閉時直接點。 */
class AskAdd {
  now = $state.raw<Ask | null>(null);
  /** 直接點歌時，連按或按住按鍵只算一次。 */
  private last = { id: '', at: -Infinity };
  want(song: Ask['song'], opts: { next?: boolean; key?: number | null }, run: () => void) {
    if (prefs.ui.confirm_add) this.now = { song, next: !!opts.next, key: opts.key ?? null, run }; else { const at = performance.now(), again = this.last.id === song.id && at - this.last.at < REPEAT_MS; this.last = { id: song.id, at }; if (!again) run(); }
  }
  /** `always` 為 true 時，以後不再詢問。 */
  yes(always: boolean) { const a = this.now; if (!a) return; this.now = null; if (always) { prefs.ui.confirm_add = false; prefs.save(); } a.run(); }
  no() { this.now = null; }
}
export const askAdd = new AskAdd();
