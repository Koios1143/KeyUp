import { manifest, words } from './lib/i18n/state.svelte';
import { keepsShell } from './lib/shell';

/** 手機「加入主畫面」所需的宣告與離線外殼。快取規則在 public/sw.js。 */
const link = (rel: string, href: string) => { if (!document.querySelector(`link[rel="${rel}"]`)) document.head.append(Object.assign(document.createElement('link'), { rel, href })); };

// 桌面程式自帶伺服器，不需要安裝，也不該留下舊版快取。
if (import.meta.env.PROD && import.meta.env.MODE !== 'mock' && !('karaDesktop' in window)) {
  link('manifest', manifest(words.id));
  link('apple-touch-icon', '/icons/apple-touch-icon.png');
  // 只有 https 或本機網址才有 serviceWorker；區網的 http 網址仍可加入主畫面，只是沒有離線外殼。
  if ('serviceWorker' in navigator) addEventListener('load', () => {
    const sw = navigator.serviceWorker;
    if (keepsShell(location.hostname)) sw.register('/sw.js').catch((e) => console.warn('service worker', e));
    else void sw.getRegistrations().then((rs) => Promise.all(rs.map((r) => r.unregister()))).then(() => caches.keys()).then((ks) => Promise.all(ks.map((k) => caches.delete(k)))).catch((e) => console.warn('service worker', e));
  });
}
