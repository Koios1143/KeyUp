import type { ImportJob, StageStatus } from '@/lib/api';
import { codeText } from '@/lib/api/error';
import { t } from '@/lib/i18n';
import { bytes } from '@/lib/ui/format';
import { eta } from './parse';
import { isSimple } from './progress';

/** 需要的進位、剩下的捨去，才不會看起來已經夠了卻還在等。伺服器也用同樣的精度決定要不要更新。 */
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
/** 一項匯入目前的狀態。匯入頁與歌曲頁共用，兩邊才會一致。 */
export function jobLine(j: ImportJob): string {
  switch (j.state) {
    // 處理到一半可能要等別的歌用完模型。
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
