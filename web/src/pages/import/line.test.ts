import { expect, test } from 'vitest';
import type { ImportJob } from '@/lib/api';
import { jobLine } from './line';

const job = (state: ImportJob['state'], x: Partial<ImportJob> = {}): ImportJob => ({ id: 'a', state, title: 'a', artist: '', stages: [], progress: 0, notes: [], created_at: 1, mode: 'full', temporary: false, for_room: false, ...x });
test('等別的歌時說明已經完成多少，不寫成處理中', () => {
  expect(jobLine(job('queued'))).toBe('排隊中'); expect(jobLine(job('queued', { progress: 0.66 }))).toBe('等待其他歌處理，已完成 66%');
  expect(jobLine(job('running', { progress: 0.66, stages: [{ stage: 'melody', state: 'running', progress: 0.2 }] }))).not.toContain('排隊');
});
