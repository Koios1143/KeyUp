import type { PlanItem } from './api';
import { t } from './i18n';

type Item = Pick<PlanItem, 'state' | 'error'>;
/** Already downloaded and waiting for the antivirus check. It resumes automatically. */
export const held = (i: Item) => i.state === 'downloading' && i.error === 'file_held';
/** States that need explaining: waiting for a check, or the reason for a failure. */
export const why = (i: Item) =>
  held(i) ? t('common.scanning') : i.state === 'failed' && i.error ? t(`error.${i.error}`) : null;

/**
 * Totals for one download. `seen` holds the items seen downloading this time: finished ones still
 * count toward the total so progress does not go backward.
 */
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
