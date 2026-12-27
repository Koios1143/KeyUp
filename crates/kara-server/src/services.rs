//! 伺服器與其他模組的邊界。真正的實作在 `adapters`，示範與測試用的在 `demo`。
use async_trait::async_trait;
use kara_core::*;
use std::{path::PathBuf, sync::Arc};
use tokio::sync::broadcast;
use tokio_util::sync::CancellationToken;

pub type SvcResult<T> = Result<T, ApiError>;

#[derive(Debug, Clone)]
pub enum LyricChoice {
    Candidate { origin: LyricOrigin, external_id: String },
    Text(String),
}
/// 工作還沒結束（排隊、下載模型、等 GPU 都算）。
pub fn active(j: &ImportJob) -> bool {
    !matches!(j.state, JobState::Done | JobState::Failed | JobState::Cancelled)
}
/// 重試的方式。`mode` 有值時改用該模式，已完成的工作也可以；`local` 代表不交給運算主機。
#[derive(Debug, Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RetryAs {
    pub mode: Option<ImportMode>,
    pub local: bool,
    /** 重試的人的長度上限，由伺服器填寫 */
    #[serde(skip)]
    pub max_minutes: Option<u32>,
}
/// 使用者補上的歌曲資訊。
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SongInfo {
    pub title: String,
    pub artist: String,
    pub lang: Option<Lang>,
    pub lyrics: Option<String>,
}
pub type SongEdit = Box<dyn FnOnce(&mut Song) + Send>;
#[derive(Debug, Clone)]
pub enum ImportEvent {
    Job(Box<ImportJob>),
    /// 歌曲包內容有變（新增或更新），伺服器會重新讀取 song.json。
    SongChanged(Id),
    /// 同步在本機建立或更新了歌單。
    PlaylistChanged(Id),
}

