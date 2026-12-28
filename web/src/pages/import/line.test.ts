import { expect, test } from 'vitest';
import type { ImportJob } from '@/lib/api';
import { jobLine } from './line';

const job = (state: ImportJob['state'], x: Partial<ImportJob> = {}): ImportJob => ({
  id: 'a',
  state,
  title: 'a',
  artist: '',
  stages: [],
  progress: 0,
  notes: [],
  created_at: 1,
  mode: 'full',
  temporary: false,
  for_room: false,
  ...x,
});
test('太長時寫出上限；不知道上限時用一般的說明', () => {
  const error = { code: 'song_too_long' as const, message: '', retryable: false };
  expect(jobLine(job('failed', { error: { ...error, limit: { max: 10, personal: false } } }))).toBe(
    '這首歌超過主機設定的 10 分鐘上限。',
  );
  expect(jobLine(job('failed', { error }))).toBe('這首歌超過長度上限。');
});
test('等顯示卡記憶體時寫出需要與剩餘多少；舊版主機沒有數字', () => {
  expect(
    jobLine(
      job('waiting_for_gpu', { gpu: { needed_mb: 5068, free_mb: 5060, try_smaller: false } }),
    ),
  ).toContain('需要 5.0 GB，目前剩 4.9 GB');
  expect(jobLine(job('waiting_for_gpu'))).toBe('等待顯示卡記憶體，其他程式釋放後會自動繼續');
});
test('等別的歌時說明已經完成多少，不寫成處理中', () => {
  expect(jobLine(job('queued'))).toBe('排隊中');
  expect(jobLine(job('queued', { progress: 0.66 }))).toBe('等待其他歌處理，已完成 66%');
  expect(
    jobLine(
      job('running', {
        progress: 0.66,
        stages: [{ stage: 'melody', state: 'running', progress: 0.2 }],
      }),
    ),
  ).not.toContain('排隊');
});
