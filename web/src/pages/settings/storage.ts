import type { StorageUse } from '@/lib/api';

export type Group = 'songs' | 'models' | 'recordings' | 'backgrounds' | 'cache' | 'other';
const GROUP: Record<string, Group> = {
  video: 'songs',
  stems: 'songs',
  original: 'songs',
  song_data: 'songs',
  models: 'models',
  worker: 'models',
  tools: 'models',
  recordings: 'recordings',
  backgrounds: 'backgrounds',
  cache: 'cache',
  uploads: 'cache',
};
export const PARTS = ['video', 'stems', 'original', 'song_data'] as const;
/** 伺服器的分類合併成使用者看得懂的幾項；沒有用到空間的不列出。 */
export function groups(use: StorageUse): { id: Group; bytes: number }[] {
  const sum = new Map<Group, number>();
  for (const c of use.categories) {
    const g = GROUP[c.id] ?? 'other';
    sum.set(g, (sum.get(g) ?? 0) + c.bytes);
  }
  return (['songs', 'models', 'recordings', 'backgrounds', 'cache', 'other'] as const).flatMap(
    (id) => {
      const bytes = sum.get(id) ?? 0;
      return bytes > 0 ? [{ id, bytes }] : [];
    },
  );
}
export const part = (use: StorageUse, id: string) =>
  use.categories.find((c) => c.id === id)?.bytes ?? 0;
/** 其他程式與系統也會變動剩餘空間，相差很少就是同一顆磁碟。 */
export const sameDisk = (use: StorageUse) =>
  use.library_free === null ||
  use.data_free === null ||
  Math.abs(use.library_free - use.data_free) < 5e7;