#[async_trait]
pub trait ImportService: Send + Sync {
    /// `req.enqueue_room` 由伺服器自行處理，傳進來時一定是 None；上傳檔已轉成 File 路徑。
    async fn submit(&self, req: ImportRequest, by: Option<Id>) -> SvcResult<ImportJob>;
    async fn jobs(&self) -> Vec<ImportJob>;
    async fn cancel(&self, id: &str) -> SvcResult<()>;
    async fn retry(&self, id: &str, how: RetryAs) -> SvcResult<ImportJob>;
    /// 補上歌曲資訊後重新找歌詞；None 代表維持現狀。
    async fn set_info(&self, id: &str, info: Option<SongInfo>) -> SvcResult<ImportJob>;
    /// 匯入的人核對過了。沒有欄位代表照畫面上的內容；只重做受影響的步驟。`id` 是工作。
    async fn confirm(&self, _id: &str, _c: ConfirmRequest) -> SvcResult<ImportJob> {
        no("import confirmation")
    }
    /// 在別處核對並處理好的歌，只記下歌名與歌手。回傳 None 代表由伺服器自己寫。
    async fn accept_song(&self, _song: &str, _title: &str, _artist: &str) -> Option<SvcResult<()>> {
        None
    }
    /// 手動找歌詞，只回傳結果。`id` 是工作或歌曲。
    async fn search_lyrics(&self, _id: &str, _s: LyricSearch) -> SvcResult<LyricSearchResult> {
        no("lyrics search")
    }
    /// 曲庫裡的歌目前的歌名、歌手與歌詞。
    async fn review_song(&self, _song: &str) -> SvcResult<SongFix> {
        no("song correction")
    }
    /// 修正曲庫裡的歌。新的歌詞完成前維持原本的；有人正在唱時，等唱完才換上。
    async fn fix_song(
        &self,
        _song: &str,
        _c: ConfirmRequest,
        _by: Option<Id>,
    ) -> SvcResult<FixResult> {
        no("song correction")
    }
    async fn undo_fix(&self, _song: &str, _discard_edits: bool) -> SvcResult<FixResult> {
        no("song correction")
    }
    /// 告訴匯入程式哪些歌正在唱。
    fn watch_songs(&self, _on_air: Arc<dyn Fn(&str) -> bool + Send + Sync>) {}
    /// 不要這首還沒核對的歌：停止工作並刪除。歌已經在曲庫，或別人也匯入了同一首時，和 `cancel` 相同。
    async fn discard(&self, id: &str) -> SvcResult<()> {
        self.cancel(id).await
    }
    /// 工作目前要核對的內容，替別台電腦處理的工作也有。
    async fn review(&self, id: &str) -> Option<SongReview> {
        self.jobs().await.into_iter().find(|j| j.id == id)?.review
    }
    /// 替別台電腦處理：由那台的使用者核對，這台不詢問。
    async fn submit_for_client(&self, req: ImportRequest) -> SvcResult<ImportJob> {
        self.submit(req, None).await
    }
    /// 回答工作的 `needs_models`。`all` 套用到其他可以同樣處理的工作；下載只包含這個工作列出的項目。
    async fn answer_models(&self, id: &str, answer: ModelAnswer, all: bool)
    -> SvcResult<ImportJob>;
    async fn reprocess(
        &self,
        song_id: &str,
        stages: Vec<Stage>,
        by: Option<Id>,
    ) -> SvcResult<ImportJob>;
    async fn lyric_candidates(&self, song_id: &str) -> SvcResult<Vec<LyricCandidate>>;
    /// `expected` 與歌詞目前的版本不同時回 conflict，不建立工作。
    async fn apply_lyrics(
        &self,
        song_id: &str,
        choice: LyricChoice,
        by: Option<Id>,
        expected: Option<&str>,
    ) -> SvcResult<ImportJob>;
    fn subscribe(&self) -> broadcast::Receiver<ImportEvent>;
    fn settings_changed(&self, _s: &AppSettings) {}
    /// 修改 song.json。匯入程式可能同時在寫同一個檔案，所以由它依序處理；回傳 None 代表由伺服器自己寫。
    async fn update_song(&self, _id: &str, _edit: SongEdit) -> Option<SvcResult<()>> {
        None
    }
    /// 存入編輯後的譜面並更新 song.json，回傳新版本；None 的意思同上。`expected` 與目前版本不同時回 conflict。
    async fn save_chart(
        &self,
        _chart: &Chart,
        _expected: Option<&str>,
    ) -> Option<SvcResult<String>> {
        None
    }
    /// 決定一處歌詞衝突，回傳全部衝突。
    async fn resolve_conflict(
        &self,
        _song: &str,
        _conflict: &str,
        _use_heard: bool,
        _expected: Option<&str>,
    ) -> Option<SvcResult<(Vec<LyricConflict>, String)>> {
        None
    }
    /// 把一次性點歌改為保留；None 的意思同上。
    async fn keep_song(&self, _id: &str) -> Option<SvcResult<()>> {
        None
    }
    /// 停止相關工作並刪除歌曲包；回傳 None 代表由伺服器自己刪。
    async fn delete_song(&self, _id: &str) -> Option<SvcResult<()>> {
        None
    }
    /// 使用者手動放進或改過曲庫資料夾的檔案後，重新讀取。
    async fn rescan(&self) -> SvcResult<()> {
        Ok(())
    }
    /// 伺服器每小時呼叫一次，清理可重新下載的暫存。
    async fn housekeeping(&self) {}
    async fn shutdown(&self) {}
}

#[async_trait]
pub trait MediaSearch: Send + Sync {
    async fn search(
        &self,
        q: &str,
        platform: Option<Platform>,
        limit: usize,
    ) -> SvcResult<Vec<SearchHit>>;
    /// 展開文字裡的影片與播放清單連結。
    async fn resolve(&self, text: &str) -> SvcResult<Resolved>;
}
/// 連結展開的結果。
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct Resolved {
    pub hits: Vec<SearchHit>,
    /// 每個連結的處理結果，欄位見 `kara_media::sources::LinkReport`。
    pub links: Vec<kara_media::sources::LinkReport>,
    pub unavailable: usize,
    pub truncated: bool,
}

pub type ByteStream = futures_util::stream::BoxStream<'static, std::io::Result<Vec<u8>>>;
/// 準備好的 `.kara`：長度已知，可以從任何位置開始讀。
#[derive(Clone)]
pub struct Download {
    pub name: String,
    pub bytes: u64,
    /// 沒有放進檔案的歌與原因。
    pub skipped: Vec<(Id, ApiError)>,
    /// 參數是起點與終點（不含）。
    pub open: Arc<dyn Fn(u64, u64) -> ByteStream + Send + Sync>,
}
#[derive(Debug, Default)]
pub struct Unpacked {
    pub songs: Vec<Id>,
    pub failed: Vec<(u32, ApiError)>,
}
/// `.kara` 歌曲檔。
#[async_trait]
pub trait Archives: Send + Sync {
    async fn export(&self, opts: ExportOptions, playlist: Option<String>) -> SvcResult<Download>;
    async fn inspect(&self, path: PathBuf, upload_id: Id) -> SvcResult<ArchiveInfo>;
    /// `indexes` 空白代表全部。
    async fn import(
        &self,
        path: PathBuf,
        indexes: Vec<u32>,
        dup: OnDuplicate,
        by: Option<Id>,
    ) -> SvcResult<Unpacked>;
}

