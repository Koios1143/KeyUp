import { describe, expect, it } from 'vitest';
import type { Member, Performance, Room } from '@/lib/api/types';
import { defaults } from './layout';
import { face, lineup, spectators, stateOf, unready } from './lobby';
import { board, ranked, standing } from './rank';

const who = (id: string, more: Partial<Member> = {}) =>
  ({
    id,
    kind: 'singer',
    profile: { id: `p-${more.profile?.id ?? id}`, name: id },
    connected: true,
    order: 0,
    ready: false,
    watching: false,
    loaded: 100,
    key: 0,
    ...more,
    ...(more.profile ? { profile: more.profile } : {}),
  }) as unknown as Member;
const room = (members: Member[], singers?: string[]) =>
  ({
    members,
    current: singers
      ? { singers: singers.map((member_id, i) => ({ part: 'abcd'[i], member_id })) }
      : null,
  }) as unknown as Room;

describe('waiting room', () => {
  it('counts a person with a computer and a phone once, and shows the computer', () => {
    const me = { id: 'x', name: 'x' } as Member['profile'],
      l = lineup(
        room([
          who('phone', { kind: 'remote', profile: me, order: 0 }),
          who('pc', { profile: me, order: 1 }),
          who('b', { order: 2 }),
        ]),
        false,
      );
    expect(l.map((p) => [p.member?.id, p.part])).toEqual([
      ['pc', 'a'],
      ['b', 'b'],
    ]);
  });
  it('leaves out people who watch or are gone, and lists the watchers', () => {
    const r = room([who('a'), who('w', { watching: true }), who('gone', { connected: false })]),
      l = lineup(r, false);
    expect(l.map((p) => p.member?.id)).toEqual(['a']);
    expect(spectators(r, l).map((m) => m.id)).toEqual(['w']);
  });
  it('follows the server once a song is waiting, also for someone who dropped out', () => {
    const l = lineup(room([who('a'), who('b')], ['b', 'z']), true);
    expect(l.map((p) => p.member?.id)).toEqual(['b', undefined]);
    expect(stateOf(l[1])).toBe('away');
  });
  it('names what somebody still has to do', () => {
    const s = (m: Partial<Member>) => stateOf({ part: 'a', member: who('a', m) });
    expect([
      s({}),
      s({ ready: true }),
      s({ loaded: 40, ready: true }),
      s({ kind: 'remote' }),
      s({ connected: false }),
    ]).toEqual(['not_ready', 'ready', 40, 'no_stage', 'away']);
  });
  it('does not wait for people who are gone', () =>
    expect(
      unready(
        lineup(
          room(
            [who('a', { ready: true }), who('b'), who('c', { connected: false })],
            ['a', 'b', 'c'],
          ),
          true,
        ),
      ).map((p) => p.member?.id),
    ).toEqual(['b']));
  it('writes one letter for a person without a picture', () =>
    expect([face('mika'), face(' 小雨'), face('')]).toEqual(['M', '小', '?']));
});
describe('ranking', () => {
  it('gives equal scores the same place', () =>
    expect(ranked([1, 3, 3, 2], (x) => x).map((e) => [e.x, e.rank])).toEqual([
      [3, 1],
      [3, 1],
      [2, 3],
      [1, 4],
    ]));
  it('says how far the next place is', () => {
    const v = (total: number) => ({ total }) as never,
      live = { a: v(80), b: v(91.24), c: v(85) };
    expect(standing(live, ['a', 'b', 'c'], 'a')).toEqual({ rank: 3, gap: 5 });
    expect(standing(live, ['a', 'b', 'c'], 'b')?.gap).toBeCloseTo(6.2);
    expect(standing(live, ['a'], 'a')).toBeNull();
  });
  it('skips takes without a score', () =>
    expect(
      board([
        { id: 'x', score: null },
        { id: 'y', score: { total: 5 } },
      ] as Performance[]).map((e) => e.x.id),
    ).toEqual(['y']));
  it('has room between the pitch and the words', () => {
    for (const portrait of [false, true])
      for (const raise of [false, true]) {
        const d = defaults({ portrait, raise, layout: 'karaoke', laneHeight: 0.27, board: true });
        expect(d.lyrics.y - d.lane.y - d.lane.h, `${portrait} ${raise}`).toBeGreaterThan(0.1);
      }
  });
});
