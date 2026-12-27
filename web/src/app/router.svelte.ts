import type { Component } from 'svelte';

type Loader = () => Promise<{ default: Component<never> }>;
export type Chrome = 'full' | 'bare';
/** 路徑 → 頁面。每頁在 src/pages/<名稱>/Page.svelte，參數以 `params` prop 傳入。 */
const ROUTES: [string, Loader, Chrome][] = [
  ['/', () => import('@/pages/songs/Page.svelte') as never, 'full'],
  ['/songs/:id', () => import('@/pages/song/Page.svelte') as never, 'full'],
  ['/songs/:id/edit', () => import('@/pages/song/Edit.svelte') as never, 'bare'],
  ['/songs/:id/lyrics', () => import('@/pages/song/Fix.svelte') as never, 'full'],
  ['/songs/:id/ranking', () => import('@/pages/leaderboard/Page.svelte') as never, 'full'],
  ['/playlists', () => import('@/pages/playlists/Page.svelte') as never, 'full'],
  ['/playlists/:id', () => import('@/pages/playlists/Detail.svelte') as never, 'full'],
  ['/queue', () => import('@/pages/queue/Page.svelte') as never, 'full'],
  ['/import', () => import('@/pages/import/Page.svelte') as never, 'full'],
  ['/room', () => import('@/pages/room/Page.svelte') as never, 'full'],
  ['/r/:code', () => import('@/pages/join/Page.svelte') as never, 'bare'],
  ['/remote', () => import('@/pages/remote/Page.svelte') as never, 'full'],
  ['/me', () => import('@/pages/profile/Page.svelte') as never, 'full'],
  ['/u/:id', () => import('@/pages/profile/Page.svelte') as never, 'full'],
  ['/results/:id', () => import('@/pages/result/Page.svelte') as never, 'full'],
  ['/settings', () => import('@/pages/settings/Page.svelte') as never, 'full'],
  ['/settings/skins', () => import('@/pages/skins/Page.svelte') as never, 'bare'],
  ['/settings/:section', () => import('@/pages/settings/Page.svelte') as never, 'full'],
  ['/help/hosting', () => import('@/pages/help/hosting/Page.svelte') as never, 'full'],
  ['/scene', () => import('@/pages/scene/Page.svelte') as never, 'full'],
  ['/login', () => import('@/pages/login/Page.svelte') as never, 'bare'],
  ['/setup', () => import('@/pages/setup/Page.svelte') as never, 'bare'],
  ['/stage', () => import('@/pages/stage/Page.svelte') as never, 'bare'],
];
const compiled = ROUTES.map(([path, load, chrome]) => ({
  path,
  load,
  chrome,
  names: [...path.matchAll(/:(\w+)/g)].map((m) => m[1]),
  re: new RegExp(`^${path.replace(/:\w+/g, '([^/]+)')}/?$`),
}));

class Router {
  path = $state(location.pathname);
  query = $state(new URLSearchParams(location.search));
  match = $derived.by(() => {
    for (const r of compiled) {
      const m = r.re.exec(this.path);
      if (m)
        return {
          route: r,
          params: Object.fromEntries(r.names.map((n, i) => [n, decodeURIComponent(m[i + 1])])),
        };
    }
    return null;
  });
  /** 每筆瀏覽紀錄離開時的捲動位置。頁面內容是載入後才長出來的，瀏覽器自己還原不了。 */
  private spots = new Map<string, number>();
  private stop?: () => void;
  /** 清單離開時的位置。從導覽列回來也接著看，和「上一頁」一樣。 */ private lists = new Map<
    string,
    number
  >([
    ['/', 0],
    ['/playlists', 0],
  ]);
  private leave() {
    this.spots.set(this.at, scrollY);
    if (this.lists.has(this.path)) this.lists.set(this.path, scrollY);
  }
  private key() {
    return (history.state as { k?: string } | null)?.k ?? '';
  }
  private at = this.key();
  constructor() {
    history.scrollRestoration = 'manual';
    addEventListener('popstate', () => {
      this.leave();
      this.at = this.key();
      this.read();
      this.restore(this.spots.get(this.at) ?? 0);
    });
    document.addEventListener('click', (e) => {
      const a = (e.target as Element).closest?.('a');
      if (
        !a ||
        e.defaultPrevented ||
        e.button ||
        e.metaKey ||
        e.ctrlKey ||
        e.shiftKey ||
        a.target ||
        a.origin !== location.origin ||
        a.hasAttribute('download') ||
        a.pathname.startsWith('/api')
      )
        return;
      e.preventDefault();
      this.go(a.pathname + a.search);
    });
  }
  private read() {
    this.path = location.pathname;
    this.query = new URLSearchParams(location.search);
  }
  /** 等內容夠長再捲到原本的位置；使用者自己開始捲動，或超過 2 秒就放棄。 */
  private restore(y: number) {
    this.stop?.();
    const end = performance.now() + 2000;
    let id = 0;
    const off = () => {
      cancelAnimationFrame(id);
      for (const e of ['wheel', 'touchstart', 'keydown', 'pointerdown'])
        removeEventListener(e, off);
    };
    this.stop = off;
    for (const e of ['wheel', 'touchstart', 'keydown', 'pointerdown'])
      addEventListener(e, off, { passive: true });
    const step = () => {
      scrollTo(0, y);
      if ((Math.abs(scrollY - y) < 2 && y === 0) || performance.now() > end) off();
      else id = requestAnimationFrame(step);
    };
    step();
  }
  go(to: string, replace = false) {
    if (to === location.pathname + location.search) return;
    this.stop?.();
    this.leave();
    this.at = replace ? this.at : Math.random().toString(36).slice(2);
    history[replace ? 'replaceState' : 'pushState']({ k: this.at }, '', to);
    this.top = true;
    this.read();
  }
  /** 換好頁面後才捲到最上面，舊頁面淡出時不會先跳一下。 */ private top = false;
  settle() {
    if (!this.top) return;
    this.top = false;
    /* 帶著搜尋字詞進來的是另一份清單，從頭看 */ const y = location.search
      ? 0
      : (this.lists.get(this.path) ?? 0);
    if (y) this.restore(y);
    else scrollTo(0, 0);
  }
  back(fallback = '/') {
    if (history.length > 1) history.back();
    else this.go(fallback, true);
  }
}
export const router = new Router();
export const go = (to: string, replace?: boolean) => router.go(to, replace);
