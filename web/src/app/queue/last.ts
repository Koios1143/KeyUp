/** 上次一起唱的人與唱法，記在這台裝置。下次加第二個人時沿用唱法，也可以一次選回同一群人。 */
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
    /* 略 */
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
    /* 私密瀏覽 */
  }
}
