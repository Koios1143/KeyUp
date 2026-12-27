import { expect, test, vi } from 'vitest';
import { api, ApiFail, type SearchHit } from '@/lib/api';
import { imports as im } from './store.svelte';

test('超過 200 首分次送出，中途失敗只留下還沒送的', async () => {
  const hits = Array.from(
      { length: 450 },
      (_, i) => ({ url: `https://youtu.be/${i}`, title: `${i}`, platform: 'youtube' }) as SearchHit,
    ),
    sizes: number[] = [];
  let fail = true;
  vi.spyOn(api, 'importBatch').mockImplementation(async (items) => {
    sizes.push(items.length);
    if (sizes.length === 2 && fail)
      throw new ApiFail({ code: 'rate_limited', message: '', retryable: true }, 429);
    return items.map(
      (x) =>
        ({
          id: x.source.type === 'url' ? x.source.url : '',
          state: 'queued',
          stages: [],
          created_at: 0,
        }) as never,
    );
  });
  im.batch = { urls: [], phase: 'ready', error: null, hits, missing: 0 };
  im.picked = new Set(hits.map((h) => h.url));
  await im.startBatch();
  expect(sizes).toEqual([200, 200]);
  expect(im.batch?.error).toBeTruthy();
  expect(im.picked.size).toBe(250);
  fail = false;
  await im.startBatch();
  expect(sizes).toEqual([200, 200, 200, 50]);
  expect(im.batch).toBeNull();
  expect(new Set(im.jobs.map((j) => j.id)).size).toBe(450);
});
