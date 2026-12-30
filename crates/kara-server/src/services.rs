//! The boundary between the server and other modules. The real implementations are in `adapters`,
//! those for demo and tests in `demo`.
use crate::model_folder::{FolderCheck, FolderInfo};
use async_trait::async_trait;
use kara_core::*;
use kara_pipeline::archive::Redone;
use std::{path::PathBuf, sync::Arc};
use tokio::sync::broadcast;
use tokio_util::sync::CancellationToken;

pub type SvcResult<T> = Result<T, ApiError>;

#[derive(Debug, Clone)]
pub enum LyricChoice {
    Candidate { origin: LyricOrigin, external_id: String },
    Text(String),
}
/// The job has not finished (queued, downloading models and waiting for the GPU all count).
pub fn active(j: &ImportJob) -> bool {
    !matches!(j.state, JobState::Done | JobState::Failed | JobState::Cancelled)
}
/// How to retry. A value in `mode` switches to that mode, also for finished jobs; `local` means not
/// handing it to a compute host.
#[derive(Debug, Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RetryAs {
    pub mode: Option<ImportMode>,
    pub local: bool,
    /** The length limit of the person retrying, filled in by the server */
    #[serde(skip)]
    pub max_minutes: Option<u32>,
}
/// Song information added by the user.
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
    /// The song package changed (added or updated); the server rereads song.json.
    SongChanged(Id),
    /// Sync created or updated a playlist on this machine.
    PlaylistChanged(Id),
}

