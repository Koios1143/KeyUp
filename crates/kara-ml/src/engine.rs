//! The engine interface shared by the Python worker and the native engine.

use crate::{MlError, Result, TitleAnswer, TitleQuestion};
use async_trait::async_trait;
use kara_core::{F0Track, Lang, NeededItem, Note, StemKind};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::PathBuf, sync::Arc};
use tokio_util::sync::CancellationToken;

pub use crate::heard::{HeardSegment, HeardToken};

/// What a task reports while it runs.
#[derive(Debug, Clone, PartialEq)]
pub enum TaskEvent {
    /// `value` is 0–1.
    Progress { value: f32, done: Option<u32>, total: Option<u32> },
    /// The task needs more free VRAM than there is and is waiting. Repeated while waiting.
    WaitingForGpu {
        needed_mb: u32,
        free_mb: u32,
        /** The models of the balanced preset would need less. */
        smaller: bool,
    },
    /// The wait is over.
    GpuAcquired,
    /// A setup step is running first, e.g. `install_worker` or `download:<model id>`.
    Preparing { step: String, value: f32 },
}

/// Progress sink and cancellation for one task. Cheap to clone.
#[derive(Clone)]
pub struct TaskCtx {
    sink: Arc<dyn Fn(TaskEvent) + Send + Sync>,
    pub cancel: CancellationToken,
    /// Makes do with the models that are installed, even if others would be better.
    pub installed_only: bool,
}

impl TaskCtx {
    pub fn new(
        cancel: CancellationToken,
        sink: impl Fn(TaskEvent) + Send + Sync + 'static,
    ) -> Self {
        Self { sink: Arc::new(sink), cancel, installed_only: false }
    }
    pub fn with_installed_only(mut self, on: bool) -> Self {
        self.installed_only = on;
        self
    }
    /// No progress reporting and never cancelled.
    pub fn detached() -> Self {
        Self::new(CancellationToken::new(), |_| {})
    }
    pub fn emit(&self, e: TaskEvent) {
        (self.sink)(e)
    }
    pub fn progress(&self, value: f32) {
        self.emit(TaskEvent::Progress { value: value.clamp(0.0, 1.0), done: None, total: None })
    }
    pub fn check(&self) -> Result<()> {
        if self.cancel.is_cancelled() { Err(MlError::Cancelled) } else { Ok(()) }
    }
}

/// How well an engine does a task. Ordered: None < Basic < High.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Quality {
    #[default]
    None,
    /// Usable, but should not overrule fetched data.
    Basic,
    High,
}

/// One thing that needs models.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Work {
    Separate,
    DetectLanguage,
    Transcribe(Lang),
    Align(Lang),
    Melody,
}

/// What has to be downloaded first. Engines never do that by themselves.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Needs {
    /// The task fails with [`MlError::ModelMissing`] without these.
    pub missing: Vec<NeededItem>,
    /// Improve the result, but are left out if they are not there.
    pub extra: Vec<NeededItem>,
    /// With [`TaskCtx::installed_only`] the task works all the same.
    pub substitute: bool,
}

