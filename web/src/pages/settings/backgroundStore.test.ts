import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { api, ApiFail, type BackgroundItem, type Backgrounds, type ErrorCode } from '@/lib/api';
import { backgrounds as bg, MAX_BYTES, refuse } from './backgroundStore.svelte';

const send = vi.hoisted(() => vi.fn());
vi.mock('../import/files', () => ({ sendFile: send }));
const item = (id: string) => ({ id, name: id, kind: 'image', bytes: 1, url: '' }) as BackgroundItem,
  file = (name: string, type = 'image/png') => new File(['x'], name, { type });
const reply = (...ids: string[]) =>
  ({
    settings: { enabled: true, when: 'no_artwork', seconds: 20, shuffle: false },
    items: ids.map(item),
  }) as Backgrounds;
const fail = (code: ErrorCode) => new ApiFail({ code, message: '', retryable: false });
beforeEach(async () => {
  vi.spyOn(api, 'backgrounds').mockResolvedValue(reply('a', 'b', 'c'));
  await bg.load();
  bg.failed = [];
  send.mockReset();
});
afterEach(() => {
  vi.restoreAllMocks();
});
const ids = () => bg.list!.map((x) => x.id).join('');

test('上傳前先擋下不支援、太大與空白的檔案', () => {
  expect(refuse({ type: 'image/gif', size: 5 })).toBe('type');
  expect(refuse({ type: 'video/mp4', size: MAX_BYTES + 1 })).toBe('size');
  expect(refuse({ type: 'image/webp', size: 0 })).toBe('empty');
  expect(refuse({ type: '', size: 5 })).toBeNull();
  expect(refuse({ type: 'video/webm', size: MAX_BYTES })).toBeNull();
});
test('一個檔案失敗不影響其他檔案，並保留原因', async () => {
  send.mockImplementation(async (_p: string, f: File) => {
    if (f.name === 'bad') throw fail('unsupported_format');
    if (f.name === 'slow') throw fail('internal');
    return item(f.name);
  });
  bg.add([file('d'), file('bad'), file('g.gif', 'image/gif'), file('slow'), file('e')]);
  await vi.waitFor(() => expect(bg.now).toBeNull());
  expect(ids()).toBe('abcde');
  expect(bg.failed.map((f) => [f.file.name, f.again])).toEqual([
    ['g.gif', false],
    ['bad', false],
    ['slow', true],
  ]);
  send.mockResolvedValue(item('f'));
  bg.retry();
  await vi.waitFor(() => expect(bg.now).toBeNull());
  expect(ids()).toBe('abcdef');
  expect(bg.failed).toHaveLength(2);
});
test('空間不足時不再上傳其餘檔案', async () => {
  send.mockRejectedValue(fail('disk_full'));
  bg.add([file('d'), file('e'), file('f')]);
  await vi.waitFor(() => expect(bg.now).toBeNull());
  expect(send).toHaveBeenCalledTimes(1);
  expect(bg.failed).toHaveLength(3);
  expect(bg.failed.every((f) => f.again)).toBe(true);
});
test('連續移動只送出最後的順序；失敗時重新載入', async () => {
  const order = vi.spyOn(api, 'orderBackgrounds').mockImplementation(async (o) => reply(...o));
  bg.move(0, 1);
  bg.move(1, 2);
  expect(ids()).toBe('bca');
  await vi.waitFor(() => expect(order).toHaveBeenCalled());
  expect(order.mock.calls).toEqual([[['b', 'c', 'a']]]);
  expect(ids()).toBe('bca');
  await Promise.resolve();
  order.mockRejectedValue(fail('conflict'));
  bg.move(0, 2);
  expect(ids()).toBe('cab');
  await vi.waitFor(() => expect(ids()).toBe('abc'));
});
