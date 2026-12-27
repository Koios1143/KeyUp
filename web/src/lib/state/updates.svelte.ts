import { t } from '@/lib/i18n';
import { room } from './room.svelte';
import { session } from './session.svelte';
import { toast } from './toast.svelte';

/** 桌面程式的更新狀態。欄位與 apps/desktop/src-tauri/src/update.rs 的 `UpdateState` 相同。 */
export type Update = {
  /** 每天自動檢查 */ auto: boolean;
  /** false：只能到下載頁面 */ can_install: boolean;
} & (
  | { state: 'unknown' | 'checking' | 'latest' }
  | { state: 'available' | 'installing'; version: string }
  | { state: 'downloading'; version: string; done: number; total: number | null }
  | { state: 'failed'; offline: boolean }
);
type Desktop = {
  window: string;
  showOptions?: () => void;
  set: (patch: { check_updates: boolean }) => Promise<void>;
  update?: {
    state: () => Promise<Update>;
    check: () => Promise<Update>;
    install: () => Promise<void>;
    page: () => Promise<void>;
  };
};
/** 只有在桌面程式的視窗裡才有。 */
export const desktop = (globalThis as { karaDesktop?: Desktop }).karaDesktop;

const SKIP = 'kara_update_skip',
  LATER = 'kara_update_later';
/** 剛啟動時程式還在檢查：每隔這麼久讀一次，最多這麼多次。 */
const START_MS = 2500,
  START_TRIES = 20;
/** 停止打字這麼久才詢問；剛出現時的點擊可能是要點別的地方。 */
const TYPING_MS = 2500,
  SETTLE_MS = 450;
/** 不打斷的頁面：舞台、第一次設定、登入、編輯歌詞，以及本來就有更新按鈕的「關於」。 */
const AWAY = /^\/(stage|setup|login|settings\/about|songs\/[^/]+\/(edit|lyrics))(\/|$)/;
const load = (s: 'localStorage' | 'sessionStorage', k: string) => {
  try {
    return globalThis[s].getItem(k);
  } catch {
    return null;
  }
};
const save = (s: 'localStorage' | 'sessionStorage', k: string, v: string) => {
  try {
    globalThis[s].setItem(k, v);
  } catch {
    /* 沒有儲存空間 */
  }
};

class Updates {
  now = $state.raw<Update | null>(null);
  /** 最近一次讀到的新版本。失敗時的狀態不帶版本。 */
  version = $state('');
  /** 正在詢問要不要更新。 */
  open = $state(false);
  /** 已經按下更新，還沒有結果。 */
  running = $state(false);
  /** 沒有開始更新的原因。 */
  refused = $state<'busy' | 'manual' | 'failed' | null>(null);
  #skip = $state(load('localStorage', SKIP));
  /** 這次啟動不再詢問。重新整理頁面後仍然有效，關閉程式後失效。 */
  #later = $state(load('sessionStorage', LATER) === '1');
  #timer: ReturnType<typeof setTimeout> | undefined;
  #started = false;
  #tries = 0;
  #since = 0;
  /** 打開時有幾首歌在等 */ #songs = 0;
  /** 為了讓歌開始而收起，唱完再問 */ #yielded = false;
  /** 有新版本，而且這個人可以更新。 */
  get waiting() {
    return session.isOwner && this.now?.state === 'available' ? this.now.version : null;
  }
  /** 還沒回答的新版本。 */
  get asking() {
    const v = this.waiting;
    return v && !this.#later && v !== this.#skip ? v : null;
  }
  /** 讀取目前的狀態。下載與檢查期間每半秒讀一次，剛啟動時每幾秒一次，其餘時間每五分鐘一次。 */
  async read() {
    clearTimeout(this.#timer);
    try {
      this.now = await desktop!.update!.state();
    } catch (e) {
      console.warn('[update]', e);
    }
    const n = this.now,
      s = n?.state;
    if (n && 'version' in n) this.version = n.version;
    const wait =
      this.running || s === 'checking' || s === 'downloading' || s === 'installing'
        ? 500
        : s === 'unknown' && n?.auto && this.#tries++ < START_TRIES
          ? START_MS
          : 300_000;
    clearTimeout(this.#timer);
    this.#timer = setTimeout(() => void this.read(), wait);
  }
  /** 使用者自己檢查。結果就在那一頁，離開後不再問一次。 */
  async check() {
    const p = desktop!.update!.check();
    void this.read();
    await p;
    await this.read();
    if (this.waiting) this.#remind();
  }
  async install() {
    if (this.running) return;
    const asked = this.open;
    this.running = true;
    this.refused = null;
    const p = desktop!.update!.install();
    setTimeout(() => void this.read(), 50);
    try {
      await p;
    } catch (e) {
      this.refused = e === 'busy' || e === 'manual' ? e : 'failed';
    }
    this.running = false;
    await this.read();
    // 詢問視窗與「關於」會自己顯示失敗；視窗已經關掉時才另外通知。
    if (this.refused && !this.open) toast(t(`settings.update.${this.refused}`), 'bad');
    else if (asked && !this.open && this.now?.state === 'failed')
      toast(t('settings.update.failed'), 'bad');
  }
  async auto(on: boolean) {
    await desktop!.set({ check_updates: on });
    await this.read();
    if (on) void this.check();
  }
  /** 剛出現時不接受點選。 */
  get settled() {
    return performance.now() - this.#since >= SETTLE_MS;
  }
  #remind() {
    this.#later = true;
    save('sessionStorage', LATER, '1');
  }
  /** 關閉詢問，下次啟動再問。已經開始下載時會在背景繼續。 */
  later() {
    if (!this.open) return;
    this.open = false;
    if (
      this.settled &&
      !this.running &&
      this.now?.state !== 'downloading' &&
      this.now?.state !== 'installing'
    )
      this.#remind();
  }
  /** 不再詢問這個版本。設定裡仍然可以更新。 */
  skip() {
    this.#skip = this.version;
    save('localStorage', SKIP, this.version);
    this.open = false;
  }
  /** 主視窗開著時留意新版本，在不妨礙的時候詢問。 */
  watch(path: () => string) {
    if (!desktop?.update || desktop.window !== 'main') return;
    if (!this.#started) {
      this.#started = true;
      this.now ??= { auto: true, can_install: false, state: 'unknown' };
      void this.read();
    }
    let typed = -Infinity;
    const type = () => {
      typed = performance.now();
    };
    const id = setInterval(() => this.#look(path(), performance.now() - typed < TYPING_MS), 400);
    addEventListener('input', type, { capture: true, passive: true });
    return () => {
      clearInterval(id);
      removeEventListener('input', type, { capture: true });
    };
  }
  #look(path: string, typing: boolean) {
    const r = room.room,
      songs = room.queue.length + (room.current ? 1 : 0);
    // 還沒連上房間時不知道有沒有人在唱。
    const away =
      !session.isOwner ||
      AWAY.test(path) ||
      (r ? r.phase === 'ready' || r.phase === 'singing' : !room.refused);
    if (this.open) {
      // 開著的對話框會擋住自動回到舞台，有人點歌時先收起來。
      if (away || songs > this.#songs) {
        this.#yielded = songs > this.#songs;
        this.open = false;
      } else this.#songs = songs;
      return;
    }
    if (!songs) this.#yielded = false;
    if (!this.asking || away || typing || this.#yielded || document.querySelector('dialog[open]'))
      return;
    this.refused = null;
    this.#songs = songs;
    this.#since = performance.now();
    this.open = true;
  }
}
export const updates = new Updates();
