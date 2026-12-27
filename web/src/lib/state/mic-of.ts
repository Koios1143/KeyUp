import type { Room, SingerSlot } from '@/lib/api/types';

/** 手機當麥克風時的裝置代號，和 kara-server rooms/state.rs 的 PHONE 相同。 */
const PHONE = 'external';
export type MicOf = {
  /** 主機上的第幾支，從 1 起；手機是 null */ n: number | null;
  /** 裝置名稱 */ label: string;
  id: string;
};
/** 這位演唱者用主機上的哪一支麥克風。還沒分配時是 null。編號照設定裡的順序，和現場貼的標籤對得起來。 */
export function micOf(
  room: Pick<Room, 'mics'> | null | undefined,
  slot: Pick<SingerSlot, 'mic_id'> | null | undefined,
): MicOf | null {
  const m = slot?.mic_id ? room?.mics.find((x) => x.id === slot.mic_id) : undefined;
  if (!m) return null;
  return {
    id: m.id,
    label: m.label,
    n:
      m.device_id === PHONE ? null : room!.mics.filter((x) => x.device_id !== PHONE).indexOf(m) + 1,
  };
}
