import { describe, expect, it } from 'vitest';
import type { Member, Room } from '@/lib/api/types';
import { permissions } from '@/pages/remote/permissions';
import { assignParts } from '@/stage/parts';
import { heardKey, nearest, shiftTo } from '@/stage/watch';
import { planFor, sides } from './delays';
import { accepts, inside, isFull, mayHear, wantedPeers, type Use } from './topology';

const mem = (id: string, more: Partial<Member> = {}) =>
  ({
    id,
    kind: 'singer',
    order: +id.slice(1),
    mic: true,
    connected: true,
    ready: false,
    watching: false,
    key: 0,
    profile: { id: `p-${id}`, role: 'member' },
    ...more,
  }) as unknown as Member;
/** s1 and s2 are singing, everyone else is watching. */
const mk = (members: Member[], singers: string[], o: Partial<Room> = {}) =>
  ({
    code: '482715',
    is_local: false,
    mode: 'together',
    phase: 'singing',
    host: 's1',
    members,
    current: {
      singers: singers.map((member_id, i) => ({ part: 'abcdefgh'[i], member_id })),
      song: { parts: 2 },
    },
    ...o,
  }) as unknown as Room;
const use: Use = { call: true, phoneMic: false, stage: true },
  room = mk([mem('s1'), mem('s2'), mem('w3'), mem('w4')], ['s1', 's2']);

describe('singing the same song at once', () => {
  it('connects singers with the people who watch, never with each other', () => {
    expect(sides(room)).toEqual({ singers: ['s1', 's2'], listeners: ['w3', 'w4'] });
    expect(wantedPeers(room, 's1', use)).toEqual(['w3', 'w4']);
    expect(wantedPeers(room, 'w3', use)).toEqual(['s1', 's2']);
    expect(accepts(room, 's1', 's2', use)).toBe(false);
  });
  it('sends a voice only from a singer, and only during the song', () => {
    expect(mayHear(room, 's1', 'w3', use)).toBe(true);
    expect(mayHear(room, 'w3', 's1', use)).toBe(false);
    for (const phase of ['ready', 'result', 'idle'] as const)
      expect(mayHear({ ...room, phase }, 's1', 'w3', use)).toBe(false);
  });
  it('lines up the voices for those who watch and keeps singers undisturbed', () => {
    const heard = [
      { id: 's1', delay: 0, latency: 40 },
      { id: 's2', delay: 0, latency: 110 },
    ];
    expect(planFor('together', 'w3', ['s1', 's2'], heard, true)).toEqual({
      delay: 110,
      voices: [
        { id: 's1', audible: true, pad: 70, late: 0 },
        { id: 's2', audible: true, pad: 0, late: 0 },
      ],
    });
    expect(planFor('together', 's1', ['s1', 's2'], [heard[1]], true)).toEqual({
      delay: 0,
      voices: [{ id: 's2', audible: false, pad: 0, late: 0 }],
    });
    expect(planFor('together', 'w3', ['s1'], heard, false).voices.every((v) => !v.audible)).toBe(
      true,
    );
  });
  it('limits how many listeners each singer has to send to', () => {
    const many = mk([mem('s1'), ...Array.from({ length: 9 }, (_, i) => mem(`w${i + 2}`))], ['s1']);
    expect(wantedPeers(many, 's1', use)).toHaveLength(6);
    expect(isFull(many, 'w10')).toBe(true);
    expect(isFull(many, 'w2')).toBe(false);
    expect(inside(many, 's1')).toBe(true);
  });
  it('lets everyone sing the whole song, also when it is a duet', () =>
    expect(assignParts(room.current!, room).map((s) => [s.part, s.scorePart, s.memberId])).toEqual([
      ['a', 'all', 's1'],
      ['b', 'all', 's2'],
    ]));
  it('leaves the shared controls to the host and the own key to everyone', () => {
    expect(permissions(room, 's2')).toMatchObject({
      adjust: false,
      disrupt: false,
      play: false,
      tune: true,
    });
    expect(permissions(room, 's1')).toMatchObject({ adjust: true, disrupt: true, tune: true });
  });
});
describe('watching singers with different keys', () => {
  const r = mk(
    [mem('s1', { key: -3 }), mem('s2', { key: 2 }), mem('s3', { key: -3 }), mem('s4', { key: 9 })],
    ['s1', 's2', 's3', 's4'],
  );
  it('plays the music in the key most of them use', () => {
    expect(heardKey(r, null)).toBe(-3);
    expect(heardKey(r, ['s2'])).toBe(2);
    expect(heardKey(r, ['s1', 's2'])).toBe(2);
    expect(heardKey(r, [])).toBe(-3);
  });
  it('moves the others the shortest way', () => {
    expect([nearest(12), nearest(-7), nearest(6), nearest(7)]).toEqual([0, 5, 6, -5]);
    expect(shiftTo(r, -3)).toEqual({ s2: -5 });
    expect(shiftTo(r, 2)).toEqual({ s1: 5, s3: 5, s4: 5 });
  });
});
