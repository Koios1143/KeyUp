import type { UiLanguage } from '../api/types';
import zh from './zh-Hant';

export type Dict = { [k: string]: string | Dict };
/** 可以選的介面語言，用各自的文字寫。 */
export const LANGUAGES: { id: UiLanguage; name: string }[] = [
  { id: 'zh-Hant', name: '繁體中文' },
  { id: 'zh-Hans', name: '简体中文' },
  { id: 'en', name: 'English' },
  { id: 'ja', name: '日本語' },
];
const LOAD: Record<UiLanguage, () => Promise<Dict>> = {
  'zh-Hant': async () => zh,
  'zh-Hans': async () => (await import('./zh-Hans')).default,
  en: async () => (await import('./en')).default,
  ja: async () => (await import('./ja')).default,
};

/** 依裝置的語言順序找第一個有的；都沒有就用英文。 */
export function guess(list: readonly string[]): UiLanguage {
  for (const x of list) {
    const l = x.toLowerCase();
    if (l.startsWith('zh'))
      return /hans|-cn|-sg|-my/.test(l) && !l.includes('hant') ? 'zh-Hans' : 'zh-Hant';
    if (l.startsWith('ja')) return 'ja';
    if (l.startsWith('en')) return 'en';
  }
  return 'en';
}
class Words {
  dict = $state.raw<Dict>(zh);
  id = $state<UiLanguage>('zh-Hant');
  private want: UiLanguage = 'zh-Hant';
  /** 換語言。`null`：依裝置的語言。檔案下載失敗時維持原本的語言。 */
  async use(pick: UiLanguage | null | undefined) {
    const id = pick ?? guess(navigator.languages ?? [navigator.language]);
    this.want = id;
    if (id !== this.id)
      try {
        const d = await LOAD[id]();
        if (this.want === id) {
          this.dict = d;
          this.id = id;
        }
      } catch (e) {
        console.error('[i18n]', e);
      }
  }
}
export const manifest = (id: UiLanguage) =>
  id === 'zh-Hant' ? '/manifest.webmanifest' : `/manifest.${id}.webmanifest`;
export const words = new Words();
