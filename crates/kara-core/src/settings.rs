use crate::{ApiError, Difficulty, Lang, Profile, Role, SkinChoice, VoiceFx};
use std::collections::BTreeMap;

model! {
    /// Usage scenario. See `scene.rs` for which settings it decides; each can still be changed
    /// individually afterwards.
    #[derive(Default, PartialOrd, Ord)]
    pub enum Scenario {
        /// Connected to a TV and speakers, entered directly at boot, replacing a commercial karaoke
        /// machine.
        Console,
        /// Singing alone at the computer.
        #[default]
        Personal,
        /// Many people take turns, and the next song starts automatically.
        Party,
        /// Everyone is at their own home and sings together through an invitation link.
        Friends,
        /// A headless host or NAS that only provides the service.
        Server,
    }
}
model! {
    pub struct Features {
        pub microphone: bool,
        /// Phones can be used as microphones. Also disabled when `microphone` is off.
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
        /// New self-registered accounts need the owner's approval, and have only guest permissions
        /// until then.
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
    /// How the microphones are connected. The UI sets monitoring, bleed removal and other settings
    /// from this in one go, and they can still be adjusted individually afterwards. "Playback only,
    /// no scoring" is not here; it is expressed by microphone and scoring in `Features`.
    pub enum MicWiring {
        /// Connected to this host, with the voice played by KeyUp.
        Direct,
        /// Connected to an amplifier or mixer, with a separate signal from each microphone into
        /// this host.
        Channels,
        /// Connected to an amplifier, with all voices (possibly with music and echo) mixed into one
        /// signal into this host.
        Mixed,
        /// No signal comes in from the amplifier; the sound in the room is picked up by a phone or
        /// this host's microphone, only for scoring.
        Room,
    }
}
impl AudioSettings {
    /// Monitoring mode. A microphone picking up the room would only howl if played through the
    /// speakers, so it is never played whatever the setting.
    pub fn monitoring(&self) -> MonitorMode {
        if self.mic_wiring == Some(MicWiring::Room) { MonitorMode::Off } else { self.monitor }
    }
}
impl MicWiring {
    /// One microphone hears everyone, so it cannot tell who is singing.
    pub fn shared(self) -> bool {
        matches!(self, Self::Mixed | Self::Room)
    }
}
model! {
    pub struct MicConfig {
        pub id: String,
        pub device_id: String,
        /// Channel of a multichannel interface, starting from 0.
        pub channel: u16,
        pub label: String,
        pub gain_db: f32,
        #[serde(default)]
        pub fx: VoiceFx,
        pub enabled: bool,
        /// Fixed user; null means assigned per song.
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
        /// Round-trip latency after calibration.
        pub round_trip_ms: Option<f32>,
        pub video_offset_ms: f32,
        /// How much later the picture appears than the sound. Video, lyrics and pitch are all
        /// advanced by this much, e.g. with sound through an amplifier and picture on a TV.
        #[serde(default)]
        pub screen_delay_ms: f32,
        pub cancel_bleed: bool,
        pub master: f32,
        /// Howling prevention. null is automatic: on when the microphone is played through
        /// speakers, off with headphones and hardware monitoring.
        #[serde(default)]
        pub feedback_guard: Option<bool>,
        /// How the microphones are connected; null means not chosen yet, equivalent to one
        /// microphone per person.
        #[serde(default)]
        pub mic_wiring: Option<MicWiring>,
    }
}
model! {
    #[derive(Default)]
    pub enum ModelTier {
        /// Decided by the detected hardware.
        #[default]
        Auto,
        /// Best quality, needs about 8 GB or more of available VRAM.
        Max,
        Standard,
        /// Usable on CPU or integrated graphics.
        Light,
        /// Do not process imports on this machine.
        Off,
    }
}
fn on() -> bool {
    true
}
/// Taiwanese Hokkien and Cantonese have fewer users and are enabled only when needed.
fn languages() -> Vec<Lang> {
    vec![Lang::Zh, Lang::Ja, Lang::Ko, Lang::En]
}
model! {
    pub struct ModelSettings {
        pub tier: ModelTier,
        /// The languages that will be sung, at least one. Only the models needed for these
        /// languages are downloaded.
        #[serde(default = "languages")]
        pub languages: Vec<Lang>,
        /// Task code → model id, overriding the default of the tier, e.g. "asr.zh".
        pub overrides: BTreeMap<String, String>,
        /// Start once the available VRAM reaches this value, even if it is below what the model
        /// needs. null decides automatically from the model.
        #[serde(default)]
        pub start_vram_mb: Option<u32>,
        pub wait_for_vram: bool,
        pub parallel_jobs: u8,
        /// Hugging Face mirror URL.
        pub mirror: Option<String>,
        /// Separate lead and backing vocals. When off, this model is neither downloaded nor used,
        /// and the full vocals are used to recognize lyrics and melody.
        #[serde(default = "on")]
        pub split_backing: bool,
        /// Use a small language model to read the title and artist from the video title. When off,
        /// it is neither downloaded nor used, and only rules apply.
        #[serde(default = "on")]
        pub read_titles: bool,
        /// Imports that need models are handed to these hosts, and the songs are fetched back to
        /// this machine when done. Whichever host is free gets the job; at most 8.
        #[serde(default)]
        pub compute_hosts: Vec<ComputeHost>,
        /// Prefer them even when this machine can handle it.
        #[serde(default = "on")]
        pub prefer_hosts: bool,
    }
}
model! {
    /// Another host that runs the models (e.g. a computer at home with a graphics card). Singing,
    /// the queue and the phone remote stay on this machine.
    pub struct ComputeHost {
        /// That server's own identifier, used to recognize the same machine under different URLs.
        /// Empty for older pairings.
        #[serde(default)]
        pub id: String,
        pub url: String,
        pub name: String,
        /// Credential after pairing; always returned as an empty string when settings are read.
        #[serde(default)]
        pub token: String,
    }
}
model! {
    /// When songs in the song library are downloaded to this machine.
    #[derive(Default)]
    pub enum LibraryDownload {
        /** Download all songs automatically. */
        #[default]
        All,
        /** Download when requested. */
        OnDemand,
    }
}
model! {
    /// The host that stores the songs. New songs imported on this machine are sent there, and its
    /// songs appear in this machine's library.
    pub struct LibraryHost {
        pub url: String,
        pub name: String,
        #[serde(default)]
        pub download: LibraryDownload,
        /// When downloading on request, the maximum number of GB downloaded songs may take; beyond
        /// it, the songs not sung for the longest are removed first. null is unlimited.
        #[serde(default)]
        pub keep_gb: Option<f32>,
        /// Only songs added to this machine after this time are sent to the song library; 0 means
        /// all.
        #[serde(default)]
        pub since: crate::UnixMs,
        /// Credential after pairing; always returned as an empty string when settings are read.
        #[serde(default)]
        pub token: String,
    }
}
model! {
    pub enum HttpsMode {
        Off,
        /// Reissued on every start for the current addresses.
        SelfSigned,
        /// Created when first turned on, then kept.
        Fixed,
        Custom,
        Tailscale,
    }
}
model! {
    /// Same format as the browser's RTCIceServer.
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
        /** STUN/TURN used to connect online rooms. */
        #[serde(default)]
        pub ice_servers: Vec<IceServer>,
    }
}
model! {
    /// When to ask the person importing to check a song before it joins the library. Processing
    /// does not stop for this.
    #[derive(Default)]
    pub enum ConfirmMode {
        #[default]
        Always,
        /// Only when there is a doubt.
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
        /// How new songs are processed. `Simple` is for hosts that cannot run the models: no
        /// separation, no lyrics checking, and no pitch or scoring.
        #[serde(default)]
        pub mode: crate::ImportMode,
    }
}
model! {
    /// Who may do something under the party rules. The owner, the host's screen and the room host
    /// of an online room always can; people can always adjust songs they requested or are singing.
    pub enum PartyLevel {
        Owner,
        Members,
        Everyone,
    }
}
/// Older versions used `guests_can_*` booleans: true is everyone, false is members.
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
    /// The initial singer settings for new users and guests.
    #[serde(default)]
    pub struct SingerDefaults {
        /** Guide vocal volume 0-1.5. */
        pub guide_level: f32,
        /** Vocal fill-in. */
        pub fill_in: bool,
    }
}
model! {
    /// Which songs the guide volume and fill-in adjusted on the stage apply to afterwards.
    #[derive(Default)]
    pub enum StageTuning {
        /// Only the same person's songs; others use their own settings.
        #[default]
        Person,
        /// Everyone's songs, ignoring personal settings.
        Stage,
    }
}
model! {
    /// Whether others can send emoji from their phones to the stage during a performance.
    #[derive(Default)]
    pub enum ReactionLevel {
        /// Cannot send.
        Off,
        /// Only emoji floating across the screen.
        Float,
        /// Adds an effect when many people send the same emoji.
        #[default]
        Full,
    }
}
model! {
    #[serde(default)]
    pub struct PartySettings {
        pub fair_queue: bool,
        /// Skip, seek, restart and loop other people's songs.
        #[serde(alias = "guests_can_skip", deserialize_with = "level")]
        pub can_skip: PartyLevel,
        /// One-time requests: add a song from the internet or a phone, deleted after it is sung.
        #[serde(deserialize_with = "level")]
        pub can_once: PartyLevel,
        /// Import into the library, and keep one-time songs. Those who can import can also make
        /// one-time requests.
        #[serde(alias = "guests_can_import", deserialize_with = "level")]
        pub can_import: PartyLevel,
        /// Play next and play now.
        #[serde(alias = "guests_can_insert", deserialize_with = "level")]
        pub can_insert: PartyLevel,
        /// Drag to reorder and shuffle.
        #[serde(alias = "guests_can_reorder", deserialize_with = "level")]
        pub can_reorder: PartyLevel,
        /// Adjust other people's songs: pause, key change, speed, volume, vocal fill-in, and the
        /// singer and Key of queued songs.
        #[serde(alias = "guests_can_control", deserialize_with = "level")]
        pub can_control: PartyLevel,
        /// My turn: take over a song someone else is singing.
        pub can_sing: PartyLevel,
        /// Clear the queue and remove songs requested by others.
        pub can_clear: PartyLevel,
        /// Pause requests. These are also the people who can still request while paused, except
        /// guests.
        pub can_lock: PartyLevel,
        /// Seconds of countdown after loading before starting, 0-15. 0 means no countdown; wait for
        /// someone to press start.
        pub start_countdown_s: u32,
        /// Host name shown when joining, next to the QR code and in the room, at most 40
        /// characters.
        pub host_name: String,
        pub singer_defaults: SingerDefaults,
        pub stage_tuning: StageTuning,
        /// The same song can appear more than once in the queue.
        pub allow_duplicates: bool,
        pub max_per_person: Option<u32>,
        /// Maximum number of songs in the queue, 1-200; null is unlimited. The owner is not
        /// limited.
        pub max_queue: Option<u32>,
        /// Maximum number of songs when pasting or adding a whole playlist at once, 1-50; null is
        /// unlimited. The owner is not limited.
        pub max_list_songs: Option<u32>,
        /// Maximum length for requesting and adding new songs, 5-30 minutes. The owner is not
        /// limited.
        pub max_song_minutes: u32,
        /// One-time songs stay in the library after being sung, and their scores are recorded.
        pub keep_requests: bool,
        pub autoplay: bool,
        pub show_result_ms: u32,
        /// Phone reactions. Singers can turn them off for their own song with
        /// `QueueItem.reactions`.
        pub reactions: ReactionLevel,
    }
}
/// Whether the song is longer than `minutes` minutes. Websites give lengths only to the second, and
/// decoding adds a little, so two seconds of slack are allowed.
pub fn longer_than(ms: u32, minutes: u32) -> bool {
    ms > minutes.saturating_mul(60_000).saturating_add(2000)
}
impl PartySettings {
    /// This person's length limit (minutes) for requesting and adding new songs.
    pub fn song_limit(&self, who: Option<&Profile>) -> Option<u32> {
        (!who.is_some_and(|p| p.role == Role::Owner)).then_some(self.max_song_minutes)
    }
    /// How many songs this person can add at once.
    pub fn list_limit(&self, who: Option<&Profile>) -> Option<u32> {
        self.max_list_songs.filter(|_| !who.is_some_and(|p| p.role == Role::Owner))
    }
    /// Whether this person can request a song this long.
    pub fn check_length(&self, who: Option<&Profile>, ms: u32) -> Result<(), ApiError> {
        match self.song_limit(who) {
            Some(n) if longer_than(ms, n) => Err(ApiError::song_too_long(n)),
            _ => Ok(()),
        }
    }
}
model! {
    /// When to use the rotating background.
    #[derive(Default)]
    pub enum BackgroundWhen {
        /// Neither video nor cover.
        #[default]
        NoArtwork,
        /// No video, even if there is a cover.
        NoVideo,
    }
}
model! {
    /// When a song has no picture, the stage rotates through the images and videos prepared by the
    /// owner.
    #[serde(default)]
    pub struct BackgroundSettings {
        pub enabled: bool,
        pub when: BackgroundWhen,
        /// Seconds each image is shown, 5-120. A video is switched only after it finishes.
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
        /// File name at upload, for display only.
        pub name: String,
        /// URL of the file, supports Range. The content never changes.
        pub url: String,
        pub width: u32,
        pub height: u32,
        /// Length of the video. null for images, or when the file does not state its length.
        pub duration_ms: Option<f64>,
        pub bytes: f64,
    }
}
model! {
    /// Settings and the list are together because the stage may not have permission to read all
    /// settings.
    pub struct Backgrounds {
        pub settings: BackgroundSettings,
        /// In playback order.
        pub items: Vec<BackgroundItem>,
    }
}
model! {
    pub struct AppSettings {
        pub setup_done: bool,
        pub scenario: Scenario,
        /// The settings of the other scenarios from when they were last left.
        #[serde(default)]
        pub scenes: BTreeMap<Scenario, crate::SceneSettings>,
        #[serde(default)]
        pub start: crate::StartPage,
        pub library_path: String,
        pub locale: String,
        pub features: Features,
        pub audio: AudioSettings,
        pub models: ModelSettings,
        /// When set, songs are stored on this host.
        #[serde(default)]
        pub library_host: Option<LibraryHost>,
        pub network: NetworkSettings,
        pub import: ImportSettings,
        pub party: PartySettings,
        #[serde(default)]
        pub backgrounds: BackgroundSettings,
        /// Which skin the stage of this host uses.
        #[serde(default)]
        pub skin: SkinChoice,
        pub difficulty: Difficulty,
        /// UI defaults for new users and guests.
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

// ---- UI customization. Follows the user account ----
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
/// When nothing has been chosen, readings are shown only for Japanese.
fn ruby() -> Vec<Lang> {
    vec![Lang::Ja]
}
/// Older versions chose one of three: off, Japanese only, or all languages.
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
    /// How to handle videos with their own subtitles: do nothing, darken the bottom edge, or move
    /// the lyrics up.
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
        /// Built-in theme id, or "custom".
        pub preset: String,
        /// Colors of the parts [A, B, C, D, unison].
        pub colors: Vec<String>,
        pub glass_opacity: f32,
        pub glass_blur_px: f32,
        pub radius_px: f32,
        pub font: String,
        pub density: Density,
        pub reduce_motion: bool,
        /// UI motion effects. null is old data: equals `off` when `reduce_motion` is true,
        /// otherwise `full`.
        #[serde(default)]
        pub motion: Option<Motion>,
        /// The song row of the song list on computer and TV.
        #[serde(default)]
        pub song_row: SongRow,
    }
}
model! {
    /// `Tinted`: difficulty as a tinted cover. `Block`: solid color block. `Number`: enlarged
    /// number. `Cover`: cover on the left, difficulty on the right.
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
    /// `Full`: everything. `Calm`: only the fades between screens. `Off`: no animation.
    #[derive(Default)]
    pub enum Motion {
        #[default]
        Full,
        Calm,
        Off,
    }
}
model! {
    /// How technique symbols are drawn. `Line`: lines in the singer's color. `Color`: one color per
    /// technique. `Badge`: round color block.
    #[derive(Default)]
    pub enum TechniqueStyle {
        Line,
        #[default]
        Color,
        Badge,
    }
}
model! {
    /// Which side of the stage the technique counts are on.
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
        /** Draw a vertical line at the playback position; start singing when a note reaches it. */
        #[serde(default)]
        pub show_start: bool,
        pub show_judge: bool,
        pub seconds_ahead: f32,
        #[serde(default)]
        pub technique_style: TechniqueStyle,
        #[serde(default)]
        pub technique_side: TechniqueSide,
        /// When a technique is detected, draw its symbol above that note.
        #[serde(default = "on")]
        pub show_techniques: bool,
        /// Show how many times each technique has been used while singing.
        #[serde(default)]
        pub show_technique_count: bool,
    }
}
model! {
    pub struct LyricPrefs {
        pub layout: LyricLayout,
        pub scale: f32,
        /** Languages for which readings are shown. */
        #[serde(default = "ruby", deserialize_with = "ruby_langs")]
        pub ruby: Vec<Lang>,
        pub roman: bool,
        pub translation: Option<String>,
        pub outline: f32,
        pub idle_opacity: f32,
        /// How Chinese readings are written: Zhuyin or Hanyu Pinyin. Charts store pinyin, converted
        /// by the web app.
        #[serde(default)]
        pub chinese_reading: ChineseReading,
    }
}
model! {
    /// Positions of stage elements, as fractions 0-1 of the screen. Elements not listed use their
    /// default positions.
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
        /// Confirm and choose the singer before requesting a song or playing it next. By default a
        /// tap requests it directly, and the panel shown afterwards can cancel it.
        #[serde(default)]
        pub confirm_first: bool,
        /// UI language. When none has been chosen, follows the device language.
        #[serde(default)]
        pub language: Option<UiLanguage>,
        /// The skin used only for this account. null follows the host; when `id` is null, one's own
        /// appearance is always used.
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
    /// The microphones to capture; none are opened when the microphone feature is off.
    pub fn active_mics(&self) -> &[MicConfig] {
        if self.features.microphone { &self.audio.mics } else { &[] }
    }
    /// The settings handed to the import program. With the video feature off the height is 0, so
    /// video is neither downloaded nor kept, including for jobs already queued.
    pub fn import_plan(&self) -> ImportSettings {
        ImportSettings {
            max_video_height: if self.features.video { self.import.max_video_height } else { 0 },
            ..self.import.clone()
        }
    }
    /// Default values for each usage scenario.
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
        /** An NVIDIA card with CUDA. */
        pub cuda: bool,
        /** The GPU of a Mac with Apple silicon. Its memory is a share of the RAM. */
        #[serde(default)]
        pub mps: bool,
    }
}
model! {
    pub struct HardwareInfo {
        pub os: String,
        pub cpu: String,
        /** Physical cores. */
        pub cores: u32,
        /** Threads (logical processors). */
        #[serde(default)]
        pub threads: u32,
        pub ram_mb: u32,
        pub gpus: Vec<GpuInfo>,
        pub disk_free_gb: f32,
        pub recommended_tier: ModelTier,
    }
}
model! {
    /// Preset combinations of processing options.
    pub enum PresetId {
        Fast,
        Balanced,
        Best,
    }
}
model! {
    /// Why this host cannot run it.
    pub union ModelBlock {
        /// Neither an NVIDIA graphics card with CUDA support nor a Mac with Apple silicon.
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
        /// There is no version for this operating system.
        Platform,
    }
}
model! {
    /// When selected, saves `tier`, `overrides` and `split_backing` into the settings. The content
    /// differs with the hardware.
    pub struct ModelPreset {
        pub id: PresetId,
        pub tier: ModelTier,
        pub overrides: BTreeMap<String, String>,
        pub split_backing: bool,
        pub bytes: f64,
        pub vram_mb: u32,
        /// Seconds to process a four-minute song on the test machine.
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
    /// The processing options this host can choose, and the requirements of the current settings.
    pub struct ModelOptions {
        pub presets: Vec<ModelPreset>,
        /// Which preset the current settings match; null when customized.
        pub current: Option<PresetId>,
        /// Task code → models that can be chosen. Tasks with only one option are not listed.
        pub choices: BTreeMap<String, Vec<ModelChoice>>,
        pub bytes: f64,
        pub vram_mb: u32,
        /// The current settings cannot run on this machine.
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
        /// Task codes, e.g. "separation", "asr.zh", "align", "f0", "notes".
        pub tasks: Vec<String>,
        pub tier: ModelTier,
        pub bytes: f64,
        pub vram_mb: u32,
        pub license: String,
        pub commercial_use: bool,
        pub homepage: String,
        pub state: ModelState,
        pub progress: f32,
        /// Why it failed. `file_held` during a download means antivirus software may be checking
        /// the file just downloaded; it continues automatically.
        #[serde(default)]
        pub error: Option<crate::ErrorCode>,
    }
}
model! {
    /// The selection used to estimate the downloads. Fields not given use the current settings.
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
        /// Standalone programs, such as yt-dlp and FFmpeg.
        Tool,
        /// The Python environment that runs the models.
        Runtime,
    }
}
model! {
    /// One row of the download list. The same model appears only once.
    pub struct PlanItem {
        /// A model id, a tool id, or "python-env".
        pub id: String,
        pub kind: PlanKind,
        pub name: String,
        /// The tasks it handles in this list, e.g. "separation", "asr.zh".
        pub tasks: Vec<String>,
        /// Needed only for these languages; empty means every song uses it.
        pub languages: Vec<Lang>,
        pub bytes: f64,
        /// The size is an estimate.
        pub approximate: bool,
        pub license: String,
        pub commercial_use: bool,
        pub homepage: String,
        pub state: ModelState,
        pub progress: f32,
        /// Why it failed. `file_held` during a download means antivirus software may be checking
        /// the file just downloaded; it continues automatically.
        #[serde(default)]
        pub error: Option<crate::ErrorCode>,
    }
}
model! {
    /// All the files needed for a tier and language combination, including those already installed.
    pub struct DownloadPlan {
        /// Never auto.
        pub tier: ModelTier,
        pub languages: Vec<Lang>,
        pub items: Vec<PlanItem>,
        pub free_bytes: f64,
        /// Ids of models that are downloaded but not used by this combination.
        pub unused: Vec<String>,
        /// The default model of each task at this tier, unaffected by individual overrides.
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
        /// The name chosen by the owner, see `PartySettings::host_name`.
        #[serde(default)]
        pub host_name: String,
        pub version: String,
        pub setup_done: bool,
        /// The person asking is not on the same network: joining as a guest or registering requires
        /// the room code, and registering also requires setting a PIN.
        #[serde(default)]
        pub outside: bool,
        pub features: Features,
        /// URLs that phones can open; the first one is the best to make into a QR code.
        pub urls: Vec<String>,
        pub secure_urls: Vec<String>,
        /// The owner's own URL (`NetworkSettings::public_url`).
        #[serde(default)]
        pub own_url: Option<String>,
        /// The open invitation link, which friends outside can also reach. It stops working once
        /// closed.
        #[serde(default)]
        pub link: Option<String>,
        pub native_audio: bool,
        /// The current usage scenario and which page to go to first after opening, told only to the
        /// owner.
        #[serde(default)]
        pub scenario: Option<Scenario>,
        #[serde(default)]
        pub start: Option<crate::StartPage>,
        /// STUN/TURN servers that need no username or password; the full list is in the WebSocket
        /// Welcome.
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
