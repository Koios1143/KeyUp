import type { ImportJob } from '@/lib/api/types';
import { lang, t } from '@/lib/i18n';

export const hhmm = (ms: number) => {
  const d = new Date(ms);
  return `${String(d.getHours()).padStart(2, '0')}:${String(d.getMinutes()).padStart(2, '0')}`;
};
/** Total length: "48 minutes", "1 hour 12 minutes". */
export const span = (ms: number) => {
  const m = Math.max(1, Math.round(ms / 60000));
  return m < 60 ? t('queue.min', { m }) : t('queue.hour_min', { h: Math.floor(m / 60), m: m % 60 });
};
export const jobText = (j: ImportJob) =>
  j.state === 'queued' && j.progress < 0.01
    ? t('queue.wait_queue')
    : j.state === 'waiting_for_gpu'
      ? t('queue.wait_gpu')
      : j.state === 'downloading_model'
        ? t('queue.wait_model')
        : j.state === 'waiting_for_host'
          ? t(j.library_song ? 'queue.wait_library' : 'queue.wait_host')
          : j.state === 'waiting_for_models'
            ? t('queue.wait_choice')
            : t(j.library_song ? 'queue.fetching_n' : 'queue.processing_n', {
                n: Math.round(j.progress * 100),
              });
/** The date used in default playlist names: "December 24". */
export const today = () => new Date().toLocaleDateString(lang(), { month: 'long', day: 'numeric' });
