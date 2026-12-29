//! The job queue: submit, cancel, retry, resume, progress and events. The work itself is in
//! `stages.rs`.

use crate::{
    Library, PipelineError, Result,
    eta::Eta,
    jobs::{
        BY_NAME, JobKind, JobRecord, JobStore, LyricsChoice, SIMPLE, STAGES, Said, add_missing,
        with_dependents,
    },
    library::new_id,
    ports::{LyricsPort, MediaInput, MediaPort},
    stages,
    turns::{Turn, Turns},
};
use futures_util::future::BoxFuture;
use kara_core::{
    ApiError, Chart, ErrorCode, GpuWait, ImportJob, ImportMode, ImportRequest, ImportSettings,
    ImportSource, InfoRequest, JobState, Lang, LyricConflict, ModelAnswer, ModelRequest, Song,
    Stage, StageState,
};
use kara_ml::{MlEngine, TaskCtx, TaskEvent};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, RwLock},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::{
    sync::{broadcast, watch},
    task::JoinHandle,
};
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone, PartialEq)]
pub enum PipelineEvent {
    JobUpdated(ImportJob),
    /// More of the song is finished, or it was edited.
    SongUpdated(Song),
    /// The song can be sung now. `enqueue_room` comes from the request.
    SongReady {
        song: Song,
        job_id: String,
        enqueue_room: Option<String>,
        requested_by: Option<String>,
        playlists: Vec<String>,
    },
    SongRemoved(String),
}

/// Maps `ImportSource::Upload` to the stored file.
pub type UploadResolver = Arc<dyn Fn(&str) -> Option<PathBuf> + Send + Sync>;

pub type OnAir = Arc<dyn Fn(&str) -> bool + Send + Sync>;

pub struct PipelineConfig {
    /// Holds `jobs/` and `stage_times.json`.
    pub data_dir: PathBuf,
    pub import: ImportSettings,
    /// ML stages running at once, from `ModelSettings::parallel_jobs`.
    pub parallel: u8,
    pub uploads: UploadResolver,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Wait {
    No,
    Gpu(Stage),
    /** A model or the Python environment is being downloaded for this stage. */
    Download(Stage),
    /** Another song is using the models. */
    Turn,
    /** The user has to decide about missing models. */
    Models,
}

pub(crate) struct Job {
    pub(crate) id: String,
    pub(crate) rec: Mutex<JobRecord>,
    pub(crate) cancel: CancellationToken,
    waiting: Mutex<Wait>,
    /// The stage that waits for the GPU, and since when.
    gpu_since: Mutex<Option<(Stage, Instant)>>,
    /// Somebody chose other models while this job waited for the GPU, so there is a person to ask
    /// about downloads.
    pub(crate) attended: AtomicBool,
    emitted: Mutex<Option<Instant>>,
    task: Mutex<Option<JoinHandle<()>>>,
    /// Songs are worked on in the order they were asked for.
    pub(crate) seq: u64,
    /// Place in the download queue, taken when the job is submitted.
    pub(crate) place: Mutex<Option<BoxFuture<'static, Turn>>>,
    /// The models stay with a song for a moment between two steps, see [`Pipeline::keep_turn`].
    held: Mutex<Option<(u64, Turn)>>,
    /// Waiting for the network; `wake` tries again at once.
    pub(crate) resting: AtomicBool,
    /// Keeps the title model ready until the title has been read.
    pub(crate) title: Mutex<Option<Box<dyn std::any::Any + Send + Sync>>>,
    pub(crate) wake: tokio::sync::Notify,
}

pub struct Pipeline {
    pub(crate) library: Arc<Library>,
    pub(crate) media: Arc<dyn MediaPort>,
    pub(crate) lyrics: Arc<dyn LyricsPort>,
    pub(crate) engine: Arc<dyn MlEngine>,
    pub(crate) settings: RwLock<ImportSettings>,
    pub(crate) eta: Eta,
    uploads: UploadResolver,
    store: JobStore,
    jobs: RwLock<HashMap<String, Arc<Job>>>,
    events: broadcast::Sender<PipelineEvent>,
    pub(crate) downloads: Turns,
    /// Somebody waits for a simple import in front of the screen, so it does not queue behind a
    /// long list.
    pub(crate) quick: Turns,
    pub(crate) models: Turns,
    seq: AtomicU64,
    /// See [`Pipeline::models_changed`].
    chosen: watch::Sender<()>,
    /// Held while the name of a song changes, by the user or by the search for its words.
    pub(crate) naming: Mutex<()>,
    /// Held while a downloaded song goes into the library.
    pub(crate) adding: Arc<Mutex<()>>,
    /// Searches by hand that are running, by song.
    pub(crate) searches: Mutex<HashMap<String, (u64, CancellationToken)>>,
    /// Tells whether somebody is singing a song at the moment, see [`Pipeline::watch_songs`].
    pub(crate) on_air: RwLock<Option<OnAir>>,
    /// Held while a conflict is resolved.
    resolving: Mutex<()>,
    /// A stage that reports nothing for this long has hung.
    pub(crate) patience_ms: AtomicU64,
}

/// Until then a wait for the GPU is normal; after it the user may prefer smaller models.
const LONG_WAIT: Duration =
    if cfg!(test) { Duration::from_millis(40) } else { Duration::from_secs(60) };
/// Downloads at once. More would trip rate limits.
const DOWNLOADS: usize = 2;

impl Pipeline {
    /// Loads unfinished jobs and continues them. Must run inside a Tokio runtime.
    pub fn open(
        cfg: PipelineConfig,
        library: Arc<Library>,
        media: Arc<dyn MediaPort>,
        lyrics: Arc<dyn LyricsPort>,
        engine: Arc<dyn MlEngine>,
    ) -> Result<Arc<Self>> {
        let store = JobStore::open(cfg.data_dir.join("jobs"))?;
        let records = store.load()?;
        let p = Arc::new(Self {
            library,
            media,
            lyrics,
            engine,
            settings: RwLock::new(cfg.import),
            eta: Eta::load(cfg.data_dir.join("stage_times.json")),
            uploads: cfg.uploads,
            store,
            jobs: Default::default(),
            events: broadcast::channel(1024).0,
            downloads: Turns::new(DOWNLOADS),
            quick: Turns::new(1),
            models: Turns::new(cfg.parallel.clamp(1, 4) as usize),
            seq: AtomicU64::new(0),
            chosen: watch::channel(()).0,
            naming: Default::default(),
            adding: Default::default(),
            searches: Default::default(),
            on_air: Default::default(),
            resolving: Default::default(),
            patience_ms: AtomicU64::new(30 * 60_000),
        });
        for mut r in records {
            let mut resume = !r.finished();
            if resume {
                resume = r.may_continue(now());
                if resume {
                    r.rewind()
                } else {
                    tracing::error!(job = %r.job.id, "this import was running each time the program ended; it is not continued")
                }
                // Before the work starts, because it may be what ends the program.
                p.store.save(&r)?;
            }
            let j = p.register(r);
            if resume {
                tracing::info!(job = %j.id, "continuing an interrupted import");
                p.start(j)
            }
        }
        p.sweep();
        p.sweep_drafts();
        p.recover_reviews();
        Ok(p)
    }

