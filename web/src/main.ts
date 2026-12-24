import '@fontsource-variable/noto-sans-tc';
import '@fontsource-variable/noto-sans-jp';
import '@fontsource-variable/noto-sans-kr';
import './styles/tokens.css';
import './styles/base.css';
import { mount } from 'svelte';
import App from './app/App.svelte';
import { startGamepad } from './lib/state/gamepad';
import './pwa';

async function boot() {
  if (import.meta.env.MODE === 'mock') (await import('./dev/mock')).install();
  mount(App, { target: document.getElementById('app')! });
  startGamepad();
}
boot();
