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

/** 演唱的聲音，已套用麥克風效果（省略 `fx` 時和演唱時相同），從歌曲開頭起。 */
/** `into`：放進哪一份成績的伴奏。每個人的 Key 不同時會移過去。 */
export const voiceUrl = (id: string, fx?: VoiceFx | null, into = id) =>
  `${BASE}/performances/${id}/voice?${new URLSearchParams({ mono: '1', ...(into !== id ? { with: into } : {}), ...(fx ? { fx: JSON.stringify(fx) } : {}) })}`;
export type StemKind = 'instrumental' | 'backing' | 'lead';
/** 演唱時的 Key 與速度下的伴奏、和聲或原唱。 */
export const stemUrl = (id: string, stem: StemKind) => `${BASE}/performances/${id}/stem/${stem}`;

/** `for_room` 由伺服器填寫。 */
export type NewImport = Omit<ImportRequest, 'for_room'>;
export const api = {
  info: () => get<ServerInfo>('/info'),
  hardware: () => get<HardwareInfo>('/hardware'),
  settings: () => get<AppSettings>('/settings'),
  scenes: () => get<Scenes>('/settings/scenes'),
  /** `adjust`：切換時順便改的項目；`reset`：用預設值，不用上次的。 */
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
  /** 連同版本，供編輯器使用。以下的 `tag` 是讀到的版本；別人已改過時收到 `conflict`，不會覆寫。 */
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
  imports: () => get<ImportJob[]>('/imports'),
  importSong: (r: NewImport) => post<ImportJob>('/imports', r),
  /** 回答 `asks_name`；`dismiss` 表示維持目前讀到的歌名。 */
  nameImport: (id: string, b: { title: string; artist: string } | { dismiss: true }) =>
    post<ImportJob>(`/imports/${id}/info`, b),
  cancelImport: (id: string) => del(`/imports/${id}`),
  /** mode：改用另一種模式重做；local：不等運算主機，改在這台處理。 */
  retryImport: (id: string, b: { mode?: ImportMode; local?: boolean } = {}) =>
    post<ImportJob>(`/imports/${id}/retry`, b),

  /** 一段文字中的多個連結，或播放清單網址，展開成可勾選的影片（最多 200 首）。 */
  /** 核對後加入歌曲庫。只送改過的欄位；空的代表全部正確。 */
  confirmImport: (id: string, b: Partial<ConfirmRequest> = {}) =>
    post<ImportJob>(`/imports/${id}/confirm`, b),
  confirmImports: (ids: string[]) => post<ConfirmResult[]>('/imports/confirm', { ids }),
  /** 只回傳結果；選定後用 confirmImport 套用。 */
  searchLyrics: (id: string, b: LyricSearch) => post<LyricSearchResult>(`/imports/${id}/search`, b),
  /** 回答 `needs_models`。下載只限擁有者，而且只包含這個工作列出的項目。 */
  answerModels: (id: string, answer: ModelAnswer, all = false) =>
    post<ImportJob>(`/imports/${id}/models`, { answer, all }),
  resolveLinks: (text: string, signal?: AbortSignal) =>
    request<SearchHit[]>('POST', '/import/resolve', { body: { text }, signal }),
  /** 一次匯入多首；個別失敗會反映在各自的工作上。 */
  importBatch: (items: NewImport[], playlist_id?: string | null) =>
    post<ImportJob[]>('/imports/batch', { items, playlist_id: playlist_id ?? null }),

  /** 列表不含 items，只有 count 與 ready。 */
  playlists: () => get<Playlist[]>('/playlists'),
  playlist: (id: string) => get<Playlist>(`/playlists/${id}`),
  createPlaylist: (b: { name: string; shared?: boolean; collaborative?: boolean }) =>
    post<Playlist>('/playlists', b),
  patchPlaylist: (id: string, p: Partial<Pick<Playlist, 'name' | 'shared' | 'collaborative'>>) =>
    patch<Playlist>(`/playlists/${id}`, p),
  deletePlaylist: (id: string) => del(`/playlists/${id}`),
  addToPlaylist: (id: string, song_id: string, key?: number | null) =>
    post<Playlist>(`/playlists/${id}/items`, { song_id, key: key ?? null }),
  /** order：全部項目的 id，依新的順序。 */
  orderPlaylist: (id: string, order: string[]) =>
    patch<Playlist>(`/playlists/${id}/items`, { order }),
  patchPlaylistItem: (id: string, item: string, p: Partial<Pick<PlaylistItem, 'key'>>) =>
    patch<Playlist>(`/playlists/${id}/items/${item}`, p),
  removePlaylistItem: (id: string, item: string) => del(`/playlists/${id}/items/${item}`),

  /** 匯出成 .kara。回傳的網址可直接下載。 */
  exportSongs: (o: ExportOptions) =>
    post<{
      download_url: string;
      name: string;
      bytes: number;
      skipped: { song_id: string; error: ApiError }[];
      expires_at: number;
    }>('/songs/export', o),
  /** 上傳 .kara 之後讀取內容；確認後才用 importArchive 匯入。 */
  archive: (upload_id: string) => get<ArchiveInfo>(`/archives/${upload_id}`),
  importArchive: (
    upload_id: string,
    b: { indexes: number[]; on_duplicate: OnDuplicate; playlist_name?: string | null },
  ) => post<Song[]>(`/archives/${upload_id}/import`, b),

  models: () => get<ModelInfo[]>('/models'),
  downloadModel: (id: string) => post<ModelInfo>(`/models/${id}/download`),
  /** 某個等級與語言需要下載的全部內容。沒給的欄位用目前的設定。 */
  modelPlan: (b: PlanRequest = {}) => post<DownloadPlan>('/models/plan', b),
  /** 這台主機能選的處理方式，不能選的附上原因。 */
  modelOptions: () => get<ModelOptions>('/models/options'),
  /** 只下載列出的項目。 */
  installModels: (ids: string[]) => post<DownloadPlan>('/models/install', { ids }),
  stopDownload: (id: string) => del(`/models/${id}/download`),
  deleteModel: (id: string) => del(`/models/${id}`),
  audioDevices: () => get<AudioDevice[]>('/audio/devices'),
  calibrate: () => post<{ round_trip_ms: number; confidence: number }>('/audio/calibrate'),

  profiles: () => get<Profile[]>('/profiles'),
  createProfile: (b: { name: string; pin?: string; room?: string }) => post<Auth>('/profiles', b),
  login: (profile_id: string, pin?: string) => post<Auth>('/auth/login', { profile_id, pin }),
  /** 從外部網路加入時，room 必須是正確的房號。 */
  /** 沒有名稱時由伺服器取名，例如「訪客 1」。 */
  guest: (name: string, room?: string) =>
    post<Auth>('/auth/guest', { ...(name ? { name } : {}), ...(room ? { room } : {}) }),
  /** 在主機上替現場的人加入的訪客。不發憑證，不影響自己的登入。 */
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
  /** 由新到舊。伺服器分頁回傳，一頁最多 200 筆。 */
  performances: (id: string) =>
    get<Page<Performance> | Performance[]>(`/profiles/${id}/performances`, { limit: 200 }).then(
      (r) => (Array.isArray(r) ? r : r.items),
    ),
  badges: (id: string) => get<Badge[]>(`/profiles/${id}/badges`),
  performance: (id: string) => get<Performance>(`/performances/${id}`),
  /** 本人或擁有者。錄音一起刪除。 */
  deletePerformance: (id: string) => del(`/performances/${id}`),
  /** 只刪除錄音。合唱共用一個檔案，會從每個人的成績移除。 */
  deleteRecording: (id: string) => del(`/performances/${id}/recording`),
  /** 這首歌要開啟錄音、本人沒有退出，否則收到 `forbidden`。剛唱完的成績可能還沒寫入，會收到 `not_found`。`others`：共用同一支麥克風的其他成績，用同一個檔案。 */
  putRecording: (id: string, wav: Blob, others: string[], meta: VoiceMeta) =>
    request<Performance>('PUT', `/performances/${id}/recording`, {
      raw: wav,
      type: 'audio/wav',
      query: { ...(others.length ? { also: others.join() } : {}), meta: JSON.stringify(meta) },
    }),
  /** 一次演唱的全部內容：每個人的成績、聲音與出聲的時間。唱的人與擁有者可以看。 */
  take: (id: string) => get<Take>(`/performances/${id}/take`),
  /** 自動對齊一個人的錄音，約一到兩秒。`delay_ms` 可以直接放進混音；`sure` 是 false 時只是建議，null 是看不出來。 */
  takeDelay: (id: string, signal?: AbortSignal) =>
    request<TakeDelay>('GET', `/performances/${id}/delay`, { signal }),
  /** 混成一個檔案（AAC 或 FLAC），從歌曲開頭起，和歌曲一樣長。網址要帶登入資訊下載。 */
  takeMix: (id: string, mix: TakeMix, signal?: AbortSignal) =>
    request<{ download_url: string }>('POST', `/performances/${id}/mix`, { body: mix, signal }),

  /** 輪播背景的設定與清單。之後的改變由 WebSocket 的 `backgrounds_changed` 送來，內容相同。 */
  backgrounds: () => get<Backgrounds>('/backgrounds'),
  /** order：全部檔案的 id。清單已被別人改過時收到 `conflict`。 */
  orderBackgrounds: (order: string[]) => patch<Backgrounds>('/backgrounds', { order }),
  deleteBackground: (id: string) => del(`/backgrounds/${id}`),

  /** 主機用的 skin 與全部的 skin。改變時 WebSocket 會送 `skins_changed`，再讀一次。 */
  skins: () => get<Skins>('/skins'),
  newSkin: (b: { name: string; author?: string; theme?: SkinTheme }) => post<Skin>('/skins/new', b),
  /** 改名稱、作者、版本、整份 theme 或 `style.css`。CSS 有不接受的寫法時收到 `skin_css`，每一處在 `ApiFail.css`。 */
  editSkin: (
    id: string,
    b: { name?: string; author?: string; version?: string; theme?: SkinTheme; css?: string },
  ) => patch<Skin>(`/skins/${id}`, b),
  deleteSkin: (id: string) => del(`/skins/${id}`),
  skinCss: (id: string) => get<{ css: string }>(`/skins/${id}/css`),
  /** `place` 是資料夾與檔名，例如 `ranks/s`；格式看內容，原本的檔案會被取代。 */
  putSkinFile: (id: string, place: string, f: Blob) => {
    const b = new FormData();
    b.append('file', f);
    return request<Skin>('PUT', `/skins/${id}/files/${place}`, { raw: b });
  },
  deleteSkinFile: (id: string, place: string) => del<Skin>(`/skins/${id}/files/${place}`),
  skinUrl: (id: string) => `${BASE}/skins/${id}/export`,

  room: (code: string) => get<Room>(`/rooms/${code}`),
  /** 換掉本機房間的房號。裡面的人不受影響，會從 room_state 收到新的。 */
  renewRoomCode: (code: string) => post<Room>(`/rooms/${code}/code`),
  /** 不必加入就暫停主機的房間。 */
  pauseRoom: (code: string) => post<void>(`/rooms/${code}/pause`),
  createRoom: (name: string, mode: RoomMode) => post<Room>('/rooms', { name, mode }),
};
