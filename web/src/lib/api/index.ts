import { BASE, del, get, patch, post, put, request, tagged, type Page } from './client';
import type {
  ApiError,
  AppSettings,
  ArchiveInfo,
  AudioDevice,
  Backgrounds,
  Badge,
  Chart,
  ConfirmRequest,
  ConfirmResult,
  ExportOptions,
  F0Track,
  HardwareInfo,
  ImportJob,
  ImportMode,
  DownloadPlan,
  Lang,
  ImportRequest,
  LyricConflict,
  LyricSearch,
  LyricSearchResult,
  Me,
  ModelAnswer,
  ModelInfo,
  ModelOptions,
  MusicServer,
  OnDuplicate,
  Performance,
  PlanRequest,
  Playlist,
  PlaylistItem,
  Profile,
  ProfileStats,
  Room,
  RoomMode,
  Scenario,
  Scenes,
  SceneSettings,
  SearchHit,
  ServerInfo,
  Skin,
  Skins,
  SkinTheme,
  Song,
  Stage,
} from './types';
import type { Take } from './types/Take';
import type { TakeDelay } from './types/TakeDelay';
import type { TakeMix } from './types/TakeMix';
import type { VoiceFx } from './types/VoiceFx';
import type { VoiceMeta } from './types/VoiceMeta';
import type { FolderCheck, ModelFolder } from './upkeep';

export * from './client';
export * from './compute';
export * from './upkeep';
export * from './backup';
export * from './fix';
export * from './link';
export type * from './types';

export type SongQuery = {
  q?: string;
  lang?: string;
  sort?: 'recent' | 'title' | 'artist' | 'played' | 'added' | 'difficulty';
  filter?: 'favorites' | 'review' | 'unsung';
  limit?: number;
  cursor?: string | null;
};
export type Auth = { token: string; me: Me };

/**
 * The singing voice with microphone effects applied (same as during the performance if `fx` is
 * omitted), from the start of the song.
 */
/**
 * `into`: which result's backing track it goes into. It is shifted if each person has a different
 * key.
 */
export const voiceUrl = (id: string, fx?: VoiceFx | null, into = id) =>
  `${BASE}/performances/${id}/voice?${new URLSearchParams({ mono: '1', ...(into !== id ? { with: into } : {}), ...(fx ? { fx: JSON.stringify(fx) } : {}) })}`;
export type StemKind = 'instrumental' | 'backing' | 'lead';
/** Backing track, backing vocals or original vocals at the key and speed of the performance. */
export const stemUrl = (id: string, stem: StemKind) => `${BASE}/performances/${id}/stem/${stem}`;

