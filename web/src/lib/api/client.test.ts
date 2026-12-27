import { afterEach, expect, it, vi } from 'vitest';
import { get, request } from './client';

afterEach(() => vi.unstubAllGlobals());
const ok = () => new Response('{"a":1}', { status: 200 }),
  gone = () => Promise.reject(new TypeError('Failed to fetch'));

it('reads again when the host reopens its port', async () => {
  const f = vi
    .fn()
    .mockImplementationOnce(gone)
    .mockImplementationOnce(gone)
    .mockImplementation(async () => ok());
  vi.stubGlobal('fetch', f);
  expect(await get('/x')).toEqual({ a: 1 });
  expect(f).toHaveBeenCalledTimes(3);
});
it('gives up after two more tries, and never repeats a change', async () => {
  const f = vi.fn(gone);
  vi.stubGlobal('fetch', f);
  await expect(get('/x')).rejects.toMatchObject({ code: 'offline' });
  expect(f).toHaveBeenCalledTimes(3);
  await expect(request('POST', '/x', { body: {} })).rejects.toMatchObject({ code: 'offline' });
  expect(f).toHaveBeenCalledTimes(4);
});
it('stops when the page no longer needs it', async () => {
  const f = vi.fn(gone),
    c = new AbortController();
  vi.stubGlobal('fetch', f);
  setTimeout(() => c.abort(), 20);
  await expect(get('/x', undefined, c.signal)).rejects.toMatchObject({ name: 'AbortError' });
  expect(f).toHaveBeenCalledTimes(1);
});
