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
/** 「選歌詞」。待唱清單、手機遙控、舞台與歌曲頁都打開同一個面板。 */
class LyricPicker {
  song = $state.raw<Pickable | null>(null);
  shown = $state(false);
  open(s: Pickable) {
    this.song = s;
    this.shown = true;
  }
}
export const picker = new LyricPicker();
