import { svelte } from '@sveltejs/vite-plugin-svelte';
import { fileURLToPath } from 'node:url';
import { defineConfig } from 'vitest/config';

const api = process.env.KARAOKE_API ?? 'http://127.0.0.1:7800';
export default defineConfig(({ mode }) => ({
  plugins: [svelte()],
  resolve: { alias: { '@': fileURLToPath(new URL('./src', import.meta.url)) }, conditions: mode === 'test' ? ['browser'] : undefined },
  server: { port: 5173, host: '127.0.0.1', proxy: { '/api': { target: api, ws: true, changeOrigin: false } } },
  build: { target: 'es2022', chunkSizeWarningLimit: 900 },
  worker: { format: 'es' },
  test: { include: ['src/**/*.test.ts'] },
}));
