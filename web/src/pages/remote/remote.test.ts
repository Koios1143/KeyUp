import { describe, expect, it } from 'vitest';
import type { Chart, Member, QueueItem, Room } from '@/lib/api/types';
import { chainDelays, serverIndex } from '../room/order';
import { inviteUrl, mayRenew, readCode } from '../room/invite';
import { currentLine, readable, untimed } from './lines';
import { steady } from './playhead.svelte';
import { holders } from './mics';
import { canReact, permissions, reactionLevel } from './permissions';

const who = (id: string, role: string) => ({ id, name: id, role }) as Member['profile'];
const mem = (id: string, kind: Member['kind'], role: string, order = 0): Member => ({
  id,
  kind,
  order,
  mic: true,
  connected: true,
  profile: who(`p-${id}`, role),
  latency_ms: null,
  ready: false,
  watching: false,
});
const item = (by: string) =>
  ({ id: 'q', requested_by: who(`p-${by}`, 'guest'), singers: [] }) as unknown as QueueItem;
const mk = (code: string, members: Member[], o: Partial<Room> = {}) =>
  ({
    code,
    is_local: code.length === 4,
    members,
    host: 'h',
    current: item('nobody'),
    mode: 'chain',
    ...o,
  }) as unknown as Room;

describe('reactions', () => {
  const at = (phase: Room['phase'], reactions: boolean | undefined, level?: string) =>
    mk('4827', [], {
      phase,
      current: { ...item('a'), reactions } as QueueItem,
      party: { reactions: level } as unknown as Room['party'],
    });
  it('the host can switch them off for everybody', () => {
    expect(
      (['off', 'float', 'full'] as const).map((l) => canReact(at('singing', true, l))),
    ).toEqual([false, true, true]);
    expect(canReact(at('idle', true, 'off'))).toBe(false);
  });
  it('a singer switches them off only while their song is on', () =>
    expect(
      (['ready', 'singing', 'result', 'idle'] as const).map((p) => canReact(at(p, false, 'full'))),
    ).toEqual([false, false, true, true]));
  it('an older server allows them', () => {
    expect(reactionLevel(at('singing', undefined))).toBe('full');
    expect(canReact(at('singing', undefined))).toBe(true);
    expect(canReact(null)).toBe(false);
  });
});
describe('permissions mirror the server', () => {
  const m = [
    mem('h', 'stage', 'guest'),
    mem('g', 'remote', 'guest'),
    mem('u', 'remote', 'member'),
    mem('v', 'viewer', 'owner'),
  ];
  it('guest', () => {
    const c = permissions(mk('4827', m), 'g');
    expect(c).toMatchObject({ control: true, disrupt: false, manage: false });
    expect(c.remove(item('g'))).toBe(true);
    expect(c.remove(item('u'))).toBe(false);
    expect(
      permissions(mk('4827', m, { party: { can_skip: 'everyone' } as Room['party'] }), 'g').disrupt,
    ).toBe(true);
    expect(permissions(mk('4827', m, { current: item('g') }), 'g').disrupt).toBe(true);
  });
  it('member, stage, viewer, stranger', () => {
    expect(permissions(mk('4827', m), 'u')).toMatchObject({
      disrupt: true,
      manage: true,
      admin: true,
    });
    expect(permissions(mk('4827', m), 'h').manage).toBe(true);
    expect(permissions(mk('4827', m), 'v').control).toBe(false);
    expect(permissions(mk('4827', m), 'zz').control).toBe(false);
  });
  it('a member at the stage has the rights of a member, an unattended stage is the host', () => {
    const l = [
        mem('s', 'stage', 'guest'),
        mem('t', 'stage', 'member'),
        mem('o', 'remote', 'owner'),
      ],
      p = { can_skip: 'owner', can_control: 'owner' } as Room['party'],
      c = (me: string) => {
        const x = permissions(mk('4827', l, { party: p }), me);
        return [x.disrupt, x.adjust];
      };
    expect([c('s'), c('t'), c('o')]).toEqual([
      [true, true],
      [false, false],
      [true, true],
    ]);
  });
  it('online: only host or owner is admin', () => {
    expect(permissions(mk('583021', m), 'u')).toMatchObject({ manage: true, admin: false });
    expect(permissions(mk('583021', m, { host: 'g' }), 'g')).toMatchObject({
      manage: true,
      admin: true,
    });
  });
  it('guests adjust only their own song unless the party rule allows it', () => {
    const adjust = (o: Partial<Room>, me = 'g') => permissions(mk('4827', m, o), me).adjust;
    expect(adjust({})).toBe(false);
    expect(adjust({ current: item('g') })).toBe(true);
    expect(adjust({ party: { can_control: 'everyone' } as Room['party'] })).toBe(true);
    expect([adjust({}, 'u'), adjust({}, 'h'), adjust({}, 'v')]).toEqual([true, true, false]);
  });
  it('play depends on the phase: ready changes the song, result skips someone else', () => {
    const play = (phase: string, o: Partial<Room> = {}, me = 'g', skip = false) =>
        permissions(
          mk('4827', m, {
            phase: phase as Room['phase'],
            ...o,
            party: { ...o.party, ...(skip ? { can_skip: 'everyone' } : {}) } as Room['party'],
          }),
          me,
        ).play,
      open = { party: { can_control: 'everyone' } as Room['party'] };
    expect(['idle', 'singing', 'ready', 'result'].map((x) => play(x))).toEqual([
      true,
      false,
      false,
      false,
    ]);
    expect(play('ready', open)).toBe(true);
    expect(play('result', open)).toBe(false);
    expect(play('result', {}, 'g', true)).toBe(true);
    expect(play('ready', {}, 'g', true)).toBe(false);
    expect(['ready', 'result'].map((x) => play(x, { current: item('g') }))).toEqual([true, true]);
    expect(['idle', 'result'].map((x) => play(x, open, 'v', true))).toEqual([false, false]);
  });
  it('a performer changes only their own turn, and only between songs', () => {
    const l = [
        mem('h', 'singer', 'member'),
        mem('a', 'singer', 'member', 1),
        mem('b', 'singer', 'member', 2),
        mem('r', 'remote', 'member', 3),
        mem('v', 'viewer', 'member', 4),
      ],
      can = (me: string, who: string, phase: string) =>
        permissions(mk('583021', l, { phase: phase as Room['phase'] }), me).order(
          l.find((x) => x.id === who)!,
        );
    expect(['idle', 'ready', 'singing', 'result'].map((x) => can('a', 'a', x))).toEqual([
      true,
      false,
      false,
      true,
    ]);
    expect(can('a', 'b', 'idle')).toBe(false);
    expect(can('r', 'r', 'idle')).toBe(false);
    expect(can('v', 'v', 'idle')).toBe(false);
    expect(can('h', 'b', 'singing')).toBe(true);
  });
  it('a new room code is for the local room, by members or on the host itself', () => {
    const at = (code: string, role: string | null, host = '192.168.1.20') =>
      mayRenew(mk(code, m), role ? who('x', role)! : undefined, host);
    expect([
      at('4827', 'owner'),
      at('4827', 'member'),
      at('4827', 'guest'),
      at('4827', null),
      at('4827', null, 'localhost'),
      at('583021', 'owner'),
    ]).toEqual([true, true, false, false, true, false]);
  });
  it('closing a room and removing people', () => {
    const who = (r: Room, me: string) =>
        r.members.filter(permissions(r, me).expel).map((x) => x.id),
      on = mk('583021', m, { host: 'g' }),
      home = mk('4827', m, { host: 'h' });
    expect(permissions(on, 'g').close).toBe(true);
    expect(permissions(on, 'u').close).toBe(false);
    expect(permissions(home, 'h').close).toBe(false);
    expect(who(on, 'g')).toEqual(['u']);
    expect(who(on, 'u')).toEqual([]);
    expect(who(home, 'u')).toEqual([]);
    expect(who(home, 'h')).not.toContain('h');
  });
});
describe('lyrics', () => {
  const line = (id: string, start: number, bg = false) => ({
    id,
    start_ms: start,
    end_ms: start + 1000,
    background: bg,
    tokens: [{ text: id, start_ms: start, end_ms: start + 1000 }],
  });
  it('does not go back a little while the clock is corrected', () => {
    expect(steady(5000, 4700, true)).toBe(5000);
    expect(steady(5000, 4700, false)).toBe(4700);
    expect(steady(5000, 4000, true)).toBe(4000);
    expect(steady(5000, 5040, true)).toBe(5040);
    expect(steady(5000, 5005, true)).toBe(5000);
  });
  it('filters, shifts and finds the line', () => {
    const l = readable({
      offset_ms: 100,
      lines: [line('b', 5000), line('x', 1000, true), line('a', 2000)],
    } as unknown as Chart);
    expect(l.map((x) => [x.id, x.start_ms, x.tokens[0].start_ms])).toEqual([
      ['a', 2100, 2100],
      ['b', 5100, 5100],
    ]);
    expect([0, 1849, 1850, 4849, 4850, 9e5].map((t) => currentLine(l, t))).toEqual([
      -1, -1, 0, 0, 1, 1,
    ]);
    expect(readable([] as unknown as Chart)).toEqual([]);
  });
});
describe('untimed lyrics', () => {
  it('is only plain text', () => {
    const l = (a: number, b: number) => ({ start_ms: a, end_ms: b });
    expect(untimed([l(0, 0), l(0, 0)])).toBe(true);
    expect(untimed([l(0, 0)])).toBe(true);
    expect(untimed([l(0, 900)])).toBe(false);
    expect(untimed([l(0, 5), l(9, 12)])).toBe(false);
    expect(untimed([])).toBe(false);
  });
});
describe('microphones', () => {
  const g = mem('g', 'remote', 'guest'),
    u = mem('u', 'remote', 'member'),
    mics = [
      ['m1', null],
      ['m2', null],
      ['m3', 'p-u'],
      ['m4', null],
    ].map(([id, profile_id], i) => ({ id, profile_id, enabled: i !== 3 })),
    r = mk('4827', [g, u], {
      mics,
      current: { singers: [{ part: 'a', profile: g.profile, mic_id: 'm2' }] },
    } as unknown as Partial<Room>);
  it('a guest sees their own first and free ones, never someone else’s', () => {
    expect(
      holders(r, g, { control: true, manage: false }).map((x) => [x.mic.id, x.mine, x.can]),
    ).toEqual([
      ['m2', true, true],
      ['m1', false, false],
    ]);
  });
  it('a member can adjust every enabled one', () => {
    const l = holders(r, u, { control: true, manage: true });
    expect(l.map((x) => [x.mic.id, x.who?.id, x.can])).toEqual([
      ['m3', 'p-u', true],
      ['m1', undefined, true],
      ['m2', 'p-g', true],
    ]);
    expect(holders(r, u, { control: false, manage: false })).toEqual([]);
  });
});
describe('room helpers', () => {
  const info = {
      urls: ['http://127.0.0.1:7800', 'http://192.168.1.20:7800'],
      secure_urls: ['https://192.168.1.20:7843'],
    },
    at = (u: string) => {
      const x = new URL(u);
      return { origin: x.origin, hostname: x.hostname, protocol: x.protocol };
    };
  it('invite address', () => {
    const l = mk('4827', []),
      o = mk('583021', []);
    expect(inviteUrl(l, info, at('http://127.0.0.1:7800'))).toMatchObject({
      url: 'http://192.168.1.20:7800/r/4827',
      onlyHere: false,
    });
    expect(inviteUrl(o, info, at('http://127.0.0.1:7800')).url).toBe(
      'https://192.168.1.20:7843/r/583021',
    );
    expect(inviteUrl(o, info, at('https://sing.example.com')).url).toBe(
      'https://sing.example.com/r/583021',
    );
    expect(
      inviteUrl(l, { urls: ['http://127.0.0.1:1'], secure_urls: [] }, at('http://localhost:1'))
        .onlyHere,
    ).toBe(true);
  });
  it('reads codes', () => {
    expect(readCode(' 58 30-21 ')).toBe('583021');
    expect(readCode('https://x/r/4827?mic=1#n=a')).toBe('4827');
  });
  it('chain order counts every member the way the server does', () => {
    const r = mk('583021', [
      mem('a', 'singer', 'member', 0),
      mem('z', 'remote', 'member', 1),
      mem('b', 'singer', 'member', 2),
      mem('c', 'singer', 'member', 3),
    ]);
    const apply = (id: string, to: number) => {
      const l = r.members.filter((x) => x.id !== id);
      l.splice(
        serverIndex(r, id, to),
        0,
        r.members.find((x) => x.id === id)!,
      );
      return l
        .filter((x) => x.kind === 'singer')
        .map((x) => x.id)
        .join('');
    };
    expect(apply('c', 0)).toBe('cab');
    expect(apply('a', 1)).toBe('bac');
    expect(apply('a', 2)).toBe('bca');
    expect(apply('c', 1)).toBe('acb');
    expect(
      chainDelays([{ latency_ms: 50 }, { latency_ms: 70 }, { latency_ms: null }] as Member[]),
    ).toEqual([0, 70, 190]);
  });
});
