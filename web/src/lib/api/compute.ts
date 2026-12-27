import { del, get, patch, post } from './client';
import type {
  ComputeHostState,
  ComputeLibrary,
  ComputePlaylist,
  ComputeShare,
  ComputeStatus,
  ComputeSync,
  LibraryDownload,
} from './types';

/** 交給另一台的工作 */
export type ComputeJob = 'process' | 'library';

/** 運算主機的管理端點，只有擁有者能用（docs/CONTRACTS.md「Compute host: owner endpoints」）。 */
export const compute = {
  // 現場的電腦
  /** `code` 只有第一次連接那台時需要。 */
  pair: (url: string, code: string | null, jobs: ComputeJob[], download?: LibraryDownload) =>
    post<ComputeStatus>('/compute/host', {
      url,
      ...(code ? { code } : {}),
      for: jobs,
      ...(download ? { download } : {}),
    }),
  library: () => get<ComputeLibrary | null>('/compute/library'),
  /** 立即重試；older：這台原有的歌也送過去。 */
  syncLibrary: (older = false) => post<ComputeLibrary | null>('/compute/library/sync', { older }),
  leaveLibrary: () => del('/compute/library'),
  /** 替這台處理新歌的電腦，依加入順序。 */
  hosts: () => get<ComputeHostState[]>('/compute/hosts'),
  removeHost: (url: string) => del(`/compute/host?url=${encodeURIComponent(url)}`),
  playlists: () => get<ComputePlaylist[]>('/compute/host/playlists'),
  sync: () => get<ComputeSync | null>('/compute/host/sync'),
  /** 開始或接續下載；已有的歌會略過。 */
  startSync: (playlist_ids: string[]) => post<ComputeSync>('/compute/host/sync', { playlist_ids }),
  /** 停止下載，已完成的部分保留。 */
  stopSync: () => del('/compute/host/sync'),
  // 有顯示卡的電腦
  share: () => get<ComputeShare>('/compute/share'),
  patchShare: (
    p: Partial<Pick<ComputeShare, 'enabled' | 'process' | 'library' | 'keep' | 'playlists'>>,
  ) => patch<ComputeShare>('/compute/share', p),
  newCode: () => post<ComputeShare>('/compute/share/code'),
  revoke: (client: string) => del<ComputeShare>(`/compute/share/clients/${client}`),
};
