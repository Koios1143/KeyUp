import type { Relay, SingerSlot, Song } from '@/lib/api';
import { prefs } from '@/lib/state/prefs.svelte';
import { toast } from '@/lib/state/toast.svelte';
import { tooLong } from '@/pages/import/allowed';
import { listen } from './sound.svelte';

/** 點歌時的選擇。`singers` 只在選了自己以外的人，或一次選了好幾個人時才有；沒有時由伺服器照點歌的人安排。 */
export type Who = {
  singers?: SingerSlot[];
  relay?: Relay | null;
  /** 在確認時改過 Key 才有。 */ key?: number;
};
const REPEAT_MS = 600;
type Ask = {
  song: Pick<Song, 'id' | 'title'> & Partial<Song>;
  next: boolean;
  key: number | null;
  run: (who?: Who) => void;
};
/** 點歌前確認，避免誤點。關閉時直接點。 */
class AskAdd {
  now = $state.raw<Ask | null>(null);
  /** 直接點歌時，連按或按住按鍵只算一次。 */
  private last = { id: '', at: -Infinity };
  want(song: Ask['song'], opts: { next?: boolean; key?: number | null }, run: Ask['run']) {
    // 太長的歌伺服器不會收，先說原因，不必選完人才知道
    const long = tooLong(song.duration_ms);
    if (long) {
      toast(long, 'bad');
      return;
    }
    // 聲音不在這台裝置：先問要從哪裡出來，留在主機的才接著確認與選人
    const want = { song: { id: song.id, title: song.title, away: song.away }, key: opts.key };
    if (listen.unasked) {
      listen.gate(want, () => this.want(song, opts, run));
      return;
    }
    const add: Ask['run'] = (who) =>
      listen.gate({ ...want, key: who?.key ?? want.key }, () => run(who));
    if (prefs.ui.confirm_first)
      this.now = { song, next: !!opts.next, key: opts.key ?? null, run: add };
    else {
      const at = performance.now(),
        again = this.last.id === song.id && at - this.last.at < REPEAT_MS;
      this.last = { id: song.id, at };
      if (!again) add();
    }
  }
  /** `always` 為 true 時，以後不再詢問。 */
  yes(always: boolean, who?: Who) {
    const a = this.now;
    if (!a) return;
    this.now = null;
    if (always) {
      prefs.ui.confirm_first = false;
      prefs.save();
    }
    a.run(who);
  }
  no() {
    this.now = null;
  }
}
export const askAdd = new AskAdd();
