import { isOnline } from '../rtc/topology';
import { api, ApiFail, setToken, type Auth, type Me, type ServerInfo } from '../api';
import { prefs } from './prefs.svelte';
import { room } from './room.svelte';
import { socket } from './socket';

/**
 * When the host changes settings, each screen waits a random time up to this before reloading, so
 * they do not all hit the server at once.
 */
const SPREAD_MS = 3000;

/** Sign-in state and server info. */
class Session {
  info = $state<ServerInfo | null>(null);
  me = $state<Me | null>(null);
  ready = $state(false);
  failed = $state(false);
  get isOwner() {
    return this.me?.profile.role === 'owner';
  }
  get isGuest() {
    return this.me?.profile.role === 'guest';
  }
  /**
   * The microphone can be used. The host's switch governs only the room on the host; people in
   * online rooms capture on their own devices and are unaffected.
   */
  get microphone() {
    return this.info?.features.microphone !== false || isOnline(room.room);
  }
  /** A phone can be used as the microphone. */
  get phoneMic() {
    return this.microphone && this.info?.features.phone_mic !== false;
  }
  /**
   * A self-registered account still waiting for the owner's approval. Same permissions as a guest,
   * but its data is kept.
   */
  get isPending() {
    return !!this.me?.profile.pending;
  }
  async load() {
    this.failed = false;
    this.watch();
    const n = ++this.asked;
    try {
      this.info = await api.info();
      this.got = n;
    } catch {
      this.failed = true;
      this.ready = true;
      return;
    }
    try {
      this.accept(await api.me());
    } catch (e) {
      if (e instanceof ApiFail && e.status === 401) setToken(null);
    }
    this.ready = true;
  }
  private watching = false;
  private later?: ReturnType<typeof setTimeout>;
  private asked = 0;
  private got = 0;
  /**
   * Server info is reloaded only here: when the host changes settings, or after reconnecting
   * (notices sent while offline are not resent).
   */
  private watch() {
    if (this.watching) return;
    this.watching = true;
    const soon = () => {
      this.later ??= setTimeout(() => void this.reload(), Math.random() * SPREAD_MS);
    };
    socket.on('info_changed', soon);
    socket.on('welcome', soon);
  }
  /**
   * Reload the server info. Keep the current content if it cannot be read, ignore late old
   * responses, and do not update the screen when nothing changed.
   */
  async reload() {
    clearTimeout(this.later);
    this.later = undefined;
    const n = ++this.asked;
    try {
      const x = await api.info();
      if (n < this.got) return;
      this.got = n;
      if (JSON.stringify(x) !== JSON.stringify(this.info)) this.info = x;
    } catch {
      /* Read again after reconnecting */
    }
  }
  /**
   * When switching to another person (including completing first-time setup), the room connection
   * has to change too.
   */
  private accept(me: Me) {
    const before = this.me?.profile.id;
    this.me = me;
    prefs.replace(me.ui);
    if (before !== me.profile.id) room.rejoin();
  }
  /**
   * When switching to another person, end the previous person's connection first. Also reconnect
   * when the same person gets a new sign-in (a guest turned into an account).
   */
  signIn(a: Auth) {
    const same = this.me?.profile.id === a.me.profile.id;
    if (this.me && !same) room.hangUp();
    setToken(a.token);
    this.accept(a.me);
    if (same) room.rejoin();
  }
  /**
   * End the connection before signing out so the old identity cannot reconnect; afterwards return
   * to the room signed out.
   * If the server does not respond, the sign-in is still valid (only the server can clear the
   * cookie), so stay signed in and return false to let the user try again.
   */
  async signOut(): Promise<boolean> {
    room.hangUp();
    try {
      await api.logout();
    } catch (e) {
      if (!(e instanceof ApiFail && e.status === 401)) {
        room.rejoin();
        return false;
      }
    }
    setToken(null);
    this.me = null;
    room.rejoin();
    return true;
  }
  async refresh() {
    this.accept(await api.me());
  }
  isFavorite(id: string) {
    return this.me?.favorites.includes(id) ?? false;
  }
  async toggleFavorite(id: string) {
    if (!this.me) return;
    const on = !this.isFavorite(id),
      before = this.me.favorites;
    this.me.favorites = on ? [...before, id] : before.filter((x) => x !== id);
    try {
      await api.favorite(id, on);
    } catch (e) {
      if (this.me) this.me.favorites = before;
      throw e;
    }
  }
}
export const session = new Session();
/** Single room mode: only the host's room, with no other online rooms. */
export const single = () => session.info?.features.online_rooms === false;
