# 系統契約

所有模組的共同約定。型別以 `crates/kara-core/src` 為準，TypeScript 版由它產生在 `web/src/lib/api/types/`（`cargo test -p kara-core --features ts`）。**不要手改產生的檔案。** 要改 kara-core 先確認影響範圍；開發期間只有主負責人能改。

## 1. 通則
- 時間一律毫秒，欄位 `_ms`。音高一律 MIDI（浮點）。音量一律 dB 或 0–1。
- 程式碼、註解、記錄檔用英文或繁中皆可；**介面文案一律繁體中文、專業直白**，經 i18n 字典，不寫死在元件裡。
- 錯誤用 `ApiError { code, message, retryable }`。介面依 code 翻譯，不顯示 message。
- Rust edition 2024、`cargo clippy` 乾淨、不得 `unwrap()` 外部輸入。函式庫用 `thiserror`，執行檔用 `anyhow`。
- 授權：不得引入 GPL/AGPL 的程式碼或連結的函式庫。GPL 工具只能當獨立程序。
- 測試素材只能是自己合成的聲音、公有領域或 CC 授權內容。不要把受版權保護的歌詞或音檔放進 repo。
- 任何外部網路請求的 User-Agent 用 `karaoke/0.1`，不得帶使用者資料。

## 2. 資料夾
```
<data>/                     預設 %LOCALAPPDATA%/karaoke 或 ~/.local/share/karaoke，KARAOKE_DATA 可覆寫
  settings.json             AppSettings
  karaoke.db                SQLite：songs 索引、profiles、performances、rooms、badges
  tools/                    yt-dlp、ffmpeg、uv、deno（版本化）
  models/                   模型檔；KARAOKE_MODELS 可覆寫
  worker-env/               uv 建立的 Python 環境
  tls/  uploads/  avatars/  recordings/  logs/
  library/<song_id>/        歌曲包；library_path 可改
    song.json  chart.json  f0.json  conflicts.json  candidates.json
    original.flac  instrumental.flac  lead.flac  backing.flac  vocals.flac
    video.mp4（H.264/AAC 或原檔 VP9/AV1，無聲軌亦可）  cover.jpg
```
開發時可以用 `KARAOKE_DATA`、`KARAOKE_MODELS` 指定資料與模型的位置。音軌皆為 48 kHz 立體聲、長度完全相同、起點對齊影片 0 秒。

## 3. REST `/api/v1`
JSON。登入用 `Authorization: Bearer <token>` 或 cookie `kara_token`。列表支援 `?q=&lang=&sort=&limit=&cursor=`，回 `{ items, next_cursor, total }`。

| 方法 路徑 | 說明 | 回應 |
|---|---|---|
| GET /info | 免登入 | ServerInfo |
| GET /hardware | 擁有者 | HardwareInfo |
| GET·PATCH /settings | 擁有者。PATCH 為 JSON merge patch | AppSettings |
| POST /setup | `{scenario, owner:{name,pin?}, library_path?, tier, languages?}`，僅限未完成設定時 | `{token, settings}` |
| GET /songs | `sort=recent|title|artist|played|added|difficulty`；`filter=favorites|review|unsung` | 列表 Song |
| GET·PATCH·DELETE /songs/{id} | PATCH 限標題等中繼資料 | Song |
| GET·PUT /songs/{id}/chart | PUT 供編輯器存檔。GET 的 `ETag` 是版本；PUT 帶 `If-Match` 時，別人已改過則回 409 `conflict`，不覆寫 | Chart |
| GET /songs/{id}/f0 | | F0Track |
| GET /songs/{id}/conflicts · POST …/conflicts/{cid} `{use_heard}` | | LyricConflict[] |
| GET /songs/{id}/lyrics/candidates · POST …/lyrics/apply `{origin, external_id}` 或 `{text}` | 重新對時，回 job | LyricCandidate[] / ImportJob |
| POST /songs/{id}/reprocess `{stages:[Stage]}` | | ImportJob |
| GET /songs/{id}/files/{name} | 支援 Range、ETag、長快取 | 檔案 |
| GET /songs/{id}/export?format=lrc|elrc|ass|ttml|ultrastar|srt | | 檔案 |
| GET /songs/{id}/leaderboard?since= | 每人最佳一筆；`since`（UnixMs）只算之後的成績 | Performance[] |
| GET /search?q=&platform= | 線上搜尋 | SearchHit[] |
| POST /imports ImportRequest | | ImportJob |
| GET /imports · GET·DELETE /imports/{id} · POST …/{id}/retry | | ImportJob |
| POST /uploads | multipart `file` | `{upload_id, name}` |
| GET /models · POST·DELETE /models/{id}/download · DELETE /models/{id} | DELETE …/download 停止下載 | ModelInfo[] |
| POST /models/plan · POST /models/install · POST /imports/{id}/models | 見「演唱語言與下載清單」 | DownloadPlan / DownloadPlan / ImportJob |
| /models/tiers、/tools、/storage、/library/rescan、/tokens | 見「設定頁的維護端點」 | |
| GET /audio/devices · POST /audio/calibrate | 原生音訊 | AudioDevice[] / `{round_trip_ms, confidence}` |
| GET /profiles | 選人畫面用 | Profile[] |
| POST /profiles `{name, pin?, avatar?}` | | `{token, me}` |
| POST /auth/login `{profile_id, pin?}` · GET /auth/guest（下一個訪客名稱）· POST /auth/guest `{name?, room?}` · POST /auth/logout | | `{token, me}` |
| GET·PATCH /me | profile、singer、ui、pin、failed_logins_seen | Me |
| PUT /me/avatar · PUT /me/banner | 圖片本體 | Profile |
| PUT·DELETE /me/favorites/{song_id} | | 204 |
| GET /profiles/{id} · …/stats · …/performances · …/badges | | Profile / ProfileStats / Performance[] / Badge[] |
| POST /performances · GET·DELETE /performances/{id} · PUT …/{id}/recording | | Performance |
| GET /rooms/{code} · POST /rooms `{name, mode}` | | Room |
| GET /qr.svg?text= | | SVG |
| GET /openapi.json · GET /docs | | |
| WS /ws | 見 protocol.rs：先送 Hello | |

伺服器同時提供前端靜態檔（內嵌 `web/dist`），所有非 `/api` 路徑回 index.html。

## 4. Rust 模組介面
```rust
// kara-dsp（不得依賴 std::thread 或檔案；要能編成 wasm）
pub struct PitchDetector; impl { new(sample_rate: f32) ; listening(sample_rate: f32) /* 麥克風用，加上小模型 */ ; push(&mut self, mono: &[f32], out: &mut Vec<RawPitch>) }   // MPM，hop 10 ms
pub struct Scorer; impl { new(chart: &Chart, part: Part, key: i8, difficulty: Difficulty); push(&mut self, f: PitchFrame) -> Option<LiveScore>; seek(&mut self, ms: f64); finish(self) -> ScoreResult }
pub struct BleedCanceller; impl { new(sr, max_delay_ms); process(&mut self, mic: &mut [f32], reference: &[f32]) }
pub fn analyze_range(notes: &[Note]) -> Option<VocalRange>; pub fn estimate_difficulty(...) -> f32; pub fn difficulty_parts(chart: &Chart) -> Option<DifficultyParts>; pub fn suggest_key(song: &VocalRange, singer: &VocalRange) -> i8;

// kara-audio：原生引擎，獨立執行緒，指令以 channel 傳入
pub trait StageAudio: Send { load(SongPaths, &Chart), play, pause, seek, set_transport(&Transport), set_mics(&[MicConfig]), position_ms() -> f64, events() -> Receiver<AudioEvent> }  // AudioEvent::{Pitch, Live, Ended, DeviceLost, Position}
pub fn list_devices() -> Vec<AudioDevice>; pub fn calibrate(...) -> Result<Calibration>;

// kara-media
#[async_trait] pub trait MediaSource { platform(), matches(url) -> bool, search(q, limit) -> Vec<SearchHit>, probe(url) -> MediaInfo, fetch(url, opts, progress) -> FetchedMedia }
pub struct Tools; // 安裝、更新、定位 yt-dlp / ffmpeg / deno
pub async fn decode_to_flac(...); pub async fn loudness(...); pub fn dominant_color(...);

// kara-lyrics
#[async_trait] pub trait LyricProvider { origin(), search(&SongQuery) -> Vec<LyricCandidate>, fetch(id) -> RawLyrics }
pub fn verify(raw: &RawLyrics, heard: &[HeardSegment], lang) -> Verification { score, offset, pieces, conflicts, verdict: Accept|Patch|Reject }
pub fn annotate(lines: &mut [Line], lang, heard_kana: Option<..>);  // ruby、roman、切 token
pub mod formats { lrc, elrc, yrc, qrc, krc, ttml, ass, srt, ultrastar }

// kara-ml
#[async_trait] pub trait MlEngine { separate, transcribe, align, melody, detect_language, unload }  // WorkerEngine（Python）與 NativeEngine（ort）兩種實作
pub struct ModelStore; pub fn detect_hardware() -> HardwareInfo; pub struct GpuGate; // VRAM 排隊

// kara-pipeline
pub struct Pipeline { submit(ImportRequest), cancel(id), subscribe() -> broadcast::Receiver<PipelineEvent> }
```
`HeardSegment { start_ms, end_ms, text, tokens: Vec<{text,start_ms,end_ms,confidence}> , lang}` 定義在 kara-lyrics，kara-ml 重用。

