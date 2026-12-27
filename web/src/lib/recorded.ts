/** 誰正在被錄音，和伺服器的 `Consent::of` 相同：主機與這首歌的開關都要開著，本人沒有退出；共用一支麥克風時，有一個人退出就都不錄。 */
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
  if (!room.is_local) return ids(all); // 線上房間每個人用自己的裝置收音
  if (on.native && all.every((s) => !s.mic)) return NONE; // 沒有人有麥克風，收不到聲音
  if (all.some((s) => !s.id && (!s.mic || room.shared_mic))) return NONE;
  const refused = new Set(all.filter((s) => !s.id).map((s) => s.mic));
  return ids(all.filter((s) => !refused.has(s.mic)));
}