#[async_trait]
pub trait ImportService: Send + Sync {
    /// The server handles `req.enqueue_room` itself, so it is always None when passed in; uploads
    /// are already converted to File paths.
    async fn submit(&self, req: ImportRequest, by: Option<Id>) -> SvcResult<ImportJob>;
    async fn jobs(&self) -> Vec<ImportJob>;
    async fn cancel(&self, id: &str) -> SvcResult<()>;
    async fn retry(&self, id: &str, how: RetryAs) -> SvcResult<ImportJob>;
    /// Search for lyrics again after adding song information; None keeps things as they are.
    async fn set_info(&self, id: &str, info: Option<SongInfo>) -> SvcResult<ImportJob>;
    /// The importer has reviewed it. A missing field means keep what is on screen; only the
    /// affected steps are redone. `id` is the job.
    async fn confirm(&self, _id: &str, _c: ConfirmRequest) -> SvcResult<ImportJob> {
        no("import confirmation")
    }
    /// A song reviewed and processed elsewhere: just record the title and artist. Returning None
    /// means the server writes them itself.
    async fn accept_song(&self, _song: &str, _title: &str, _artist: &str) -> Option<SvcResult<()>> {
        None
    }
    /// Manual lyrics search that only returns results. `id` is a job or a song.
    async fn search_lyrics(&self, _id: &str, _s: LyricSearch) -> SvcResult<LyricSearchResult> {
        no("lyrics search")
    }
    /// The current title, artist and lyrics of a song in the library.
    async fn review_song(&self, _song: &str) -> SvcResult<SongFix> {
        no("song correction")
    }
    /// Fix a song in the library. The old lyrics stay until the new ones are done; if someone is
    /// singing it, swap them in after the song.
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
    /// Tell the importer which songs are being sung.
    fn watch_songs(&self, _on_air: Arc<dyn Fn(&str) -> bool + Send + Sync>) {}
    /// Reject this unreviewed song: stop the job and delete it. Same as `cancel` when the song is
    /// already in the library or someone else also imported it.
    async fn discard(&self, id: &str) -> SvcResult<()> {
        self.cancel(id).await
    }
    /// What a job currently needs reviewed; jobs processed for another computer have it too.
    async fn review(&self, id: &str) -> Option<SongReview> {
        self.jobs().await.into_iter().find(|j| j.id == id)?.review
    }
    /// Process for another computer: its user reviews the result, and this computer does not ask.
    async fn submit_for_client(&self, req: ImportRequest) -> SvcResult<ImportJob> {
        self.submit(req, None).await
    }
    /// Answer a job's `needs_models`. `all` applies it to other jobs that can be handled the same
    /// way; only the items this job lists are downloaded.
    async fn answer_models(&self, id: &str, answer: ModelAnswer, all: bool)
    -> SvcResult<ImportJob>;
    async fn reprocess(
        &self,
        song_id: &str,
        stages: Vec<Stage>,
        by: Option<Id>,
    ) -> SvcResult<ImportJob>;
    async fn lyric_candidates(&self, song_id: &str) -> SvcResult<Vec<LyricCandidate>>;
    /// Returns conflict without creating a job when `expected` differs from the current lyrics
    /// version.
    async fn apply_lyrics(
        &self,
        song_id: &str,
        choice: LyricChoice,
        by: Option<Id>,
        expected: Option<&str>,
    ) -> SvcResult<ImportJob>;
    fn subscribe(&self) -> broadcast::Receiver<ImportEvent>;
    fn settings_changed(&self, _s: &AppSettings) {}
    /// Edit song.json. The importer may be writing the same file, so it handles edits in order;
    /// returning None means the server writes it itself.
    async fn update_song(&self, _id: &str, _edit: SongEdit) -> Option<SvcResult<()>> {
        None
    }
    /// Save an edited chart, update song.json and return the new version; None means the same as
    /// above. Returns conflict when `expected` differs from the current version.
    async fn save_chart(
        &self,
        _chart: &Chart,
        _expected: Option<&str>,
    ) -> Option<SvcResult<String>> {
        None
    }
    /// Decide one lyrics conflict and return all conflicts.
    async fn resolve_conflict(
        &self,
        _song: &str,
        _conflict: &str,
        _use_heard: bool,
        _expected: Option<&str>,
    ) -> Option<SvcResult<(Vec<LyricConflict>, String)>> {
        None
    }
    /// Turn a one-off request into a kept song; None means the same as above.
    async fn keep_song(&self, _id: &str) -> Option<SvcResult<()>> {
        None
    }
    /// Stop related jobs and delete the song package; returning None means the server deletes it
    /// itself.
    async fn delete_song(&self, _id: &str) -> Option<SvcResult<()>> {
        None
    }
    /// Reread the library folder after the user has added or changed files in it by hand.
    async fn rescan(&self) -> SvcResult<()> {
        Ok(())
    }
    /// Called by the server every hour to clear caches that can be downloaded again.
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
    /// Expand the video and playlist links in the text.
    async fn resolve(&self, text: &str) -> SvcResult<Resolved>;
    /// Songs, albums and playlists on a connected music server.
    async fn search_server(&self, _: &str, _: &str, _: usize) -> SvcResult<Vec<SearchHit>> {
        no("music servers")
    }
    /// A picture from a connected music server, as it is there: server and picture id.
    async fn cover(&self, _: &str, _: &str) -> SvcResult<Vec<u8>> {
        no("music servers")
    }
    /// Downloads the song behind a `library://` address, or finds it in the cache.
    async fn pull(&self, _: &str) -> SvcResult<Pulled> {
        no("music servers")
    }
}
/// A song from a music server, for handing it to a compute host.
#[derive(Debug, Clone)]
pub struct Pulled {
    pub file: PathBuf,
    pub title: String,
    pub artist: String,
    pub thumbnail: Option<String>,
    pub source: SourceRef,
}
/// The result of expanding links.
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct Resolved {
    pub hits: Vec<SearchHit>,
    /// The result for each link; see `kara_media::sources::LinkReport` for the fields.
    pub links: Vec<kara_media::sources::LinkReport>,
    pub unavailable: usize,
    pub truncated: bool,
}

pub type ByteStream = futures_util::stream::BoxStream<'static, std::io::Result<Vec<u8>>>;
/// A prepared `.kara`: its length is known and it can be read from any position.
#[derive(Clone)]
pub struct Download {
    pub name: String,
    pub bytes: u64,
    /// Songs not put into the file, and why.
    pub skipped: Vec<(Id, ApiError)>,
    /// The arguments are the start and end (exclusive).
    pub open: Arc<dyn Fn(u64, u64) -> ByteStream + Send + Sync>,
}
#[derive(Debug, Default)]
pub struct Unpacked {
    pub songs: Vec<Id>,
    pub failed: Vec<(u32, ApiError)>,
}
/// `.kara` song files.
#[async_trait]
pub trait Archives: Send + Sync {
    async fn export(&self, opts: ExportOptions, playlist: Option<String>) -> SvcResult<Download>;
    async fn inspect(&self, path: PathBuf, upload_id: Id) -> SvcResult<ArchiveInfo>;
    /// An empty `indexes` means all.
    async fn import(
        &self,
        path: PathBuf,
        indexes: Vec<u32>,
        dup: OnDuplicate,
        by: Option<Id>,
    ) -> SvcResult<Unpacked>;
    /// The lyrics that go along when another computer processes the song again; `None` lets it
    /// search.
    async fn lyrics_to_send(&self, _song: &str) -> SvcResult<Option<String>> {
        Ok(None)
    }
    /// Puts a song that another computer has processed again in the place of the old one.
    async fn import_redone(&self, _path: PathBuf, _how: Redone) -> SvcResult<Id> {
        no("import")
    }
}

