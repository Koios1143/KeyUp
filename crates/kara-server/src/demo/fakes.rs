//! Simulated import, search and model services. The interface behaves the same as in the real
//! version, and all results are marked as demo.
use super::{song_id, songs::SONGS};
use crate::{
    library,
    services::*,
    util::{new_id, now_ms},
};
use async_trait::async_trait;
use kara_core::*;
use std::{
    path::PathBuf,
    sync::{Arc, Mutex, RwLock},
    time::Duration,
};
use tokio::sync::broadcast;
use tokio_util::sync::CancellationToken;

const SIMPLE: [Stage; 3] = [Stage::Fetch, Stage::Lyrics, Stage::Package];
fn stages_of(m: ImportMode) -> Vec<Stage> {
    if m == ImportMode::Simple { SIMPLE.to_vec() } else { STAGES.to_vec() }
}
/// Lists only the stages that will run.
fn pending(stages: &[Stage]) -> Vec<StageStatus> {
    stages
        .iter()
        .map(|s| StageStatus {
            stage: *s,
            state: StageState::Pending,
            progress: 0.0,
            done: None,
            total: None,
        })
        .collect()
}
const STAGES: [Stage; 8] = [
    Stage::Fetch,
    Stage::Separate,
    Stage::Lyrics,
    Stage::Transcribe,
    Stage::Verify,
    Stage::Align,
    Stage::Melody,
    Stage::Package,
];
/// Demo imports whose URL contains confirm or unknown ask for a check.
fn asks(req: Option<&ImportRequest>) -> bool {
    req.is_some_and(|r| !r.temporary && matches!(&r.source, ImportSource::Url { url } if url.contains("confirm") || url.contains("unknown")))
}
fn demo_lyrics(title: &str, artist: &str, ms: u32) -> Vec<LyricCandidate> {
    [
        (LyricOrigin::Lrclib, 0.96, true, false),
        (LyricOrigin::Netease, 0.91, true, true),
        (LyricOrigin::Qq, 0.42, false, false),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, (origin, m, line, word))| LyricCandidate {
        origin,
        external_id: format!("demo-{i}"),
        title: title.into(),
        artist: artist.into(),
        duration_ms: Some(ms),
        has_line_sync: line,
        has_word_sync: word,
        match_score: Some(m),
        preview: "示範候選歌詞\n這裡會顯示前幾行".into(),
    })
    .collect()
}
fn demo_review(j: &ImportJob, unsure: bool, heard: bool) -> SongReview {
    let mut others = demo_lyrics(&j.title, &j.artist, 60_000);
    let c = others.remove(0);
    SongReview {
        title: j.title.clone(),
        artist: j.artist.clone(),
        lang: Lang::Zh,
        duration_ms: 60_000,
        others,
        heard,
        lyrics: Some(ReviewLyrics {
            origin: c.origin,
            external_id: c.external_id,
            title: c.title,
            artist: c.artist,
            duration_ms: c.duration_ms,
            lines: 24,
            first_line_ms: Some(4000),
            preview: c.preview,
            has_line_sync: true,
            has_word_sync: false,
            has_translation: false,
            match_score: Some(0.96).filter(|_| heard),
        }),
        guesses: if unsure {
            vec![SongGuess {
                title: "示範歌曲一".into(),
                artist: "示範歌手甲".into(),
                source: GuessSource::VideoTitle,
                confidence: 0.6,
                origin: Some(LyricOrigin::Lrclib),
            }]
        } else {
            vec![]
        },
        doubts: if unsure { vec![Doubt::TitleUnsure, Doubt::ArtistUnsure] } else { vec![] },
        query: format!("{} {}", j.title, j.artist),
        can_transcribe: true,
        file_name: None,
        duet_model: None,
        first_voice_ms: heard.then_some(4000),
        original: j.song_id.is_some().then(|| "original.flac".into()),
    }
}
struct Work {
    job: ImportJob,
    confirmed: bool,
    req: Option<ImportRequest>,
    stages: Vec<Stage>,
    text: Option<String>,
    cancel: CancellationToken,
}
pub struct DemoImports {
    me: std::sync::Weak<Self>,
    /** song.json and chart.json before the fix. */
    former: Mutex<std::collections::HashMap<Id, (Song, Option<Chart>)>>,
    library: RwLock<PathBuf>,
    work: Mutex<Vec<Work>>,
    events: broadcast::Sender<ImportEvent>,
    /** Time of each step; reduced in tests. */
    step: Duration,
}

