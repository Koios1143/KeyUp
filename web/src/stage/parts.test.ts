import { describe, expect, it } from 'vitest';
import type { Chart, Member, Part, Profile, QueueItem, Room, SingerSlot } from '@/lib/api/types';
import { expectedNotes } from './engine/expected';
import { assignParts, giveMics, shareMic, type MicSlot } from './parts';

const who = (id: string) => ({ id, name: id }) as Profile,
  slot = (part: Part, id: string, o: Partial<SingerSlot> = {}): SingerSlot => ({
    part,
    profile: who(id),
    ...o,
  });
const item = (singers: SingerSlot[], parts = 1) =>
    ({ id: 'q', song: { parts }, singers }) as unknown as QueueItem,
  room = (mode: Room['mode'], members: string[] = []) =>
    ({
      mode,
      members: members.map(
        (id, order) =>
          ({ id, kind: 'singer', connected: true, mic: true, order, profile: who(id) }) as Member,
      ),
    }) as Room;
const mic = (
  index: number,
  id: string | null = null,
  profileId: string | null = null,
): MicSlot => ({ index, id, profileId });

describe('part assignment', () => {
  it('lets a single singer sing everything, even in a duet', () => {
    expect(assignParts(item([slot('b', 'x')], 2), room('local'))).toMatchObject([
      { part: 'b', scorePart: 'all' },
    ]);
  });
  it('gives unison singers their own colour', () => {
    expect(
      assignParts(item([slot('a', 'x'), slot('a', 'y'), slot('all', 'z')]), room('local')).map(
        (s) => [s.part, s.scorePart],
      ),
    ).toEqual([
      ['a', 'all'],
      ['b', 'all'],
      ['c', 'all'],
    ]);
  });
  it('keeps chart parts in duets', () => {
    expect(
      assignParts(item([slot('b', 'x'), slot('a', 'y')], 2), room('local')).map((s) => s.scorePart),
    ).toEqual(['b', 'a']);
  });
  it('uses the requester when nobody is chosen', () => {
    expect(assignParts({ ...item([]), requested_by: who('r') }, room('local'))[0].profile?.id).toBe(
      'r',
    );
  });
  it('follows member order in chain mode', () => {
    expect(
      assignParts(item([]), room('chain', ['m1', 'm2'])).map((s) => [
        s.memberId,
        s.part,
        s.scorePart,
      ]),
    ).toEqual([
      ['m1', 'a', 'all'],
      ['m2', 'b', 'all'],
    ]);
  });
  it('gives everybody their own lines in a relay, online too', () => {
    const l = [slot('b', 'x'), slot('a', 'y'), slot('e', 'z')];
    expect(assignParts(item(l), room('local'), true).map((s) => [s.part, s.scorePart])).toEqual([
      ['b', 'b'],
      ['a', 'a'],
      ['e', 'e'],
    ]);
    expect(
      assignParts(item(l), room('chain', ['m1', 'x']), true).map((s) => [s.profile?.id, s.part]),
    ).toEqual([
      ['x', 'b'],
      ['y', 'a'],
      ['z', 'e'],
    ]);
  });
});
describe('microphones', () => {
  const give = (cast: ReturnType<typeof assignParts>, mics: MicSlot[], phones: MicSlot[] = []) =>
    giveMics(cast, { online: false, me: null, mics, phones }).map((s) => s.mic ?? null);
  const two = assignParts(item([slot('a', 'x'), slot('b', 'y')]), room('local'));
  it('honours assignments before order', () => {
    expect(give(two, [mic(0, 'm0', 'y'), mic(1, 'm1')])).toEqual([1, 0]);
    expect(
      give(assignParts(item([slot('a', 'x', { mic_id: 'm1' }), slot('b', 'y')]), room('local')), [
        mic(0, 'm0'),
        mic(1, 'm1'),
      ]),
    ).toEqual([1, 0]);
  });
  it('prefers the phone of the singer', () => {
    expect(give(two, [mic(0)], [{ ...mic(8, null, 'y'), memberId: 'm' }])).toEqual([0, 8]);
  });
  it('does not score two people singing the same part from one microphone', () => {
    expect(give(two, [mic(0)])).toEqual([0, null]);
  });
  it('shares one microphone in a duet', () => {
    expect(
      give(assignParts(item([slot('a', 'x'), slot('b', 'y')], 2), room('local')), [mic(0)]),
    ).toEqual([0, 0]);
  });
  it('passes microphones around in a relay, but not a phone', () => {
    const c = assignParts(
      item([slot('a', 'x'), slot('b', 'y'), slot('c', 'z', { mic_id: 'm1' }), slot('d', 'w')]),
      room('local'),
      true,
    );
    expect(give(c, [mic(0, 'm0'), mic(1, 'm1')])).toEqual([0, 1, 1, 1]);
    expect(give(c, [mic(0, 'm0')], [{ ...mic(8, null, 'x'), memberId: 'm' }])).toEqual([
      8, 0, 0, 0,
    ]);
    expect(
      shareMic(c, { mics: [mic(0)], phones: [] }, true).map((s) => [s.mic, s.scorePart]),
    ).toEqual([
      [0, 'a'],
      [0, 'b'],
      [0, 'c'],
      [0, 'd'],
    ]);
  });
  it('sings online on the stage of the account, whichever device asked for the song', () => {
    const r = {
      mode: 'turns',
      members: [
        { id: 'phone', kind: 'remote' },
        { id: 'laptop', kind: 'singer' },
        { id: 'other', kind: 'singer', p: 'y' },
      ].map((m, order) => ({ ...m, connected: true, mic: false, order, profile: who(m.p ?? 'x') })),
    } as unknown as Room;
    const as = (me: string, slots: SingerSlot[], phones: MicSlot[] = []) =>
      giveMics(assignParts(item(slots), r), { online: true, me, mics: [mic(0)], phones }).map(
        (s) => [s.source, s.mic ?? null, s.memberId],
      );
    for (const member_id of ['phone', 'closed-tab', null])
      expect(as('laptop', [slot('a', 'x', { member_id })])).toEqual([['local', 0, 'laptop']]);
    expect(as('other', [slot('a', 'x', { member_id: 'phone' })])).toEqual([
      ['remote', null, 'laptop'],
    ]);
    expect(as('laptop', [slot('a', 'x', { member_id: 'phone' })], [mic(8, null, 'x')])).toEqual([
      ['local', 8, 'laptop'],
    ]);
  });
  it('marks other members as remote online', () => {
    expect(
      giveMics(assignParts(item([]), room('chain', ['m1', 'm2'])), {
        online: true,
        me: 'm2',
        mics: [mic(0)],
        phones: [],
      }).map((s) => s.source),
    ).toEqual(['remote', 'local']);
  });
});
describe('one microphone for everybody', () => {
  const cast = assignParts(item([slot('a', 'x'), slot('b', 'y')], 2), room('local'));
  it('gives all singers the same microphone and all lines', () => {
    expect(
      shareMic(cast, { mics: [mic(0), mic(1)], phones: [] }).map((s) => [
        s.part,
        s.mic,
        s.scorePart,
        s.source,
      ]),
    ).toEqual([
      ['a', 0, 'all', 'local'],
      ['b', 0, 'all', 'local'],
    ]);
  });
  it('takes a phone first, unless a microphone was chosen', () => {
    expect(shareMic(cast, { mics: [mic(0, 'm0')], phones: [mic(8)] })[1].mic).toBe(8);
    const picked = assignParts(
      item([slot('a', 'x'), slot('b', 'y', { mic_id: 'm0' })]),
      room('local'),
    );
    expect(shareMic(picked, { mics: [mic(0, 'm0')], phones: [mic(8)] }).map((s) => s.mic)).toEqual([
      0, 0,
    ]);
    expect(shareMic(cast, { mics: [], phones: [] })[0].source).toBe('none');
  });
  it('looks for the notes around the current time', () => {
    const n = (start_ms: number, end_ms: number, midi: number, part: Part) =>
        ({ start_ms, end_ms, midi, part, line: 0 }) as Chart['notes'][number],
      notes = [n(0, 1000, 60, 'a'), n(1000, 2000, 64, 'b'), n(3000, 4000, 67, 'a')];
    expect([...expectedNotes(notes, 1100, 'all', 2)]).toEqual([62, 66]);
    expect([...expectedNotes(notes, 1100, 'a', 0)]).toEqual([60]);
    expect([...expectedNotes(notes, 2500, 'all', 0)]).toEqual([]);
  });
});
