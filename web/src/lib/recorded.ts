/**
 * Who is being recorded, the same as the server's `Consent::of`: the switches of both the host and
 * this song must be on and the person must not have opted out; with a shared microphone, if one
 * person opts out nobody is recorded.
 */
import type { QueueItem, Room } from '@/lib/api';

const NONE: ReadonlySet<string> = new Set();
export function recorded(
  room: Room | null,
  item: QueueItem | null | undefined,
  on: { host: boolean; native: boolean },
): ReadonlySet<string> {
  if (
    !room ||
    !item?.record ||
    !on.host ||
    room.phase !== 'singing' ||
    (item.song.temporary && !room.party?.keep_requests)
  )
    return NONE;
  const all = item.singers.map((s) => ({
      mic: s.mic_id,
      id: s.profile && !item.unrecorded.includes(s.profile.id) ? s.profile.id : null,
    })),
    ids = (l: typeof all) => new Set(l.flatMap((s) => s.id ?? []));
  if (!room.is_local) return ids(all); // In an online room everyone captures on their own device
  // Nobody has a microphone, so no sound can be captured
  if (on.native && all.every((s) => !s.mic)) return NONE;
  if (all.some((s) => !s.id && (!s.mic || room.shared_mic))) return NONE;
  const refused = new Set(all.filter((s) => !s.id).map((s) => s.mic));
  return ids(all.filter((s) => !refused.has(s.mic)));
}
