import { api, type Song } from '@/lib/api';
import { errorText } from '@/lib/api/error';
import { t } from '@/lib/i18n';
import { toast } from '@/lib/state/toast.svelte';
import { canKeep } from './allowed';

/** 這首是點一次的歌，而且這個人可以把它留在曲庫。 */
export const mayKeep = (s: Pick<Song, 'temporary'> | null | undefined) =>
  !!s?.temporary && canKeep();
/** 把點一次的歌留在曲庫。房間裡的歌由伺服器更新，按鈕會自己消失。 */
export async function keepSong(s: Pick<Song, 'id' | 'title'>) {
  try {
    await api.patchSong(s.id, { temporary: false });
    toast(t('import.kept', { title: s.title }));
  } catch (e) {
    toast(errorText(e), 'bad');
  }
}
