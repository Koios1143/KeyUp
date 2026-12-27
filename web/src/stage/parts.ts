import type { Part, QueueItem, Room } from '@/lib/api/types';
import { EACH as ORDER } from '@/lib/take/plan';
import { performerFor, performers } from '@/lib/rtc/delays';
import type { Singer } from './engine/types';

export type Cast = Singer & { micId?: string | null };

/** Singing together: the server decides the list, and everyone sings the whole song. */
const everyone = (item: QueueItem): Cast[] =>
  item.singers.slice(0, ORDER.length).map((s) => ({
    part: s.part,
    scorePart: 'all',
    profile: s.profile ?? null,
    source: 'none',
    memberId: s.member_id ?? null,
    micId: null,
  }));
/**
 * Decide each person's color (part) and lines to sing (scorePart) from the song, the room mode and
 * the chosen singers. `relay`: each person sings the lines assigned to them.
 */
export function assignParts(item: QueueItem, room: Room, relay = false): Cast[] {
  if (room.mode === 'together') return everyone(item);
  let slots = item.singers.slice(0, ORDER.length).map((s) => ({
    part: s.part,
    profile: s.profile ?? null,
    memberId: s.member_id ?? null,
    micId: s.mic_id ?? null,
  }));
  if (
    !relay &&
    room.mode !== 'local' &&
    (room.mode === 'chain' || !slots.length) &&
    room.mode !== 'turns'
  )
    slots = performers(room)
      .filter((m) => m.mic)
      .slice(0, 4)
      .map((m, i) => ({
        part: slots.find((s) => s.memberId === m.id)?.part ?? ORDER[i],
        profile: m.profile ?? null,
        memberId: m.id,
        micId: null,
      }));
  if (!slots.length)
    slots = [{ part: 'a', profile: item.requested_by ?? null, memberId: null, micId: null }];
  if (room.mode !== 'local')
    slots = slots.map((s) => ({
      ...s,
      memberId: performerFor({ profile: s.profile, member_id: s.memberId }, room)?.id ?? s.memberId,
    }));
  const used = new Set<Part>(),
    duet = item.song.parts > 1 && slots.length > 1;
  return slots.map((s) => {
    const own =
      ORDER.find((p) => p === s.part && !used.has(p)) ?? ORDER.find((p) => !used.has(p)) ?? 'h';
    used.add(own);
    return {
      part: own,
      scorePart: relay ? own : duet ? s.part : 'all',
      profile: s.profile,
      source: 'none' as const,
      memberId: s.memberId,
      micId: s.micId,
    };
  });
}
export type MicSlot = {
  index: number;
  id: string | null;
  profileId: string | null;
  memberId?: string;
};
/**
 * Decide who uses which microphone. A phone microphone goes to its own user first, then the
 * specified microphone, and the rest are assigned in order.
 */
export function giveMics(
  cast: Cast[],
  opts: { online: boolean; me: string | null; mics: MicSlot[]; phones: MicSlot[] },
): Singer[] {
  const { online, me, mics, phones } = opts,
    free = new Set([...phones, ...mics]),
    got = new Map<Cast, MicSlot>(),
    take = (s: Cast, m?: MicSlot) => {
      if (m && free.has(m) && !got.has(s)) {
        free.delete(m);
        got.set(s, m);
      }
    },
    clean = ({ micId: _, ...s }: Cast): Singer => s;
  // In an online room you sing only your own part. A connected phone always belongs to the same
  // account (`micTarget`); holding the phone means wanting to sing with it.
  if (online) {
    const own = phones[0] ?? mics[0];
    return cast.map((s) =>
      clean(
        s.memberId === me
          ? own
            ? { ...s, source: 'local', mic: own.index }
            : { ...s, source: 'none' }
          : { ...s, source: 'remote' },
      ),
    );
  }
  for (const s of cast)
    take(
      s,
      phones.find(
        (p) =>
          (s.memberId && p.memberId === s.memberId) || (s.profile && p.profileId === s.profile.id),
      ),
    );
  for (const s of cast)
    take(
      s,
      mics.find((m) => s.micId && m.id === s.micId),
    );
  for (const s of cast)
    take(
      s,
      mics.find((m) => s.profile && m.profileId === s.profile.id),
    );
  for (const s of cast)
    take(
      s,
      [...free].find((m) => !m.profileId || !cast.some((c) => c.profile?.id === m.profileId)),
    );
  return cast.map((s) => {
    // Singing together with only one microphone: take turns holding it, and each counts only their
    // own lines.
    let m = got.get(s);
    // Use the specified one if there is one; the phone belongs to its user, and is lent only when
    // there is no other.
    if (!m && s.scorePart !== 'all') {
      const l = [...got]
        .filter(([o]) => o.scorePart !== 'all' && o.scorePart !== s.scorePart)
        .map(([, x]) => x);
      m = l.find((x) => s.micId && x.id === s.micId) ?? l.find((x) => !phones.includes(x)) ?? l[0];
    }
    return clean(m ? { ...s, source: 'local', mic: m.index } : s);
  });
}
/**
 * One microphone hears everyone: it cannot tell who is who, so everyone uses the same one, sings
 * all lines and gets the same score. In a relay the lines tell them apart, so each is counted
 * separately.
 */
export function shareMic(
  cast: Cast[],
  opts: { mics: MicSlot[]; phones: MicSlot[] },
  relay = false,
): Singer[] {
  const all = [...opts.phones, ...opts.mics],
    m = all.find((x) => x.id && cast.some((s) => s.micId === x.id)) ?? all[0];
  return cast.map(({ micId: _, ...s }) => ({
    ...s,
    scorePart: relay ? s.scorePart : 'all',
    ...(m ? { source: 'local' as const, mic: m.index } : {}),
  }));
}
