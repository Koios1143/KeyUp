//! Import, online search and model management. The three share the same tools, download cache and
//! model folder.
use super::downloads;
use crate::{
    config::ServerConfig,
    model_folder::{self, FolderCheck, FolderInfo, Moving, Places, Stop},
    services::*,
};
use async_trait::async_trait;
use kara_core::*;
use kara_media::{
    MediaCache, Tool, Tools,
    tools::{ToolProgress, ToolState},
};
use kara_ml::{
    ModelStore, Router, TaskCtx, TaskEvent,
    models::ModelSpec,
    worker::{WorkerEnv, WorkerPaths, accelerator_for},
};
use kara_pipeline::{
    Library, LyricsChoice, Pipeline, PipelineConfig, PipelineError, PipelineEvent, Stack,
    adapters::{Lyrics, Media, MediaTools},
    archive::{self, Control},
    uploads_in,
};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex, RwLock},
    time::{Duration, Instant},
};
use tokio::sync::broadcast::{self, error::RecvError};
use tokio_util::sync::CancellationToken;

/// Upper limit of the download cache. A song's files are deleted once its import finishes, so what
/// remains is mostly from failed jobs.
const CACHE_MAX: u64 = 5 << 30;
const DAY: Duration = Duration::from_secs(86_400);

type Res<T> = Result<T, PipelineError>;
/// Free space required when installing the Python environment, same as `WorkerEnv::ensure`.
const PYTHON_SPACE: u64 = 9 << 30;
fn folder_bytes(p: &std::path::Path) -> u64 {
    std::fs::read_dir(p)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| match e.file_type() {
            Ok(t) if t.is_dir() => folder_bytes(&e.path()),
            Ok(t) if t.is_file() => e.metadata().map_or(0, |m| m.len()),
            _ => 0,
        })
        .sum()
}
fn ml(e: kara_ml::MlError) -> ApiError {
    ApiError::new(e.code(), e.to_string())
}

