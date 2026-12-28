import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { api, type ImportJob } from '@/lib/api';
import { which } from './which.svelte';

let n = 0;
const job = (x: Partial<ImportJob> = {}): ImportJob => ({
  id: `j${++n}`,
  title: '影片標題',
  artist: '',
  state: 'running',
  mode: 'full',
  temporary: false,
  for_room: true,
  notes: [],
  stages: [],
  progress: 0.1,
  created_at: n,
  ...x,
});
const asked = (j: ImportJob): ImportJob => ({
  ...j,
  asks_name: {
    guesses: [{ title: '巷口', artist: '小島', source: 'video_title', confidence: 0.5 }],
  },
});
let name: ReturnType<typeof vi.spyOn>;
beforeEach(() => {
  name = vi.spyOn(api, 'nameImport').mockImplementation(async (id) => ({ ...job(), id }));
});
afterEach(() => {
  while (which.now) which.later();
  vi.restoreAllMocks();
});

test('只問這台裝置點的歌', () => {
  which.take(asked(job()));
  expect(which.now).toBeNull();
  const j = job();
  which.expect(j);
  expect(which.now).toBeNull();
  which.take(asked(j));
  expect(which.now?.id).toBe(j.id);
});
test('一次只問一首，先點的先問', async () => {
  const a = job(),
    b = job();
  which.expect(a);
  which.expect(b);
  which.take(asked(b));
  which.take(asked(a));
  expect(which.now?.id).toBe(b.id);
  await which.answer('巷口', '小島');
  expect(name).toHaveBeenCalledWith(b.id, { title: '巷口', artist: '小島' });
  expect(which.now?.id).toBe(a.id);
  which.later();
  expect(name).toHaveBeenLastCalledWith(a.id, { dismiss: true });
  expect(which.now).toBeNull();
  // Answered ones do not appear again, even if old progress arrives late.
  which.take(asked(b));
  expect(which.now).toBeNull();
});
test('歌處理完就收起來，已經開始輸入的除外', () => {
  const a = job();
  which.expect(a);
  which.take(asked(a));
  which.take({ ...a, state: 'done' });
  expect(which.now).toBeNull();
  const b = job();
  which.expect(b);
  which.take(asked(b));
  which.held = true;
  which.take({ ...b, state: 'done' });
  expect(which.now?.id).toBe(b.id);
});
test('送不出去時保留畫面', async () => {
  const a = job();
  which.expect(a);
  which.take(asked(a));
  name.mockRejectedValueOnce(new Error('offline'));
  await expect(which.answer('巷口', '')).rejects.toThrow();
  expect(which.now?.id).toBe(a.id);
});
