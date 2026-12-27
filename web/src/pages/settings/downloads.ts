import {
  api,
  type DownloadPlan,
  type Lang,
  type ModelInfo,
  type NeededItem,
  type PlanItem,
} from '@/lib/api';
import { t, type Key } from '@/lib/i18n';

export const LANGS: Lang[] = ['zh', 'ja', 'ko', 'en', 'nan', 'yue'];
export const DEFAULT_LANGS: Lang[] = ['zh', 'ja', 'ko', 'en'];
const ORDER = [
  'separation',
  'separation.karaoke',
  'separation.voices',
  'separation.duet',
  'asr.zh',
  'asr.ja',
  'asr.ko',
  'asr.en',
  'asr.nan',
  'asr.yue',
  'asr.other',
  'lid',
  'align.zh',
  'align.ja',
  'align.ko',
  'align.en',
  'align.nan',
  'align.yue',
  'align.other',
  'f0',
  'notes',
  'beats',
  'vad',
  'titles',
  'titles.runtime',
  'runtime',
];
export const byTask = (a: string, b: string) => rank(a) - rank(b);
const rank = (k: string) => {
  const i = ORDER.indexOf(k);
  return i < 0 ? ORDER.length : i;
};
export const taskName = (k: string) =>
  ORDER.includes(k) ? t(`settings.models.task.${k.replace('.', '_')}` as Key) : k;
export const langNames = (l: Lang[]) =>
  l.map((x) => t(`common.lang.${x}`)).join(t('common.sep.and'));

/** Only used by duet songs; installing it is optional. */
export const forDuets = (x: { tasks: string[] }) =>
  x.tasks.some((k) => k === 'separation.voices' || k === 'separation.duet');

/** Items still to be downloaded. */
export const toGet = (items: PlanItem[]) =>
  items.filter((i) => i.state === 'missing' || i.state === 'failed');
export const sum = (items: { bytes: number }[]) => items.reduce((n, i) => n + i.bytes, 0);
/** Items that `next` adds and that are not installed yet. */
export const added = (next: PlanItem[], now: PlanItem[]) =>
  toGet(next).filter((i) => !now.some((x) => x.id === i.id));
/** Installed models that were needed before but are unused after switching to `next`. */
export const removable = (next: DownloadPlan, now: PlanItem[]) =>
  now.filter((i) => next.unused.includes(i.id));
/** Purpose. Tasks of the same kind are merged, with languages listed separately. */
export function purpose(i: PlanItem): string {
  if (i.kind !== 'model') return t(`settings.dl.use.${i.id.replaceAll('-', '_')}` as Key);
  const seen = i.tasks
    .toSorted(byTask)
    .map((k) =>
      /^(asr|align)(\.|$)/.test(k) ? t(`settings.dl.use.${k.split('.')[0]}` as Key) : taskName(k),
    );
  return [...new Set(seen)].join(t('common.sep.and'));
}
/** Models not in the list (downloaded from "Show all models"). */
/**
 * The author states no license: it cannot be called "non-commercial", nor be treated as allowed.
 */
export const unlicensed = (x: { license: string; commercial_use: boolean }) =>
  !x.commercial_use && x.license === 'unspecified';
/** The license explicitly forbids commercial use. */
export const noncommercial = (x: { license: string; commercial_use: boolean }) =>
  !x.commercial_use && !unlicensed(x);
export const fromModel = (m: ModelInfo): PlanItem => ({
  id: m.id,
  kind: 'model',
  name: m.name,
  tasks: m.tasks,
  languages: LANGS.filter((l) => m.tasks.some((k) => k.endsWith(`.${l}`))),
  bytes: m.bytes,
  approximate: false,
  license: m.license,
  commercial_use: m.commercial_use,
  homepage: m.homepage,
  state: m.state,
  progress: m.progress,
  error: m.error,
});
/**
 * Fill in data beyond the name, for display in the download list. `lang` is the language of this
 * song, which may not be in the settings.
 */
export async function expand(
  need: NeededItem[],
  lang?: Lang | null,
): Promise<{ items: PlanItem[]; free: number }> {
  const extra =
    lang && lang !== 'unknown'
      ? { languages: [...new Set([...(await api.settings()).models.languages, lang])] }
      : {};
  const [plan, list] = await Promise.all([api.modelPlan(extra), api.models()]);
  const items = need.map((n): PlanItem => {
    const p = plan.items.find((i) => i.id === n.id),
      m = list.find((x) => x.id === n.id);
    return (
      p ??
      (m
        ? fromModel(m)
        : {
            id: n.id,
            kind: 'tool',
            name: n.name,
            tasks: [],
            languages: [],
            bytes: n.bytes,
            approximate: true,
            license: 'unspecified',
            commercial_use: true,
            homepage: '',
            state: 'missing',
            progress: 0,
          })
    );
  });
  return { items, free: plan.free_bytes };
}
/** "Download N models"; called items when there are only tools. */
export const action = (items: PlanItem[]) => {
  const n = items.filter((i) => i.kind === 'model').length;
  return n ? t('settings.dl.go', { n }) : t('settings.dl.go_tools', { n: items.length });
};