/// The update status of one tool.
#[derive(Clone, Default)]
struct ToolWork {
    now: Option<ToolUpdate>,
    latest: Option<String>,
    error: Option<ApiError>,
}
#[derive(Default)]
struct EnvWork {
    progress: Option<f32>,
    error: Option<ErrorCode>,
    cancel: CancellationToken,
}
/// What works in the folder of the models. Replaced as a whole when they are moved.
struct Core {
    places: Places,
    models: Arc<ModelStore>,
    /// The same folder that imports use; installation only starts from here.
    env: Arc<WorkerEnv>,
    engine: Arc<Router>,
}
impl Core {
    fn new(places: Places, models: Arc<ModelStore>, engine: Arc<Router>, tools: &Tools) -> Self {
        let accel = accelerator_for(&engine.hardware().gpus, engine.tier());
        let tools = Arc::new(MediaTools(tools.clone()));
        let env = Arc::new(WorkerEnv::new(paths(&places), tools, accel));
        Self { places, models, env, engine }
    }
    fn downloading(&self) -> bool {
        self.models.list().iter().any(|m| m.state == ModelState::Downloading)
    }
}
fn paths(p: &Places) -> WorkerPaths {
    WorkerPaths::new(p.data(), &p.models).runtime_in(&p.runtime)
}
#[derive(Default)]
struct FolderWork {
    now: Option<Moving>,
    error: Option<ApiError>,
    cancel: CancellationToken,
}
pub struct Importer {
    me: std::sync::Weak<Self>,
    data_dir: PathBuf,
    media: Arc<Media>,
    cache: MediaCache,
    pruned: Mutex<Instant>,
    core: RwLock<Arc<Core>>,
    folder_work: Mutex<FolderWork>,
    tools: Tools,
    tool_work: Arc<Mutex<HashMap<Tool, ToolWork>>>,
    env_work: Arc<Mutex<EnvWork>>,
    settings: RwLock<AppSettings>,
    pipeline: RwLock<Arc<Pipeline>>,
    on_air: RwLock<Option<kara_pipeline::OnAir>>,
    /// Only one switch of the library or model folder at a time.
    switching: tokio::sync::Mutex<()>,
    events: broadcast::Sender<ImportEvent>,
}
impl Importer {
    pub async fn open(cfg: &ServerConfig, s: &AppSettings) -> Res<Arc<Self>> {
        let data = &cfg.data_dir;
        let cache = MediaCache::open(data.join("cache"))?;
        // Cleanup is only safe when nothing is importing, so it runs before the pipeline starts.
        prune(&cache).await;
        let places = Places::of(cfg);
        let Stack { media, models, engine, pipeline, tools, .. } =
            Stack::open_at(paths(&places), s).await?;
        let events = broadcast::channel(1024).0;
        forward(&pipeline, &events);
        let core = Core::new(places, models, engine, &tools);
        Ok(Arc::new_cyclic(|me| Self {
            me: me.clone(),
            data_dir: data.clone(),
            media,
            cache,
            pruned: Mutex::new(Instant::now()),
            core: RwLock::new(Arc::new(core)),
            folder_work: Default::default(),
            tools,
            tool_work: Default::default(),
            env_work: Default::default(),
            settings: RwLock::new(s.clone()),
            on_air: RwLock::new(None),
            pipeline: RwLock::new(pipeline),
            switching: Default::default(),
            events,
        }))
    }
    fn now(&self) -> Arc<Pipeline> {
        self.pipeline.read().unwrap_or_else(|e| e.into_inner()).clone()
    }
    fn core(&self) -> Arc<Core> {
        self.core.read().unwrap_or_else(|e| e.into_inner()).clone()
    }
    fn settings(&self) -> AppSettings {
        self.settings.read().unwrap_or_else(|e| e.into_inner()).clone()
    }
    /// Models and download tools are kept, so a model being downloaded is not interrupted.
    async fn start(&self, s: &AppSettings) -> Res<Arc<Pipeline>> {
        let (root, data) = (PathBuf::from(&s.library_path), &self.data_dir);
        let library = tokio::task::spawn_blocking(move || Library::open(root))
            .await
            .map_err(|e| PipelineError::internal(e.to_string()))??;
        let cfg = PipelineConfig {
            data_dir: data.clone(),
            import: s.import_plan(),
            parallel: s.models.parallel_jobs,
            uploads: uploads_in(data.join("uploads")),
        };
        let p = Pipeline::open(
            cfg,
            library,
            self.media.clone(),
            Arc::new(Lyrics::new(data.join("cache/lyrics"))),
            self.core().engine.clone(),
        )?;
        forward(&p, &self.events);
        if let Some(f) = self.on_air.read().unwrap_or_else(|e| e.into_inner()).clone() {
            p.watch_songs(f);
        }
        Ok(p)
    }
    /// Operates on a song package on a background thread. The import program does not yet know
    /// songs put into the folder after the server started, so rescan first.
    async fn on_song<T: Send + 'static>(
        &self,
        id: &str,
        f: impl FnOnce(&Pipeline, &str) -> Res<T> + Send + 'static,
    ) -> SvcResult<T> {
        let (p, id) = (self.now(), id.to_string());
        let r = tokio::task::spawn_blocking(move || {
            if p.library().get(&id).is_none() {
                p.library().rescan()?;
            }
            f(&p, &id)
        })
        .await;
        Ok(r.map_err(|e| ApiError::new(ErrorCode::Internal, e.to_string()))??)
    }
    /// Switching library folders: stops the current work and continues in the new folder.
    async fn switch_library(&self) {
        let _one = self.switching.lock().await;
        let s = self.settings();
        let old = self.now();
        if old.library().root() == std::path::Path::new(&s.library_path) {
            return;
        }
        old.shutdown().await;
        match self.start(&s).await {
            Ok(p) => *self.pipeline.write().unwrap_or_else(|e| e.into_inner()) = p,
            Err(e) => tracing::error!("cannot start imports in the new library folder: {e}"),
        }
    }
}
/// Moving the models.
impl Importer {
    fn folder_work(&self) -> std::sync::MutexGuard<'_, FolderWork> {
        self.folder_work.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// Files must not appear or go away while they are being moved.
    fn settled(&self) -> SvcResult<()> {
        match self.folder_work().now {
            Some(_) => Err(ApiError::new(ErrorCode::Conflict, "the models are being moved")),
            None => Ok(()),
        }
    }
    /// The old folder stays complete and in use until everything is in the new one.
    async fn relocate(&self, to: Places, cancel: CancellationToken) -> Result<(), Stop> {
        let old = self.core();
        let mut undo = Undo(to.clone(), vec![], false);
        self.copy(&old.places, &to, &mut undo, &cancel).await?;
        let _one = self.switching.lock().await;
        self.now().shutdown().await;
        old.engine.shutdown().await;
        // What was downloaded or changed in the meantime.
        let mut r = self.copy(&old.places, &to, &mut undo, &cancel).await;
        if r.is_ok() {
            r = self.enter(to.clone()).await.map_err(Stop::Failed);
        }
        // Continues the imports, also when it did not work.
        let s = self.settings();
        match self.start(&s).await {
            Ok(p) => *self.pipeline.write().unwrap_or_else(|e| e.into_inner()) = p,
            Err(e) => tracing::error!("cannot continue the imports: {e}"),
        }
        r?;
        undo.2 = true;
        drop(_one);
        if let Some(m) = &mut self.folder_work().now {
            (m.progress, m.cleaning) = (1.0, true);
        }
        let from = old.places.clone();
        drop(old);
        let left = tokio::task::spawn_blocking(move || {
            model_folder::clean(&from, &to, &CancellationToken::new())
        });
        match left.await {
            Ok(0) => {}
            left => tracing::warn!(?left, "some of the old model files could not be deleted"),
        }
        Ok(())
    }
    async fn copy(
        &self,
        from: &Places,
        to: &Places,
        undo: &mut Undo,
        cancel: &CancellationToken,
    ) -> Result<(), Stop> {
        let Some(me) = self.me.upgrade() else { return Err(Stop::Cancelled) };
        let (from, to, cancel) = (from.clone(), to.clone(), cancel.clone());
        let r = tokio::task::spawn_blocking(move || {
            let mut made = vec![];
            let r = model_folder::copy(&from, &to, &mut made, &cancel, &|p| {
                if let Some(m) = &mut me.folder_work().now {
                    m.progress = m.progress.max(p.min(1.0));
                }
            });
            (r, made)
        })
        .await;
        let (r, made) =
            r.map_err(|e| Stop::Failed(ApiError::new(ErrorCode::Internal, e.to_string())))?;
        undo.1.extend(made);
        r
    }
    async fn enter(&self, to: Places) -> SvcResult<()> {
        let (models, engine) = Stack::engines(paths(&to), &self.settings(), &self.tools).await?;
        to.save().map_err(|e| ApiError::new(ErrorCode::Internal, e.to_string()))?;
        let core = Core::new(to, models, engine, &self.tools);
        *self.core.write().unwrap_or_else(|e| e.into_inner()) = Arc::new(core);
        Ok(())
    }
}
/// Removes the copies unless they are in use by now.
struct Undo(Places, Vec<PathBuf>, bool);
impl Drop for Undo {
    fn drop(&mut self) {
        if !self.2 {
            let (to, made) = (self.0.clone(), std::mem::take(&mut self.1));
            // Not awaited: with many files this takes a while.
            tokio::task::spawn_blocking(move || model_folder::undo(&to, &made));
        }
    }
}
async fn prune(cache: &MediaCache) {
    let c = cache.clone();
    if let Ok(n) = tokio::task::spawn_blocking(move || c.prune(CACHE_MAX)).await
        && n > 0
    {
        tracing::info!("freed {} MB of the download cache", n >> 20);
    }
}
fn forward(p: &Pipeline, events: &broadcast::Sender<ImportEvent>) {
    let (mut rx, out) = (p.subscribe(), events.clone());
    tokio::spawn(async move {
        loop {
            let e = match rx.recv().await {
                Ok(PipelineEvent::JobUpdated(j)) => ImportEvent::Job(Box::new(j)),
                Ok(PipelineEvent::SongUpdated(s) | PipelineEvent::SongReady { song: s, .. }) => {
                    ImportEvent::SongChanged(s.id)
                }
                Ok(PipelineEvent::SongRemoved(id)) => ImportEvent::SongChanged(id),
                Err(RecvError::Lagged(_)) => continue,
                Err(RecvError::Closed) => return,
            };
            let _ = out.send(e);
        }
    });
}

