// Cache only the interface itself, so the installed app opens fast and can show a "cannot connect"
// screen when the server is off.
// Songs, videos and the API never go through here: the files are large and the data must be
// current.
const SHELL = 'shell-v1';
const ASSETS = 'assets-v1';

addEventListener('install', (e) => { e.waitUntil(refresh().catch(() => {}).then(() => skipWaiting())); });
addEventListener('activate', (e) => {
  e.waitUntil(caches.keys().then((ks) => Promise.all(ks.filter((k) => k !== SHELL && k !== ASSETS).map((k) => caches.delete(k)))).then(() => clients.claim()));
});

/**
 * Store the latest index.html. Different content means a new version, and the old program files are
 * no longer needed.
 */
async function keep(res) {
  const shell = await caches.open(SHELL);
  const old = await shell.match('/');
  const text = await res.clone().text();
  if (old && (await old.text()) !== text) await caches.delete(ASSETS);
  await shell.put('/', new Response(text, { headers: res.headers }));
}
async function refresh() { const r = await fetch('/', { cache: 'no-cache' }); if (r.ok) await keep(r); }

async function page(e) {
  try {
    const r = await fetch(e.request);
    if (r.ok && (r.headers.get('content-type') ?? '').includes('text/html')) e.waitUntil(keep(r.clone()).catch(() => {}));
    return r;
  } catch (err) {
    const saved = await (await caches.open(SHELL)).match('/');
    if (saved) return saved;
    throw err;
  }
}
async function asset(e) {
  const c = await caches.open(ASSETS);
  const hit = await c.match(e.request);
  if (hit) return hit;
  const r = await fetch(e.request);
  // When out of space, keep working normally, just without caching.
  if (r.status === 200) e.waitUntil(c.put(e.request, r.clone()).catch(() => {}));
  return r;
}

addEventListener('fetch', (e) => {
  const { request } = e;
  const url = new URL(request.url);
  if (request.method !== 'GET' || url.origin !== location.origin || url.pathname.startsWith('/api/') || request.headers.has('range')) return;
  if (request.mode === 'navigate') e.respondWith(page(e));
  // Vite filenames contain a content hash, so the same name means the same content.
  else if (url.pathname.startsWith('/assets/')) e.respondWith(asset(e));
});
