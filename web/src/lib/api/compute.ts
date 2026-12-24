import { del, get, patch, post } from './client';
import type { ComputePlaylist, ComputeShare, ComputeStatus, ComputeSync } from './types';

/** 運算主機的管理端點，只有擁有者能用（docs/CONTRACTS.md「運算主機：擁有者端點」）。 */
export const compute = {
  // 現場的電腦
  pair: (url: string, code: string) => post<ComputeStatus>('/compute/host', { url, code }),
  status: () => get<ComputeStatus>('/compute/host'),
  disconnect: () => del('/compute/host'),
  playlists: () => get<ComputePlaylist[]>('/compute/host/playlists'),
  sync: () => get<ComputeSync | null>('/compute/host/sync'),
  /** 開始或接續下載；已有的歌會略過。 */
  startSync: (playlist_ids: string[]) => post<ComputeSync>('/compute/host/sync', { playlist_ids }),
  /** 停止下載，已完成的部分保留。 */
  stopSync: () => del('/compute/host/sync'),
  // 有顯示卡的電腦
  share: () => get<ComputeShare>('/compute/share'),
  patchShare: (p: Partial<Pick<ComputeShare, 'enabled' | 'keep' | 'playlists'>>) => patch<ComputeShare>('/compute/share', p),
  newCode: () => post<ComputeShare>('/compute/share/code'),
  revoke: (client: string) => del<ComputeShare>(`/compute/share/clients/${client}`),
};
