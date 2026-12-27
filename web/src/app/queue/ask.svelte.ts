import type { Relay, SingerSlot, Song } from '@/lib/api';
import { prefs } from '@/lib/state/prefs.svelte';
import { toast } from '@/lib/state/toast.svelte';
import { tooLong } from '@/pages/import/allowed';
import { listen } from './sound.svelte';

/**
 * The choices made at request time. `singers` is present only when someone other than yourself, or
 * several people at once, were picked; otherwise the server arranges by who requested.
 */
export type Who = {
  singers?: SingerSlot[];
  relay?: Relay | null;
  /** Present only when the key was changed at confirmation. */
  key?: number;
};
const REPEAT_MS = 600;
type Ask = {
  song: Pick<Song, 'id' | 'title'> & Partial<Song>;
  next: boolean;
  key: number | null;
  run: (who?: Who) => void;
};
/** Confirm before requesting a song, to avoid mistaps. When off, request directly. */
class AskAdd {
  now = $state.raw<Ask | null>(null);
  /** When requesting directly, repeated presses or a held key count once. */
  private last = { id: '', at: -Infinity };
  want(song: Ask['song'], opts: { next?: boolean; key?: number | null }, run: Ask['run']) {
    // The server rejects songs that are too long; say why first, so it is not discovered only after
    // picking people
    const long = tooLong(song.duration_ms);
    if (long) {
      toast(long, 'bad');
      return;
    }
    // Audio is not on this device: first ask where it should come out, and continue to confirmation
    // and picking people only if it stays on the host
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
  /** With `always` true, do not ask again. */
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
