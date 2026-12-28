import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { api, ApiFail, type PlanItem, type SearchHit } from '@/lib/api';
import { imports as im } from './store.svelte';

const lack = () =>
  new ApiFail(
    {
      code: 'tools_missing',
      message: '',
      retryable: false,
      items: [{ id: 'yt-dlp', name: 'yt-dlp', bytes: 10 }],
    },
    503,
  );
const hit = (platform: string) =>
  ({ url: `https://${platform}.example/1`, title: 'a', platform }) as SearchHit;
const plan = (state: PlanItem['state']) =>
  ({ items: [{ id: 'yt-dlp', state, bytes: 10, progress: 0 }] }) as Awaited<
    ReturnType<typeof api.modelPlan>
  >;
beforeEach(() => void vi.spyOn(api, 'musicServers').mockResolvedValue([]));
afterEach(() => {
  vi.restoreAllMocks();
  im.clear();
});

test('下載工具後只重新搜尋失敗的網站', async () => {
  let ready = false;
  const search = vi.spyOn(api, 'search').mockImplementation(async (_q, p) => {
    if (p === 'youtube' && !ready) throw lack();
    return [hit(p!)];
  });
  const install = vi.spyOn(api, 'installModels').mockImplementation(async () => {
    ready = true;
    return plan('ready');
  });
  vi.spyOn(api, 'modelPlan').mockImplementation(async () => plan('ready'));
  await im.search('歌');
  expect(im.need.map((i) => i.id)).toEqual(['yt-dlp']);
  expect(im.hits).toHaveLength(1);
  expect(install).not.toHaveBeenCalled();
  await im.getTools(['yt-dlp']);
  await vi.waitFor(() => expect(im.hits).toHaveLength(2));
  expect(search).toHaveBeenCalledTimes(3);
  expect(im.need).toEqual([]);
  expect(im.errors).toEqual({});
  expect(im.getting).toBeNull();
});
test('下載失敗時保留提示，可以再試', async () => {
  vi.spyOn(api, 'search').mockRejectedValue(lack());
  vi.spyOn(api, 'installModels').mockResolvedValue(plan('missing'));
  vi.spyOn(api, 'modelPlan').mockResolvedValue(plan('failed'));
  await im.search('歌');
  await im.getTools(['yt-dlp']);
  expect(im.need).toHaveLength(1);
  expect(im.getting).toBeNull();
  im.search('');
  expect(im.need).toEqual([]);
});
test('工具已經在下載時不用再按，完成後自動搜尋', async () => {
  vi.useFakeTimers();
  try {
    let n = 0;
    const search = vi.spyOn(api, 'search').mockImplementation(async (_q, p) => {
        if (p === 'youtube' && n < 3) throw lack();
        return [hit(p!)];
      }),
      install = vi.spyOn(api, 'installModels');
    vi.spyOn(api, 'modelPlan').mockImplementation(async () =>
      plan(++n < 3 ? 'downloading' : 'ready'),
    );
    await im.search('歌');
    await vi.advanceTimersByTimeAsync(10);
    expect(im.getting).toBe(0);
    await vi.advanceTimersByTimeAsync(3000);
    expect(im.getting).toBeNull();
    expect(im.need).toEqual([]);
    expect(im.hits).toHaveLength(2);
    expect(search).toHaveBeenCalledTimes(3);
    expect(install).not.toHaveBeenCalled();
  } finally {
    vi.useRealTimers();
  }
});
test('還沒下載時等使用者決定', async () => {
  vi.spyOn(api, 'search').mockRejectedValue(lack());
  vi.spyOn(api, 'modelPlan').mockResolvedValue(plan('missing'));
  const install = vi.spyOn(api, 'installModels');
  await im.search('歌');
  await im.follow();
  expect(im.getting).toBeNull();
  expect(im.need).toHaveLength(1);
  expect(install).not.toHaveBeenCalled();
});
