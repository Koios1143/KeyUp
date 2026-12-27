import type { ImportJob, StageStatus } from '@/lib/api';
import { codeText } from '@/lib/api/error';
import { t } from '@/lib/i18n';
import { bytes } from '@/lib/ui/format';
import { eta } from './parse';
import { isSimple } from './progress';

/**
 * Round the requirement up and the rest down, so it never looks sufficient while still waiting. The
 * server uses the same precision to decide whether to update.
 */
const up = (mb: number) => (Math.ceil(mb / 102.4) / 10).toFixed(1),
  down = (mb: number) => (Math.floor(mb / 102.4) / 10).toFixed(1);
export const count = (s: StageStatus) =>
  s.done != null && s.total ? t('import.count', { done: s.done, total: s.total }) : '';
function needs(j: ImportJob) {
  const q = j.needs_models,
    size = bytes((q?.items ?? []).reduce((n, i) => n + i.bytes, 0));
  return q?.lang && q.lang !== 'unknown' && q.lang !== 'other'
    ? t('import.need.line_lang', { lang: t(`common.lang.${q.lang}`), size })
    : t('import.need.line', { size });
}
function running(j: ImportJob) {
  if (j.library_song) return t('import.fetching');
  const at = j.stages.find((s) => s.state === 'running'),
    e = j.eta_ms ? eta(j.eta_ms) : null;
  return (
    [
      at
        ? at.stage === 'fetch' && !at.progress
          ? t('import.reading')
          : t(`import.stage.${at.stage}`)
        : '',
      at ? count(at) : '',
      e ? t('import.eta', { t: t(`import.eta_${e.unit}`, { n: e.n }) }) : '',
    ]
      .filter(Boolean)
      .join('　') || t('import.state.running')
  );
}
/** Current state of one import. Shared by the import page and the song page so the two agree. */
export function jobLine(j: ImportJob): string {
  switch (j.state) {
    // It may have to wait partway through for another song to finish using the models.
    case 'queued':
      return j.progress >= 0.01
        ? t('import.queued_n', { n: Math.round(j.progress * 100) })
        : t('import.queued');
    case 'waiting_for_host':
      return t('import.waiting_host', { name: j.host ?? t('import.host') });
    case 'waiting_for_gpu':
      return j.gpu?.needed_mb
        ? t('import.waiting_gpu_mb', { need: up(j.gpu.needed_mb), free: down(j.gpu.free_mb) })
        : t('import.waiting_gpu');
    case 'waiting_for_models':
      return needs(j);
    case 'downloading_model':
      return t('import.model_dl');
    case 'cancelled':
      return t('error.cancelled');
    case 'failed':
      return codeText(j.error);
    case 'done':
      return t(isSimple(j) && !j.temporary ? 'import.done_simple' : 'import.done');
    default:
      return running(j);
  }
}
