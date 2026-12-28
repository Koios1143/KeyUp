import { describe, expect, it } from 'vitest';
import type {
  HistoryItem,
  Member,
  MicConfig,
  PartySettings,
  Profile,
  QueueItem,
  Room,
  SingerSlot,
} from '@/lib/api/types';
import {
  againKey,
  countAdded,
  leftMs,
  playMs,
  queueCan,
  putSinger,
  schedule,
  shareMic,
  sharesMic,
  swapMics,
  toggleSinger,
  whyText,
} from './queue';

const who = (id: string, role = 'member') => ({ id, name: id, role }) as Profile;
const item = (id: string, o: Partial<QueueItem> = {}, ms = 200000) =>
  ({
    id,
    song: { id: `s-${id}`, duration_ms: ms },
    requested_by: who('p1'),
    singers: [],
    key: 0,
    rate: 1,
    ...o,
  }) as unknown as QueueItem;
const party = (o: Partial<PartySettings> = {}) =>
  ({
    can_skip: 'members',
    can_insert: 'members',
    can_reorder: 'members',
    can_control: 'members',
    can_sing: 'everyone',
    can_clear: 'members',
    can_lock: 'members',
    can_once: 'everyone',
    can_import: 'members',
    ...o,
  }) as PartySettings;
const mem = (id: string, role: string, kind = 'remote') =>
  ({
    id,
    kind,
    order: 0,
    mic: false,
    connected: true,
    profile: who(`p-${id}`, role),
  }) as unknown as Member;
const mk = (o: Partial<Room> = {}) =>
  ({
    code: '4827',
    is_local: true,
    mode: 'local',
    phase: 'singing',
    host: 'm',
    members: [mem('m', 'member'), mem('g', 'guest'), mem('v', 'member', 'viewer')],
    queue: [],
    current: item('now'),
    queue_locked: false,
    party: party(),
    ...o,
  }) as unknown as Room;

