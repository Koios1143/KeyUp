import type { Room } from '@/lib/api/types';

/**
 * When singing together each singer picks their own key. A watcher has only one backing track, so
 * pick one key and shift the other singers' voices to it.
 */
const keys = (room: Room, only: string[] | null) =>
  (room.current?.singers ?? []).flatMap((s) => {
    const m = room.members.find((x) => x.id === s.member_id);
    return m?.connected && (!only || only.includes(m.id)) ? [m.key ?? 0] : [];
  });
/**
 * The key used by most of the people being heard; on a tie, the one closer to the original key. A
 * null `only` means everyone.
 */
export function heardKey(room: Room, only: string[] | null): number {
  const l = keys(room, only),
    all = l.length ? l : keys(room, null),
    n = (k: number) => all.filter((x) => x === k).length;
  return (
    [...new Set(all)].sort((a, b) => n(b) - n(a) || Math.abs(a) - Math.abs(b) || a - b)[0] ?? 0
  );
}
/**
 * A difference in semitones. Beyond half an octave, move to the nearest octave so the voice does
 * not sound too strange.
 */
export const nearest = (d: number) => {
  const x = ((d % 12) + 12) % 12;
  return x > 6 ? x - 12 : x;
};
/** How many semitones each singer's voice must shift, listing only those who need it. */
export function shiftTo(room: Room, key: number): Record<string, number> {
  return Object.fromEntries(
    (room.current?.singers ?? []).flatMap((s) => {
      const m = room.members.find((x) => x.id === s.member_id),
        d = m ? nearest(key - (m.key ?? 0)) : 0;
      return m && d ? [[m.id, d]] : [];
    }),
  );
}
