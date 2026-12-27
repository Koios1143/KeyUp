import { get, post } from './client';
import type {
  ConfirmRequest,
  FixResult,
  LyricSearch,
  LyricSearchResult,
  SongFix,
  UndoRequest,
} from './types';

/** 「歌詞不對」。處理完成之前，這首歌仍然用原本的歌詞；`job` 為 null 代表已經生效。`discard_edits`：同意取代手動修改過的內容，沒有同意時回 `conflict`。 */
export const songFix = {
  read: (id: string) => get<SongFix>(`/songs/${id}/review`),
  search: (id: string, b: LyricSearch) => post<LyricSearchResult>(`/songs/${id}/lyrics/search`, b),
  apply: (id: string, b: Partial<ConfirmRequest>) => post<FixResult>(`/songs/${id}/fix`, b),
  undo: (id: string, b: UndoRequest) => post<FixResult>(`/songs/${id}/fix/undo`, b),
  /** 任何人都能回報，歌曲會列在「待檢查」。 */
  report: (id: string) => post<void>(`/songs/${id}/report`),
};
