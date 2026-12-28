import { expect, it } from 'vitest';
import type { QueueItem, Room } from '@/lib/api';
import { recorded } from './recorded';

const who = (id: string | null, mic_id: string | null) => ({
    part: 'a',
    profile: id && { id },
    mic_id,
  }),
  HOST = { host: true, native: true };
const room = (o: object = {}) =>
  ({
    phase: 'singing',
    is_local: true,
    shared_mic: false,
    party: { keep_requests: false },
    ...o,
  }) as unknown as Room;
const item = (singers: object[], o: object = {}) =>
  ({
    record: true,
    unrecorded: [],
    song: { temporary: false },
    singers,
    ...o,
  }) as unknown as QueueItem;
const ids = (...a: Parameters<typeof recorded>) => [...recorded(...a)];

it('marks only people who are really recorded', () => {
  const two = [who('a', '1'), who('b', '2')];
  expect(ids(room(), item(two), HOST)).toEqual(['a', 'b']);
  expect(ids(room(), item(two, { unrecorded: ['b'] }), HOST)).toEqual(['a']);
  expect(ids(room(), item([who('a', '1'), who(null, '2')]), HOST)).toEqual(['a']);
});
it('shows nothing when one shared microphone also hears someone who refused', () => {
  expect(ids(room(), item([who('a', '1'), who('b', '1')], { unrecorded: ['b'] }), HOST)).toEqual(
    [],
  );
  expect(
    ids(
      room({ shared_mic: true }),
      item([who('a', '1'), who('b', '2')], { unrecorded: ['b'] }),
      HOST,
    ),
  ).toEqual([]);
  expect(ids(room(), item([who('a', '1'), who(null, null)]), HOST)).toEqual([]);
});
it('shows nothing when no recording will be kept', () => {
  const one = [who('a', '1')];
  expect(ids(room(), item(one), { host: false, native: true })).toEqual([]);
  expect(ids(room(), item(one, { record: false }), HOST)).toEqual([]);
  expect(ids(room({ phase: 'ready' }), item(one), HOST)).toEqual([]);
  expect(ids(room(), item(one, { song: { temporary: true } }), HOST)).toEqual([]);
  expect(
    ids(room({ party: { keep_requests: true } }), item(one, { song: { temporary: true } }), HOST),
  ).toEqual(['a']);
  expect(ids(room(), item([who('a', null)]), HOST)).toEqual([]);
  expect(ids(room(), item([who('a', null)]), { host: true, native: false })).toEqual(['a']);
});
