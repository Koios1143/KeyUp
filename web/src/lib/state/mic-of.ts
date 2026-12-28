import type { Room, SingerSlot } from '@/lib/api/types';

/** Device code when a phone is the microphone, the same as PHONE in kara-server rooms/state.rs. */
const PHONE = 'external';
export type MicOf = {
  /** Which one on the host, starting at 1; null for a phone */
  n: number | null;
  /** Device name */
  label: string;
  id: string;
};
/**
 * Which microphone on the host this singer uses. null if not assigned yet. Numbering follows the
 * order in the settings, so it matches the labels stuck on in person.
 */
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
