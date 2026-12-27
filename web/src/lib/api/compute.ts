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

/** Jobs handed to another computer */
export type ComputeJob = 'process' | 'library';

/**
 * Management endpoints for compute hosts, owner only (docs/CONTRACTS.md "Compute host: owner
 * endpoints").
 */
export const compute = {
  // The computer used on site
  /** `code` is needed only the first time that computer is connected. */
  pair: (url: string, code: string | null, jobs: ComputeJob[], download?: LibraryDownload) =>
    post<ComputeStatus>('/compute/host', {
      url,
      ...(code ? { code } : {}),
      for: jobs,
      ...(download ? { download } : {}),
    }),
  library: () => get<ComputeLibrary | null>('/compute/library'),
  /** Retry now; older: also send the songs this computer already had. */
  syncLibrary: (older = false) => post<ComputeLibrary | null>('/compute/library/sync', { older }),
  leaveLibrary: () => del('/compute/library'),
  /** Computers that process new songs for this one, in the order they were added. */
  hosts: () => get<ComputeHostState[]>('/compute/hosts'),
  removeHost: (url: string) => del(`/compute/host?url=${encodeURIComponent(url)}`),
  playlists: () => get<ComputePlaylist[]>('/compute/host/playlists'),
  sync: () => get<ComputeSync | null>('/compute/host/sync'),
  /** Start or resume downloading; songs already present are skipped. */
  startSync: (playlist_ids: string[]) => post<ComputeSync>('/compute/host/sync', { playlist_ids }),
  /** Stop downloading; completed parts are kept. */
  stopSync: () => del('/compute/host/sync'),
  // A computer with a graphics card
  share: () => get<ComputeShare>('/compute/share'),
  patchShare: (
    p: Partial<Pick<ComputeShare, 'enabled' | 'process' | 'library' | 'keep' | 'playlists'>>,
  ) => patch<ComputeShare>('/compute/share', p),
  newCode: () => post<ComputeShare>('/compute/share/code'),
  revoke: (client: string) => del<ComputeShare>(`/compute/share/clients/${client}`),
};
