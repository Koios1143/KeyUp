import type { Member, MicConfig, Profile, Room } from '@/lib/api/types';
import type { Can } from './permissions';

export type Holder = {
  mic: MicConfig;
  who: Profile | null;
  mine: boolean;
  /** Volume and effects can be adjusted */
  can: boolean;
};
/**
 * Who each microphone is currently assigned to, with your own first. Same rules as need_mic in
 * kara-server; guests cannot see the ones others are using.
 */
export function holders(
  room: Room | null,
  me: Member | null,
  can: Pick<Can, 'control' | 'manage'>,
): Holder[] {
  if (!room || !me || !can.control) return [];
  const pid = me.profile?.id;
  return room.mics
    .filter((m) => m.enabled)
    .map((mic) => {
      const s = room.current?.singers.find((x) => x.mic_id === mic.id),
        who =
          s?.profile ??
          (mic.profile_id
            ? (room.members.find((m) => m.profile?.id === mic.profile_id)?.profile ?? null)
            : null);
      const mine =
        (!!s && s.member_id === me.id) ||
        (!!pid && (s?.profile?.id === pid || mic.profile_id === pid));
      return {
        mic,
        who: mine ? (me.profile ?? who) : who,
        mine,
        can: mine || can.manage,
        taken: !!s || !!mic.profile_id,
      };
    })
    .filter((x) => x.can || !x.taken)
    .sort((a, b) => Number(b.mine) - Number(a.mine))
    .map(({ taken: _, ...x }) => x);
}
