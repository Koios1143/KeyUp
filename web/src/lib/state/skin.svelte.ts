import { api } from '../api';
import type { Skin, SkinChoice, SkinPart, Skins } from '../api/types';
import { bare, fileOf, fontOf, overlay, partsOf, stem } from '../skin/overlay';
import { prefs } from './prefs.svelte';
import { socket } from './socket';

const CACHE = 'kara_skins',
  OFF = 'kara_skin_off',
  SPREAD_MS = 800;
const EMPTY: Skins = { active: { id: null, off: [] }, items: [] };
/**
 * The last list, used first when the page opens so the built-in look does not flash. Keeps only
 * what is needed.
 */
function cached(): Skins {
  try {
    return { ...EMPTY, ...JSON.parse(localStorage.getItem(CACHE) ?? '{}') };
  } catch {
    return EMPTY;
  }
}
/**
 * `?skin=off` turns the skin off in this tab, and it stays off across page changes and reloads;
 * `?skin=on` turns it on.
 */
function turnedOff(): boolean {
  try {
    const q = new URLSearchParams(location.search).get('skin');
    if (q === 'off') sessionStorage.setItem(OFF, '1');
    else if (q === 'on') sessionStorage.removeItem(OFF);
    return !!sessionStorage.getItem(OFF);
  } catch {
    return false;
  }
}

/**
 * The current skin. Every screen reads its appearance from `skin.look`; `prefs.ui` is the user's
 * own setting, read and written only by the settings page and the appearance panel on the stage.
 * The account's own choice takes precedence; if none was made, follow the host.
 */
class SkinState {
  list = $state.raw<Skins>(cached());
  /** The list has been read once */
  loaded = $state(false);
  /** This tab turned the skin off */
  off = $state(turnedOff());
  /** Preview from the management page: used only inside the preview frame */
  forced = $state.raw<{
    skin: Skin | null;
    off: SkinPart[];
  } | null>(null);
  readonly choice = $derived<SkinChoice>(prefs.ui.skin ?? this.list.active);
  readonly current = $derived<Skin | null>(
    this.forced
      ? this.forced.skin
      : this.off
        ? null
        : (this.list.items.find((s) => s.id === this.choice.id) ?? null),
  );
  readonly disabled = $derived<SkinPart[]>(this.forced?.off ?? this.choice.off);
  readonly look = $derived(overlay(prefs.ui, this.current, this.disabled));
  private parts = $derived(this.current ? partsOf(this.current) : null);
  /** This part is decided by the skin, so your own setting has no effect for now. */
  rules(p: SkinPart): boolean {
    return !!this.parts?.has(p) && !this.disabled.includes(p);
  }

  /** This setting is decided by the skin, so changing your own makes no visible difference. */
  controls(p: 'lyrics' | 'pitch', key: string): boolean {
    return (
      this.rules(p) &&
      (this.current?.theme[p] as Record<string, unknown> | undefined)?.[key] != null
    );
  }

  private turn = 0;
  async load() {
    const n = ++this.turn;
    try {
      const l = await api.skins();
      if (n === this.turn) this.put(l);
    } catch {
      /* Not signed in yet or disconnected; read again after reconnecting */
    }
  }
  put(l: Skins) {
    this.turn++;
    this.list = l;
    this.loaded = true;
    const ids = [l.active.id, prefs.ui.skin?.id];
    try {
      localStorage.setItem(
        CACHE,
        JSON.stringify({ active: l.active, items: l.items.filter((s) => ids.includes(s.id)) }),
      );
    } catch {
      /* Ignore */
    }
  }
  /** Replace one entry of the list with new content. */
  swap(s: Skin) {
    const has = this.list.items.some((x) => x.id === s.id);
    this.put({
      ...this.list,
      items: has ? this.list.items.map((x) => (x.id === s.id ? s : x)) : [...this.list.items, s],
    });
  }
  private open = false;
  watch() {
    if (this.open) return;
    this.open = true;
    let id: ReturnType<typeof setTimeout> | undefined;
    const soon = () => {
      id ??= setTimeout(() => {
        id = undefined;
        void this.load();
      }, Math.random() * SPREAD_MS);
    };
    socket.on('skins_changed', soon);
    socket.on('welcome', soon);
  }
  /** Which skin the stages of the whole host use. Only the owner can change it. */
  async forHost(c: SkinChoice) {
    await api.patchSettings({ skin: c } as never);
    this.put({ ...this.list, active: c });
  }
  /** Change only your own screens; null follows the host. Stored on this device when signed out. */
  forMe(c: SkinChoice | null) {
    prefs.ui.skin = c;
    prefs.save();
  }
  /** Use your own settings for these parts. */
  useOwn(parts: SkinPart[]) {
    this.forMe({
      id: this.choice.id,
      off: [...new Set([...$state.snapshot(this.choice.off), ...parts])] as SkinPart[],
    });
  }
  toggle() {
    this.off = !this.off;
    try {
      if (this.off) sessionStorage.setItem(OFF, '1');
      else sessionStorage.removeItem(OFF);
    } catch {
      /* Ignore */
    }
  }

  // ---- Attaching to the page ----
  private face: FontFace | null = null;
  private link: HTMLLinkElement | null = null;
  /** Lyric font. The built-in sans-serif is used until it loads. */
  loadFont() {
    const s = this.current,
      f =
        s && this.look.theme.font === fontOf(s)
          ? s.files.find((x) => stem(x.path) === 'fonts/lyrics')
          : null,
      name = f && s ? fontOf(s) : null;
    if (this.face?.family.replaceAll('"', '') === name) return;
    if (this.face) document.fonts.delete(this.face);
    this.face = null;
    if (!name) return;
    // The weight is written as a range so the browser does not embolden a single-weight font again
    const face = new FontFace(name, `url("${fileOf(s!, f!.path)}")`, {
      weight: '100 900',
      display: 'swap',
    });
    this.face = face;
    document.fonts.add(face);
    void face.load().catch(() => {});
  }
  /**
   * `style.css`. Removed entirely on pages that do not apply it, not just disabled: after a
   * still-loading stylesheet is set to `disabled`, Chrome sometimes applies it anyway.
   * The content stays in the browser cache, so it need not be downloaded again on return.
   */
  style(path: string) {
    const s = this.current,
      url = s && this.rules('css') && !bare(path) ? fileOf(s, 'style.css') : null,
      all = () => document.querySelectorAll<HTMLLinkElement>('link[data-ku=skin]');
    if (!url) {
      this.link = null;
      all().forEach((x) => x.remove());
      return;
    }
    if (this.link?.getAttribute('href') === url) return;
    // Keep the old one until the new one has loaded, so switching versions does not flash an
    // unstyled screen
    const l = document.createElement('link');
    l.rel = 'stylesheet';
    l.href = url;
    l.dataset.ku = 'skin';
    l.onload = l.onerror = () => {
      if (this.link === l)
        all().forEach((x) => {
          if (x !== l) x.remove();
        });
    };
    this.link = l;
    document.head.append(l);
  }
}
export const skin = new SkinState();