fn find<'a>(w: &'a mut [Work], id: &str) -> SvcResult<&'a mut Work> {
    w.iter_mut()
        .find(|w| w.job.id == id)
        .ok_or_else(|| ApiError::new(ErrorCode::NotFound, "import not found"))
}
impl DemoImports {
    pub fn new(library: PathBuf, step: Duration) -> Arc<Self> {
        Arc::new_cyclic(|me| Self {
            me: me.clone(),
            former: Mutex::default(),
            library: RwLock::new(library),
            work: Mutex::default(),
            events: broadcast::channel(256).0,
            step,
        })
    }
    fn lib(&self) -> PathBuf {
        self.library.read().unwrap_or_else(|e| e.into_inner()).clone()
    }
    fn work(&self) -> std::sync::MutexGuard<'_, Vec<Work>> {
        self.work.lock().unwrap_or_else(|e| e.into_inner())
    }
    #[allow(clippy::too_many_arguments)]
    fn start(
        &self,
        title: String,
        artist: String,
        song: Option<Id>,
        req: Option<ImportRequest>,
        mode: ImportMode,
        stages: Vec<Stage>,
        text: Option<String>,
        by: Option<Id>,
    ) -> ImportJob {
        let job = ImportJob {
            library_song: None,
            needs_info: None,
            for_room: req.as_ref().is_some_and(|r| r.for_room),
            asks_name: None,
            review: None,
            needs_models: None,
            gpu: None,
            notes: vec![],
            host: None,
            mode,
            temporary: req.as_ref().is_some_and(|r| r.temporary),
            id: new_id(),
            song_id: song,
            title,
            artist,
            thumbnail: None,
            state: JobState::Queued,
            progress: 0.0,
            eta_ms: Some(self.step.as_millis() as f64 * 5.0 * stages.len() as f64),
            error: None,
            requested_by: by,
            created_at: now_ms(),
            finished_at: None,
            stages: pending(&stages),
        };
        self.work().push(Work {
            job: job.clone(),
            confirmed: false,
            req,
            stages,
            text,
            cancel: CancellationToken::new(),
        });
        self.spawn(job.id.clone());
        job
    }
    fn spawn(&self, id: Id) {
        if let Some(me) = self.me.upgrade() {
            tokio::spawn(async move { me.run(&id).await });
        }
    }
    fn update(&self, id: &str, f: impl FnOnce(&mut ImportJob)) {
        let job = {
            let mut w = self.work();
            let Ok(w) = find(&mut w, id) else { return };
            if w.job.state == JobState::Cancelled {
                return;
            }
            f(&mut w.job);
            w.job.clone()
        };
        let _ = self.events.send(ImportEvent::Job(Box::new(job)));
    }
    fn fail(&self, id: &str, stage: usize, e: ApiError) {
        self.update(id, |j| {
            j.asks_name = None;
            j.state = JobState::Failed;
            j.stages[stage].state = StageState::Failed;
            j.error = Some(e);
            j.eta_ms = None;
            j.finished_at = Some(now_ms());
        });
    }
    async fn run(&self, id: &str) {
        let Some((req, stages, text, cancel)) = find(&mut self.work(), id)
            .ok()
            .map(|w| (w.req.clone(), w.stages.clone(), w.text.clone(), w.cancel.clone()))
        else {
            return;
        };
        // A URL containing fail fails, to help develop error screens.
        let fail = req.as_ref().is_some_and(
            |r| matches!(&r.source, ImportSource::Url { url } if url.contains("fail")),
        );
        let simple = req.as_ref().is_some_and(|r| r.mode == ImportMode::Simple);
        // A URL containing long is treated as a 20-minute song.
        if let Some(n) = req
            .as_ref()
            .filter(|r| matches!(&r.source, ImportSource::Url { url } if url.contains("long")))
            .and_then(|r| r.max_minutes)
            .filter(|n| longer_than(20 * 60_000, *n))
        {
            return self.fail(id, 0, ApiError::song_too_long(n));
        }
        for (i, stage) in stages.iter().enumerate() {
            for k in 0..=5u32 {
                if cancel.is_cancelled() {
                    return;
                }
                self.update(id, |j| {
                    j.state = JobState::Running;
                    let s = &mut j.stages[i];
                    s.state = if k == 5 { StageState::Done } else { StageState::Running };
                    s.progress = k as f32 / 5.0;
                    if matches!(stage, Stage::Align | Stage::Transcribe) {
                        (s.done, s.total) = (Some(k * 8 / 5), Some(8));
                    }
                    j.progress = (i as f32 + k as f32 / 5.0) / stages.len() as f32;
                    j.eta_ms = Some(
                        self.step.as_millis() as f64
                            * 5.0
                            * (1.0 - j.progress) as f64
                            * stages.len() as f64,
                    );
                });
                // For a song requested for a room, ask which song it is halfway through the
                // download.
                if k == 1
                    && *stage == Stage::Fetch
                    && req.as_ref().is_some_and(|r| r.for_room && r.title.is_none())
                {
                    let guess = |title: String, artist: &str| SongGuess {
                        title,
                        artist: artist.into(),
                        source: GuessSource::VideoTitle,
                        confidence: 0.5,
                        origin: None,
                    };
                    self.update(id, |j| {
                        j.asks_name = Some(InfoRequest {
                            guesses: vec![
                                guess(
                                    j.title.clone(),
                                    if j.artist.is_empty() { "示範歌手甲" } else { &j.artist },
                                ),
                                guess(j.title.clone(), "示範歌手乙"),
                            ],
                        })
                    });
                }
                if fail && k == 2 {
                    return self.fail(
                        id,
                        i,
                        ApiError::new(ErrorCode::SourceUnavailable, "demo failure"),
                    );
                }
                if k < 5 {
                    tokio::select! { _ = cancel.cancelled() => return, _ = tokio::time::sleep(self.step) => {} }
                }
            }
            // A URL containing nomodel stops to ask about missing models.
            if *stage == Stage::Separate
                && req.as_ref().is_some_and(
                    |r| matches!(&r.source, ImportSource::Url { url } if url.contains("nomodel")),
                )
            {
                self.update(id, |j| {
                    (j.state, j.needs_models) = (
                        JobState::WaitingForModels,
                        Some(ModelRequest {
                            items: vec![NeededItem {
                                id: "demo-asr-nan".into(),
                                name: "台語辨識（示範）".into(),
                                bytes: 4.7e9,
                            }],
                            lang: Some(Lang::Nan),
                            can_use_installed: true,
                            can_skip: true,
                            error: None,
                        }),
                    )
                });
                while find(&mut self.work(), id).is_ok_and(|w| w.job.needs_models.is_some()) {
                    tokio::select! { _ = cancel.cancelled() => return, _ = tokio::time::sleep(self.step) => {} }
                }
            }
            if matches!(stage, Stage::Lyrics | Stage::Verify)
                && asks(req.as_ref())
                && find(&mut self.work(), id).is_ok_and(|w| !w.confirmed)
            {
                let unsure = req.as_ref().is_some_and(|r| {
                    r.title.is_none()
                        && matches!(&r.source, ImportSource::Url { url } if url.contains("unknown"))
                });
                self.update(id, |j| {
                    j.review = Some(demo_review(j, unsure, *stage == Stage::Verify))
                });
            }
            // A URL containing unknown is treated as a song that cannot be identified.
            let unknown = req.as_ref().is_some_and(|r| {
                r.title.is_none()
                    && matches!(&r.source, ImportSource::Url { url } if url.contains("unknown"))
            });
            if *stage == Stage::Transcribe && unknown {
                let guess = |title: &str, artist: &str, source, confidence, origin| SongGuess {
                    title: title.into(),
                    artist: artist.into(),
                    source,
                    confidence,
                    origin,
                };
                self.update(id, |j| {
                    j.needs_info = Some(InfoRequest {
                        guesses: vec![
                            guess(
                                "示範歌曲一",
                                "示範歌手甲",
                                GuessSource::Heard,
                                0.62,
                                Some(LyricOrigin::Lrclib),
                            ),
                            guess(
                                "示範歌曲二",
                                "示範歌手乙",
                                GuessSource::Heard,
                                0.41,
                                Some(LyricOrigin::Netease),
                            ),
                            guess("audio", "", GuessSource::FileName, 0.1, None),
                        ],
                    })
                });
            }
            let done = match stage {
                Stage::Fetch if simple => self.package(id, req.as_ref(), false).await,
                Stage::Separate => self.package(id, req.as_ref(), false).await,
                Stage::Package => self.package(id, req.as_ref(), true).await,
                Stage::Align if text.is_some() => {
                    self.replace_lyrics(id, text.as_deref().unwrap_or_default()).await
                }
                _ => Ok(()),
            };
            if let Err(e) = done {
                return self.fail(id, i, ApiError::new(ErrorCode::Internal, e));
            }
        }
        self.update(id, |j| {
            j.asks_name = None;
            j.state = JobState::Done;
            j.progress = 1.0;
            j.eta_ms = None;
            j.finished_at = Some(now_ms());
        });
    }
    /// Copies a synthetic song as the import result. Opens it for playback after separation, and
    /// adds lyrics and pitch at the end.
    async fn package(
        &self,
        job: &str,
        req: Option<&ImportRequest>,
        full: bool,
    ) -> Result<(), String> {
        let Some(req) = req else { return Ok(()) };
        let (title, artist, existing, by, confirmed) = find(&mut self.work(), job)
            .map(|w| {
                (
                    w.job.title.clone(),
                    w.job.artist.clone(),
                    w.job.song_id.clone(),
                    w.job.requested_by.clone(),
                    w.confirmed || !asks(Some(req)),
                )
            })
            .map_err(|e| e.message)?;
        let lib = self.lib();
        let id = existing.unwrap_or_else(new_id);
        let (dst, sid) = (lib.join(&id), id.clone());
        let template = (now_ms() as usize / 1000) % SONGS.len();
        let req = req.clone();
        tokio::task::spawn_blocking(move || -> Result<(), String> {
            let e = |e: std::io::Error| e.to_string();
            let marker = dst.join("template.txt");
            let template = std::fs::read_to_string(&marker)
                .ok()
                .and_then(|t| t.parse().ok())
                .unwrap_or(template);
            // When synthesis has not reached this song yet, use a completed one instead.
            let src = (0..SONGS.len())
                .map(|k| lib.join(song_id((template + k) % SONGS.len())))
                .find(|p| p.join("backing.flac").exists())
                .ok_or("demo audio is still being generated")?;
            std::fs::create_dir_all(&dst).map_err(e)?;
            let simple = req.mode == ImportMode::Simple;
            if !full {
                for f in if simple {
                    &["original.flac", "cover.jpg"][..]
                } else {
                    &[
                        "original.flac",
                        "instrumental.flac",
                        "lead.flac",
                        "backing.flac",
                        "cover.jpg",
                    ][..]
                } {
                    std::fs::copy(src.join(f), dst.join(f)).map_err(e)?;
                }
                if let Some(n) = src
                    .file_name()
                    .and_then(|n| n.to_str())
                    .and_then(|n| n.strip_prefix("demo-"))
                    .and_then(|n| n.parse::<usize>().ok())
                {
                    std::fs::write(&marker, (n - 1).to_string()).map_err(e)?;
                }
            }
            let mut s: Song = library::read_json(&src.join("song.json"))
                .map_err(|e| e.0.message)?
                .ok_or("template missing")?;
            if full {
                let mut c: Chart = library::read_json(&src.join("chart.json"))
                    .map_err(|e| e.0.message)?
                    .ok_or("template missing")?;
                c.song_id = sid.clone();
                if simple {
                    c.notes.clear();
                }
                library::write_json(&dst.join("chart.json"), &c).map_err(|e| e.0.message)?;
                if !simple {
                    std::fs::copy(src.join("f0.json"), dst.join("f0.json")).map_err(e)?;
                }
            }
            let (platform, url) = match &req.source {
                ImportSource::Url { url } if url.contains("bilibili") => {
                    (Platform::Bilibili, Some(url.clone()))
                }
                ImportSource::Url { url } if url.starts_with("library://") => {
                    (Platform::Jellyfin, Some(url.clone()))
                }
                ImportSource::Url { url } => (Platform::Youtube, Some(url.clone())),
                _ => (Platform::Local, None),
            };
            s.source = SourceRef {
                platform,
                external_id: url.clone(),
                url,
                uploader: Some("示範匯入（內容為合成歌曲）".into()),
            };
            (s.id, s.title, s.artist, s.added_by, s.added_at) = (sid, title, artist, by, now_ms());
            (s.play_count, s.last_played_at, s.video) = (0, None, None);
            (s.readiness.lyrics, s.readiness.timing, s.readiness.melody, s.readiness.video) =
                (full, full, full, false);
            // Halfway through processing, someone may already have decided to keep this song.
            let kept = library::read_json::<Song>(&dst.join("song.json"))
                .ok()
                .flatten()
                .is_some_and(|x| !x.temporary);
            (s.mode, s.temporary, s.confirmed) = (req.mode, req.temporary && !kept, confirmed);
            if simple {
                (
                    s.readiness.stems,
                    s.readiness.melody,
                    s.difficulty,
                    s.difficulty_parts,
                    s.contour,
                    s.range,
                ) = (false, false, None, None, None, None);
            }
            (s.quality.conflicts, s.quality.needs_review) = (0, false);
            library::write_json(&dst.join("song.json"), &s).map_err(|e| e.0.message)
        })
        .await
        .map_err(|e| e.to_string())??;
        let _ = self.events.send(ImportEvent::SongChanged(id.clone()));
        self.update(job, |j| j.song_id = Some(id));
        Ok(())
    }
    async fn replace_lyrics(&self, job: &str, text: &str) -> Result<(), String> {
        let Some(id) = find(&mut self.work(), job).ok().and_then(|w| w.job.song_id.clone()) else {
            return Ok(());
        };
        let path = self.lib().join(&id).join("chart.json");
        let mut c: Chart =
            library::read_json(&path).map_err(|e| e.0.message)?.ok_or("chart missing")?;
        for (l, t) in c.lines.iter_mut().zip(text.lines().map(str::trim).filter(|t| !t.is_empty()))
        {
            BasicLyrics.rewrite_line(l, t, Lang::Unknown);
            l.origin = LyricOrigin::User;
            l.translations.clear();
        }
        for n in &mut c.notes {
            n.token = None;
        }
        library::write_json(&path, &c).map_err(|e| e.0.message)?;
        let _ = self.events.send(ImportEvent::SongChanged(id));
        Ok(())
    }
    fn song(&self, id: &str) -> SvcResult<Song> {
        library::read_json(&self.lib().join(id).join("song.json"))
            .ok()
            .flatten()
            .ok_or_else(|| ApiError::new(ErrorCode::NotFound, "song not found"))
    }
}
#[async_trait]
impl ImportService for DemoImports {
    async fn submit(&self, req: ImportRequest, by: Option<Id>) -> SvcResult<ImportJob> {
        let n = self.work().len() + 1;
        Ok(self.start(
            req.title.clone().unwrap_or_else(|| format!("示範匯入 {n}")),
            req.artist.clone().unwrap_or_else(|| "示範歌手".into()),
            None,
            Some(req.clone()),
            req.mode,
            stages_of(req.mode),
            None,
            by,
        ))
    }
    async fn jobs(&self) -> Vec<ImportJob> {
        self.work().iter().map(|w| w.job.clone()).collect()
    }
    async fn cancel(&self, id: &str) -> SvcResult<()> {
        let job = {
            let mut w = self.work();
            let w = find(&mut w, id)?;
            if w.job.finished_at.is_some() {
                return Ok(());
            }
            w.cancel.cancel();
            w.job.state = JobState::Cancelled;
            w.job.eta_ms = None;
            w.job.finished_at = Some(now_ms());
            w.job.clone()
        };
        let _ = self.events.send(ImportEvent::Job(Box::new(job)));
        Ok(())
    }
    async fn retry(
        &self,
        id: &str,
        RetryAs { mode, max_minutes, .. }: RetryAs,
    ) -> SvcResult<ImportJob> {
        let job = {
            let mut w = self.work();
            let w = find(&mut w, id)?;
            if active(&w.job) || (w.job.state == JobState::Done && mode.is_none()) {
                return Err(ApiError::new(ErrorCode::Conflict, "import is not finished"));
            }
            if let Some(ImportRequest { source: ImportSource::Url { url }, .. }) = &mut w.req {
                *url = url.replace("fail", "retry");
            }
            if let Some(r) = &mut w.req {
                r.max_minutes = max_minutes;
            }
            if let Some((m, r)) = mode.zip(w.req.as_mut()) {
                (r.mode, w.job.mode, w.stages) = (m, m, stages_of(m));
            }
            w.cancel = CancellationToken::new();
            (w.job.state, w.job.error, w.job.finished_at, w.job.progress) =
                (JobState::Queued, None, None, 0.0);
            w.job.stages = pending(&w.stages);
            w.job.clone()
        };
        self.spawn(job.id.clone());
        Ok(job)
    }
    async fn answer_models(&self, id: &str, _: ModelAnswer, all: bool) -> SvcResult<ImportJob> {
        if find(&mut self.work(), id)?.job.needs_models.is_none() {
            return Err(ApiError::new(ErrorCode::Conflict, "this import does not wait for models"));
        }
        let ids: Vec<Id> = if all {
            self.jobs().await.into_iter().map(|j| j.id).collect()
        } else {
            vec![id.into()]
        };
        for i in &ids {
            self.update(i, |j| j.needs_models = None);
        }
        Ok(find(&mut self.work(), id)?.job.clone())
    }
    async fn set_info(&self, id: &str, info: Option<SongInfo>) -> SvcResult<ImportJob> {
        if find(&mut self.work(), id)?.job.asks_name.is_some() {
            self.update(id, |j| {
                j.asks_name = None;
                if let Some(i) = info {
                    (j.title, j.artist) = (i.title, i.artist);
                }
            });
            return Ok(find(&mut self.work(), id)?.job.clone());
        }
        let Some(info) = info else { return self.confirm(id, ConfirmRequest::default()).await };
        {
            let mut w = self.work();
            let w = find(&mut w, id)?;
            if active(&w.job) {
                return Err(ApiError::new(ErrorCode::Conflict, "import is not finished"));
            }
            (w.job.title, w.job.artist, w.job.needs_info, w.job.review, w.confirmed) =
                (info.title.clone(), info.artist.clone(), None, None, true);
            if let Some(r) = &mut w.req {
                (r.title, r.artist) = (Some(info.title), Some(info.artist));
            }
            w.stages = vec![Stage::Lyrics, Stage::Verify, Stage::Align, Stage::Package];
            (w.text, w.cancel) = (info.lyrics, CancellationToken::new());
            (w.job.state, w.job.error, w.job.finished_at, w.job.progress, w.job.stages) =
                (JobState::Queued, None, None, 0.0, pending(&w.stages));
        }
        self.spawn(id.into());
        Ok(find(&mut self.work(), id)?.job.clone())
    }
    async fn confirm(&self, id: &str, c: ConfirmRequest) -> SvcResult<ImportJob> {
        let job = {
            let mut w = self.work();
            let w = find(&mut w, id)?;
            if w.job.temporary {
                return Err(ApiError::new(
                    ErrorCode::Conflict,
                    "one-off songs need no confirmation",
                ));
            }
            if let Some(t) = c.title {
                w.job.title = t;
            }
            if let Some(a) = c.artist {
                w.job.artist = a;
            }
            (w.confirmed, w.job.review, w.job.needs_info) = (true, None, None);
            w.job.clone()
        };
        if let Some(s) = &job.song_id
            && let Ok(old) = self.song(s)
        {
            let s = Song {
                title: job.title.clone(),
                artist: job.artist.clone(),
                confirmed: true,
                ..old
            };
            library::write_json(&self.lib().join(&s.id).join("song.json"), &s).map_err(|e| e.0)?;
            let _ = self.events.send(ImportEvent::SongChanged(s.id.clone()));
            let _ = self.events.send(ImportEvent::Job(Box::new(job.clone())));
            if !active(&job)
                && let Some(t) = c.lyrics.or(c.candidate.map(|_| "示範候選歌詞".into()))
            {
                return Ok(self.start(
                    s.title,
                    s.artist,
                    Some(s.id),
                    None,
                    s.mode,
                    vec![Stage::Verify, Stage::Align],
                    Some(t),
                    job.requested_by,
                ));
            }
        } else {
            let _ = self.events.send(ImportEvent::Job(Box::new(job.clone())));
        }
        Ok(job)
    }
    async fn search_lyrics(&self, id: &str, s: LyricSearch) -> SvcResult<LyricSearchResult> {
        let known =
            find(&mut self.work(), id).ok().map(|w| (w.job.title.clone(), w.job.artist.clone()));
        let known = match known {
            Some(k) => k,
            None => self.song(id).map(|s| (s.title, s.artist))?,
        };
        let (title, artist) = (s.title.unwrap_or(known.0), s.artist.unwrap_or(known.1));
        let query = s.query.unwrap_or_else(|| format!("{title} {artist}").trim().into());
        tokio::time::sleep(self.step).await;
        self.update(id, |j| {
            if let Some(r) = &mut j.review {
                r.query = query.clone();
            }
        });
        let failed =
            vec![SourceFailure { origin: LyricOrigin::Kugou, code: ErrorCode::RateLimited }];
        Ok(LyricSearchResult {
            candidates: if query.contains("沒有") {
                vec![]
            } else {
                demo_lyrics(&title, &artist, 60_000)
            },
            failed,
        })
    }
    async fn review_song(&self, song: &str) -> SvcResult<SongFix> {
        let s = self.song(song)?;
        let c: Option<Chart> =
            library::read_json(&self.lib().join(song).join("chart.json")).ok().flatten();
        let lines: Vec<String> = c
            .iter()
            .flat_map(|c| &c.lines)
            .map(|l| l.tokens.iter().map(|t| t.text.as_str()).collect())
            .collect();
        let job_id = self
            .work()
            .iter()
            .find(|w| active(&w.job) && w.job.song_id.as_deref() == Some(song))
            .map(|w| w.job.id.clone());
        let review = SongReview {
            title: s.title.clone(),
            artist: s.artist.clone(),
            lang: s.lang,
            duration_ms: s.duration_ms,
            heard: true,
            guesses: vec![],
            doubts: vec![],
            others: demo_lyrics(&s.title, &s.artist, s.duration_ms),
            lyrics: c.as_ref().filter(|_| !lines.is_empty()).map(|c| ReviewLyrics {
                origin: s.quality.origin,
                external_id: String::new(),
                title: s.title.clone(),
                artist: s.artist.clone(),
                duration_ms: None,
                lines: lines.len() as u32,
                first_line_ms: c.lines.first().map(|l| l.start_ms),
                preview: lines[..lines.len().min(6)].join("\n"),
                has_line_sync: true,
                has_word_sync: true,
                has_translation: false,
                match_score: Some(0.93),
            }),
            query: format!("{} {}", s.title, s.artist).trim().into(),
            can_transcribe: true,
            file_name: None,
            duet_model: None,
            first_voice_ms: None,
            original: Some("original.flac".into()),
        };
        Ok(SongFix {
            review,
            edited: self.lib().join(song).join("chart.prev.json").is_file(),
            can_undo: self.former.lock().unwrap_or_else(|e| e.into_inner()).contains_key(song),
            job_id,
        })
    }
    async fn fix_song(
        &self,
        song: &str,
        c: ConfirmRequest,
        by: Option<Id>,
    ) -> SvcResult<FixResult> {
        let old = self.song(song)?;
        if c.hide_lyrics == Some(true) || c.hide_lyrics.is_some() && c.is_empty() {
            let mut s = Song { hide_lyrics: c.hide_lyrics == Some(true), ..old };
            s.quality.needs_review &= !s.hide_lyrics;
            library::write_json(&self.lib().join(song).join("song.json"), &s).map_err(|e| e.0)?;
            let _ = self.events.send(ImportEvent::SongChanged(s.id.clone()));
            return Ok(FixResult { song: s, job: None });
        }
        let (dir, words) = (self.lib().join(song), c.lyrics.is_some() || c.candidate.is_some());
        if words && !c.discard_edits && dir.join("chart.prev.json").is_file() {
            return Err(ApiError::new(ErrorCode::Conflict, "the lyrics were corrected by hand"));
        }
        let chart = library::read_json(&dir.join("chart.json")).ok().flatten();
        self.former
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(song.into(), (old.clone(), chart));
        let mut s = Song {
            title: c.title.unwrap_or(old.title.clone()),
            artist: c.artist.unwrap_or(old.artist.clone()),
            lang: c.lang.unwrap_or(old.lang),
            ..old
        };
        (s.quality.needs_review, s.hide_lyrics) = (false, s.hide_lyrics && !words);
        library::write_json(&dir.join("song.json"), &s).map_err(|e| e.0)?;
        let _ = self.events.send(ImportEvent::SongChanged(s.id.clone()));
        let text = c.lyrics.or(c.candidate.map(|_| "示範候選歌詞".into()));
        let job = text.map(|t| {
            self.start(
                s.title.clone(),
                s.artist.clone(),
                Some(s.id.clone()),
                None,
                s.mode,
                vec![Stage::Verify, Stage::Align],
                Some(t),
                by,
            )
        });
        Ok(FixResult { song: s, job })
    }
    async fn undo_fix(&self, song: &str, _: bool) -> SvcResult<FixResult> {
        let now = self.song(song)?;
        let Some((old, chart)) = self.former.lock().unwrap_or_else(|e| e.into_inner()).remove(song)
        else {
            return Err(ApiError::new(ErrorCode::Conflict, "there is nothing to undo"));
        };
        let running: Vec<Id> = self
            .work()
            .iter()
            .filter(|w| active(&w.job) && w.job.song_id.as_deref() == Some(song))
            .map(|w| w.job.id.clone())
            .collect();
        for j in running {
            self.cancel(&j).await?;
        }
        let dir = self.lib().join(song);
        let s = Song {
            title: old.title,
            artist: old.artist,
            lang: old.lang,
            quality: old.quality,
            ..now
        };
        if let Some(c) = chart {
            library::write_json(&dir.join("chart.json"), &c).map_err(|e| e.0)?;
        }
        library::write_json(&dir.join("song.json"), &s).map_err(|e| e.0)?;
        let _ = self.events.send(ImportEvent::SongChanged(s.id.clone()));
        Ok(FixResult { song: s, job: None })
    }
    async fn discard(&self, id: &str) -> SvcResult<()> {
        let song = find(&mut self.work(), id)?.job.song_id.clone();
        self.cancel(id).await?;
        self.work().retain(|w| w.job.id != id || w.job.state == JobState::Cancelled);
        if let Some(s) = song.filter(|s| self.song(s).is_ok_and(|s| !s.confirmed)) {
            let _ = std::fs::remove_dir_all(self.lib().join(&s));
            let _ = self.events.send(ImportEvent::SongChanged(s));
        }
        Ok(())
    }
    async fn reprocess(
        &self,
        song: &str,
        stages: Vec<Stage>,
        by: Option<Id>,
    ) -> SvcResult<ImportJob> {
        let s = self.song(song)?;
        // Reprocessing a simple song upgrades it to full production.
        if s.mode == ImportMode::Simple && stages.iter().any(|x| !SIMPLE.contains(x)) {
            let req = ImportRequest {
                source: ImportSource::Url { url: s.source.url.unwrap_or_default() },
                title: Some(s.title.clone()),
                artist: Some(s.artist.clone()),
                lyrics: None,
                enqueue_room: None,
                playlist_id: None,
                mode: ImportMode::Full,
                temporary: s.temporary,
                for_room: false,
                max_minutes: None,
                duration_ms: None,
                shown_title: None,
                keep: None,
                duet: None,
                again: false,
                lang: None,
                keep_video: None,
            };
            return Ok(self.start(
                s.title,
                s.artist,
                Some(s.id),
                Some(req),
                ImportMode::Full,
                STAGES.to_vec(),
                None,
                by,
            ));
        }
        Ok(self.start(s.title, s.artist, Some(s.id), None, s.mode, stages, None, by))
    }
    async fn lyric_candidates(&self, song: &str) -> SvcResult<Vec<LyricCandidate>> {
        let s = self.song(song)?;
        Ok(demo_lyrics(&s.title, &s.artist, s.duration_ms))
    }
    async fn apply_lyrics(
        &self,
        song: &str,
        choice: LyricChoice,
        by: Option<Id>,
        _: Option<&str>,
    ) -> SvcResult<ImportJob> {
        let s = self.song(song)?;
        let text = match choice {
            LyricChoice::Text(t) => Some(t),
            LyricChoice::Candidate { .. } => None,
        };
        Ok(self.start(
            s.title,
            s.artist,
            Some(s.id),
            None,
            s.mode,
            vec![Stage::Verify, Stage::Align],
            text,
            by,
        ))
    }
    fn subscribe(&self) -> broadcast::Receiver<ImportEvent> {
        self.events.subscribe()
    }
    fn settings_changed(&self, s: &AppSettings) {
        *self.library.write().unwrap_or_else(|e| e.into_inner()) = PathBuf::from(&s.library_path);
    }
}

