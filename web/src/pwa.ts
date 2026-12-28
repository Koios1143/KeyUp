import { manifest, words } from './lib/i18n/state.svelte';
import { keepsShell } from './lib/shell';

/**
 * Declarations and offline shell required for "Add to Home Screen" on phones. Caching rules are in
 * public/sw.js.
 */
const link = (rel: string, href: string) => {
  if (!document.querySelector(`link[rel="${rel}"]`))
    document.head.append(Object.assign(document.createElement('link'), { rel, href }));
};

// The desktop app has its own server, so it needs no installation and should not keep a stale
// cache.
if (import.meta.env.PROD && import.meta.env.MODE !== 'mock' && !('karaDesktop' in window)) {
  link('manifest', manifest(words.id));
  link('apple-touch-icon', '/icons/apple-touch-icon.png');
  // serviceWorker exists only on https or localhost URLs; LAN http URLs can still be added to the
  // home screen, just without the offline shell.
  if ('serviceWorker' in navigator)
    addEventListener('load', () => {
      const sw = navigator.serviceWorker,
        warn = (e: unknown) => console.warn('service worker', e);
      if (keepsShell(location.hostname)) sw.register('/sw.js').catch(warn);
      else
        void sw
          .getRegistrations()
          .then((rs) => Promise.all(rs.map((r) => r.unregister())))
          .then(() => caches.keys())
          .then((ks) => Promise.all(ks.map((k) => caches.delete(k))))
          .catch(warn);
    });
}
