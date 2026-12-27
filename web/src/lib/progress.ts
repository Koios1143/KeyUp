import type { PlanItem } from './api';
import { t } from './i18n';

type Item = Pick<PlanItem, 'state' | 'error'>;
/** 已經下載、正在等防毒軟體檢查。會自動繼續。 */
export const held = (i: Item) => i.state === 'downloading' && i.error === 'file_held';
/** 需要說明的狀態：等待檢查，或失敗的原因。 */
export const why = (i: Item) =>
  held(i) ? t('common.scanning') : i.state === 'failed' && i.error ? t(`error.${i.error}`) : null;

/** 一次下載的合計。`seen` 是這次看過正在下載的項目：已完成的仍算在總量內，進度才不會倒退。 */
export function tally(items: PlanItem[], seen: ReadonlySet<string>) {
  const all = items.filter((i) => seen.has(i.id)),
    total = all.reduce((n, i) => n + i.bytes, 0),
    done = all.reduce(
      (n, i) =>
        n + i.bytes * (i.state === 'ready' ? 1 : i.state === 'downloading' ? i.progress : 0),
      0,
    );
  return {
    total,
    part: total ? done / total : 0,
    busy: all.some((i) => i.state === 'downloading'),
    held: all.some(held),
    failed: all.filter((i) => i.state === 'failed' || i.state === 'missing').length,
  };
}
