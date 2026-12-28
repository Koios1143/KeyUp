import { describe, expect, it } from 'vitest';
import type { Member, QueueItem, Room } from '@/lib/api/types';
import { opensStage, stageOn, startsNow } from './start';

const mem = (kind: Member['kind'], connected = true) => ({ id: kind, kind, connected }) as Member,
  song = {} as QueueItem;
const mk = (members: Member[], o: Partial<Room> = {}) =>
  ({ members, current: null, queue: [], ...o }) as unknown as Room;

describe('adding a song opens a stage here', () => {
  it('only when nothing plays or waits and no stage is connected', () => {
    expect(opensStage(mk([mem('remote')]), true)).toBe(true);
    expect(opensStage(mk([mem('remote'), mem('stage')]), true)).toBe(false);
    expect(opensStage(mk([mem('remote')], { current: song }), true)).toBe(false);
    expect(opensStage(mk([mem('remote')], { queue: [song] }), true)).toBe(false);
  });
  it('never on a phone', () => expect(opensStage(mk([mem('remote')]), false)).toBe(false));
  it('a stage that lost its connection does not count', () => {
    const r = mk([mem('stage', false)]);
    expect(stageOn(r)).toBe(false);
    expect(opensStage(r, true)).toBe(true);
  });
  it('online singers each open their own stage', () =>
    expect(opensStage(mk([mem('singer')]), true)).toBe(true));
  it('the button says start only when singing starts at once', () => {
    expect(startsNow(mk([mem('remote')]), true)).toBe(true);
    expect(startsNow(mk([mem('remote')]), false)).toBe(false);
    expect(startsNow(mk([mem('stage')]), false)).toBe(true);
    expect(startsNow(mk([mem('stage')], { queue: [song] }), true)).toBe(false);
  });
});