#[async_trait]
impl ImportService for Importer {
    async fn submit(&self, req: ImportRequest, by: Option<Id>) -> SvcResult<ImportJob> {
        // While the folders are switched there is nobody to work on it.
        let _one = self.switching.lock().await;
        Ok(self.now().submit(req, by)?)
    }
    async fn jobs(&self) -> Vec<ImportJob> {
        self.now().list()
    }
    async fn cancel(&self, id: &str) -> SvcResult<()> {
        Ok(self.now().cancel(id)?)
    }
    async fn retry(&self, id: &str, how: RetryAs) -> SvcResult<ImportJob> {
        Ok(self.now().retry_limited(id, how.mode, how.max_minutes)?)
    }
    async fn set_info(&self, id: &str, info: Option<SongInfo>) -> SvcResult<ImportJob> {
        let (p, i) = (self.now(), id.to_string());
        tokio::task::spawn_blocking(move || match info {
            Some(s) => Ok(p.answer_info(&i, &s.title, &s.artist, s.lang, s.lyrics)?),
            None if p.dismiss_name(&i) => Ok(p.get(&i)?),
            None => {
                p.dismiss_info(&i)?;
                if p.review(&i).is_some() {
                    return Ok(p.confirm(&i, ConfirmRequest::default())?);
                }
                p.list()
                    .into_iter()
                    .rev()
                    .find(|j| j.id == i || j.song_id.as_deref() == Some(&i))
                    .ok_or_else(|| ApiError::new(ErrorCode::NotFound, "job not found"))
            }
        })
        .await
        .map_err(|e| ApiError::new(ErrorCode::Internal, e.to_string()))?
    }
    async fn confirm(&self, id: &str, c: ConfirmRequest) -> SvcResult<ImportJob> {
        let (p, i) = (self.now(), id.to_string());
        Ok(tokio::task::spawn_blocking(move || p.confirm(&i, c))
            .await
            .map_err(|e| ApiError::new(ErrorCode::Internal, e.to_string()))??)
    }
    async fn accept_song(&self, song: &str, title: &str, artist: &str) -> Option<SvcResult<()>> {
        let (t, a) = (title.to_string(), artist.to_string());
        Some(self.on_song(song, move |p, id| p.accept(id, &t, &a)).await)
    }
    async fn search_lyrics(&self, id: &str, s: LyricSearch) -> SvcResult<LyricSearchResult> {
        Ok(self.now().search_lyrics(id, s).await?)
    }
    async fn review_song(&self, song: &str) -> SvcResult<SongFix> {
        let p = self.now();
        self.on_song(song, move |_, id| p.review_song(id)).await
    }
    async fn fix_song(
        &self,
        song: &str,
        c: ConfirmRequest,
        by: Option<Id>,
    ) -> SvcResult<FixResult> {
        Ok(self.now().fix_song(song, c, by).await?)
    }
    async fn undo_fix(&self, song: &str, discard_edits: bool) -> SvcResult<FixResult> {
        Ok(self.now().undo_fix(song, discard_edits).await?)
    }
    fn watch_songs(&self, f: kara_pipeline::OnAir) {
        self.now().watch_songs(f.clone());
        *self.on_air.write().unwrap_or_else(|e| e.into_inner()) = Some(f);
    }
    async fn discard(&self, id: &str) -> SvcResult<()> {
        Ok(self.now().discard(id).await?)
    }
    async fn review(&self, id: &str) -> Option<SongReview> {
        let (p, i) = (self.now(), id.to_string());
        tokio::task::spawn_blocking(move || p.review(&i)).await.ok()?
    }
    async fn submit_for_client(&self, req: ImportRequest) -> SvcResult<ImportJob> {
        let _one = self.switching.lock().await;
        Ok(self.now().submit_for_client(req, None)?)
    }
    async fn answer_models(
        &self,
        id: &str,
        answer: ModelAnswer,
        all: bool,
    ) -> SvcResult<ImportJob> {
        Ok(self.now().answer_models(id, answer, all)?)
    }
    async fn reprocess(
        &self,
        song: &str,
        stages: Vec<Stage>,
        by: Option<Id>,
    ) -> SvcResult<ImportJob> {
        Ok(self.now().reprocess(song, &stages, by)?)
    }
    async fn lyric_candidates(&self, song: &str) -> SvcResult<Vec<LyricCandidate>> {
        let (p, id) = (self.now(), song.to_string());
        Ok(tokio::task::spawn_blocking(move || p.library().candidates(&id))
            .await
            .map_err(|e| ApiError::new(ErrorCode::Internal, e.to_string()))??)
    }
    async fn apply_lyrics(
        &self,
        song: &str,
        choice: LyricChoice,
        by: Option<Id>,
        expected: Option<&str>,
    ) -> SvcResult<ImportJob> {
        let c = match choice {
            LyricChoice::Candidate { origin, external_id } => {
                LyricsChoice::Candidate { origin, external_id }
            }
            LyricChoice::Text(text) => LyricsChoice::Text { text },
        };
        Ok(self.now().apply_lyrics_if(song, c, by, expected)?)
    }
    fn subscribe(&self) -> broadcast::Receiver<ImportEvent> {
        self.events.subscribe()
    }
    fn settings_changed(&self, s: &AppSettings) {
        let old = std::mem::replace(
            &mut *self.settings.write().unwrap_or_else(|e| e.into_inner()),
            s.clone(),
        );
        if old.models != s.models {
            self.core().engine.configure(&s.models);
        }
        let models = |s: &AppSettings| {
            let m = &s.models;
            (m.tier, m.overrides.clone(), m.split_backing)
        };
        if models(&old) != models(s) {
            self.now().models_changed();
        }
        self.now().configure(s.import_plan());
        if old.library_path != s.library_path
            && let Some(me) = self.me.upgrade()
        {
            tokio::spawn(async move { me.switch_library().await });
        }
    }
    async fn update_song(&self, id: &str, f: SongEdit) -> Option<SvcResult<()>> {
        Some(self.on_song(id, |p, id| p.library().update(id, f).map(|_| ())).await)
    }
    async fn save_chart(&self, c: &Chart, v: Option<&str>) -> Option<SvcResult<String>> {
        let (c, v) = (c.clone(), v.map(str::to_string));
        Some(
            self.on_song(&c.song_id.clone(), move |p, _| {
                p.save_chart_if(c, v.as_deref()).map(|r| r.1)
            })
            .await,
        )
    }
    async fn resolve_conflict(
        &self,
        song: &str,
        conflict: &str,
        use_heard: bool,
        expected: Option<&str>,
    ) -> Option<SvcResult<(Vec<LyricConflict>, String)>> {
        let (c, v) = (conflict.to_string(), expected.map(str::to_string));
        Some(
            self.on_song(song, move |p, id| p.resolve_conflict_if(id, &c, use_heard, v.as_deref()))
                .await,
        )
    }
    async fn keep_song(&self, id: &str) -> Option<SvcResult<()>> {
        Some(self.on_song(id, |p, id| p.keep_song(id).map(|_| ())).await)
    }
    async fn delete_song(&self, id: &str) -> Option<SvcResult<()>> {
        Some(self.now().delete_song(id).await.map_err(Into::into))
    }
    async fn rescan(&self) -> SvcResult<()> {
        let p = self.now();
        Ok(tokio::task::spawn_blocking(move || p.library().rescan().map(drop))
            .await
            .map_err(|e| ApiError::new(ErrorCode::Internal, e.to_string()))??)
    }
    async fn housekeeping(&self) {
        let due = self.pruned.lock().unwrap_or_else(|e| e.into_inner()).elapsed() >= DAY;
        // If an import is running, wait for the next hour.
        if !due || self.now().list().iter().any(active) {
            return;
        }
        prune(&self.cache).await;
        *self.pruned.lock().unwrap_or_else(|e| e.into_inner()) = Instant::now();
    }
    async fn shutdown(&self) {
        self.now().shutdown().await;
        let _ = tokio::time::timeout(Duration::from_secs(5), self.core().engine.shutdown()).await;
    }
}
#[async_trait]
impl MediaSearch for Importer {
    async fn search(
        &self,
        q: &str,
        platform: Option<Platform>,
        limit: usize,
    ) -> SvcResult<Vec<SearchHit>> {
        let r = self.media.sources(&self.settings().import)?.search(q, platform, limit).await;
        for (p, e) in &r.errors {
            tracing::warn!("search {p:?}: {e}");
        }
        // If one platform succeeds, return its results first.
        match r.errors.into_iter().next() {
            Some((_, e)) if r.hits.is_empty() => Err(e.into()),
            _ => Ok(r.hits),
        }
    }
    async fn resolve(&self, text: &str) -> SvcResult<Resolved> {
        let opts = kara_media::ResolveOptions::default();
        // Stops the download tool still running when the client leaves the page.
        let _stop = opts.cancel.clone().drop_guard();
        let r = self.media.sources(&self.settings().import)?.resolve(text, &opts, &|_| {}).await?;
        Ok(Resolved {
            hits: r.hits,
            links: r.links,
            unavailable: r.unavailable,
            truncated: r.truncated,
        })
    }
    async fn search_server(
        &self,
        server: &str,
        q: &str,
        limit: usize,
    ) -> SvcResult<Vec<SearchHit>> {
        let s = self.media.sources(&self.settings().import)?;
        Ok(s.servers().search(server, q, limit).await?)
    }
    async fn cover(&self, server: &str, id: &str) -> SvcResult<Vec<u8>> {
        Ok(self.media.sources(&self.settings().import)?.servers().cover(server, id).await?)
    }
    async fn pull(&self, url: &str) -> SvcResult<Pulled> {
        let source = self.media.sources(&self.settings().import)?.for_url(url)?;
        let opts = kara_media::FetchOptions {
            video: false,
            max_duration_ms: Some(kara_media::decode::MAX_LENGTH_MS),
            ..Default::default()
        };
        let m = source.fetch(url, &opts, &|_| {}).await?;
        let (title, artist) = m.info.song_names();
        Ok(Pulled {
            file: m.audio,
            title,
            artist: artist.unwrap_or_default(),
            thumbnail: m.info.thumbnail,
            source: SourceRef {
                platform: m.info.platform,
                url: Some(m.info.url),
                external_id: Some(m.info.external_id),
                uploader: Some(m.info.uploader).filter(|u| !u.is_empty()),
            },
        })
    }
}
#[async_trait]
impl Archives for Importer {
    async fn export(&self, opts: ExportOptions, playlist: Option<String>) -> SvcResult<Download> {
        let (p, ctl) = (self.now(), Control::default());
        let _stop = ctl.cancel.clone().drop_guard();
        let c = ctl.clone();
        let e = tokio::task::spawn_blocking(move || {
            if opts.song_ids.iter().any(|i| p.library().get(i).is_none()) {
                p.library().rescan()?;
            }
            p.export(&opts, playlist.as_deref(), &c)
        })
        .await
        .map_err(|e| ApiError::new(ErrorCode::Internal, e.to_string()))??;
        let skipped =
            e.skipped.iter().map(|(i, x)| (i.clone(), ApiError::from(x.clone()))).collect();
        Ok(Download {
            name: e.file_name.clone(),
            bytes: e.len(),
            skipped,
            open: Arc::new(move |a, b| Box::pin(e.stream(a, b))),
        })
    }
    async fn inspect(&self, path: PathBuf, id: Id) -> SvcResult<ArchiveInfo> {
        Ok(archive::inspect(self.now().library(), &path, &id).await?)
    }
    async fn import(
        &self,
        path: PathBuf,
        indexes: Vec<u32>,
        dup: OnDuplicate,
        by: Option<Id>,
    ) -> SvcResult<Unpacked> {
        let r =
            self.now().import_archive_file(&path, &indexes, dup, by, &Control::default()).await?;
        Ok(Unpacked {
            songs: r.songs.iter().map(|x| x.1.id.clone()).collect(),
            failed: r.failed.into_iter().map(|(i, e)| (i, e.into())).collect(),
        })
    }
    async fn lyrics_to_send(&self, song: &str) -> SvcResult<Option<String>> {
        Ok(self.now().lyrics_to_send(song)?)
    }
    async fn import_redone(&self, path: PathBuf, how: archive::Redone) -> SvcResult<Id> {
        Ok(self.now().import_redone(&path, how, &Control::default()).await?.id.clone())
    }
}
/// For demo mode and tests: really reads and writes `.kara`, opening the import program on first
/// use.
pub struct LazyArchives {
    cfg: ServerConfig,
    settings: AppSettings,
    open: tokio::sync::Mutex<Option<Arc<Importer>>>,
}
impl LazyArchives {
    pub fn new(cfg: ServerConfig, settings: AppSettings) -> Arc<Self> {
        Arc::new(Self { cfg, settings, open: Default::default() })
    }
    async fn get(&self) -> SvcResult<Arc<Importer>> {
        let mut g = self.open.lock().await;
        if let Some(i) = &*g {
            return Ok(i.clone());
        }
        Ok(g.insert(Importer::open(&self.cfg, &self.settings).await?).clone())
    }
    /// Simulated imports change files directly, which the library cache does not know about.
    async fn fresh(&self) -> SvcResult<Arc<Importer>> {
        let i = self.get().await?;
        let x = i.now();
        tokio::task::spawn_blocking(move || x.library().rescan().map(drop))
            .await
            .map_err(|e| ApiError::new(ErrorCode::Internal, e.to_string()))??;
        Ok(i)
    }
}
#[async_trait]
impl Archives for LazyArchives {
    async fn export(&self, o: ExportOptions, p: Option<String>) -> SvcResult<Download> {
        self.fresh().await?.export(o, p).await
    }
    async fn inspect(&self, p: PathBuf, id: Id) -> SvcResult<ArchiveInfo> {
        Archives::inspect(&*self.get().await?, p, id).await
    }
    async fn import(
        &self,
        p: PathBuf,
        i: Vec<u32>,
        d: OnDuplicate,
        by: Option<Id>,
    ) -> SvcResult<Unpacked> {
        Archives::import(&*self.get().await?, p, i, d, by).await
    }
    async fn lyrics_to_send(&self, song: &str) -> SvcResult<Option<String>> {
        self.fresh().await?.lyrics_to_send(song).await
    }
    async fn import_redone(&self, p: PathBuf, how: archive::Redone) -> SvcResult<Id> {
        self.fresh().await?.import_redone(p, how).await
    }
}
#[async_trait]
impl ModelService for Importer {
    async fn folder(&self) -> SvcResult<FolderInfo> {
        let p = self.core().places.clone();
        let (moving, error) = {
            let w = self.folder_work();
            (w.now.clone(), w.error.clone())
        };
        Ok(FolderInfo {
            free_bytes: kara_ml::disk_free_bytes(&p.folder).map(|b| b as f64),
            default_path: p.data().into(),
            fixed: p.fixed,
            missing: p.missing(),
            path: p.folder,
            moving,
            error,
        })
    }
    async fn check_folder(&self, to: Option<String>) -> SvcResult<FolderCheck> {
        let now = self.core().places.clone();
        tokio::task::spawn_blocking(move || {
            let to = model_folder::choose(&now, to.as_deref())?;
            Ok(model_folder::check(&now, &to))
        })
        .await
        .map_err(|e| ApiError::new(ErrorCode::Internal, e.to_string()))?
    }
    async fn move_folder(&self, to: Option<String>) -> SvcResult<()> {
        let core = self.core();
        if core.places.fixed {
            return Err(ApiError::new(
                ErrorCode::FeatureDisabled,
                "the folder is set by an argument or environment variable",
            ));
        }
        let now = core.places.clone();
        let to = tokio::task::spawn_blocking(move || {
            let to = model_folder::choose(&now, to.as_deref())?;
            if to != now {
                model_folder::prepare(&to)?;
            }
            Ok::<_, ApiError>(to)
        })
        .await
        .map_err(|e| ApiError::new(ErrorCode::Internal, e.to_string()))??;
        if to == core.places {
            return Ok(());
        }
        let installing = self.env_work.lock().unwrap_or_else(|e| e.into_inner()).progress.is_some();
        if installing || core.downloading() {
            return Err(ApiError::new(ErrorCode::Conflict, "wait until the downloads are done"));
        }
        let Some(me) = self.me.upgrade() else { return Ok(()) };
        let cancel = CancellationToken::new();
        {
            let mut w = self.folder_work();
            if w.now.is_some() {
                return Err(ApiError::new(ErrorCode::Conflict, "the models are being moved"));
            }
            let now = Moving { path: to.folder.clone(), progress: 0.0, cleaning: false };
            *w = FolderWork { now: Some(now), error: None, cancel: cancel.clone() };
        }
        tokio::spawn(async move {
            let r = me.relocate(to, cancel).await;
            let mut w = me.folder_work();
            w.now = None;
            if let Err(Stop::Failed(e)) = r {
                tracing::error!("cannot move the models: {}", e.message);
                w.error = Some(e);
            }
        });
        Ok(())
    }
    async fn cancel_move(&self) {
        self.folder_work().cancel.cancel()
    }
    async fn hardware(&self) -> SvcResult<HardwareInfo> {
        Ok(kara_ml::detect_hardware(self.core().models.root()).await)
    }
    async fn list(&self) -> SvcResult<Vec<ModelInfo>> {
        let m = self.core().models.clone();
        tokio::task::spawn_blocking(move || m.list())
            .await
            .map_err(|e| ApiError::new(ErrorCode::Internal, e.to_string()))
    }
    async fn download(&self, id: &str) -> SvcResult<ModelInfo> {
        self.settled()?;
        if self.core().models.manifest().get(id).is_none() {
            return Err(ApiError::new(ErrorCode::NotFound, "model not found"));
        }
        self.fetch(id.to_string());
        // Let the background task register first, so that the returned state is "downloading".
        tokio::task::yield_now().await;
        self.core().models.get(id).map_err(ml)
    }
    async fn remove(&self, id: &str) -> SvcResult<()> {
        self.settled()?;
        if self.core().models.manifest().get(id).is_none() {
            return Err(ApiError::new(ErrorCode::NotFound, "model not found"));
        }
        self.core().models.cancel_download(id);
        self.core().models.delete(id).await.map_err(ml)
    }
    async fn cancel_download(&self, id: &str) -> SvcResult<()> {
        if id == downloads::PYTHON {
            self.env_work.lock().unwrap_or_else(|e| e.into_inner()).cancel.cancel();
            return Ok(());
        }
        if self.core().models.manifest().get(id).is_none() {
            return Err(ApiError::new(ErrorCode::NotFound, "model not found"));
        }
        self.core().models.cancel_download(id);
        Ok(())
    }
    async fn tiers(&self) -> SvcResult<Vec<TierInfo>> {
        let (core, conf) = (self.core(), self.settings().models);
        let m = core.models.manifest();
        Ok([ModelTier::Max, ModelTier::Standard, ModelTier::Light, ModelTier::Off]
            .map(|tier| {
                let plan = m.plan(&ModelSettings { tier, ..conf.clone() });
                let specs = || plan.iter().filter_map(|p| m.get(&p.id));
                TierInfo {
                    tier,
                    bytes: specs().map(|x| x.bytes() as f64).sum(),
                    vram_mb: specs().map(|x| x.vram_mb).max().unwrap_or(0),
                    models: plan
                        .iter()
                        .flat_map(|p| {
                            p.tasks
                                .iter()
                                .map(|t| TaskModel { task: t.clone(), model_id: p.id.clone() })
                        })
                        .collect(),
                }
            })
            .into())
    }
    async fn options(&self) -> SvcResult<ModelOptions> {
        Ok(self
            .core()
            .models
            .manifest()
            .options(&self.settings().models, self.core().engine.hardware()))
    }
    async fn check(&self, s: &ModelSettings) -> SvcResult<()> {
        let core = self.core();
        core.models
            .manifest()
            .check(s, core.engine.hardware())
            .map_err(|e| ApiError::new(ErrorCode::InvalidInput, e))
    }
    async fn plan(&self, r: PlanRequest) -> SvcResult<DownloadPlan> {
        let all = self.settings();
        let mut c = all.models;
        if let Some(t) = r.tier {
            c.tier = t;
        }
        if c.tier == ModelTier::Auto {
            c.tier = self.core().engine.hardware().recommended_tier;
        }
        if let Some(l) = r.languages {
            c.languages = l;
        }
        if let Some(o) = r.overrides {
            c.overrides = o;
        }
        if let Some(b) = r.split_backing {
            c.split_backing = b;
        }
        if let Some(b) = r.read_titles {
            c.read_titles = b;
        }
        let core = self.core();
        let tools = self.tools.status_all().await;
        let store = core.models.clone();
        let (tier, languages) = (c.tier, c.languages.clone());
        let (mut items, unused, defaults, free) = tokio::task::spawn_blocking(move || {
            let m = store.manifest();
            let plan = m.plan(&c);
            let items: Vec<PlanItem> = plan
                .iter()
                .filter_map(|p| {
                    let i = store.get(&p.id).ok()?;
                    Some(downloads::model(p, m.get(&p.id)?, i.state, i.progress, i.error))
                })
                .collect();
            let unused = downloads::unused(m, &items, |id| store.is_ready(id));
            (
                items,
                unused,
                m.defaults_for(&plan, &c),
                kara_ml::disk_free_bytes(store.root()).unwrap_or(0) as f64,
            )
        })
        .await
        .map_err(|e| ApiError::new(ErrorCode::Internal, e.to_string()))?;
        // The light tier uses the built-in engine; other tiers need Python.
        let worker = matches!(tier, ModelTier::Max | ModelTier::Standard).then(|| {
            self.core()
                .env
                .set_accelerator(accelerator_for(&self.core().engine.hardware().gpus, tier));
            let w = self.env_work.lock().unwrap_or_else(|e| e.into_inner());
            let ready = self.core().env.is_ready();
            let state = if w.progress.is_some() {
                ModelState::Downloading
            } else if ready {
                ModelState::Ready
            } else if w.error.is_some() || self.core().env.is_broken() {
                ModelState::Failed
            } else {
                ModelState::Missing
            };
            downloads::python(
                self.core().env.accelerator(),
                state,
                w.progress.unwrap_or(if ready { 1.0 } else { 0.0 }),
                if w.progress.is_some() {
                    self.core().env.is_held().then_some(ErrorCode::FileHeld)
                } else {
                    w.error
                },
            )
        });
        let work = self.tool_work.lock().unwrap_or_else(|e| e.into_inner()).clone();
        for s in tools {
            let needed = match s.tool {
                Tool::Ffmpeg => true,
                Tool::YtDlp | Tool::JsRuntime => all.features.online_import,
                Tool::Uv => worker.as_ref().is_some_and(|w| w.state != ModelState::Ready),
                // Asked separately when creating the link
                Tool::Cloudflared => false,
            };
            if !needed {
                continue;
            }
            let w = work.get(&s.tool);
            let ready = s.usable();
            let (state, progress) = match w.and_then(|w| w.now.as_ref()) {
                Some(n) if !ready => (
                    ModelState::Downloading,
                    n.bytes_total.filter(|t| *t > 0.0).map_or(0.0, |t| (n.bytes_done / t) as f32),
                ),
                _ if ready => (ModelState::Ready, 1.0),
                _ if w.is_some_and(|w| w.error.is_some()) => (ModelState::Failed, 0.0),
                _ => (ModelState::Missing, 0.0),
            };
            let error = match state {
                ModelState::Downloading => w
                    .and_then(|w| w.now.as_ref())
                    .filter(|n| n.phase == "checking")
                    .map(|_| ErrorCode::FileHeld),
                ModelState::Failed => w.and_then(|w| w.error.as_ref()).map(|e| e.code),
                _ => None,
            };
            items.push(downloads::tool(s.tool, state, progress, error));
        }
        items.extend(worker);
        Ok(DownloadPlan { tier, languages, items, free_bytes: free, unused, defaults })
    }
    async fn install(&self, ids: Vec<String>) -> SvcResult<()> {
        self.settled()?;
        for id in &ids {
            if id != downloads::PYTHON
                && tool(id).is_err()
                && self.core().models.manifest().get(id).is_none()
            {
                return Err(ApiError::new(ErrorCode::NotFound, format!("{id} not found")));
            }
        }
        let core = self.core();
        let mut need: u64 = ids
            .iter()
            .filter(|i| !core.models.is_ready(i))
            .filter_map(|i| core.models.manifest().get(i))
            .map(ModelSpec::bytes)
            .sum();
        // Free space required by the installer.
        if ids.iter().any(|i| i == downloads::PYTHON) && !self.core().env.is_ready() {
            need += PYTHON_SPACE;
        }
        if let Some(free) = kara_ml::disk_free_bytes(self.core().models.root())
            && free < need
        {
            return Err(ApiError::new(
                ErrorCode::DiskFull,
                format!("{} MB needed, {} MB free", need >> 20, free >> 20),
            ));
        }
        // Imports still waiting after a restart know that these were already approved.
        self.core().models.permit(&ids);
        // Tools start first; the Python environment waits for uv.
        for id in ids.iter().filter(|i| tool(i).is_ok()) {
            if let Err(e) = self.update_tool(id).await
                && e.code != ErrorCode::Conflict
            {
                return Err(e);
            }
        }
        if ids.iter().any(|i| i == downloads::PYTHON) {
            self.install_python();
        }
        // Do not use start_download: it would also download models that are not on the list.
        for id in ids.into_iter().filter(|i| self.core().models.manifest().get(i).is_some()) {
            self.fetch(id);
        }
        Ok(())
    }
    async fn repair_python(&self) -> SvcResult<()> {
        self.settled()?;
        let busy = || {
            ApiError::new(
                ErrorCode::Conflict,
                "a song is being processed or Python is being installed; try again when it is done",
            )
        };
        if !matches!(self.core().engine.tier(), ModelTier::Max | ModelTier::Standard) {
            return Err(ApiError::new(
                ErrorCode::FeatureDisabled,
                "this quality level does not use Python",
            ));
        }
        if self.env_work.lock().unwrap_or_else(|e| e.into_inner()).progress.is_some() {
            return Err(busy());
        }
        // Make sure it fits first: once marked, the old environment can no longer be used. The old
        // one is deleted before installing, so that space counts.
        if let Some(free) = kara_ml::disk_free_bytes(self.core().models.root())
            && free < PYTHON_SPACE
        {
            let old = self.core().env.paths.env_dir();
            let freed = tokio::task::spawn_blocking(move || folder_bytes(&old)).await.unwrap_or(0);
            if free + freed < PYTHON_SPACE {
                return Err(ApiError::new(
                    ErrorCode::DiskFull,
                    format!("{} MB needed, {} MB free", PYTHON_SPACE >> 20, (free + freed) >> 20),
                ));
            }
        }
        // When the quality was only just changed, this tier may have no Python.
        let Some(r) = self.core().engine.begin_repair().await else {
            return Err(ApiError::new(
                ErrorCode::FeatureDisabled,
                "this quality level does not use Python",
            ));
        };
        if !r.map_err(ml)? {
            return Err(busy());
        }
        self.install_python();
        Ok(())
    }
    fn tool_box(&self) -> Option<Tools> {
        Some(self.tools.clone())
    }
    async fn tools(&self, check: bool) -> SvcResult<Vec<ToolInfo>> {
        if check {
            futures_util::future::join_all(Tool::ALL.map(async |t| {
                let r = self.tools.check_update(t).await;
                self.tool(t, |w| match r {
                    Ok(v) => (w.latest, w.error) = (v, None),
                    Err(e) => w.error = Some(ApiError::new(e.code, e.message)),
                });
            }))
            .await;
        }
        let all = self.tools.status_all().await;
        let g = self.tool_work.lock().unwrap_or_else(|e| e.into_inner());
        Ok(all
            .into_iter()
            .map(|s| {
                let w = g.get(&s.tool).cloned().unwrap_or_default();
                let detail = || {
                    s.detail
                        .clone()
                        .filter(|_| s.state == ToolState::Broken)
                        .map(|d| ApiError::new(ErrorCode::WorkerUnavailable, d))
                };
                ToolInfo {
                    id: s.tool.id().into(),
                    state: crate::db::enum_str(&s.state),
                    error: w.error.or_else(detail),
                    version: s.version,
                    origin: s.origin.map(|o| crate::db::enum_str(&o)),
                    path: s.path.map(|p| p.to_string_lossy().into_owned()),
                    previous: s.previous,
                    latest: w.latest,
                    updating: w.now,
                }
            })
            .collect())
    }
    async fn update_tool(&self, id: &str) -> SvcResult<()> {
        let t = tool(id)?;
        let mut busy = false;
        self.tool(t, |w| {
            busy = w.now.is_some();
            if !busy {
                (w.now, w.error) = (
                    Some(ToolUpdate {
                        phase: "resolving".into(),
                        bytes_done: 0.0,
                        bytes_total: None,
                    }),
                    None,
                );
            }
        });
        if busy {
            return Err(ApiError::new(ErrorCode::Conflict, "already updating"));
        }
        let (tools, work) = (self.tools.clone(), self.tool_work.clone());
        tokio::spawn(async move {
            let set = |p: ToolProgress| {
                if let Some(w) = work.lock().unwrap_or_else(|e| e.into_inner()).get_mut(&t) {
                    w.now = Some(ToolUpdate {
                        phase: crate::db::enum_str(&p.phase),
                        bytes_done: p.done as f64,
                        bytes_total: p.total.map(|x| x as f64),
                    });
                }
            };
            let r = tools.update(t, &set, &Default::default()).await;
            if let Some(w) = work.lock().unwrap_or_else(|e| e.into_inner()).get_mut(&t) {
                w.now = None;
                match r {
                    Ok(_) => w.latest = None,
                    Err(e) => w.error = Some(ApiError::new(e.code, e.message)),
                }
            }
        });
        Ok(())
    }
    async fn background_video(
        &self,
        src: &std::path::Path,
        dest: &std::path::Path,
        cancel: &tokio_util::sync::CancellationToken,
    ) -> SvcResult<()> {
        let r = async {
            kara_media::background_video(&self.tools.ffmpeg().await?, src, dest, &|_| {}, cancel)
                .await
        }
        .await;
        r.map(drop).map_err(|e| ApiError { items: e.items, ..ApiError::new(e.code, e.message) })
    }
    async fn rollback_tool(&self, id: &str) -> SvcResult<()> {
        self.tools.rollback(tool(id)?).await.map(drop).map_err(|e| ApiError::new(e.code, e.message))
    }
}
fn tool(id: &str) -> SvcResult<Tool> {
    Tool::ALL
        .into_iter()
        .find(|t| t.id() == id)
        .ok_or_else(|| ApiError::new(ErrorCode::NotFound, "tool not found"))
}
impl Importer {
    /// Downloads only this model.
    fn fetch(&self, id: String) {
        let m = self.core().models.clone();
        m.permit(std::slice::from_ref(&id));
        tokio::spawn(async move {
            if let Err(e) = m.ensure(&id, &TaskCtx::detached()).await {
                tracing::warn!(model = %id, error = %e, "model download did not finish");
            }
        });
    }
    fn install_python(&self) {
        self.core().models.permit(&[downloads::PYTHON.to_string()]);
        let cancel = CancellationToken::new();
        {
            let mut w = self.env_work.lock().unwrap_or_else(|e| e.into_inner());
            if w.progress.is_some() {
                return;
            }
            *w = EnvWork { progress: Some(0.0), error: None, cancel: cancel.clone() };
        }
        let (env, work, tools) =
            (self.core().env.clone(), self.env_work.clone(), self.tool_work.clone());
        tokio::spawn(async move {
            while !cancel.is_cancelled()
                && tools
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .get(&Tool::Uv)
                    .is_some_and(|w| w.now.is_some())
            {
                tokio::time::sleep(Duration::from_millis(300)).await;
            }
            let seen = work.clone();
            let ctx = TaskCtx::new(cancel, move |e| {
                if let TaskEvent::Preparing { step, value } = e
                    && step == "install_worker"
                {
                    seen.lock().unwrap_or_else(|e| e.into_inner()).progress = Some(value);
                }
            });
            let r = env.ensure(&ctx).await;
            let mut w = work.lock().unwrap_or_else(|e| e.into_inner());
            w.progress = None;
            if let Err(e) = r
                && !matches!(e, kara_ml::MlError::Cancelled)
            {
                tracing::warn!("cannot install the Python environment: {e}");
                w.error = Some(e.code());
            }
        });
    }
}
impl Importer {
    fn tool(&self, t: Tool, f: impl FnOnce(&mut ToolWork)) {
        f(self.tool_work.lock().unwrap_or_else(|e| e.into_inner()).entry(t).or_default())
    }
}
