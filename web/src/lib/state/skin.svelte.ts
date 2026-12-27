import { api } from '../api';
import type { Skin, SkinChoice, SkinPart, Skins } from '../api/types';
import { bare, fileOf, fontOf, overlay, partsOf, stem } from '../skin/overlay';
import { prefs } from './prefs.svelte';
import { socket } from './socket';

const CACHE = 'kara_skins',
  OFF = 'kara_skin_off',
  SPREAD_MS = 800;
const EMPTY: Skins = { active: { id: null, off: [] }, items: [] };
/** 上次的清單，開頁時先用，才不會先閃過內建的外觀。只留用得到的。 */
function cached(): Skins {
  try {
    return { ...EMPTY, ...JSON.parse(localStorage.getItem(CACHE) ?? '{}') };
  } catch {
    return EMPTY;
  }
}
/** `?skin=off` 在這個分頁關掉 skin，換頁與重新整理後仍然關著；`?skin=on` 打開。 */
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
 * 目前的 skin。所有畫面都從 `skin.look` 讀外觀；`prefs.ui` 是使用者自己的設定，只有設定頁與舞台的外觀面板會讀寫它。
 * 帳號自己選的優先，沒選過就跟著主機。
 */
class SkinState {
  list = $state.raw<Skins>(cached());
  /** 讀過一次清單 */ loaded = $state(false);
  /** 這個分頁關掉 skin */ off = $state(turnedOff());
  /** 管理頁的預覽：只用在預覽的框架裡 */ forced = $state.raw<{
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
  /** 這個部分正由 skin 決定，自己的設定暫時沒有作用。 */
  rules(p: SkinPart): boolean {
    return !!this.parts?.has(p) && !this.disabled.includes(p);
  }

  /** 這一個設定由 skin 決定，改自己的也看不出差別。 */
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
      /* 還沒登入，或連線中斷；重新連線後再讀一次 */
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
      /* 略 */
    }
  }
  /** 清單裡的一個換成新的內容。 */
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
  /** 整台主機的舞台用哪個 skin。只有擁有者可以改。 */
  async forHost(c: SkinChoice) {
    await api.patchSettings({ skin: c } as never);
    this.put({ ...this.list, active: c });
  }
  /** 只改自己的畫面；null 是跟著主機。沒有登入時存在這台裝置。 */
  forMe(c: SkinChoice | null) {
    prefs.ui.skin = c;
    prefs.save();
  }
  /** 這幾個部分改用自己的設定。 */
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
      /* 略 */
    }
  }

  // ---- 掛到頁面上 ----
  private face: FontFace | null = null;
  private link: HTMLLinkElement | null = null;
  /** 歌詞字型。載入前先用內建的黑體。 */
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
    // 粗細寫成範圍，瀏覽器才不會把單一粗細的字型再加粗一次
    const face = new FontFace(name, `url("${fileOf(s!, f!.path)}")`, {
      weight: '100 900',
      display: 'swap',
    });
    this.face = face;
    document.fonts.add(face);
    void face.load().catch(() => {});
  }
  /**
   * `style.css`。不套用的頁面上整個拿掉，不能只是停用：還在載入的樣式設成 `disabled` 之後，Chrome 有時仍會套用。
   * 內容一直留在瀏覽器的快取裡，回來時不必重新下載。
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
    // 舊的留到新的載入完成，換版本時才不會閃過沒有樣式的畫面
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
