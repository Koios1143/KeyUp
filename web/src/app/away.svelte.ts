import { api, ApiFail, type Room } from '@/lib/api';
import { errorText } from '@/lib/api/error';
import { t } from '@/lib/i18n';
import { isOnline } from '@/lib/rtc/topology';
import { room } from '@/lib/state/room.svelte';
import { single } from '@/lib/state/session.svelte';
import { toast } from '@/lib/state/toast.svelte';
import { socket } from '@/lib/state/socket';
import { onHost, quiet } from '@/lib/state/where.svelte';
import { listen } from './queue/sound.svelte';

/** The server normally sends notices; this is a safeguard for missed ones. */
const EVERY_MS = 10_000;
/**
 * While you are in an online room, the host's room may still be playing. The player bar only has
 * your own room's song, so check separately and allow pausing without switching rooms.
 */
class Away {
  private seen = $state.raw<Room | null>(null);
  busy = $state(false);
  private readonly online = $derived(isOnline(room.room));
  /**
   * The song playing in the host's room; null when you are in that room yourself or nothing is
   * playing.
   */
  readonly playing = $derived(
    this.online && this.seen?.phase === 'singing' && this.seen.transport.playing
      ? this.seen.current
      : null,
  );
  /** A stage opened on the host is playing an online room's song. */
  private readonly here = $derived(
    onHost && this.online && room.room?.phase === 'singing' && !!room.transport?.playing,
  );
  private async look() {
    try {
      const r = await api.room('local');
      this.seen = this.online ? r : null;
      quiet.behind = !!this.playing;
    } catch (e) {
      this.seen = null;
      quiet.behind = false;
      if (e instanceof ApiFail && !e.retryable) return false;
    }
    return true;
  }
  /** Stop asking when not permitted to see the host's room. `path` is the current page. */
  watch(path: () => string) {
    // Turning on single-room mode closes all other rooms, so go straight back to the host's room.
    if (single() && room.refused === 'room_closed') {
      this.back();
      return;
    }
    if (!this.online) {
      this.seen = null;
      quiet.behind = false;
      return;
    }
    let id: ReturnType<typeof setTimeout> | undefined,
      off = false;
    const stage = path() === '/stage' && this.here;
    const run = async () => {
      if (!document.hidden || stage) {
        const ok = await this.look();
        if (off || !ok) return;
        if (stage && this.playing) {
          await this.pause();
          toast(t('room.away_room.paused'));
        }
      }
      if (!off) id = setTimeout(run, EVERY_MS);
    };
    const heard = socket.on('host_playing', (m) => {
      quiet.behind = m.playing;
      clearTimeout(id);
      void run();
    });
    void run();
    return () => {
      off = true;
      clearTimeout(id);
      heard();
    };
  }
  async pause() {
    if (this.busy) return;
    this.busy = true;
    try {
      await api.pauseRoom('local');
      this.seen = null;
      quiet.behind = false;
      /* No notice arrives if someone presses play again right away */
      setTimeout(() => {
        if (this.online) void this.look();
      }, 1000);
    } catch (e) {
      toast(errorText(e), 'bad');
    } finally {
      this.busy = false;
    }
  }
  /** Leave the online room and return to the host's room. */
  back() {
    listen.forget();
    room.enter(null, { kind: 'remote' });
  }
}
export const away = new Away();
