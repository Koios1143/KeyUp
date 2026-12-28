import { describe, expect, it } from 'vitest';
import type { Profile, QueueItem, Room, SingerSlot } from '@/lib/api/types';
import { alternate, assign, maxSingers, mayRecord, peopleOf, toggleSinger } from './queue';

const p = (id: string) => ({ id, name: id }) as Profile,
  slot = (part: SingerSlot['part'], id: string): SingerSlot => ({
    part,
    profile: p(id),
    mic_id: null,
    member_id: null,
  });
const L = (s: string) => [...s].map((c) => ({ background: c === 'b' }));
describe('relay', () => {
  it('gives lines out in turn, backing lines go with the line before', () => {
    expect(alternate(L('---b-'), ['a', 'c'])).toBe('acaac');
    expect(alternate(L('b--'), ['b', 'a'])).toBe('bba');
  });
  it('assigns the selected lines and their backing lines', () => {
    expect(assign('abab', L('-b--'), new Set([0, 3]), 'c')).toBe('ccac');
    expect(assign('abab', L('-b--'), new Set([0]), '*')).toBe('*bab');
  });
  it('allows eight people, and four together', () => {
    expect([maxSingers(true), maxSingers(false)]).toEqual([8, 4]);
    let l: SingerSlot[] = [];
    for (const id of 'uvwxyz') l = toggleSinger(l, p(id), null, 8) ?? l;
    expect(l.map((s) => s.part).join('')).toBe('abcdef');
    expect(toggleSinger(l.slice(0, 4), p('t'), null)).toBeNull();
  });
  it('keeps everybody else on their lines when one leaves', () => {
    const l = [slot('a', 'x'), slot('b', 'y'), slot('c', 'z')];
    expect(toggleSinger(l, p('y'), null, 8, true)!.map((s) => s.part)).toEqual(['a', 'c']);
    expect(toggleSinger(l, p('y'), null)!.map((s) => s.part)).toEqual(['a', 'b']);
  });
});
it('lists everybody once, without people who only watch', () => {
  const room = {
    members: [
      { id: 'm1', kind: 'stage', connected: true, profile: p('x') },
      { id: 'm2', kind: 'remote', connected: true, profile: p('x') },
      { id: 'm3', kind: 'viewer', connected: true, profile: p('v') },
      { id: 'm4', kind: 'remote', connected: false, profile: p('off') },
    ],
  } as unknown as Room;
  expect(peopleOf(room, [slot('a', 'old')], [p('guest')]).map((x) => [x.p.id, x.member])).toEqual([
    ['x', 'm1'],
    ['old', null],
    ['guest', null],
  ]);
});
it('lets anybody opt out, but only the person themselves opt back in', () => {
  const room = {
      is_local: true,
      members: [
        { id: 'tv', kind: 'stage', connected: true, profile: null },
        { id: 'ph', kind: 'remote', connected: true, profile: p('x') },
      ],
    } as unknown as Room,
    item = { singers: [slot('a', 'x'), slot('b', 'y')] } as QueueItem;
  expect(mayRecord(room, 'ph', item, 'x', 'x', true, true)).toBe(true);
  expect(mayRecord(room, 'ph', item, 'y', 'x', false, false)).toBe(true);
  expect(mayRecord(room, 'ph', item, 'y', 'x', false, true)).toBe(false);
  expect(mayRecord(room, 'ph', item, 'y', 'x', true, false)).toBe(false);
  expect(mayRecord(room, 'tv', item, 'y', undefined, true, false)).toBe(true);
  // x has their own phone
  expect(mayRecord(room, 'tv', item, 'x', undefined, true, false)).toBe(false);
});
