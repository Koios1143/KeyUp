import { isPerformer } from '@/lib/rtc/delays';
import { EACH } from '@/lib/take/plan';
import type { Member, Part, Room } from '@/lib/api/types';

export type Entrant = { member: Member | null; part: Part };
/**
 * The people who will sing this song. While preparing, use the server's list; with no song yet,
 * list those not watching. The same person with a computer and a phone open counts once.
 */
export function lineup(room: Room, ready: boolean): Entrant[] {
  if (ready && room.current)
    return room.current.singers.map((s) => ({
      part: s.part,
      member: room.members.find((m) => m.id === s.member_id) ?? null,
    }));
  const seen = new Set<string>(),
    l = room.members
      .filter((m) => m.connected && !m.watching && m.kind !== 'viewer')
      .sort((a, b) => Number(isPerformer(b)) - Number(isPerformer(a)) || a.order - b.order)
      .filter((m) => !m.profile || (!seen.has(m.profile.id) && !!seen.add(m.profile.id)));
  return l
    .sort((a, b) => a.order - b.order)
    .slice(0, EACH.length)
    .map((member, i) => ({ member, part: EACH[i] }));
}
/**
 * Those only watching. Someone using a phone as remote with a stage open separately is not listed
 * twice.
 */
export function spectators(room: Room, singers: Entrant[]): Member[] {
  const in_ = new Set(singers.map((s) => s.member?.id)),
    who = new Set(singers.map((s) => s.member?.profile?.id).filter(Boolean)),
    seen = new Set<string>();
  return room.members.filter(
    (m) =>
      m.connected &&
      !in_.has(m.id) &&
      !(m.profile && (who.has(m.profile.id) || seen.has(m.profile.id))) &&
      (!m.profile || !!seen.add(m.profile.id)),
  );
}
export type LobbyState = 'ready' | 'not_ready' | 'away' | 'no_stage' | number;
/**
 * A person's current state. A number is the loading percentage; someone who pressed ready but has
 * not finished loading is also shown as loading.
 */
export function stateOf(p: Entrant): LobbyState {
  const m = p.member;
  if (!m || !m.connected) return 'away';
  if (!isPerformer(m)) return 'no_stage';
  if ((m.loaded ?? 0) < 100) return m.loaded ?? 0;
  return m.ready ? 'ready' : 'not_ready';
}
/** People who have not pressed ready. Do not wait for those offline. */
export const unready = (l: Entrant[]) => l.filter((p) => p.member?.connected && !p.member.ready);
/** The character on the color block when there is no avatar. */
export const face = (name: string) => [...name.trim()][0]?.toUpperCase() ?? '?';