#[async_trait]
pub trait ModelService: Send + Sync {
    async fn hardware(&self) -> SvcResult<HardwareInfo>;
    async fn list(&self) -> SvcResult<Vec<ModelInfo>>;
    /// 立即返回，下載在背景進行；進度從 `list` 取得。
    async fn download(&self, id: &str) -> SvcResult<ModelInfo>;
    async fn remove(&self, id: &str) -> SvcResult<()>;
    /// 停止下載；已下載的部分保留，下次接續。
    async fn cancel_download(&self, id: &str) -> SvcResult<()>;
    /// 每個等級會用到哪些模型。
    async fn tiers(&self) -> SvcResult<Vec<TierInfo>>;
    /// 這台能選的處理方式。
    async fn options(&self) -> SvcResult<ModelOptions>;
    /// 這些設定在這台能不能執行。錯誤是 `InvalidInput`。
    async fn check(&self, s: &ModelSettings) -> SvcResult<()>;
    /// 某個等級與語言需要的全部檔案，下載前先給使用者看。
    async fn plan(&self, req: PlanRequest) -> SvcResult<DownloadPlan>;
    /// 立即返回，在背景下載。id 來自 `plan`，只下載列出的項目；進度從 `plan` 取得。
    async fn install(&self, ids: Vec<String>) -> SvcResult<()>;
    /// 刪除並重新安裝 Python 環境。立即返回，進度從 `plan` 的 `python-env` 取得。正在處理歌曲或安裝時是 `Conflict`。
    async fn repair_python(&self) -> SvcResult<()>;
    /// 獨立執行的工具。`check` 時上網查有沒有新版。
    async fn tools(&self, check: bool) -> SvcResult<Vec<ToolInfo>>;
    /// 工具清單存在同一個檔案，其他地方要用工具時從這裡拿，不能另外開一份。
    fn tool_box(&self) -> Option<kara_media::Tools> {
        None
    }
    /// 立即返回，進度從 `tools` 取得。
    async fn update_tool(&self, id: &str) -> SvcResult<()>;
    /// 換回上一個版本。
    async fn rollback_tool(&self, id: &str) -> SvcResult<()>;
    /// 把任何影片轉成瀏覽器都能播的無聲 MP4，可能要好幾分鐘。沒有 FFmpeg 時是 `ToolsMissing`，不會自動下載。
    async fn background_video(
        &self,
        _src: &std::path::Path,
        _dest: &std::path::Path,
        _cancel: &tokio_util::sync::CancellationToken,
    ) -> SvcResult<()> {
        Err(ApiError::new(ErrorCode::ToolsMissing, "FFmpeg is not installed"))
    }
}
#[derive(Debug, Clone, serde::Serialize)]
pub struct TaskModel {
    pub task: String,
    pub model_id: String,
}
#[derive(Debug, Clone, serde::Serialize)]
pub struct TierInfo {
    pub tier: ModelTier,
    pub models: Vec<TaskModel>,
    /** 不重複計算 */
    pub bytes: f64,
    /** 最大的一個模型 */
    pub vram_mb: u32,
}
#[derive(Debug, Clone, serde::Serialize)]
pub struct ToolInfo {
    pub id: String,
    /// ready、outdated、missing、broken
    pub state: String,
    pub version: Option<String>,
    /// managed（由這個程式下載與更新）、system、custom
    pub origin: Option<String>,
    pub path: Option<String>,
    /// 可以換回的上一個版本。
    pub previous: Option<String>,
    /// 查到的新版本；沒有查或已是最新時為 null。
    pub latest: Option<String>,
    pub updating: Option<ToolUpdate>,
    pub error: Option<ApiError>,
}
#[derive(Debug, Clone, serde::Serialize)]
pub struct ToolUpdate {
    /** resolving、downloading、installing */
    pub phase: String,
    pub bytes_done: f64,
    pub bytes_total: Option<f64>,
}