pub struct DemoSearch;
#[async_trait]
impl MediaSearch for DemoSearch {
    async fn search(
        &self,
        q: &str,
        platform: Option<Platform>,
        limit: usize,
    ) -> SvcResult<Vec<SearchHit>> {
        tokio::time::sleep(Duration::from_millis(350)).await;
        if q.contains("offline") {
            return Err(ApiError::new(ErrorCode::Offline, "demo offline"));
        }
        if q.contains("沒有") {
            return Ok(vec![]);
        }
        let one = |p: Platform, i: usize| {
            let (host, name) = if p == Platform::Bilibili {
                ("www.bilibili.com/video/demo", "Bilibili")
            } else {
                ("www.youtube.com/watch?v=demo", "YouTube")
            };
            SearchHit {
                platform: p,
                external_id: format!("demo-{i}"),
                url: format!("https://{host}{i}"),
                title: format!(
                    "{q}（示範結果 {}）{}",
                    i + 1,
                    ["官方 MV", "現場版", "歌詞版", "翻唱", "伴奏"][i % 5]
                ),
                uploader: format!("{name} 示範頻道 {}", i % 3 + 1),
                duration_ms: Some(180_000 + i as u32 * 13_000),
                thumbnail: Some(format!(
                    "/api/v1/songs/{}/files/cover.jpg",
                    song_id(i % SONGS.len())
                )),
                views: Some(4_200_000.0 / (i + 1) as f64),
                song_id: None,
                album: None,
                list: None,
            }
        };
        Ok((0..limit.min(12))
            .map(|i| {
                one(
                    platform.unwrap_or(if i % 3 == 2 {
                        Platform::Bilibili
                    } else {
                        Platform::Youtube
                    }),
                    i,
                )
            })
            .collect())
    }
    async fn resolve(&self, text: &str) -> SvcResult<Resolved> {
        tokio::time::sleep(Duration::from_millis(350)).await;
        let mut r = Resolved::default();
        // A URL containing list is treated as a 24-song playlist, and fail as a dead link.
        for u in kara_media::sources::find_links(text) {
            let (list, bad) = (u.contains("list"), u.contains("fail"));
            let list = list || u.contains("/album/") || u.contains("/playlist/");
            let server = u.starts_with("library://").then(|| u.split('/').nth(2)).flatten();
            let platform = if server.is_some() {
                Platform::Jellyfin
            } else if u.contains("bilibili") || u.starts_with("BV") {
                Platform::Bilibili
            } else {
                Platform::Youtube
            };
            let (n, key) = (
                if bad {
                    0
                } else if list {
                    24
                } else {
                    1
                },
                crate::util::sha256_hex(u.as_bytes()),
            );
            r.hits.extend((0..n).map(|i| SearchHit {
                platform,
                external_id: format!("{}-{i}", &key[..8]),
                url: if let Some(s) = server.filter(|_| list) {
                    format!("library://{s}/demo{i}")
                } else if list {
                    format!("https://www.youtube.com/watch?v=demo{i}")
                } else {
                    u.clone()
                },
                title: format!("示範歌曲 {}", i + 1),
                uploader: "示範頻道".into(),
                duration_ms: Some(200_000 + i * 7000),
                thumbnail: None,
                views: None,
                song_id: None,
                album: server.map(|_| "示範專輯".into()),
                list: None,
            }));
            r.links.push(kara_media::sources::LinkReport {
                url: u,
                is_list: list,
                title: list.then(|| "示範播放清單".into()),
                total: list.then_some(26),
                found: n as usize,
                unavailable: if list { 2 } else { 0 },
                duplicates: 0,
                truncated: false,
                part_of: None,
                error: bad.then(|| ApiError::new(ErrorCode::SourceUnavailable, "demo failure")),
            });
        }
        r.unavailable = r.links.iter().map(|l| l.unavailable).sum();
        Ok(r)
    }
    /// Songs of the made-up server that [`super::seed_server`] connects.
    async fn search_server(
        &self,
        server: &str,
        q: &str,
        limit: usize,
    ) -> SvcResult<Vec<SearchHit>> {
        tokio::time::sleep(Duration::from_millis(200)).await;
        if q.contains("offline") {
            return Err(ApiError::new(ErrorCode::MusicServerOffline, "demo offline"));
        }
        let hit = |id: String, title: String, i: usize, list: Option<SongList>| SearchHit {
            platform: Platform::Jellyfin,
            external_id: format!("{server}-{}", id.replace('/', "-")),
            url: format!("library://{server}/{id}"),
            title,
            uploader: "示範歌手".into(),
            duration_ms: list.is_none().then_some(190_000 + i as u32 * 9_000),
            thumbnail: Some(format!("/api/v1/songs/{}/files/cover.jpg", song_id(i % SONGS.len()))),
            views: None,
            song_id: None,
            album: list.is_none().then(|| "示範專輯".into()),
            list,
        };
        let list = |kind, count| Some(SongList { kind, count: Some(count) });
        let mut out: Vec<_> = (0..limit.min(4))
            .map(|i| hit(format!("demo{i}"), format!("{q}（收藏 {}）", i + 1), i, None))
            .collect();
        out.push(hit("album/demo".into(), "示範專輯".into(), 4, list(SongListKind::Album, 24)));
        out.push(hit(
            "playlist/demo".into(),
            "示範歌單".into(),
            5,
            list(SongListKind::Playlist, 24),
        ));
        Ok(out)
    }
}

