import { SvelteMap } from 'svelte/reactivity';
import { api, type Song } from '@/lib/api';
/**
 * Scores only carry the song id and name, so covers are fetched separately. Null means the song was
 * deleted.
 */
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