/// 載入一首歌所需的全部資料。
#[derive(Debug, Clone)]
pub struct StageLoad {
    pub item_id: Id,
    pub song: Song,
    pub dir: PathBuf,
    pub chart: Option<Chart>,
    pub singers: Vec<SingerSlot>,
    /// 接力：譜面已經依每個人分好，共用麥克風也照句子各自評分。
    pub relay: bool,
    pub difficulty: Difficulty,
    pub f0: Option<F0Track>,
    pub scoring: bool,
}
/// 每支麥克風一個檔案，沒有伴奏與效果。
#[derive(Debug, Clone, Default)]
pub struct NativeRecording {
    pub voices: Vec<NativeVoice>,
    pub rate: f32,
    pub keys: Vec<KeyMark>,
}
#[derive(Debug, Clone)]
pub struct NativeVoice {
    pub mic_id: Id,
    pub path: PathBuf,
    /** 有聲音的時間 */
    pub heard_ms: f64,
}
/// 錄音的位置、檔名開頭與要錄的麥克風，`None` 是全部。不再列出的麥克風，已經錄到的也丟掉。
#[derive(Debug, Clone, PartialEq)]
pub struct RecordPlan {
    pub dir: PathBuf,
    pub name: String,
    pub mics: Option<Vec<Id>>,
}
#[derive(Debug, Clone)]
pub enum AudioEvent {
    Pitch {
        part: Part,
        frames: Vec<PitchFrame>,
    },
    Live(LiveScore),
    Position {
        position_ms: f64,
        playing: bool,
    },
    /// 每位歌手一筆；一起唱而共用麥克風的人分數相同。
    Ended {
        scores: Vec<SingerScore>,
        recording: Option<NativeRecording>,
    },
    /// 不影響播放，但使用者應該知道，例如某一軌檔案損壞。
    Warning {
        message: String,
    },
    /// 設定的裝置回來了，引擎已自行切換。
    DeviceRestored {
        message: String,
    },
    DeviceLost {
        message: String,
        /** 沒有替代裝置，必須暫停 */
        pause: bool,
    },
    /// 開始或停止壓制某支麥克風的嘯叫。只在改變時送出。
    Feedback {
        mic_id: String,
        active: bool,
        hz: f32,
        reduced_db: f32,
    },
}
/// `singer` 是點歌項目裡第幾位歌手，不知道時由聲部判斷。
#[derive(Debug, Clone)]
pub struct SingerScore {
    pub singer: Option<usize>,
    pub part: Part,
    pub score: ScoreResult,
}
/// 指定 `mic_id` 時用已經連上的麥克風（可以是手機），忽略 `input_device`。都沒指定時用第一支。
#[derive(Debug, Clone, Default, serde::Deserialize)]
#[serde(default)]
pub struct CalibrateRequest {
    pub input_device: Option<String>,
    pub output_device: Option<String>,
    pub channel: u16,
    pub mic_id: Option<String>,
}
#[derive(Debug, Clone, serde::Serialize)]
pub struct Calibration {
    pub round_trip_ms: f32,
    pub confidence: f32,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct AudioStatus {
    pub output: Option<String>,
    pub inputs: Vec<String>,
    /// 設定了但目前找不到的裝置。
    pub missing: Vec<String>,
    pub output_latency_ms: f32,
    pub mic_latency_ms: f32,
    pub round_trip_ms: f32,
    pub calibrated: bool,
    /// 修音與變聲現場聽不聽得到；使用硬體監聽時只會出現在錄音裡。
    pub voice_change_audible: bool,
    /// 修音與變聲讓監聽多出的延遲。
    pub voice_change_latency_ms: f32,
    /// 實際使用的監聽方式，依擴大機接法可能與設定不同。
    pub monitor: MonitorMode,
    pub underruns: f64,
    /// 每支麥克風目前的音量，沒有在唱歌時也有。
    pub levels: Vec<MicLevel>,
}
#[derive(Debug, Clone, serde::Serialize)]
pub struct MicLevel {
    pub mic_id: Id,
    pub rms_db: f32,
    pub peak_db: f32,
    pub midi: Option<f32>,
}
/// 手機麥克風的聲音入口。丟掉它就會從引擎移除。
pub trait PhoneMicFeed: Send {
    /// 封包時間用的時鐘。
    fn clock_ms(&self) -> f64;
    /// `index` 是第一個樣本的編號，`at_ms` 是它被收進麥克風的時間。不會等待。
    fn push(&mut self, samples: &[f32], rate: u32, index: u64, at_ms: Option<f64>);
    fn quality(&self) -> PhoneMicQuality;
    /// 引擎重開後要重新加入。
    fn attached(&self) -> bool;
}
#[derive(Debug, Clone, Copy, Default)]
pub struct PhoneMicQuality {
    /** 從收音到混音器 */
    pub latency_ms: f32,
    pub jitter_ms: f32,
    /** 到目前為止補出來的聲音 */
    pub concealed_ms: f64,
}

#[async_trait]
pub trait NativeAudio: Send + Sync {
    fn available(&self) -> bool;
    async fn devices(&self) -> SvcResult<Vec<AudioDevice>>;
    /// `settings` 是要量測的裝置組合，不會存檔。
    async fn calibrate(
        &self,
        settings: AudioSettings,
        mic: Option<String>,
    ) -> SvcResult<Calibration>;
    /// 目前的裝置與延遲；引擎沒有執行時是 None。
    fn status(&self) -> Option<AudioStatus> {
        None
    }
    async fn configure(&self, audio: &AudioSettings) -> SvcResult<()>;
    async fn load(&self, song: StageLoad) -> SvcResult<()>;
    /// 正在播放的歌有了新的譜面。播放不中斷，分數從現在開始算。
    fn set_chart(&self, _song: StageLoad) {}
    fn set_transport(&self, t: &Transport);
    /// 換麥克風或裝置。
    fn set_mics(&self, mics: &[MicConfig]);
    /// 只改效果或音量，立即生效，不重開裝置。
    fn set_mic_fx(&self, _mic: &str, _fx: &VoiceFx) {}
    fn set_mic_gain(&self, _mic: &str, _gain_db: f32) {}
    /// 手機麥克風的聲音要不要也從喇叭播出。
    fn set_mic_speaker(&self, _mic: &str, _on: bool) -> SvcResult<()> {
        Err(ApiError::new(
            ErrorCode::FeatureDisabled,
            "phone microphones need the native audio engine",
        ))
    }
    /// 加入一支手機麥克風；同一個 id 會取代舊的並延續分數。可能要等裝置開啟。
    fn add_phone_mic(&self, _mic: &str, _label: &str) -> SvcResult<Box<dyn PhoneMicFeed>> {
        Err(ApiError::new(ErrorCode::AudioDeviceUnavailable, "phone microphones are not supported"))
    }
    /// 唱到一半換麥克風。
    fn set_singers(&self, _singers: &[SingerSlot], _difficulty: Difficulty) {}
    /// 停止目前的歌曲。
    /// 錄這首歌，或在歌手改變後更新要錄的麥克風。`None` 停止並刪除已經錄的部分。`load` 會先停掉上一首的。
    fn set_recording(&self, _plan: Option<RecordPlan>) {}
    fn stop(&self);
    /// 停止並釋放裝置。
    fn close(&self) {
        self.stop();
    }
    fn subscribe(&self) -> broadcast::Receiver<AudioEvent>;
}

pub trait Lyrics: Send + Sync {
    /// 回傳 (MIME, 內容)。
    fn export(&self, song: &Song, chart: &Chart, format: &str) -> SvcResult<(String, Vec<u8>)>;
    /// 把一句改成新的文字，時間在原句範圍內重新分配，並補上注音。
    fn rewrite_line(&self, line: &mut Line, text: &str, lang: Lang);
}

/// 邀請連結的工具說了什麼。
#[derive(Debug)]
pub enum LinkEvent {
    Url(String),
    /** 已經接上，網址可以用了 */
    Joined,
    Trouble(LinkProblem, String),
}
/// 替主機建立外面連得到的網址。
#[async_trait]
pub trait LinkService: Send + Sync {
    /// 已經有的程式。不會下載。
    async fn program(&self) -> Option<PathBuf>;
    /// 要下載什麼，給房主看。
    fn tool(&self) -> PlanItem;
    async fn download(
        &self,
        progress: &(dyn Fn(f32) + Send + Sync),
        cancel: &CancellationToken,
    ) -> SvcResult<PathBuf>;
    /// 把外面的要求轉到 127.0.0.1 的 `port`，直到 `cancel` 或程式自己結束。
    async fn run(
        &self,
        program: &std::path::Path,
        port: u16,
        cancel: &CancellationToken,
        say: &(dyn Fn(LinkEvent) + Send + Sync),
    ) -> SvcResult<()>;
    /// 連到 `url` 的 `/ping`，回傳它的答案。`quick` 是剛建立的臨時網址。
    async fn ask(&self, url: &str, nonce: &str, quick: bool) -> Result<String, LinkProblem>;
    fn pace(&self) -> crate::tunnel::Pace {
        Default::default()
    }
}

#[derive(Clone)]
pub struct Services {
    pub link: Arc<dyn LinkService>,
    pub imports: Arc<dyn ImportService>,
    pub search: Arc<dyn MediaSearch>,
    pub models: Arc<dyn ModelService>,
    pub audio: Arc<dyn NativeAudio>,
    pub lyrics: Arc<dyn Lyrics>,
    pub archives: Arc<dyn Archives>,
    pub takes: Arc<dyn Takes>,
}
/// 混音裡的一個人。
#[derive(Debug, Clone)]
pub struct VoicePart {
    /** 錄音檔 */
    pub raw: PathBuf,
    pub fx: VoiceFx,
    pub gain: f32,
    pub delay_ms: f32,
    /** 只在這些時間出聲（歌曲毫秒）；空的是整首 */
    pub windows: Vec<(f64, f64)>,
    /** 他唱的時候的 Key，和伴奏不同時移到伴奏的 Key */
    pub keys: Vec<KeyMark>,
}
#[derive(Debug, Clone)]
pub struct MixPlan {
    pub instrumental: f32,
    pub backing: f32,
    pub lead: f32,
    /** 用原唱補上的時間 */
    pub fill: Vec<(f64, f64)>,
    pub voices: Vec<VoicePart>,
    pub format: TakeFormat,
    pub cut: Option<MixCut>,
}
/// 只要歌曲的一段。`from`、`to` 是歌曲毫秒，淡入淡出是成品的毫秒。
#[derive(Debug, Clone, Copy)]
pub struct MixCut {
    pub from: f64,
    pub to: f64,
    pub fade_in: f32,
    pub fade_out: f32,
}
/// 錄音當時的歌曲。`chart` 已經套用接力，供修音與和聲參考。
#[derive(Debug, Clone)]
pub struct TakeSong {
    pub dir: PathBuf,
    pub song: Song,
    pub chart: Option<Chart>,
    pub meta: VoiceMeta,
}
/// 唱完之後的回放與匯出。輸出一律從歌曲開頭開始。
#[async_trait]
pub trait Takes: Send + Sync {
    /// 加上效果的歌聲，寫成 FLAC。`sung` 是他唱的時候的 Key，和 `t.meta` 不同時移過去。
    #[allow(clippy::too_many_arguments)]
    async fn voice(
        &self,
        t: TakeSong,
        raw: PathBuf,
        sung: Vec<KeyMark>,
        fx: VoiceFx,
        mono: bool,
        out: PathBuf,
        cancel: CancellationToken,
    ) -> SvcResult<()>;
    /// 那一軌不存在時回傳 false。
    async fn stem(
        &self,
        t: TakeSong,
        stem: StemKind,
        out: PathBuf,
        cancel: CancellationToken,
    ) -> SvcResult<bool>;
    async fn mix(
        &self,
        t: TakeSong,
        m: MixPlan,
        out: PathBuf,
        cancel: CancellationToken,
    ) -> SvcResult<()>;
    /// 錄音和歌曲差多少。
    async fn delay(
        &self,
        _t: TakeSong,
        _raw: PathBuf,
        _cancel: CancellationToken,
    ) -> SvcResult<TakeDelay> {
        no("alignment")
    }
    /// 每個檔案的建議音量，順序相同。
    async fn gains(
        &self,
        dir: PathBuf,
        song: Song,
        voices: Vec<(PathBuf, Vec<(f64, f64)>, f32)>,
    ) -> SvcResult<Vec<f32>>;
}

/// 模組不可用時的實作：每個動作都回傳明確錯誤，不假裝成功。
pub struct Unavailable(broadcast::Sender<ImportEvent>, broadcast::Sender<AudioEvent>);
impl Default for Unavailable {
    fn default() -> Self {
        Self(broadcast::channel(1).0, broadcast::channel(1).0)
    }
}
fn no<T>(what: &str) -> SvcResult<T> {
    Err(ApiError::new(
        ErrorCode::WorkerUnavailable,
        format!("{what} is not available in this build"),
    ))
}

#[async_trait]
impl Takes for Unavailable {
    async fn voice(
        &self,
        _: TakeSong,
        _: PathBuf,
        _: Vec<KeyMark>,
        _: VoiceFx,
        _: bool,
        _: PathBuf,
        _: CancellationToken,
    ) -> SvcResult<()> {
        no("mixing")
    }
    async fn stem(
        &self,
        _: TakeSong,
        _: StemKind,
        _: PathBuf,
        _: CancellationToken,
    ) -> SvcResult<bool> {
        no("mixing")
    }
    async fn mix(
        &self,
        _: TakeSong,
        _: MixPlan,
        _: PathBuf,
        _: CancellationToken,
    ) -> SvcResult<()> {
        no("mixing")
    }
    async fn gains(
        &self,
        _: PathBuf,
        _: Song,
        _: Vec<(PathBuf, Vec<(f64, f64)>, f32)>,
    ) -> SvcResult<Vec<f32>> {
        no("mixing")
    }
}
#[async_trait]
impl ImportService for Unavailable {
    async fn submit(&self, _: ImportRequest, _: Option<Id>) -> SvcResult<ImportJob> {
        no("import")
    }
    async fn jobs(&self) -> Vec<ImportJob> {
        vec![]
    }
    async fn cancel(&self, _: &str) -> SvcResult<()> {
        no("import")
    }
    async fn retry(&self, _: &str, _: RetryAs) -> SvcResult<ImportJob> {
        no("import")
    }
    async fn set_info(&self, _: &str, _: Option<SongInfo>) -> SvcResult<ImportJob> {
        no("import")
    }
    async fn answer_models(&self, _: &str, _: ModelAnswer, _: bool) -> SvcResult<ImportJob> {
        no("import")
    }
    async fn reprocess(&self, _: &str, _: Vec<Stage>, _: Option<Id>) -> SvcResult<ImportJob> {
        no("import")
    }
    async fn lyric_candidates(&self, _: &str) -> SvcResult<Vec<LyricCandidate>> {
        no("lyrics lookup")
    }
    async fn apply_lyrics(
        &self,
        _: &str,
        _: LyricChoice,
        _: Option<Id>,
        _: Option<&str>,
    ) -> SvcResult<ImportJob> {
        no("import")
    }
    fn subscribe(&self) -> broadcast::Receiver<ImportEvent> {
        self.0.subscribe()
    }
}
#[async_trait]
impl MediaSearch for Unavailable {
    async fn search(&self, _: &str, _: Option<Platform>, _: usize) -> SvcResult<Vec<SearchHit>> {
        no("online search")
    }
    async fn resolve(&self, _: &str) -> SvcResult<Resolved> {
        no("online search")
    }
}
#[async_trait]
impl Archives for Unavailable {
    async fn export(&self, _: ExportOptions, _: Option<String>) -> SvcResult<Download> {
        no("export")
    }
    async fn inspect(&self, _: PathBuf, _: Id) -> SvcResult<ArchiveInfo> {
        no("import")
    }
    async fn import(
        &self,
        _: PathBuf,
        _: Vec<u32>,
        _: OnDuplicate,
        _: Option<Id>,
    ) -> SvcResult<Unpacked> {
        no("import")
    }
}
#[async_trait]
impl ModelService for Unavailable {
    async fn hardware(&self) -> SvcResult<HardwareInfo> {
        no("hardware detection")
    }
    async fn list(&self) -> SvcResult<Vec<ModelInfo>> {
        no("model management")
    }
    async fn download(&self, _: &str) -> SvcResult<ModelInfo> {
        no("model management")
    }
    async fn remove(&self, _: &str) -> SvcResult<()> {
        no("model management")
    }
    async fn cancel_download(&self, _: &str) -> SvcResult<()> {
        no("model management")
    }
    async fn tiers(&self) -> SvcResult<Vec<TierInfo>> {
        no("model management")
    }
    async fn options(&self) -> SvcResult<ModelOptions> {
        no("model management")
    }
    async fn check(&self, _: &ModelSettings) -> SvcResult<()> {
        Ok(())
    }
    async fn plan(&self, _: PlanRequest) -> SvcResult<DownloadPlan> {
        no("model management")
    }
    async fn install(&self, _: Vec<String>) -> SvcResult<()> {
        no("model management")
    }
    async fn repair_python(&self) -> SvcResult<()> {
        no("model management")
    }
    async fn tools(&self, _: bool) -> SvcResult<Vec<ToolInfo>> {
        no("tool management")
    }
    async fn update_tool(&self, _: &str) -> SvcResult<()> {
        no("tool management")
    }
    async fn rollback_tool(&self, _: &str) -> SvcResult<()> {
        no("tool management")
    }
}
#[async_trait]
impl NativeAudio for Unavailable {
    fn available(&self) -> bool {
        false
    }
    async fn devices(&self) -> SvcResult<Vec<AudioDevice>> {
        Err(ApiError::new(ErrorCode::AudioDeviceUnavailable, "native audio is not available"))
    }
    async fn calibrate(&self, _: AudioSettings, _: Option<String>) -> SvcResult<Calibration> {
        Err(ApiError::new(ErrorCode::AudioDeviceUnavailable, "native audio is not available"))
    }
    async fn configure(&self, _: &AudioSettings) -> SvcResult<()> {
        Ok(())
    }
    async fn load(&self, _: StageLoad) -> SvcResult<()> {
        Err(ApiError::new(ErrorCode::AudioDeviceUnavailable, "native audio is not available"))
    }
    fn set_transport(&self, _: &Transport) {}
    fn set_mics(&self, _: &[MicConfig]) {}
    fn stop(&self) {}
    fn subscribe(&self) -> broadcast::Receiver<AudioEvent> {
        self.1.subscribe()
    }
}

/// 不依賴 kara-lyrics 的最小實作：LRC、SRT 匯出與平均分配時間。
pub struct BasicLyrics;
impl Lyrics for BasicLyrics {
    fn export(&self, song: &Song, chart: &Chart, format: &str) -> SvcResult<(String, Vec<u8>)> {
        let text = |l: &Line| l.tokens.iter().map(|t| t.text.as_str()).collect::<String>();
        let at = |ms: u32| (ms as i64 + chart.offset_ms as i64).max(0);
        let out = match format {
            "lrc" => {
                let mut s = format!("[ti:{}]\n[ar:{}]\n", song.title, song.artist);
                for l in &chart.lines {
                    let t = at(l.start_ms);
                    s += &format!(
                        "[{:02}:{:02}.{:02}]{}\n",
                        t / 60000,
                        t / 1000 % 60,
                        t / 10 % 100,
                        text(l)
                    );
                }
                s
            }
            "srt" => {
                let f = |t: i64| {
                    format!(
                        "{:02}:{:02}:{:02},{:03}",
                        t / 3_600_000,
                        t / 60000 % 60,
                        t / 1000 % 60,
                        t % 1000
                    )
                };
                chart
                    .lines
                    .iter()
                    .enumerate()
                    .map(|(i, l)| {
                        format!(
                            "{}\n{} --> {}\n{}\n\n",
                            i + 1,
                            f(at(l.start_ms)),
                            f(at(l.end_ms)),
                            text(l)
                        )
                    })
                    .collect()
            }
            _ => {
                return Err(ApiError::new(
                    ErrorCode::UnsupportedFormat,
                    format!("export format {format} is not available"),
                ));
            }
        };
        Ok(("text/plain; charset=utf-8".into(), out.into_bytes()))
    }
    fn rewrite_line(&self, line: &mut Line, text: &str, _lang: Lang) {
        let mut parts: Vec<String> = vec![];
        for c in text.chars() {
            let wide = matches!(c, '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}' | '\u{ac00}'..='\u{d7a3}' | '\u{f900}'..='\u{faff}');
            match parts.last_mut() {
                Some(p)
                    if !wide
                        && (c.is_whitespace() || !p.ends_with(' '))
                        && p.chars()
                            .next()
                            .is_some_and(|x| x.is_ascii() || !c.is_alphanumeric()) =>
                {
                    p.push(c)
                }
                _ => parts.push(c.to_string()),
            }
        }
        let n = parts.len().max(1) as u64;
        let (start, span) =
            (line.start_ms as u64, line.end_ms.saturating_sub(line.start_ms) as u64);
        line.tokens = parts
            .into_iter()
            .enumerate()
            .map(|(i, text)| Token {
                text,
                start_ms: (start + span * i as u64 / n) as u32,
                end_ms: (start + span * (i as u64 + 1) / n) as u32,
                ruby: None,
                roman: None,
                confidence: 0.5,
            })
            .collect();
    }
}