#[async_trait]
pub trait ModelService: Send + Sync {
    async fn hardware(&self) -> SvcResult<HardwareInfo>;
    async fn list(&self) -> SvcResult<Vec<ModelInfo>>;
    /// Returns immediately and downloads in the background; get progress from `list`.
    async fn download(&self, id: &str) -> SvcResult<ModelInfo>;
    async fn remove(&self, id: &str) -> SvcResult<()>;
    /// Stop downloading; what has been downloaded is kept and resumed next time.
    async fn cancel_download(&self, id: &str) -> SvcResult<()>;
    /// Which models each tier uses.
    async fn tiers(&self) -> SvcResult<Vec<TierInfo>>;
    /// The processing options available on this computer.
    async fn options(&self) -> SvcResult<ModelOptions>;
    /// Whether these settings can run on this computer. The error is `InvalidInput`.
    async fn check(&self, s: &ModelSettings) -> SvcResult<()>;
    /// All the files a tier and language need, shown to the user before downloading.
    async fn plan(&self, req: PlanRequest) -> SvcResult<DownloadPlan>;
    /// Returns immediately and downloads in the background. The ids come from `plan`, and only the
    /// listed items are downloaded; get progress from `plan`.
    async fn install(&self, ids: Vec<String>) -> SvcResult<()>;
    /// Delete and reinstall the Python environment. Returns immediately; get progress from
    /// `python-env` in `plan`. `Conflict` while songs are being processed or something is
    /// installing.
    async fn repair_python(&self) -> SvcResult<()>;
    /// Where the models and the Python environment are.
    async fn folder(&self) -> SvcResult<FolderInfo> {
        no("moving models")
    }
    /// What [`Self::move_folder`] would do. `None` is the standard folder.
    async fn check_folder(&self, _to: Option<String>) -> SvcResult<FolderCheck> {
        no("moving models")
    }
    /// Returns immediately and moves in the background; get progress from `folder`. `Conflict`
    /// while something is being downloaded.
    async fn move_folder(&self, _to: Option<String>) -> SvcResult<()> {
        no("moving models")
    }
    async fn cancel_move(&self) {}
    /// Standalone tools. With `check`, look online for new versions.
    async fn tools(&self, check: bool) -> SvcResult<Vec<ToolInfo>>;
    /// The tool list is stored in a single file; other places needing a tool get it from here and
    /// must not open another copy.
    fn tool_box(&self) -> Option<kara_media::Tools> {
        None
    }
    /// Returns immediately; get progress from `tools`.
    async fn update_tool(&self, id: &str) -> SvcResult<()>;
    /// Switch back to the previous version.
    async fn rollback_tool(&self, id: &str) -> SvcResult<()>;
    /// Convert any video to a silent MP4 that every browser can play, which may take several
    /// minutes. `ToolsMissing` without FFmpeg; it is not downloaded automatically.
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
    /** Not counted twice */
    pub bytes: f64,
    /** The largest single model */
    pub vram_mb: u32,
}
#[derive(Debug, Clone, serde::Serialize)]
pub struct ToolInfo {
    pub id: String,
    /// ready、outdated、missing、broken
    pub state: String,
    pub version: Option<String>,
    /// managed (downloaded and updated by this program), system, custom
    pub origin: Option<String>,
    pub path: Option<String>,
    /// The previous version that can be switched back to.
    pub previous: Option<String>,
    /// The new version found; null if not checked or already up to date.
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

/// All the data needed to load a song.
#[derive(Debug, Clone)]
pub struct StageLoad {
    pub item_id: Id,
    pub song: Song,
    pub dir: PathBuf,
    pub chart: Option<Chart>,
    pub singers: Vec<SingerSlot>,
    /// Relay: the chart is already divided per person, and shared microphones are also scored line
    /// by line for each.
    pub relay: bool,
    pub difficulty: Difficulty,
    pub f0: Option<F0Track>,
    pub scoring: bool,
}
/// One file per microphone, without backing track or effects.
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
    /** Time with sound */
    pub heard_ms: f64,
}
/// Where to record, the file name prefix and which microphones to record; `None` means all. What
/// was already recorded from a microphone no longer listed is discarded too.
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
    /// One entry per singer; people singing together on a shared microphone get the same score.
    Ended {
        scores: Vec<SingerScore>,
        recording: Option<NativeRecording>,
    },
    /// Does not affect playback, but the user should know, for example that one stem file is
    /// damaged.
    Warning {
        message: String,
    },
    /// The configured device is back and the engine has switched to it by itself.
    DeviceRestored {
        message: String,
    },
    DeviceLost {
        message: String,
        /** No replacement device, so playback must pause */
        pause: bool,
    },
    /// Started or stopped suppressing howling on a microphone. Sent only on change.
    Feedback {
        mic_id: String,
        active: bool,
        hz: f32,
        reduced_db: f32,
    },
}
/// `singer` is the singer's position in the queue item; when unknown, it is determined by part.
#[derive(Debug, Clone)]
pub struct SingerScore {
    pub singer: Option<usize>,
    pub part: Part,
    pub score: ScoreResult,
}
/// With `mic_id`, use an already connected microphone (which can be a phone) and ignore
/// `input_device`. With neither specified, use the first one.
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
    /// Devices that are configured but currently not found.
    pub missing: Vec<String>,
    pub output_latency_ms: f32,
    pub mic_latency_ms: f32,
    pub round_trip_ms: f32,
    pub calibrated: bool,
    /// Whether pitch correction and voice changing can be heard live; with hardware monitoring they
    /// appear only in recordings.
    pub voice_change_audible: bool,
    /// The extra monitoring latency added by pitch correction and voice changing.
    pub voice_change_latency_ms: f32,
    /// The monitoring mode actually used, which may differ from the setting depending on how the
    /// amplifier is connected.
    pub monitor: MonitorMode,
    pub underruns: f64,
    /// The current level of each microphone, available even when no song is being sung.
    pub levels: Vec<MicLevel>,
}
#[derive(Debug, Clone, serde::Serialize)]
pub struct MicLevel {
    pub mic_id: Id,
    pub rms_db: f32,
    pub peak_db: f32,
    pub midi: Option<f32>,
}
/// The audio entry point of a phone microphone. Dropping it removes it from the engine.
pub trait PhoneMicFeed: Send {
    /// The clock used for packet times.
    fn clock_ms(&self) -> f64;
    /// `index` is the number of the first sample and `at_ms` the time the microphone captured it.
    /// Does not block.
    fn push(&mut self, samples: &[f32], rate: u32, index: u64, at_ms: Option<f64>);
    fn quality(&self) -> PhoneMicQuality;
    /// Must be added again after the engine restarts.
    fn attached(&self) -> bool;
}
#[derive(Debug, Clone, Copy, Default)]
pub struct PhoneMicQuality {
    /** From capture to the mixer */
    pub latency_ms: f32,
    pub jitter_ms: f32,
    /** Audio filled in so far */
    pub concealed_ms: f64,
}

