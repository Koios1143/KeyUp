/** The website in web/site: the landing pages and the "try singing" page. */
import { fileURLToPath } from 'node:url';
import { defineConfig, mergeConfig } from 'vitest/config';
import app from './vite.config';
import { GUIDES } from './site/guides';
import { pages } from './site/pages';

const at = (p: string) => fileURLToPath(new URL(p, import.meta.url));
export default defineConfig((env) => {
  const { server: _server, resolve: _resolve, ...base } = app({ ...env, mode: 'site' });
  return mergeConfig(base, {
    mode: 'site',
    root: at('./site'),
    // Works under any path, for example on GitHub Pages.
    base: './',
    publicDir: at('./site/public'),
    plugins: [pages()],
    resolve: {
      alias: [
        { find: '@/app/router.svelte', replacement: at('./site/sing/router.ts') },
        { find: '@', replacement: at('./src') },
      ],
    },
    server: { port: 5391, host: '127.0.0.1', fs: { allow: [at('.')] } },
    build: {
      outDir: at('./dist-site'),
      emptyOutDir: true,
      rollupOptions: {
        input: [
          'index.html',
          'zh/index.html',
          'sing/index.html',
          ...GUIDES.flatMap((g) => ['', 'zh/'].map((l) => `${l}guide/${g.slug}/index.html`)),
        ].map((p) => at(`./site/${p}`)),
      },
    },
  });
});
