import type { Lang, Line, LyricPrefs } from '@/lib/api/types';
import { asZhuyin } from './zhuyin';

/** 混合語言的歌以句子裡的文字判斷：有假名就是日文，有諺文就是韓文，全是拉丁字母就是英文。 */
export function lineLang(l: Line, song: Lang): Lang { const s = l.tokens.map((t) => t.text).join(''); return /[\u3040-\u30ff]/.test(s) ? 'ja' : /[\uac00-\ud7a3]/.test(s) ? 'ko' : /^[\u0000-\u024f\u2010-\u2027]*$/.test(s) ? 'en' : song; }
/** 一句歌詞每個字上方要顯示的讀音，不顯示時為 null。`auto` 只用在日文；中文依設定顯示注音或拼音。 */
export function readings(l: Line, song: Lang, p: Pick<LyricPrefs, 'ruby' | 'chinese_reading'>): (string | null)[] {
  const lang = lineLang(l, song), on = p.ruby === 'always' || (p.ruby === 'auto' && lang === 'ja'), zh = lang === 'zh' && p.chinese_reading === 'zhuyin';
  return l.tokens.map((t) => (on && t.ruby ? (zh ? asZhuyin(t.ruby) : t.ruby) : null));
}