/// What an engine can do right now. `None` means the task returns [`MlError::Unsupported`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Capabilities {
    pub separate: Quality,
    /// Lead and backing vocals are split. Otherwise `lead` holds all vocals.
    pub split_backing: bool,
    pub transcribe: Quality,
    pub align: Quality,
    pub melody: Quality,
    pub detect_language: Quality,
    /// Why something is missing, for logs and the settings page.
    /// Languages that the user chose to sing in. Empty if there was no choice.
    #[serde(default)]
    pub languages: Vec<Lang>,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct SeparateRequest {
    pub input: PathBuf,
    pub out_dir: PathBuf,
    pub lang: Lang,
}
#[derive(Debug, Clone, Default)]
pub struct SeparateOutput {
    /// `lead` always exists. `backing` is missing when the engine cannot split it.
    /// Keyed by [`StemKind::key`].
    pub files: BTreeMap<&'static str, PathBuf>,
    pub quality: Quality,
}
impl SeparateOutput {
    pub fn get(&self, k: StemKind) -> Option<&PathBuf> {
        self.files.get(k.key())
    }
}
/// Vocals that may be a duet.
#[derive(Debug, Clone)]
pub struct VoicesRequest {
    pub input: PathBuf,
    pub out_dir: PathBuf,
    /** Somebody said that it is one, so less proof will do. */
    pub expected: bool,
}
#[derive(Debug, Clone, PartialEq)]
pub struct Voices {
    pub male: PathBuf,
    pub female: PathBuf,
}
/// Vocals that may be sung by two people whom nothing else tells apart.
#[derive(Debug, Clone)]
pub struct PairRequest {
    pub input: PathBuf,
    /** Without harmonies, which sound like a second singer. */
    pub lead: PathBuf,
    pub out_dir: PathBuf,
    /// Where two lines are sung at the same time.
    pub spots: Vec<u32>,
    pub expected: bool,
}
/// Nobody knows whose voices they are, and from each of `breaks` (ms) on they may have changed
/// places.
#[derive(Debug, Clone, PartialEq)]
pub struct Pair {
    pub voices: [PathBuf; 2],
    pub breaks: Vec<u32>,
}