#[async_trait]
pub trait NativeAudio: Send + Sync {
    fn available(&self) -> bool;
    async fn devices(&self) -> SvcResult<Vec<AudioDevice>>;
    /// `settings` is the device combination to measure and is not saved.
    async fn calibrate(
        &self,
        settings: AudioSettings,
        mic: Option<String>,
    ) -> SvcResult<Calibration>;
    /// The current devices and latency; None when the engine is not running.
    fn status(&self) -> Option<AudioStatus> {
        None
    }
    async fn configure(&self, audio: &AudioSettings) -> SvcResult<()>;
    async fn load(&self, song: StageLoad) -> SvcResult<()>;
    /// The song being played has a new chart. Playback is not interrupted, and scoring starts from
    /// now.
    fn set_chart(&self, _song: StageLoad) {}
    fn set_transport(&self, t: &Transport);
    /// Change microphones or devices.
    fn set_mics(&self, mics: &[MicConfig]);
    /// Change only effects or volume, effective immediately without reopening the device.
    fn set_mic_fx(&self, _mic: &str, _fx: &VoiceFx) {}
    fn set_mic_gain(&self, _mic: &str, _gain_db: f32) {}
    /// Whether the phone microphone's audio also plays through the speakers.
    fn set_mic_speaker(&self, _mic: &str, _on: bool) -> SvcResult<()> {
        Err(ApiError::new(
            ErrorCode::FeatureDisabled,
            "phone microphones need the native audio engine",
        ))
    }
    /// Add a phone microphone; the same id replaces the old one and continues its score. May have
    /// to wait for a device to open.
    fn add_phone_mic(&self, _mic: &str, _label: &str) -> SvcResult<Box<dyn PhoneMicFeed>> {
        Err(ApiError::new(ErrorCode::AudioDeviceUnavailable, "phone microphones are not supported"))
    }
    /// Change microphones midway through a song.
    fn set_singers(&self, _singers: &[SingerSlot], _difficulty: Difficulty) {}
    /// Record this song, or update which microphones to record after the singers change. `None`
    /// stops and deletes what has been recorded. `load` stops the previous song's first.
    fn set_recording(&self, _plan: Option<RecordPlan>) {}
    /// Stop the current song.
    fn stop(&self);
    /// Stop and release the devices.
    fn close(&self) {
        self.stop();
    }
    fn subscribe(&self) -> broadcast::Receiver<AudioEvent>;
}

