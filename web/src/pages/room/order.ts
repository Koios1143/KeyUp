import type { Member, Room } from '@/lib/api/types';
import { performers } from '@/lib/rtc/delays';

/** 通話清單中的位置 → 伺服器 `set_member.order` 要的位置（所有成員依序排列、去掉自己後的索引）。 */
export function serverIndex(room: Room, id: string, to: number): number {
  const all = room.members.filter((m) => m.id !== id).sort((a, b) => a.order - b.order),
    list = performers(room).filter((m) => m.id !== id);
  if (!list.length) return all.length;
  return to < list.length
    ? all.indexOf(all.find((m) => m.id === list[to].id)!)
    : all.indexOf(all.find((m) => m.id === list[list.length - 1].id)!) + 1;
}
/** 每位的預估伴奏延遲，算法與伺服器相同：前面每一棒的延遲相加。 */
export function chainDelays(list: Member[], fallback = 120): number[] {
  let d = 0;
  return list.map((m, i) => (d += i ? (m.latency_ms ?? fallback) : 0));
}
