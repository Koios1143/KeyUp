import type { Song } from '@/lib/api/types';

export type Pickable = Pick<
  Song,
  | 'id'
  | 'title'
  | 'artist'
  | 'cover'
  | 'color'
  | 'duration_ms'
  | 'hide_lyrics'
  | 'quality'
  | 'readiness'
  | 'mode'
>;
/** "Choose lyrics". The queue, phone remote, stage and song page all open the same panel. */
class LyricPicker {
  song = $state.raw<Pickable | null>(null);
  shown = $state(false);
  open(s: Pickable) {
    this.song = s;
    this.shown = true;
  }
}
export const picker = new LyricPicker();
