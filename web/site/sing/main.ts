import '@fontsource-variable/noto-sans-tc';
import '@fontsource-variable/noto-sans-sc';
import '@fontsource-variable/noto-sans-jp';
import '@/styles/tokens.css';
import '@/styles/base.css';
import { mount } from 'svelte';
import { words } from '@/lib/i18n/state.svelte';
import { prefs } from '@/lib/state/prefs.svelte';
import { trialLang, WORDS } from './lang';
import { serve } from './server';
import Trial from './Trial.svelte';

const lang = trialLang();
try {
  // This video has no subtitles, so there is nothing to ask.
  localStorage.setItem('kara_subtitles_asked', '1');
} catch {
  /* Private browsing */
}
// Applying the display settings would otherwise switch back to the browser's language.
prefs.ui.language = lang;
await words.use(lang);
document.documentElement.lang = lang;
document.documentElement.dataset.page = 'stage';
serve(WORDS[lang].you, WORDS[lang].no_mic);
mount(Trial, { target: document.getElementById('app')! });