    pub fn library(&self) -> &Arc<Library> {
        &self.library
    }
    pub fn engine(&self) -> &Arc<dyn MlEngine> {
        &self.engine
    }
    /// Applies to stages that start from now on.
    pub fn configure(&self, s: ImportSettings) {
        *self.settings.write().unwrap_or_else(|e| e.into_inner()) = s
    }
    /// The engine was given other models. Whatever waits for the GPU with the old ones starts its
    /// step again.
    pub fn models_changed(&self) {
        self.chosen.send_replace(());
    }
    pub(crate) fn settings(&self) -> ImportSettings {
        self.settings.read().unwrap_or_else(|e| e.into_inner()).clone()
    }
    /// New lyrics for a song wait until nobody sings it any more.
    pub fn watch_songs(&self, f: OnAir) {
        *self.on_air.write().unwrap_or_else(|e| e.into_inner()) = Some(f)
    }
    pub(crate) fn sung_now(&self, song: &str) -> bool {
        let f = self.on_air.read().unwrap_or_else(|e| e.into_inner()).clone();
        f.is_some_and(|f| f(song))
    }
    /// Slow receivers lose old events (`Lagged`); read the current state again in that case.
    pub fn subscribe(&self) -> broadcast::Receiver<PipelineEvent> {
        self.events.subscribe()
    }
    pub(crate) fn emit(&self, e: PipelineEvent) {
        let _ = self.events.send(e);
    }

    // ---- submitting ----
    /// Queues an import. Jobs start in the order of the calls, and one that fails does not hold up
    /// the rest. Links to a song that is already in the library finish at once with its id.
    ///
    /// The caller must make sure that `ImportSource::File` comes from the owner.
    pub fn submit(
        self: &Arc<Self>,
        request: ImportRequest,
        requested_by: Option<String>,
    ) -> Result<ImportJob> {
        self.take_in(request, requested_by, false)
    }
    /// The same for another computer, whose user is asked to check the song. Nobody here is:
    /// [`Pipeline::review`] has the question, and the song counts as confirmed here.
    pub fn submit_for_client(
        self: &Arc<Self>,
        request: ImportRequest,
        client: Option<String>,
    ) -> Result<ImportJob> {
        self.take_in(request, client, true)
    }
    fn take_in(
        self: &Arc<Self>,
        request: ImportRequest,
        requested_by: Option<String>,
        passive: bool,
    ) -> Result<ImportJob> {
        let input = match &request.source {
            ImportSource::Url { url } => {
                let known = ["https://", "http://", "library://"];
                if !known.iter().any(|s| url.starts_with(s)) {
                    return Err(PipelineError::invalid("not a web address"));
                }
                MediaInput::Url(url.trim().into())
            }
            ImportSource::File { path } => {
                let p = PathBuf::from(path);
                if !p.is_file() {
                    return Err(PipelineError::not_found("file"));
                }
                MediaInput::File(p)
            }
            ImportSource::Upload { upload_id } => MediaInput::File(self.upload(upload_id)?),
            ImportSource::Library { .. } => {
                return Err(PipelineError::invalid("this song is on another computer"));
            }
        };
        // The same link twice at the same moment is a double click.
        if let MediaInput::Url(_) = &input {
            let same = self.all().into_iter().find(|j| {
                let r = lock(&j.rec);
                !r.finished()
                    && r.passive == passive
                    && matches!(&r.what, JobKind::Import { input: i, .. } if *i == input)
            });
            if let Some(j) = same {
                let mut song = None;
                self.change(&j, true, |r| {
                    if let Some(l) = &request.playlist_id
                        && !r.playlists.contains(l)
                    {
                        r.playlists.push(l.clone())
                    }
                    if request.mode == ImportMode::Full {
                        r.set_mode(ImportMode::Full)
                    }
                    r.job.for_room |= request.for_room;
                    if !request.temporary && r.job.temporary {
                        r.job.temporary = false;
                        song = r.job.song_id.clone()
                    }
                    if let JobKind::Import { request: first, .. } = &mut r.what {
                        add_missing(first, &request);
                        first.max_minutes =
                            crate::jobs::longer_limit(first.max_minutes, request.max_minutes)
                    }
                });
                if let Some(s) = song
                    && self.library.get(&s).is_some()
                {
                    self.keep_song(&s)?;
                    self.joins_library(&s)?
                }
                self.take_additions(&j)?;
                j.wake();
                return Ok(lock(&j.rec).job.clone());
            }
        }
        let mut request = request;
        // A title that only repeats the file name must not hide better information inside the file.
        if let MediaInput::File(p) = &input
            && request
                .title
                .as_deref()
                .is_some_and(|t| p.file_stem().is_some_and(|s| s.to_string_lossy() == t))
        {
            request.title = None
        }
        let title = request.title.clone().unwrap_or_else(|| match &input {
            MediaInput::Url(u) => u.clone(),
            MediaInput::File(p) => {
                p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
            }
        });
        let mut r = JobRecord::new(
            JobKind::Import { input, request: request.clone() },
            request.mode,
            &STAGES,
            now(),
        );
        r.job.temporary = request.temporary;
        r.job.for_room = request.for_room;
        r.passive = passive;
        r.playlists = request.playlist_id.into_iter().collect();
        r.job.title = title;
        r.job.artist = request.artist.unwrap_or_default();
        r.job.requested_by = requested_by;
        self.enqueue(r)
    }

    /// Applies what a later request for the same link said, once the song exists. Until then
    /// `fetch` takes care of it.
    pub(crate) fn take_additions(self: &Arc<Self>, j: &Job) -> Result<()> {
        let (used, now, song, named) = {
            let r = lock(&j.rec);
            let JobKind::Import { request, .. } = &r.what else { return Ok(()) };
            (r.used.clone(), request.clone(), r.job.song_id.clone(), r.named)
        };
        let (Some(used), Some(song)) = (used, song.and_then(|s| self.library.get(&s))) else {
            return Ok(());
        };
        let wants = Said::of(&now);
        if used == wants {
            return Ok(());
        }
        self.change(j, true, |r| r.used = Some(wants.clone()));
        // What a person has confirmed is not up for the next request.
        if stages::review::answered(&self.library, &song.id) {
            return Ok(());
        }
        let lyrics = wants.lyrics.filter(|_| used.lyrics.is_none());
        // "Nobody" is an answer too.
        let artist = wants.artist.as_deref().unwrap_or(if named { "" } else { &song.artist });
        let title = wants.title.as_deref().unwrap_or(&song.title);
        if !(named
            && lyrics.is_none()
            && wants.lang.is_none()
            && self.same_name(&song.id, title, artist)?)
        {
            self.set_info(&song.id, title, artist, wants.lang, lyrics)?;
        }
        if named {
            self.name_settled(&song.id)?
        }
        // Lyrics that have not been searched yet are searched with the new name anyway.
        self.change(j, true, |r| {
            if r.stage(Stage::Lyrics).state == StageState::Pending {
                r.renamed = false
            }
        });
        Ok(())
    }

