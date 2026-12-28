import type { Lang } from '@/lib/api/types';

/**
 * Fonts selectable for lyrics, stored in `UiPrefs.theme.font`. Ones starting with `skin:` come from
 * a skin. Only the sans-serif ships with the program; the others use fonts on the device showing
 * the lyrics.
 */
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
/**
 * The same Han character is written differently in different regions, so the song's language
 * decides the preferred font. Fonts that are not installed and missing characters fall back to the
 * sans-serif.
 */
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