/** `for_room` and `again` are filled in by the server. */
export type NewImport = Omit<ImportRequest, 'for_room' | 'again'>;
export const api = {
  info: () => get<ServerInfo>('/info'),
  hardware: () => get<HardwareInfo>('/hardware'),
  settings: () => get<AppSettings>('/settings'),
  scenes: () => get<Scenes>('/settings/scenes'),
  /**
   * `adjust`: items to change while switching; `reset`: use the defaults instead of the last
   * values.
   */
  switchScene: (scenario: Scenario, o: { adjust?: Partial<SceneSettings>; reset?: boolean } = {}) =>
    post<AppSettings>('/settings/scenes', { scenario, ...o }),
  patchSettings: (p: unknown) => patch<AppSettings>('/settings', p),
  setup: (b: {
    scenario: Scenario;
    owner: { name: string; pin?: string };
    library_path?: string;
    tier: string;
    languages?: Lang[];
    setup_code?: string;
  }) => post<{ token: string; settings: AppSettings }>('/setup', b),

  songs: (q: SongQuery = {}, signal?: AbortSignal) => get<Page<Song>>('/songs', q, signal),
  song: (id: string) => get<Song>(`/songs/${id}`),
  patchSong: (id: string, p: Partial<Song>) => patch<Song>(`/songs/${id}`, p),
  deleteSong: (id: string) => del(`/songs/${id}`),
  chart: (id: string) => get<Chart>(`/songs/${id}/chart`),
  /**
   * Includes the version, for the editor. The `tag` below is the version that was read; if someone
   * else has changed it, `conflict` is returned and nothing is overwritten.
   */
  chartAt: (id: string) => tagged<Chart>('GET', `/songs/${id}/chart`),
  putChart: (id: string, c: Chart) => put<Chart>(`/songs/${id}/chart`, c),
  saveChart: (id: string, c: Chart, tag: string | null) =>
    tagged<Chart>('PUT', `/songs/${id}/chart`, { body: c, ifMatch: tag }),
  f0: (id: string) => get<F0Track>(`/songs/${id}/f0`),
  conflicts: (id: string) => get<LyricConflict[]>(`/songs/${id}/conflicts`),
  resolveConflict: (id: string, cid: string, use_heard: boolean, tag: string | null) =>
    tagged<LyricConflict[]>('POST', `/songs/${id}/conflicts/${cid}`, {
      body: { use_heard },
      ifMatch: tag,
    }),
  reprocess: (id: string, stages: Stage[]) => post<ImportJob>(`/songs/${id}/reprocess`, { stages }),
  leaderboard: (id: string) => get<Performance[]>(`/songs/${id}/leaderboard`),

  search: (q: string, platform?: string, signal?: AbortSignal) =>
    get<SearchHit[]>('/search', { q, platform }, signal),
  /** Songs, albums and playlists on a connected music server. */
  searchServer: (q: string, server: string, signal?: AbortSignal) =>
    get<SearchHit[]>('/search', { q, server }, signal),
  musicServers: () => get<MusicServer[]>('/import/servers'),
  imports: () => get<ImportJob[]>('/imports'),
  importSong: (r: NewImport) => post<ImportJob>('/imports', r),
  /** Answer `asks_name`; `dismiss` keeps the title as currently read. */
  nameImport: (id: string, b: { title: string; artist: string } | { dismiss: true }) =>
    post<ImportJob>(`/imports/${id}/info`, b),
  cancelImport: (id: string) => del(`/imports/${id}`),
  /**
   * mode: redo in another mode; local: do not wait for the compute host and process on this
   * computer.
   */
  retryImport: (id: string, b: { mode?: ImportMode; local?: boolean } = {}) =>
    post<ImportJob>(`/imports/${id}/retry`, b),

  /**
   * Expand several links in a block of text, or a playlist URL, into videos that can be ticked (up
   * to 200).
   */
  /**
   * Add to the library after review. Send only the changed fields; empty means everything is
   * correct.
   */
  confirmImport: (id: string, b: Partial<ConfirmRequest> = {}) =>
    post<ImportJob>(`/imports/${id}/confirm`, b),
  confirmImports: (ids: string[]) => post<ConfirmResult[]>('/imports/confirm', { ids }),
  /** Only returns results; apply the chosen one with confirmImport. */
  searchLyrics: (id: string, b: LyricSearch) => post<LyricSearchResult>(`/imports/${id}/search`, b),
  /** Answer `needs_models`. Downloading is owner only and covers only the items this job lists. */
  answerModels: (id: string, answer: ModelAnswer, all = false) =>
    post<ImportJob>(`/imports/${id}/models`, { answer, all }),
  resolveLinks: (text: string, signal?: AbortSignal) =>
    request<SearchHit[]>('POST', '/import/resolve', { body: { text }, signal }),
  /** Import several songs at once; individual failures show on their own jobs. */
  importBatch: (items: NewImport[], playlist_id?: string | null) =>
    post<ImportJob[]>('/imports/batch', { items, playlist_id: playlist_id ?? null }),

  /** The list has no items, only count and ready. */
  playlists: () => get<Playlist[]>('/playlists'),
  playlist: (id: string) => get<Playlist>(`/playlists/${id}`),
  createPlaylist: (b: { name: string; shared?: boolean; collaborative?: boolean }) =>
    post<Playlist>('/playlists', b),
  patchPlaylist: (id: string, p: Partial<Pick<Playlist, 'name' | 'shared' | 'collaborative'>>) =>
    patch<Playlist>(`/playlists/${id}`, p),
  deletePlaylist: (id: string) => del(`/playlists/${id}`),
  addToPlaylist: (id: string, song_id: string, key?: number | null) =>
    post<Playlist>(`/playlists/${id}/items`, { song_id, key: key ?? null }),
  /** order: the ids of all entries, in the new order. */
  orderPlaylist: (id: string, order: string[]) =>
    patch<Playlist>(`/playlists/${id}/items`, { order }),
  patchPlaylistItem: (id: string, item: string, p: Partial<Pick<PlaylistItem, 'key'>>) =>
    patch<Playlist>(`/playlists/${id}/items/${item}`, p),
  removePlaylistItem: (id: string, item: string) => del(`/playlists/${id}/items/${item}`),

  /** Export to .kara. The returned URL can be downloaded directly. */
  exportSongs: (o: ExportOptions) =>
    post<{
      download_url: string;
      name: string;
      bytes: number;
      skipped: { song_id: string; error: ApiError }[];
      expires_at: number;
    }>('/songs/export', o),
  /**
   * Read the contents after uploading a .kara; it is imported with importArchive only after
   * confirmation.
   */
  archive: (upload_id: string) => get<ArchiveInfo>(`/archives/${upload_id}`),
  importArchive: (
    upload_id: string,
    b: { indexes: number[]; on_duplicate: OnDuplicate; playlist_name?: string | null },
  ) => post<Song[]>(`/archives/${upload_id}/import`, b),

  models: () => get<ModelInfo[]>('/models'),
  downloadModel: (id: string) => post<ModelInfo>(`/models/${id}/download`),
  /**
   * Everything to download for a given tier and language. Fields not given use the current
   * settings.
   */
  modelPlan: (b: PlanRequest = {}) => post<DownloadPlan>('/models/plan', b),
  /** Processing options this host can choose; unavailable ones come with a reason. */
  modelOptions: () => get<ModelOptions>('/models/options'),
  /** Download only the listed items. */
  installModels: (ids: string[]) => post<DownloadPlan>('/models/install', { ids }),
  /** Where the models are, with progress while they are being moved. */
  modelFolder: () => get<ModelFolder>('/models/folder'),
  checkModelFolder: (path: string) => post<FolderCheck>('/models/folder/check', { path }),
  /** Moves in the background. null is the default folder. */
  moveModels: (path: string | null) => put<ModelFolder>('/models/folder', { path }),
  stopMoving: () => del('/models/folder'),
  stopDownload: (id: string) => del(`/models/${id}/download`),
  deleteModel: (id: string) => del(`/models/${id}`),
  audioDevices: () => get<AudioDevice[]>('/audio/devices'),
  calibrate: () => post<{ round_trip_ms: number; confidence: number }>('/audio/calibrate'),

  profiles: () => get<Profile[]>('/profiles'),
  createProfile: (b: { name: string; pin?: string; room?: string }) => post<Auth>('/profiles', b),
  login: (profile_id: string, pin?: string) => post<Auth>('/auth/login', { profile_id, pin }),
  /** If no name is given, the server picks one, such as "訪客 1". */
  /** When joining from an external network, room must be the correct room code. */
  guest: (name: string, room?: string) =>
    post<Auth>('/auth/guest', { ...(name ? { name } : {}), ...(room ? { room } : {}) }),
  /**
   * A guest added on the host for someone on site. No credential is issued and your own sign-in is
   * unaffected.
   */
  guests: () => get<Profile[]>('/guests'),
  addGuest: () => post<Profile>('/guests', {}),
  renameGuest: (id: string, name: string) => patch<Profile>(`/guests/${id}`, { name }),
  nextGuest: (room?: string) =>
    get<{ name: string }>(`/auth/guest${room ? `?room=${encodeURIComponent(room)}` : ''}`),
  logout: () => post<void>('/auth/logout'),
  me: () => get<Me>('/me'),
  patchMe: (p: unknown) => patch<Me>('/me', p),
  putAvatar: (b: Blob) => request<Profile>('PUT', '/me/avatar', { raw: b, type: b.type }),
  putBanner: (b: Blob) => request<Profile>('PUT', '/me/banner', { raw: b, type: b.type }),
  favorite: (id: string, on: boolean) =>
    on ? put<void>(`/me/favorites/${id}`, {}) : del(`/me/favorites/${id}`),
  profile: (id: string) => get<Profile>(`/profiles/${id}`),
  stats: (id: string) => get<ProfileStats>(`/profiles/${id}/stats`),
  /** Newest first. The server paginates, up to 200 per page. */
  performances: (id: string) =>
    get<Page<Performance> | Performance[]>(`/profiles/${id}/performances`, { limit: 200 }).then(
      (r) => (Array.isArray(r) ? r : r.items),
    ),
  badges: (id: string) => get<Badge[]>(`/profiles/${id}/badges`),
  performance: (id: string) => get<Performance>(`/performances/${id}`),
  /** The singer or the owner. The recording is deleted with it. */
  deletePerformance: (id: string) => del(`/performances/${id}`),
  /**
   * Delete only the recording. Singers who sang together share one file, which is removed from each
   * of their results.
   */
  deleteRecording: (id: string) => del(`/performances/${id}/recording`),
  /**
   * The song must have recording turned on and the singer must not have opted out, otherwise
   * `forbidden` is returned. A just-finished result may not be written yet, which returns
   * `not_found`. `others`: other results that share the same microphone and use the same file.
   */
  putRecording: (id: string, wav: Blob, others: string[], meta: VoiceMeta) =>
    request<Performance>('PUT', `/performances/${id}/recording`, {
      raw: wav,
      type: 'audio/wav',
      query: { ...(others.length ? { also: others.join() } : {}), meta: JSON.stringify(meta) },
    }),
  /**
   * Everything about one performance: each singer's result, voice, and when sound came in. Visible
   * to the singers and the owner.
   */
  take: (id: string) => get<Take>(`/performances/${id}/take`),
  /**
   * Auto-align one singer's recording, taking about one to two seconds. `delay_ms` can go straight
   * into the mix; when `sure` is false it is only a suggestion, and null means it cannot be told.
   */
  takeDelay: (id: string, signal?: AbortSignal) =>
    request<TakeDelay>('GET', `/performances/${id}/delay`, { signal }),
  /**
   * Mix into one file (AAC or FLAC), from the start of the song and as long as the song. The URL
   * needs the sign-in information to download.
   */
  takeMix: (id: string, mix: TakeMix, signal?: AbortSignal) =>
    request<{ download_url: string }>('POST', `/performances/${id}/mix`, { body: mix, signal }),

  /**
   * Settings and list for slideshow backgrounds. Later changes arrive as `backgrounds_changed` over
   * the WebSocket, with the same content.
   */
  backgrounds: () => get<Backgrounds>('/backgrounds'),
  /** order: the ids of all files. Returns `conflict` if someone else has changed the list. */
  orderBackgrounds: (order: string[]) => patch<Backgrounds>('/backgrounds', { order }),
  deleteBackground: (id: string) => del(`/backgrounds/${id}`),

  /**
   * The skin the host uses and all skins. The WebSocket sends `skins_changed` on changes; read
   * again then.
   */
  skins: () => get<Skins>('/skins'),
  newSkin: (b: { name: string; author?: string; theme?: SkinTheme }) => post<Skin>('/skins/new', b),
  /**
   * Change the name, author, version, whole theme or `style.css`. CSS with rejected constructs
   * returns `skin_css`, each one listed in `ApiFail.css`.
   */
  editSkin: (
    id: string,
    b: { name?: string; author?: string; version?: string; theme?: SkinTheme; css?: string },
  ) => patch<Skin>(`/skins/${id}`, b),
  deleteSkin: (id: string) => del(`/skins/${id}`),
  skinCss: (id: string) => get<{ css: string }>(`/skins/${id}/css`),
  /**
   * `place` is the folder and file name, such as `ranks/s`; the format is detected from the
   * content, and any existing file is replaced.
   */
  putSkinFile: (id: string, place: string, f: Blob) => {
    const b = new FormData();
    b.append('file', f);
    return request<Skin>('PUT', `/skins/${id}/files/${place}`, { raw: b });
  },
  deleteSkinFile: (id: string, place: string) => del<Skin>(`/skins/${id}/files/${place}`),
  skinUrl: (id: string) => `${BASE}/skins/${id}/export`,

  room: (code: string) => get<Room>(`/rooms/${code}`),
  /**
   * Change the room code of a local room. People inside are unaffected and get the new one from
   * room_state.
   */
  renewRoomCode: (code: string) => post<Room>(`/rooms/${code}/code`),
  /** Pause the host's room without joining it. */
  pauseRoom: (code: string) => post<void>(`/rooms/${code}/pause`),
  createRoom: (name: string, mode: RoomMode) => post<Room>('/rooms', { name, mode }),
};
