import type { Room } from '@/lib/api/types';

type R = Pick<Room, 'members' | 'current' | 'queue'> | null;
/**
 * A main screen is connected in the room. Singers in an online room each open their own stage,
 * which does not count.
 */
export const stageOn = (r: R) => !!r?.members.some((m) => m.connected && m.kind === 'stage');
/** No song is playing and none is queued. */
export const idle = (r: R) => !r?.current && !r?.queue.length;
/**
 * Whether this device should open the stage after requesting a song. Not when a main screen already
 * exists, otherwise the same song would play twice. Phones are only remotes.
 */
export const opensStage = (r: R, wide: boolean) => wide && idle(r) && !stageOn(r);
/**
 * Pressing starts singing right away instead of adding to the queue. Decides whether the button
 * reads "Start singing" or "Request".
 */
export const startsNow = (r: R, wide: boolean) => idle(r) && (stageOn(r) || wide);
