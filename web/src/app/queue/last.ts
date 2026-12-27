/**
 * Who sang together last time and how, remembered on this device. Adding a second person next time
 * reuses the mode, and the same group can be picked again at once.
 */
import type { Relay, RelayOrder, SingerSlot } from '@/lib/api/types';

const KEY = 'kara_cast';
export type Last = { people: string[]; order: RelayOrder | null };
export function lastCast(): Last {
  try {
    const v = JSON.parse(localStorage.getItem(KEY) ?? 'null') as Last | null;
    if (v && Array.isArray(v.people))
      return {
        people: v.people.filter((x) => typeof x === 'string').slice(0, 8),
        order:
          v.order && ['line', 'section', 'random', 'custom'].includes(v.order) ? v.order : null,
      };
  } catch {
    /* Ignore */
  }
  return { people: [], order: null };
}
export function rememberCast(singers: readonly SingerSlot[], relay: Relay | null | undefined) {
  if (singers.length < 2) return;
  try {
    localStorage.setItem(
      KEY,
      JSON.stringify({
        people: singers.flatMap((s) => (s.profile ? [s.profile.id] : [])),
        order: relay?.order ?? null,
      } satisfies Last),
    );
  } catch {
    /* Private browsing */
  }
}
