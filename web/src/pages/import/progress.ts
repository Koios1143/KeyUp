import type { ImportJob, Stage } from '@/lib/api';

export const isLive = (j: ImportJob) =>
  j.state === 'queued' ||
  j.state === 'running' ||
  j.state === 'waiting_for_gpu' ||
  j.state === 'downloading_model' ||
  j.state === 'waiting_for_host' ||
  j.state === 'waiting_for_models';
/** 已經開始處理。多首歌輪流使用模型，輪到別首時狀態會回到 queued，但仍是處理到一半的工作。 */
export const begun = (j: ImportJob) =>
  isLive(j) &&
  (j.state !== 'queued' ||
    j.progress >= 0.01 ||
    j.stages.some((s) => s.state === 'running' || s.state === 'done'));
/** 同一首歌重新處理時會有新的工作，舊的結果不再列出，否則會同時看到「完成」與「進行中」。 */
export const latest = (jobs: ImportJob[]) => {
  const at = new Map<string, number>();
  for (const j of jobs)
    if (j.song_id && (isLive(j) || j.state === 'done'))
      at.set(j.song_id, Math.max(at.get(j.song_id) ?? 0, j.created_at));
  return jobs.filter((j) => isLive(j) || !j.song_id || j.created_at >= (at.get(j.song_id) ?? 0));
};
export const isSimple = (j: ImportJob) => j.mode === 'simple';
/** 完整模式分離完成就能唱，不必等對時與旋律；簡易模式要等全部完成。 */
export const ready = (j: ImportJob) =>
  !!j.song_id &&
  (j.state === 'done' ||
    (!isSimple(j) &&
      j.stages.some(
        (s) => s.stage === 'separate' && (s.state === 'done' || s.state === 'skipped'),
      )));
const MODEL: Stage[] = ['separate', 'transcribe', 'verify', 'align', 'melody'];
/** 卡在模型處理的失敗，改用簡易模式就能避開。 */
export const modelFailed = (j: ImportJob) =>
  j.state === 'failed' &&
  !isSimple(j) &&
  (['gpu_out_of_memory', 'model_missing', 'model_failed', 'worker_unavailable'].includes(
    j.error?.code ?? '',
  ) ||
    j.stages.some((s) => s.state === 'failed' && MODEL.includes(s.stage)));
export type Group = 'ask' | 'running' | 'waiting' | 'failed' | 'done';
/** 缺少模型，而且這個人有選項可以選。下載限擁有者，在運算主機上處理的歌要到那台主機下載。 */
export const undecided = (j: ImportJob, owner: boolean) => {
  const q = j.state === 'waiting_for_models' ? j.needs_models : null;
  return !!q && ((owner && !j.host) || q.can_use_installed || q.can_skip);
};
/** 進度清單的五組，要使用者決定的排最前面。開始過的工作到結束前都在「進行中」，先加入的在前，位置不會變動。 */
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
/** 這一批的整體進度：還沒結束的工作，加上它們排入之後才結束的工作。沒有進行中的工作時為 null。 */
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
  // 曲庫已有的歌會立刻完成，不能拿來估算每首要多久。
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
