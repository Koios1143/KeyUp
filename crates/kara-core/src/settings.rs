use crate::{ApiError, Difficulty, Lang, Profile, Role, SkinChoice, VoiceFx};
use std::collections::BTreeMap;

model! {
    /// 使用情境。決定哪些設定見 `scene.rs`，之後每項都能單獨改。
    #[derive(Default, PartialOrd, Ord)]
    pub enum Scenario {
        /// 接電視與喇叭，開機直接進入，取代商用機台。
        Console,
        /// 自己在電腦前唱。
        #[default]
        Personal,
        /// 很多人輪流唱，自動接下一首。
        Party,
        /// 每個人在自己家，用邀請連結一起唱。
        Friends,
        /// 無螢幕主機或 NAS，只提供服務。
        Server,
    }
}
model! {
    pub struct Features {
        pub microphone: bool,
        /// 可以把手機當麥克風。`microphone` 關閉時一併停用。
        #[serde(default = "on")]
        pub phone_mic: bool,
        pub scoring: bool,
        pub video: bool,
        pub phone_remote: bool,
        pub online_rooms: bool,
        pub online_import: bool,
        pub accounts: bool,
        pub guests: bool,
        pub recording: bool,
        pub public_api: bool,
        /// 自己註冊的新帳號需要房主核准，核准前只有訪客的權限。
        #[serde(default)]
        pub approve_accounts: bool,
    }
}
model! {
    #[derive(Default)]
    pub enum AudioEngine {
        #[default]
        Auto,
        Native,
        Browser,
    }
}
model! {
    pub enum MonitorMode {
        Hardware,
        Software,
        Off,
    }
}
model! {
    /// 麥克風怎麼接。監聽、消除漏音等設定由介面依此一次帶入，之後仍可個別調整。
    /// 「只播放、不評分」不在這裡，由 `Features` 的 microphone 與 scoring 表示。
    pub enum MicWiring {
        /// 接在這台主機，歌聲由 KeyUp 播放。
        Direct,
        /// 接在擴大機或混音器，每支麥克風各有一路訊號進這台主機。
        Channels,
        /// 接在擴大機，所有歌聲（可能連同音樂與回音）混成一路進這台主機。
        Mixed,
        /// 擴大機沒有訊號進來，用手機或這台主機的麥克風收現場的聲音，只用來評分。
        Room,
    }
}
impl AudioSettings {
    /// 監聽方式。收現場聲音的麥克風從喇叭播出來只會嘯叫，所以不論怎麼設定都不播放。
    pub fn monitoring(&self) -> MonitorMode {
        if self.mic_wiring == Some(MicWiring::Room) { MonitorMode::Off } else { self.monitor }
    }
}
impl MicWiring {
    /// 一支麥克風聽得到所有人，分不出誰在唱。
    pub fn shared(self) -> bool {
        matches!(self, Self::Mixed | Self::Room)
    }
}
model! {
    pub struct MicConfig {
        pub id: String,
        pub device_id: String,
        /// 多聲道介面的聲道，從 0 起。
        pub channel: u16,
        pub label: String,
        pub gain_db: f32,
        #[serde(default)]
        pub fx: VoiceFx,
        pub enabled: bool,
        /// 固定使用者；null 則每首指定。
        pub profile_id: Option<String>,
    }
}
model! {
    pub struct AudioSettings {
        pub engine: AudioEngine,
        pub output_device: Option<String>,
        pub mics: Vec<MicConfig>,
        pub exclusive: bool,
        pub buffer_frames: Option<u32>,
        pub monitor: MonitorMode,
        /// 校正後的來回延遲。
        pub round_trip_ms: Option<f32>,
        pub video_offset_ms: f32,
        /// 畫面比聲音晚出現的時間。影片、歌詞與音高一起提前這麼多，例如聲音接擴大機、畫面接電視。
        #[serde(default)]
        pub screen_delay_ms: f32,
        pub cancel_bleed: bool,
        pub master: f32,
        /// 防嘯叫。null 為自動：麥克風聲音從喇叭播出時開啟，耳機與硬體監聽時關閉。
        #[serde(default)]
        pub feedback_guard: Option<bool>,
        /// 麥克風怎麼接；null 為還沒選，等同每人一支麥克風。
        #[serde(default)]
        pub mic_wiring: Option<MicWiring>,
    }
}
model! {
    #[derive(Default)]
    pub enum ModelTier {
        /// 依偵測到的硬體決定。
        #[default]
        Auto,
        /// 最好的效果，需要約 8 GB 以上可用 VRAM。
        Max,
        Standard,
        /// CPU 或內顯可用。
        Light,
        /// 不在這台處理匯入。
        Off,
    }
}
fn on() -> bool {
    true
}
/// 台語與粵語使用者較少，需要時才開啟。
fn languages() -> Vec<Lang> {
    vec![Lang::Zh, Lang::Ja, Lang::Ko, Lang::En]
}
model! {
    pub struct ModelSettings {
        pub tier: ModelTier,
        /// 會唱的語言，至少一種。只下載這些語言需要的模型。
        #[serde(default = "languages")]
        pub languages: Vec<Lang>,
        /// 工作代號 → 模型 id，覆寫該級距的預設，例如 "asr.zh"。
        pub overrides: BTreeMap<String, String>,
        /// 可用 VRAM 達到此值就開始，即使低於模型的需求。null 依模型自動判斷。
        #[serde(default)]
        pub start_vram_mb: Option<u32>,
        pub wait_for_vram: bool,
        pub parallel_jobs: u8,
        /// Hugging Face 鏡像網址。
        pub mirror: Option<String>,
        /// 分出主唱與和聲。關閉時不下載也不使用這個模型，改以完整人聲辨識歌詞與旋律。
        #[serde(default = "on")]
        pub split_backing: bool,
        /// 以小型語言模型從影片標題讀出歌名與歌手。關閉時不下載也不使用，只用規則。
        #[serde(default = "on")]
        pub read_titles: bool,
        /// 需要模型的匯入交給這些主機處理，完成後把歌曲抓回本機。哪一台有空就給哪一台；最多 8 台。
        #[serde(default)]
        pub compute_hosts: Vec<ComputeHost>,
        /// 本機算得動時也優先交給它們。
        #[serde(default = "on")]
        pub prefer_hosts: bool,
    }
}
model! {
    /// 另一台負責跑模型的主機（例如家裡有顯示卡的電腦）。唱歌、待唱清單、手機遙控仍在本機進行。
    pub struct ComputeHost {
        /// 那台伺服器自己的編號，用來認出同一台的不同網址。較早配對的是空字串。
        #[serde(default)]
        pub id: String,
        pub url: String,
        pub name: String,
        /// 配對後的憑證；讀取設定時一律回空字串。
        #[serde(default)]
        pub token: String,
    }
}
model! {
    /// 歌曲庫裡的歌何時下載到這台。
    #[derive(Default)]
    pub enum LibraryDownload {
        /** 自動下載全部的歌。 */
        #[default]
        All,
        /** 點歌時才下載。 */
        OnDemand,
    }
}
model! {
    /// 存放歌曲的主機。這台匯入的新歌會送過去，那台的歌會出現在這台的曲庫。
    pub struct LibraryHost {
        pub url: String,
        pub name: String,
        #[serde(default)]
        pub download: LibraryDownload,
        /// 點歌時才下載時，下載的歌最多佔多少 GB；超過時從最久沒唱的開始移除。null 是不限制。
        #[serde(default)]
        pub keep_gb: Option<f32>,
        /// 這個時間之後加入這台的歌才會送到歌曲庫；0 代表全部。
        #[serde(default)]
        pub since: crate::UnixMs,
        /// 配對後的憑證；讀取設定時一律回空字串。
        #[serde(default)]
        pub token: String,
    }
}
model! {
    pub enum HttpsMode {
        Off,
        SelfSigned,
        Custom,
        Tailscale,
    }
}
model! {
    /// 格式與瀏覽器的 RTCIceServer 相同。
    pub struct IceServer {
        pub urls: Vec<String>,
        #[serde(default)]
        pub username: Option<String>,
        #[serde(default)]
        pub credential: Option<String>,
    }
}
model! {
    pub struct NetworkSettings {
        pub port: u16,
        pub lan: bool,
        pub https: HttpsMode,
        pub https_port: u16,
        pub cert_path: Option<String>,
        pub key_path: Option<String>,
        pub public_url: Option<String>,
        /** 線上房間連線用的 STUN／TURN */
        #[serde(default)]
        pub ice_servers: Vec<IceServer>,
    }
}
model! {
    /// 歌曲加入曲庫前，什麼時候請匯入的人核對。處理不會因此停下。
    #[derive(Default)]
    pub enum ConfirmMode {
        #[default]
        Always,
        /// 只在有疑點時。
        Unsure,
        Never,
    }
}
model! {
    pub struct ImportSettings {
        pub max_video_height: u32,
        pub keep_original_audio: bool,
        pub lyric_providers: Vec<String>,
        pub cookies_file: Option<String>,
        pub proxy: Option<String>,
        pub storage_limit_gb: Option<f32>,
        #[serde(default)]
        pub confirm: ConfirmMode,
        /// 新歌的處理方式。`Simple` 給跑不動模型的主機：不分離、不核對歌詞，也沒有音高與評分。
        #[serde(default)]
        pub mode: crate::ImportMode,
    }
}
model! {
    /// 派對規則中誰可以做某件事。房主、主機的畫面、線上房間的主持人一律可以；自己點的或自己唱的歌，本人一律可以調整。
    pub enum PartyLevel {
        Owner,
        Members,
        Everyone,
    }
}
/// 舊版是 `guests_can_*` 布林值：true 是所有人，false 是成員。
fn level<'d, D: serde::Deserializer<'d>>(d: D) -> Result<PartyLevel, D::Error> {
    #[derive(serde::Deserialize)]
    #[serde(untagged)]
    enum Any {
        Old(bool),
        New(PartyLevel),
    }
    Ok(match <Any as serde::Deserialize>::deserialize(d)? {
        Any::Old(true) => PartyLevel::Everyone,
        Any::Old(false) => PartyLevel::Members,
        Any::New(l) => l,
    })
}
model! {
    /// 新使用者與訪客一開始的歌手設定。
    #[serde(default)]
    pub struct SingerDefaults {
        /** 導唱音量 0–1.5 */
        pub guide_level: f32,
        /** 補唱 */
        pub fill_in: bool,
    }
}
model! {
    /// 在舞台上調過的導唱音量與補唱，之後用在誰的歌。
    #[derive(Default)]
    pub enum StageTuning {
        /// 只用在同一個人的歌，其他人用自己的設定。
        #[default]
        Person,
        /// 所有人的歌，也不看個人設定。
        Stage,
    }
}
model! {
    /// 演唱時，其他人能不能用手機把表情送到舞台。
    #[derive(Default)]
    pub enum ReactionLevel {
        /// 不能送。
        Off,
        /// 只有飄過畫面的表情。
        Float,
        /// 很多人送同一個表情時，再加上特效。
        #[default]
        Full,
    }
}
model! {
    #[serde(default)]
    pub struct PartySettings {
        pub fair_queue: bool,
        /// 切掉別人的歌、跳轉、重唱、循環。
        #[serde(alias = "guests_can_skip", deserialize_with = "level")]
        pub can_skip: PartyLevel,
        /// 點一次：從網路或手機加歌，唱完後刪除。
        #[serde(deserialize_with = "level")]
        pub can_once: PartyLevel,
        /// 匯入到曲庫，以及把點一次的歌留下來。可以匯入的人也可以點一次。
        #[serde(alias = "guests_can_import", deserialize_with = "level")]
        pub can_import: PartyLevel,
        /// 插播、立即播放。
        #[serde(alias = "guests_can_insert", deserialize_with = "level")]
        pub can_insert: PartyLevel,
        /// 拖曳排序、洗牌。
        #[serde(alias = "guests_can_reorder", deserialize_with = "level")]
        pub can_reorder: PartyLevel,
        /// 調整別人的歌：暫停、升降調、速度、音量、補唱，以及待唱歌曲的歌手與 Key。
        #[serde(alias = "guests_can_control", deserialize_with = "level")]
        pub can_control: PartyLevel,
        /// 換我唱：接手別人正在唱的歌。
        pub can_sing: PartyLevel,
        /// 清空待唱清單、刪除別人點的歌。
        pub can_clear: PartyLevel,
        /// 暫停點歌。暫停時仍能點歌的也是這些人，訪客除外。
        pub can_lock: PartyLevel,
        /// 載入後倒數幾秒開始，0–15。0 是不倒數，等人按開始。
        pub start_countdown_s: u32,
        /// 加入時、QR 旁與房間裡顯示的主機名稱，最多 40 個字。
        pub host_name: String,
        pub singer_defaults: SingerDefaults,
        pub stage_tuning: StageTuning,
        /// 同一首歌可以重複排在待唱清單。
        pub allow_duplicates: bool,
        pub max_per_person: Option<u32>,
        /// 待唱清單最多幾首，1–200；null 是不限。擁有者不受限制。
        pub max_queue: Option<u32>,
        /// 一次貼上或加入整份歌單時最多幾首，1–50；null 是不限。擁有者不受限制。
        pub max_list_songs: Option<u32>,
        /// 點歌與加入新歌的長度上限，5–30 分鐘。擁有者不受限制。
        pub max_song_minutes: u32,
        /// 點一次的歌唱完後留在曲庫，成績也留紀錄。
        pub keep_requests: bool,
        pub autoplay: bool,
        pub show_result_ms: u32,
        /// 手機反應。演唱的人可以用 `QueueItem.reactions` 關掉自己那首歌的。
        pub reactions: ReactionLevel,
    }
}
/// 歌曲是不是比 `minutes` 分鐘長。各網站的長度只精確到秒，解碼後也會多出一點，所以留兩秒。
pub fn longer_than(ms: u32, minutes: u32) -> bool {
    ms > minutes.saturating_mul(60_000).saturating_add(2000)
}
impl PartySettings {
    /// 這個人點歌與加入新歌的長度上限（分鐘）。
    pub fn song_limit(&self, who: Option<&Profile>) -> Option<u32> {
        (!who.is_some_and(|p| p.role == Role::Owner)).then_some(self.max_song_minutes)
    }
    /// 這個人一次能加入幾首歌。
    pub fn list_limit(&self, who: Option<&Profile>) -> Option<u32> {
        self.max_list_songs.filter(|_| !who.is_some_and(|p| p.role == Role::Owner))
    }
    /// 這個人能不能點這麼長的歌。
    pub fn check_length(&self, who: Option<&Profile>, ms: u32) -> Result<(), ApiError> {
        match self.song_limit(who) {
            Some(n) if longer_than(ms, n) => Err(ApiError::song_too_long(n)),
            _ => Ok(()),
        }
    }
}
model! {
    /// 什麼時候用輪播背景。
    #[derive(Default)]
    pub enum BackgroundWhen {
        /// 沒有影片也沒有封面。
        #[default]
        NoArtwork,
        /// 沒有影片，即使有封面。
        NoVideo,
    }
}
model! {
    /// 歌曲沒有畫面時，舞台輪播房主準備的圖片與影片。
    #[serde(default)]
    pub struct BackgroundSettings {
        pub enabled: bool,
        pub when: BackgroundWhen,
        /// 每張圖片顯示幾秒，5–120。影片播完才換。
        pub seconds: u16,
        pub shuffle: bool,
    }
}
impl Default for BackgroundSettings {
    fn default() -> Self {
        Self { enabled: true, when: BackgroundWhen::NoArtwork, seconds: 20, shuffle: true }
    }
}
model! {
    pub enum BackgroundKind {
        Image,
        Video,
    }
}
model! {
    pub struct BackgroundItem {
        pub id: String,
        pub kind: BackgroundKind,
        /// 上傳時的檔名，只供顯示。
        pub name: String,
        /// 檔案的網址，支援 Range。內容不會改變。
        pub url: String,
        pub width: u32,
        pub height: u32,
        /// 影片的長度。圖片，或檔案沒有寫明長度時是 null。
        pub duration_ms: Option<f64>,
        pub bytes: f64,
    }
}
model! {
    /// 設定與清單放在一起，因為舞台不一定有權限讀取全部設定。
    pub struct Backgrounds {
        pub settings: BackgroundSettings,
        /// 依播放順序。
        pub items: Vec<BackgroundItem>,
    }
}
model! {
    pub struct AppSettings {
        pub setup_done: bool,
        pub scenario: Scenario,
        /// 其他情境上次離開時的設定。
        #[serde(default)]
        pub scenes: BTreeMap<Scenario, crate::SceneSettings>,
        #[serde(default)]
        pub start: crate::StartPage,
        pub library_path: String,
        pub locale: String,
        pub features: Features,
        pub audio: AudioSettings,
        pub models: ModelSettings,
        /// 有值時，歌曲存放在這台主機。
        #[serde(default)]
        pub library_host: Option<LibraryHost>,
        pub network: NetworkSettings,
        pub import: ImportSettings,
        pub party: PartySettings,
        #[serde(default)]
        pub backgrounds: BackgroundSettings,
        /// 這台主機的舞台用哪個 skin。
        #[serde(default)]
        pub skin: SkinChoice,
        pub difficulty: Difficulty,
        /// 新使用者與訪客的介面預設。
        pub ui: UiPrefs,
    }
}