#[derive(Debug, Clone)]
pub struct TranscribeRequest {
    /// There is no way to pass the title along: told one, recognisers write it down wherever they
    /// hear nothing else.
    pub input: PathBuf,
    /// `Lang::Unknown` lets the model decide.
    pub lang: Lang,
}
#[derive(Debug, Clone, Default)]
pub struct Transcript {
    pub lang: Lang,
    pub segments: Vec<HeardSegment>,
    pub quality: Quality,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct AlignLine {
    pub id: String,
    pub text: String,
    pub tokens: Vec<String>,
    /// Approximate position, if known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_ms: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_ms: Option<u32>,
    /// Hiragana per token, for lines that are not read as a dictionary would.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kana: Option<Vec<Option<String>>>,
    /// Who sings it, any name. `None` is everybody. Lines of different singers may overlap.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice: Option<String>,
}
#[derive(Debug, Clone)]
pub struct AlignRequest {
    pub input: PathBuf,
    pub lang: Lang,
    pub lines: Vec<AlignLine>,
    /** Recordings of single singers, by the names in `lines`. */
    pub voices: BTreeMap<String, PathBuf>,
    /** See [`Pair`]. */
    pub pair: Option<[PathBuf; 2]>,
}
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub struct AlignedToken {
    pub start_ms: u32,
    pub end_ms: u32,
    #[serde(default)]
    pub confidence: f32,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct AlignedLine {
    pub id: String,
    pub tokens: Vec<AlignedToken>,
    /** How well the line fits each voice of a [`Pair`]. */
    #[serde(default)]
    pub fits: Option<[f32; 2]>,
}
#[derive(Debug, Clone, Default)]
pub struct Alignment {
    pub lines: Vec<AlignedLine>,
    pub quality: Quality,
}

/// Which of several readings is sung. Token times come from an alignment of the same recording.
#[derive(Debug, Clone)]
pub struct ReadingsRequest {
    pub input: PathBuf,
    pub lang: Lang,
    pub lines: Vec<ReadingLine>,
    pub choices: Vec<WordReadings>,
}
#[derive(Debug, Clone, Default, Serialize)]
pub struct ReadingLine {
    pub tokens: Vec<SungToken>,
}
#[derive(Debug, Clone, Default, Serialize)]
pub struct SungToken {
    pub start_ms: u32,
    pub end_ms: u32,
    /** `None` if the text does not tell. */
    pub kana: Option<String>,
}
#[derive(Debug, Clone, Default, Serialize)]
pub struct WordReadings {
    pub line: usize,
    /** End exclusive. */
    pub tokens: (usize, usize),
    pub readings: Vec<String>,
}
/// What one model thinks: per word and reading, see `readings` in align.py.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct ReadingScores {
    pub model: String,
    /** The model writes sounds, not words. */
    pub exact: bool,
    pub scores: Vec<Vec<f32>>,
    pub fit: Vec<Vec<f32>>,
}

#[derive(Debug, Clone)]
pub struct MelodyRequest {
    /// Lead vocal.
    pub input: PathBuf,
    /// Full mix, used for tempo by engines that can.
    pub mix: Option<PathBuf>,
    pub bpm: Option<f32>,
    /// Only the notes are wanted, no beats.
    pub notes_only: bool,
}
#[derive(Debug, Clone)]
pub struct Melody {
    pub f0: F0Track,
    pub notes: Vec<Note>,
    pub bpm: Option<f32>,
    pub beats_ms: Vec<u32>,
    pub downbeats_ms: Vec<u32>,
    /** Where somebody talks or raps instead of singing (ms). `None` if the engine cannot tell. */
    pub talk: Option<Vec<(u32, u32)>>,
    pub quality: Quality,
}

#[async_trait]
pub trait MlEngine: Send + Sync {
    fn name(&self) -> &'static str;
    /// Changed settings. An engine without choices ignores them.
    fn configure(&self, _: &kara_core::ModelSettings) {}
    async fn capabilities(&self) -> Capabilities;
    async fn separate(&self, req: SeparateRequest, ctx: &TaskCtx) -> Result<SeparateOutput>;
    /// The model for [`Self::split_voices`] if it could run here but is not installed. Nothing ever
    /// waits for it.
    fn duet_model(&self) -> Option<String> {
        None
    }
    /// A stem for the man and one for the woman if the song is a duet of the two, otherwise `None`.
    /// Without the model, or where it would take minutes, this fails like any other missing model.
    async fn split_voices(&self, _: VoicesRequest, _: &TaskCtx) -> Result<Option<Voices>> {
        Err(MlError::Unsupported("splitting duets".into()))
    }
    /// Like [`Self::duet_model`], for [`Self::split_pair`].
    fn pair_model(&self) -> Option<String> {
        None
    }
    /// Both voices if two people sing different notes at the same time, whoever they are. Fails
    /// like [`Self::split_voices`].
    async fn split_pair(&self, _: PairRequest, _: &TaskCtx) -> Result<Option<Pair>> {
        Err(MlError::Unsupported("splitting duets".into()))
    }
    async fn transcribe(&self, req: TranscribeRequest, ctx: &TaskCtx) -> Result<Transcript>;
    async fn align(&self, req: AlignRequest, ctx: &TaskCtx) -> Result<Alignment>;
    /// Compares readings by ear, one result per model that can. Cheap right after [`Self::align`]
    /// with the same recording.
    async fn score_readings(&self, _: ReadingsRequest, _: &TaskCtx) -> Result<Vec<ReadingScores>> {
        Err(MlError::Unsupported("judging readings".into()))
    }
    async fn melody(&self, req: MelodyRequest, ctx: &TaskCtx) -> Result<Melody>;
    /// Language of the vocals and the confidence, 0–1.
    async fn detect_language(&self, input: PathBuf, ctx: &TaskCtx) -> Result<(Lang, f32)>;
    /// A title will have to be read soon, so its model may load now. Drop the result when it is not
    /// needed any more.
    fn expect_title(&self) -> Option<Box<dyn std::any::Any + Send + Sync>> {
        None
    }
    /// Asked before each task, so that the user can decide.
    async fn needs(&self, _: Work) -> Needs {
        Needs::default()
    }
    /// Records that the user agreed to these downloads and no others.
    fn permit(&self, _: &[String]) {}
    fn permitted(&self, _: &[String]) -> bool {
        false
    }
    /// Downloads what was permitted.
    async fn install(&self, _: &[String], _: &TaskCtx) -> Result<()> {
        Ok(())
    }
    /// Song names in the text around a recording. Only suggestions, see [`crate::titles`].
    async fn read_title(&self, _: &TitleQuestion, _: &TaskCtx) -> Result<TitleAnswer> {
        Err(MlError::Unsupported("reading titles".into()))
    }
    /// Frees RAM and VRAM. The next task loads again.
    async fn unload(&self) -> Result<()>;
}
