import { get, post } from './client';
import type {
  ConfirmRequest,
  FixResult,
  LyricSearch,
  LyricSearchResult,
  SongFix,
  UndoRequest,
} from './types';

/**
 * "Wrong lyrics". Until processing finishes, the song keeps its current lyrics; a null `job` means
 * the change already took effect. `discard_edits`: consent to replace hand-edited content, without
 * which `conflict` is returned.
 */
export const songFix = {
  read: (id: string) => get<SongFix>(`/songs/${id}/review`),
  search: (id: string, b: LyricSearch) => post<LyricSearchResult>(`/songs/${id}/lyrics/search`, b),
  apply: (id: string, b: Partial<ConfirmRequest>) => post<FixResult>(`/songs/${id}/fix`, b),
  undo: (id: string, b: UndoRequest) => post<FixResult>(`/songs/${id}/fix/undo`, b),
  /** Anyone can report; the song is listed for review. */
  report: (id: string) => post<void>(`/songs/${id}/report`),
};
