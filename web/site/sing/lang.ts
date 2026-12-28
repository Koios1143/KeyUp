import type { UiLanguage } from '@/lib/api/types';
import { guess } from '@/lib/i18n/state.svelte';

/** Texts only this page has. */
export const WORDS: Record<UiLanguage, { you: string; no_mic: string }> = {
  'zh-Hant': { you: '你', no_mic: '找不到麥克風，這次不評分' },
  'zh-Hans': { you: '你', no_mic: '找不到麦克风，这次不评分' },
  en: { you: 'You', no_mic: 'No microphone found, so this song is not scored' },
  ja: { you: 'あなた', no_mic: 'マイクが見つからないため、採点しません' },
};

/** `?lang=` is set by the page the visitor came from. */
export function trialLang(): UiLanguage {
  const x = new URLSearchParams(location.search).get('lang');
  return x === 'zh-Hant' || x === 'zh-Hans' || x === 'en' || x === 'ja'
    ? x
    : guess(navigator.languages);
}
