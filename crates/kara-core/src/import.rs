use crate::{ApiError, ErrorCode, Id, Lang, LyricOrigin, Platform, UnixMs};

model! {
    pub struct SearchHit {
        pub platform: Platform,
        pub external_id: String,
        pub url: String,
        pub title: String,
        pub uploader: String,
        pub duration_ms: Option<u32>,
        pub thumbnail: Option<String>,
        pub views: Option<f64>,
        /// 曲庫已有這首時的 id。
        pub song_id: Option<Id>,
    }
}
model! {
    pub union ImportSource {
        Url {
            url: String,
        },
        /// 伺服器本機路徑，僅擁有者可用。
        File {
            path: String,
        },
        /// 先以 POST /uploads 上傳。
        Upload {
            upload_id: Id,
        },
        /// 歌曲庫主機裡的歌，`Song.away` 為 true 的才需要。
        Library {
            song_id: Id,
        },
    }
}
model! {
    /// Full：分離、辨識、對時、音高、評分。Simple：不跑任何模型，只放音樂、影片和搜尋到的歌詞。
    #[derive(Default)]
    pub enum ImportMode {
        #[default]
        Full,
        Simple,
    }
}
model! {
    pub struct ImportRequest {
        pub source: ImportSource,
        pub title: Option<String>,
        pub artist: Option<String>,
        pub lang: Option<Lang>,
        pub keep_video: Option<bool>,
        /// 使用者直接提供的歌詞（純文字或 LRC）。
        pub lyrics: Option<String>,
        /// 完成分離後自動加入這個房間的待唱清單。
        pub enqueue_room: Option<Id>,
        /// 同時加入這張歌單。
        #[serde(default)]
        pub playlist_id: Option<Id>,
        #[serde(default)]
        pub mode: ImportMode,
        /// 一次性：唱完後自動刪除。
        #[serde(default)]
        pub temporary: bool,
        /// 替房間點的歌：沒有人守在匯入頁，所以缺少模型時不停下來等。伺服器依 `enqueue_room` 填寫，用戶端不必送。
        #[serde(default)]
        pub for_room: bool,
        /// 超過這個長度（分鐘）就不下載。伺服器依派對規則與送出的人填寫，用戶端送的不採用。
        #[serde(default)]
        pub max_minutes: Option<u32>,
        /// 搜尋結果寫的長度，下載前先顯示在待唱清單。
        #[serde(default)]
        pub duration_ms: Option<u32>,
        /// 搜尋結果寫的歌名。只在下載前顯示，不影響辨識歌名；確定的歌名用 `title`。
        #[serde(default)]
        pub shown_title: Option<String>,
        /// 替房間點的一次性歌曲，唱完後留在曲庫。不能匯入到曲庫的人送的不採用。
        #[serde(default)]
        pub keep: Option<bool>,
    }
}
model! {
    pub enum Stage {
        Fetch,
        Separate,
        Lyrics,
        Transcribe,
        Verify,
        Align,
        Melody,
        Package,
    }
}
model! {
    #[derive(Default)]
    pub enum StageState {
        #[default]
        Pending,
        Running,
        Done,
        Skipped,
        Failed,
    }
}
model! {
    pub struct StageStatus {
        pub stage: Stage,
        pub state: StageState,
        /// 0–1
        pub progress: f32,
        /// 已完成 / 總數，例如第 31 句共 48 句。
        pub done: Option<u32>,
        pub total: Option<u32>,
    }
}
model! {
    pub enum JobState {
        Queued,
        Running,
        WaitingForGpu,
        WaitingForHost,
        DownloadingModel,
        /** 等使用者決定缺少的模型，見 `needs_models`。 */
        WaitingForModels,
        Done,
        Failed,
        Cancelled,
    }
}
model! {
    pub struct GpuWait {
        pub needed_mb: u32,
        pub free_mb: u32,
        /// 已經等了約一分鐘，而且「均衡」的模型需要的記憶體較少。
        #[serde(default)]
        pub try_smaller: bool,
    }
}
impl GpuWait {
    /// 畫面上看不看得出差別：GB 取到小數一位，需要的進位、剩下的捨去，才不會出現需要與剩餘相同卻還在等的情形。
    pub fn looks_like(&self, o: &Self) -> bool {
        let shown =
            |w: &Self| ((w.needed_mb * 10).div_ceil(1024), w.free_mb * 10 / 1024, w.try_smaller);
        shown(self) == shown(o)
    }
}
model! {
    pub struct ImportJob {
        pub id: Id,
        pub song_id: Option<Id>,
        pub title: String,
        pub artist: String,
        pub thumbnail: Option<String>,
        pub state: JobState,
        #[serde(default)]
        pub mode: ImportMode,
        #[serde(default)]
        pub temporary: bool,
        /// 可以唱時會自動加入點歌的房間。
        #[serde(default)]
        pub for_room: bool,
        /// 替房間點的歌，一讀到影片資訊就請點歌的人確認是哪首歌，這時還在下載。第一個是目前採用的。
        /// 不回答也會照常處理與排歌；以 POST /imports/{id}/info 回答，工作結束後為 null。
        #[serde(default)]
        pub asks_name: Option<InfoRequest>,
        /// 負責處理的運算主機名稱；本機處理時為 None。
        #[serde(default)]
        pub host: Option<String>,
        /// 從歌曲庫下載時，是曲庫裡的哪一首；一般匯入為 None。
        #[serde(default)]
        pub library_song: Option<Id>,
        /// 認不出是哪首歌時，請使用者確認或補上歌曲資訊。工作不會因此停下。
        #[serde(default)]
        pub needs_info: Option<InfoRequest>,
        /// 請匯入的人大致核對歌名、歌手與歌詞。歌詞來源一選定就出現，確認後為 null。工作不會因此停下。
        /// 只有新加入曲庫的歌才有；一次性點歌與曲庫裡已有的歌都沒有。
        #[serde(default)]
        pub review: Option<SongReview>,
        /// 需要尚未安裝的模型。工作停在這裡等使用者決定，其他歌曲照常進行。
        #[serde(default)]
        pub needs_models: Option<ModelRequest>,
        /// `waiting_for_gpu` 時還差多少記憶體，其他狀態為 null。
        #[serde(default)]
        pub gpu: Option<GpuWait>,
        #[serde(default)]
        pub notes: Vec<JobNote>,
        pub stages: Vec<StageStatus>,
        pub progress: f32,
        pub eta_ms: Option<f64>,
        pub error: Option<ApiError>,
        pub requested_by: Option<Id>,
        pub created_at: UnixMs,
        pub finished_at: Option<UnixMs>,
    }
}
model! {
    pub struct LyricCandidate {
        pub origin: LyricOrigin,
        pub external_id: String,
        pub title: String,
        pub artist: String,
        pub duration_ms: Option<u32>,
        pub has_line_sync: bool,
        pub has_word_sync: bool,
        /// 與模型聽到內容的符合度 0–1；尚未核對為 null。
        pub match_score: Option<f32>,
        pub preview: String,
    }
}

