/**
 * Runs for the pages and the films only (see wrangler.jsonc); other files are served without it.
 *
 * Pages: browsers allow the microphone on https only, so http is sent there.
 * Films: static assets on Cloudflare ignore Range, so films could not be seeked and Safari would
 * not play them. The cache does answer ranges, so they are served from there.
 */
export default {
  /**
   * @param {Request} req
   * @param {{ ASSETS: { fetch: typeof fetch }; VERSION: { id: string } }} env
   */
  async fetch(req, env) {
    const url = new URL(req.url);
    if (url.protocol === 'http:') {
      url.protocol = 'https:';
      return Response.redirect(url.href, 301);
    }
    const range = req.headers.get('range');
    if (req.method !== 'GET' || !range || !url.pathname.endsWith('.mp4'))
      return env.ASSETS.fetch(req);
    // A new version of the site must not get the films of the old one.
    const key = `${url.origin}${url.pathname}?v=${env.VERSION.id}`,
      cache = /** @type {any} */ (caches).default,
      look = () => cache.match(new Request(key, { headers: { range } }));
    const hit = await look();
    if (hit) return hit;
    const film = await env.ASSETS.fetch(new Request(url.origin + url.pathname));
    if (film.status !== 200) return film;
    // A buffer gives the cache a Content-Length, which it needs to cut out ranges.
    const body = await film.arrayBuffer(),
      headers = { 'content-type': 'video/mp4', 'cache-control': 'public, max-age=86400' };
    await cache.put(key, new Response(body, { headers }));
    return (await look()) ?? new Response(body, { headers });
  },
};
