//! What the pipeline needs from the media and lyrics crates. `adapters.rs` connects the real ones,
//! `testing.rs` has fakes.

use crate::Result;
use async_trait::async_trait;
use kara_core::{
    ErrorCode, ImportSettings, Lang, Line, LyricCandidate, LyricConflict, LyricOrigin, NeededItem,
    Platform, SongGuess,
};
pub use kara_lyrics::sung::{Judged, ReadingChoice};
use kara_ml::{HeardSegment, TitleQuestion};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};
use tokio_util::sync::CancellationToken;

/// Where the audio comes from, after an upload has been resolved to a file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaInput {
    Url(String),
    File(PathBuf),
}

/// Known before anything is downloaded.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MediaMeta {
    pub platform: Platform,
    pub external_id: Option<String>,
    pub url: Option<String>,
    pub title: String,
    pub artist: String,
    /// The title is only the name of the file.
    pub from_file_name: bool,
    pub uploader: Option<String>,
    pub album: Option<String>,
    pub year: Option<u16>,
    pub duration_ms: Option<u32>,
    pub thumbnail: Option<String>,
    /// Lyrics inside or next to a local file.
    pub lyrics: Vec<String>,
    /// Other readings of the title, for the lyrics search.
    pub aliases: Vec<(String, String)>,
    /// All text around the recording, when title and artist are only read out of it by rules.
    /// `None` if the site or the tags state them.
    #[serde(default)]
    pub about: Option<TitleQuestion>,
}

#[derive(Debug, Clone)]
pub struct FetchPlan {
    pub input: MediaInput,
    /// Files are written here with their final names.
    pub dir: PathBuf,
    pub video: bool,
    pub settings: ImportSettings,
}

/// Files in `FetchPlan::dir`, audio and video starting at the same moment.
#[derive(Debug, Clone, PartialEq)]
pub struct Fetched {
    pub meta: MediaMeta,
    /// `original.flac`, 48 kHz stereo.
    pub audio: String,
    pub duration_ms: u32,
    /// Playback gain that brings all songs to the same loudness.
    pub gain_db: f32,
    pub video: Option<String>,
    pub cover: Option<String>,
    /// `#rrggbb`
    pub color: Option<String>,
}

pub type Progress = Arc<dyn Fn(f32) + Send + Sync>;

/// What a file in a song package has to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    Json,
    Audio,
    Video,
    Image,
}

#[async_trait]
pub trait MediaPort: Send + Sync {
    /// Programs that have to be downloaded before this can be fetched.
    async fn missing(&self, _: &MediaInput) -> Vec<NeededItem> {
        vec![]
    }
    async fn probe(
        &self,
        input: &MediaInput,
        settings: &ImportSettings,
        cancel: &CancellationToken,
    ) -> Result<MediaMeta>;
    async fn fetch(
        &self,
        plan: &FetchPlan,
        meta: MediaMeta,
        progress: Progress,
        cancel: &CancellationToken,
    ) -> Result<Fetched>;
    /// Fails if a file from outside is not what it claims to be.
    async fn check(&self, path: &Path, kind: FileKind, cancel: &CancellationToken) -> Result<()>;
    /// Mono samples for analysis.
    async fn samples(&self, path: &Path, rate: u32, cancel: &CancellationToken)
    -> Result<Vec<f32>>;
    /// Moves these stretches (ms) from `backing` to `lead` and writes both to new files.
    async fn move_to_lead(
        &self,
        lead: &Path,
        backing: &Path,
        spans: &[(u32, u32)],
        out: [&Path; 2],
        cancel: &CancellationToken,
    ) -> Result<()>;
}

/// Lyrics from one source, opaque to the pipeline except for these fields.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sheet {
    pub origin: LyricOrigin,
    pub external_id: String,
    pub lang: Lang,
    pub duration_ms: Option<u32>,
    pub has_line_sync: bool,
    pub has_word_sync: bool,
    pub text: String,
    /// Listed under the artist of the song. Without that, the same title is often another song.
    #[serde(default)]
    pub same_artist: bool,
    /// The source's own document, for the lyrics crate.
    pub raw: serde_json::Value,
}

