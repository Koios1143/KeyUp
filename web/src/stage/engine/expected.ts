import type { Note, Part } from '@/lib/api/types';
const EARLY_MS = 60,
  LATE_MS = 180,
  MOST = 4;
/** 這個時間可能正在唱的音高。提早與延後一點，涵蓋搶拍、拖拍與回音。`t` 為譜面時間。 */
export function expectedNotes(
  notes: readonly Note[],
  t: number,
  part: Part,
  key: number,
): Float32Array {
  const out: number[] = [];
  for (const n of notes)
    if (
      n.start_ms - EARLY_MS <= t &&
      n.end_ms + LATE_MS >= t &&
      (part === 'all' || n.part === 'all' || n.part === part)
    )
      out.push(n.midi + key);
  return Float32Array.from(out.slice(-MOST));
}