    /// Runs stages of an existing song again, plus those that depend on them.
    /// Asking for any model on a simple song makes it a full one, with everything that this
    /// includes.
    pub fn reprocess(
        self: &Arc<Self>,
        song_id: &str,
        stages: &[Stage],
        requested_by: Option<String>,
    ) -> Result<ImportJob> {
        if stages.is_empty() || stages.contains(&Stage::Fetch) {
            return Err(PipelineError::invalid("choose at least one stage other than fetch"));
        }
        let simple = self.library.require(song_id)?.mode == ImportMode::Simple;
        // Somebody wants it done again, perhaps with better models this time.
        self.library.save_work(song_id, stages::MODELS, &None::<crate::jobs::Answered>)?;
        if stages.contains(&Stage::Lyrics) {
            stages::review::forget_choice(&self.library, song_id)?
        }
        if simple && stages.iter().all(|s| SIMPLE.contains(s)) {
            return self.song_job(
                song_id,
                JobKind::Reprocess,
                ImportMode::Simple,
                &[stages, &[Stage::Package]].concat(),
                requested_by,
            );
        }
        let mut stages = stages.to_vec();
        // Without stems these could not run before.
        if stages.contains(&Stage::Separate) {
            let song = self.library.require(song_id)?;
            if stages::heard_in(&self.library, song_id)?.is_none() {
                stages.push(Stage::Transcribe)
            }
            if !song.readiness.melody {
                stages.push(Stage::Melody)
            }
        }
        let mut stages = with_dependents(&stages);
        if simple {
            stages.extend([
                Stage::Separate,
                Stage::Transcribe,
                Stage::Verify,
                Stage::Align,
                Stage::Melody,
            ])
        }
        self.song_job(song_id, JobKind::Reprocess, ImportMode::Full, &stages, requested_by)
    }
    /// Uses other lyrics and times them again. The melody stays.
    pub fn apply_lyrics(
        self: &Arc<Self>,
        song_id: &str,
        choice: LyricsChoice,
        requested_by: Option<String>,
    ) -> Result<ImportJob> {
        self.apply_lyrics_if(song_id, choice, requested_by, None)
    }
    /// [`Self::apply_lyrics`] for someone who has seen revision `expected` of the chart ("" if
    /// there was none). Fails with `conflict` if the chart has changed since. The job checks again
    /// before each write and fails the same way, so an edit made while it runs is kept.
    pub fn apply_lyrics_if(
        self: &Arc<Self>,
        song_id: &str,
        choice: LyricsChoice,
        requested_by: Option<String>,
        expected: Option<&str>,
    ) -> Result<ImportJob> {
        if let LyricsChoice::Text { text } = &choice {
            self.check_lyrics(text)?;
        }
        let mode = self.library.require(song_id)?.mode;
        self.library.check_revision(song_id, expected)?;
        self.song_job_if(
            song_id,
            JobKind::Lyrics { choice },
            mode,
            &[Stage::Lyrics, Stage::Verify, Stage::Align, Stage::Package],
            requested_by,
            expected,
        )
    }
    pub(crate) fn check_lyrics(&self, text: &str) -> Result<()> {
        if text.trim().is_empty() {
            return Err(PipelineError::invalid("no text"));
        }
        if text.len() > 512 * 1024 {
            return Err(PipelineError::invalid("text is too long"));
        }
        self.lyrics.parse(text, kara_core::LyricOrigin::User).map(drop)
    }
    /// Answers `ImportJob::needs_info`, or corrects the name of a finished song. `id` is a job or a
    /// song. Finds, checks and times the lyrics again; stems and melody stay. If the song is still
    /// being processed, its job does this at the end. With another language than before, the words
    /// are recognised again.
    pub fn set_info(
        self: &Arc<Self>,
        id: &str,
        title: &str,
        artist: &str,
        lang: Option<Lang>,
        lyrics: Option<String>,
    ) -> Result<ImportJob> {
        let (title, artist, lyrics) =
            (title.trim(), artist.trim(), lyrics.filter(|l| !l.trim().is_empty()));
        if title.is_empty() {
            return Err(PipelineError::invalid("no title"));
        }
        if title.chars().count().max(artist.chars().count()) > 300 {
            return Err(PipelineError::invalid("the name is too long"));
        }
        if let Some(l) = &lyrics {
            self.check_lyrics(l)?
        }
        let (song, by) = self.song_of(id)?;
        let lang = lang.filter(|l| *l != Lang::Unknown);
        let relisten = lang.is_some() && stages::heard_in(&self.library, &song)? != lang;
        let song = {
            let _one = lock(&self.naming);
            stages::name_by_user(&self.library, &song, title, lyrics, lang)?;
            self.library.update(&song, |s| {
                if s.title != title {
                    s.title_reading = None
                }
                if s.artist != artist {
                    s.artist_reading = None
                }
                (s.title, s.artist) = (title.into(), artist.into());
                if let Some(l) = lang {
                    s.lang = l
                }
            })?
        };
        self.emit(PipelineEvent::SongUpdated((*song).clone()));
        self.name_jobs(&song, None);
        for j in self.all() {
            let mut mine = false;
            self.change(&j, true, |r| {
                if !r.finished() && r.job.song_id.as_deref() == Some(&song.id) {
                    mine = true;
                    if !r.draft {
                        r.renamed = true;
                        r.relisten |= relisten
                    }
                }
            });
            if mine {
                return Ok(lock(&j.rec).job.clone());
            }
        }
        let mut again = BY_NAME.to_vec();
        if relisten {
            again.push(Stage::Transcribe)
        }
        self.song_job(&song.id, JobKind::Reprocess, song.mode, &again, by)
    }
    /// The user does not want to name the song. `id` is a job or a song.
    pub fn dismiss_info(&self, id: &str) -> Result<()> {
        if self.dismiss_name(id) {
            return Ok(());
        }
        let song = self.library.require(&self.song_of(id)?.0)?;
        self.name_jobs(&song, None);
        Ok(())
    }
    /// Closes `ImportJob::asks_name` without an answer. False if that was not open.
    pub fn dismiss_name(&self, id: &str) -> bool {
        let Ok(j) = self.job(id) else { return false };
        if lock(&j.rec).job.asks_name.is_none() {
            return false;
        }
        self.change(&j, true, |r| r.job.asks_name = None);
        true
    }
    /// Answers `ImportJob::asks_name`. The song may still be on its way; then `fetch` uses the
    /// answer when it is there. `None` if that question is not open.
    pub(crate) fn answer_name(
        self: &Arc<Self>,
        id: &str,
        title: &str,
        artist: &str,
        lang: Option<Lang>,
        lyrics: Option<&str>,
    ) -> Result<Option<ImportJob>> {
        let Ok(j) = self.job(id) else { return Ok(None) };
        let over = {
            let r = lock(&j.rec);
            r.finished() || r.job.asks_name.is_none()
        };
        if over {
            return Ok(None);
        }
        let (title, artist, lyrics) =
            (title.trim(), artist.trim(), lyrics.filter(|l| !l.trim().is_empty()));
        if title.is_empty() {
            return Err(PipelineError::invalid("no title"));
        }
        if title.chars().count().max(artist.chars().count()) > 300 {
            return Err(PipelineError::invalid("the name is too long"));
        }
        if let Some(l) = lyrics {
            self.check_lyrics(l)?
        }
        self.change(&j, true, |r| {
            r.named = true;
            (r.job.asks_name, r.job.title, r.job.artist) = (None, title.into(), artist.into());
            if let JobKind::Import { request, .. } = &mut r.what {
                (request.title, request.artist) = (Some(title.into()), Some(artist.into()));
                if lang.is_some() {
                    request.lang = lang
                }
                if let Some(l) = lyrics {
                    request.lyrics = Some(l.into())
                }
            }
        });
        self.take_additions(&j)?;
        Ok(Some(lock(&j.rec).job.clone()))
    }
    /// The song of a job or itself, and who asked for it.
    pub(crate) fn song_of(&self, id: &str) -> Result<(String, Option<String>)> {
        let Ok(j) = self.job(id) else {
            return self.library.require(id).map(|s| (s.id.clone(), None));
        };
        let (song, by) = {
            let r = lock(&j.rec);
            (r.job.song_id.clone(), r.job.requested_by.clone())
        };
        song.filter(|s| self.library.get(s).is_some())
            .map(|s| (s, by))
            .ok_or_else(|| PipelineError::new(ErrorCode::Conflict, "the song is not there yet"))
    }
    /// Shows the name of a song, and the question about it if there is one, on its jobs.
    pub(crate) fn name_jobs(&self, song: &Song, ask: Option<InfoRequest>) {
        for j in self.all() {
            let differs = {
                let r = lock(&j.rec);
                r.job.song_id.as_deref() == Some(&song.id)
                    && (r.job.title != song.title
                        || r.job.artist != song.artist
                        || r.job.needs_info != ask)
            };
            if differs {
                self.change(&j, true, |r| {
                    r.job.title = song.title.clone();
                    r.job.artist = song.artist.clone();
                    r.job.needs_info = ask.clone().filter(|_| !r.finished())
                })
            }
        }
        self.rename_review(song, ask.as_ref());
    }
    fn song_job(
        self: &Arc<Self>,
        song_id: &str,
        what: JobKind,
        mode: ImportMode,
        stages: &[Stage],
        requested_by: Option<String>,
    ) -> Result<ImportJob> {
        self.song_job_if(song_id, what, mode, stages, requested_by, None)
    }
    fn song_job_if(
        self: &Arc<Self>,
        song_id: &str,
        what: JobKind,
        mode: ImportMode,
        stages: &[Stage],
        requested_by: Option<String>,
        expected: Option<&str>,
    ) -> Result<ImportJob> {
        self.song_job_for(song_id, what, mode, stages, requested_by, expected, false)
    }
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn song_job_for(
        self: &Arc<Self>,
        song_id: &str,
        what: JobKind,
        mode: ImportMode,
        stages: &[Stage],
        requested_by: Option<String>,
        expected: Option<&str>,
        passive: bool,
    ) -> Result<ImportJob> {
        let song = self.library.require(song_id)?;
        if self.active_songs().iter().any(|s| s == song_id) {
            return Err(PipelineError::new(ErrorCode::Conflict, "this song is being processed"));
        }
        let mut r = JobRecord::new(what, mode, stages, now());
        r.expected = expected.map(String::from);
        r.passive = passive;
        r.job.temporary = song.temporary;
        r.job.song_id = Some(song.id.clone());
        r.job.title = song.title.clone();
        r.job.artist = song.artist.clone();
        r.job.requested_by = requested_by;
        r.song_ms = Some(song.duration_ms);
        r.answered =
            self.library.work::<Option<crate::jobs::Answered>>(song_id, stages::MODELS)?.flatten();
        self.enqueue(r)
    }
    pub(crate) fn enqueue(self: &Arc<Self>, r: JobRecord) -> Result<ImportJob> {
        // Not accepted unless it is on disk.
        self.store.save(&r)?;
        let job = r.job.clone();
        let j = self.register(r);
        self.emit(PipelineEvent::JobUpdated(job.clone()));
        self.start(j);
        Ok(job)
    }
    /// Lists a job that has nothing to do.
    pub(crate) fn keep_record(&self, r: JobRecord) -> Result<Arc<Job>> {
        self.store.save(&r)?;
        Ok(self.register(r))
    }
    pub(crate) fn next_number(&self) -> u64 {
        self.seq.fetch_add(1, Relaxed)
    }
    fn register(&self, r: JobRecord) -> Arc<Job> {
        let j = Arc::new(Job {
            id: r.job.id.clone(),
            rec: Mutex::new(r),
            cancel: CancellationToken::new(),
            waiting: Mutex::new(Wait::No),
            gpu_since: Default::default(),
            attended: Default::default(),
            emitted: Default::default(),
            task: Default::default(),
            seq: self.seq.fetch_add(1, Relaxed),
            place: Default::default(),
            held: Default::default(),
            resting: Default::default(),
            title: Default::default(),
            wake: Default::default(),
        });
        self.jobs.write().unwrap_or_else(|e| e.into_inner()).insert(j.id.clone(), j.clone());
        j
    }
    fn start(self: &Arc<Self>, j: Arc<Job>) {
        if lock(&j.rec).stage(Stage::Fetch).state == StageState::Pending {
            *lock(&j.place) = Some(self.download_turn(&j))
        }
        // Loading takes longer than reading, and the download gives it time.
        let read = {
            let r = lock(&j.rec);
            matches!(&r.what, JobKind::Import { request, .. } if request.title.is_none() && request.artist.is_none())
                && r.stage(Stage::Lyrics).state == StageState::Pending
        };
        if read {
            *lock(&j.title) = self.engine.expect_title()
        }
        let (p, job) = (self.clone(), j.clone());
        let h = tokio::spawn(async move {
            loop {
                // A panic in a stage must not leave the job "running" forever.
                let (p2, j2) = (p.clone(), job.clone());
                let r = tokio::spawn(async move { stages::run(&p2, &j2).await });
                let abort = AbortOnDrop(r.abort_handle());
                let r = r.await.unwrap_or_else(|e| {
                    Err(PipelineError::internal(format!("stage crashed: {e}")))
                });
                drop(abort);
                p.ask_at_end(&job).await;
                if p.finish(&job, r) {
                    p.leftover(&job);
                    break;
                }
            }
        });
        *lock(&j.task) = Some(h);
    }

