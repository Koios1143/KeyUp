import { beforeEach, expect, test, vi } from 'vitest';
import type { SearchHit } from '@/lib/api';
const net = vi.hoisted(() => ({ resolveLinks: vi.fn(), importBatch: vi.fn() }));
const st = vi.hoisted(() => ({
  owner: false,
  left: null as number | null,
  send: vi.fn(),
  queue: [] as unknown[],
}));
vi.mock('@/lib/api', async (o) => ({ ...(await o<object>()), api: net }));
vi.mock('@/lib/state/session.svelte', () => ({
  session: {
    get isOwner() {
      return st.owner;
    },
  },
}));
vi.mock('@/lib/state/room.svelte', () => ({
  room: {
    get room() {
      return {
        id: 'r',
        current: null,
        queue: st.queue,
        phase: 'idle',
        party: { max_list_songs: 3 },
      };
    },
    refused: null,
    send: st.send,
  },
}));
vi.mock('@/app/queue/state.svelte', () => ({
  queue: {
    get left() {
      return st.left;
    },
  },
}));
vi.mock('@/app/queue/ordered.svelte', () => ({ ordered: { keep: true } }));
vi.mock('../import/store.svelte', () => ({ imports: { put: vi.fn(), lack: vi.fn() } }));
vi.mock('../import/allowed', () => ({ tooLong: (ms: number) => (ms > 600000 ? 'long' : null) }));
import { pick } from './pick.svelte';
const hit = (n: string, o: object = {}): SearchHit => ({
  platform: 'youtube',
  external_id: n,
  url: `https://y/${n}`,
  title: n,
  uploader: 'u',
  duration_ms: 1000,
  ...o,
});
const choose = (...n: string[]) => {
  for (const x of n) pick.toggle(pick.hits.find((h) => h.external_id === x)!);
};
beforeEach(async () => {
  Object.assign(st, { owner: false, left: null, queue: [] });
  st.send.mockReset();
  net.importBatch
    .mockReset()
    .mockImplementation(async (l: unknown[]) => l.map((_, i) => ({ id: `j${i}` })));
  net.resolveLinks
    .mockReset()
    .mockResolvedValue([
      hit('a'),
      hit('b', { song_id: 'B' }),
      hit('c'),
      hit('d'),
      hit('long', { duration_ms: 700000 }),
      hit('a'),
    ]);
  await pick.open(['https://l']);
});

test('songs over the limit cannot be chosen', () => {
  expect(pick.hits).toHaveLength(5);
  expect(pick.max).toBe(3);
  choose('a', 'b', 'c', 'd');
  expect([...pick.picked]).toEqual(['https://y/a', 'https://y/b', 'https://y/c']);
  expect(pick.full).toBe(true);
  choose('a', 'd');
  expect(pick.picked.has('https://y/d')).toBe(true);
  st.left = 1;
  expect(pick.max).toBe(1);
  st.owner = true;
  st.left = null;
  expect(pick.max).toBeNull();
});
test('songs that are too long or already waiting cannot be chosen', () => {
  st.queue = [
    {
      job_id: 'x',
      song: { id: 'x', source: { platform: 'youtube', url: 'https://y/a', external_id: null } },
    },
  ];
  choose('a', 'long');
  expect(pick.picked.size).toBe(0);
});
test('songs join the queue in the order of the list, library songs directly', async () => {
  choose('d', 'a', 'b');
  await pick.send();
  expect(
    net.importBatch.mock.calls.map((c) =>
      c[0].map((r: { source: { url: string } }) => r.source.url),
    ),
  ).toEqual([['https://y/a'], ['https://y/d']]);
  expect(net.importBatch.mock.calls[0][0][0]).toMatchObject({
    enqueue_room: 'r',
    temporary: true,
    mode: 'full',
    keep: true,
    shown_title: 'a',
    duration_ms: 1000,
  });
  expect(st.send).toHaveBeenCalledTimes(1);
  expect(st.send.mock.calls[0][0]).toMatchObject({ type: 'enqueue', song_id: 'B' });
  expect(pick.shown).toBe(false);
});
test('when part of the list fails, the rest stays chosen', async () => {
  net.importBatch.mockResolvedValueOnce([{ id: 'j' }]).mockRejectedValueOnce(new Error('x'));
  choose('a', 'b', 'c');
  await pick.send();
  expect(pick.shown).toBe(true);
  expect([...pick.picked]).toEqual(['https://y/c']);
  expect(pick.why).not.toBe('');
  expect(pick.phase).toBe('ready');
});
