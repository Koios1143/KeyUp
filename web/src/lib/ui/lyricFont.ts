import type { Lang } from '@/lib/api/types';

/** 歌詞可以選的字型，存在 `UiPrefs.theme.font`。只有黑體隨程式提供，其他使用顯示歌詞那台裝置的字型。 */
export const LYRIC_FONTS = ['noto-sans', 'serif', 'kai', 'system'] as const;
type Script = 'tc' | 'jp' | 'kr';
const NOTO: Record<Script, string> = { tc: '"Noto Sans TC Variable"', jp: '"Noto Sans JP Variable"', kr: '"Noto Sans KR Variable"' };
const DEVICE: Record<string, Record<Script, string>> = {
  serif: { tc: '"Noto Serif TC", "Songti TC", "PMingLiU", "MingLiU"', jp: '"Noto Serif JP", "Yu Mincho", "Hiragino Mincho ProN"', kr: '"Noto Serif KR", "Batang", "AppleMyungjo"' },
  kai: { tc: '"DFKai-SB", "BiauKai", "Kaiti TC"', jp: '"UD Digi Kyokasho N", "YuKyokasho", "Klee One"', kr: '"Gungsuh"' },
};
/** 同一個漢字在各地寫法不同，依歌曲語言決定優先字型。沒有安裝的字型與缺少的字都改用黑體。 */
export function fontStack(lang: Lang, font = 'noto-sans'): string {
  const order: Script[] = lang === 'ja' ? ['jp', 'tc', 'kr'] : lang === 'ko' ? ['kr', 'tc', 'jp'] : ['tc', 'jp', 'kr'], own = DEVICE[font], first = own ? order.map((s) => own[s]) : font === 'system' ? ['system-ui'] : [];
  return [...first, ...order.map((s) => NOTO[s]), '"Microsoft JhengHei UI"', '"PingFang TC"', 'system-ui', 'sans-serif'].join(', ');
}
