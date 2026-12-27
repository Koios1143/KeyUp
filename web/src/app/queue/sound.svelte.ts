import { tick } from 'svelte';
import { api, ApiFail, type Song } from '@/lib/api';
import { errorText } from '@/lib/api/error';
import { t } from '@/lib/i18n';
import { isOnline } from '@/lib/rtc/topology';
import { room } from '@/lib/state/room.svelte';
import { session, single } from '@/lib/state/session.svelte';
import { socket } from '@/lib/state/socket';
import { soundElsewhere } from '@/lib/state/where.svelte';

/**
 * The song to sing. It must be resumed after signing in, so only storable data goes in. `to` is the
 * page to open once ready, the stage by default.
 */
export type Want = {
  song?: Pick<Song, 'id' | 'title'> & { away?: boolean };
  key?: number | null;
  playlist?: { id: string; shuffle: boolean };
  to?: string;
};
type Ask = { want: Want; /** What to do after choosing the host */ host: () => void };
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
    /* Private browsing */
  }
};
const CANCELLED = Symbol('cancelled'),
  SLOW = Symbol('slow');

/**
 * When the host plays through its own speakers, someone connecting from elsewhere cannot hear it.
 * On the first request, ask where the sound should come out;
 * choosing "this device" opens an online room, adds the song there and plays it on this device.
 * Phones on the same network are just remotes and are not asked.
 */
class Listen {
  /** The question on screen; null when not asking. */
  now = $state.raw<Ask | null>(null);
  busy = $state(false);
  error = $state<string | null>(null);
  /**
   * The stage is moving to a new room: put it away first and reopen it with the new identity once
   * moved.
   */
  moving = $state(false);
  /** Change pages, wired up by WhereSound. */
  go: (to: string) => void = () => {};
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
  /** Not chosen yet. */
  get unasked() {
    return this.applies && !this.choice;
  }
  /** Why playback on this device is not possible. */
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
  /**
   * Leaving an online room on purpose means playback on this device is no longer necessarily
   * wanted, so ask again next time.
   */
  forget() {
    this.keep(null);
  }
  /** Call before requesting a song. Runs `host` when the sound stays on the host. */
  gate(want: Want, host: () => void) {
    if (!this.applies || this.choice === 'host') host();
    else if (this.choice) void this.here(want, host);
    else this.ask(want, host);
  }
  private ask(want: Want, host: () => void) {
    this.error = null;
    this.now = { want, host };
  }
  /** Choose the host's speakers. */
  there() {
    const a = this.now;
    if (!a || this.busy) return;
    this.keep('host');
    this.now = null;
    a.host();
  }
  /** Close the question. If preparing, return to the previous room. */
  close() {
    this.run++;
    this.now = null;
  }
  /** Return to this page after signing in and finish. */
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
    if (this.why === 'sign_in') return; // Came back without signing in
    try {
      const w = JSON.parse(x) as Want;
      void this.here(w, () => this.send(w));
    } catch {
      /* Ignore */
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
  /**
   * Play on this device: open an online room, add the song and enter the stage. On failure, stay in
   * the previous room and explain.
   */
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
  /** If the room this tab opened still exists, reuse it, so rooms do not keep piling up. */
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
