import type { DownloadPlan, Lang, ModelInfo } from '@/lib/api';

/**
 * The server only has a list of sources. With an empty list, lyrics are not searched online and the
 * model transcribes them.
 */
export const SOURCES = ['lrclib', 'amll', 'netease', 'qq', 'kugou'] as const;
export type LyricMode = 'search' | 'listen';
export const modeOf = (providers: string[]): LyricMode => (providers.length ? 'search' : 'listen');

const KEY = 'kara_lyric_sources';
/**
 * Remember the chosen sources before switching to transcription, and restore them when switching
 * back. Use all sources when this device has no record.
 */
export function remember(providers: string[]) {
  if (providers.length)
    try {
      localStorage.setItem(KEY, JSON.stringify(providers));
    } catch {
      /* All sources are used when switching back. */
    }
}
export function remembered(): string[] {
  try {
    const v: unknown = JSON.parse(localStorage.getItem(KEY) ?? 'null'),
      list = Array.isArray(v) ? SOURCES.filter((x) => v.includes(x)) : [];
    if (list.length) return list;
  } catch {
    /* Same as above */
  }
  return [...SOURCES];
}

/**
 * Among the languages that will be sung, those with no usable recognition model yet. `coming`: all
 * of these models are downloading.
 */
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