#[derive(Debug, Clone, Default)]
pub struct LyricQuery {
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub duration_ms: u32,
    pub lang: Lang,
    pub aliases: Vec<(String, String)>,
    pub providers: Vec<String>,
    /** Of `providers`, ask only these; all if there are none. */
    pub only: Vec<LyricOrigin>,
    /** `title` is a keyword from the user and is searched for as it was typed. */
    pub exact: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Found {
    /// Best match first.
    pub candidates: Vec<LyricCandidate>,
    /// The first ones that are worth comparing with the recording.
    pub promising: usize,
    /// Sources that failed.
    pub errors: Vec<(LyricOrigin, ErrorCode)>,
    pub all_failed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Accept,
    Patch,
    Reject,
}

#[derive(Debug, Clone)]
pub struct Verified {
    pub verdict: Verdict,
    /// 0–1: overlap between all of the lyrics and what was heard.
    pub score: f32,
    /// The same for the lines that are in this recording. Higher than `score` if it is a short
    /// version of the song.
    pub fit: f32,
    /// Much of the lyrics is not in this recording, which is a TV size, say. Its length says
    /// nothing about who sings.
    pub cut: bool,
    /// The recogniser is too weak for this language to say much.
    pub unsure: bool,
    /// Lines for the chart, tokenised, annotated and timed as far as the source and the model
    /// allow.
    pub lines: Vec<Line>,
    pub conflicts: Vec<LyricConflict>,
}

/// A song that contains the words that were heard.
#[derive(Debug, Clone)]
pub struct Named {
    pub guess: SongGuess,
    /// Its lyrics, for comparing them with the whole recording. Without them the guess stays a
    /// suggestion.
    pub sheet: Option<Sheet>,
    /// Nobody else has a recording of this length with these words.
    pub only_singer: bool,
}

#[async_trait]
pub trait LyricsPort: Send + Sync {
    /// An error only if every provider failed.
    async fn search(&self, q: &LyricQuery, cancel: &CancellationToken) -> Result<Found> {
        let r = self.search_each(q, cancel).await?;
        match r.errors.first() {
            Some((o, code)) if r.all_failed => Err(crate::PipelineError::new(
                *code,
                format!("no lyrics source answered, {o:?} among them"),
            )),
            _ => Ok(r),
        }
    }
    /// The same, but sources that fail are only listed, even if all do.
    async fn search_each(&self, q: &LyricQuery, cancel: &CancellationToken) -> Result<Found>;
    async fn fetch(&self, c: &LyricCandidate, cancel: &CancellationToken) -> Result<Sheet>;
    /// Songs with these words, best first. Sends a few short phrases to the providers, never sound.
    async fn identify(
        &self,
        heard: &[HeardSegment],
        lang: Lang,
        duration_ms: u32,
        providers: &[String],
        cancel: &CancellationToken,
    ) -> Result<Vec<Named>>;
    /// Whether two spellings mean the same artist, in any script. False if one is empty.
    fn same_artist(&self, a: &str, b: &str) -> bool;
    /// How well two spellings of a title agree, 0–1, apart from remarks such as "Live" or "Full".
    fn title_fit(&self, a: &str, b: &str) -> f32;
    /// Any supported lyrics format or plain text.
    fn parse(&self, text: &str, origin: LyricOrigin) -> Result<Sheet>;
    /// Compares with what the model heard. CPU-bound; called on a blocking thread.
    fn verify(
        &self,
        sheet: &Sheet,
        heard: &[HeardSegment],
        lang: Lang,
        duration_ms: u32,
        cancel: &CancellationToken,
    ) -> Result<Verified>;
    /// Lines without verification, with the source's own timing or none (all zero).
    fn lines(&self, sheet: &Sheet, lang: Lang) -> Result<Vec<Line>>;
    /// Lines from the recognised text alone.
    fn heard_lines(&self, heard: &[HeardSegment], lang: Lang) -> Result<Vec<Line>>;
    /// Replaces the words of one line, with readings, spread over its time.
    fn retext(&self, line: &mut Line, text: &str, lang: Lang);
    fn detect_lang(&self, text: &str) -> Lang;
    /// Sound of every token, for lines in which something is not read as a dictionary would.
    fn unusual(&self, _: &Line, _: Lang) -> Option<Vec<Option<String>>> {
        None
    }
    fn sound(&self, line: &Line) -> Vec<Option<String>> {
        vec![None; line.tokens.len()]
    }
    /// Words that can be read in several ways. `kept` stay as they are: line, first character,
    /// length. The romanisation of the sources may suggest a reading.
    fn choices(
        &self,
        _: &[Line],
        _: Lang,
        _kept: &[(usize, usize, usize)],
        _: &[Sheet],
    ) -> Vec<ReadingChoice> {
        vec![]
    }
    /// Japanese written with Chinese characters.
    fn mistyped(&self, _: &Sheet, _: Lang) -> bool {
        false
    }
    /// Readings that the source itself gives.
    fn given(&self, _: &Sheet, _: &[Line]) -> Vec<(usize, usize, usize)> {
        vec![]
    }
    /// The same for the romanisation of whole lines, by any of the sources.
    fn romanised(&self, _: &[Sheet], _: &[Line], _: Lang) -> Vec<(usize, usize, usize)> {
        vec![]
    }
    /// Takes the readings from the romanisation. Returns how many words changed.
    fn read_from(&self, _: &mut [Line], _: Lang, _: &[Sheet]) -> usize {
        0
    }
    /// Takes the readings that the models are sure of, one list of opinions per choice. Tokens may
    /// be joined or split. Returns how many changed.
    fn choose(&self, _: &mut [Line], _: Lang, _: &[ReadingChoice], _: &[Vec<Judged>]) -> usize {
        0
    }
}
