// 只快取介面本身，讓已安裝的 App 開得快，伺服器關著時也能顯示「無法連線」畫面。
// 歌曲、影片、API 一律不經過這裡：檔案很大，資料也必須是最新的。
const SHELL = 'shell-v1';
const ASSETS = 'assets-v1';

addEventListener('install', (e) => { e.waitUntil(refresh().catch(() => {}).then(() => skipWaiting())); });
addEventListener('activate', (e) => {
  e.waitUntil(caches.keys().then((ks) => Promise.all(ks.filter((k) => k !== SHELL && k !== ASSETS).map((k) => caches.delete(k)))).then(() => clients.claim()));
});

/** 存下最新的 index.html。內容不同代表換了版本，舊的程式檔就不再需要。 */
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
  // 空間不足時照常使用，只是不快取。
  if (r.status === 200) e.waitUntil(c.put(e.request, r.clone()).catch(() => {}));
  return r;
}

addEventListener('fetch', (e) => {
  const { request } = e;
  const url = new URL(request.url);
  if (request.method !== 'GET' || url.origin !== location.origin || url.pathname.startsWith('/api/') || request.headers.has('range')) return;
  if (request.mode === 'navigate') e.respondWith(page(e));
  // Vite 的檔名含內容雜湊，同名必同內容。
  else if (url.pathname.startsWith('/assets/')) e.respondWith(asset(e));
});
