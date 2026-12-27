import '@fontsource-variable/noto-sans-tc';
import '@fontsource-variable/noto-sans-sc';
import '@fontsource-variable/noto-sans-jp';
import '@fontsource-variable/noto-sans-kr';
import './styles/tokens.css';
import './styles/base.css';
import { mount } from 'svelte';
import App from './app/App.svelte';
import { words } from './lib/i18n/state.svelte';
import { startGamepad } from './lib/state/gamepad';
import { prefs } from './lib/state/prefs.svelte';
import './pwa';

// While a dropdown is open, focus is on the options and arrow keys belong to the menu only, without
// triggering page shortcuts.
document.addEventListener('keydown', (e) => {
  if (e.isTrusted && e.target instanceof HTMLOptionElement) e.stopPropagation();
});

async function boot() {
  if (import.meta.env.MODE === 'mock') (await import('./dev/mock')).install();
  await words.use(prefs.ui.language);
  // Preview inside the skin management page: the same screens, but without connecting to a room or
  // registering as a stage
  if (location.pathname === '/skin-preview' && parent !== window) {
    mount((await import('./pages/skins/Preview.svelte')).default, {
      target: document.getElementById('app')!,
    });
    return;
  }
  mount(App, { target: document.getElementById('app')! });
  startGamepad();
}
boot();