describe('time estimates', () => {
  it('only the rate changes the length', () => {
    expect(playMs(item('a'))).toBe(200000);
    expect(playMs(item('a', { rate: 1.25 }))).toBe(160000);
  });
  it('adds what is left, the result screen and the countdown', () => {
    const p = schedule([item('a'), item('b')], 1000, 50000, 12000);
    expect(p.starts).toEqual({ a: 1000 + 50000 + 16000, b: 1000 + 50000 + 16000 + 200000 + 16000 });
    expect(p.end).toBe(p.starts.b + 200000);
    expect(p.total).toBe(400000);
  });
  it('no result screen when nothing is playing', () => {
    expect(schedule([item('a')], 0, 0, 12000).starts.a).toBe(4000);
    expect(schedule([], 5, 0).end).toBe(5);
  });
  it('time left of the current song', () => {
    expect(leftMs(mk(), 50000)).toBe(150000);
    expect(leftMs(mk({ current: item('n', { rate: 0.5 }) }), 100000)).toBe(200000);
    expect(leftMs(mk({ phase: 'result' }), 0)).toBe(0);
    expect(leftMs(mk(), 999999)).toBe(0);
    expect(leftMs(null, 0)).toBe(0);
  });
});
describe('singers', () => {
  const s = (id: string, part: string) => ({ part, profile: who(id) }) as SingerSlot;
  it('fills the first free part, keeps at least one, at most four', () => {
    expect(
      toggleSinger([s('x', 'b')], who('y'), 'm1')?.map((v) => [
        v.profile?.id,
        v.part,
        v.member_id ?? null,
      ]),
    ).toEqual([
      ['x', 'b', null],
      ['y', 'a', 'm1'],
    ]);
    expect(
      toggleSinger([s('x', 'a'), s('y', 'b')], who('x'), null)?.map((v) => v.profile?.id),
    ).toEqual(['y']);
    expect(toggleSinger([s('x', 'a')], who('x'), null)).toBeNull();
    expect(
      toggleSinger([s('x', 'a'), s('z', 'c'), s('y', 'b')], who('x'), null)?.map((v) => [
        v.profile?.id,
        v.part,
      ]),
    ).toEqual([
      ['z', 'b'],
      ['y', 'a'],
    ]);
    expect(
      toggleSinger(
        ['a', 'b', 'c', 'd'].map((p) => s(p, p)),
        who('z'),
        null,
      ),
    ).toBeNull();
    expect(toggleSinger([{ part: 'a' } as SingerSlot], who('y'), null)?.length).toBe(1);
  });
  it('hands a microphone to somebody else', () => {
    const mics = [
        { id: 'm1', device_id: 'usb', enabled: true },
        { id: 'm2', device_id: 'usb', enabled: true },
        { id: 'ph', device_id: 'external', enabled: true, profile_id: 'z' },
      ] as MicConfig[],
      on = (id: string, part: string, mic_id: string) => ({ ...s(id, part), mic_id }),
      show = (l: SingerSlot[] | null) =>
        l?.map((v) => `${v.profile?.id}-${v.part}-${v.mic_id ?? ''}`);
    expect(show(putSinger([on('x', 'a', 'm1')], 0, who('y'), null, mics))).toEqual(['y-a-m1']);
    expect(putSinger([on('x', 'a', 'm1')], 0, who('x'), null, mics)).toBeNull();
    const two = [on('x', 'a', 'm1'), on('y', 'b', 'm2')];
    expect(show(putSinger(two, 1, who('w'), null, mics))).toEqual(['x-a-m1', 'w-b-m2']);
    expect(show(putSinger(two, 0, who('y'), null, mics))).toEqual(['y-a-m1', 'x-b-m2']);
    expect(show(putSinger(two, 0, who('z'), null, mics))).toEqual(['z-a-', 'y-b-m2']);
    expect(show(putSinger([on('z', 'a', 'ph'), two[1]], 0, who('x'), null, mics))).toEqual([
      'x-a-',
      'y-b-m2',
    ]);
    expect(show(putSinger([on('x', 'a', 'm1')], 1, who('y'), null, mics))).toEqual([
      'x-a-m1',
      'y-b-',
    ]);
    expect(putSinger(two, 2, who('x'), null, mics)).toBeNull();
    expect(show(putSinger([], 0, who('x'), null, mics))).toEqual(['x-a-']);
    expect(show(swapMics(two, mics))).toEqual(['x-a-m2', 'y-b-m1']);
    expect(swapMics([on('z', 'a', 'ph'), two[1]], mics)).toBeNull();
    expect(swapMics([two[0]], mics)).toBeNull();
  });
  it('one microphone for everyone', () => {
    const mics = [
        { id: 'm0', enabled: false },
        { id: 'm1', enabled: true },
        { id: 'm2', enabled: true, profile_id: 'y' },
      ] as MicConfig[],
      two = [s('x', 'a'), s('y', 'b')],
      ids = (l: SingerSlot[] | null) => l?.map((v) => v.mic_id ?? null);
    expect(sharesMic(two)).toBe(false);
    expect(ids(shareMic(two, true, mics))).toEqual(['m2', 'm2']);
    expect(ids(shareMic([{ ...two[0], mic_id: 'm1' }, two[1]], true, mics))).toEqual(['m1', 'm1']);
    expect(shareMic(two, true, mics.slice(0, 1))).toBeNull();
    const on = shareMic(two, true, mics)!;
    expect(sharesMic(on)).toBe(true);
    expect(ids(toggleSinger(on, who('z'), null))).toEqual(['m2', 'm2', 'm2']);
    expect(ids(shareMic(on, false, mics))).toEqual(['m2', null]);
    expect(sharesMic(on.slice(0, 1))).toBe(false);
  });
  it('sing again keeps the key only for the same person', () => {
    const h = { item: item('a', { key: -3, singers: [s('x', 'a')] }) } as unknown as HistoryItem;
    expect(againKey(h, 'x')).toBe(-3);
    expect(againKey(h, 'y')).toBeNull();
    expect(againKey(h, undefined)).toBeNull();
  });
});
describe('permissions follow the party rules', () => {
  const mine = item('q', { requested_by: who('p-g', 'guest') }),
    theirs = item('q');
  const all = (o: Partial<Room>, me: string, online = true) => {
    const c = queueCan(mk(o), me, online);
    return [c.reorder, c.clear, c.lock, c.playNow, c.save, c.add, c.edit(theirs), c.remove(theirs)];
  };
  it('members can do everything by default', () => {
    expect(all({ queue_locked: true }, 'm')).toEqual(Array(8).fill(null));
  });
  it('guests by default', () => {
    expect(all({}, 'g')).toEqual([
      'reorder',
      'clear',
      'lock',
      'insert',
      'save',
      null,
      'item',
      'remove',
    ]);
    const c = queueCan(mk({ queue_locked: true }), 'g', true);
    expect([c.add, c.edit(mine), c.remove(mine)]).toEqual(['locked', null, null]);
  });
  it('each rule stands alone, for members too', () => {
    const p = party({ can_reorder: 'owner', can_clear: 'owner', can_control: 'owner' });
    expect(all({ party: p }, 'm')).toEqual([
      'reorder',
      'clear',
      null,
      null,
      null,
      null,
      'item',
      'remove',
    ]);
    expect(all({ party: party({ can_lock: 'owner' }), queue_locked: true }, 'm')[5]).toBe('locked');
    expect(all({ party: p, members: [mem('m', 'owner')] }, 'm')).toEqual(Array(8).fill(null));
  });
  it('open rules, but skipping someone needs its own permission', () => {
    const p = party({ can_insert: 'everyone', can_reorder: 'everyone' }),
      now = (o: Partial<Room>) => queueCan(mk({ party: p, ...o }), 'g', true).playNow;
    expect(queueCan(mk({ party: p }), 'g', true).reorder).toBeNull();
    expect([
      now({}),
      now({ phase: 'result' }),
      now({ phase: 'idle', current: null }),
      now({ party: { ...p, can_skip: 'everyone' } }),
    ]).toEqual(['skip', 'skip', null, null]);
    expect(
      queueCan(mk({ party: party({ can_lock: 'everyone' }), queue_locked: true }), 'g', true),
    ).toMatchObject({ lock: null, add: 'locked' });
  });
  it('viewer, offline and servers without party rules', () => {
    expect(queueCan(mk(), 'v', true)).toMatchObject({
      view: 'viewer',
      reorder: 'viewer',
      add: 'viewer',
    });
    expect(queueCan(mk(), 'm', false).clear).toBe('offline');
    expect(queueCan(null, 'm', true).add).toBe('offline');
    expect(queueCan(mk({ party: undefined }), 'g', true).reorder).toBe('reorder');
  });
  it('the reason names who may do it', () => {
    expect(whyText('insert', mk())).toBe('插播限成員使用。');
    expect(whyText('reorder', mk({ party: party({ can_reorder: 'owner' }) }))).toBe(
      '調整順序限擁有者使用。',
    );
  });
});
it('counts songs added by a batch, including one that already started', () => {
  expect(
    countAdded(new Set(['a']), mk({ current: item('b'), queue: [item('a'), item('c')] })),
  ).toBe(2);
});
