// KeyUp itself used to run at this address. Remove the service worker and cache it left behind.
addEventListener('install', () => skipWaiting());
addEventListener('activate', (e) => {
  e.waitUntil(
    Promise.all(['shell-v1', 'assets-v1'].map((k) => caches.delete(k))).then(() =>
      registration.unregister(),
    ),
  );
});