/// The second field is the tools and the Python environment.
pub struct DemoModels(Arc<Mutex<Vec<ModelInfo>>>, Arc<Mutex<Vec<ModelInfo>>>);
impl Default for DemoModels {
    fn default() -> Self {
        let m =
            |id: &str, name: &str, tasks: &[&str], tier, gb: f64, vram, license: &str, state| {
                ModelInfo {
                    id: id.into(),
                    name: format!("{name}（示範）"),
                    tasks: tasks.iter().map(|t| t.to_string()).collect(),
                    tier,
                    bytes: gb * 1e9,
                    vram_mb: vram,
                    license: license.into(),
                    commercial_use: license != "CC-BY-NC-4.0",
                    homepage: "https://huggingface.co".into(),
                    state,
                    progress: if state == ModelState::Ready { 1.0 } else { 0.0 },
                    error: (state == ModelState::Failed).then_some(ErrorCode::ModelFailed),
                }
            };
        Self(
            Arc::new(Mutex::new(vec![
                m(
                    "demo-separation-max",
                    "人聲分離 高品質",
                    &["separation"],
                    ModelTier::Max,
                    0.9,
                    6200,
                    "MIT",
                    ModelState::Ready,
                ),
                m(
                    "demo-separation-light",
                    "人聲分離 輕量",
                    &["separation"],
                    ModelTier::Light,
                    0.07,
                    0,
                    "MIT",
                    ModelState::Missing,
                ),
                m(
                    "demo-asr-zh",
                    "華語辨識",
                    &["asr.zh"],
                    ModelTier::Max,
                    4.6,
                    5200,
                    "Apache-2.0",
                    ModelState::Missing,
                ),
                m(
                    "demo-asr-nan",
                    "台語辨識",
                    &["asr.nan"],
                    ModelTier::Max,
                    4.7,
                    4100,
                    "Apache-2.0",
                    ModelState::Missing,
                ),
                m(
                    "demo-asr-en",
                    "英文辨識",
                    &["asr.en"],
                    ModelTier::Max,
                    4.3,
                    5900,
                    "Apache-2.0",
                    ModelState::Missing,
                ),
                m(
                    "demo-asr-multi",
                    "多語辨識",
                    &["asr.ja", "asr.yue", "asr.ko"],
                    ModelTier::Max,
                    3.5,
                    4800,
                    "Apache-2.0",
                    ModelState::Ready,
                ),
                m(
                    "demo-align",
                    "逐字對時",
                    &["align"],
                    ModelTier::Standard,
                    1.2,
                    1800,
                    "CC-BY-NC-4.0",
                    ModelState::Failed,
                ),
                m(
                    "demo-f0",
                    "音高偵測",
                    &["f0", "notes"],
                    ModelTier::Standard,
                    0.18,
                    900,
                    "MIT",
                    ModelState::Ready,
                ),
            ])),
            Arc::new(Mutex::new(vec![
                m(
                    "yt-dlp",
                    "yt-dlp",
                    &[],
                    ModelTier::Light,
                    0.024,
                    0,
                    "GPL-3.0+",
                    ModelState::Ready,
                ),
                m(
                    "ffmpeg",
                    "FFmpeg",
                    &[],
                    ModelTier::Light,
                    0.083,
                    0,
                    "LGPL-2.1+",
                    ModelState::Ready,
                ),
                m("js-runtime", "Deno", &[], ModelTier::Light, 0.044, 0, "MIT", ModelState::Ready),
                m(
                    "uv",
                    "uv",
                    &[],
                    ModelTier::Light,
                    0.016,
                    0,
                    "Apache-2.0 / MIT",
                    ModelState::Missing,
                ),
                m(
                    "python-env",
                    "Python、PyTorch",
                    &[],
                    ModelTier::Light,
                    2.32,
                    0,
                    "PSF-2.0 / BSD-3-Clause",
                    ModelState::Missing,
                ),
            ])),
        )
    }
}
/// Runs the progress to the end within 6 seconds without downloading anything.
fn pretend(list: &Arc<Mutex<Vec<ModelInfo>>>, id: &str) -> SvcResult<ModelInfo> {
    let set = |list: &Mutex<Vec<ModelInfo>>, id: &str, state, p: f32| {
        let mut a = list.lock().unwrap_or_else(|e| e.into_inner());
        let m = a.iter_mut().find(|m| m.id == id)?;
        (m.state, m.progress) = (state, p);
        Some(m.clone())
    };
    let first = set(list, id, ModelState::Downloading, 0.0)
        .ok_or_else(|| ApiError::new(ErrorCode::NotFound, "model not found"))?;
    let (list, id) = (list.clone(), id.to_string());
    tokio::spawn(async move {
        for i in 1..=20 {
            tokio::time::sleep(Duration::from_millis(300)).await;
            if !list
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .iter()
                .any(|m| m.id == id && m.state == ModelState::Downloading)
            {
                return;
            }
            set(
                &list,
                &id,
                if i == 20 { ModelState::Ready } else { ModelState::Downloading },
                i as f32 / 20.0,
            );
        }
    });
    Ok(first)
}
#[async_trait]
impl ModelService for DemoModels {
    async fn hardware(&self) -> SvcResult<HardwareInfo> {
        Ok(HardwareInfo {
            os: "示範系統".into(),
            cpu: "示範處理器".into(),
            cores: 8,
            threads: 16,
            ram_mb: 65_536,
            gpus: vec![GpuInfo {
                name: "示範顯示卡 12GB".into(),
                vram_total_mb: 12_282,
                vram_free_mb: 9_100,
                cuda: true,
                mps: false,
            }],
            disk_free_gb: 220.0,
            recommended_tier: ModelTier::Max,
        })
    }
    async fn list(&self) -> SvcResult<Vec<ModelInfo>> {
        Ok(self.0.lock().unwrap_or_else(|e| e.into_inner()).clone())
    }
    async fn download(&self, id: &str) -> SvcResult<ModelInfo> {
        pretend(&self.0, id)
    }
    async fn remove(&self, id: &str) -> SvcResult<()> {
        let mut a = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let m = a
            .iter_mut()
            .find(|m| m.id == id)
            .ok_or_else(|| ApiError::new(ErrorCode::NotFound, "model not found"))?;
        (m.state, m.progress) = (ModelState::Missing, 0.0);
        Ok(())
    }
    async fn cancel_download(&self, id: &str) -> SvcResult<()> {
        if let Some(m) =
            self.1.lock().unwrap_or_else(|e| e.into_inner()).iter_mut().find(|m| m.id == id)
        {
            (m.state, m.progress) = (ModelState::Missing, 0.0);
            return Ok(());
        }
        self.remove(id).await
    }
    async fn plan(&self, r: PlanRequest) -> SvcResult<DownloadPlan> {
        let tier = match r.tier {
            None | Some(ModelTier::Auto) => ModelTier::Max,
            Some(t) => t,
        };
        let languages = r.languages.unwrap_or_else(|| {
            AppSettings::for_scenario(Scenario::Personal, String::new()).models.languages
        });
        let code = |l: &Lang| crate::db::enum_str(l);
        let all = self.list().await?;
        let mut items: Vec<PlanItem> = vec![];
        for m in &all {
            let light = m.id.ends_with("light");
            if tier == ModelTier::Off
                || (tier == ModelTier::Light) != light && m.tasks.iter().any(|t| t == "separation")
                || tier == ModelTier::Light && m.tier == ModelTier::Max
            {
                continue;
            }
            let langs: Vec<Lang> = languages
                .iter()
                .copied()
                .filter(|l| {
                    m.tasks.iter().any(|t| t.split_once('.').is_some_and(|x| x.1 == code(l)))
                })
                .collect();
            let per_language = m.tasks.iter().any(|t| t.contains('.'));
            if per_language && langs.is_empty() {
                continue;
            }
            let tasks = m
                .tasks
                .iter()
                .filter(|t| t.split_once('.').is_none_or(|x| langs.iter().any(|l| code(l) == x.1)))
                .cloned()
                .collect();
            items.push(PlanItem {
                id: m.id.clone(),
                kind: PlanKind::Model,
                name: m.name.clone(),
                tasks,
                languages: langs,
                bytes: m.bytes,
                approximate: false,
                license: m.license.clone(),
                commercial_use: m.commercial_use,
                homepage: m.homepage.clone(),
                state: m.state,
                progress: m.progress,
                error: m.error,
            });
        }
        let unused = all
            .iter()
            .filter(|m| m.state == ModelState::Ready && !items.iter().any(|i| i.id == m.id))
            .map(|m| m.id.clone())
            .collect();
        let extra = self.1.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let python = matches!(tier, ModelTier::Max | ModelTier::Standard);
        let installed = extra.iter().any(|m| m.id == "python-env" && m.state == ModelState::Ready);
        for m in extra.into_iter().filter(|m| match m.id.as_str() {
            "python-env" => python,
            "uv" => python && !installed,
            _ => true,
        }) {
            let kind = if m.id == "python-env" { PlanKind::Runtime } else { PlanKind::Tool };
            items.push(PlanItem {
                id: m.id,
                kind,
                name: m.name,
                tasks: vec![],
                languages: vec![],
                bytes: m.bytes,
                approximate: true,
                license: m.license,
                commercial_use: true,
                homepage: m.homepage,
                state: m.state,
                progress: m.progress,
                error: m.error,
            });
        }
        let defaults =
            items.iter().flat_map(|i| i.tasks.iter().map(|t| (t.clone(), i.id.clone()))).collect();
        Ok(DownloadPlan { tier, languages, items, free_bytes: 220e9, unused, defaults })
    }
    async fn install(&self, ids: Vec<String>) -> SvcResult<()> {
        for id in &ids {
            let list =
                if self.1.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|m| m.id == *id) {
                    &self.1
                } else {
                    &self.0
                };
            pretend(list, id)?;
        }
        Ok(())
    }
    async fn repair_python(&self) -> SvcResult<()> {
        if self
            .1
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .any(|m| m.id == "python-env" && m.state == ModelState::Downloading)
        {
            return Err(ApiError::new(ErrorCode::Conflict, "already installing"));
        }
        pretend(&self.1, "python-env").map(drop)
    }
    async fn options(&self) -> SvcResult<ModelOptions> {
        Ok(ModelOptions {
            presets: vec![],
            current: None,
            choices: Default::default(),
            bytes: 0.0,
            vram_mb: 0,
            blocked: None,
        })
    }
    async fn check(&self, _: &ModelSettings) -> SvcResult<()> {
        Ok(())
    }
    async fn tiers(&self) -> SvcResult<Vec<TierInfo>> {
        let all = self.list().await?;
        Ok([ModelTier::Max, ModelTier::Standard, ModelTier::Light, ModelTier::Off]
            .map(|tier| {
                let pick: Vec<&ModelInfo> = match tier {
                    ModelTier::Max => all.iter().collect(),
                    ModelTier::Standard => {
                        all.iter().filter(|m| m.tier != ModelTier::Max).collect()
                    }
                    _ => vec![],
                };
                TierInfo {
                    tier,
                    bytes: pick.iter().map(|m| m.bytes).sum(),
                    vram_mb: pick.iter().map(|m| m.vram_mb).max().unwrap_or(0),
                    models: pick
                        .iter()
                        .flat_map(|m| {
                            m.tasks
                                .iter()
                                .map(|t| TaskModel { task: t.clone(), model_id: m.id.clone() })
                        })
                        .collect(),
                }
            })
            .into())
    }
    async fn tools(&self, check: bool) -> SvcResult<Vec<ToolInfo>> {
        let t =
            |id: &str, state: &str, v: Option<&str>, origin: Option<&str>, latest: Option<&str>| {
                ToolInfo {
                    id: id.into(),
                    state: state.into(),
                    version: v.map(Into::into),
                    origin: origin.map(Into::into),
                    path: None,
                    previous: None,
                    latest: latest.filter(|_| check).map(Into::into),
                    updating: None,
                    error: None,
                }
            };
        Ok(vec![
            t("yt-dlp", "outdated", Some("2026.08.01"), Some("managed"), Some("2026.12.20")),
            t("ffmpeg", "ready", Some("8.0"), Some("system"), None),
            t("js-runtime", "ready", Some("deno 2.6.0"), Some("managed"), None),
            t("uv", "missing", None, None, Some("0.9.18")),
        ])
    }
    async fn update_tool(&self, _: &str) -> SvcResult<()> {
        Err(ApiError::new(ErrorCode::FeatureDisabled, "tools are not updated in the demo"))
    }
    async fn rollback_tool(&self, _: &str) -> SvcResult<()> {
        Err(ApiError::new(ErrorCode::FeatureDisabled, "tools are not updated in the demo"))
    }
}
