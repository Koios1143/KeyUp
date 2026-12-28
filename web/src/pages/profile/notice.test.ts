import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type { Badge, Profile } from '@/lib/api/types';
import { collect } from './notice';
const m = (who: string, id: string) => ({
    profile: { id: who } as Profile,
    badge: { id, name: id } as Badge,
  }),
  name = (b: Badge) => b.name;
beforeEach(() => {
  vi.useFakeTimers();
});
afterEach(() => {
  vi.useRealTimers();
});
it('joins badges of one performance into one notice, without repeats', () => {
  const show = vi.fn(),
    c = collect(show);
  for (const b of ['a', 'b', 'a']) c.add(m('me', b), 'me', false, name);
  expect(show).not.toHaveBeenCalled();
  vi.runAllTimers();
  expect(show.mock.calls).toEqual([[['a', 'b']]]);
  c.add(m('me', 'c'), 'me', false, name);
  vi.runAllTimers();
  expect(show).toHaveBeenLastCalledWith(['c']);
});
it('ignores other people, signed out users and the stage', () => {
  const show = vi.fn(),
    c = collect(show);
  c.add(m('x', 'a'), 'me', false, name);
  c.add(m('me', 'a'), null, false, name);
  c.add(m('me', 'a'), 'me', true, name);
  vi.runAllTimers();
  expect(show).not.toHaveBeenCalled();
});
