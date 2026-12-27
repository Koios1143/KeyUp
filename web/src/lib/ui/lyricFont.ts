import type { Lang } from '@/lib/api/types';

/** 歌詞可以選的字型，存在 `UiPrefs.theme.font`。`skin:` 開頭的是 skin 帶來的字型。只有黑體隨程式提供，其他使用顯示歌詞那台裝置的字型。 */
export const LYRIC_FONTS = ['noto-sans', 'serif', 'kai', 'system'] as const;
type Script = 'tc' | 'sc' | 'jp' | 'kr';
const NOTO: Record<Script, string> = {
  tc: '"Noto Sans TC Variable"',
  jp: '"Noto Sans JP Variable"',
  sc: '"Noto Sans SC Variable"',
  kr: '"Noto Sans KR Variable"',
};
const DEVICE: Record<string, Record<Script, string>> = {
  serif: {
    tc: '"Noto Serif TC", "Songti TC", "PMingLiU", "MingLiU"',
    sc: '"Noto Serif SC", "Songti SC", "SimSun"',
    jp: '"Noto Serif JP", "Yu Mincho", "Hiragino Mincho ProN"',
    kr: '"Noto Serif KR", "Batang", "AppleMyungjo"',
  },
  kai: {
    tc: '"DFKai-SB", "BiauKai", "Kaiti TC"',
    sc: '"KaiTi", "Kaiti SC"',
    jp: '"UD Digi Kyokasho N", "YuKyokasho", "Klee One"',
    kr: '"Gungsuh"',
  },
};
/** 同一個漢字在各地寫法不同，依歌曲語言決定優先字型。沒有安裝的字型與缺少的字都改用黑體。 */
export function fontStack(lang: Lang, font = 'noto-sans'): string {
  const order: Script[] =
      lang === 'ja'
        ? ['jp', 'tc', 'sc', 'kr']
        : lang === 'ko'
          ? ['kr', 'tc', 'sc', 'jp']
          : ['tc', 'sc', 'jp', 'kr'],
    own = DEVICE[font],
    first = own
      ? order.map((s) => own[s])
      : font === 'system'
        ? ['system-ui']
        : font.startsWith('skin:')
          ? [`"${font}"`]
          : [];
  return [
    ...(lang === 'en' ? ['"Latin Quotes"'] : []),
    ...first,
    ...order.map((s) => NOTO[s]),
    '"Microsoft JhengHei UI"',
    '"PingFang TC"',
    'system-ui',
    'sans-serif',
  ].join(', ');
}
