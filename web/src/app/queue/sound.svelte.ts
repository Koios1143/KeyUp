import { tick } from 'svelte';
import { api, ApiFail, type Song } from '@/lib/api';
import { errorText } from '@/lib/api/error';
import { t } from '@/lib/i18n';
import { isOnline } from '@/lib/rtc/topology';
import { room } from '@/lib/state/room.svelte';
import { session, single } from '@/lib/state/session.svelte';
import { socket } from '@/lib/state/socket';
import { soundElsewhere } from '@/lib/state/where.svelte';

/** 要唱的歌。登入後要接著做，所以只放能存起來的資料。`to` 是準備好之後要開的頁面，預設為舞台。 */
export type Want = {
  song?: Pick<Song, 'id' | 'title'> & { away?: boolean };
  key?: number | null;
  playlist?: { id: string; shuffle: boolean };
  to?: string;
};
type Ask = { want: Want; /** 選了主機之後要做的事 */ host: () => void };
const CHOICE = 'kara_sound',
  ROOM = 'kara_sound_room',
  RESUME = 'kara_sound_resume',
  WAIT_MS = 10_000;
const get = (k: string) => {
  try {
    return sessionStorage.getItem(k);
  } catch {
    return null;
  }
};
const put = (k: string, v: string | null) => {
  try {
    if (v === null) sessionStorage.removeItem(k);
    else sessionStorage.setItem(k, v);
  } catch {
    /* 私密瀏覽 */
  }
};
const CANCELLED = Symbol('cancelled'),
  SLOW = Symbol('slow');

/**
 * 主機用自己的喇叭播放時，從別處連進來的人聽不到。第一次點歌時問聲音要從哪裡出來；
 * 選「這台裝置」就開一間線上房間，把歌點到那裡，由這台裝置播放。同一個網路裡的手機只是遙控，不問。
 */
class Listen {
  /** 畫面上的詢問；null 為沒有在問。 */
  now = $state.raw<Ask | null>(null);
  busy = $state(false);
  error = $state<string | null>(null);
  /** 舞台正要換到新的房間，先收起來，換好再用新的身分開啟。 */
  moving = $state(false);
  /** 換頁，由 WhereSound 接上。 */ go: (to: string) => void = () => {};
  private choice = $state(get(CHOICE));
  private run = 0;
  private get applies() {
    return (
      !single() &&
      (!!room.room || room.refused === 'left') &&
      soundElsewhere() &&
      (innerWidth >= 760 || !!session.info?.outside)
    );
  }
  /** 還沒選過。 */
  get unasked() {
    return this.applies && !this.choice;
  }
  /** 不能在這台裝置播放的原因。 */
  get why(): 'off' | 'pending' | 'sign_in' | null {
    return session.info?.features.online_rooms === false
      ? 'off'
      : session.isPending
        ? 'pending'
        : !session.me || session.isGuest
          ? 'sign_in'
          : null;
  }
  private keep(v: string | null) {
    this.choice = v;
    put(CHOICE, v);
  }
  /** 主動離開線上房間，就是不一定要在這台裝置播放了，下次再問。 */
  forget() {
    this.keep(null);
  }
  /** 點歌前呼叫。聲音留在主機時執行 `host`。 */
  gate(want: Want, host: () => void) {
    if (!this.applies || this.choice === 'host') host();
    else if (this.choice) void this.here(want, host);
    else this.ask(want, host);
  }
  private ask(want: Want, host: () => void) {
    this.error = null;
    this.now = { want, host };
  }
  /** 選擇主機的喇叭。 */
  there() {
    const a = this.now;
    if (!a || this.busy) return;
    this.keep('host');
    this.now = null;
    a.host();
  }
  /** 關掉詢問。正在準備時會回到原本的房間。 */
  close() {
    this.run++;
    this.now = null;
  }
  /** 登入後回到這一頁，接著做完。 */
  signIn() {
    const a = this.now;
    if (!a) return;
    put(RESUME, JSON.stringify(a.want));
    this.now = null;
    this.go(`/login?next=${encodeURIComponent(location.pathname + location.search)}`);
  }
  resume() {
    const x = get(RESUME);
    if (!x) return;
    put(RESUME, null);
    if (this.why === 'sign_in') return; // 沒有登入就回來了
    try {
      const w = JSON.parse(x) as Want;
      void this.here(w, () => this.send(w));
    } catch {
      /* 略 */
    }
  }
  private send(w: Want) {
    if (w.song) room.enqueue(w.song, { key: w.key });
    else if (w.playlist)
      room.send({
        type: 'enqueue_playlist',
        playlist_id: w.playlist.id,
        shuffle: w.playlist.shuffle,
      });
  }
  /** 在這台裝置播放：開線上房間、點歌、進舞台。失敗時留在原本的房間並說明。 */
  async here(want: Want, host: () => void = () => {}) {
    if (this.busy) return;
    this.ask(want, host);
    if (this.why) return;
    const run = ++this.run,
      back = { code: socket.hello.room, name: socket.hello.name };
    let entered = false;
    this.busy = true;
    try {
      const code = await this.open();
      if (run !== this.run) throw CANCELLED;
      if (location.pathname === '/stage') {
        this.moving = true;
        await tick();
      }
      entered = true;
      room.enter(code, { kind: 'remote' });
      await this.joined(code, run);
      this.keep('here');
      this.send(want);
      this.now = null;
      this.go(want.to ?? '/stage');
    } catch (e) {
      if (entered) room.enter(back.code, { name: back.name, kind: 'remote' });
      if (e !== CANCELLED) {
        this.error = e === SLOW ? t('room.sound.slow') : errorText(e);
        if (e instanceof ApiFail && e.code === 'feature_disabled') void session.reload();
      }
    } finally {
      this.busy = false;
      this.moving = false;
    }
  }
  /** 這個分頁開過的房間還在就用同一間，不會越開越多。 */
  private async open() {
    const old = get(ROOM);
    if (old) {
      try {
        if (isOnline(await api.room(old))) return old;
      } catch (e) {
        if (!(e instanceof ApiFail && e.code === 'not_found')) throw e;
      }
    }
    const { code } = await api.createRoom(
      t('room.create_default', { name: session.me!.profile.name }),
      'turns',
    );
    put(ROOM, code);
    return code;
  }
  private async joined(code: string, run: number) {
    const end = performance.now() + WAIT_MS;
    for (;;) {
      if (run !== this.run) throw CANCELLED;
      if (room.refused)
        throw new ApiFail({ code: room.refused as 'internal', message: '', retryable: true });
      const r = room.room;
      if (r) {
        if (isOnline(r) && r.code === code) return;
        throw SLOW;
      }
      if (performance.now() > end) throw SLOW;
      await new Promise((f) => setTimeout(f, 50));
    }
  }
}
export const listen = new Listen();
