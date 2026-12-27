import type { DownloadPlan, Lang, ModelInfo } from '@/lib/api';

/** 伺服器只有來源清單。清單是空的就不自動上網找歌詞，由模型聽寫。 */
export const SOURCES = ['lrclib', 'amll', 'netease', 'qq', 'kugou'] as const;
export type LyricMode = 'search' | 'listen';
export const modeOf = (providers: string[]): LyricMode => (providers.length ? 'search' : 'listen');

const KEY = 'kara_lyric_sources';
/** 改成聽寫之前記住選過的來源，換回時恢復。這台裝置沒有紀錄時使用全部來源。 */
export function remember(providers: string[]) {
  if (providers.length)
    try {
      localStorage.setItem(KEY, JSON.stringify(providers));
    } catch {
      /* 換回時使用全部來源 */
    }
}
export function remembered(): string[] {
  try {
    const v: unknown = JSON.parse(localStorage.getItem(KEY) ?? 'null'),
      list = Array.isArray(v) ? SOURCES.filter((x) => v.includes(x)) : [];
    if (list.length) return list;
  } catch {
    /* 同上 */
  }
  return [...SOURCES];
}

/** 會唱的語言中，還沒有任何辨識模型可用的語言。`coming`：這些模型都正在下載。 */
export function lacking(plan: DownloadPlan, list: ModelInfo[]): { langs: Lang[]; coming: boolean } {
  const wait = plan.items.filter(
    (i) => i.state !== 'ready' && i.tasks.some((k) => /^asr(\.|$)/.test(k)),
  );
  const need = (i: (typeof wait)[number], l: Lang) =>
    i.tasks.includes('asr') ||
    (i.tasks.includes(`asr.${l}`) &&
      !list.some((m) => m.state === 'ready' && m.tasks.includes(`asr.${l}`)));
  const langs = plan.languages.filter((l) => wait.some((i) => need(i, l)));
  return {
    langs,
    coming:
      langs.length > 0 &&
      wait.filter((i) => langs.some((l) => need(i, l))).every((i) => i.state === 'downloading'),
  };
}
