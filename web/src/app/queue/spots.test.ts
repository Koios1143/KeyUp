import { expect, test } from 'vitest';
import type { ImportJob, Profile, QueueItem, Room, SearchHit } from '@/lib/api/types';
import { isHit, leftFor, spotIn, statusOf, upNext } from './spots';

const item = (id: string, o: Partial<QueueItem> = {}, song: object = {}) =>
  ({
    id,
    job_id: null,
    keep: false,
    requested_by: { id: 'me' },
    singers: [],
    ...o,
    song: {
      id: `s-${id}`,
      mode: 'full',
      hide_lyrics: false,
      source: { platform: 'youtube', url: null, external_id: null },
      readiness: { lyrics: true },
      quality: { needs_review: false, origin: 'qq' },
      ...song,
    },
  }) as unknown as QueueItem;
const job = (o: Partial<ImportJob> = {}) =>
  ({
    id: 'j',
    song_id: null,
    state: 'running',
    mode: 'full',
    progress: 0.3,
    eta_ms: 70_000,
    stages: [],
    ...o,
  }) as unknown as ImportJob;
const hit = (o: Partial<SearchHit> = {}) =>
  ({
    platform: 'youtube',
    external_id: 'abc',
    url: 'https://www.youtube.com/watch?v=abc',
    title: 't',
    uploader: 'u',
    ...o,
  }) as SearchHit;

test('songs that are not ready are passed over', () => {
  expect(upNext([item('a', { job_id: 'j' }), item('b')])?.id).toBe('b');
  expect(upNext([item('a', { job_id: 'j' })])).toBeUndefined();
});
test('a search result is found in the queue by address, by its number on the site, or by its job', () => {
  expect(
    isHit(
      item(
        'a',
        {},
        { source: { platform: 'youtube', url: 'https://youtu.be/abc?si=1', external_id: 'abc' } },
      ),
      hit(),
    ),
  ).toBe(true);
  expect(
    isHit(
      item('a', {}, { source: { platform: 'bilibili', url: null, external_id: 'abc' } }),
      hit(),
    ),
  ).toBe(false);
  expect(isHit(item('a', { job_id: 'j' }), hit({ external_id: '' }), job())).toBe(true);
  expect(isHit(item('a'), hit({ song_id: 's-a' }))).toBe(true);
  expect(isHit(item('a'), hit())).toBe(false);
});
test('the song being sung is number 0, unless its result is already shown', () => {
  const r = {
      current: item('a'),
      queue: [item('b'), item('c')],
      phase: 'singing',
    } as unknown as Room,
    at = (id: string, phase = r.phase) => spotIn({ ...r, phase }, (q) => q.id === id)?.at;
  expect([at('a'), at('b'), at('c'), at('x')]).toEqual([0, 1, 2, undefined]);
  expect(at('a', 'result')).toBeUndefined();
});
test('what a song in the queue is waiting for', () => {
  const s = (q: QueueItem, j?: ImportJob) => {
    const { kind, mins } = statusOf(q, j);
    return mins ? `${kind} ${mins}` : kind;
  };
  expect(s(item('a', { job_id: 'j' }), job())).toBe('preparing 1');
  expect(s(item('a', { job_id: 'j' }))).toBe('preparing');
  expect(s(item('a', { job_id: 'j' }), job({ state: 'failed' }))).toBe('failed');
  // Ready to sing once separated; lyrics still being checked
  expect(
    s(item('a'), job({ song_id: 's-a', stages: [{ stage: 'separate', state: 'done' }] as never })),
  ).toBe('checking');
  expect(s(item('a'))).toBe('checked');
  expect(s(item('a', {}, { mode: 'simple' }))).toBe('ready');
  expect(s(item('a', {}, { quality: { needs_review: false, origin: 'model' } }))).toBe('ready');
  expect(s(item('a', {}, { quality: { needs_review: true, origin: 'qq' } }))).toBe('unsure');
  expect(
    s(item('a', {}, { hide_lyrics: true, quality: { needs_review: true, origin: 'qq' } })),
  ).toBe('hidden');
  expect(s(item('a', {}, { readiness: { lyrics: false } }))).toBe('no_lyrics');
});
test('how many more songs someone can add', () => {
  const r = (n: number, max_queue: number | null, max_per_person: number | null) => ({
      queue: Array.from({ length: n }, (_, i) =>
        item(`${i}`, { requested_by: { id: i % 2 ? 'me' : 'other' } as Profile }),
      ),
      party: { max_queue, max_per_person },
    }),
    me = (o: Partial<Profile> = {}) => ({ id: 'me', role: 'member', ...o }) as Profile;
  expect(leftFor(r(4, 20, 5), me(), false)).toBe(3);
  expect(leftFor(r(18, 20, null), me(), false)).toBe(2);
  expect(leftFor(r(4, null, null), me(), false)).toBeNull();
  expect(leftFor(r(30, 20, 5), me(), false)).toBe(0);
  expect(leftFor(r(4, 20, 1), me({ role: 'owner' }), false)).toBeNull();
  expect(leftFor(r(4, 20, 1), null, true)).toBeNull();
  // The personal limit replaces the general rule; 0 means unlimited, but the whole queue limit
  // still applies
  expect(leftFor(r(4, 20, 2), me({ queue_limit: 6 }), false)).toBe(4);
  expect(leftFor(r(4, 20, 2), me({ queue_limit: 0 }), false)).toBe(16);
  expect(leftFor(r(4, 20, 2), me({ role: 'guest', queue_limit: 6 }), false)).toBe(0);
});
