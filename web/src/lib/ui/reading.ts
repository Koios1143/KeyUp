import type { Lang, Line, LyricPrefs } from '@/lib/api/types';
import { asZhuyin } from './zhuyin';

/**
 * Songs that mix languages are judged by the text in the line: kana means Japanese, hangul means
 * Korean, all Latin letters means English.
 */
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
/** Languages that have readings to show. */
export const READING_LANGS = ['ja', 'zh', 'yue', 'nan', 'ko'] as const satisfies readonly Lang[];
/**
 * Read the reading setting from a save or theme file. Older versions had three choices: off,
 * Japanese only, all languages. Returns null if unrecognized.
 */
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
/**
 * The reading to show above each word of a lyric line, null when none. Chinese shows Zhuyin or
 * Pinyin according to the setting; Korean has no separate reading and uses romanization.
 */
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
