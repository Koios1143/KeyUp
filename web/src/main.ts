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

// 下拉選單展開時焦點在選項上，方向鍵只給選單用，不觸發頁面的快速鍵。
document.addEventListener('keydown', (e) => {
  if (e.isTrusted && e.target instanceof HTMLOptionElement) e.stopPropagation();
});

async function boot() {
  if (import.meta.env.MODE === 'mock') (await import('./dev/mock')).install();
  await words.use(prefs.ui.language);
  // skin 管理頁裡的預覽：同一套畫面，但不連進房間，也不登記成舞台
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