model! {
    /// 本機看到的運算主機狀態。
    pub struct ComputeStatus {
        pub online: bool,
        pub name: String,
        pub version: String,
        pub gpu: Option<String>,
        pub queued: u32,
        #[serde(default)]
        pub error: Option<ApiError>,
        /// 是否替其他電腦處理新歌。
        #[serde(default)]
        pub process: bool,
        /// 開放整個曲庫時的歌曲數。
        #[serde(default)]
        pub songs: Option<u32>,
        /// 新歌經過哪些主機，第一個是那台自己，最後一個負責處理。
        #[serde(default)]
        pub path: Vec<ComputeHop>,
        /// 那台再把新歌分給哪些主機，包含更後面的。
        #[serde(default)]
        pub hosts: Vec<ComputeHop>,
        /// 正在處理或排隊的工作，不含等使用者決定的。舊版沒有這一項。
        #[serde(default)]
        pub busy: Option<u32>,
        /// 同時處理幾首；0 是舊版，不知道。
        #[serde(default)]
        pub parallel: u32,
        /// 實際使用的等級，不會是 auto。
        #[serde(default)]
        pub tier: Option<crate::ModelTier>,
    }
}
model! {
    /// 已配對的一台處理主機。
    pub struct ComputeHostState {
        pub url: String,
        pub name: String,
        /** 正在替這台處理的歌曲數 */
        pub jobs: u32,
        pub status: ComputeStatus,
    }
}
model! {
    pub struct ComputeHop {
        pub id: Id,
        pub name: String,
        #[serde(default)]
        pub gpu: Option<String>,
    }
}
model! {
    /// 這台與歌曲庫主機之間的狀態。
    pub struct ComputeLibrary {
        pub online: bool,
        pub name: String,
        /// 歌曲庫的總數、已在這台的，以及等著送到歌曲庫的。
        pub total: u32,
        pub here: u32,
        pub to_send: u32,
        /// 這台原有、還沒送到歌曲庫的歌，需要使用者決定。
        pub older: u32,
        /// 還沒下載的大小。
        pub missing_bytes: f64,
        /// 下載到這台的歌佔用的大小。
        #[serde(default)]
        pub used_bytes: f64,
        /// 正在傳輸的歌。
        #[serde(default)]
        pub now: Option<LibraryTransfer>,
        #[serde(default)]
        pub error: Option<ApiError>,
    }
}
model! {
    pub struct LibraryTransfer {
        pub title: String,
        pub upload: bool,
        pub progress: f32,
    }
}
model! {
    pub struct ComputePlaylist {
        pub id: Id,
        pub name: String,
        /** 在哪一台主機 */
        #[serde(default)]
        pub host: String,
        pub count: u32,
        pub missing: u32,
        pub missing_bytes: f64,
    }
}
model! {
    pub enum SyncState {
        Running,
        Waiting,
        Stopped,
        Done,
        Failed,
    }
}
model! {
    /// 從運算主機把歌單下載到本機的進度。
    pub struct ComputeSync {
        pub state: SyncState,
        pub playlist_ids: Vec<Id>,
        pub done: u32,
        pub total: u32,
        pub bytes_done: f64,
        pub bytes_total: f64,
        #[serde(default)]
        pub eta_ms: Option<f64>,
        #[serde(default)]
        pub error: Option<ApiError>,
    }
}
model! {
    pub struct ComputeClient {
        pub id: Id,
        pub name: String,
        pub created_at: UnixMs,
        #[serde(default)]
        pub last_seen_at: Option<UnixMs>,
    }
}
model! {
    /// 運算主機這一側的分享設定。
    pub struct ComputeShare {
        pub enabled: bool,
        /// 替其他電腦處理新歌。
        pub process: bool,
        /// 其他電腦可以使用整個曲庫，也可以把新歌存進來。
        pub library: bool,
        pub keep: bool,
        pub playlists: Vec<Id>,
        pub urls: Vec<String>,
        pub code: Option<String>,
        pub code_expires_at: Option<UnixMs>,
        pub clients: Vec<ComputeClient>,
    }
}

