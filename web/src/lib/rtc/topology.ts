import type { Member, Room } from '../api/types';
import { isPerformer, isTogether, onAir, performers, sides } from './delays';

export const isOnline = (room: Room | null | undefined) => !!room && !room.is_local;
const same = (a: Member, b: Member) => !!a.profile && a.profile.id === b.profile?.id;

/**
 * Which screen the phone microphone should connect to: a stage of the same account first, then the
 * room host, then any open stage.
 *  A local room recognizes only `stage`: guests cannot join as that kind but can as `singer`, and
 *  audio must not be handed to them. null without a stage.
 */
export function micTarget(room: Room, me: string): string | null {
  const self = room.members.find((m) => m.id === me),
    online = isOnline(room),
    stages = room.members
      .filter((m) => m.id !== me && isPerformer(m) && (online || m.kind === 'stage'))
      .sort((a, b) => a.order - b.order);
  const mine = self && stages.find((m) => same(m, self));
  // In an online room, someone else's stage should not receive this phone's audio, so it never
  // reaches a stranger.
  if (mine || online) return mine?.id ?? null;
  return (stages.find((m) => m.id === room.host) ?? stages[0])?.id ?? null;
}
export type Use = {
  /** Join the online call */
  call: boolean;
  /** Use this phone as the microphone */
  phoneMic: boolean;
  /** This is a playback screen and accepts phone microphones */
  stage: boolean;
};
/** Peers this client should actively connect to. */
export function wantedPeers(room: Room | null, me: string | null, use: Use): string[] {
  if (!room || !me) return [];
  const out = new Set<string>(),
    inCall = performers(room).map((m) => m.id);
  if (isTogether(room)) {
    const { singers, listeners } = sides(room);
    if (use.call)
      for (const id of singers.includes(me) ? listeners : listeners.includes(me) ? singers : [])
        out.add(id);
  } else if (use.call && room.mode !== 'local' && inCall.includes(me))
    for (const id of inCall) if (id !== me) out.add(id);
  if (use.phoneMic) {
    const to = micTarget(room, me);
    if (to) out.add(to);
  }
  return [...out];
}
/**
 * Whom the local microphone may be sent to. Only to those this client actively connects to: when a
 * stage accepts an incoming phone it only receives and does not send, or whoever connects would
 * hear the room.
 */
export function mayHear(room: Room | null, me: string | null, id: string, use: Use): boolean {
  if (!wantedPeers(room, me, use).includes(id)) return false;
  // A phone connecting to its own stage is unaffected; when singing together only those singing
  // send audio.
  return (
    !isTogether(room) ||
    (use.phoneMic && micTarget(room!, me!) === id) ||
    (onAir(room!) && sides(room!).singers.includes(me!))
  );
}
/**
 * Whether to accept a peer's connection request. Only accept someone in the same room, connected,
 * and who was supposed to connect to this client in the first place.
 */
export function accepts(room: Room | null, me: string | null, from: string, use: Use): boolean {
  const m = room?.members.find((x) => x.id === from);
  if (!room || !me || !m?.connected) return false;
  return (
    wantedPeers(room, me, use).includes(from) ||
    (use.stage && !isPerformer(m) && micTarget(room, from) === me)
  );
}
/** The call is full and there is no place for this client. */
export const isFull = (room: Room, me: string) =>
  isTogether(room)
    ? !!room.current && room.members.some((m) => m.id === me && isPerformer(m)) && !inside(room, me)
    : room.members.filter(isPerformer).length > performers(room).length &&
      !performers(room).some((m) => m.id === me);
/** Whether this client is in the call. */
export function inside(room: Room, me: string): boolean {
  if (!isTogether(room)) return performers(room).some((m) => m.id === me);
  const { singers, listeners } = sides(room);
  return singers.includes(me) || listeners.includes(me);
}
