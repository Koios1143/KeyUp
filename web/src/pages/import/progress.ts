import type { ImportJob, Stage } from '@/lib/api';

export const isLive = (j: ImportJob) =>
  j.state === 'queued' ||
  j.state === 'running' ||
  j.state === 'waiting_for_gpu' ||
  j.state === 'downloading_model' ||
  j.state === 'waiting_for_host' ||
  j.state === 'waiting_for_models';
/**
 * Processing has started. Several songs take turns using the models; when another song gets the
 * turn the state returns to queued, but the job is still partway through.
 */
export const begun = (j: ImportJob) =>
  isLive(j) &&
  (j.state !== 'queued' ||
    j.progress >= 0.01 ||
    j.stages.some((s) => s.state === 'running' || s.state === 'done'));
/**
 * Reprocessing a song creates a new job; the old result is no longer listed, or "Done" and
 * "Running" would both show.
 */
export const latest = (jobs: ImportJob[]) => {
  const at = new Map<string, number>();
  for (const j of jobs)
    if (j.song_id && (isLive(j) || j.state === 'done'))
      at.set(j.song_id, Math.max(at.get(j.song_id) ?? 0, j.created_at));
  return jobs.filter((j) => isLive(j) || !j.song_id || j.created_at >= (at.get(j.song_id) ?? 0));
};
export const isSimple = (j: ImportJob) => j.mode === 'simple';
/**
 * In full mode a song can be sung once separation finishes, without waiting for alignment and
 * melody; simple mode waits for everything.
 */
export const ready = (j: ImportJob) =>
  !!j.song_id &&
  (j.state === 'done' ||
    (!isSimple(j) &&
      j.stages.some(
        (s) => s.stage === 'separate' && (s.state === 'done' || s.state === 'skipped'),
      )));
const MODEL: Stage[] = ['separate', 'transcribe', 'verify', 'align', 'melody'];
/** Failures stuck in model processing can be avoided by switching to simple mode. */
export const modelFailed = (j: ImportJob) =>
  j.state === 'failed' &&
  !isSimple(j) &&
  (['gpu_out_of_memory', 'model_missing', 'model_failed', 'worker_unavailable'].includes(
    j.error?.code ?? '',
  ) ||
    j.stages.some((s) => s.state === 'failed' && MODEL.includes(s.stage)));
export type Group = 'ask' | 'running' | 'waiting' | 'failed' | 'done';
/**
 * A model is missing and this person has options to choose from. Downloading is owner only, and
 * songs processed on a compute host need the download on that host.
 */
export const undecided = (j: ImportJob, owner: boolean) => {
  const q = j.state === 'waiting_for_models' ? j.needs_models : null;
  return !!q && ((owner && !j.host) || q.can_use_installed || q.can_skip);
};
/**
 * The five groups of the progress list, with those needing a user decision first. Jobs that have
 * started stay under "Running" until they end, earliest added first, without changing position.
 */
export function groups(jobs: ImportJob[], owner = true): Record<Group, ImportJob[]> {
  const g: Record<Group, ImportJob[]> = { ask: [], running: [], waiting: [], failed: [], done: [] };
  for (const j of jobs)
    g[
      undecided(j, owner)
        ? 'ask'
        : begun(j)
          ? 'running'
          : isLive(j)
            ? 'waiting'
            : j.state === 'failed'
              ? 'failed'
              : 'done'
    ].push(j);
  for (const l of [g.running, g.waiting])
    l.sort((a, b) => a.created_at - b.created_at || (a.id < b.id ? -1 : 1));
  return g;
}
export type Overall = { done: number; total: number; progress: number; eta: number | null };
/**
 * Overall progress of this batch: unfinished jobs plus those that finished after they were queued.
 * null when no job is running.
 */
export function overall(jobs: ImportJob[]): Overall | null {
  const live = jobs.filter(isLive);
  if (!live.length) return null;
  const since = Math.min(...live.map((j) => j.created_at)),
    ended = jobs.filter(
      (j) => (j.state === 'done' || j.state === 'failed') && (j.finished_at ?? 0) >= since,
    );
  const total = live.length + ended.length,
    part = live.reduce((n, j) => n + j.progress, 0),
    left = live.length - part;
  // Songs already in the library finish instantly, so they cannot be used to estimate the time per
  // song.
  const real = ended
    .filter((j) => j.state === 'done' && j.finished_at! - j.created_at > 5000)
    .map((j) => j.finished_at!)
    .sort((a, b) => a - b);
  const run = live.filter((j) => j.state === 'running' && j.eta_ms),
    slowest = Math.max(0, ...run.map((j) => j.eta_ms!)),
    sure = run.filter((j) => j.progress > 0.05);
  const each =
    real.length >= 3
      ? (real.at(-1)! - real[0]) / (real.length - 1)
      : sure.length
        ? sure.reduce((n, j) => n + j.eta_ms! / (1 - Math.min(0.99, j.progress)), 0) /
          sure.length /
          sure.length
        : 0;
  return {
    done: ended.length,
    total,
    progress: (ended.length + part) / total,
    eta: each ? Math.max(slowest, left * each) : null,
  };
}
