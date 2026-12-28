import { api, type Song } from '@/lib/api';
import { errorText } from '@/lib/api/error';
import { t } from '@/lib/i18n';
import { toast } from '@/lib/state/toast.svelte';
import { canKeep } from './allowed';

/** This is a one-time song and this person can keep it in the library. */
export const mayKeep = (s: Pick<Song, 'temporary'> | null | undefined) =>
  !!s?.temporary && canKeep();
/**
 * Keep a one-time song in the library. Songs in the room are updated by the server, so the button
 * disappears by itself.
 */
export async function keepSong(s: Pick<Song, 'id' | 'title'>) {
  try {
    await api.patchSong(s.id, { temporary: false });
    toast(t('import.kept', { title: s.title }));
  } catch (e) {
    toast(errorText(e), 'bad');
  }
}