pub trait Lyrics: Send + Sync {
    /// Returns (MIME, content).
    fn export(&self, song: &Song, chart: &Chart, format: &str) -> SvcResult<(String, Vec<u8>)>;
    /// Change a line to new text, redistributing timing within the original line's range and adding
    /// readings.
    fn rewrite_line(&self, line: &mut Line, text: &str, lang: Lang);
}

/// What the invite link tool said.
#[derive(Debug)]
pub enum LinkEvent {
    Url(String),
    /** Connected; the URL is ready to use */
    Joined,
    Trouble(LinkProblem, String),
}
/// Create a URL through which the host can be reached from outside.
#[async_trait]
pub trait LinkService: Send + Sync {
    /// A program that already exists. Nothing is downloaded.
    async fn program(&self) -> Option<PathBuf>;
    /// What would be downloaded, shown to the room owner.
    fn tool(&self) -> PlanItem;
    async fn download(
        &self,
        progress: &(dyn Fn(f32) + Send + Sync),
        cancel: &CancellationToken,
    ) -> SvcResult<PathBuf>;
    /// Forward outside requests to `port` on 127.0.0.1 until `cancel` or until the program exits.
    async fn run(
        &self,
        program: &std::path::Path,
        port: u16,
        cancel: &CancellationToken,
        say: &(dyn Fn(LinkEvent) + Send + Sync),
    ) -> SvcResult<()>;
    /// Connect to `/ping` on `url` and return its answer. `quick` is a newly created temporary URL.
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
/// One person in the mix.
#[derive(Debug, Clone)]
pub struct VoicePart {
    /** Recording file */
    pub raw: PathBuf,
    pub fx: VoiceFx,
    pub gain: f32,
    pub delay_ms: f32,
    /** Sound only during these times (song milliseconds); empty means the whole song */
    pub windows: Vec<(f64, f64)>,
    /**
     * The keys they sang in; where one differs from the backing track, it is shifted to the backing
     * track's key
     */
    pub keys: Vec<KeyMark>,
}
#[derive(Debug, Clone)]
pub struct MixPlan {
    pub instrumental: f32,
    pub backing: f32,
    pub lead: f32,
    /** Times filled in with the original vocals */
    pub fill: Vec<(f64, f64)>,
    pub voices: Vec<VoicePart>,
    pub format: TakeFormat,
    pub cut: Option<MixCut>,
}
/// Only one section of the song. `from` and `to` are song milliseconds; the fades are milliseconds
/// of the output.
#[derive(Debug, Clone, Copy)]
pub struct MixCut {
    pub from: f64,
    pub to: f64,
    pub fade_in: f32,
    pub fade_out: f32,
}
/// The song as it was at recording time. `chart` already has the relay applied, for pitch
/// correction and harmony to refer to.
#[derive(Debug, Clone)]
pub struct TakeSong {
    pub dir: PathBuf,
    pub song: Song,
    pub chart: Option<Chart>,
    pub meta: VoiceMeta,
}
/// Playback and export after singing. Output always starts from the beginning of the song.
#[async_trait]
pub trait Takes: Send + Sync {
    /// The singing voice with effects, written as FLAC. `sung` is the key they sang in, shifted
    /// over when it differs from `t.meta`.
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
    /// Returns false if that stem does not exist.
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
    /// How far the recording is offset from the song.
    async fn delay(
        &self,
        _t: TakeSong,
        _raw: PathBuf,
        _cancel: CancellationToken,
    ) -> SvcResult<TakeDelay> {
        no("alignment")
    }
    /// The suggested volume of each file, in the same order.
    async fn gains(
        &self,
        dir: PathBuf,
        song: Song,
        voices: Vec<(PathBuf, Vec<(f64, f64)>, f32)>,
    ) -> SvcResult<Vec<f32>>;
}

/// Implementation for when a module is unavailable: every action returns a clear error instead of
/// pretending to succeed.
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

/// A minimal implementation that does not depend on kara-lyrics: LRC and SRT export and even time
/// distribution.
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
