import type { Member, Room } from '@/lib/api/types';
import { performers } from '@/lib/rtc/delays';

/**
 * Position in the call list → the position `set_member.order` on the server expects (index among
 * all members in order, with the moved one removed).
 */
export function serverIndex(room: Room, id: string, to: number): number {
  const all = room.members.filter((m) => m.id !== id).sort((a, b) => a.order - b.order),
    list = performers(room).filter((m) => m.id !== id);
  if (!list.length) return all.length;
  return to < list.length
    ? all.indexOf(all.find((m) => m.id === list[to].id)!)
    : all.indexOf(all.find((m) => m.id === list[list.length - 1].id)!) + 1;
}
/**
 * Each singer's estimated backing track delay, computed as the server does: the sum of the delays
 * of all earlier legs.
 */
export function chainDelays(list: Member[], fallback = 120): number[] {
  let d = 0;
  return list.map((m, i) => (d += i ? (m.latency_ms ?? fallback) : 0));
}
