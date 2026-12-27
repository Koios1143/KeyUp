import { isPerformer } from '@/lib/rtc/delays';
import { EACH } from '@/lib/take/plan';
import type { Member, Part, Room } from '@/lib/api/types';

export type Entrant = { member: Member | null; part: Part };
/** 要唱這首歌的人。準備中照伺服器的名單；還沒有歌時先列出不旁觀的人。同一個人開著電腦和手機只算一個。 */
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
/** 只看的人。用手機遙控、自己另外開著舞台的不重複列。 */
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
/** 一個人現在的狀態。數字是載入的百分比；按了準備但還沒載完也顯示載入中。 */
export function stateOf(p: Entrant): LobbyState {
  const m = p.member;
  if (!m || !m.connected) return 'away';
  if (!isPerformer(m)) return 'no_stage';
  if ((m.loaded ?? 0) < 100) return m.loaded ?? 0;
  return m.ready ? 'ready' : 'not_ready';
}
/** 還沒按準備的人。離線的不等。 */
export const unready = (l: Entrant[]) => l.filter((p) => p.member?.connected && !p.member.ready);
/** 沒有頭像時色塊上的字。 */
export const face = (name: string) => [...name.trim()][0]?.toUpperCase() ?? '?';