impl Default for SingerDefaults {
    fn default() -> Self {
        Self { guide_level: 0.15, fill_in: false }
    }
}
impl Default for PartySettings {
    fn default() -> Self {
        use PartyLevel::*;
        Self {
            fair_queue: false,
            can_skip: Members,
            can_once: Everyone,
            can_import: Members,
            can_insert: Members,
            can_reorder: Members,
            can_control: Members,
            can_sing: Everyone,
            can_clear: Members,
            can_lock: Members,
            start_countdown_s: 4,
            host_name: crate::PRODUCT_NAME.into(),
            singer_defaults: SingerDefaults::default(),
            stage_tuning: StageTuning::Person,
            allow_duplicates: true,
            max_per_person: None,
            max_queue: Some(20),
            max_list_songs: Some(5),
            max_song_minutes: 30,
            keep_requests: false,
            autoplay: true,
            show_result_ms: 12000,
            reactions: ReactionLevel::Full,
        }
    }
}

// ---- 介面自訂。跟著使用者帳號走 ----
model! {
    pub enum PitchStyle {
        Line,
        Curve,
        Dots,
        Bars,
        Off,
    }
}
model! {
    pub enum LyricLayout {
        Karaoke,
        Scroll,
        OnPitch,
    }
}
/// 沒選過時只有日文顯示讀音。
fn ruby() -> Vec<Lang> {
    vec![Lang::Ja]
}
/// 舊版是「關閉、只有日文、所有語言」三選一。
fn ruby_langs<'d, D: serde::Deserializer<'d>>(d: D) -> Result<Vec<Lang>, D::Error> {
    #[derive(serde::Deserialize)]
    #[serde(untagged)]
    enum Any {
        New(Vec<Lang>),
        Old(String),
    }
    Ok(match <Any as serde::Deserialize>::deserialize(d)? {
        Any::New(l) => l,
        Any::Old(s) => match &s[..] {
            "off" => vec![],
            "always" => vec![Lang::Ja, Lang::Zh, Lang::Yue, Lang::Nan, Lang::Ko],
            _ => ruby(),
        },
    })
}
model! {
    #[derive(Default)]
    pub enum ChineseReading {
        #[default]
        Zhuyin,
        Pinyin,
    }
}
model! {
    pub enum Density {
        Compact,
        Normal,
        Large,
    }
}
model! {
    pub enum Backdrop {
        Video,
        Cover,
        Color,
        Black,
    }
}
model! {
    /// 影片本身帶有字幕時的處理：不處理、壓暗下緣、歌詞上移。
    #[derive(Default)]
    pub enum VideoSubtitles {
        #[default]
        Keep,
        Dim,
        Raise,
    }
}
model! {
    pub struct ThemePrefs {
        /// 內建主題 id，或 "custom"。
        pub preset: String,
        /// 各分部顏色 [A, B, C, D, 齊唱]。
        pub colors: Vec<String>,
        pub glass_opacity: f32,
        pub glass_blur_px: f32,
        pub radius_px: f32,
        pub font: String,
        pub density: Density,
        pub reduce_motion: bool,
        /// 介面的動態效果。null 是舊資料：`reduce_motion` 為 true 時等於 `off`，否則等於 `full`。
        #[serde(default)]
        pub motion: Option<Motion>,
        /// 電腦與電視選歌清單的歌曲列。
        #[serde(default)]
        pub song_row: SongRow,
    }
}
model! {
    /// `Tinted`：難度是染色的封面。`Block`：純色塊。`Number`：放大的數字。`Cover`：封面在左、難度在右。
    #[derive(Default)]
    pub enum SongRow {
        #[default]
        Tinted,
        Block,
        Number,
        Cover,
    }
}
model! {
    /// `Full`：全部。`Calm`：只留切換畫面的淡入淡出。`Off`：沒有動畫。
    #[derive(Default)]
    pub enum Motion {
        #[default]
        Full,
        Calm,
        Off,
    }
}
model! {
    /// 技巧符號的畫法。`Line`：跟歌手同色的線條。`Color`：每種技巧一個顏色。`Badge`：圓形色塊。
    #[derive(Default)]
    pub enum TechniqueStyle {
        Line,
        #[default]
        Color,
        Badge,
    }
}
model! {
    /// 技巧次數放在舞台的哪一邊。
    #[derive(Default)]
    pub enum TechniqueSide {
        #[default]
        Left,
        Right,
    }
}
model! {
    pub struct PitchPrefs {
        pub style: PitchStyle,
        pub height: f32,
        pub show_tail: bool,
        pub show_grid: bool,
        /** 在播放位置畫一條直線，音符碰到時開口唱 */
        #[serde(default)]
        pub show_start: bool,
        pub show_judge: bool,
        pub seconds_ahead: f32,
        #[serde(default)]
        pub technique_style: TechniqueStyle,
        #[serde(default)]
        pub technique_side: TechniqueSide,
        /// 偵測到技巧時，在那個音的上面畫符號。
        #[serde(default = "on")]
        pub show_techniques: bool,
        /// 演唱時顯示每種技巧用了幾次。
        #[serde(default)]
        pub show_technique_count: bool,
    }
}
model! {
    pub struct LyricPrefs {
        pub layout: LyricLayout,
        pub scale: f32,
        /** 顯示讀音的語言 */
        #[serde(default = "ruby", deserialize_with = "ruby_langs")]
        pub ruby: Vec<Lang>,
        pub roman: bool,
        pub translation: Option<String>,
        pub outline: f32,
        pub idle_opacity: f32,
        /// 中文讀音的寫法：注音或漢語拼音。譜面存的是拼音，由網頁轉換。
        #[serde(default)]
        pub chinese_reading: ChineseReading,
    }
}
model! {
    /// 舞台元件的位置，單位為畫面比例 0–1。沒列出的元件用預設位置。
    pub struct StageItem {
        pub id: String,
        pub visible: bool,
        pub x: f32,
        pub y: f32,
        pub w: f32,
        pub h: f32,
    }
}
model! {
    pub struct StagePrefs {
        pub backdrop: Backdrop,
        pub dim: f32,
        pub items: Vec<StageItem>,
        pub clean_video: bool,
        #[serde(default)]
        pub subtitles: VideoSubtitles,
    }
}
model! {
    pub enum UiLanguage {
        #[serde(rename = "zh-Hant")]
        ZhHant,
        #[serde(rename = "zh-Hans")]
        ZhHans,
        #[serde(rename = "en")]
        En,
        #[serde(rename = "ja")]
        Ja,
    }
}
model! {
    pub struct UiPrefs {
        pub theme: ThemePrefs,
        pub pitch: PitchPrefs,
        pub lyrics: LyricPrefs,
        pub stage: StagePrefs,
        /// 點歌與插播前先確認並選演唱者。預設直接點，點完的面板可以取消。
        #[serde(default)]
        pub confirm_first: bool,
        /// 介面語言。沒有選過時依裝置的語言。
        #[serde(default)]
        pub language: Option<UiLanguage>,
        /// 只用在這個帳號的 skin。null 是跟著主機；`id` 是 null 時一律用自己的外觀。
        #[serde(default)]
        pub skin: Option<SkinChoice>,
    }
}

