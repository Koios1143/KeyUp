import { svelte } from '@sveltejs/vite-plugin-svelte';
import { fileURLToPath } from 'node:url';
import type { Helpers, Root } from 'postcss';
import { defineConfig } from 'vitest/config';

const api = process.env.KARAOKE_API ?? 'http://127.0.0.1:7800';
/**
 * All interface styles go into `@layer app`, and a skin's `style.css` is outside the layer, so it
 * overrides without competing on selector specificity. The order is guaranteed here, and components
 * are written as usual.
 */
const layer = {
  postcssPlugin: 'layer-app',
  Once(root: Root, { AtRule }: Helpers) {
    const inside = root.nodes.filter(
      (n) => n.type !== 'atrule' || !['charset', 'import', 'font-face', 'layer'].includes(n.name),
    );
    if (!inside.some((n) => n.type !== 'comment')) return;
    const l = new AtRule({ name: 'layer', params: 'app', nodes: [] });
    for (const n of inside) l.append(n);
    root.append(l);
  },
};
export default defineConfig(({ mode }) => ({
  plugins: [svelte()],
  resolve: {
    alias: { '@': fileURLToPath(new URL('./src', import.meta.url)) },
    conditions: mode === 'test' ? ['browser'] : undefined,
  },
  server: {
    port: 5173,
    host: '127.0.0.1',
    proxy: { '/api': { target: api, ws: true, changeOrigin: false } },
  },
  css: { postcss: { plugins: [layer] } },
  build: { target: 'es2022', chunkSizeWarningLimit: 900 },
  worker: { format: 'es' },
  test: { include: ['src/**/*.test.ts'] },
}));
