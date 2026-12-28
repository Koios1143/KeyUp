import { expect, it, vi } from 'vitest';
import type { Performance } from '@/lib/api';

const list = vi.hoisted(() => ({ now: [] as unknown[] }));
vi.mock('@/lib/api', () => ({ api: { performances: vi.fn(async () => list.now) } }));
vi.mock('@/lib/state/session.svelte', () => ({ session: { me: { profile: { id: 'me' } } } }));
const { mine } = await import('./best.svelte');
const sang = (song_id: string, key: number, sung_at: number, total: number | null = null) =>
  ({
    id: `${song_id}${sung_at}`,
    song_id,
    key,
    sung_at,
    score: total === null ? null : { total },
  }) as unknown as Performance;

it('knows the key of the last time, not of the best score', async () => {
  list.now = [
    sang('x', -2, 100, 95),
    sang('x', 3, 300, 60),
    sang('x', 0, 200, 80),
    sang('y', 0, 50),
  ];
  await mine.load();
  expect([mine.key.get('x'), mine.key.get('y'), mine.key.get('z')]).toEqual([3, 0, undefined]);
  expect(mine.best.get('x')?.key).toBe(-2);
});
