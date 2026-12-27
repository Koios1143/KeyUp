import type { Room } from '@/lib/api/types';

/** 一起唱時每位歌手各自選了 Key。旁觀的人只有一份伴奏，要選一個 Key，再把其他人的歌聲移過來。 */
const keys = (room: Room, only: string[] | null) =>
  (room.current?.singers ?? []).flatMap((s) => {
    const m = room.members.find((x) => x.id === s.member_id);
    return m?.connected && (!only || only.includes(m.id)) ? [m.key ?? 0] : [];
  });
/** 聽得到的人裡最多人用的 Key；一樣多時選比較接近原調的。`only` 是 null 代表全部的人。 */
export function heardKey(room: Room, only: string[] | null): number {
  const l = keys(room, only),
    all = l.length ? l : keys(room, null),
    n = (k: number) => all.filter((x) => x === k).length;
  return (
    [...new Set(all)].sort((a, b) => n(b) - n(a) || Math.abs(a) - Math.abs(b) || a - b)[0] ?? 0
  );
}
/** 差幾個半音。差半個八度以上時移到最近的八度，聲音才不會變得太奇怪。 */
export const nearest = (d: number) => {
  const x = ((d % 12) + 12) % 12;
  return x > 6 ? x - 12 : x;
};
/** 每位歌手的聲音要移幾個半音，只列出需要移的人。 */
export function shiftTo(room: Room, key: number): Record<string, number> {
  return Object.fromEntries(
    (room.current?.singers ?? []).flatMap((s) => {
      const m = room.members.find((x) => x.id === s.member_id),
        d = m ? nearest(key - (m.key ?? 0)) : 0;
      return m && d ? [[m.id, d]] : [];
    }),
  );
}
