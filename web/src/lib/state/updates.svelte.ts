import { t } from '@/lib/i18n';
import { room } from './room.svelte';
import { session } from './session.svelte';
import { toast } from './toast.svelte';

/**
 * Update state of the desktop app. The fields are the same as `UpdateState` in
 * apps/desktop/src-tauri/src/update.rs.
 */
export type Update = {
  /** Check automatically every day */
  auto: boolean;
  /** false: can only go to the download page */
  can_install: boolean;
} & (
  | { state: 'unknown' | 'checking' | 'latest' }
  | { state: 'available' | 'installing'; version: string }
  | { state: 'downloading'; version: string; done: number; total: number | null }
  | { state: 'failed'; offline: boolean }
);
type Desktop = {
  window: string;
  showOptions?: () => void;
  /** The dialog of the system; null when canceled */
  pickFolder?: (start?: string) => Promise<string | null>;
  set: (patch: { check_updates: boolean }) => Promise<void>;
  update?: {
    state: () => Promise<Update>;
    check: () => Promise<Update>;
    install: () => Promise<void>;
    page: () => Promise<void>;
  };
};
/** Present only inside the desktop app window. */
export const desktop = (globalThis as { karaDesktop?: Desktop }).karaDesktop;

const SKIP = 'kara_update_skip',
  LATER = 'kara_update_later';
/** The app is still checking right after launch: read this often, at most this many times. */
const START_MS = 2500,
  START_TRIES = 20;
/**
 * Ask only after typing has stopped for this long; a click made as it appears may have been meant
 * for something else.
 */
const TYPING_MS = 2500,
  SETTLE_MS = 450;
/**
 * Pages not to interrupt: stage, first-time setup, sign-in, lyric editing, and "About", which
 * already has an update button.
 */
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
    /* no storage */
  }
};

class Updates {
  now = $state.raw<Update | null>(null);
  /** The new version read most recently. A failed state carries no version. */
  version = $state('');
  /** Currently asking whether to update. */
  open = $state(false);
  /** Update has been pressed and there is no result yet. */
  running = $state(false);
  /** Why the update did not start. */
  refused = $state<'busy' | 'manual' | 'failed' | null>(null);
  #skip = $state(load('localStorage', SKIP));
  /**
   * Do not ask again during this run. Still in effect after reloading the page; cleared when the
   * app is closed.
   */
  #later = $state(load('sessionStorage', LATER) === '1');
  #timer: ReturnType<typeof setTimeout> | undefined;
  #started = false;
  #tries = 0;
  #since = 0;
  /** How many songs were waiting when it was opened */
  #songs = 0;
  /** Put away to let a song start; ask again after it is sung */
  #yielded = false;
  /** There is a new version and this person can update. */
  get waiting() {
    return session.isOwner && this.now?.state === 'available' ? this.now.version : null;
  }
  /** A new version not yet answered. */
  get asking() {
    const v = this.waiting;
    return v && !this.#later && v !== this.#skip ? v : null;
  }
  /**
   * Read the current state: every half second while downloading or checking, every few seconds just
   * after launch, otherwise every five minutes.
   */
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
  /**
   * A check made by the user. The result is on that same page, so do not ask again after leaving.
   */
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
    // The prompt and "About" show failures themselves; notify separately only when the prompt is
    // already closed.
    if (this.refused && !this.open) toast(t(`settings.update.${this.refused}`), 'bad');
    else if (asked && !this.open && this.now?.state === 'failed')
      toast(t('settings.update.failed'), 'bad');
  }
  async auto(on: boolean) {
    await desktop!.set({ check_updates: on });
    await this.read();
    if (on) void this.check();
  }
  /** Clicks are not accepted right as it appears. */
  get settled() {
    return performance.now() - this.#since >= SETTLE_MS;
  }
  #remind() {
    this.#later = true;
    save('sessionStorage', LATER, '1');
  }
  /**
   * Close the prompt and ask again at the next launch. A download already started continues in the
   * background.
   */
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
  /** Do not ask about this version again. It can still be updated from settings. */
  skip() {
    this.#skip = this.version;
    save('localStorage', SKIP, this.version);
    this.open = false;
  }
  /**
   * Watch for new versions while the main window is open and ask when it does not get in the way.
   */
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
    // Until connected to the room, there is no knowing whether someone is singing.
    const away =
      !session.isOwner ||
      AWAY.test(path) ||
      (r ? r.phase === 'ready' || r.phase === 'singing' : !room.refused);
    if (this.open) {
      // An open dialog would block the automatic return to the stage, so put it away when someone
      // requests a song.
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