    /// What the user has changed must not be lost because another part of the import failed.
    fn leftover(self: &Arc<Self>, j: &Job) {
        let (id, redo, by, passive, mode) = {
            let r = lock(&j.rec);
            if r.job.state != JobState::Failed || r.redo.is_empty() || r.draft {
                return;
            }
            (
                r.job.song_id.clone(),
                r.redo.clone(),
                r.job.requested_by.clone(),
                r.passive,
                r.job.mode,
            )
        };
        let Some(id) = id.filter(|s| self.library.get(s).is_some()) else { return };
        self.change(j, true, |r| r.redo.clear());
        if let Err(e) = self.song_job_for(&id, JobKind::Reprocess, mode, &redo, by, None, passive) {
            tracing::warn!(song = %id, error = %e, "cannot apply the answer")
        }
    }

    pub(crate) fn download_turn(&self, j: &Job) -> BoxFuture<'static, Turn> {
        let simple = lock(&j.rec).job.mode == ImportMode::Simple;
        let first = Self::rank(j);
        if simple { self.quick.take(first, j.seq) } else { self.downloads.take(first, j.seq) }
    }
    /// Somebody at the party waits for this song, while a list of songs for the library can take
    /// all night.
    fn rank(j: &Job) -> u8 {
        lock(&j.rec).job.for_room as u8
    }
    pub(crate) fn model_turn(&self, j: &Job) -> BoxFuture<'static, Turn> {
        if let Some((_, t)) = lock(&j.held).take() {
            return Box::pin(async move { t });
        }
        self.models.take(Self::rank(j), j.seq)
    }
    /// Between two steps that use models there is a short one that does not. Without this, the next
    /// song would start in the gap and this one would wait for all of it.
    pub(crate) fn keep_turn(&self, j: &Arc<Job>, turn: Turn) {
        const MOMENT: Duration = Duration::from_secs(8);
        if self.models.outranked(Self::rank(j), j.seq) {
            return;
        }
        let n = self.next_number();
        *lock(&j.held) = Some((n, turn));
        let j = j.clone();
        tokio::spawn(async move {
            tokio::time::sleep(MOMENT).await;
            let t = {
                let mut h = lock(&j.held);
                if h.as_ref().is_some_and(|h| h.0 == n) { h.take() } else { None }
            };
            drop(t)
        });
    }
    pub(crate) fn leave_turn(&self, j: &Job) {
        let t = lock(&j.held).take();
        drop(t)
    }

    /// False if there is more to do, because the job was extended at the last moment.
    fn finish(&self, j: &Job, r: Result<()>) -> bool {
        lock(&j.place).take();
        self.leave_turn(j);
        lock(&j.title).take();
        let song = lock(&j.rec).job.song_id.clone();
        let import = matches!(lock(&j.rec).what, JobKind::Import { .. });
        let playable =
            song.as_ref().and_then(|s| self.library.get(s)).is_some_and(|s| s.readiness.playable);
        let mut more = false;
        self.change(j, true, |r2| {
            if r.is_ok() {
                r2.follow_name()
            }
            more = r.is_ok() && r2.job.stages.iter().any(|s| s.state == StageState::Pending);
            if more {
                return;
            }
            r2.job.finished_at = Some(now());
            r2.job.eta_ms = None;
            (r2.asked, r2.job.needs_models, r2.job.asks_name) = (None, None, None);
            match &r {
                Ok(()) => {
                    r2.job.state = JobState::Done;
                    r2.job.progress = 1.0
                }
                Err(e) => {
                    r2.job.state =
                        if e.is_cancelled() { JobState::Cancelled } else { JobState::Failed };
                    if !e.is_cancelled() {
                        r2.job.error = Some(e.clone().into())
                    }
                    for s in &mut r2.job.stages {
                        if s.state == StageState::Running {
                            s.state = if e.is_cancelled() {
                                StageState::Pending
                            } else {
                                StageState::Failed
                            }
                        }
                    }
                }
            }
        });
        if more {
            return false;
        }
        if let Err(e) = &r {
            tracing::warn!(job = %j.id, error = %e, "import ended early");
            // Nothing to keep before the first playable version. Retry downloads again.
            if import
                && !playable
                && let Some(s) = song
            {
                let _ = self.library.delete(&s);
                self.change(j, true, |r| {
                    r.job.song_id = None;
                    r.stage_mut(Stage::Fetch).state = if r.job.state == JobState::Failed {
                        StageState::Failed
                    } else {
                        StageState::Pending
                    }
                });
            }
        }
        true
    }

    // ---- control ----
    pub fn list(&self) -> Vec<ImportJob> {
        let mut v: Vec<_> = self.all().iter().map(|j| lock(&j.rec).job.clone()).collect();
        v.sort_by(|a, b| b.created_at.total_cmp(&a.created_at).then_with(|| b.id.cmp(&a.id)));
        v
    }
    pub fn get(&self, id: &str) -> Result<ImportJob> {
        Ok(lock(&self.job(id)?.rec).job.clone())
    }
    /// Stops a job. A song that can already be played stays in the library.
    /// For a finished job, removes it from the list.
    pub fn cancel(&self, id: &str) -> Result<()> {
        let j = self.job(id)?;
        if lock(&j.rec).finished() {
            self.jobs.write().unwrap_or_else(|e| e.into_inner()).remove(id);
            self.store.remove(id);
        } else {
            j.cancel.cancel()
        }
        Ok(())
    }
    /// The playlists from `ImportRequest::playlist_id` that this import belongs to.
    pub fn playlists(&self, job: &str) -> Result<Vec<String>> {
        Ok(lock(&self.job(job)?.rec).playlists.clone())
    }
    /// Continues a failed, cancelled or incomplete job. Finished stages are not repeated.
    /// A job that waits for the network tries again at once.
    pub fn retry(self: &Arc<Self>, id: &str) -> Result<ImportJob> {
        self.retry_as(id, None)
    }
    /// [`Self::retry`], optionally in the other mode. That works for finished jobs as well.
    pub fn retry_as(self: &Arc<Self>, id: &str, mode: Option<ImportMode>) -> Result<ImportJob> {
        self.retry_limited(id, mode, None)
    }
    /// [`Self::retry_as`] with the longest song the person who asks may add; the rule may have
    /// changed since the first try.
    pub fn retry_limited(
        self: &Arc<Self>,
        id: &str,
        mode: Option<ImportMode>,
        max_minutes: Option<u32>,
    ) -> Result<ImportJob> {
        let j = self.job(id)?;
        let mut r = lock(&j.rec).clone();
        if let JobKind::Import { request, .. } = &mut r.what {
            request.max_minutes = max_minutes
        }
        if !r.finished() && j.wake() {
            return Ok(r.job);
        }
        if !r.finished() {
            return Err(PipelineError::new(ErrorCode::Conflict, "the job is still running"));
        }
        if let Some(s) = &r.job.song_id {
            if self.library.get(s).is_none() {
                return Err(PipelineError::not_found("song"));
            }
            if self.active_songs().contains(s) {
                return Err(PipelineError::new(
                    ErrorCode::Conflict,
                    "this song is being processed",
                ));
            }
        }
        if let Some(m) = mode.filter(|_| !r.draft) {
            r.set_mode(m)
        }
        r.interrupted = 0;
        r.forget_models();
        r.rewind();
        self.enqueue(r)
    }
    /// Answers `ImportJob::needs_models`. With `all`, also the same question of all other jobs, as
    /// far as the answer is possible there. A download covers exactly the items that were shown.
    pub fn answer_models(&self, id: &str, answer: ModelAnswer, all: bool) -> Result<ImportJob> {
        let j = self.job(id)?;
        let fits = |q: &ModelRequest| match answer {
            ModelAnswer::Download => true,
            ModelAnswer::UseInstalled => q.can_use_installed,
            ModelAnswer::LyricsOnly => q.can_skip,
        };
        let asked = |j: &Job| lock(&j.rec).job.needs_models.clone();
        let q = asked(&j).ok_or_else(|| {
            PipelineError::new(ErrorCode::Conflict, "this import does not wait for models")
        })?;
        if !fits(&q) {
            return Err(PipelineError::invalid("this answer is not possible for this song"));
        }
        let others = if all { self.all() } else { vec![] };
        for j in others.into_iter().filter(|o| o.id != j.id).chain([j.clone()]) {
            let Some(q) = asked(&j).filter(fits) else { continue };
            if answer == ModelAnswer::Download {
                self.engine.permit(&q.items.iter().map(|i| i.id.clone()).collect::<Vec<_>>())
            } else {
                // Also for later work on the song.
                let mut known = lock(&j.rec)
                    .answered
                    .clone()
                    .filter(|a| a.answer == answer)
                    .unwrap_or(crate::jobs::Answered { answer, models: vec![] });
                for i in q.items {
                    if !known.models.contains(&i.id) {
                        known.models.push(i.id)
                    }
                }
                let song =
                    lock(&j.rec).job.song_id.clone().filter(|s| self.library.get(s).is_some());
                if let Some(s) = song {
                    self.library.save_work(&s, stages::MODELS, &known)?
                }
                self.change(&j, true, |r| {
                    r.models = Some(answer);
                    r.answered = Some(known)
                })
            }
            j.wake.notify_one();
        }
        Ok(lock(&j.rec).job.clone())
    }
    /// Turns a one-off song into a normal one.
    pub fn keep_song(&self, song_id: &str) -> Result<Arc<Song>> {
        let s = self.library.update(song_id, |s| s.temporary = false)?;
        for j in self.all() {
            let mine = {
                let r = lock(&j.rec);
                r.job.temporary && r.job.song_id.as_deref() == Some(song_id)
            };
            if mine {
                self.change(&j, true, |r| r.job.temporary = false)
            }
        }
        self.emit(PipelineEvent::SongUpdated((*s).clone()));
        Ok(s)
    }
    /// Deletes one-off songs that have not been added or sung for `max_age`. The caller lists the
    /// songs that are still in a queue; songs with a running job are left alone. Returns the ids
    /// that were deleted.
    pub async fn remove_temporary(&self, in_use: &[String], max_age: Duration) -> Vec<String> {
        let (active, limit) = (self.active_songs(), now() - max_age.as_millis() as f64);
        let mut gone = vec![];
        for s in self.library.temporary() {
            if in_use.contains(&s.id)
                || active.contains(&s.id)
                || s.added_at.max(s.last_played_at.unwrap_or(0.0)) > limit
            {
                continue;
            }
            match self.delete_song(&s.id).await {
                Ok(()) => gone.push(s.id.clone()),
                Err(e) => {
                    tracing::warn!(song = %s.id, error = %e, "a one-off song remains for now")
                }
            }
        }
        gone
    }
    /// Deletes a song and stops its jobs.
    pub async fn delete_song(&self, song_id: &str) -> Result<()> {
        for j in self.all() {
            let mine = {
                let r = lock(&j.rec);
                !r.finished() && r.job.song_id.as_deref() == Some(song_id)
            };
            if !mine {
                continue;
            }
            j.cancel.cancel();
            let h = lock(&j.task).take();
            if let Some(h) = h {
                let _ = tokio::time::timeout(Duration::from_secs(45), h).await;
            }
        }
        let (lib, id) = (self.library.clone(), song_id.to_string());
        // A cancelled import may have removed it already.
        match tokio::task::spawn_blocking(move || lib.delete(&id))
            .await
            .map_err(|e| PipelineError::internal(e.to_string()))?
        {
            Err(e) if e.code != ErrorCode::NotFound => return Err(e),
            _ => {}
        }
        self.emit(PipelineEvent::SongRemoved(song_id.into()));
        Ok(())
    }
    /// Stops all work without changing the jobs; the next [`Pipeline::open`] continues them.
    pub async fn shutdown(&self) {
        for j in self.all() {
            let h = lock(&j.task).take();
            if let Some(h) = h {
                h.abort();
                let _ = h.await;
            }
            let mut r = lock(&j.rec);
            if !r.finished() {
                r.closed = true;
                if let Err(e) = self.store.save(&r) {
                    tracing::warn!(job = %j.id, error = %e, "cannot save the job")
                }
            }
        }
    }

    pub(crate) fn upload(&self, id: &str) -> Result<PathBuf> {
        (self.uploads)(id).filter(|p| p.is_file()).ok_or_else(|| PipelineError::not_found("upload"))
    }
    pub(crate) fn all(&self) -> Vec<Arc<Job>> {
        self.jobs.read().unwrap_or_else(|e| e.into_inner()).values().cloned().collect()
    }
    pub(crate) fn job(&self, id: &str) -> Result<Arc<Job>> {
        self.jobs
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(id)
            .cloned()
            .ok_or_else(|| PipelineError::not_found("import"))
    }
    /// Songs with an unfinished job.
    pub fn active_songs(&self) -> Vec<String> {
        self.all()
            .iter()
            .filter_map(|j| {
                let r = lock(&j.rec);
                if r.finished() { None } else { r.job.song_id.clone() }
            })
            .collect()
    }

    /// Removes folders of imports that ended before there was a song and that no job will continue.
    fn sweep(&self) {
        let active = self.active_songs();
        for p in self.library.problems() {
            // Only folders with nothing but our own unfinished files; never something a user put
            // there.
            if p.kind != crate::ProblemKind::Incomplete
                || active.contains(&p.song_id)
                || uuid::Uuid::parse_str(&p.song_id).is_err()
            {
                continue;
            }
            let Ok(dir) = self.library.dir(&p.song_id) else { continue };
            let known = std::fs::read_dir(&dir)
                .map(|r| {
                    r.flatten().all(|e| {
                        let n = e.file_name().to_string_lossy().into_owned();
                        n == crate::library::WORK
                            || n.starts_with("original")
                            || n.starts_with("video")
                            || n.starts_with("cover")
                            || n.ends_with(".part")
                            || n.ends_with(".tmp")
                    })
                })
                .unwrap_or(false);
            if known {
                let _ = self.library.delete(&p.song_id);
            }
        }
    }

    // ---- progress ----
    /// Changes the record and tells everyone. `persist` writes it to disk and skips the rate limit.
    pub(crate) fn change(&self, j: &Job, persist: bool, f: impl FnOnce(&mut JobRecord)) {
        let (rec, send) = {
            let mut r = lock(&j.rec);
            f(&mut r);
            if !r.finished() {
                let wait = *lock(&j.waiting);
                // While downloading, the stage shows the download. That is not progress on the
                // song.
                let (p, eta) = match wait {
                    Wait::Download(s) => {
                        let mut st = r.job.stages.clone();
                        for x in st.iter_mut().filter(|x| x.stage == s) {
                            x.progress = 0.0
                        }
                        (self.eta.overall(&st, r.song_ms).0, None)
                    }
                    _ => self.eta.overall(&r.job.stages, r.song_ms),
                };
                // A new estimate must not move the bar backwards.
                r.job.progress = p.max(r.job.progress).min(0.999);
                r.job.eta_ms = eta;
                let busy = r.job.stages.iter().any(|s| s.state == StageState::Running);
                r.job.state = match wait {
                    Wait::Gpu(_) => JobState::WaitingForGpu,
                    Wait::Download(_) => JobState::DownloadingModel,
                    Wait::Models => JobState::WaitingForModels,
                    Wait::Turn if !busy => JobState::Queued,
                    _ if busy => JobState::Running,
                    _ => r.job.state,
                };
            }
            if r.job.state != JobState::WaitingForGpu {
                r.job.gpu = None
            }
            let mut last = lock(&j.emitted);
            let send = persist || last.is_none_or(|t| t.elapsed() >= Duration::from_millis(200));
            if send {
                *last = Some(Instant::now())
            }
            // Saved under the lock, so an older state never overwrites a newer one.
            if persist && let Err(e) = self.store.save(&r) {
                tracing::error!(job = %j.id, error = %e, "cannot save the job")
            }
            (r.job.clone(), send)
        };
        if send {
            self.emit(PipelineEvent::JobUpdated(rec))
        }
    }

    /// Context for one engine call. The returned clock leaves out waiting and preparation.
    pub(crate) fn task(self: &Arc<Self>, j: &Arc<Job>, stage: Stage) -> (TaskCtx, Clock) {
        let clock = Clock::default();
        let (p, job, c) = (Arc::downgrade(self), j.clone(), clock.clone());
        let ctx = TaskCtx::new(j.cancel.child_token(), move |e| {
            let Some(p) = p.upgrade() else { return };
            c.touch();
            match e {
                TaskEvent::WaitingForGpu { needed_mb, free_mb, smaller } => {
                    c.pause();
                    p.wait_for_gpu(&job, stage, needed_mb, free_mb, smaller);
                }
                TaskEvent::GpuAcquired => {
                    c.resume();
                    p.clear_wait(&job, stage);
                    p.change(&job, true, |_| {})
                }
                TaskEvent::Preparing { step, value } => {
                    c.pause();
                    tracing::debug!(job = %job.id, step, value, "preparing");
                    // Loading the model follows; it reports nothing.
                    let done = value >= 1.0;
                    let next = if done { Wait::No } else { Wait::Download(stage) };
                    let changed = std::mem::replace(&mut *lock(&job.waiting), next) != next;
                    p.change(&job, changed, |r| {
                        let s = r.stage_mut(stage);
                        s.progress = if done { 0.0 } else { value };
                        s.done = None;
                        s.total = None
                    });
                }
                TaskEvent::Progress { value, done, total } => {
                    c.resume();
                    p.clear_wait(&job, stage);
                    p.change(&job, false, |r| {
                        let s = r.stage_mut(stage);
                        s.progress = value;
                        s.done = done;
                        s.total = total
                    });
                }
            }
        });
        (ctx, clock)
    }
    /// Ends the wait of one stage. The lyrics search runs at the same time and must not end that of
    /// another.
    pub(crate) fn clear_wait(&self, j: &Job, s: Stage) {
        let mut w = lock(&j.waiting);
        if matches!(*w, Wait::Gpu(x) | Wait::Download(x) if x == s) {
            *w = Wait::No
        }
        lock(&j.gpu_since).take_if(|g| g.0 == s);
    }
    /// Returns when a stage has reported nothing for far too long.
    pub(crate) async fn hung(&self, j: &Job, clock: &Clock) {
        loop {
            let limit = Duration::from_millis(self.patience_ms.load(Relaxed));
            tokio::time::sleep(limit / 20).await;
            let limit = match *lock(&j.waiting) {
                // Another program may use the GPU for hours.
                Wait::Gpu(_) => {
                    clock.touch();
                    continue;
                }
                // Installing the Python environment reports little on a slow connection.
                Wait::Download(_) => limit * 4,
                _ => limit,
            };
            if lock(&clock.0).2.elapsed() > limit {
                return;
            }
        }
    }
    /// Returns when a stage waits for the GPU with models that were replaced after `chosen` was
    /// subscribed.
    pub(crate) async fn outdated(&self, j: &Job, s: Stage, chosen: &mut watch::Receiver<()>) {
        if chosen.changed().await.is_err() {
            return std::future::pending().await;
        }
        while *lock(&j.waiting) != Wait::Gpu(s) {
            tokio::time::sleep(Duration::from_millis(if cfg!(test) { 5 } else { 500 })).await
        }
    }
    pub(crate) fn chosen(&self) -> watch::Receiver<()> {
        self.chosen.subscribe()
    }
    /// The memory is measured every few seconds. Only what changes the text on the screen is sent.
    fn wait_for_gpu(&self, j: &Job, s: Stage, needed_mb: u32, free_mb: u32, smaller: bool) {
        let since = {
            let mut g = lock(&j.gpu_since);
            if g.is_none_or(|g| g.0 != s) {
                *g = Some((s, Instant::now()))
            }
            g.map(|g| g.1.elapsed()).unwrap_or_default()
        };
        let now = GpuWait { needed_mb, free_mb, try_smaller: smaller && since >= LONG_WAIT };
        let new = std::mem::replace(&mut *lock(&j.waiting), Wait::Gpu(s)) != Wait::Gpu(s);
        let same = !new && lock(&j.rec).job.gpu.as_ref().is_some_and(|g| g.looks_like(&now));
        if !same {
            self.change(j, true, |r| r.job.gpu = Some(now))
        }
    }
    pub(crate) fn wait(&self, j: &Job, w: Wait) {
        let old = std::mem::replace(&mut *lock(&j.waiting), w);
        if old != w {
            self.change(j, true, |_| {})
        }
    }

    // ---- edits ----
    /// Stores an edited chart and updates what depends on it.
    pub fn save_chart(&self, chart: Chart) -> Result<Arc<Song>> {
        self.save_chart_if(chart, None).map(|r| r.0)
    }
    /// [`Self::save_chart`] for an editor that opened revision `expected` (see
    /// [`Library::chart_revision`]). Fails with `conflict` if the chart has changed since. Returns
    /// the new revision.
    pub fn save_chart_if(
        &self,
        chart: Chart,
        expected: Option<&str>,
    ) -> Result<(Arc<Song>, String)> {
        let old = self.library.chart(&chart.song_id).ok();
        let revision = self.library.save_chart_if(&chart, expected)?;
        if let Some(o) = &old {
            stages::note_readings(&self.library, o, &chart)?
        }
        if old.is_none_or(|o| o.lines != chart.lines || o.notes != chart.notes) {
            stages::note_edit(&self.library, &chart.song_id)?
        }
        // The editor may have added what was missing, such as times tapped by hand, or removed it.
        self.library.update(&chart.song_id, |s| {
            let r = &mut s.readiness;
            (r.lyrics, r.timing, r.melody) =
                (!chart.lines.is_empty(), crate::post::is_timed(&chart), !chart.notes.is_empty());
        })?;
        Ok((self.refresh(&chart.song_id, None)?, revision))
    }
    /// Moves all lyrics and notes; the stored times stay unchanged.
    pub fn set_offset(&self, song_id: &str, offset_ms: i32) -> Result<Chart> {
        let mut c = self.library.chart(song_id)?;
        c.offset_ms = offset_ms;
        self.library.save_chart(&c)?;
        self.emit(PipelineEvent::SongUpdated((*self.library.require(song_id)?).clone()));
        Ok(c)
    }
    /// Decides one disagreement between the source and the model.
    pub fn resolve_conflict(
        &self,
        song_id: &str,
        conflict_id: &str,
        use_heard: bool,
    ) -> Result<Vec<LyricConflict>> {
        self.resolve_conflict_if(song_id, conflict_id, use_heard, None).map(|r| r.0)
    }
    /// [`Self::resolve_conflict`] for someone who has seen revision `expected` of the chart. Fails
    /// with `conflict` and writes nothing if the chart has changed since. Returns the new revision
    /// as well.
    pub fn resolve_conflict_if(
        &self,
        song_id: &str,
        conflict_id: &str,
        use_heard: bool,
        expected: Option<&str>,
    ) -> Result<(Vec<LyricConflict>, String)> {
        let _one = lock(&self.resolving);
        let song = self.library.require(song_id)?;
        let mut all = self.library.conflicts(song_id)?;
        let c = all
            .iter_mut()
            .find(|c| c.id == conflict_id)
            .ok_or_else(|| PipelineError::not_found("conflict"))?;
        let (mut chart, seen) = self.library.chart_revision(song_id)?;
        if expected.is_some_and(|e| e != seen) {
            return Err(PipelineError::new(
                ErrorCode::Conflict,
                "someone else has changed this chart",
            ));
        }
        // The line may have been edited away since; the decision is recorded all the same.
        if let Some(l) = chart.lines.iter_mut().find(|l| l.id == c.line_id) {
            let text: String = l.tokens.iter().map(|t| t.text.as_str()).collect();
            let (new, old) = if use_heard {
                (&c.heard_text, &c.source_text)
            } else {
                (&c.source_text, &c.heard_text)
            };
            // The conflict may cover only part of the line.
            let next = if old.is_empty() || text.trim() == old.trim() {
                new.clone()
            } else if text.contains(old.as_str()) {
                text.replacen(old.as_str(), new, 1)
            } else if text.contains(new.as_str()) {
                text.clone()
            } else {
                new.clone()
            };
            if next.trim() != text.trim() {
                self.lyrics.retext(l, &next, song.lang)
            }
            l.confidence = 1.0;
        }
        c.use_heard = use_heard;
        c.resolved = true;
        chart.lines.retain(|l| !l.tokens.is_empty());
        for n in &mut chart.notes {
            n.line = None;
            n.token = None
        }
        chart.notes = crate::post::map_voices(&chart.lines, std::mem::take(&mut chart.notes));
        crate::post::tidy(&mut chart, song.duration_ms);
        let revision = self.library.save_chart_if(&chart, Some(&seen))?;
        stages::note_edit(&self.library, song_id)?;
        self.library.save_conflicts(song_id, &all)?;
        self.refresh(song_id, Some(all.iter().filter(|c| !c.resolved).count() as u32))?;
        Ok((all, revision))
    }
    fn refresh(&self, song_id: &str, conflicts: Option<u32>) -> Result<Arc<Song>> {
        let chart = self.library.chart(song_id)?;
        let song = self.library.update(song_id, |s| {
            stages::derive(s, &chart);
            if let Some(n) = conflicts {
                s.quality.conflicts = n;
                if n == 0 {
                    s.quality.needs_review = false
                }
            }
        })?;
        self.emit(PipelineEvent::SongUpdated((*song).clone()));
        Ok(song)
    }
}

