import type { Member, Room } from '../api/types';
import { isPerformer, performers } from './delays';

export const isOnline = (room: Room | null | undefined) => !!room && !room.is_local;
const same = (a: Member, b: Member) => !!a.profile && a.profile.id === b.profile?.id;

/** 手機麥克風要接到哪個畫面：同一帳號的舞台優先，其次是主持人，再來是任何開著的舞台。
 *  本機房間只認 `stage`：訪客不能用這個身分加入，但能用 `singer`，不能把聲音交給他。沒有舞台就是 null。 */
export function micTarget(room: Room, me: string): string | null {
  const self = room.members.find((m) => m.id === me), online = isOnline(room), stages = room.members.filter((m) => m.id !== me && isPerformer(m) && (online || m.kind === 'stage')).sort((a, b) => a.order - b.order);
  const mine = self && stages.find((m) => same(m, self));
  // 線上房間裡別人的舞台不該收我的手機聲音，避免接到陌生人。
  if (mine || online) return mine?.id ?? null;
  return (stages.find((m) => m.id === room.host) ?? stages[0])?.id ?? null;
}
export type Use = { /** 加入線上通話 */ call: boolean; /** 把這支手機當麥克風 */ phoneMic: boolean; /** 這是播放畫面，接受手機麥克風 */ stage: boolean };
/** 我應該主動連線的對象。 */
export function wantedPeers(room: Room | null, me: string | null, use: Use): string[] {
  if (!room || !me) return [];
  const out = new Set<string>(), inCall = performers(room).map((m) => m.id);
  if (use.call && room.mode !== 'local' && inCall.includes(me)) for (const id of inCall) if (id !== me) out.add(id);
  if (use.phoneMic) { const to = micTarget(room, me); if (to) out.add(to); }
  return [...out];
}
/** 我的麥克風可以送給誰。只送給我主動要連的人：舞台接受手機進來時只收不送，否則連上來的人會聽到現場。 */
export const mayHear = (room: Room | null, me: string | null, id: string, use: Use) => wantedPeers(room, me, use).includes(id);
/** 對方要求連線時，是否接受。只接受同房間、已連線、而且本來就該接到我的人。 */
export function accepts(room: Room | null, me: string | null, from: string, use: Use): boolean {
  const m = room?.members.find((x) => x.id === from); if (!room || !me || !m?.connected) return false;
  return wantedPeers(room, me, use).includes(from) || (use.stage && !isPerformer(m) && micTarget(room, from) === me);
}
/** 通話人數已滿，輪不到我。 */
export const isFull = (room: Room, me: string) => room.members.filter(isPerformer).length > performers(room).length && !performers(room).some((m) => m.id === me);
