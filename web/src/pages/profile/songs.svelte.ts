import { SvelteMap } from 'svelte/reactivity';
import { api, type Song } from '@/lib/api';
/** 成績只有歌曲 id 與名稱，封面另外取。null 代表歌曲已刪除。 */
const map = new SvelteMap<string, Song | null>(),
  asked = new Set<string>();
export const songOf = (id: string) => map.get(id);
export function wantSongs(ids: string[]) {
  for (const id of ids)
    if (!asked.has(id)) {
      asked.add(id);
      api.song(id).then(
        (s) => map.set(id, s ?? null),
        (e: { status?: number }) => {
          if (e.status === 404) map.set(id, null);
          else asked.delete(id);
        },
      );
    }
}