impl Default for UiPrefs {
    fn default() -> Self {
        Self {
            theme: ThemePrefs {
                preset: "mono".into(),
                colors: ["#ffffff", "#9ccaff", "#ffc9d6", "#ffd99c", "#ffffff"]
                    .map(String::from)
                    .to_vec(),
                glass_opacity: 0.54,
                glass_blur_px: 34.0,
                radius_px: 14.0,
                font: "noto-sans".into(),
                density: Density::Normal,
                reduce_motion: false,
                motion: Some(Motion::Full),
                song_row: SongRow::Tinted,
            },
            pitch: PitchPrefs {
                style: PitchStyle::Line,
                height: 0.27,
                show_tail: true,
                show_grid: false,
                show_start: false,
                show_judge: true,
                seconds_ahead: 6.0,
                technique_style: TechniqueStyle::Color,
                technique_side: TechniqueSide::Left,
                show_techniques: true,
                show_technique_count: false,
            },
            lyrics: LyricPrefs {
                layout: LyricLayout::Karaoke,
                scale: 1.0,
                ruby: ruby(),
                roman: false,
                translation: Some("zh-Hant".into()),
                outline: 0.0,
                idle_opacity: 0.6,
                chinese_reading: ChineseReading::Zhuyin,
            },
            stage: StagePrefs {
                backdrop: Backdrop::Video,
                dim: 0.35,
                items: vec![],
                clean_video: true,
                subtitles: VideoSubtitles::Keep,
            },
            confirm_first: false,
            language: None,
            skin: None,
        }
    }
}
impl AppSettings {
    /// 要收音的麥克風；關掉麥克風功能時一支都不開。
    pub fn active_mics(&self) -> &[MicConfig] {
        if self.features.microphone { &self.audio.mics } else { &[] }
    }
    /// 交給匯入程式的設定。關閉影片功能時高度是 0，不下載也不保留影片，已經在排隊的工作也一樣。
    pub fn import_plan(&self) -> ImportSettings {
        ImportSettings {
            max_video_height: if self.features.video { self.import.max_video_height } else { 0 },
            ..self.import.clone()
        }
    }
    /// 每個使用情境的預設值。
    pub fn for_scenario(s: Scenario, library_path: String) -> Self {
        let mut new = Self {
            setup_done: false,
            scenario: s,
            scenes: BTreeMap::new(),
            start: Default::default(),
            library_path,
            locale: "zh-Hant".into(),
            features: Features {
                microphone: true,
                phone_mic: true,
                scoring: true,
                video: true,
                phone_remote: false,
                online_rooms: false,
                online_import: true,
                accounts: true,
                guests: false,
                recording: false,
                public_api: false,
                approve_accounts: false,
            },
            audio: AudioSettings {
                engine: AudioEngine::Auto,
                output_device: None,
                mics: vec![],
                exclusive: false,
                buffer_frames: None,
                monitor: MonitorMode::Hardware,
                round_trip_ms: None,
                video_offset_ms: 0.0,
                screen_delay_ms: 0.0,
                cancel_bleed: true,
                master: 0.9,
                feedback_guard: None,
                mic_wiring: None,
            },
            models: ModelSettings {
                tier: ModelTier::Auto,
                languages: languages(),
                overrides: BTreeMap::new(),
                start_vram_mb: None,
                wait_for_vram: true,
                parallel_jobs: 1,
                mirror: None,
                split_backing: true,
                read_titles: true,
                compute_hosts: vec![],
                prefer_hosts: true,
            },
            library_host: None,
            network: NetworkSettings {
                port: 7800,
                lan: false,
                https: HttpsMode::Off,
                https_port: 7843,
                cert_path: None,
                key_path: None,
                public_url: None,
                ice_servers: vec![],
            },
            import: ImportSettings {
                max_video_height: 1080,
                keep_original_audio: true,
                lyric_providers: ["lrclib", "amll", "netease", "qq", "kugou"]
                    .map(String::from)
                    .to_vec(),
                cookies_file: None,
                proxy: None,
                storage_limit_gb: None,
                confirm: ConfirmMode::Always,
                mode: Default::default(),
            },
            party: PartySettings::default(),
            backgrounds: BackgroundSettings::default(),
            skin: SkinChoice::default(),
            difficulty: Difficulty::Normal,
            ui: UiPrefs::default(),
        };
        s.preset(&crate::SceneSettings::default()).put(&mut new);
        new
    }
}