## 5. Python worker（`workers/ml`）
以 stdio 傳 JSON Lines，UTF-8，一行一則。stdout 只能有協定訊息，記錄寫 stderr。啟動後先送 `{"event":"ready","version":1}`。
```
→ {"id":1,"method":"separate","params":{...}}
← {"id":1,"event":"progress","value":0.42,"done":null,"total":null}
← {"id":1,"result":{...}}   或   {"id":1,"error":{"code":"gpu_out_of_memory","message":"..."}}
→ {"id":2,"method":"cancel","params":{"target":1}}
```
| method | params | result |
|---|---|---|
| probe | | `{torch, cuda, device, vram_total_mb, vram_free_mb}` |
| ensure_models | `{ids, mirror?}` | `{paths}`，回報下載進度 |
| separate | `{input, out_dir, model, karaoke_model?, stems}` | `{files:{instrumental,vocals,lead,backing}}` 48k FLAC，長度等於輸入 |
| transcribe | `{input(人聲), lang?, model}` | `{lang, segments:[HeardSegment]}` |
| align | `{input(主唱；有不確定的行時再對一次完整人聲), lang, model, lines:[{id,text,tokens:[..],start_ms?,end_ms?}]}` | `{lines:[{id,tokens:[{start_ms,end_ms,confidence}]}]}` |
| melody | `{input(主唱), f0_model, note_model, bpm?}` | `{f0:{hop_ms,cents,rms_db}, notes:[Note 不含 line/token], bpm?, beats_ms?, talk_ms?:[[起,迄]]}`（`talk_ms`：在講話或饒舌、不是在唱的時段；沒有偵測模型時是 null） |
| detect_language | `{input}` | `{lang, confidence}` |
| unload | | 釋放 VRAM |

一次只在 GPU 留一個模型家族；OOM 時先縮小區塊重試，再回錯誤。**不得終止其他程序來騰出 VRAM。**

## 6. 前端
Svelte 5（runes）＋ TypeScript ＋ Vite，SPA。路由與骨架在 `web/src/app`，共用元件 `web/src/lib/ui`，API 客戶端 `web/src/lib/api`，狀態 `web/src/lib/state`，文案 `web/src/lib/i18n`。設計規範見 [DESIGN.md](../DESIGN.md)。
舞台引擎介面 `web/src/stage/engine/types.ts`：`BrowserEngine`（WebAudio + AudioWorklet + WASM）與 `NativeEngine`（指令送伺服器）實作同一介面。

## 7. 時鐘
客戶端每 5 秒送 `Ping`，取 RTT 最小的樣本估算伺服器時差。舞台是播放位置的權威，每秒回報 `Position`；其他裝置依 `Transport` 推算。