model! {
    /// 值得讓使用者知道、但不算錯誤的事。
    pub enum JobNote {
        /// 語言模型讀標題逾時或失敗，改用規則。
        TitleByRules,
        /// 新的歌詞已經完成；歌正在唱，唱完才換上。
        AfterSong,
        /// 替房間點的歌缺少模型，沒有等人決定，用已經安裝的完成。
        WithoutModels,
    }
}
model! {
    /// 還沒安裝的模型、工具（例如 "ffmpeg"）或 Python 環境（"python-env"）。
    pub struct NeededItem {
        pub id: Id,
        pub name: String,
        pub bytes: f64,
    }
}
model! {
    pub struct ModelRequest {
        pub items: Vec<NeededItem>,
        /// 這首歌的語言不在設定的演唱語言內；是的話，介面要說明。
        pub lang: Option<Lang>,
        /// 可以選「用已安裝的模型」。
        pub can_use_installed: bool,
        /// 可以選「不辨識，只用找到的歌詞」。
        pub can_skip: bool,
        /// 上次下載失敗的原因。
        pub error: Option<ApiError>,
    }
}
model! {
    /// 只對這首歌有效；`Download` 只允許下載清單上的項目。
    pub enum ModelAnswer {
        Download,
        UseInstalled,
        LyricsOnly,
    }
}
model! {
    /// 請使用者核對的原因。介面用一句話說明，不顯示百分比。TV size 或剪短的版本本身不是疑點。
    pub enum Doubt {
        /// 歌名是猜的。
        TitleUnsure,
        ArtistUnsure,
        /// 聽不出是哪種語言，或聽到的與歌詞的語言不一致。使用者指定過就不會出現。
        LangUnsure,
        /// 所有來源都沒有歌詞，或找到的都不符合。
        NoLyrics,
        /// 整首沒有聽到人聲，會當成純音樂。
        NoVoice,
        /// 歌詞的歌曲長度和這個檔案不同，而且不是單純剪短。
        LengthDiffers,
        /// 聽到的內容和歌詞不太符合。
        LowMatch,
        /// 可能是同一首歌的其他版本，例如翻唱或現場。
        OtherVersion,
        /// 確認之後才聽出歌詞不符合。每首歌最多一次。
        ChangedAfterConfirm,
    }
}
model! {
    /// 準備採用的歌詞。
    pub struct ReviewLyrics {
        pub origin: LyricOrigin,
        /// 使用者自己貼上或辨識得到的歌詞為空字串。
        pub external_id: String,
        /// 來源網站上的歌名與歌手。
        pub title: String,
        pub artist: String,
        pub duration_ms: Option<u32>,
        pub lines: u32,
        /// 第一句開始的時間；沒有時間資訊時為 null。
        pub first_line_ms: Option<u32>,
        /// 最前面最多 6 行，以換行分隔。
        pub preview: String,
        pub has_line_sync: bool,
        pub has_word_sync: bool,
        pub has_translation: bool,
        /// 同 `LyricCandidate.match_score`；聽寫的、自己貼上的，以及還沒聽過時為 null。
        #[serde(default)]
        pub match_score: Option<f32>,
    }
}
model! {
    /// 加入歌曲庫前，請匯入的人核對的內容。聽過之後會更新一次。
    pub struct SongReview {
        pub title: String,
        pub artist: String,
        pub lang: Lang,
        pub duration_ms: u32,
        pub lyrics: Option<ReviewLyrics>,
        /// 其他可以改用的歌詞，最多 12 份。
        pub others: Vec<LyricCandidate>,
        pub guesses: Vec<SongGuess>,
        /// 已經和聽到的內容比對過。
        pub heard: bool,
        pub doubts: Vec<Doubt>,
        /// 上次搜尋歌詞用的關鍵字。
        pub query: String,
        /// 可以改用辨識得到的歌詞：以 `candidate: { origin: "model", external_id: "" }` 確認。
        pub can_transcribe: bool,
        /// 可以試聽的原曲在歌曲包裡的檔名。歌還沒有抓到這台電腦時為 null。
        pub original: Option<String>,
        /// 匯入的檔案原本的名稱；網址沒有。檔案沒有歌曲資訊時 `title` 與 `artist` 是空的，這裡可以當提示。
        #[serde(default)]
        pub file_name: Option<String>,
        /// 開始唱的時間；還沒聽過，或沒有人唱時為 null。
        #[serde(default)]
        pub first_voice_ms: Option<u32>,
        /// 見 `Song.duet_model`。只是提議，不影響匯入。
        #[serde(default)]
        pub duet_model: Option<String>,
    }
}
model! {
    /// GET /songs/{id}/review：曲庫裡的歌目前的歌名、歌手與歌詞，用來修正「歌詞不對」。
    pub struct SongFix {
        pub review: SongReview,
        /// 歌詞有手動修正過，換歌詞時會失去。要先告訴使用者，再以 `discard_edits: true` 送出。
        pub edited: bool,
        /// 可以回到上一次修正之前。
        pub can_undo: bool,
        /// 還在進行的修正。
        pub job_id: Option<Id>,
    }
}
model! {
    /// POST /songs/{id}/fix 與 /fix/undo。不需要重跑任何步驟時（例如只改歌名）`job` 為 null。
    /// 工作完成前，歌照常用原本的歌詞唱；失敗時也維持原本的。
    pub struct FixResult {
        pub song: crate::Song,
        pub job: Option<ImportJob>,
    }
}
model! {
    /// POST /songs/{id}/fix/undo。上次修正之後又有手動修正時，要有 `discard_edits: true`。
    #[derive(Default)]
    #[serde(default)]
    pub struct UndoRequest {
        pub discard_edits: bool,
    }
}
model! {
    pub struct CandidateRef {
        pub origin: LyricOrigin,
        pub external_id: String,
    }
}
model! {
    /// POST /imports/{id}/confirm 與 POST /songs/{id}/fix。沒有的欄位代表維持目前的內容；全部沒有代表都正確。
    /// `lyrics` 與 `candidate` 只能擇一。目前沒有歌名或歌手時，這兩個欄位要填。
    #[derive(Default)]
    #[serde(default)]
    pub struct ConfirmRequest {
        pub title: Option<String>,
        /// 空字串代表沒有歌手。
        pub artist: Option<String>,
        pub lang: Option<Lang>,
        /// 純文字或 LRC。
        pub lyrics: Option<String>,
        pub candidate: Option<CandidateRef>,
        /// 只用在 `/fix`：舞台要不要隱藏歌詞。換另一份歌詞時會自動恢復顯示。
        pub hide_lyrics: Option<bool>,
        /// 只用在 `/fix`：歌正在唱也立刻換上，不等唱完。接力中的歌除外。
        pub now: bool,
        /// 只用在 `/fix`：同意失去手動修正過的歌詞。
        pub discard_edits: bool,
    }
}
impl ConfirmRequest {
    /// 沒有要改歌名、歌手、語言或歌詞。
    pub fn is_empty(&self) -> bool {
        self.title.is_none()
            && self.artist.is_none()
            && self.lang.is_none()
            && self.lyrics.is_none()
            && self.candidate.is_none()
    }
}
model! {
    /// POST /imports/confirm 每一首的結果；`job` 與 `error` 恰有一個。
    pub struct ConfirmResult {
        pub id: Id,
        pub job: Option<ImportJob>,
        pub error: Option<ApiError>,
    }
}
model! {
    /// POST /imports/{id}/search。有 `query` 就原樣搜尋；沒有就用歌名加歌手，沒填的用目前的。
    #[derive(Default)]
    #[serde(default)]
    pub struct LyricSearch {
        pub query: Option<String>,
        pub title: Option<String>,
        pub artist: Option<String>,
    }
}
model! {
    pub struct SourceFailure {
        pub origin: LyricOrigin,
        pub code: ErrorCode,
    }
}
model! {
    #[derive(Default)]
    pub struct LyricSearchResult {
        pub candidates: Vec<LyricCandidate>,
        /// 這次沒有回應或限制次數的來源；其他來源的結果照常回傳。
        pub failed: Vec<SourceFailure>,
    }
}
model! {
    pub enum GuessSource {
        Tags,
        FileName,
        VideoTitle,
        Heard,
    }
}
model! {
    pub struct SongGuess {
        pub title: String,
        pub artist: String,
        pub source: GuessSource,
        pub confidence: f32,
        #[serde(default)]
        pub origin: Option<LyricOrigin>,
    }
}
model! {
    #[derive(Default)]
    pub struct InfoRequest {
        pub guesses: Vec<SongGuess>,
    }
}
impl InfoRequest {
    /// 讀不出歌名或歌手。`ConfirmMode::Unsure` 只在這時問。
    pub fn unclear(&self) -> bool {
        self.guesses.first().is_none_or(|g| g.title.trim().is_empty() || g.artist.trim().is_empty())
    }
}
