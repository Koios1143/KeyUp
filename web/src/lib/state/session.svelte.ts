import { isOnline } from '../rtc/topology';
import { api, ApiFail, setToken, type Auth, type Me, type ServerInfo } from '../api';
import { prefs } from './prefs.svelte';
import { room } from './room.svelte';
import { socket } from './socket';

/** 主機改了設定時，每個畫面隨機等到這麼久才重新讀取，不會同時湧向伺服器。 */
const SPREAD_MS = 3000;

/** 登入狀態與伺服器資訊。 */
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
  /** 可以使用麥克風。主機的開關只管主機所在的房間；線上房間的人用自己的裝置收音，不受影響。 */
  get microphone() {
    return this.info?.features.microphone !== false || isOnline(room.room);
  }
  /** 可以把手機當麥克風。 */
  get phoneMic() {
    return this.microphone && this.info?.features.phone_mic !== false;
  }
  /** 自己註冊、還在等擁有者核准的帳號。權限和訪客相同，但資料會保留。 */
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
  /** 伺服器資訊只在這裡重新讀取：主機改了設定，或重新連線後（離線時的通知不會補送）。 */
  private watch() {
    if (this.watching) return;
    this.watching = true;
    const soon = () => {
      this.later ??= setTimeout(() => void this.reload(), Math.random() * SPREAD_MS);
    };
    socket.on('info_changed', soon);
    socket.on('welcome', soon);
  }
  /** 重新讀取伺服器資訊。讀不到就維持原本的內容，晚到的舊回應不採用，沒有改變時不更新畫面。 */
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
      /* 重新連線後會再讀一次 */
    }
  }
  /** 換成另一個人時（含首次設定完成），房間的連線也要換。 */
  private accept(me: Me) {
    const before = this.me?.profile.id;
    this.me = me;
    prefs.replace(me.ui);
    if (before !== me.profile.id) room.rejoin();
  }
  /** 換成另一個人時，先結束原本那個人的連線。同一個人拿到新的登入（訪客轉為帳號）時也要重新連線。 */
  signIn(a: Auth) {
    const same = this.me?.profile.id === a.me.profile.id;
    if (this.me && !same) room.hangUp();
    setToken(a.token);
    this.accept(a.me);
    if (same) room.rejoin();
  }
  /**
   * 先結束連線再登出，舊的身分不會重新連上；之後以沒有登入的身分回到房間。
   * 伺服器沒有回應時登入仍然有效（cookie 只有伺服器能清除），所以維持登入並回傳 false，讓使用者再試一次。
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
/** 單房間模式：只有主機的房間，不能另開線上房間。 */
export const single = () => session.info?.features.online_rooms === false;
