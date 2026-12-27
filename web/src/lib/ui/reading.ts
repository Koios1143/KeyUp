import type { Lang, Line, LyricPrefs } from '@/lib/api/types';
import { asZhuyin } from './zhuyin';

/** 混合語言的歌以句子裡的文字判斷：有假名就是日文，有諺文就是韓文，全是拉丁字母就是英文。 */
export function lineLang(l: Line, song: Lang): Lang {
  const s = l.tokens.map((t) => t.text).join('');
  return /[\u3040-\u30ff]/.test(s)
    ? 'ja'
    : /[\uac00-\ud7a3]/.test(s)
      ? 'ko'
      : /^[\u0000-\u024f\u2010-\u2027]*$/.test(s)
        ? 'en'
        : song;
}
/** 有讀音可以顯示的語言。 */
export const READING_LANGS = ['ja', 'zh', 'yue', 'nan', 'ko'] as const satisfies readonly Lang[];
/** 讀取存檔或主題檔的讀音設定。舊版是「關閉、只有日文、所有語言」三選一；看不懂時回傳 null。 */
export function rubyLangs(v: unknown): Lang[] | null {
  return v === 'off'
    ? []
    : v === 'auto'
      ? ['ja']
      : v === 'always'
        ? [...READING_LANGS]
        : Array.isArray(v)
          ? READING_LANGS.filter((l) => v.includes(l))
          : null;
}
/** 一句歌詞每個字上方要顯示的讀音，不顯示時為 null。中文依設定顯示注音或拼音，韓文沒有另外的讀音，用羅馬字。 */
export function readings(
  l: Line,
  song: Lang,
  p: Pick<LyricPrefs, 'ruby' | 'chinese_reading'>,
): (string | null)[] {
  const lang = lineLang(l, song),
    on = p.ruby.includes(lang),
    zh = lang === 'zh' && p.chinese_reading === 'zhuyin';
  return l.tokens.map((t) => {
    const r = on ? t.ruby || (lang === 'ko' ? t.roman : null) : null;
    return r ? (zh ? asZhuyin(r) : r) : null;
  });
}
