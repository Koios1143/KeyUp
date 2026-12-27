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

/** 平常由伺服器通知，這是漏掉通知時的保險。 */
const EVERY_MS = 10_000;
/** 人在線上房間時，主機的房間可能還在播歌。播放列只有自己房間的歌，所以另外查，讓人不必先換房間也能暫停。 */
class Away {
  private seen = $state.raw<Room | null>(null);
  busy = $state(false);
  private readonly online = $derived(isOnline(room.room));
  /** 主機的房間正在播的歌；自己就在那個房間，或沒有在播時為 null。 */
  readonly playing = $derived(
    this.online && this.seen?.phase === 'singing' && this.seen.transport.playing
      ? this.seen.current
      : null,
  );
  /** 開在主機上的舞台正在播線上房間的歌。 */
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
  /** 沒有權限看主機的房間時就不再問。`path` 是目前的頁面。 */
  watch(path: () => string) {
    // 開啟單房間模式時別的房間都關了，直接回到主機的房間。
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
      /* 馬上又有人按播放時不會有通知 */ setTimeout(() => {
        if (this.online) void this.look();
      }, 1000);
    } catch (e) {
      toast(errorText(e), 'bad');
    } finally {
      this.busy = false;
    }
  }
  /** 離開線上房間，回到主機的房間。 */
  back() {
    listen.forget();
    room.enter(null, { kind: 'remote' });
  }
}
export const away = new Away();