model! {
    pub struct GpuInfo {
        pub name: String,
        pub vram_total_mb: u32,
        pub vram_free_mb: u32,
        pub cuda: bool,
    }
}
model! {
    pub struct HardwareInfo {
        pub os: String,
        pub cpu: String,
        /** 實體核心 */
        pub cores: u32,
        /** 執行緒（邏輯處理器） */
        #[serde(default)]
        pub threads: u32,
        pub ram_mb: u32,
        pub gpus: Vec<GpuInfo>,
        pub disk_free_gb: f32,
        pub recommended_tier: ModelTier,
    }
}
model! {
    /// 處理方式的預設組合。
    pub enum PresetId {
        Fast,
        Balanced,
        Best,
    }
}
model! {
    /// 這台主機不能執行的原因。
    pub union ModelBlock {
        /// 沒有支援 CUDA 的 NVIDIA 顯示卡。
        NoGpu,
        Vram {
            need_mb: u32,
            have_mb: u32,
        },
        Ram {
            need_mb: u32,
            have_mb: u32,
        },
        Threads {
            need: u32,
            have: u32,
        },
        /// 沒有這個作業系統的版本。
        Platform,
    }
}
model! {
    /// 選用時把 `tier`、`overrides`、`split_backing` 存進設定。內容依硬體而不同。
    pub struct ModelPreset {
        pub id: PresetId,
        pub tier: ModelTier,
        pub overrides: BTreeMap<String, String>,
        pub split_backing: bool,
        pub bytes: f64,
        pub vram_mb: u32,
        /// 四分鐘的歌在測試機器上處理的秒數。
        pub seconds: Option<u32>,
        pub blocked: Option<ModelBlock>,
        pub recommended: bool,
    }
}
model! {
    pub struct ModelChoice {
        pub id: String,
        pub name: String,
        pub bytes: f64,
        pub vram_mb: u32,
        pub blocked: Option<ModelBlock>,
    }
}
model! {
    /// 這台主機能選的處理方式，以及目前設定的需求。
    pub struct ModelOptions {
        pub presets: Vec<ModelPreset>,
        /// 目前的設定和哪一個預設相同；自訂時是 null。
        pub current: Option<PresetId>,
        /// 工作代號 → 可以選的模型。只有一個可選的工作不列出。
        pub choices: BTreeMap<String, Vec<ModelChoice>>,
        pub bytes: f64,
        pub vram_mb: u32,
        /// 目前的設定在這台不能執行。
        pub blocked: Option<ModelBlock>,
    }
}
model! {
    pub enum ModelState {
        Missing,
        Downloading,
        Ready,
        Failed,
    }
}
model! {
    pub struct ModelInfo {
        pub id: String,
        pub name: String,
        /// 工作代號，例如 "separation"、"asr.zh"、"align"、"f0"、"notes"。
        pub tasks: Vec<String>,
        pub tier: ModelTier,
        pub bytes: f64,
        pub vram_mb: u32,
        pub license: String,
        pub commercial_use: bool,
        pub homepage: String,
        pub state: ModelState,
        pub progress: f32,
        /// 失敗的原因。下載中出現 `file_held` 表示防毒軟體可能正在檢查剛下載的檔案，會自動繼續。
        #[serde(default)]
        pub error: Option<crate::ErrorCode>,
    }
}
model! {
    /// 估算下載內容用的選擇。沒給的欄位用目前的設定。
    #[derive(Default)]
    pub struct PlanRequest {
        #[serde(default)]
        pub tier: Option<ModelTier>,
        #[serde(default)]
        pub languages: Option<Vec<Lang>>,
        #[serde(default)]
        pub overrides: Option<BTreeMap<String, String>>,
        #[serde(default)]
        pub split_backing: Option<bool>,
        #[serde(default)]
        pub read_titles: Option<bool>,
    }
}
model! {
    pub enum PlanKind {
        Model,
        /// 獨立執行的程式，例如 yt-dlp、FFmpeg。
        Tool,
        /// 執行模型的 Python 環境。
        Runtime,
    }
}
model! {
    /// 下載清單的一列。同一個模型只出現一次。
    pub struct PlanItem {
        /// 模型 id、工具 id，或 "python-env"。
        pub id: String,
        pub kind: PlanKind,
        pub name: String,
        /// 在這份清單裡負責的工作，例如 "separation"、"asr.zh"。
        pub tasks: Vec<String>,
        /// 只有這些語言需要；空白表示每首歌都用得到。
        pub languages: Vec<Lang>,
        pub bytes: f64,
        /// 大小是估計值。
        pub approximate: bool,
        pub license: String,
        pub commercial_use: bool,
        pub homepage: String,
        pub state: ModelState,
        pub progress: f32,
        /// 失敗的原因。下載中出現 `file_held` 表示防毒軟體可能正在檢查剛下載的檔案，會自動繼續。
        #[serde(default)]
        pub error: Option<crate::ErrorCode>,
    }
}
model! {
    /// 某個等級與語言組合需要的全部檔案，包含已經安裝的。
    pub struct DownloadPlan {
        /// 不會是 auto。
        pub tier: ModelTier,
        pub languages: Vec<Lang>,
        pub items: Vec<PlanItem>,
        pub free_bytes: f64,
        /// 已下載、但這個組合用不到的模型 id。
        pub unused: Vec<String>,
        /// 各工作在這個等級的預設模型，不受個別指定影響。
        pub defaults: BTreeMap<String, String>,
    }
}
model! {
    pub struct AudioDevice {
        pub id: String,
        pub name: String,
        pub input: bool,
        pub channels: u16,
        pub sample_rates: Vec<u32>,
        pub host: String,
        pub is_default: bool,
    }
}
model! {
    pub struct ServerInfo {
        pub name: String,
        /// 房主取的名稱，見 `PartySettings::host_name`。
        #[serde(default)]
        pub host_name: String,
        pub version: String,
        pub setup_done: bool,
        /// 問的人不在同一個網路：以訪客加入或註冊都要房號，註冊還要設 PIN。
        #[serde(default)]
        pub outside: bool,
        pub features: Features,
        /// 可供手機開啟的網址，第一個最適合做成 QR。
        pub urls: Vec<String>,
        pub secure_urls: Vec<String>,
        /// 房主自己的網址（`NetworkSettings::public_url`）。
        #[serde(default)]
        pub own_url: Option<String>,
        /// 開著的邀請連結，外面的朋友也連得到。關閉後就失效。
        #[serde(default)]
        pub link: Option<String>,
        pub native_audio: bool,
        /// 目前的使用情境與打開後先到哪一頁，只告訴擁有者。
        #[serde(default)]
        pub scenario: Option<Scenario>,
        #[serde(default)]
        pub start: Option<crate::StartPage>,
        /// 不需要帳號密碼的 STUN／TURN；完整清單在 WebSocket 的 Welcome。
        #[serde(default)]
        pub ice_servers: Vec<IceServer>,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn old_settings_without_languages_get_the_default() {
        let mut v =
            serde_json::to_value(AppSettings::for_scenario(Scenario::Personal, String::new()))
                .unwrap();
        v["models"].as_object_mut().unwrap().remove("languages");
        let s: AppSettings = serde_json::from_value(v).unwrap();
        assert_eq!(s.models.languages, [Lang::Zh, Lang::Ja, Lang::Ko, Lang::En]);
    }
    #[test]
    fn old_pitch_settings_show_techniques_in_colour() {
        let mut v = serde_json::to_value(UiPrefs::default()).unwrap();
        for k in ["technique_style", "technique_side", "show_techniques", "show_technique_count"] {
            v["pitch"].as_object_mut().unwrap().remove(k).unwrap();
        }
        let p = serde_json::from_value::<UiPrefs>(v).unwrap().pitch;
        assert!(
            p.technique_style == TechniqueStyle::Color
                && p.technique_side == TechniqueSide::Left
                && p.show_techniques
                && !p.show_technique_count
        );
    }
    #[test]
    fn old_party_settings_allow_every_reaction_and_length() {
        let mut v = serde_json::to_value(PartySettings {
            reactions: ReactionLevel::Off,
            max_song_minutes: 5,
            keep_requests: true,
            ..Default::default()
        })
        .unwrap();
        assert_eq!(v["reactions"], "off");
        for k in ["reactions", "max_song_minutes", "keep_requests", "max_queue", "max_list_songs"] {
            v.as_object_mut().unwrap().remove(k);
        }
        let p: PartySettings = serde_json::from_value(v).unwrap();
        assert_eq!(
            (p.reactions, p.max_song_minutes, p.keep_requests, p.max_queue, p.max_list_songs),
            (ReactionLevel::Full, 30, false, Some(20), Some(5))
        );
    }
    #[test]
    fn a_length_that_a_site_rounds_down_still_fits() {
        assert!(!longer_than(600_000, 10) && !longer_than(601_400, 10) && longer_than(603_000, 10));
    }
}