## 8. 建置
- 建置方法見 [INSTALL.md](INSTALL.md#自行建置)。
- 只改自己負責的資料夾。新的外部相依寫在自己的 Cargo.toml。

## 補充決定（2026-12-23）
- `Chart.offset_ms` 是使用者微調的整體位移。實際時間 = 存檔時間 + `offset_ms`，歌詞行、字、音符、`beats_ms` 都要加；存檔的值不變。`Scorer` 會自己對音符加，呼叫端不要先加一次。
- 音高時間戳要扣掉 `BleedCanceller::latency_ms()`。每一格都要送進 `Scorer`，包含沒有聲音的格。
- `LiveScore.last_line` 與 `techniques` 只含新事件；`combo` 以音符計。
- `ScoreResult.total` 只算唱過的部分；排行榜與個人最佳需達最低 `coverage`。
- 改了 `kara-dsp` 要重跑 `scripts/build-wasm`。
- `<data>/cache`：媒體快取，由 `kara-media` 管理；伺服器啟動時與每天各呼叫一次 `prune`。
- 匯入順序：先 `remux_video`，把得到的 `zero_s` 交給 `decode_to_flac`，影音才會對齊。
- `dominant_color` 可能是 `None`；UI 用中性灰當預設。
- 線上搜尋縮圖一律加 `referrerpolicy="no-referrer"`。
- 本機檔用 `sources.local()`，不經 `for_url`。伺服器只允許擁有者讀取，且要檢查路徑。
- 一般網址匯入（YouTube、Bilibili 以外）只開放給擁有者；yt-dlp 的轉址不受內網檢查。
- `JobState::DownloadingModel`：匯入等模型下載時的狀態，`progress` 照樣回報；UI 視為進行中。
- `ServerMessage::BadgeEarned { profile, badge }`：伺服器在存成績後發給房間。
- `Stack::open` 必須使用 `AppSettings.library_path`；歌曲檔一律經 `Library::update` 寫入，不可自行寫 `song.json`。
- `sections`、`preview_ms`、段落與音檔時間以音訊為準，**不加** `Chart.offset_ms`。
- 伺服器另有的端點與代碼（WS `?client=`、關閉碼 4400/4401、設定碼、`GET /setup`、`/tls`、`/rooms/{code}/chain`、`/performances/{id}/recording`）以 `crates/kara-server/README.md` 為準。
- `kara-audio` 的實際介面以 `crates/kara-audio/README.md` 為準（`StageAudio` 用 `&self`，多 `unload`、`set_singers`、`finish`；事件多 `DeviceRestored`、`Error`）。校正信心 ≥0.5 時，伺服器把結果存進 `AudioSettings.round_trip_ms`。
- **麥克風效果 `VoiceFx`（kara-core/src/fx.rs）**：取代 `MicConfig.reverb`。殘響、Echo（可跟節拍）、三段等化、壓縮、齒音、音準修正、和聲、變聲（音高與共鳴），10 個內建組合。DSP 放 `kara-dsp::voice`，原生與瀏覽器共用。評分一律用原始歌聲。
  - WS `set_mic_fx`、`set_mic_gain`：麥克風目前的使用者或房主可改；伺服器先 `clamped()`。變更即時生效。
  - `SingerPrefs.fx` 有值時，該使用者唱歌期間覆蓋麥克風設定，唱完還原。
  - 需要軟體監聽的效果（音準修正、變聲）在硬體監聽時不套用到乾聲，UI 要說明；殘響、Echo、和聲仍可用。

## 歌單與預先準備（2026-12-24）
- 用途：前一天先把要唱的歌丟進歌單，系統在背景下載處理；隔天整張加入待唱清單。
- `GET·POST /playlists`、`GET·PATCH·DELETE /playlists/{id}`、`POST /playlists/{id}/items {song_id, key?}`、`PATCH /playlists/{id}/items {order:[id]}`、`PATCH·DELETE /playlists/{id}/items/{item}`。訪客只能看共享歌單。
- `POST /import/resolve {text}` → `SearchHit[]`：一段文字裡的多個連結，或 YouTube／Bilibili 播放清單（上限 200 首），展開後讓使用者勾選。
- `POST /imports/batch {items:[ImportRequest], playlist_id?}` → `ImportJob[]`。一首失敗不影響其他。
- WS：`enqueue_playlist`、`playlist_changed`。

## 歌曲檔 `.kara`
- ZIP（FLAC、MP4、JPG 不再壓縮，支援 ZIP64、可邊產生邊下載）。內容：`manifest.json`（`format: 1`、產品版本、建立時間、歌單名稱、每檔大小與 SHA-256）與 `songs/<序號>/` 下的完整歌曲包（不含 `work/`、成績、加入者、本機路徑）。一個檔可以有一首或整張歌單。
- 匯入後直接可唱，不需模型、不需網路。
- `POST /songs/export`（ExportOptions）→ `{download_url}`；`GET /exports/{id}` 串流下載，支援 Range；檔名「歌手 - 歌名.kara」。
- `POST /uploads` 上傳 `.kara` 後，`GET /archives/{upload_id}` → `ArchiveInfo`；`POST /archives/{upload_id}/import {indexes, on_duplicate, playlist_name?}` → `Song[]`。大檔分段上傳、可續傳。
- 安全：檔名只接受白名單，防路徑穿越、壓縮炸彈與超大檔；逐檔比對 SHA-256；媒體用 ffprobe 檢查；JSON 走一般驗證；先放暫存資料夾，全部通過才移入曲庫。

## 待唱清單完整功能（2026-12-24）
- 點歌、插播、立即播放（`play_now`）、整張歌單加入、拖曳排序、置頂、刪除、洗牌、清空、復原（`undo_queue`，保留 20 步）、暫停點歌（`lock_queue`）、公平輪唱、每人上限、是否允許重複、每種動作誰可以做（見下）。
- **派對規則的權限**：`PartyLevel = owner | members | everyone`，每種動作各一個，預設 `members`；匯入與換我唱是 `everyone`。
  | 欄位 | 涵蓋 |
  |---|---|
  | `can_skip` | 切掉別人的歌、`seek`、`restart`、`set_loop`；`play_now` 會切掉別人時也要有 |
  | `can_insert` | 插播（`next`）、`play_now` |
  | `can_reorder` | `move_item`、`shuffle_queue` |
  | `can_control` | 別人的歌：暫停、繼續、Key、速度、音量、補唱，與 `update_item`（含待唱的歌與歌手） |
  | `can_sing` | `sing_now`：接手目前這首歌或加入一起唱。預設 `everyone` |
  | `can_import` | 新增歌曲、上傳、讀取連結 |
  | `can_clear` | `clear_queue`、刪除別人點的歌 |
  | `can_lock` | `lock_queue`。暫停點歌時，這些人仍能點歌，但是訪客一律不行 |
  - 一律可以：房主、主機上沒有登入的舞台、線上房間的主持人（建立的人在房間裡時就是他）。登入成員的舞台照成員的權限。
  - 自己點的或自己唱的歌，本人一律可以調整、切掉、刪除；插到前面仍要 `can_insert`。
  - 復原別人的操作要 `can_reorder`，牽涉到刪除的還要 `can_clear`；復原自己的不限。
  - `sing_now {replace}`：送出的人自己上場。`replace` 是分部，接替那個人，麥克風留在原位；`null` 是加入一起唱，最多 4 人。只限本機房間的 `ready` 與 `singing`；沒有登入回 `unauthorized`，已經在唱時沒有作用。自己有固定的麥克風或手機麥克風時用自己的。
  - 主機上固定給「目前沒在唱的人」的麥克風會自動分配給正在唱的人，兩支麥克風輪流傳也不必改設定。
  - 舊名稱 `guests_can_skip/import/insert/reorder/control` 仍可讀取（設定檔、`PATCH /settings`、房間狀態）：`true` 是 `everyone`，`false` 是 `members`。回應只用新名稱。
- `party.start_countdown_s`（0–15，預設 4）：載入後倒數幾秒開始。0 是不倒數，停在 `ready` 等人送 `play`。倒數中改設定時重新倒數。
- `party.host_name`（最多 40 個字，預設產品名稱，空白等於恢復預設）：也在 `ServerInfo.host_name`，並且是本機房間的 `Room.name`。
- `party.singer_defaults {guide_level, fill_in}`：新帳號與新訪客的初始值，不影響現有的人。沒有個人設定的人唱歌時，換人後也回到這裡的導唱音量與補唱。
- 每首可單獨設定演唱者、Key、速度。
- `Room.history`：已唱與切掉的歌；可再次點歌、可存成歌單（`save_queue`）。
- 待唱清單、歷史、目前歌曲都存進資料庫，伺服器重啟後恢復（目前歌曲從頭、暫停狀態）。
- UI 顯示：總時長、每首預計開始時間、點歌者、是否已可唱。

## 簡易模式與一次性點歌（2026-12-24）
- `ImportMode::Simple`：不跑任何模型。流程只有 Fetch → 搜尋歌詞 → Package。用於辨識不出來或不需要評分的歌。
  - 歌詞只採用時長相符的逐行或逐字同步歌詞，直接用來源的時間；只有純文字時顯示為可捲動的靜態歌詞；都沒有就只放影片。使用者可調整整體位移、換另一份歌詞。
  - 變調、變速、麥克風效果、錄音照常可用。原唱／伴奏音量不可用（沒有分離），不顯示音高與分數，不進排行榜。
  - 曲庫標示「簡易」。之後可以用 `reprocess` 升級成 Full；Full 的歌也能在點歌時選擇這次不評分（`QueueItem.scoring=false`）。
- `ImportRequest.temporary=true`（**一次性點歌**）：在點歌畫面直接搜尋線上影片並排入待唱清單，不必先新增。預設 Simple、下載夠播放就能唱。`Song.temporary` 的歌不出現在曲庫、不算進統計，離開待唱清單與歷史（保留 24 小時供再次點歌）後刪檔。`PATCH /songs/{id} {temporary:false}`＝「保留到曲庫」。
- 一般點歌從曲庫點；「新增歌曲」永遠保留。
- `ImportJob.mode`、`temporary`：畫面據此標示。`POST /imports/{id}/retry` 可帶 `{mode}`，用另一種模式重跑（失敗或已完成的工作都可以）；`stages` 只列出適用的階段。

## 運算主機（2026-12-24）
情境：聚會現場的筆電沒有顯示卡，接上喇叭、麥克風和螢幕；家裡有顯示卡的電腦負責跑模型。
- 現場電腦執行**自己的**伺服器（房間、待唱清單、手機遙控、播放、麥克風、評分全在本機，延遲不受網路影響），只有需要模型的匯入交給 `ModelSettings.compute_host`。
- 配對：運算主機在「設定 → 多台分工」開啟並產生一次性 6 位數配對碼（10 分鐘有效、錯 5 次作廢）；現場電腦輸入網址＋配對碼換到長期 token（只存雜湊，可列出與撤銷，權限僅限運算工作與已授權的歌單，不能讀帳號、設定、錄音）。預設關閉。只接受 https 或 Tailscale／私人網段。
- API（`/api/v1/compute`，token 驗證）：`POST /pair`、`GET /status`（名稱、版本、GPU、排隊數）、`POST /jobs`（ImportRequest；檔案先用下方的續傳端點上傳）、`GET /jobs/{id}`、`GET /jobs/{id}/events`（SSE，可續傳）、`DELETE /jobs/{id}`、`GET /jobs/{id}/archive`（`.kara`，支援 Range 續傳）、`GET /playlists`、`GET /playlists/{id}/songs`（曲庫同步用，附 fingerprint）、`GET /songs/{id}/archive`。
- 現場端：匯入工作照常出現在本機進度清單（`JobState` 對應遠端狀態，標示在哪台處理）；完成後下載 `.kara` 並匯入本機曲庫。斷線自動重試與續傳；連不上時可選等待、改用簡易模式、或用本機 light 級。已在本機的歌不受影響。
- **出門前同步**：從運算主機選歌單「全部下載到這台」，顯示總大小、可續傳、略過已有的歌。
- 運算主機的工作在 24 小時後清除，除非對方選擇也保留在主機曲庫（預設保留，擁有者可關）。
- 替代做法：現場電腦只開瀏覽器連到家裡的伺服器也能唱（BrowserEngine 在現場處理聲音），但需要全程連線與 https，影片與伴奏都走網路。介面要說明兩者差別，推薦前者。

- 補充：檔案用 `POST /compute/uploads` 開始、`GET·PUT·DELETE /compute/uploads/{id}` 續傳；`POST /compute/jobs?key=` 帶同一個 `key` 重送不會重複建立；`POST /compute/jobs/{id}/info` 補歌曲資訊；`DELETE /compute/pair` 由現場電腦撤銷自己的 token。重新處理與套用歌詞不會送到運算主機。

### 運算主機：擁有者端點（畫面用，一般登入且限擁有者）
型別在 kara-core `import.rs`：`ComputeStatus`、`ComputePlaylist`、`ComputeSync`、`ComputeShare`、`ComputeClient`；`JobState::WaitingForHost`、`ImportJob.host`。
- 現場電腦：`POST /compute/host {url, code?, for?, download?}` → `ComputeStatus`（配對碼錯誤或過期＝forbidden，連不上＝offline）；`GET`、`DELETE /compute/host`（中斷連線，連得到時一併撤銷對方的 token）；`GET /compute/host/playlists` → `ComputePlaylist[]`；`POST /compute/host/sync {playlist_ids}`（也用來續傳）、`GET`（→ `ComputeSync | null`）、`DELETE`（停止並保留已下載的歌）。
- `prefer` 用 `PATCH /settings`；token 缺少或為空字串時保留原值，不得經由 PATCH 改 `url` 而沿用舊 token（換網址必須重新配對）。
- 運算主機：`GET`、`PATCH /compute/share {enabled?, process?, library?, keep?, playlists?}`、`POST /compute/share/code`、`DELETE /compute/share/clients/{id}` → 皆回 `ComputeShare`。`enabled=false` 時所有 token 端點一律拒絕。
- `POST /imports/{id}/retry` 另接受 `{local:true}`；工作在 `waiting_for_host` 時也可以帶 `mode` 或 `local`，對應「等待、簡易模式、在這台處理」。遠端已送出的工作要一併取消。

## 多台分工（2026-12-24）
每台自己決定兩件事：歌曲存放在這台或另一台（`AppSettings.library_host`）、新歌由這台或另一台處理（`models.compute_host`）。兩者可以是同一台、不同台，或都留在這台，幾台都可以。演唱、麥克風與評分永遠在現場那台。
- `POST /compute/host` 的 `for` 是 `["process","library"]` 的任意組合，省略時為 `["process"]`。已為另一個用途配對過同一個網址時，可以省略 `code`，兩個用途共用憑證。
- 分享端的 `process`、`library` 分別開放；沒有開放的用途回 `feature_disabled`。`library` 開放所有非暫時的歌，所以會取代歌單勾選。
- 還沒下載的歌以 `Song.away=true` 列在現場的曲庫：`playable=false`、沒有音檔、歌詞與影片。點歌時先下載，完成後自動加入待唱清單，保留當時選的 key、插播與演唱者。`download=all` 會在背景抓完所有歌。
- 連接後新增的歌自動送到歌曲庫。連接前就有的歌要由擁有者按下送出（`POST /compute/library/sync {older:true}`）。
- 下載工作是一般的 `ImportJob`，`library_song` 是要下載的那一首，待唱清單與匯入頁據此顯示「下載中」。歌曲庫連不上時狀態是 `waiting_for_host`，恢復後自動繼續；不能改用簡易模式或在這台處理。
- 衝突規則：兩邊都改過時保留這台的版本；正在播放的歌不替換；刪除這台的檔案後變回 `away`；歌曲庫刪除的歌，下載過的保留、沒下載的從清單移除。
- 歌曲庫也可以設定自己的 `compute_host`，把新歌再轉交出去。`ComputeStatus.path` 列出經過的電腦。請求帶 `via`，最多經過 4 台；指回自己回 `invalid_input`，連成圈回 `conflict`。
- 現場端：`GET`、`DELETE /compute/library`，`POST /compute/library/sync`，`PATCH /settings {library_host:{download}}`。分享端（token）：`GET`、`POST /compute/songs`，`GET /compute/songs/{id}/archive`、`/cover`，`POST /compute/songs/{id}/confirm {title, artist}`。

## 被分到和聲的主唱（2026-12-24）
分離模型偶爾把主唱的句子放進和聲音軌，那幾句就沒有音高也沒有導唱。分析旋律前先用歌詞的時間逐句檢查：正式歌詞句（不含標示為和聲的句子）在主唱音軌大多沒有聲音、在和聲音軌有聲音時，把那段搬回主唱音軌，前後各 30 ms 淡入淡出。失敗只記錄警告，不影響這首歌完成。
- 之前處理過的歌要重新分析旋律才會套用。
- 兩人同時唱不同旋律時仍然只有一條音高線。

## 短版與漏句的歌詞（2026-12-24）
- 錄音是短版、只找得到完整版歌詞時，用聽到的內容找出唱了哪幾句，其他句子不放進歌裡。從中間開始、中間剪掉一段的也可以；每一段各自換算歌詞庫的時間。
- 對齊模型把句子放錯時，前後的句子都符合歌詞庫的時間才改用歌詞庫的時間。頭尾的句子只有一邊可以參考，所以緊鄰的四句中至少三句要符合，而且間隔不超過 15 秒。
- 人聲聽不懂、改用唱和停的位置配對歌詞時，如果另一個來源在有人聲的空檔有歌詞，就補進來。

## 清單錯誤碼、派對規則與歌單封面（2026-12-24）
- 錯誤碼：重複點歌 `queue_duplicate`、每人上限 `queue_limit`、清單已滿 `queue_full`、暫停點歌 `queue_locked`、歌曲未完成 `song_not_ready`、房間已滿 `room_full`；HTTP 狀態皆 409。`conflict` 只用於真正的版本衝突。
- `Room.party`：派對規則，隨 `room_state` 廣播；設定改變時立即更新所有房間。
- `Playlist.covers`：前四首歌的封面與主色，列表與內容 API 都提供。

## 沒有歌曲資訊的檔案（2026-12-24）
例如檔名是 `audio.mp3`、`aaa.mp3` 且沒有標籤。
1. 依序採用：使用者填的 → 檔案標籤 → 影片標題 → 有意義的檔名。`audio`、`track 01`、`錄音`、純數字或亂碼檔名視為沒有資訊，不拿去搜尋。
2. 仍然不知道時照常分離與辨識，再用模型聽到的幾句歌詞反查（支援以歌詞內容搜尋的來源；只送幾個短句，不上傳聲音），並以整首核對確認。通過核對才自動填入，否則只列為建議。
3. 不確定時設定 `ImportJob.needs_info`（最多 5 個建議）。工作不停下：先用聽寫的歌詞完成，歌曲可以先唱。
4. 使用者選建議或自己輸入 → `POST /imports/{id}/info {title, artist, lang?, lyrics?}`：只重跑歌詞搜尋、核對、對時、封裝，不重跑分離與音高。`{dismiss:true}` 表示維持現狀。歌曲完成後也能從歌曲資料頁做同樣的事。

## 歌詞與音符的版本檢查（2026-12-24）
- 版本是 `chart.json` 內容的雜湊，內容不變則版本不變：`Library::chart_revision(id) -> Result<(Chart, String)>`。
- `Pipeline::save_chart_if(chart, expected: Option<&str>) -> Result<(Arc<Song>, String)>`：版本不同回 `conflict`，成功回新版本。`expected` 為 None 時不檢查；`save_chart(chart)` 等同不檢查。
- REST：`GET /songs/{id}/chart` 與 `PUT` 的回應都帶 `ETag`。`PUT …/chart`、`POST …/conflicts/{cid}`、`POST …/lyrics/apply` 都可帶 `If-Match`：與目前版本不同時回 409 `conflict`，不寫入也不建立工作；不帶或為 `*` 時不檢查。還沒有歌詞時版本是空字串（`If-Match: ""`）。處理衝突的回應也帶 `ETag`，是寫入後的新版本。
- 換歌詞的工作若帶了版本，每次寫入歌詞前會再檢查。執行中有人存檔時，工作以 `failed`、錯誤碼 `conflict` 結束，保留對方的內容；此時歌詞可能已經換過、但還沒完成對時。重試同一個工作仍會失敗，要用目前的版本重新套用。
- `Pipeline::resolve_conflict_if(song_id, conflict_id, use_heard, expected) -> Result<(Vec<LyricConflict>, String)>`、`Pipeline::apply_lyrics_if(song_id, choice, requested_by, expected) -> Result<ImportJob>`。
- 網頁編輯器在這三個動作都送版本，收到 409 時讓使用者選擇保留對方的內容或覆蓋；覆蓋只針對畫面上顯示的那個版本，之後又有人存檔會再問一次。
- 匯入階段、調整時間差、處理衝突也會改變版本。
- 還沒對時的句子（`start_ms`、`end_ms` 皆為 0）可以和已對時的句子一起存，方便分次敲時間。
- 存檔後依內容重算 `readiness.lyrics`、`timing`（每一句都有時間才算）、`melody`。

## 手機麥克風直送主機（2026-12-24）
主機使用原生音訊時，本機房間的手機把未壓縮的聲音直接送到主機：`GET /api/v1/mic?client=<與 /ws 相同的重連碼>`（WebSocket）。瀏覽器播放的舞台與線上房間仍走 WebRTC。
- 流程：手機送 `{"type":"hello","version":1}` → 主機回 `{"type":"ready","mic_id","server_ms"}`。`server_ms` 是音訊時鐘的毫秒，與 `/ws` 的 `server_time` 無關，只用在這條連線。
- 手機每秒送 `{"type":"ping","t"}`，主機回 `{"type":"pong","t","server_ms"}`，用來換算收音時間，也代表手機還在；4 秒沒有訊息就收走麥克風。
- 聲音是二進位訊息，小端：`u16` 版本（1）、`u16` 樣本數（1–4800）、`u32` 取樣率（8000–48000）、`f64` 第一個樣本的編號、`f64` 收音時間（以 `server_ms` 計，未知為 NaN）、`i16` 單聲道樣本。建議每包 8 ms。沒送出的聲音，編號仍要前進。
- 主機每秒送 `{"type":"status","latency_ms","jitter_ms","loss_pct","weak","speaker","muted"}`。`latency_ms` 從手機收音到混音器，不含喇叭。補出來的聲音超過 4 % 或延遲超過 160 ms 時 `weak` 為 true。
- 拒絕或結束前送 `{"type":"error","code"}`：`unauthorized`（不是本機房間目前連線的成員）、`not_local`（不在區域網路）、`feature_disabled`、`audio_device_unavailable`、`too_many_microphones`、`replaced`（同一人開了另一條）、`invalid`；`idle`、`restart` 可以直接重連。
- 每人一支、主機共 8 支（含接在主機上的）。比實際時間快的聲音會被丟掉。
- 麥克風在 `Room.mics`（`device_id: "external"`、id 為 `phone-<member_id>`）與 `Room.phone_mics`，不寫入設定。
- `ClientMessage::SetPhoneMic`：`speaker` 由本人或主持人設定，預設關閉，只評分與錄音；開啟後以 −12 dB 播放完整人聲，`MonitorMode::Off` 時仍無聲。從喇叭播放時套用「防嘯叫」（見下）。`muted` 只有主持人能設定，靜音時不評分也不錄音。
- `kara-audio`：`Engine::add_external_mic(id, label, part) -> ExternalMic`，`push(samples, rate, Capture { index, at_ns })`；丟掉它就移除。同一個 id 再加入會延續分數。

## 設定頁的維護端點（2026-12-24）
除另外註明外限擁有者。欄位細節見執行中伺服器的 `/api/v1/docs`。
- 工具：`GET /tools?check=true`（帶 `check` 才上網查新版）、`POST /tools/{id}/update`（背景執行，進度在 `updating`）、`POST /tools/{id}/rollback`。`id` 為 `GET /tools` 列出的代號。
- 處理方式：`GET /models/options`（成員；首次設定時依設定碼規則）回傳 `ModelOptions`：三個預設（`fast`、`balanced`、`best`）各自代表的 `tier`、`overrides`、`split_backing`，每項工作可選的模型，以及不能選的原因 `blocked`。內容依硬體而不同。選用預設就是把這三個欄位存進 `PATCH /settings`。設定更新或首次設定時，這台不能執行的組合、不認得的模型、做不了那項工作的模型都回 `invalid_input`，不會儲存。
- 模型：`GET /models/tiers`（成員）列出各等級用到的模型、總大小與最大 VRAM；`DELETE /models/{id}/download` 停止下載，已下載的部分保留。
- Cookies：`GET /import/cookies` 回 `[{platform, added_at, signed_in, expires_at}]`（`youtube`、`bilibili`），`PUT /import/cookies/{platform}` 的內容是 Netscape 格式的 cookies.txt，只留下該網站的部分，沒有就回 `invalid_input`；`DELETE` 移除。檔案在資料夾的 `cookies/`，任何端點都不回傳內容，也不進備份。舊的 `import.cookies_file` 仍有效，沒有匯入時才使用。
- 等待顯示卡記憶體：`models.start_vram_mb` 為 `null` 時依模型的最低需求（`models.json` 的 `vram_min_mb`，沒有就用 `vram_mb`）加上保留給其他程式的 768 MB；有值時達到就開始，即使低於需求。開始後依當下可用的記憶體決定一次處理的份量。取代舊的 `min_free_vram_mb`，讀取設定檔時會轉換。
- 空間：`GET /storage` 回 `{categories:[{id,bytes}], total, library_free, data_free}`。網頁把 `id` 合併成歌曲、模型與工具、錄音、輪播背景、暫存、其他；不認識的 `id` 算入其他。
- 曲庫：`POST /library/rescan` 重新讀取資料夾，回 `{songs}`。只移除確定已經刪掉的歌曲，並一併從各房間的清單拿掉。曲庫資料夾有一個記號檔 `.kara-library`：資料夾讀不到、變空，或同一個位置換成別的資料夾（例如外接硬碟沒接上）時保留全部歌曲。從設定更換 `library_path` 時以新的資料夾為準。
- 設定檔損壞時改用 `settings.json.bak`（上次儲存的內容），原檔留為 `settings.damaged.json`。啟動時不合理的值改用預設值；自訂憑證讀不到時設定不變，只有 HTTPS 不開啟。
- `GET /songs?q=` 的每個詞可以是文字、拼音或拼音首字母、注音（ㄇㄅㄔ、ㄇㄛˋㄅㄢ、末ㄅㄔ 都能找到「末班車」，不看聲調，多音字的讀法都算）、羅馬字、韓文初聲。只有首字時從歌名或歌手的開頭比對。
- API 憑證：`GET·POST /tokens`、`DELETE /tokens/{id}`，成員管理自己的。`POST {name, scope, expires_days?}` 的回應含 `token`，只顯示這一次。`scope`：`read` 只能讀取與觀看，`control` 等同成員；擁有者的憑證也沒有擁有者權限。需要 `features.public_api`，關閉時全部失效。
- 麥克風：音量調整是 WebSocket 的 `set_mic_gain {mic_id, gain_db}`（−60 至 24 dB）。`GET /audio/status` 的 `levels` 是每支麥克風的即時音量，`monitor` 是實際的監聽方式（所有人可讀，遙控頁用來說明哪些效果聽不到）；主機沒有使用原生音訊引擎時整個回應為 null。
- 介面語言：`ui.language`（`zh-Hant`、`zh-Hans`、`en`、`ja`），`null` 為依裝置的語言。沒有登入時存在瀏覽器。
- 點歌前先確認：`ui.confirm_add`，預設開啟，每位使用者可以自己關閉。
- 模型開關：`models.split_backing`（主唱與和聲分離）、`models.read_titles`（以語言模型讀標題），預設都開啟。

- 網頁的歌詞顯示：`theme.font` 為 `noto-sans`、`serif`、`kai`、`system`（`web/src/lib/ui/lyricFont.ts`，不認識的值用黑體）。譜面的中文讀音存拼音，`lyrics.chinese_reading` 為 `zhuyin` 時顯示前才轉成注音；各頁一律用 `web/src/lib/ui/reading.ts` 的 `readings()` 決定要不要顯示。

## 演唱語言與下載清單（2026-12-24）
只下載選取語言需要的模型；任何下載開始前，先列出全部項目給使用者確認。型別在 kara-core `settings.rs` 與 `import.rs`。
- `AppSettings.models.languages: Lang[]`：預設 `zh, ja, ko, en`，`nan`、`yue` 可另外開啟。至少一種，重複的會去掉，空的或含 `unknown` 回 400。舊設定檔沒有這個欄位時用預設值。`POST /setup` 可帶 `languages`，沒帶用預設值。
- `POST /models/plan`（成員；首次設定時依設定碼規則）：`PlanRequest {tier?, languages?, overrides?, split_backing?, read_titles?}`，沒給的欄位用目前的設定。只計算，不改設定，也不下載。
- 回 `DownloadPlan {tier, languages, items, free_bytes, unused, defaults}`。`tier` 不會是 `auto`；`items` 包含已安裝的；`unused` 是已下載但這個組合用不到的模型 id；`defaults` 是各工作的等級預設模型（不受 `overrides` 影響）。
- `PlanItem {id, kind, name, tasks, languages, bytes, approximate, license, commercial_use, homepage, state, progress, error?}`。`error`（`ErrorCode`，`ModelInfo` 也有）：`state` 為 `failed` 時是原因；為 `downloading` 且值是 `file_held` 時，表示剛下載的檔案被其他程式占用，通常是防毒軟體正在檢查，會自動等待與重試，最多約六分鐘，之後才以 `file_held` 失敗，已下載的部分保留。`GET /tools` 的 `updating.phase` 這時是 `checking`。`kind`：`model`、`tool`、`runtime`（id 為 `python-env`）。同一個模型只出現一次；`languages` 空白表示每首歌都用得到。工具與 Python 環境的大小是估計值（`approximate`）。
- `POST /models/install {ids}`（擁有者，首次設定時亦可）：在背景下載，立即回 202 與目前設定的 `DownloadPlan`。只下載列出的 id（1–100 個），不會附帶其他模型。不認得的 id 回 404；空間不足回 `disk_full`，不會開始。進度從 `POST /models/plan` 取得；`DELETE /models/{id}/download` 可停止模型與 `python-env`。同意過的 id 會記住，重新啟動後等待中的匯入可以接續。
- 移除語言時由介面詢問是否刪除 `unused` 的模型，伺服器不會自行刪除。
- 匯入缺少模型時，工作停在 `waiting_for_models`，`ImportJob.needs_models: ModelRequest {items: [{id, name, bytes}], lang, can_use_installed, can_skip, error}`。`lang` 有值表示歌曲的語言不在選取範圍內。其他歌曲照常進行。
- `POST /imports/{id}/models {answer, all?}`：`download` 限擁有者，只包含這個工作列出的項目，且不能與 `all` 並用；`use_installed` 需 `can_use_installed`，`lyrics_only` 需 `can_skip`，權限與取消匯入相同，加上 `all` 時限成員以上。沒有在等待時回 409。項目裝好後工作也會自行繼續。
- 線上搜尋與讀取連結缺少工具時，`GET /search` 與 `POST /import/resolve` 整個要求回 503 `tools_missing`，不會附部分結果，也不會自行下載。`ApiError.items: [{id, name, bytes}]` 一次列出線上匯入缺少的全部工具（其他錯誤沒有這個欄位）；擁有者同意後以同樣的 id 呼叫 `POST /models/install`，裝好後重送原本的要求。只搜尋 bilibili 不需要 yt-dlp。FFmpeg 缺少時也回同樣的錯誤。uv 隨 `python-env` 一起下載。
- 只選一種語言時不需要語言辨識模型。
- `ImportJob.notes: JobNote[]`：處理過程中要讓使用者知道、但不影響完成的事。`title_by_rules` 表示標題沒有經過語言模型，只用規則整理。
- 運算主機：`POST /compute/jobs/{id}/models {answer}` 不接受 `download` 與 `all`。要在運算主機下載什麼，由那台的擁有者決定。

## 線上房間管理與 ICE（2026-12-24）
- `set_member` 不帶 `member_id` 就是自己。主持人可以設定別人的 `order` 與 `mic: false`，不能替別人開麥克風。
- `remove_member {member_id}`：對方收到 `removed_from_room`，五分鐘內不能再加入。沒有帳號的訪客換一個分頁仍可加入。
- `close_room`：只限線上房間，所有人收到 `room_closed`。
- `make_main_stage`（沒有欄位）：本機房間的另一個舞台接手當主畫面（`Room.host`），從目前的位置接著播放。只有本機房間裡的 `stage` 可以送，其他回 `forbidden`；已經是主畫面時不做任何事。
- 本機房間的主畫面斷線後保留 15 秒，期間歌曲停在斷線時的位置。同一個重連碼回來時仍是主畫面，並以它回報的第一個 `position {playing: true}` 為準；斷線期間有人跳轉、重唱、暫停或切歌時，以那個動作為準。斷線期間新開的舞台立刻接手，原本就開著的舞台要等 15 秒或送出 `make_main_stage`。
- WebSocket 關閉碼：4401 重新登入、4400 Hello 不被接受、4403 被移出、4410 房間關閉。4400、4403、4410 不自動重連。
- 房間數達上限回 `room_limit`（409）。每人同時最多 5 間。
- 伺服器送出的 `pitch`、`live` 帶 `member_id`，主機的原生音訊為 null。
- ICE：設定在 `network.ice_servers: IceServer[]`，TURN 必須有帳號密碼。`ServerInfo.ice_servers` 只有不需要密碼的項目；完整清單在 `welcome.ice_servers`，只給以帳號或訪客憑證登入線上房間的人。

## 來源、帳號與權限規則（2026-12-24）
來源分三種：主機本人（從本機位址直接連線）、區域網路、外部。
- 反向代理：本機上的代理直接信任；其他位址的代理要列在 `--trusted-proxy`（`KARAOKE_TRUSTED_PROXY`），才會採用 `X-Forwarded-For` 與 `X-Forwarded-Proto`。沒列出的代理送來的連線一律視為外部。只列代理本身的位址，不要列整個網段：清單裡的人可以自己決定來源位址。
- `--shared-address`（`KARAOKE_SHARED_ADDRESS`）：很多人共用的位址，例如 Docker 的閘道，或在另一台電腦上執行的純 TCP 通道。來自這些位址的連線一律視為外部，直接連進來或經代理轉送都一樣，也不會被當成代理。在 Docker Desktop 上，家裡的手機看起來也是閘道，所以同樣要輸入房號。
- `--untrusted-loopback`：從本機位址來的連線不算主機本人，也不算區域網路。
- 頻率與數量限制以位址計，公開的 IPv6 以 /64 計。很多人共用一個位址時（純 TCP 通道、`--shared-address`），登入的人以帳號計，沒登入的人共用一份額度。

**房間**
- 本機房間：主機本人、區域網路、成員以上可以直接進入；外部訪客要房號，否則 `room_code_required`（403）。`GET /rooms/{code}` 與 WebSocket 用同一套規則。
- 以房號查詢要先登入（訪客也可以），否則 `unauthorized`。以房間 id 查詢只限目前在房間裡的人、建立者與擁有者。
- 房號一律 6 位。舊的 4 位房號在啟動時換新，舊的 QR 碼失效。猜錯房號每分鐘最多 20 次，猜對不計。外部另有合計上限（10 分鐘 600 次），陌生人與加入過的裝置（cookie `kara_device`）或已登入的訪客分開計算，成員不受合計上限影響。
- `POST /rooms/{code}/code` 換掉本機房間的房號，回傳 `Room`。主機本人與成員以上可用，10 分鐘 10 次。裡面的人不受影響，從 `room_state` 得到新房號。
- 斷線的人在兩分鐘內可以用原本的重連碼與同一個帳號接回來，不計入猜房號的次數，換過房號也可以。
- `POST /auth/guest {name?, room?}`：外部的人要附正確的房號，否則 `room_code_required`。`name` 沒有或空白時取名「訪客 1」「訪客 2」…（語言取自 `Accept-Language` 的第一項，網頁會送出目前的介面語言；沒有時用設定的 `locale`），用還沒有人使用的最小號碼，訪客與成員的名稱都避開，同時加入也不會重複。`GET /auth/guest?room=` 回 `{name}`，是目前會得到的名稱，只作為提示；條件與加入相同。訪客之後可以用 `PATCH /me` 改名，待唱清單與既有成績都顯示新名稱。
- **在主機上替現場的人加入訪客**：`GET /guests`（最近唱過的在前）、`POST /guests {name?}` → `Profile`、`PATCH /guests/{id} {name}`。只建立訪客，不發憑證，也不影響操作者的登入；之後把 `profile.id` 放進 `singers`，每人各有麥克風與成績。可用的人：擁有者、主機上沒有登入的畫面、`party.can_control` 不是 `owner` 時的成員；訪客不行。最多同時 24 位（超過為 `conflict`），24 小時沒有被選為歌手也沒有唱就刪除。只能改這種訪客的名稱。同一個人之後用手機加入時是另一位訪客，不會合併。
- `Room.is_local`：這是主機的本機房間。
- 重連碼（`/ws?client=`）只用來接回同一個人：每次連線都以當時的登入為準。登出或換帳號後，用同一個重連碼會成為新的成員，不保留主持權與麥克風。登入在 `hello` 時重新確認，已撤銷的回 `unauthorized`。連線期間每 50 秒再確認一次，登入或 API 憑證到期後會中斷。
- 登出要伺服器回應才算完成（`401` 也算），因為登入的 cookie 只有伺服器能清除。沒有回應時，網頁維持登入並說明登出失敗。

**帳號**
- `features.approve_accounts`：新帳號需要擁有者核准。Console 與 Server 預設開啟，Personal 預設關閉。擁有者建立的帳號不必核准。
- 待核准的帳號：`Profile.pending=true`、`role=guest`，權限與訪客相同；需要成員身分的動作回 `approval_pending`（403）。`PATCH /profiles/{id} {approve:true}` 核准（設定 `role` 也算核准），`DELETE` 拒絕。
- 擁有者的 PIN 至少 6 個字：開啟區域網路、公開網址、Tailscale，或伺服器監聽其他位址時適用，不足回 `pin_too_short`（400）。適用於首次設定、改 PIN、開啟對外連線、把人升為擁有者。舊的短 PIN 仍可登入，`Me.pin_weak=true` 時提醒更換。
- 輸入 PIN：先計次再比對。同一來源第 5 次起鎖 30 秒並逐次加倍，最長 15 分鐘。沒登入過的裝置合計錯 10 次後鎖 1 分鐘並逐次加倍，最長一天，重新啟動不歸零；家裡與外部分開合計，外部的人不能讓家裡的新裝置登不進來。登入過的裝置（cookie `kara_device`，不能用來登入）有自己的額度。鎖定時回 `rate_limited`。
- `Me.failed_logins {count, last_at}`：上次確認後輸入錯誤的次數；`PATCH /me {failed_logins_seen:true}` 清除。
- 改 PIN 或清除 PIN 後，其他裝置要重新登入，這個人的 API 憑證全部刪除，用它們開的連線立即中斷。角色變更立即套用到開著的連線。

**播放與房間操作**
- 只觀看的人（`viewer`，包含唯讀憑證）只能送 `reaction`、`signal`、`ping`，以及改自己的 `set_member`（不含 `order`）。其他指令一律 `forbidden`，包含 `save_queue`。
- `play` 在 `ready` 時要有控制這首歌的權限；在 `result` 時等於跳過別人的成績，要有切歌的權限。`play_now` 在有歌或成績畫面時也一樣。
- `party.max_per_person`：沒有登入的人以連線與位址合計，換名字不會重新計算。對成員與訪客都有效；房主、主機的畫面、線上房間的主持人不受限。還在匯入、完成後會自動點的歌也算。
- `Profile.queue_limit`：房主替某個帳號另外設定的上限，取代 `max_per_person`。沒有值用一般規則，`0` 不限，`1`–`99` 是首數。`PATCH /profiles/{id} {queue_limit}`（限房主）：沒帶這個欄位時不變，`null` 回到一般規則；訪客回 400。只出現在給房主的 `GET /profiles` 與 `PATCH` 的回應。
- 超過上限回 `queue_limit`，並附 `ApiError.limit: {max, personal, name}`：`personal` 表示是這個帳號自己的上限。
- 切換 `party.fair_queue` 時立刻重新排列等待中的歌，只送出一次 `room_state`，主持人可以用 `undo_queue` 復原。目前這首不動。插播（`next`）與拖曳過的歌留在原來的第幾首；其餘依規則填入空位：輪流時每次取目前輪到最少次的人最早點的一首（正在唱的、親手排的也算一次），否則依點歌時間。洗牌之後不再記得哪些是親手排的。
- 請出房間的人，還在匯入、準備自動點的歌也會取消。
- 播放中的 `pause`、`play`（繼續）、`set_key`、`set_rate`、`set_mix`、`set_fill_in` 只限這首歌的演唱者、點歌者，以及 `party.can_control` 允許的人。其他人收到 `forbidden`。
- `set_member` 的 `order`：主持人隨時可以改；演唱者只能在 `idle` 與 `result` 改自己的；只觀看的人不能改。
- `set_feedback_guard {on}`：防嘯叫。本機房間是成員以上，線上房間是主持人或擁有者；本機房間會存進 `audio.feedback_guard`（null 為自動）。`Room.feedback {setting, active}` 是目前的設定與正在作用的麥克風。
- `ImportRequest.enqueue_room`：送出的人要正在房間裡（主機本人除外），否則 `forbidden`；並遵守暫停點歌與每人上限，匯入中的歌也計入。完成時再檢查一次，不符合就不點歌並通知本人。

**數量與空間**
- WebSocket：訪客每個位址 64 條、每個帳號 8 條，成員每個帳號 24 條，超過回 `too_many_connections`（429）。每個房間 200 人，訪客最多 160 人。舞台與擁有者不受限制。
- 上傳：訪客每人 1 GB、所有訪客合計 20 GB，成員與現場電腦每人 100 GB，擁有者不限，超過回 `upload_quota`（507）。預告而未傳完的部分也計入剩餘空間，空間不足回 `disk_full`。沒有預告長度（沒有 `Content-Length`）的以單檔上限計算，額度較少時就是剩下的額度。預告後一小時沒有開始、或一天沒有進展的上傳會刪除；匯入完成後刪除上傳檔。只能使用自己上傳的檔案。訪客 10 分鐘內最多讀取 `.kara` 內容 60 次、匯入 30 次。
- 錄音：訪客每人 500 MB、所有訪客合計 20 GB，成員每人 20 GB；接收中的錄音也計入。30 秒沒有資料就中止；成績已刪除的錄音不保留。單檔超過上限回 `file_too_large`（413），上傳也一樣。擁有者與主機本人不限，但以訪客登入時照訪客的上限。
- 圖片：寬高各 8192 以內，解開後 160 MB 以內。
- 貼上的歌詞：512 KB 以內，上限定義在 `kara_lyrics::formats::limits`，行數與每行長度由解析器檢查。

## 輪播背景（2026-12-24）
歌曲沒有影片也沒有封面時，舞台輪播房主準備的圖片與影片。屬於主機，不屬於歌曲，也不進 `.kara`。
- 設定 `AppSettings.backgrounds: BackgroundSettings { enabled: bool = true, when: BackgroundWhen = no_artwork, seconds: u16 = 20, shuffle: bool = true }`；`BackgroundWhen = no_artwork | no_video`（後者連只有封面的歌也用輪播）；`seconds` 5–120。舊設定檔缺欄位時用預設值。只有房主能改。
- `BackgroundItem { id, kind: image|video, name, url, width, height, duration_ms: Option, bytes }`，依播放順序。檔案放在資料夾 `backgrounds/`。`url` 和歌曲封面一樣同源，可以直接當 `img`、`video` 的來源；換檔案就會換 id，所以內容不會改變。影片沒有預覽圖。
- 讀取回傳 `Backgrounds { settings, items }`，因為 `GET /settings` 只限房主，舞台需要一起拿到設定。
- `GET /backgrounds` → `Backgrounds`，權限比照歌曲封面（已登入或主機本人）；`POST /backgrounds`（multipart 欄位 `file`，一次一個檔案）→ 新的 `BackgroundItem`，排在最後；`PATCH /backgrounds {order:[id]}` → `Backgrounds`，要包含全部檔案，和現在的清單不同時回 `conflict`；`DELETE /backgrounds/{id}` → 204。後三個只限房主。
- 清單或設定改變時，所有房間收到 `backgrounds_changed { backgrounds }`，內容和 `GET` 相同，不必再讀一次。
- 錯誤代碼：`unsupported_format`（內容不是下列格式，或讀不出來）、`file_too_large`、`background_limit`、`disk_full`、`invalid_input`（影片超過 30 分鐘）、`tools_missing`（這個格式要先安裝 FFmpeg）。
- 接受 JPEG、PNG、WebP 圖片，MP4、MOV、WebM、MKV 影片；看內容判斷格式，不看副檔名。圖片長邊縮到 3840 以內並去掉 EXIF（保留方向）。單檔 500 MB、最多 200 個；上傳沿用既有的空間保留、30 秒沒有資料就中止、剩餘空間檢查。不接受 SVG、GIF、HEIC。影片一律轉成 H.264 的 MP4，去掉聲音與拍攝資訊，短邊 1080 以內；本來就符合的只複製，不重新壓縮。沒有 FFmpeg 時不自動下載：MP4 與 WebM 只看檔頭、原樣使用，其他影片回 `tools_missing`。
- `POST` 等轉檔完成才回應，可能要好幾分鐘，一次只轉一個。連線中斷時仍會做完，從 `backgrounds_changed` 得知。檔案以支援 Range 的方式提供，附 `nosniff`。
- 播放：圖片每張 `seconds` 秒，影片播完才換下一個，只有一部影片時循環；影片一律靜音，不跟歌曲時鐘。歌曲暫停時影片也暫停。載不出來的檔案跳過。清單是空的就維持原本的單色背景。
- 使用者的 `ui.stage.backdrop` 是 `color` 或 `black` 時不輪播。`prefers-reduced-motion` 時只切換、不淡入。

## 麥克風接法與共用收音（2026-12-24）

- `audio.mic_wiring`：`direct`、`channels`、`mixed`、`room`，null 為還沒選。只有 `mixed` 與 `room` 會改變伺服器行為；監聽、消除漏音等由介面依接法一次寫入（`web/src/lib/audio/wiring.ts`），之後可個別調整。「只播放」是 `features.microphone=false` 加 `features.scoring=false`，主機不開啟任何麥克風。
- `features.phone_mic`（預設 true）：關閉後手機不能當麥克風，`/ws/mic` 回 `feature_disabled`；正在唱的歌用到唱完。`microphone` 關閉時一併停用。
- `room`：`AudioSettings::monitoring()` 一律是 `Off`，不論 `monitor` 的值。`MonitorMode::Off` 時 `set_phone_mic {speaker: true}` 回 `feature_disabled`。
- `Room.shared_mic`：`mixed` 與 `room` 時為 true。所有演唱者的 `mic_id` 相同，每人各有一筆 `Performance`，分數相同，`partners` 互相列出。`pitch` 與 `live` 只以第一位演唱者的聲部送出。用戶端顯示一個分數。
- `POST /audio/calibrate` 可帶 `mic_id`（主機房間裡的麥克風，含手機）；不存在回 404。省略時用 `input_device` 與 `channel`。
- `audio.screen_delay_ms`（0–1000）：影片、歌詞與音高一起提前。`video_offset_ms` 只動影片。`round_trip_ms` 超過系統回報值的部分視為電視或擴大機的延遲，歌詞與影片跟著晚。

## 錄音的同意與刪除、功能開關（2026-12-24）
- 只在 `features.recording` 開啟，而且歌手本人的 `SingerPrefs.save_recordings` 也開啟時錄音。沒有登入的人沒有這個開關，不錄。
- 以麥克風為單位：同一支麥克風的每個人都同意才錄。有不同意的人沒有指定麥克風時整首不錄，因為聲音可能進任何一支。線上房間每人用自己的裝置，各自判斷。
- 原生播放：錄音檔是伴奏加上同意錄音的麥克風，只掛在這些人的成績上。唱的途中有人關閉開關，整份刪除，成績保留。
- 瀏覽器播放：舞台先問 `GET /rooms/{code}/recorded`（目前的歌手中同意的 profile id），只保留這些人的麥克風原聲，唱完以 `PUT /performances/{id}/recording` 上傳。伺服器再檢查一次，沒有同意時回 `forbidden`。共用一支麥克風的人用同一個檔案：`?also=<其他成績 id>`，每個人都要同意。舞台的登入者可以在唱完 10 分鐘內替歌手上傳一次。
- `DELETE /performances/{id}` 刪除成績與錄音，`DELETE /performances/{id}/recording` 只刪除錄音；本人與擁有者可以用。合唱共用一個檔案，任何一人刪除時從每個人的成績移除，分數不變。訪客的帳號清除後，他的錄音也會刪除。
- `features.video` 關閉：匯入不下載也不保留影片（包含已經在排隊的工作），舞台不播放歌曲的影片，輪播背景也只顯示圖片；只有影片時當成清單是空的。`GET /backgrounds` 仍回傳完整清單，由舞台略過影片。
- `features.scoring` 關閉：新點的歌與開始唱的歌 `scoring` 都是 false，不論由誰播放；`POST /performances` 的分數不保存。

## 設定改變的通知（2026-12-24）
- 其他頁面用得到的設定（`GET /info` 的內容、房間規則、輪播背景的設定）改變時，每個 `/ws` 連線收到 `{"type":"info_changed"}`，沒有其他欄位。隨機等 0–3 秒再讀 `GET /info`；重新連線（`welcome`）後也要讀，離線時的通知不會補送。一秒內的修改合成一則，私人設定改變時不送。

## 重新安裝 Python 環境（2026-12-24）
- `POST /models/python-env/repair`，沒有內容，限擁有者。立即回 202 與 `DownloadPlan`，和 `POST /models/install` 相同。
- 進度在 `POST /models/plan` 的 `python-env`：`downloading`，之後是 `ready` 或 `failed`。環境損壞而還沒重裝時也是 `failed`。`DELETE /models/python-env/download` 停止。
- 有歌曲正在這台電腦處理，或正在安裝時回 `conflict`；空間不足回 `disk_full`，舊的環境不變；Light 與 Off 等級不用 Python，回 `feature_disabled`。

## 選歌畫面的旋律輪廓、拍點與動態效果（2026-12-24）
- `Song.contour`：64 個字，整首歌平分 64 段。`0`–`z`（36 進位）是那一段音高中位數在全曲最低音到最高音之間的位置，`.` 是沒有音；沒有旋律時是 null。譜面改變時重算。較早匯入的歌在啟動時補上一次，同時補 `difficulty_parts`；難度的數字不變，和譜面算出來的不同（手動改過）就不補原因。
- `Chart.downbeats_ms`：每小節第一拍，來自旋律辨識。較早匯入的歌，以及主機自己估計拍點的歌是空的。`PUT /songs/{id}/chart` 沒帶而拍點沒變時保留原本的。
- `GET /songs/{id}/beats` → `Beats { beats_ms, downbeats_ms }`，權限與讀取歌曲相同，以原曲的時間計算，不加 `offset_ms`。可快取，支援 `If-None-Match`；沒有譜面時兩個都是空的。
- `ThemePrefs.motion`：`full`、`calm`、`off`。null 是舊資料，`reduce_motion` 為 true 時等於 `off`，否則等於 `full`。

## 匯入確認（2026-12-24，使用者要求）
抓到歌名、歌手與歌詞後，請使用者大致核對，再加入歌曲庫。**確認不會讓處理停下**：分離、聽寫、音高照常在背景進行。

- 設定 `ImportSettings.confirm: always | unsure | never`，預設 `always`。`unsure` 只在 `doubts` 不為空時詢問。
- `ImportJob.review: SongReview | null`，歌詞來源一選定就出現（約 10 秒），聽過之後更新同一筆：
  `{ title, artist, lang, duration_ms, lyrics: { origin, external_id, title, artist, duration_ms, lines, preview: 最多 6 行, has_line_sync, has_word_sync, has_translation } | null, others: LyricCandidate[], guesses: SongGuess[], heard: bool, doubts: Doubt[] }`
- `Doubt`：`title_unsure`、`artist_unsure`、`no_lyrics`、`no_voice`（整首沒有人聲，不再問語言與歌詞）、`length_differs`、`low_match`、`other_version`、`lang_unsure`、`changed_after_confirm`。頁面用一句話說明原因，不顯示百分比。TV size 或剪短的版本本身不是疑點。
- `POST /imports/{id}/confirm { title?, artist?, lang?, lyrics?, candidate?: {origin, external_id} }`：沒有欄位代表全部正確。只有改動影響到的步驟會重跑，不重跑分離。`POST /imports/confirm { ids }`：一次確認多首，回傳每首結果。權限：匯入的人與擁有者。
- 使用者確認過的歌名與歌手，之後任何步驟都不可覆寫。確認後若聽寫明顯不支持這份歌詞，加上 `changed_after_confirm` 再問一次，最多一次。
- `Song.confirmed: bool`（舊歌與 `.kara` 匯入為 true）。未確認的歌不出現在歌曲庫、搜尋與隨機播放，只在匯入頁的「需要你確認」；處理完成也不刪除，重新啟動後仍在。
- **只有新增歌曲到歌曲庫時才核對。** 點歌曲庫裡的歌沒有這一步，`temporary`（一次性點歌）也沒有。貼連結直接點唱（`enqueue_room`）且會留在歌曲庫的新歌：照常進待唱清單並可以唱，核對只在匯入頁的「需要你確認」安靜等待；點歌的人已經確認過歌名（見下一節）而且沒有其他疑點時，直接加入歌曲庫。訪客匯入的歌由訪客自己或擁有者確認。
- 取代 `needs_info` 的詢問畫面；`needs_info` 與 `/info` 保留給 API 相容，內容來自同一份資料。遠端運算主機把 review 原樣傳回，由現場電腦詢問。
- 使用者可以自己填**歌名、歌手、歌詞、搜尋關鍵字**。`POST /imports/{id}/search { query?, title?, artist? }` → `{ candidates: LyricCandidate[] }`：有 `query` 就原樣拿去搜尋所有歌詞來源，不經過 2B 改寫；沒有就用歌名加歌手。只回傳結果，選定後才用 `confirm` 套用。關鍵字不會變成歌名。每個來源分開回報失敗或限制次數，不讓整次搜尋失敗。`SongReview.query` 帶上次使用的關鍵字，讓使用者直接修改。
- `SongReview.file_name`：本機檔案的檔名，沒有歌曲資訊時給使用者當提示。`first_voice_ms`：第一句人聲的時間，頁面從這裡開始播放。
- 缺少模型時每首歌只問一次，重新啟動後也記得；只有改用整首聽寫、換語言需要別的模型，或使用者要求重做才再問。

## 替房間點還沒有的歌（2026-12-25，使用者要求）
送出點歌後一路處理到待唱清單，**中途不等任何人**。
- `ImportJob.for_room`：帶 `enqueue_room` 送出的工作，由伺服器填寫，用戶端送的值不採用。
- **盡早確認歌名**：讀到影片資訊就用語言模型判斷歌名與歌手，和下載同時進行；下載先完成就在找歌詞之前問。結果放在 `ImportJob.asks_name: InfoRequest`，第一個是目前採用的。只有點歌的人與擁有者能回答，只在送出點歌的那台裝置跳出；一次匯入很多首時不跳。
  回答：`POST /imports/{id}/info { title, artist }`，歌手可以留空；`{ dismiss: true }` 維持目前的歌名。答案和目前採用的相同時不重新找歌詞。不回答也會照常完成，工作結束後為 null。
  依設定 `import.confirm`：`never` 不問；`unsure` 只在讀不出歌名或歌手時問。送出時已經填歌名的不問。
- **缺少模型時不停下來**：能用已安裝的就用，不能就只做歌詞，工作的 `notes` 有 `without_models`，之後可以重新處理。缺少下載工具仍然要由擁有者決定；已經同意的下載會等。
- **連不上運算主機**超過 45 秒，改在這台處理；這台跑不動模型時用簡易模式。
- 找不到歌詞：完整模式自動聽寫；簡易模式不使用模型，沒有歌詞也會排進去。
- **可以唱才加入待唱清單**：完整模式要等人聲分離完成，而且有歌詞或已經確定做不出歌詞；簡易模式等找過歌詞。等了 10 分鐘仍未完成就先以原曲加入，伴奏完成後自動換上。

**歌曲庫裡的歌「歌詞不對」** 使用同一個畫面，一律在存放歌曲的電腦上執行，不送運算主機。
- `GET /songs/{id}/review` 目前的資料（`edited`、`can_undo`、`job_id`）；`POST /songs/{id}/lyrics/search` 同 `/imports/{id}/search`。
- `POST /songs/{id}/fix` 內容同 `/imports/{id}/confirm`。完成前仍使用原本的歌詞；正在唱時等唱完才換上，工作的 `notes` 有 `after_song`。會失去手動修改時回 409，帶 `discard_edits: true` 再送一次才執行。
- `POST /songs/{id}/fix/undo { discard_edits? }` 回到上一次修正之前，包含手動修改。`POST /songs/{id}/report` 訪客也可以用，歌曲列入「待檢查」。

## 備份與還原（2026-12-24）
帳號、頭像與橫幅、成績、最愛、歌單、派對規則與設定存成一個檔案（`.karabackup`）。歌曲另外用 `.kara`，錄音不備份。全部限擁有者本人，API 憑證不行；欄位見 `web/src/lib/api/backup.ts` 與 `/api/v1/docs`。

- `GET /backup` 下載。內容是同一個時間點，製作時其他人照常唱歌。
- `POST /backup/preview`（內容就是檔案，不是 multipart）回預覽，編號一小時內有效；`GET /backup/copies` 列出留在這台電腦的備份，`GET /backup/preview/{id}` 預覽其中一份。預覽是在資料庫裡真的套用一次再退回，數字與實際還原相同。
- `POST /backup/restore { id, mode, settings?, machine_settings?, you?, pin? }` → `{ effect, settings, undo }`；`POST /backup/undo { pin? }` 回到最近一次還原之前，再按一次就是重做。目前的擁有者有 PIN 時必須附上：沒附是 `invalid_input`「pin required」，錯誤是 `forbidden`，猜太多次是 `rate_limited`。
- 其他錯誤：損壞、不完整或不是我們的檔案 `invalid_input`；較新版本 `unsupported_format`；`file_too_large`、`disk_full`；預覽過期 `not_found`；正在還原另一份 `conflict`。發生任何錯誤都不會改動資料。

**PIN 不在下載的檔案裡。** PIN 只有 4 到 6 位數的情況很常見，雜湊拿到手就能離線全部試一遍，而且很多人各處用同一組；備份檔又會被傳來傳去。所以還原到別台電腦後，原本有 PIN 的人列在 `needs_pin`，要自己設定新的，設定之前在現場可以直接登入。帳號已經在這裡的人 PIN 不變。留在 `<資料夾>/backups` 的備份與資料庫在同一個地方、同樣的保護，所以含雜湊，還原時 PIN 一起回來；這種檔案不提供下載，拿去上傳時雜湊也不採用。
同樣不在檔案裡：登入狀態、API 憑證、運算主機的配對、`ice_servers`（TURN 密碼）、憑證與金鑰的路徑、cookies 檔的路徑、含帳號密碼的代理與鏡像網址、訪客、匿名成績。

**兩種還原**
- `replace`：成員、成績、最愛與歌單換成檔案的內容，不在檔案裡的成員與他們的成績刪除並立即登出。`merge`：只補上這裡沒有的，不改既有的內容；名稱重複時加編號。同一份合併兩次不會重複。
- 擁有者不會被鎖在外面：目前登入的擁有者、這裡的其他擁有者與訪客一律保留，PIN 與角色以這裡為準。換到新電腦時，檔案裡最早的擁有者就是目前登入的人（`you`，可以改選或傳 null）。檔案裡的其他擁有者先成為成員，列在 `demoted`。
- 設定分成兩類。`settings`（replace 預設開、merge 預設關）是語言、功能、派對規則、背景、介面等換電腦也適用的。`machine_settings`（預設關）是音訊裝置、曲庫位置、模型等級、代理與網路；網路只有在主機本人操作時還原，而且要符合設定頁同樣的 PIN 規則；曲庫位置只接受這台已經存在的本機資料夾。這個版本不能用的值略過。
- 這裡沒有的歌（`missing_songs`）：成績、最愛與歌單先留著，同一個編號或同一支影片的歌加入曲庫時接上。

**留在這台電腦上的備份**：每天最多一份，保留 7 份，內容沒變就不做，不含音高軌跡所以很小。每次還原前另存完整的一份，保留 3 份、最多 30 天；它提到的錄音到那時才清理。兩者都放在 `<資料夾>/backups`，硬碟壞掉時會一起不見，所以仍要自己下載一份。剩餘空間不到 1 GB 時不做。

**檔案格式**（`format` 1）：gzip 的 JSON Lines。第一行 `{product:"keyup", format, app, created_at, private}`，接著依序是 `settings`、`song`（只有歌名、歌手與來源）、`account`、`image`、`playlist`、`performance`，最後 `end` 記錄筆數；少一筆、順序不對、後面多了東西都算損壞。只新增欄位時不改 `format`，讀取時略過不認得的欄位。上限：檔案 1 GB、解開後 2 GB、一行 8 MB、5,000 個帳號、50 萬筆成績、5 萬份歌單。音高軌跡合計最多 512 MB，新的優先。圖片重新編碼後才使用。

## 講話與饒舌的句子（2026-12-24，使用者要求）

- `Line.spoken = true` 表示這一句是用說的。匯入時由 `melody` 回傳的 `talk_ms` 判斷：一句裡有聲音的時間至少 90% 在 `talk_ms` 內，而且音高穩定的比例低於 0.3。不確定的句子維持當成唱歌。
- 沒有對應歌詞的講話不產生音符。沒有安裝人聲偵測模型（例如輕量模式）時沒有 `talk_ms`，所有句子都當成唱歌。
- 舞台不畫講話句子的音高線與歌聲，只顯示歌詞和判定。
- 評分不看音高：60% 是該說話時有沒有出聲，40% 是停頓後有沒有準時開始。總分依時間長度和唱歌的句子合計。
- 歌詞編輯可以手動切換「講話」；已經匯入的歌曲要重跑 `melody` 才會自動標記。

## 舞台上的多位歌手（2026-12-24，使用者要求）

- 每支麥克風各自偵測音高、畫線與評分。共用一支麥克風時只有一條音高、一個分數。
- 兩位以上時，第一位歌手的主題顏色若接近白色，改用 `#ffae7d`，以免和還沒唱的音符同色。歌曲沒有分部時，歌詞用「全部」的顏色。
- 兩個圓點重疊時左右錯開，高低不變。三位以上，或兩位同時唱不同的音時，音高譜分成多列。
- 手機可以在舞台開啟前先打開麥克風，舞台開啟後自動連線；線上房間不行，因為那裡只接自己的舞台。準備畫面與待機畫面的「用手機當麥克風」會顯示 `/r/{code}?mic=1` 的 QR。
