import type { Note, Part } from '@/lib/api/types';
const EARLY_MS = 60,
  LATE_MS = 180,
  MOST = 4;
/**
 * Pitches that may be being sung at this time. Extends slightly earlier and later to cover rushing,
 * dragging and echo. `t` is chart time.
 */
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
