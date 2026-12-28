import { t } from '../i18n';
import { rtc } from '../rtc';
import { isOnline } from '../rtc/topology';
import { room } from './room.svelte';
import { session } from './session.svelte';
import { toast } from './toast.svelte';

/**
 * This screen is open on the host itself: the desktop app window or the host's own browser. In demo
 * mode, add ?elsewhere to act as another device.
 */
export const onHost =
  import.meta.env.MODE === 'mock'
    ? !new URLSearchParams(globalThis.location?.search).has('elsewhere')
    : 'karaDesktop' in globalThis ||
      /^(localhost|127(\.\d+){3}|\[::1\]|.*\.localhost)$/.test(globalThis.location?.hostname ?? '');
/**
 * The singing comes out of another computer's (the host's) speakers and this device stays silent.
 * In online rooms everyone plays on their own device.
 */
export const soundElsewhere = () => !onHost && !!session.info?.native_audio && !isOnline(room.room);
/**
 * Name of the host; says only "the host" if it has not been named, or it would sound like it means
 * this program.
 */
export const hostName = () => {
  const n = session.info?.host_name?.trim();
  return n && n !== 'KeyUp' ? n : t('common.host');
};
/**
 * Whether the song selection page should stop previews: the host is playing a song or about to.
 * With sound coming from the host, other devices preview on their own speakers without covering the
 * singing; but an open microphone would pick it up, so stop then.
 */
export const hushPreview = () =>
  !!room.current &&
  (!!room.transport?.playing || room.room?.phase === 'ready') &&
  !(soundElsewhere() && rtc.mic !== 'on');
/**
 * A computer makes only one sound at a time: while the host is playing a song, screens open on the
 * host play no preview, recording or editor audio, and whatever is playing stops.
 * Other devices have their own speakers and are unaffected.
 */
class Quiet {
  private stops = new Set<() => void>();
  private other =
    typeof BroadcastChannel === 'undefined' ? null : new BroadcastChannel('kara-sound');
  /**
   * While this screen is in an online room, whether the host's room is still playing a song.
   * Updated by `away`.
   */
  behind = $state(false);
  readonly on = $derived(
    onHost &&
      (isOnline(room.room)
        ? this.behind
        : !!room.current &&
          room.room?.phase === 'singing' &&
          !!room.transport?.playing &&
          (!!session.info?.native_audio ||
            !!room.room?.members.some((m) => m.connected && m.kind === 'stage'))),
  );
  constructor() {
    if (this.other) this.other.onmessage = () => this.all();
  }
  /**
   * Call before playing. Do not play if it returns false; `stop` is called when the host starts
   * playing a song or something else starts making sound.
   */
  ask(stop: () => void) {
    if (this.on) {
      toast(t('common.host_playing'));
      return false;
    }
    this.take(stop);
    return true;
  }
  take(stop: () => void) {
    for (const f of this.stops)
      if (f !== stop) {
        this.stops.delete(f);
        f();
      }
    this.stops.add(stop);
    this.other?.postMessage(1);
  }
  /** Call after playback finishes or stops. */
  done(stop: () => void) {
    this.stops.delete(stop);
  }
  private all() {
    const l = [...this.stops];
    this.stops.clear();
    for (const f of l) f();
  }
  watch() {
    if (this.on) this.all();
  }
}
export const quiet = new Quiet();
/**
 * Why preview is still unavailable when the user presses play: this is the host that is playing a
 * song, or a microphone is open (it would pick up the preview).
 */
export const noListening = (): 'host' | 'mic' | null =>
  quiet.on ? 'host' : rtc.mic === 'on' ? 'mic' : null;