impl Job {
    /// Ends a wait for the network. False if there is none.
    fn wake(&self) -> bool {
        let r = self.resting.load(Relaxed);
        if r {
            self.wake.notify_one()
        }
        r
    }
}

struct AbortOnDrop(tokio::task::AbortHandle);
impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort()
    }
}

/// Measures working time, and how long ago something last happened.
#[derive(Clone)]
pub(crate) struct Clock(Arc<Mutex<(Duration, Option<Instant>, Instant)>>);
impl Default for Clock {
    fn default() -> Self {
        Self(Arc::new(Mutex::new((Duration::ZERO, Some(Instant::now()), Instant::now()))))
    }
}
impl Clock {
    fn touch(&self) {
        lock(&self.0).2 = Instant::now()
    }
    fn pause(&self) {
        let mut c = lock(&self.0);
        if let Some(t) = c.1.take() {
            c.0 += t.elapsed()
        }
    }
    fn resume(&self) {
        lock(&self.0).1.get_or_insert_with(Instant::now);
    }
    pub(crate) fn ms(&self) -> f32 {
        let c = lock(&self.0);
        (c.0 + c.1.map(|t| t.elapsed()).unwrap_or_default()).as_secs_f32() * 1000.0
    }
}

pub(crate) fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as f64).unwrap_or(0.0)
}
pub(crate) fn lock<T: ?Sized>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
pub(crate) fn fresh_song_id() -> String {
    new_id()
}
pub(crate) fn api_error(e: &PipelineError) -> ApiError {
    e.clone().into()
}

/// Finds the file in `<dir>/<upload id>/`, or `<dir>/<upload id>.<extension>`.
pub fn uploads_in(dir: impl AsRef<Path>) -> UploadResolver {
    let dir = dir.as_ref().to_path_buf();
    Arc::new(move |id| {
        if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            return None;
        }
        let folder = dir.join(id);
        if folder.is_dir() {
            return std::fs::read_dir(folder)
                .ok()?
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.is_file() && p.extension().is_none_or(|x| x != "part"))
                .max_by_key(|p| p.metadata().map_or(0, |m| m.len()));
        }
        std::fs::read_dir(&dir)
            .ok()?
            .flatten()
            .map(|e| e.path())
            .find(|p| p.is_file() && p.file_stem().is_some_and(|s| s == id))
    })
}
