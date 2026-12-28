import { expect, test } from 'vitest';
import type { ImportJob, Stage, StageState } from '@/lib/api';
import { groups, latest, modelFailed, overall, ready } from './progress';

const job = (id: string, state: ImportJob['state'], x: Partial<ImportJob> = {}): ImportJob => ({
  id,
  state,
  title: id,
  artist: '',
  stages: [],
  progress: 0,
  notes: [],
  created_at: 1000,
  mode: 'full',
  temporary: false,
  for_room: false,
  ...x,
});
test('分組，等待中的先加入先處理', () => {
  const g = groups([
    job('a', 'queued', { created_at: 5 }),
    job('b', 'queued', { created_at: 2 }),
    job('c', 'waiting_for_gpu'),
    job('d', 'failed'),
    job('e', 'done'),
    job('f', 'cancelled'),
    job('g', 'downloading_model'),
  ]);
  expect(Object.values(g).map((l) => l.map((j) => j.id))).toEqual([
    [],
    ['c', 'g'],
    ['b', 'a'],
    ['d'],
    ['e', 'f'],
  ]);
});
test('要使用者決定的排最前面，沒有選項的人看到的是進行中', () => {
  const need = (can: boolean) => ({
      items: [{ id: 'm', name: 'M', bytes: 1 }],
      can_use_installed: can,
      can_skip: false,
    }),
    l = [
      job('a', 'running'),
      job('b', 'waiting_for_models', { needs_models: need(false) }),
      job('c', 'waiting_for_models', { needs_models: need(true) }),
      job('d', 'waiting_for_models', { host: '別台', needs_models: need(false) }),
    ],
    ids = (o: boolean) => {
      const g = groups(l, o);
      return [g.ask.map((j) => j.id), g.running.map((j) => j.id)];
    };
  expect(Object.keys(groups(l))[0]).toBe('ask');
  expect(ids(true)).toEqual([
    ['b', 'c'],
    ['a', 'd'],
  ]);
  expect(ids(false)).toEqual([['c'], ['a', 'b', 'd']]);
});
test('處理到一半在等別首歌時仍在進行中，順序不變', () => {
  const l = (a: ImportJob['state'], b: ImportJob['state']) =>
    groups([
      job('b', b, { created_at: 2, progress: 0.3 }),
      job('a', a, { created_at: 1, progress: 0.4 }),
      job('c', 'queued', { created_at: 3 }),
    ]);
  for (const g of [
    l('running', 'queued'),
    l('queued', 'running'),
    l('waiting_for_gpu', 'queued'),
  ]) {
    expect(g.running.map((j) => j.id)).toEqual(['a', 'b']);
    expect(g.waiting.map((j) => j.id)).toEqual(['c']);
  }
});
test('同一首歌重新處理時不列出舊的結果', () => {
  const old = job('old', 'done', { song_id: 's', created_at: 1 }),
    other = job('x', 'done', { song_id: 't', created_at: 1 });
  expect(
    latest([old, other, job('new', 'running', { song_id: 's', created_at: 2 })]).map((j) => j.id),
  ).toEqual(['x', 'new']);
  // When reprocessing fails or is cancelled, the previous result remains valid.
  expect(
    latest([old, job('new', 'failed', { song_id: 's', created_at: 2 })]).map((j) => j.id),
  ).toEqual(['old', 'new']);
});
test('沒有進行中的工作', () =>
  expect(overall([job('a', 'done', { finished_at: 9e5 })])).toBeNull());
test('只計算同一批，取消的不算', () => {
  const o = overall([
    job('old', 'done', { created_at: 1, finished_at: 500 }),
    job('a', 'done', { created_at: 990, finished_at: 60_000 }),
    job('b', 'failed', { finished_at: 70_000 }),
    job('x', 'cancelled', { finished_at: 70_000 }),
    job('c', 'running', { progress: 0.5 }),
    job('d', 'queued'),
  ])!;
  expect([o.done, o.total, o.progress, o.eta]).toEqual([2, 4, 2.5 / 4, null]);
});
test('剩餘時間用實際完成的間隔估算', () => {
  const done = [100_000, 160_000, 220_000].map((finished_at, i) =>
    job(`d${i}`, 'done', { finished_at }),
  );
  expect(
    overall([
      ...done,
      job('fast', 'done', { created_at: 219_000, finished_at: 219_001 }),
      job('q1', 'queued'),
      job('q2', 'queued'),
    ])!.eta,
  ).toBe(120_000);
});
test('還沒有完成的歌時用進行中的工作估算', () => {
  const o = overall([job('r', 'running', { progress: 0.5, eta_ms: 30_000 }), job('q', 'queued')])!;
  expect(o.eta).toBe(90_000);
  expect(
    overall([job('r', 'running', { progress: 0.01, eta_ms: 30_000 }), job('q', 'queued')])!.eta,
  ).toBeNull();
});

const st = (l: Partial<Record<Stage, StageState>>) =>
  Object.entries(l).map(([stage, state]) => ({ stage: stage as Stage, state, progress: 0 }));
test('可以唱的時機', () => {
  expect(
    ready(
      job('a', 'running', {
        song_id: 's',
        stages: st({ fetch: 'done', separate: 'done', align: 'running' }),
      }),
    ),
  ).toBe(true);
  expect(
    ready(
      job('a', 'running', {
        song_id: 's',
        mode: 'simple',
        stages: st({ fetch: 'done', separate: 'skipped', lyrics: 'running' }),
      }),
    ),
  ).toBe(false);
  expect(
    ready(job('a', 'done', { song_id: 's', stages: st({ fetch: 'done', lyrics: 'done' }) })),
  ).toBe(true);
});
test('模型造成的失敗才建議簡易模式', () => {
  const full = st({ fetch: 'done', separate: 'failed', melody: 'pending' }),
    err = (code: 'disk_full' | 'gpu_out_of_memory' | 'source_unavailable') => ({
      code,
      message: '',
      retryable: true,
    });
  expect(modelFailed(job('a', 'failed', { stages: full }))).toBe(true);
  expect(
    modelFailed(
      job('a', 'failed', {
        stages: st({ fetch: 'failed', separate: 'pending', melody: 'pending' }),
        error: err('gpu_out_of_memory'),
      }),
    ),
  ).toBe(true);
  expect(
    modelFailed(
      job('a', 'failed', {
        stages: st({ fetch: 'failed', separate: 'pending', melody: 'pending' }),
        error: err('source_unavailable'),
      }),
    ),
  ).toBe(false);
  expect(modelFailed(job('a', 'done', { stages: full }))).toBe(false);
  expect(modelFailed(job('a', 'failed', { mode: 'simple', stages: full }))).toBe(false);
});
