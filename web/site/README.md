# Website

The landing page in English (`/`) and Traditional Chinese (`/zh/`), and the page where visitors sing one song in the browser (`/sing/`).

- `pages.ts` writes both landing pages at build time. Texts are side by side in `t('中文', 'English')`.
- `guides.ts` holds the guides (`/guide/…/`, `/zh/guide/…/`) and the common questions. A new guide also needs an `index.html` like the others in both folders. Check the facts about other projects again when you change `date`.
- `sing/` runs the real stage from `web/src`. `sing/server.ts` answers what the stage asks of a server; pitch detection and scoring are the app's own WebAssembly. Nothing is uploaded.
- Buttons that need a library, a queue or an account are left out through `src/lib/state/trial.ts`.

```sh
python scripts/site_media.py --help   # once, prepares public/media
cd web
pnpm site                             # http://127.0.0.1:5391
pnpm site:build                       # web/dist-site, works under any path
```

`public/media` holds the song, the films and one line of its chart for the landing page. It is not in the repository. Download links use the version in `web/package.json`, so build the site again after each release. `SITE_URL` changes the address used in link previews, the sitemap and structured data.

To change the song, edit `sing/song.ts`, run `scripts/site_media.py` with its folder, and update the title and length in `pages.ts`.

## Deploy

The site runs on Cloudflare at <https://keyup.owen0924.com>. `site/wrangler.jsonc` holds the settings, and `site/worker.js` adds https redirects and seeking in films.

```sh
pnpm site:build
npx wrangler deploy -c site/wrangler.jsonc
```

Cloudflare accepts files up to 25 MiB, so keep the films below that.
