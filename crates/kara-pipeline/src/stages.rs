//! What each stage does. Stages read and write the song package, so any of them can run again after
//! a restart. A failed stage does not stop the others: the song stays usable with whatever is
//! finished.

use crate::naming::SAME_LENGTH_MS;
use crate::{
    Library, PipelineError, PipelineEvent, Result, analysis,
    duet::{
        self, Duo, Levels, PAIR, PAIR_FILES, SINGERS, Singers, Split, Sung, VOICE_NOTES, VOICES,
    },
    jobs::{Asked, JobKind, LyricsChoice, Said},
    lang::{LangBy, Signals, SongLanguage, chinese_hint, heard_as, script},
    names,
    naming::{self, Reading},
    pipeline::{Clock, Job, Pipeline, Wait, api_error, fresh_song_id, lock, now},
    ports::{FetchPlan, Fetched, Judged, LyricQuery, MediaInput, MediaMeta, Named, Sheet, Verdict},
    post, sections,
};
use futures_util::{StreamExt, stream};
#[path = "redo.rs"]
pub(crate) mod redo;
/// The question to the person who added a song.
#[path = "review.rs"]
pub(crate) mod review;
use crate::jobs::BY_NAME;
use kara_core::{
    Chart, ErrorCode, F0Track, GuessSource, ImportMode, ImportRequest, InfoRequest, JobNote,
    JobState, Lang, Line, LyricCandidate, LyricOrigin, ModelAnswer, ModelRequest, NeededItem, Note,
    PACKAGE_VERSION, Part, Readiness, Song, SongGuess, SourceRef, Stage, StageState, StemKind,
};
use kara_ml::{
    AlignLine, AlignRequest, AlignedLine, HeardSegment, MelodyRequest, PairRequest, Quality,
    ReadingLine, ReadingsRequest, SeparateRequest, SungToken, TaskCtx, TaskEvent, TitleQuestion,
    TranscribeRequest, VoicesRequest, WordReadings, Work, native::energy,
};
use serde::{Deserialize, Serialize};
use std::{
    path::PathBuf,
    sync::{Arc, atomic::Ordering::Relaxed},
    time::Duration,
};

const HEARD: &str = "heard.json";
const SHEETS: &str = "sheets.json";
const LATER: &str = "search-later.json";
const NOTES: &str = "notes.json";
/// Where the melody model heard talking.
const TALK: &str = "talk.json";
const EVIDENCE: &str = "evidence.json";
const SOURCE: &str = "source.json";
/// Lines whose times come from people, see `post::prefer_source`.
const TIMING: &str = "timing.json";
/// The answer to the question about missing models, see `JobRecord::answered`.
pub(crate) const MODELS: &str = "models.json";
/// Whether a person has corrected the chart by hand since the lyrics were made.
const EDITED: &str = "edited.json";
/// Readings that a person has typed.
const READINGS: &str = "readings.json";
/// How many search results are downloaded and compared.
const COMPARE: usize = 6;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Heard {
    lang: Lang,
    quality: Quality,
    segments: Vec<HeardSegment>,
}
impl Heard {
    /// A recogniser that can tell heard no words at all.
    pub(crate) fn nobody_sings(&self) -> bool {
        self.quality == Quality::High && self.chars() == 0
    }
    fn chars(&self) -> usize {
        self.segments.iter().map(|s| s.text.chars().filter(|c| c.is_alphanumeric()).count()).sum()
    }
}
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Evidence {
    origin: LyricOrigin,
    match_score: Option<f32>,
    trusted: bool,
    doubtful: bool,
    /** See [`crate::ports::Verified::cut`]. */
    #[serde(default)]
    cut: bool,
    #[serde(default)]
    bpm: Option<f32>,
    #[serde(default)]
    beats_ms: Vec<u32>,
    #[serde(default)]
    downbeats_ms: Vec<u32>,
    /** The words have times of their own in the source. */
    #[serde(default)]
    word_sync: bool,
    /** Which candidate the lyrics come from. */
    #[serde(default)]
    external_id: Option<String>,
    #[serde(default)]
    duration_ms: Option<u32>,
    /** Nobody sings in it. */
    #[serde(default)]
    wordless: bool,
    /** Recognition was of no use, see [`by_pattern`]. */
    #[serde(default)]
    by_pattern: bool,
    /** Result of the comparison with the recording, if there was one. */
    #[serde(default)]
    verdict: Option<Verdict>,
    /** How the language was decided. */
    #[serde(default)]
    lang: Option<SongLanguage>,
}
impl Evidence {
    fn of(s: &Sheet) -> Self {
        Self {
            origin: s.origin,
            word_sync: s.has_word_sync,
            external_id: Some(s.external_id.clone()).filter(|x| !x.is_empty()),
            duration_ms: s.duration_ms,
            ..Default::default()
        }
    }
}

enum Outcome {
    Done,
    Skipped,
    /** Something has to be downloaded first. */
    Ask(Asked),
    /** Other models were chosen meanwhile. */
    Again,
}
use Outcome::{Done, Skipped};

pub(crate) async fn run(p: &Arc<Pipeline>, j: &Arc<Job>) -> Result<()> {
    let what = lock(&j.rec).what.clone();
    let fetched = lock(&j.rec).stage(Stage::Fetch).state == StageState::Done;
    if !fetched && let JobKind::Import { request, input } = &what {
        stage(p, j, Stage::Fetch, |ctx| {
            fetch(p.clone(), j.clone(), request.clone(), input.clone(), ctx)
        })
        .await?;
        let known = lock(&j.rec).stage(Stage::Package).state == StageState::Skipped;
        if let Some(e) = lock(&j.rec).job.error.clone() {
            return Err(e.into());
        }
        // The song was in the library already.
        if known {
            return Ok(());
        }
    }
    let id = lock(&j.rec).subject().ok_or_else(|| PipelineError::internal("job without a song"))?;
    if crate::library::is_draft(&id) {
        // Interrupted after the last step.
        if p.library.get(&id).is_none()
            && lock(&j.rec)
                .job
                .stages
                .iter()
                .all(|s| matches!(s.state, StageState::Done | StageState::Skipped))
        {
            return Ok(());
        }
        work_on(p, j, &id, &what).await?;
        return p.put_in_place(j).await;
    }
    work_on(p, j, &id, &what).await
}
async fn work_on(p: &Arc<Pipeline>, j: &Arc<Job>, id: &str, what: &JobKind) -> Result<()> {
    let id = id.to_string();
    let song = p.library.require(&id)?;
    let ready = || {
        let sent = lock(&j.rec).ready_sent;
        if !sent
            && let JobKind::Import { request, .. } = what
            && let Some(song) = p.library.get(&id)
            && song.readiness.playable
        {
            p.change(j, true, |r| r.ready_sent = true);
            let (requested_by, playlists) = asked_by(j);
            p.emit(PipelineEvent::SongReady {
                song: (*song).clone(),
                job_id: j.id.clone(),
                enqueue_room: request.enqueue_room.clone(),
                requested_by,
                playlists,
            });
        }
    };
    let mode = || lock(&j.rec).job.mode;
    if mode() == ImportMode::Simple {
        // Nothing here touches a model, not even to ask what is installed.
        if song.mode != ImportMode::Simple {
            publish(p, p.library.update(&id, |s| s.mode = ImportMode::Simple)?)
        }
        ready();
        stage(p, j, Stage::Lyrics, |ctx| {
            lyrics(p.clone(), j.clone(), id.clone(), what.clone(), ctx)
        })
        .await?;
        if mode() == ImportMode::Simple {
            p.ask(j, &id, false, false).await
        }
        // The job may become a full one at any moment; `finish` notices if it happens after this.
        if mode() == ImportMode::Simple {
            stage(p, j, Stage::Package, |ctx| package(p.clone(), j.clone(), id.clone(), ctx))
                .await?
        }
        if mode() == ImportMode::Simple {
            return Ok(());
        }
    }
    p.change(j, false, |r| {
        if r.job.stages.iter().any(|s| s.state == StageState::Pending)
            && r.stage(Stage::Package).state == StageState::Done
        {
            r.stage_mut(Stage::Package).state = StageState::Pending
        }
    });
    let was_simple = p.library.require(&id)?.mode == ImportMode::Simple;
    if was_simple {
        publish(p, p.library.update(&id, |s| s.mode = ImportMode::Full)?)
    }
    let r = full(p, j, &id, what, &ready).await;
    // Without a single result it is still what it was.
    if was_simple && p.library.get(&id).is_some_and(|s| !s.readiness.stems && !s.readiness.melody) {
        publish(p, p.library.update(&id, |s| s.mode = ImportMode::Simple)?)
    }
    r
}

fn asked_by(j: &Job) -> (Option<String>, Vec<String>) {
    let r = lock(&j.rec);
    (r.job.requested_by.clone(), r.playlists.clone())
}

async fn full(
    p: &Arc<Pipeline>,
    j: &Arc<Job>,
    id: &str,
    what: &JobKind,
    ready: &(impl Fn() + Sync),
) -> Result<()> {
    let stems = async {
        stage(p, j, Stage::Separate, |ctx| separate(p.clone(), j.clone(), id.to_string(), ctx))
            .await?;
        ready();
        Ok::<(), PipelineError>(())
    };
    let state = |s| lock(&j.rec).stage(s).state;
    let words = async {
        let new = state(Stage::Lyrics) == StageState::Pending;
        stage(p, j, Stage::Lyrics, |ctx| {
            lyrics(p.clone(), j.clone(), id.to_string(), what.clone(), ctx)
        })
        .await?;
        if new {
            p.ask(j, id, false, false).await
        }
        Ok(())
    };
    tokio::try_join!(stems, words)?;
    stage(p, j, Stage::Transcribe, |ctx| transcribe(p.clone(), j.clone(), id.to_string(), ctx))
        .await?;
    // The user may have answered while the models were listening. Then the rest need not be done
    // twice.
    while state(Stage::Verify) == StageState::Pending && lock(&j.rec).look_again() {
        p.change(j, true, |r| r.follow_name());
        let what = lock(&j.rec).what.clone();
        stage(p, j, Stage::Lyrics, |ctx| {
            lyrics(p.clone(), j.clone(), id.to_string(), what.clone(), ctx)
        })
        .await?;
        stage(p, j, Stage::Transcribe, |ctx| transcribe(p.clone(), j.clone(), id.to_string(), ctx))
            .await?;
    }
    let what = lock(&j.rec).what.clone();
    let new = state(Stage::Verify) == StageState::Pending;
    stage(p, j, Stage::Verify, |ctx| {
        verify(p.clone(), j.clone(), id.to_string(), what.clone(), ctx)
    })
    .await?;
    if new && state(Stage::Verify) == StageState::Done {
        p.ask(j, id, true, false).await
    }
    stage(p, j, Stage::Align, |ctx| align(p.clone(), j.clone(), id.to_string(), ctx)).await?;
    stage(p, j, Stage::Melody, |ctx| melody(p.clone(), j.clone(), id.to_string(), ctx)).await?;
    stage(p, j, Stage::Package, |ctx| package(p.clone(), j.clone(), id.to_string(), ctx)).await
}

/// Free space an import needs before it starts downloading.
const MIN_FREE: u64 = 2 << 30;
/// When to try again after a network error. Imports run overnight, so a lost connection may take
/// hours to return.
const RETRIES: [u32; 8] = [10, 30, 120, 600, 1800, 3600, 3600, 3600];
fn retry_after(s: Stage, e: &PipelineError, tries: usize, temporary: bool) -> Option<Duration> {
    let most = match e.code {
        // Nobody wants a one-off song that turns up hours later.
        ErrorCode::Offline | ErrorCode::RateLimited if temporary => 3,
        // The rest of the song should not wait long for lyrics.
        ErrorCode::Offline | ErrorCode::RateLimited => {
            if s == Stage::Lyrics {
                2
            } else {
                RETRIES.len()
            }
        }
        // A video that was removed looks much the same as a site with a problem, and a refused file
        // may work a moment later.
        ErrorCode::SourceUnavailable | ErrorCode::SourceToolOutdated if s == Stage::Fetch => 2,
        _ => 0,
    };
    // Tests wait milliseconds, but the longest wait stays far longer than anything a busy computer
    // adds.
    let unit = |n| {
        if !cfg!(test) {
            Duration::from_secs(1)
        } else if n < 3600 {
            Duration::from_millis(1)
        } else {
            Duration::from_millis(10)
        }
    };
    RETRIES[..most].get(tries).map(|&n| unit(n) * n)
}

/// Runs one stage unless it is finished. Returns an error only when the whole job has to stop.
async fn stage<F: Future<Output = Result<Outcome>>>(
    p: &Arc<Pipeline>,
    j: &Arc<Job>,
    s: Stage,
    f: impl Fn(TaskCtx) -> F,
) -> Result<()> {
    if matches!(lock(&j.rec).stage(s).state, StageState::Done | StageState::Skipped) {
        return Ok(());
    }
    let mut tries = 0;
    // The question that was open when the program ended.
    let open = lock(&j.rec).asked.clone().filter(|a| a.stage == s);
    if let Some(a) = open {
        wait_for_models(p, j, a, None).await?
    }
    loop {
        // The turn ends with the attempt, so other songs go on while this one waits.
        match attempt(p, j, s, &f).await {
            Ok(Outcome::Ask(a)) => {
                // An answer to an earlier question did not help here.
                let tried = {
                    let r = lock(&j.rec);
                    r.models.map(|m| (m, r.told))
                };
                p.change(j, false, |r| r.models = None);
                wait_for_models(p, j, a, tried).await?
            }
            Ok(Outcome::Again) => {
                tracing::info!(job = %j.id, stage = ?s, "other models were chosen, starting this step again");
                j.attended.store(true, Relaxed)
            }
            Ok(o) => {
                p.change(j, true, |r| {
                    let st = r.stage_mut(s);
                    st.state =
                        if matches!(o, Done) { StageState::Done } else { StageState::Skipped };
                    st.progress = 1.0;
                    r.interrupted = 0
                });
                return Ok(());
            }
            Err(e) if e.is_fatal() => return Err(e),
            Err(e) => {
                tracing::warn!(job = %j.id, stage = ?s, error = %e, tries, "stage failed");
                let Some(wait) = retry_after(s, &e, tries, lock(&j.rec).job.temporary) else {
                    p.change(j, true, |r| {
                        r.stage_mut(s).state = StageState::Failed;
                        r.fail(api_error(&e))
                    });
                    // Without media there is nothing to go on with; `run` stops when it sees the
                    // error.
                    return Ok(());
                };
                tries += 1;
                p.change(j, true, |r| {
                    let st = r.stage_mut(s);
                    (st.state, st.progress) = (StageState::Pending, 0.0);
                    if r.job.stages.iter().all(|s| s.state != StageState::Running) {
                        r.job.state = JobState::Queued
                    }
                    // Nothing else can happen before the download, so the reason for the wait is
                    // shown.
                    if s == Stage::Fetch {
                        r.job.error = Some(api_error(&e))
                    }
                });
                j.resting.store(true, Relaxed);
                let stop = tokio::select! { _ = j.cancel.cancelled() => true, _ = tokio::time::sleep(wait) => false, _ = j.wake.notified() => { tries = 0; false } };
                j.resting.store(false, Relaxed);
                if stop {
                    return Err(PipelineError::cancelled());
                }
                if s == Stage::Fetch {
                    p.change(j, false, |r| r.job.error = None)
                }
            }
        }
    }
}
async fn attempt<F: Future<Output = Result<Outcome>>>(
    p: &Arc<Pipeline>,
    j: &Arc<Job>,
    s: Stage,
    f: &impl Fn(TaskCtx) -> F,
) -> Result<Outcome> {
    let turn = match s {
        Stage::Fetch => {
            let kept = lock(&j.place).take();
            Some(kept.unwrap_or_else(|| p.download_turn(j)))
        }
        Stage::Separate | Stage::Transcribe | Stage::Align | Stage::Melody => Some(p.model_turn(j)),
        _ => None,
    };
    let turn = match turn {
        Some(mut turn) => {
            // Only a wait that people notice counts as queued; otherwise the state would flicker
            // between stages.
            let soon = tokio::time::timeout(Duration::from_millis(400), &mut turn).await;
            Some(match soon {
                Ok(t) => t,
                Err(_) => {
                    p.wait(j, Wait::Turn);
                    tokio::select! { _ = j.cancel.cancelled() => return Err(PipelineError::cancelled()), t = turn => { p.wait(j, Wait::No); t } }
                }
            })
        }
        None => None,
    };
    if j.cancel.is_cancelled() {
        return Err(PipelineError::cancelled());
    }
    p.change(j, true, |r| {
        let st = r.stage_mut(s);
        st.state = StageState::Running;
        st.progress = 0.0
    });
    let (ctx, clock): (TaskCtx, Clock) = p.task(j, s);
    let stop = ctx.cancel.clone();
    let mut chosen = p.chosen();
    let r = tokio::select! {
        r = f(ctx) => r,
        // Stages stop by themselves; this is for one that does not.
        _ = async { j.cancel.cancelled().await; tokio::time::sleep(Duration::from_secs(30)).await } => Err(PipelineError::cancelled()),
        // It only waits, so nothing is lost. The models are looked up again, and asked for if they
        // are missing.
        _ = p.outdated(j, s, &mut chosen) => { stop.cancel(); Ok(Outcome::Again) }
        _ = p.hung(j, &clock) => { stop.cancel(); Err(PipelineError::internal("no sign of progress for too long")) }
    };
    p.clear_wait(j, s);
    // Nothing uses the models after the melody.
    if let (
        Ok(Done | Skipped | Outcome::Again),
        Some(t),
        Stage::Separate | Stage::Transcribe | Stage::Align,
    ) = (&r, turn, s)
    {
        p.keep_turn(j, t)
    }
    let r = if j.cancel.is_cancelled() { Err(PipelineError::cancelled()) } else { r };
    let song_ms = lock(&j.rec).song_ms;
    if let (Ok(Done), Some(ms)) = (&r, song_ms) {
        p.eta.learn(s, clock.ms(), ms)
    }
    r
}

/// Whether a stage can start.
enum Gate {
    /** `instead`: with other models than the usual ones. */
    Go {
        instead: bool,
    },
    /** The user does without this. */
    Leave,
    Ask(Asked),
}

/// Nothing is downloaded before the user has seen it and agreed. `lang` is set if the choice of
/// models depends on it.
async fn gate(
    p: &Pipeline,
    j: &Job,
    stage: Stage,
    work: Work,
    lang: Option<Lang>,
    ctx: &mut TaskCtx,
) -> Gate {
    let n = p.engine.needs(work).await;
    if n.missing.is_empty() {
        return Gate::Go { instead: false };
    }
    let outside = match lang {
        Some(l) => outside(p, l).await,
        None => false,
    };
    // An answer from before it was known that this is a language which nobody chose does not count.
    let answer = {
        let r = lock(&j.rec);
        r.models.filter(|_| !outside || r.told == lang)
    };
    match answer {
        Some(ModelAnswer::UseInstalled | ModelAnswer::LyricsOnly) if n.substitute => {
            ctx.installed_only = true;
            Gate::Go { instead: true }
        }
        Some(ModelAnswer::LyricsOnly) => Gate::Leave,
        _ => Gate::Ask(Asked { stage, work: vec![work], lang }),
    }
}
/// A language with models of its own that is not among those the user sings in.
async fn outside(p: &Pipeline, l: Lang) -> bool {
    let chosen = p.engine.capabilities().await.languages;
    !matches!(l, Lang::Unknown | Lang::Other) && !chosen.is_empty() && !chosen.contains(&l)
}

/// What to ask. `None` if nothing is missing any more. Lists what the later stages will want as
/// well, so that the user is asked once.
async fn request(p: &Pipeline, j: &Job, a: &Asked) -> Option<ModelRequest> {
    if a.stage == Stage::Fetch {
        let JobKind::Import { input, .. } = lock(&j.rec).what.clone() else { return None };
        let items = p.media.missing(&input).await;
        return (!items.is_empty()).then_some(ModelRequest {
            items,
            lang: None,
            can_use_installed: false,
            can_skip: false,
            error: None,
        });
    }
    let (song, waiting) = {
        let r = lock(&j.rec);
        (
            r.subject(),
            r.job
                .stages
                .iter()
                .filter(|s| s.state == StageState::Pending)
                .map(|s| s.stage)
                .collect::<Vec<_>>(),
        )
    };
    let song = p.library.get(&song?)?;
    let known = [a.lang.unwrap_or_default(), song.lang].into_iter().find(|l| *l != Lang::Unknown);
    let langs = match known {
        Some(l) => vec![l],
        None => Some(p.engine.capabilities().await.languages)
            .filter(|l| !l.is_empty())
            .unwrap_or(vec![Lang::Unknown]),
    };
    let mut later = vec![];
    for s in waiting {
        match s {
            Stage::Separate => later.push(Work::Separate),
            Stage::Transcribe => {
                if known.is_none() {
                    later.push(Work::DetectLanguage)
                }
                later.extend(langs.iter().map(|l| Work::Transcribe(*l)))
            }
            Stage::Align => later.extend(langs.iter().map(|l| Work::Align(*l))),
            Stage::Melody => later.push(Work::Melody),
            _ => {}
        }
    }
    let mut items: Vec<NeededItem> = vec![];
    let mut extra = vec![];
    let (mut blocked, mut substitute) = (false, true);
    for (w, now) in a
        .work
        .iter()
        .map(|w| (*w, true))
        .chain(later.into_iter().filter(|w| !a.work.contains(w)).map(|w| (w, false)))
    {
        let n = p.engine.needs(w).await;
        blocked |= now && !n.missing.is_empty();
        substitute &= n.missing.is_empty() || n.substitute;
        items.extend(n.missing);
        extra.extend(n.extra);
    }
    if !blocked {
        return None;
    }
    let mut seen = std::collections::BTreeSet::new();
    items.extend(extra);
    items.retain(|i| seen.insert(i.id.clone()));
    let words = song.readiness.lyrics
        || p.library
            .work::<Vec<Sheet>>(&song.id, SHEETS)
            .ok()
            .flatten()
            .is_some_and(|s| !s.is_empty());
    let lang = match a.lang {
        Some(l) if outside(p, l).await => Some(l),
        _ => None,
    };
    Some(ModelRequest { items, lang, can_use_installed: substitute, can_skip: words, error: None })
}

/// Shows the question and returns once the stage can be tried again. Holds no turn, so other songs
/// go on. `tried`: the answer that did not help, and the language it was for.
async fn wait_for_models(
    p: &Arc<Pipeline>,
    j: &Arc<Job>,
    a: Asked,
    tried: Option<(ModelAnswer, Option<Lang>)>,
) -> Result<()> {
    const LOOK: Duration =
        if cfg!(test) { Duration::from_millis(5) } else { Duration::from_secs(2) };
    /// A lost connection comes back; until then the reason is shown.
    const AGAIN: Duration = Duration::from_secs(300);
    // The answer may take hours.
    if a.stage == Stage::Fetch {
        lock(&j.title).take();
    }
    p.leave_turn(j);
    p.change(j, true, |r| {
        let st = r.stage_mut(a.stage);
        (st.state, st.progress) = (StageState::Pending, 0.0);
        r.asked = Some(a.clone())
    });
    let mut failed: Option<(PipelineError, tokio::time::Instant)> = None;
    // Nobody sits in front of a list of imports at a party. The song has to reach the screen with
    // what is there.
    let alone = lock(&j.rec).job.for_room && a.stage != Stage::Fetch && !j.attended.load(Relaxed);
    let r = loop {
        // Installed by now, perhaps from the settings page.
        let Some(mut q) = request(p, j, &a).await else { break Ok(()) };
        if lock(&j.rec).models.is_some() {
            break Ok(());
        }
        // Once per song is enough, unless it is about other models.
        let known = lock(&j.rec).answered.clone().filter(|k| {
            tried != Some((k.answer, a.lang)) && q.items.iter().all(|i| k.models.contains(&i.id))
        });
        let fits = known.filter(|k| match k.answer {
            ModelAnswer::Download => false,
            ModelAnswer::UseInstalled => q.can_use_installed,
            ModelAnswer::LyricsOnly => q.can_skip,
        });
        if let Some(k) = fits {
            p.change(j, true, |r| (r.models, r.told) = (Some(k.answer), a.lang));
            break Ok(());
        }
        if failed
            .as_ref()
            .is_some_and(|(e, at)| e.code == ErrorCode::Offline && at.elapsed() > AGAIN)
        {
            failed = None
        }
        let ids: Vec<String> = q.items.iter().map(|i| i.id.clone()).collect();
        if failed.is_none() && p.engine.permitted(&ids) {
            // Installs its programs itself.
            if a.stage == Stage::Fetch {
                break Ok(());
            }
            p.change(j, true, |r| r.job.needs_models = None);
            let (ctx, _) = p.task(j, a.stage);
            p.wait(j, Wait::Download(a.stage));
            let done = tokio::select! { _ = j.cancel.cancelled() => Err(PipelineError::cancelled()), r = p.engine.install(&ids, &ctx) => r.map_err(PipelineError::from) };
            p.wait(j, Wait::No);
            p.change(j, true, |r| r.stage_mut(a.stage).progress = 0.0);
            // The answer that started this may only be signalled now. It must not hide a failure
            // and start the same download again.
            let _ = futures_util::FutureExt::now_or_never(j.wake.notified());
            match done {
                Err(e) if j.cancel.is_cancelled() => break Err(e),
                Err(e) => {
                    tracing::warn!(job = %j.id, error = %e, "models could not be installed");
                    failed = Some((e, tokio::time::Instant::now()))
                }
                Ok(()) if request(p, j, &a).await.is_none() => break Ok(()),
                Ok(()) => {
                    failed = Some((
                        PipelineError::new(
                            ErrorCode::ModelMissing,
                            "the download finished, but models are still missing",
                        ),
                        tokio::time::Instant::now(),
                    ))
                }
            }
        }
        if alone {
            let tried = matches!(tried, Some((ModelAnswer::UseInstalled, l)) if l == a.lang);
            let answer = if q.can_use_installed && !tried {
                ModelAnswer::UseInstalled
            } else {
                ModelAnswer::LyricsOnly
            };
            tracing::info!(job = %j.id, ?answer, "models are missing and nobody is there to decide");
            p.change(j, true, |r| {
                (r.models, r.told) = (Some(answer), a.lang);
                if !r.job.notes.contains(&JobNote::WithoutModels) {
                    r.job.notes.push(JobNote::WithoutModels)
                }
            });
            break Ok(());
        }
        q.error = failed.as_ref().map(|f| api_error(&f.0));
        let new = {
            let r = lock(&j.rec);
            r.job.needs_models.as_ref() != Some(&q) || r.told != a.lang
        };
        p.wait(j, Wait::Models);
        if new {
            p.change(j, true, |r| {
                r.told = a.lang;
                r.job.needs_models = Some(q)
            })
        }
        j.resting.store(true, Relaxed);
        let next = tokio::select! { _ = j.cancel.cancelled() => Err(PipelineError::cancelled()), _ = j.wake.notified() => { failed = None; Ok(()) } _ = tokio::time::sleep(LOOK) => Ok(()) };
        j.resting.store(false, Relaxed);
        if let Err(e) = next {
            break Err(e);
        }
    };
    p.wait(j, Wait::No);
    p.change(j, true, |r| {
        (r.asked, r.job.needs_models) = (None, None);
        if r.job.stages.iter().all(|s| s.state != StageState::Running) {
            r.job.state = JobState::Queued
        }
    });
    r
}

/// Runs blocking or CPU-bound work off the async threads.
async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| PipelineError::internal(format!("task failed: {e}")))?
}
fn publish(p: &Pipeline, song: Arc<Song>) {
    if !crate::library::is_draft(&song.id) {
        p.emit(PipelineEvent::SongUpdated((*song).clone()))
    }
}
pub(crate) fn note_edit(lib: &Library, id: &str) -> Result<()> {
    lib.save_work(id, EDITED, &true)
}

/// A reading that no model may change, as long as the line says the same.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct ByHand {
    line: String,
    text: String,
    start: usize,
    len: usize,
}
fn text_of(l: &Line) -> String {
    l.tokens.iter().map(|t| t.text.as_str()).collect()
}
/// Remembers which readings differ between the two.
pub(crate) fn note_readings(lib: &Library, old: &Chart, new: &Chart) -> Result<()> {
    fn spans(l: &Line) -> Vec<(usize, usize, Option<&str>)> {
        let mut at = 0;
        l.tokens
            .iter()
            .map(|t| {
                let n = t.text.chars().count();
                at += n;
                (at - n, n, t.ruby.as_deref().filter(|r| !r.is_empty()))
            })
            .collect()
    }
    let was: std::collections::HashMap<&str, &Line> =
        old.lines.iter().map(|l| (l.id.as_str(), l)).collect();
    let mut made: Vec<ByHand> = vec![];
    for l in &new.lines {
        let Some(o) = was.get(l.id.as_str()).filter(|o| text_of(o) == text_of(l)) else { continue };
        let (now, before) = (spans(l), spans(o));
        made.extend(
            now.iter()
                .filter(|s| {
                    !before.contains(s)
                        && (s.2.is_some()
                            || before
                                .iter()
                                .any(|b| b.2.is_some() && b.0 < s.0 + s.1 && b.0 + b.1 > s.0))
                })
                .map(|s| ByHand { line: l.id.clone(), text: text_of(l), start: s.0, len: s.1 }),
        );
    }
    if made.is_empty() {
        return Ok(());
    }
    let mut all = lib.work::<Vec<ByHand>>(&new.song_id, READINGS)?.unwrap_or_default();
    all.retain(|b| !made.contains(b));
    all.extend(made);
    lib.save_work(&new.song_id, READINGS, &all)
}
/// Readings that came with the lyrics or from a person: line, first character, length.
fn kept_readings(
    p: &Pipeline,
    id: &str,
    lines: &[Line],
    lang: Lang,
) -> Result<Vec<(usize, usize, usize)>> {
    let by_hand = p.library.work::<Vec<ByHand>>(id, READINGS)?;
    // Edited before readings were written down one by one.
    let unknown = by_hand.is_none() && p.library.work::<bool>(id, EDITED)?.unwrap_or(false);
    let ev: Evidence = p.library.work(id, EVIDENCE)?.unwrap_or_default();
    let sheets = p.library.work::<Vec<Sheet>>(id, SHEETS)?.unwrap_or_default();
    let mut out: Vec<_> = sheets
        .iter()
        .find(|s| s.origin == ev.origin && ev.external_id.as_deref().unwrap_or("") == s.external_id)
        .map(|s| p.lyrics.given(s, lines))
        .unwrap_or_default();
    // Whoever wrote the romaji knew the song.
    out.extend(p.lyrics.romanised(&sheets, lines, lang));
    for (i, l) in lines.iter().enumerate() {
        out.extend(
            by_hand
                .iter()
                .flatten()
                .filter(|b| b.line == l.id && b.text == text_of(l))
                .map(|b| (i, b.start, b.len)),
        );
        if unknown && p.lyrics.unusual(l, lang).is_some() {
            out.push((i, 0, usize::MAX / 2))
        }
    }
    Ok(out)
}
/// Best available recording of the lead vocal.
fn vocals(lib: &Library, s: &Song) -> Option<PathBuf> {
    lib.stem(s, StemKind::Lead).or_else(|| lib.stem(s, StemKind::Vocals))
}

// ---- fetch ----

/// Ends the import of a video that is in the library already.
fn take_known(
    p: &Arc<Pipeline>,
    j: &Job,
    have: Arc<Song>,
    enqueue_room: Option<String>,
) -> Result<Outcome> {
    let (mode, temporary) = {
        let r = lock(&j.rec);
        (r.job.mode, r.job.temporary)
    };
    let have = if have.temporary && !temporary {
        p.keep_song(&have.id)?;
        p.joins_library(&have.id)?;
        p.library.require(&have.id)?
    } else {
        have
    };
    // Known as a simple song, now wanted with everything: the media is there, the rest follows.
    let more = mode == ImportMode::Full
        && have.mode == ImportMode::Simple
        && !p.active_songs().contains(&have.id);
    p.change(j, true, |r| {
        r.job.song_id = Some(have.id.clone());
        r.job.title = have.title.clone();
        r.job.artist = have.artist.clone();
        r.song_ms = Some(have.duration_ms);
        r.job.temporary = have.temporary;
        if more {
            return;
        }
        r.ready_sent = true;
        for s in &mut r.job.stages {
            if s.stage != Stage::Fetch {
                s.state = StageState::Skipped
            }
        }
    });
    if more {
        return Ok(Done);
    }
    let (requested_by, playlists) = asked_by(j);
    p.emit(PipelineEvent::SongReady {
        song: (*have).clone(),
        job_id: j.id.clone(),
        enqueue_room,
        requested_by,
        playlists,
    });
    Ok(Done)
}

/// The limit is read from the job each time: somebody who may add longer songs can ask for the same
/// link meanwhile.
fn too_long(j: &Job, ms: u32) -> Result<()> {
    let max = match &lock(&j.rec).what {
        JobKind::Import { request, .. } => request.max_minutes,
        _ => None,
    };
    match max {
        Some(n) if kara_core::longer_than(ms, n) => {
            Err(kara_core::ApiError::song_too_long(n).into())
        }
        _ => Ok(()),
    }
}
async fn fetch(
    p: Arc<Pipeline>,
    j: Arc<Job>,
    req: ImportRequest,
    input: MediaInput,
    ctx: TaskCtx,
) -> Result<Outcome> {
    // Interrupted between the last step here and the note that it is done.
    let started = lock(&j.rec).job.song_id.clone();
    if started.is_some_and(|s| p.library.get(&s).is_some()) {
        return Ok(Done);
    }
    let missing: Vec<String> = p.media.missing(&input).await.into_iter().map(|i| i.id).collect();
    if !missing.is_empty() && !p.engine.permitted(&missing) {
        return Ok(Outcome::Ask(Asked { stage: Stage::Fetch, work: vec![], lang: None }));
    }
    let settings = p.settings();
    let mut meta = p.media.probe(&input, &settings, &ctx.cancel).await?;
    if !names::is_artist(&meta.artist) {
        meta.artist.clear()
    }
    if let Some(ms) = meta.duration_ms {
        too_long(&j, ms)?
    }
    if let Some(x) = &meta.external_id
        && !req.again
        && let Some(have) = p.library.find_by_source(meta.platform, x)
    {
        return take_known(&p, &j, have, req.enqueue_room);
    }
    // The database, scores and recordings share this disk, so an import never uses the last of it.
    if kara_ml::disk_free_bytes(p.library.root()).is_some_and(|free| free < MIN_FREE) {
        return Err(PipelineError::new(ErrorCode::DiskFull, "less than 2 GB free"));
    }
    if let Some(gb) = settings.storage_limit_gb {
        let lib = p.library.clone();
        let used = blocking(move || Ok(lib.storage().bytes)).await?;
        if used as f64 >= gb as f64 * (1u64 << 30) as f64 {
            return Err(PipelineError::new(
                ErrorCode::DiskFull,
                "the library has reached its size limit",
            ));
        }
    }
    // Another request for the same link may have said more in the meantime.
    let req = {
        let mut r = lock(&j.rec);
        let q = match &r.what {
            JobKind::Import { request, .. } => request.clone(),
            _ => req,
        };
        r.used = Some(Said::of(&q));
        q
    };
    let set = |v: &Option<String>| {
        v.as_deref().map(str::trim).filter(|v| !v.is_empty()).map(String::from)
    };
    let (title, artist) = (
        set(&req.title).unwrap_or_else(|| meta.title.clone()),
        set(&req.artist).unwrap_or_else(|| meta.artist.clone()),
    );
    // Answered before a restart. Leaving out the artist was part of the answer.
    let named = lock(&j.rec).named;
    let artist = if named { set(&req.artist).unwrap_or_default() } else { artist };
    let name = if set(&req.title).is_some() {
        Name::Sure
    } else if !names::known(&title, &artist) {
        Name::Unknown
    } else if meta.from_file_name {
        Name::Guessed
    } else {
        Name::Sure
    };
    // Names from the user or a file that says nothing leave nothing to read.
    let silent =
        |q: &TitleQuestion| name == Name::Unknown && q.tags.is_empty() && q.description.is_none();
    if set(&req.title).is_some()
        || set(&req.artist).is_some()
        || meta.about.as_ref().is_some_and(silent)
    {
        meta.about = None
    }
    // Read out of a title, so something has to confirm it.
    let name = if name == Name::Sure && meta.about.is_some() { Name::Guessed } else { name };
    let title = naming::titled(meta.about.as_ref(), &title);
    let (artist, guess) = if name == Name::Sure || set(&req.artist).is_some() {
        (artist, String::new())
    } else {
        (String::new(), artist)
    };
    let id = lock(&j.rec).job.song_id.clone().unwrap_or_else(fresh_song_id);
    p.change(&j, true, |r| {
        r.job.song_id = Some(id.clone());
        r.job.title = title.clone();
        r.job.artist = artist.clone();
        r.job.thumbnail = meta.thumbnail.clone();
        r.song_ms = meta.duration_ms;
    });
    let dir = p.library.dir(&id)?;
    tokio::fs::create_dir_all(&dir).await?;
    let from = match &input {
        MediaInput::File(_) => GuessSource::FileName,
        MediaInput::Url(_) if meta.platform.is_music_server() => GuessSource::Tags,
        MediaInput::Url(_) => GuessSource::VideoTitle,
    };
    let ask = settings.confirm != kara_core::ConfirmMode::Never && !lock(&j.rec).passive;
    let file_name = match &input {
        MediaInput::File(f) => f.file_name().map(|n| n.to_string_lossy().into_owned()),
        MediaInput::Url(_) => None,
    };
    let plan = FetchPlan {
        input,
        dir,
        video: req.keep_video.unwrap_or(true) && settings.max_video_height > 0,
        settings,
    };
    let c = ctx.clone();
    // Someone waits for this song. What is known about it is read during the download and shown to
    // them at once.
    let early = lock(&j.rec).job.for_room && set(&req.title).is_none();
    let (about, by_rules) = (
        meta.about.clone(),
        Reading {
            title: if name == Name::Unknown { String::new() } else { title.clone() },
            artist: if artist.is_empty() { guess.clone() } else { artist.clone() },
            aliases: vec![],
        },
    );
    // `Some(None)`: the model has no answer, so it is not asked again.
    let mut read: Option<Option<Reading>> = None;
    let got: Fetched = {
        let fetching = p.media.fetch(&plan, meta, Arc::new(move |v| c.progress(v)), &ctx.cancel);
        let reading = async {
            let r = match &about {
                Some(q) => read_early(&p, &j, q, &ctx).await,
                None => None,
            };
            offer_name(&p, &j, r.as_ref(), &by_rules, from);
            r
        };
        tokio::pin!(fetching, reading);
        loop {
            tokio::select! { biased; r = &mut fetching => break r?, r = &mut reading, if early && read.is_none() => read = Some(r) }
        }
    };
    // Not every site and file says how long it is.
    if let Err(e) = too_long(&j, got.duration_ms) {
        let _ = std::fs::remove_dir_all(p.library.dir(&id)?);
        return Err(e);
    }
    // Someone may have named the song in the meantime; `take_additions` takes care of that.
    let (title, guess, mut aliases) = match read.clone().flatten() {
        Some(r) => (r.title, r.artist, r.aliases),
        None => (title, guess, vec![]),
    };
    let was_read = about.is_some() && read.is_some();
    let (lib, adding, enqueue_room) =
        (p.library.clone(), p.adding.clone(), req.enqueue_room.clone());
    let MediaMeta {
        platform,
        external_id,
        url,
        uploader,
        album,
        year,
        lyrics,
        aliases: known,
        about,
        ..
    } = got.meta.clone();
    if aliases.is_empty() {
        aliases = known
    }
    let (requested_by, mode, temporary) = {
        let r = lock(&j.rec);
        (r.job.requested_by.clone(), r.job.mode, r.job.temporary)
    };
    let source = external_id.clone().filter(|_| !req.again).map(|x| (platform, x));
    let stored = blocking(move || {
        // Two links to one video that were downloaded at the same time: the first one to get here
        // is the song.
        let _one = lock(&adding);
        if let Some((pf, x)) = &source
            && let Some(have) = lib.find_by_source(*pf, x)
        {
            let _ = std::fs::remove_dir_all(lib.dir(&id)?);
            return Ok(Err(have));
        }
        lib.save_work(
            &id,
            SOURCE,
            &SourceInfo {
                lyrics,
                aliases,
                about,
                name,
                file_name,
                title: title.clone(),
                artist: guess,
                read: was_read,
                by_user: named,
                lang: req.lang.filter(|l| *l != Lang::Unknown),
                ..Default::default()
            },
        )?;
        let mut stems = std::collections::BTreeMap::new();
        stems
            .insert(StemKind::Original.key().to_string(), lib.asset(&id, &got.audio, got.gain_db)?);
        let video = got.video.as_deref().map(|v| lib.asset(&id, v, 0.0)).transpose()?;
        let cover = got.cover.as_deref().map(|v| lib.asset(&id, v, 0.0)).transpose()?;
        lib.insert(Song {
            mode,
            temporary,
            confirmed: temporary || !ask,
            away: false,
            hide_lyrics: false,
            id: id.clone(),
            title,
            title_reading: None,
            artist,
            artist_reading: None,
            album,
            year,
            lang: req.lang.unwrap_or_default(),
            duration_ms: got.duration_ms,
            bpm: None,
            musical_key: None,
            tags: vec![],
            source: SourceRef { platform, url, external_id, uploader },
            stems,
            readiness: Readiness { playable: true, video: video.is_some(), ..Default::default() },
            video,
            cover,
            color: got.color,
            preview_ms: got.duration_ms / 4,
            sections: vec![],
            range: None,
            difficulty: None,
            difficulty_parts: None,
            contour: None,
            parts: 1,
            duet: req.duet,
            duet_model: None,
            quality: Default::default(),
            added_at: now(),
            added_by: requested_by,
            play_count: 0,
            last_played_at: None,
        })
        .map(Ok)
    })
    .await?;
    let song = match stored {
        Ok(s) => s,
        Err(have) => return take_known(&p, &j, have, enqueue_room),
    };
    p.change(&j, true, |r| r.song_ms = Some(song.duration_ms));
    // Asked for permanently while it was being stored.
    if temporary && !lock(&j.rec).job.temporary {
        p.library.update(&song.id, |s| s.temporary = false)?;
        if ask {
            p.joins_library(&song.id)?
        }
    }
    p.take_additions(&j)?;
    publish(&p, p.library.require(&song.id)?);
    Ok(Done)
}
impl Library {
    /// How the language of a song was decided. If it is not `certain`, the user should be asked;
    /// [`Pipeline::set_info`] takes the answer. `None` if nothing had to listen to the song yet.
    pub fn language(&self, id: &str) -> Result<Option<SongLanguage>> {
        Ok(self.work::<Evidence>(id, EVIDENCE)?.and_then(|e| e.lang))
    }
}
/// The language that the recogniser listened for.
pub(crate) fn heard_in(lib: &Library, id: &str) -> Result<Option<Lang>> {
    Ok(lib.work::<Heard>(id, HEARD)?.map(|h| h.lang))
}

/// How much the name of a song is worth.
#[derive(Debug, Default, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Name {
    /// From the user, the site or tags, or confirmed by lyrics.
    #[default]
    Sure,
    /// Read out of a video title or a file name.
    Guessed,
    /// There is none.
    Unknown,
}
#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(default)]
struct SourceInfo {
    lyrics: Vec<String>,
    aliases: Vec<(String, String)>,
    name: Name,
    /// The title that `name` is about.
    title: String,
    /// The artist that was read, unless `name` is sure. A wrong one would look like a fact, so the
    /// song has none until a database names title and artist together, or the user does.
    artist: String,
    /// Lyrics that the user supplied together with the name.
    own: Option<String>,
    /// Naming the song must not replace lyrics that the user had supplied before.
    keep: bool,
    /// What the title model gets to read.
    about: Option<TitleQuestion>,
    /// The language, if the user gave one.
    lang: Option<Lang>,
    /// The file as the user knows it.
    file_name: Option<String>,
    /// It has done so: the name and `aliases` are its answer.
    read: bool,
    /// A person has confirmed title and artist. Nothing but a person changes them any more.
    by_user: bool,
    /// The lyrics that this person has chosen.
    choice: Option<LyricsChoice>,
}
impl SourceInfo {
    fn read(lib: &Library, id: &str) -> Result<Self> {
        Ok(lib.work(id, SOURCE)?.unwrap_or_default())
    }
    /// Someone may have edited the title in the meantime.
    fn name(&self, s: &Song) -> Name {
        if self.title == s.title { self.name } else { Name::Sure }
    }
    /// The song with the artist that was read, for searching.
    fn as_read(&self, s: &Song) -> Song {
        let artist = if s.artist.trim().is_empty() && self.name(s) != Name::Sure {
            self.artist.clone()
        } else {
            s.artist.clone()
        };
        Song { artist, ..s.clone() }
    }
}
pub(crate) fn name_by_user(
    lib: &Library,
    id: &str,
    title: &str,
    lyrics: Option<String>,
    lang: Option<Lang>,
) -> Result<()> {
    let old = SourceInfo::read(lib, id)?;
    let sheets: Vec<Sheet> = lib.work(id, SHEETS)?.unwrap_or_default();
    let trusted = lib.work::<Evidence>(id, EVIDENCE)?.is_some_and(|e| e.trusted);
    let keep = lyrics.is_none()
        && trusted
        && sheets.first().is_some_and(|s| s.origin == LyricOrigin::User);
    lib.save_work(
        id,
        SOURCE,
        &SourceInfo {
            name: Name::Sure,
            title: title.into(),
            aliases: if names::same(&old.title, title) { old.aliases } else { vec![] },
            own: lyrics,
            keep,
            about: None,
            read: false,
            choice: None,
            lang: lang.or(old.lang),
            ..old
        },
    )
}

// ---- separation ----

async fn separate(p: Arc<Pipeline>, j: Arc<Job>, id: String, mut ctx: TaskCtx) -> Result<Outcome> {
    let song = p.library.require(&id)?;
    if p.engine.capabilities().await.separate == Quality::None {
        return Ok(Skipped);
    }
    match gate(&p, &j, Stage::Separate, Work::Separate, None, &mut ctx).await {
        Gate::Go { .. } => {}
        Gate::Leave => return Ok(Skipped),
        Gate::Ask(a) => return Ok(Outcome::Ask(a)),
    }
    let input = p.library.stem(&song, StemKind::Original).ok_or_else(|| {
        PipelineError::invalid("the original audio was not kept, so it cannot be separated again")
    })?;
    let gain = song.stems.get(StemKind::Original.key()).map_or(0.0, |a| a.gain_db);
    let dir = p.library.dir(&id)?;
    let tmp = dir.join(crate::library::WORK).join("stems");
    let _ = tokio::fs::remove_dir_all(&tmp).await;
    tokio::fs::create_dir_all(&tmp).await?;
    // Uncompressed stems are large, and the next try starts over.
    let out = match p
        .engine
        .separate(SeparateRequest { input, out_dir: tmp.clone(), lang: song.lang }, &ctx)
        .await
    {
        Ok(o) => o,
        Err(e) => {
            let _ = tokio::fs::remove_dir_all(&tmp).await;
            return Err(e.into());
        }
    };
    let lib = p.library.clone();
    let song = blocking(move || {
        // Move each file once, then point every stem to its file: `lead` may be the same as
        // `vocals`.
        let mut assets = vec![];
        let mut moved: Vec<(PathBuf, String)> = vec![];
        for (k, from) in &out.files {
            let name = match moved.iter().find(|m| m.0 == *from) {
                Some(m) => m.1.clone(),
                None => {
                    let alias =
                        out.files.iter().any(|(o, f)| f == from && *o == StemKind::Vocals.key());
                    let name = format!("{}.flac", if alias { StemKind::Vocals.key() } else { k });
                    crate::library::rename_retry(from, &dir.join(&name))?;
                    moved.push((from.clone(), name.clone()));
                    name
                }
            };
            assets.push((k.to_string(), lib.asset(&id, &name, gain)?));
        }
        let _ = std::fs::remove_dir_all(&tmp);
        lib.save_work(&id, VOICES, &Split::default())?;
        lib.save_work(&id, VOICE_NOTES, &Sung::default())?;
        drop_pair(&lib, &id, Duo::default())?;
        let song = lib.update(&id, |s| {
            s.stems.retain(|k, _| k == StemKind::Original.key());
            s.stems.extend(assets);
            s.readiness.stems = s.stems.contains_key(StemKind::Instrumental.key());
            s.readiness.playable = true
        })?;
        // Leftovers of an earlier separation with more stems.
        for k in
            [StemKind::Lead, StemKind::Backing, StemKind::Vocals, StemKind::Male, StemKind::Female]
        {
            let f = format!("{}.flac", k.key());
            if !song.stems.values().any(|a| a.path == f) {
                let _ = std::fs::remove_file(dir.join(f));
            }
        }
        Ok(song)
    })
    .await?;
    publish(&p, song.clone());
    split_voices(&p, song, &ctx).await?;
    Ok(Done)
}

/// Two more stems if a man and a woman sing. Done once per recording, and again later for a song
/// that was separated before the model was installed. A failure costs nothing but the stems.
async fn split_voices(p: &Arc<Pipeline>, song: Arc<Song>, ctx: &TaskCtx) -> Result<Arc<Song>> {
    let (id, said) = (song.id.clone(), song.duet);
    let before: Split = p.library.work(&id, VOICES)?.unwrap_or_default();
    if crate::library::is_draft(&id) || before.done.is_some() && before.said == said {
        return Ok(song);
    }
    let split = song.stems.contains_key(StemKind::Male.key());
    // Nothing to listen for: it stays split, or the user says that there is only one.
    if split && said == Some(true) || said == Some(false) {
        return blocking({
            let p = p.clone();
            move || keep_voices(&p, &id, None, said, said == Some(false))
        })
        .await;
    }
    let Some(input) =
        p.library.stem(&song, StemKind::Vocals).or_else(|| p.library.stem(&song, StemKind::Lead))
    else {
        return Ok(song);
    };
    let gain = song
        .stems
        .get(StemKind::Vocals.key())
        .or(song.stems.get(StemKind::Lead.key()))
        .map_or(0.0, |a| a.gain_db);
    let dir = p.library.dir(&id)?;
    let tmp = dir.join(crate::library::WORK).join("voices");
    let _ = tokio::fs::remove_dir_all(&tmp).await;
    tokio::fs::create_dir_all(&tmp).await?;
    let r = p
        .engine
        .split_voices(
            VoicesRequest { input, out_dir: tmp.clone(), expected: said == Some(true) },
            &without_progress(ctx),
        )
        .await
        .map_err(PipelineError::from);
    let found = match r {
        Ok(v) => v,
        Err(e) => {
            let _ = tokio::fs::remove_dir_all(&tmp).await;
            if e.is_cancelled() {
                return Err(e);
            }
            tracing::debug!(song = %id, error = %e, "not looked for two singers");
            return Ok(song);
        }
    };
    let p2 = p.clone();
    let song = blocking(move || {
        let song = keep_voices(&p2, &id, found.as_ref().map(|v| (v, gain)), said, found.is_none());
        let _ = std::fs::remove_dir_all(&tmp);
        song
    })
    .await?;
    tracing::info!(song = %song.id, duet = song.stems.contains_key(StemKind::Male.key()), "looked for two singers");
    publish(p, song.clone());
    Ok(song)
}
/// Takes over new stems of the two singers, or removes the old ones.
fn keep_voices(
    p: &Pipeline,
    id: &str,
    new: Option<(&kara_ml::Voices, f32)>,
    said: Option<bool>,
    none: bool,
) -> Result<Arc<Song>> {
    let (lib, dir) = (&p.library, p.library.dir(id)?);
    let name = |k: StemKind| format!("{}.flac", k.key());
    let mut stems = vec![];
    if let Some((v, gain)) = new {
        for (k, from) in [(StemKind::Male, &v.male), (StemKind::Female, &v.female)] {
            crate::library::rename_retry(from, &dir.join(name(k)))?;
            stems.push((k.key().to_string(), lib.asset(id, &name(k), gain)?));
        }
    }
    let both = [StemKind::Male, StemKind::Female];
    let before = lib.require(id)?;
    let song = lib.update(id, |s| {
        if none {
            for k in both {
                s.stems.remove(k.key());
            }
        }
        s.stems.extend(stems);
        s.duet_model = None
    })?;
    if none {
        for k in both {
            let _ = std::fs::remove_file(dir.join(name(k)));
        }
    }
    // Whoever they are is known now.
    if new.is_some() {
        drop_pair(lib, id, Duo::default())?
    }
    if new.is_some() || none && song.stems.len() < before.stems.len() {
        lib.save_work(id, VOICE_NOTES, &Sung::default())?
    }
    lib.save_work(id, VOICES, &Split { done: Some(!none), said })?;
    Ok(song)
}

/// Two voices that nothing else tells apart, for songs in which no man and woman were found. Only
/// tried if something says that two people sing, so that other songs do not wait. Kept in the work
/// folder.
async fn split_pair(
    p: &Arc<Pipeline>,
    song: &Song,
    lines: &[Line],
    at_once: &[(String, String)],
    ctx: &TaskCtx,
) -> Result<Option<([PathBuf; 2], Duo)>> {
    let (id, said) = (song.id.clone(), song.duet);
    let before: Duo = p.library.work(&id, PAIR)?.unwrap_or_default();
    let old = pair_files(p, song)?;
    if crate::library::is_draft(&id) {
        return Ok(old.map(|f| (f, before)));
    }
    if said == Some(false) {
        if before.done != Some(false) || before.said != said {
            drop_pair(&p.library, &id, Duo { done: Some(false), said, ..before })?
        }
        return Ok(None);
    }
    let at = |id: &String| lines.iter().find(|l| l.id == *id);
    let mut spots: Vec<u32> = at_once
        .iter()
        .filter_map(|(a, b)| {
            let (a, b) = (at(a)?, at(b)?);
            Some(a.start_ms.max(b.start_ms).midpoint(a.end_ms.min(b.end_ms)))
        })
        .collect();
    let told = !spots.is_empty();
    if old.is_some() || before.done == Some(false) && before.said == said && (before.told || !told)
    {
        return Ok(old.map(|f| (f, before)));
    }
    if song.mode == ImportMode::Simple
        || said != Some(true) && !told && !duet::hinted(&song.artist, lines)
    {
        return Ok(None);
    }
    let [Some(input), Some(lead)] =
        [StemKind::Vocals, StemKind::Lead].map(|k| p.library.stem(song, k))
    else {
        return Ok(None);
    };
    // Harmonies cannot be told from a second singer.
    if input == lead && !told && said != Some(true) {
        return Ok(None);
    }
    // All over the song, as only a few are listened to.
    let n = spots.len();
    if n > 8 {
        spots = (0..8).map(|i| spots[i * n / 8]).collect()
    }
    let tmp = p.library.dir(&id)?.join(crate::library::WORK).join("voices");
    let _ = tokio::fs::remove_dir_all(&tmp).await;
    tokio::fs::create_dir_all(&tmp).await?;
    let r = p
        .engine
        .split_pair(
            PairRequest { input, lead, out_dir: tmp.clone(), spots, expected: said == Some(true) },
            &without_progress(ctx),
        )
        .await
        .map_err(PipelineError::from);
    let kept = r.and_then(|found| {
        let duo = Duo { done: Some(found.is_some()), said, told, breaks: found.as_ref().map(|f| f.breaks.clone()).unwrap_or_default() };
        let work = p.library.dir(&id)?.join(crate::library::WORK);
        if let Some(f) = &found { for (from, name) in f.voices.iter().zip(PAIR_FILES) { crate::library::rename_retry(from, &work.join(name))? } }
        p.library.save_work(&id, VOICE_NOTES, &Sung::default())?;
        p.library.save_work(&id, PAIR, &duo)?;
        tracing::info!(song = %id, found = found.is_some(), breaks = duo.breaks.len(), "looked for two voices");
        Ok(duo)
    });
    let _ = tokio::fs::remove_dir_all(&tmp).await;
    match kept {
        Ok(duo) => Ok(pair_files(p, song)?.map(|f| (f, duo))),
        Err(e) if e.is_cancelled() => Err(e),
        Err(e) => {
            tracing::debug!(song = %id, error = %e, "not looked for two voices");
            Ok(None)
        }
    }
}
/// The voices of a [`Duo`]. A draft uses those of its song.
fn pair_files(p: &Pipeline, song: &Song) -> Result<Option<[PathBuf; 2]>> {
    let id = song.id.strip_suffix(crate::library::DRAFT).unwrap_or(&song.id);
    if p.library.work::<Duo>(id, PAIR)?.is_none_or(|d| d.done != Some(true)) {
        return Ok(None);
    }
    let work = p.library.dir(id)?.join(crate::library::WORK);
    Ok(Some(PAIR_FILES.map(|f| work.join(f))).filter(|f| f.iter().all(|f| f.is_file())))
}
fn drop_pair(lib: &Library, id: &str, now: Duo) -> Result<()> {
    let work = lib.dir(id)?.join(crate::library::WORK);
    for f in PAIR_FILES {
        let _ = std::fs::remove_file(work.join(f));
    }
    lib.save_work(id, PAIR, &now)
}
/// For work on a stage whose bar has already been at its end.
fn without_progress(ctx: &TaskCtx) -> TaskCtx {
    let sink = ctx.clone();
    TaskCtx::new(ctx.cancel.clone(), move |e| {
        if !matches!(e, TaskEvent::Progress { .. }) {
            sink.emit(e)
        }
    })
    .with_installed_only(ctx.installed_only)
}
/// The model to offer for this song: it looks like a duet that nobody could split yet. The one for
/// a man and a woman comes first, because most duets are theirs and it also knows who is who; the
/// other one once that found nobody.
fn duet_model(p: &Pipeline, song: &Song, lines: &[Line]) -> Result<Option<String>> {
    if song.duet == Some(false) || song.mode == ImportMode::Simple {
        return Ok(None);
    }
    let told = || {
        Ok::<_, PipelineError>(
            p.library
                .work::<Singers>(&song.id, SINGERS)?
                .and_then(|s| s.at_once)
                .is_some_and(|v| !v.is_empty()),
        )
    };
    if song.duet.is_none() && !duet::hinted(&song.artist, lines) && !told()? {
        return Ok(None);
    }
    let id = song.id.strip_suffix(crate::library::DRAFT).unwrap_or(&song.id);
    // Nobody has listened to a song that a person called no duet and then took it back.
    let heard = |done: Option<bool>, said| done.filter(|_| said != Some(false));
    let (named, pair) = (
        p.library.work::<Split>(id, VOICES)?.unwrap_or_default(),
        p.library.work::<Duo>(id, PAIR)?.unwrap_or_default(),
    );
    let (named, pair) = (heard(named.done, named.said), heard(pair.done, pair.said));
    if named == Some(true) || pair == Some(true) {
        return Ok(None);
    }
    Ok(p.engine
        .duet_model()
        .filter(|_| named.is_none())
        .or_else(|| p.engine.pair_model().filter(|_| pair.is_none())))
}
/// Both singers of a duet, if the recording was split.
async fn levels(p: &Pipeline, song: &Song, ctx: &TaskCtx) -> Result<Option<Levels>> {
    let [Some(m), Some(f)] = [StemKind::Male, StemKind::Female].map(|k| p.library.stem(song, k))
    else {
        return Ok(None);
    };
    Ok(Some(levels_of(p, [&m, &f], ctx).await?))
}
async fn levels_of(p: &Pipeline, [a, b]: [&PathBuf; 2], ctx: &TaskCtx) -> Result<Levels> {
    let (a, b) = (
        p.media.samples(a, LEVEL_RATE, &ctx.cancel).await?,
        p.media.samples(b, LEVEL_RATE, &ctx.cancel).await?,
    );
    blocking(move || Ok(Levels::new(&a, &b, LEVEL_RATE))).await
}

// ---- lyrics ----

async fn lyrics(
    p: Arc<Pipeline>,
    j: Arc<Job>,
    id: String,
    what: JobKind,
    ctx: TaskCtx,
) -> Result<Outcome> {
    let song = p.library.require(&id)?;
    let mut old: Vec<Sheet> = p.library.work(&id, SHEETS)?.unwrap_or_default();
    let expected = lock(&j.rec).expected.clone();
    p.library.check_revision(&id, expected.as_deref())?;
    let answer = SourceInfo::read(&p.library, &id)?.choice;
    let choice = match &what {
        // The latest choice counts from now on.
        JobKind::Lyrics { choice } => {
            if answer.as_ref().is_some_and(|a| a != choice) {
                let _one = lock(&p.naming);
                review::forget_choice(&p.library, &id)?
            }
            Some(choice.clone())
        }
        _ => answer,
    };
    if let Some(choice) = &choice {
        let sheet = match choice {
            // Verification leaves the others aside.
            LyricsChoice::Heard => return Ok(Done),
            LyricsChoice::Text { text } => p.lyrics.parse(text, LyricOrigin::User)?,
            LyricsChoice::Candidate { origin, external_id } => {
                match old.iter().find(|s| s.origin == *origin && s.external_id == *external_id) {
                    Some(s) => s.clone(),
                    None => match review::found_by_hand(&p.library, &id, *origin, external_id)?
                        .and_then(|h| h.1)
                    {
                        Some(s) => s,
                        None => {
                            let c = p
                                .library
                                .candidates(&id)?
                                .into_iter()
                                .find(|c| c.origin == *origin && c.external_id == *external_id)
                                .ok_or_else(|| PipelineError::not_found("lyrics"))?;
                            p.lyrics.fetch(&c, &ctx.cancel).await?
                        }
                    },
                }
            }
        };
        // The choice goes first; verification takes it without comparing.
        old.retain(|s| !(s.origin == sheet.origin && s.external_id == sheet.external_id));
        old.insert(0, sheet);
        p.library.save_work(&id, SHEETS, &old)?;
        if lock(&j.rec).job.mode == ImportMode::Simple {
            show(&p, &j, &song, &old[..1], true).await?
        }
        return Ok(Done);
    }

    let info = read_title(&p, &j, &id, &ctx).await?;
    lock(&j.title).take();
    // The download was faster than the model.
    let late = {
        let r = lock(&j.rec);
        r.job.for_room
            && !r.name_asked
            && !r.named
            && matches!(&what, JobKind::Import { request, .. } if request.title.as_deref().is_none_or(|t| t.trim().is_empty()))
    };
    if late {
        let song = p.library.require(&id)?;
        let read = if info.name(&song) == Name::Unknown {
            Reading::default()
        } else {
            Reading { aliases: info.aliases.clone(), ..reading_of(&info.as_read(&song)) }
        };
        offer_name(&p, &j, Some(&read), &Reading::default(), source_of(&song));
    }
    let mut sheets: Vec<Sheet> = vec![];
    if let Some(t) = &info.own {
        sheets.push(p.lyrics.parse(t, LyricOrigin::User)?)
    } else if info.keep {
        sheets.extend(old.into_iter().next().filter(|s| s.origin == LyricOrigin::User))
    } else if let JobKind::Import { request, .. } = &what
        && let Some(t) = request.lyrics.as_deref().filter(|t| !t.trim().is_empty())
    {
        sheets.push(p.lyrics.parse(t, LyricOrigin::User)?)
    }
    for t in &info.lyrics {
        match p.lyrics.parse(t, LyricOrigin::Embedded) {
            Ok(mut s) => {
                s.external_id = format!("embedded-{}", sheets.len());
                sheets.push(s)
            }
            Err(e) => tracing::warn!(error = %e, "lyrics that came with the file are unreadable"),
        }
    }

    let (mut failure, mut later) = (None, Later::default());
    let mut candidates: Vec<LyricCandidate> = sheets.iter().map(|s| describe(s, &song)).collect();
    // With lyrics from the user, searching would only cost time. Without a name it would find other
    // songs.
    let song = p.library.require(&id)?;
    let unknown = info.name(&song) == Name::Unknown;
    if !unknown && !sheets.iter().any(|s| s.origin == LyricOrigin::User) {
        match search(&p, &song, &info, &[], &ctx).await {
            Ok((more, found, e, l)) => {
                sheets.extend(more);
                candidates.extend(found);
                (failure, later) = (e, l);
                turn_name(&p, &id, &candidates, &mut sheets)?;
            }
            Err(e) if e.is_fatal() => return Err(e),
            Err(e) => failure = Some(e),
        }
    }
    // Results of a new search have not been chosen by anyone.
    let ev: Evidence = p.library.work(&id, EVIDENCE)?.unwrap_or_default();
    p.library.save_work(&id, EVIDENCE, &Evidence { trusted: false, ..ev })?;
    // Search results do not tell what kind of timing they have.
    for s in &sheets {
        for c in
            candidates.iter_mut().filter(|c| c.origin == s.origin && c.external_id == s.external_id)
        {
            (c.has_line_sync, c.has_word_sync) = (s.has_line_sync, s.has_word_sync)
        }
    }
    p.library.save_candidates(&id, &candidates)?;
    p.library.save_work(&id, SHEETS, &sheets)?;
    p.library.save_work(&id, LATER, &later)?;
    p.change(&j, false, |r| {
        let s = r.stage_mut(Stage::Lyrics);
        s.done = Some(sheets.len() as u32);
        s.total = Some(candidates.len() as u32)
    });

    if lock(&j.rec).job.mode == ImportMode::Simple {
        // Nothing will listen to this song, so only the user can tell.
        name_unheard(&p, &*p.library.require(&id)?, &candidates)?;
        let song = p.library.require(&id)?;
        show(&p, &j, &song, &sheets, false).await?;
        return match failure {
            Some(e) if sheets.is_empty() => Err(e),
            _ => Ok(Done),
        };
    }
    // Something to sing from while the models work, if the timing plausibly fits this recording.
    let fits = |s: &&Sheet| {
        s.has_line_sync
            && !s.text.trim().is_empty()
            && s.duration_ms.is_none_or(|d| d.abs_diff(song.duration_ms) < 3000)
    };
    if !song.readiness.lyrics
        && let Some(s) = sheets.iter().find(fits)
    {
        let (song, lang, port, sheet) =
            (song.clone(), pick_lang(song.lang, s), p.lyrics.clone(), s.clone());
        let lines = blocking(move || port.lines(&sheet, lang)).await?;
        set_lines(
            &p,
            &j,
            &song,
            lines,
            lang,
            &Evidence { doubtful: true, ..Evidence::of(s) },
            vec![],
        )
        .await?;
    }
    match failure {
        Some(e) if sheets.is_empty() => Err(e),
        _ => Ok(Done),
    }
}
/// The answer to do without models does not count any more.
fn without_models_no_more(lib: &Library, id: &str) -> Result<()> {
    match lib.work::<Option<crate::jobs::Answered>>(id, MODELS)?.flatten() {
        Some(a) if a.answer == ModelAnswer::LyricsOnly => {
            lib.save_work(id, MODELS, &None::<crate::jobs::Answered>)
        }
        _ => Ok(()),
    }
}
/// What a database entry confirms without listening: title and artist as they were read, those of a
/// file in either order.
fn name_found<'a>(
    p: &Pipeline,
    info: &SourceInfo,
    about: &TitleQuestion,
    read: &Song,
    found: &'a [LyricCandidate],
) -> Option<(String, String, &'a LyricCandidate)> {
    let f = if info.file_name.is_some() { naming::confirmed_either } else { naming::confirmed };
    f(&*p.lyrics, about, &reading_of(read), found, read.duration_ms)
}
/// A file called "Title - Artist" that was read as "Artist - Title" is turned round if exactly that
/// is confirmed. It is still a guess until something has listened.
fn turn_name(
    p: &Arc<Pipeline>,
    id: &str,
    found: &[LyricCandidate],
    sheets: &mut [Sheet],
) -> Result<()> {
    let _one = lock(&p.naming);
    let (info, song) = (SourceInfo::read(&p.library, id)?, p.library.require(id)?);
    let Some(about) = info
        .about
        .clone()
        .filter(|_| info.file_name.is_some() && !info.by_user && info.name(&song) == Name::Guessed)
    else {
        return Ok(());
    };
    let read = info.as_read(&song);
    let Some(other) = naming::turned(&*p.lyrics, &about, &reading_of(&read)) else { return Ok(()) };
    let Some((title, artist, _)) = name_found(p, &info, &about, &read, found)
        .filter(|n| p.lyrics.same_artist(&other.artist, &n.1))
    else {
        return Ok(());
    };
    let mut aliases = info.aliases.clone();
    aliases.insert(0, (read.title, read.artist));
    aliases.truncate(4);
    p.library.save_work(
        id,
        SOURCE,
        &SourceInfo { title: title.clone(), artist: artist.clone(), aliases, ..info },
    )?;
    let s = p.library.update(id, |s| (s.title, s.artist) = (title, String::new()))?;
    for s in sheets {
        if let Some(c) =
            found.iter().find(|c| c.origin == s.origin && c.external_id == s.external_id)
        {
            s.same_artist = p.lyrics.same_artist(&artist, &c.artist)
        }
    }
    p.name_jobs(&s, None);
    publish(p, s);
    Ok(())
}
/// Reads the title while the song is still being downloaded.
async fn read_early(
    p: &Arc<Pipeline>,
    j: &Arc<Job>,
    q: &TitleQuestion,
    ctx: &TaskCtx,
) -> Option<Reading> {
    let answer = match p.engine.read_title(q, ctx).await {
        Ok(a) => a,
        Err(
            kara_ml::MlError::Cancelled
            | kara_ml::MlError::Unsupported(_)
            | kara_ml::MlError::ModelMissing(_),
        ) => return None,
        Err(e) => {
            tracing::warn!(job = %j.id, error = %e, "the title is read by rules");
            p.change(j, true, |r| {
                if !r.job.notes.contains(&JobNote::TitleByRules) {
                    r.job.notes.push(JobNote::TitleByRules)
                }
            });
            return None;
        }
    };
    lock(&j.title).take();
    let mut r = naming::reading(&answer, q)?;
    r.title = naming::titled(Some(q), &r.title);
    p.change(j, true, |x| {
        if !x.named {
            x.job.title = r.title.clone()
        }
    });
    Some(r)
}
/// Asks the person who wants the song on the screen which one it is, once. Nothing waits for the
/// answer.
fn offer_name(p: &Pipeline, j: &Job, read: Option<&Reading>, rules: &Reading, source: GuessSource) {
    let mut names: Vec<(String, String)> = vec![];
    // An alias without an artist is a phrase to search for, not the name of a song.
    let all = read
        .into_iter()
        .flat_map(|r| {
            std::iter::once((r.title.clone(), r.artist.clone()))
                .chain(r.aliases.iter().filter(|a| !a.1.trim().is_empty()).cloned())
        })
        .chain([(rules.title.clone(), rules.artist.clone())]);
    for (t, a) in all {
        if !t.trim().is_empty()
            && !names
                .iter()
                .any(|n| names::same(&n.0, &t) && (names::same(&n.1, &a) || a.trim().is_empty()))
        {
            names.push((t, a))
        }
    }
    names.truncate(4);
    let q = InfoRequest {
        guesses: names
            .into_iter()
            .map(|(title, artist)| SongGuess {
                title,
                artist,
                source,
                confidence: if read.is_some() { 0.5 } else { 0.3 },
                origin: None,
            })
            .collect(),
    };
    use kara_core::ConfirmMode::*;
    // Another computer decides by its own settings whether to show this.
    let ask = lock(&j.rec).passive
        || match p.settings().confirm {
            Always => true,
            Unsure => q.unclear(),
            Never => false,
        };
    p.change(j, true, |r| {
        if ask && !r.name_asked && !r.named && !r.finished() {
            (r.name_asked, r.job.asks_name) = (true, Some(q))
        }
    });
}
/// Lets the title model read what is known about the song, once. Its answer replaces what the rules
/// made of the title; they stay if there is none. Either way the name is only a guess until
/// something confirms it.
async fn read_title(p: &Arc<Pipeline>, j: &Job, id: &str, ctx: &TaskCtx) -> Result<SourceInfo> {
    let info = SourceInfo::read(&p.library, id)?;
    let (Some(q), false) = (&info.about, info.read || info.by_user) else { return Ok(info) };
    let start = tokio::time::Instant::now();
    let answer = match p.engine.read_title(q, ctx).await {
        Ok(a) => {
            tracing::info!(song = %id, ms = start.elapsed().as_millis() as u64, "title read");
            a
        }
        Err(kara_ml::MlError::Cancelled) => return Err(PipelineError::cancelled()),
        Err(kara_ml::MlError::Unsupported(_) | kara_ml::MlError::ModelMissing(_)) => {
            return Ok(info);
        }
        Err(e) => {
            tracing::warn!(song = %id, error = %e, "the title is read by rules");
            p.change(j, true, |r| {
                if !r.job.notes.contains(&JobNote::TitleByRules) {
                    r.job.notes.push(JobNote::TitleByRules)
                }
            });
            return Ok(info);
        }
    };
    let Some(mut r) = naming::reading(&answer, q) else { return Ok(info) };
    r.title = naming::titled(Some(q), &r.title);
    let _one = lock(&p.naming);
    // The user may have named the song in the meantime.
    let info = SourceInfo::read(&p.library, id)?;
    let song = p.library.require(id)?;
    if info.about.is_none() || info.by_user || info.title != song.title {
        return Ok(info);
    }
    let info = SourceInfo {
        name: Name::Guessed,
        title: r.title.clone(),
        artist: r.artist,
        aliases: r.aliases,
        read: true,
        ..info
    };
    p.library.save_work(id, SOURCE, &info)?;
    let s = p.library.update(id, |s| (s.title, s.artist) = (r.title, String::new()))?;
    p.name_jobs(&s, None);
    publish(p, s);
    Ok(info)
}

/// What a search left out, for when nothing that it found is what is sung.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Later {
    /// Sources that did not answer. QQ Music refuses for a minute after a few questions.
    sources: Vec<LyricOrigin>,
    /// Candidates that were as promising as the ones compared, or could not be fetched.
    more: Vec<(LyricOrigin, String)>,
}
impl Later {
    fn is_empty(&self) -> bool {
        self.sources.is_empty() && self.more.is_empty()
    }
}
fn may_answer_later(code: ErrorCode) -> bool {
    matches!(code, ErrorCode::Offline | ErrorCode::RateLimited | ErrorCode::SourceUnavailable)
}

/// Lyrics by name, and all candidates for choosing by hand. The error tells why there are no lyrics
/// although some exist, if trying again may help. `only` are the sources to ask; all if there are
/// none.
async fn search(
    p: &Arc<Pipeline>,
    song: &Song,
    info: &SourceInfo,
    only: &[LyricOrigin],
    ctx: &TaskCtx,
) -> Result<(Vec<Sheet>, Vec<LyricCandidate>, Option<PipelineError>, Later)> {
    let song = &info.as_read(song);
    let q = LyricQuery {
        title: song.title.clone(),
        artist: song.artist.clone(),
        album: song.album.clone(),
        duration_ms: song.duration_ms,
        lang: song.lang,
        aliases: info.aliases.clone(),
        providers: p.settings().lyric_providers,
        only: only.to_vec(),
        exact: false,
    };
    let mut q = q;
    if let Some(r) = info
        .about
        .as_ref()
        .filter(|_| info.file_name.is_some() && !info.by_user && info.name == Name::Guessed)
        .and_then(|a| naming::turned(&*p.lyrics, a, &reading_of(song)))
    {
        q.aliases.insert(0, (r.title, r.artist))
    }
    if q.providers.is_empty() {
        return Ok(Default::default());
    }
    // A name from the user is right, whatever else the text says.
    let found =
        naming::look_up(&*p.lyrics, &q, info.about.as_ref().filter(|_| !info.by_user), &ctx.cancel)
            .await?;
    ctx.progress(0.5);
    let good = &found.candidates[..found.promising.min(found.candidates.len())];
    let (now, rest) = good.split_at(good.len().min(COMPARE));
    let (sheets, mut failure, refused) = fetch_all(p, song, info, now, ctx).await?;
    let later = Later {
        sources: found.errors.iter().filter(|e| may_answer_later(e.1)).map(|e| e.0).collect(),
        more: rest.iter().map(|c| (c.origin, c.external_id.clone())).chain(refused).collect(),
    };
    // A source that did not answer the search may be the only one that has the song.
    if found.candidates.is_empty()
        && let Some((o, code)) =
            found.errors.iter().find(|e| matches!(e.1, ErrorCode::Offline | ErrorCode::RateLimited))
    {
        failure = Some(PipelineError::new(*code, format!("{o:?} could not be searched")))
    }
    Ok((sheets, found.candidates, failure, later))
}

type FetchedSheets = (Vec<Sheet>, Option<PipelineError>, Vec<(LyricOrigin, String)>);
/// The lyrics of these candidates, a failure that may pass, and the candidates that it affected.
async fn fetch_all(
    p: &Arc<Pipeline>,
    song: &Song,
    info: &SourceInfo,
    from: &[LyricCandidate],
    ctx: &TaskCtx,
) -> Result<FetchedSheets> {
    let got = stream::iter(from.iter().cloned())
        .map(|c| async move {
            let r = p
                .lyrics
                .fetch(&c, &ctx.cancel)
                .await
                .inspect_err(
                    |e| tracing::debug!(error = %e, origin = ?c.origin, "lyrics not fetched"),
                )
                .map(|s| Sheet {
                    same_artist: p.lyrics.same_artist(&song.artist, &c.artist)
                        || !info.by_user && naming::names_artist(info.about.as_ref(), &c.artist),
                    ..s
                });
            (c, r)
        })
        .buffered(3)
        .collect::<Vec<_>>()
        .await;
    let (mut sheets, mut failure, mut refused) = (vec![], None, vec![]);
    for (c, r) in got {
        match r {
            Ok(s) => sheets.push(s),
            Err(e) if e.is_cancelled() => return Err(e),
            Err(e) if may_answer_later(e.code) => {
                refused.push((c.origin, c.external_id));
                if e.code != ErrorCode::SourceUnavailable {
                    failure = Some(e)
                }
            }
            Err(_) => {}
        }
    }
    Ok((sheets, failure, refused))
}

/// Nothing that was found is what is sung. Listening took a while, so sources that did not answer
/// before may do so now; then there are the candidates that were left out. Returns what is new and
/// adds it to the candidates.
async fn search_again(p: &Arc<Pipeline>, song: &Song, ctx: &TaskCtx) -> Result<Vec<Sheet>> {
    let later: Later = p.library.work(&song.id, LATER)?.unwrap_or_default();
    let info = SourceInfo::read(&p.library, &song.id)?;
    if later.is_empty() || info.name(song) == Name::Unknown {
        return Ok(vec![]);
    }
    let mut all = p.library.candidates(&song.id)?;
    let more: Vec<LyricCandidate> = all
        .iter()
        .filter(|c| later.more.iter().any(|m| m.0 == c.origin && m.1 == c.external_id))
        .cloned()
        .collect();
    let read = info.as_read(song);
    let (mut sheets, _, refused) = fetch_all(p, &read, &info, &more, ctx).await?;
    let mut left = Later { sources: vec![], more: refused };
    if !later.sources.is_empty() {
        match search(p, song, &info, &later.sources, ctx).await {
            Ok((s, found, _, l)) => {
                sheets.extend(s);
                for c in found {
                    if !all.iter().any(|x| x.origin == c.origin && x.external_id == c.external_id) {
                        all.push(c)
                    }
                }
                left.sources = l.sources;
                left.more.extend(l.more)
            }
            Err(e) if e.is_cancelled() => return Err(e),
            Err(e) => {
                tracing::debug!(song = %song.id, error = %e, "the sources still do not answer");
                left.sources = later.sources
            }
        }
    }
    tracing::info!(song = %song.id, lyrics = sheets.len(), "searched again, as nothing fitted");
    p.library.save_candidates(&song.id, &all)?;
    p.library.save_work(&song.id, LATER, &left)?;
    Ok(sheets)
}

fn source_of(song: &Song) -> GuessSource {
    if song.source.platform == kara_core::Platform::Local {
        GuessSource::FileName
    } else if song.source.platform.is_music_server() {
        GuessSource::Tags
    } else {
        GuessSource::VideoTitle
    }
}
fn reading_of(s: &Song) -> Reading {
    Reading { title: s.title.clone(), artist: s.artist.clone(), aliases: vec![] }
}
/// The best names for a song that nothing has confirmed.
fn choices(p: &Pipeline, song: &Song, info: &SourceInfo, found: &[LyricCandidate]) -> InfoRequest {
    // A name that says nothing is no suggestion.
    let read = if info.name(song) == Name::Unknown {
        Reading::default()
    } else {
        reading_of(&info.as_read(song))
    };
    let guesses = naming::suggest(&*p.lyrics, info.about.as_ref(), &read, found)
        .into_iter()
        .map(|s| SongGuess {
            title: s.title,
            artist: s.artist,
            source: source_of(song),
            confidence: if s.origin.is_some() { 0.5 } else { 0.3 },
            origin: s.origin,
        })
        .collect();
    InfoRequest { guesses }
}
/// Gives the song a name that something confirmed. Other spellings stay for later searches.
fn take_name(
    p: &Arc<Pipeline>,
    song: &Song,
    title: &str,
    artist: &str,
    other: (&str, &str),
) -> Result<()> {
    // The caller holds `naming`.
    let mut info = SourceInfo::read(&p.library, &song.id)?;
    let before = p.library.require(&song.id)?;
    let shown = naming::titled(info.about.as_ref(), title);
    for (t, a) in [other, (&song.title, &song.artist)] {
        let new = !names::same(t, title) && !names::same(t, &shown)
            || !a.is_empty() && !names::same(a, artist);
        if new && !t.is_empty() && !info.aliases.iter().any(|x| x.0 == t && x.1 == a) {
            info.aliases.insert(0, (t.into(), a.into()))
        }
    }
    info.aliases.truncate(4);
    p.library.save_work(
        &song.id,
        SOURCE,
        &SourceInfo { name: Name::Sure, title: shown.clone(), ..info },
    )?;
    let s = p.library.update(&song.id, |s| (s.title, s.artist) = (shown, artist.into()))?;
    p.name_jobs(&s, None);
    if s.title != before.title || s.artist != before.artist {
        publish(p, s)
    }
    Ok(())
}

/// Names a song that nothing has listened to: only a result with the same title, artist and length
/// is enough. Otherwise the user chooses. Does nothing for names from the user, the site or tags.
fn name_unheard(p: &Arc<Pipeline>, song: &Song, found: &[LyricCandidate]) -> Result<()> {
    let _one = lock(&p.naming);
    let (info, now) = (SourceInfo::read(&p.library, &song.id)?, p.library.require(&song.id)?);
    if now.title != song.title || now.artist != song.artist || info.name(song) == Name::Sure {
        return Ok(());
    }
    let read = info.as_read(song);
    if let Some((title, artist, c)) =
        info.about.as_ref().and_then(|q| name_found(p, &info, q, &read, found))
    {
        return take_name(p, &read, &title, &artist, (&c.title, &c.artist));
    }
    p.name_jobs(&now, Some(choices(p, song, &info, found)));
    Ok(())
}

/// Names a song by the lyrics that fit the recording, spelled as in the lyrics database but in the
/// script of the text. True if the user is asked instead, because the database and the text
/// disagree.
fn name_heard(
    p: &Arc<Pipeline>,
    song: &Song,
    found: &[LyricCandidate],
    ev: &Evidence,
) -> Result<bool> {
    let _one = lock(&p.naming);
    let (info, now) = (SourceInfo::read(&p.library, &song.id)?, p.library.require(&song.id)?);
    let Some(about) = info.about.as_ref().filter(|_| {
        info.name(song) != Name::Sure && now.title == song.title && now.artist == song.artist
    }) else {
        return Ok(false);
    };
    let sung = found
        .iter()
        .find(|c| c.origin == ev.origin && Some(&c.external_id) == ev.external_id.as_ref());
    let (Some(sung), false, false, Some(Verdict::Accept | Verdict::Patch)) =
        (sung, ev.doubtful, ev.trusted, ev.verdict)
    else {
        return Ok(false);
    };
    let song = &info.as_read(song);
    let texts = about.texts();
    let best = ev.match_score.unwrap_or(0.0);
    let fits: Vec<&LyricCandidate> =
        found.iter().filter(|c| c.match_score.is_some_and(|s| s > best - 0.05)).collect();
    let known = info.name(song) == Name::Guessed;
    let title = naming::canonical_title(&texts, &sung.title)
        .or_else(|| {
            (known && p.lyrics.title_fit(&song.title, &sung.title) >= 0.75)
                .then(|| song.title.clone())
        })
        // The text calls it something else, but two sources agree and it is what is sung.
        .or_else(|| {
            (ev.verdict == Some(Verdict::Accept)
                && fits
                    .iter()
                    .any(|c| c.origin != sung.origin && names::same(&c.title, &sung.title)))
            .then(|| names::without_translation(&sung.title, song.lang).to_string())
        });
    // An entry with another title says nothing about who sings this one.
    let named = |c: &&&LyricCandidate| {
        p.lyrics.title_fit(&sung.title, &c.title) >= 0.75
            || title.as_ref().is_some_and(|t| p.lyrics.title_fit(t, &c.title) >= 0.75)
    };
    let singer = fits.iter().filter(named).find(|c| p.lyrics.same_artist(&song.artist, &c.artist));
    let artist = match singer {
        Some(c) => Some(
            naming::canonical_artist(&texts, &c.artist).unwrap_or_else(|| c.artist.trim().into()),
        ),
        // Without a name in the text, the lyrics may still tell, see `find_artist`.
        None => fits
            .iter()
            .filter(named)
            .find_map(|c| naming::canonical_artist(&texts, &c.artist))
            .or_else(|| song.artist.is_empty().then(String::new)),
    };
    // Who sings a cover is offered later, but not stored.
    let artist = artist.map(|a| {
        if naming::performer(&*p.lyrics, Some(about), &a) == a { a } else { String::new() }
    });
    if let (Some(t), Some(a)) = (&title, &artist) {
        take_name(p, song, t, a, (&sung.title, if a.is_empty() { "" } else { &sung.artist }))?;
        return Ok(false);
    }
    // What is sung comes first.
    let mut sorted = found.to_vec();
    sorted.sort_by(|a, b| b.match_score.unwrap_or(-1.0).total_cmp(&a.match_score.unwrap_or(-1.0)));
    let mut ask = choices(p, song, &info, &sorted);
    for g in &mut ask.guesses {
        if g.origin.is_some()
            && fits.iter().any(|c| {
                p.lyrics.title_fit(&g.title, &c.title) >= 0.9
                    && p.lyrics.same_artist(&g.artist, &c.artist)
            })
        {
            (g.source, g.confidence) = (GuessSource::Heard, best)
        }
    }
    ask.guesses.sort_by_key(|g| g.source != GuessSource::Heard);
    p.name_jobs(&now, Some(ask));
    Ok(true)
}
/// Lyrics for a song without models: with the times of the source if they were made for a recording
/// of this length, otherwise as plain text. `chosen` means that a person picked the first one.
async fn show(
    p: &Arc<Pipeline>,
    j: &Arc<Job>,
    song: &Song,
    sheets: &[Sheet],
    chosen: bool,
) -> Result<()> {
    let synced = |s: &&Sheet| s.has_line_sync || s.has_word_sync;
    let text = |s: &&Sheet| !s.text.trim().is_empty();
    // Lyrics that came with the file or the request belong to this recording.
    let own = |s: &Sheet| chosen || matches!(s.origin, LyricOrigin::User | LyricOrigin::Embedded);
    let off = |s: &Sheet| {
        if own(s) { Some(0) } else { s.duration_ms.map(|d| d.abs_diff(song.duration_ms)) }
    };
    // Another song that happens to be as long is worse than no lyrics: nobody listens here, so the
    // name has to agree.
    let found = p.library.candidates(&song.id)?;
    let info = SourceInfo::read(&p.library, &song.id)?;
    let names: Vec<&str> = std::iter::once(song.title.as_str())
        .chain(info.aliases.iter().map(|a| a.0.as_str()))
        .collect();
    let named = |s: &&Sheet| {
        own(s)
            || found
                .iter()
                .find(|c| c.origin == s.origin && c.external_id == s.external_id)
                .is_none_or(|c| names.iter().any(|n| p.lyrics.title_fit(n, &c.title) >= 0.75))
    };
    // Kana in the title and lyrics without any: a translation, or something else altogether.
    let written = |s: &&Sheet| {
        own(s)
            || script(&song.title)
                .is_none_or(|l| s.lang == l || matches!(s.lang, Lang::Unknown | Lang::Other))
    };
    let timed = sheets
        .iter()
        .filter(text)
        .filter(synced)
        .filter(named)
        .filter(written)
        .filter(|s| off(s).is_some_and(|d| d <= SAME_LENGTH_MS))
        .min_by_key(|s| (!own(s), off(s).unwrap_or(0) > SAME_LENGTH_MS / 2, !s.has_word_sync));
    // Nothing found: earlier lyrics stay.
    let Some(s) = timed.or_else(|| {
        sheets.iter().filter(|s| own(s) || s.same_artist).filter(named).filter(written).find(text)
    }) else {
        return Ok(());
    };
    let is_timed = timed.is_some();
    let (lang, port, sheet) = (pick_lang(song.lang, s), p.lyrics.clone(), s.clone());
    let lines = blocking(move || {
        let mut l = port.lines(&sheet, lang)?;
        // Times for another recording would only be wrong.
        if !is_timed {
            for l in &mut l {
                (l.start_ms, l.end_ms) = (0, 0);
                for t in &mut l.tokens {
                    (t.start_ms, t.end_ms) = (0, 0)
                }
            }
        }
        Ok(l)
    })
    .await?;
    set_lines(
        p,
        j,
        song,
        lines,
        lang,
        &Evidence { trusted: own(s), doubtful: !own(s), ..Evidence::of(s) },
        vec![],
    )
    .await?;
    publish(
        p,
        p.library.update(&song.id, |s| s.readiness.timing = is_timed && s.readiness.lyrics)?,
    );
    Ok(())
}
fn pick_lang(known: Lang, s: &Sheet) -> Lang {
    if known == Lang::Unknown { s.lang } else { known }
}
fn describe(s: &Sheet, song: &Song) -> LyricCandidate {
    LyricCandidate {
        origin: s.origin,
        external_id: s.external_id.clone(),
        title: song.title.clone(),
        artist: song.artist.clone(),
        duration_ms: s.duration_ms,
        has_line_sync: s.has_line_sync,
        has_word_sync: s.has_word_sync,
        match_score: None,
        preview: s
            .text
            .lines()
            .filter(|l| !l.trim().is_empty())
            .take(3)
            .collect::<Vec<_>>()
            .join("\n"),
    }
}

/// Every chart that a job writes goes through here, see [`crate::jobs::JobRecord::expected`].
/// `make` gets the stored chart and may run again: what someone else stores in the meantime is
/// never overwritten unseen.
fn revise(
    p: &Pipeline,
    j: &Job,
    id: &str,
    make: impl Fn(Option<Chart>) -> Result<Chart>,
) -> Result<Chart> {
    let own = lock(&j.rec).expected.clone();
    for _ in 0..8 {
        let (now, revision) = match p.library.chart_revision(id) {
            Ok((c, r)) => (Some(c), r),
            Err(e) if e.code == ErrorCode::NotFound => (None, String::new()),
            Err(e) => return Err(e),
        };
        let chart = make(now)?;
        match p.library.save_chart_if(&chart, Some(own.as_deref().unwrap_or(&revision))) {
            Ok(r) => {
                if own.is_some() {
                    p.change(j, true, |x| x.expected = Some(r))
                }
                return Ok(chart);
            }
            Err(e) if e.code == ErrorCode::Conflict && own.is_none() => {}
            Err(e) => return Err(e),
        }
    }
    Err(PipelineError::new(ErrorCode::Conflict, "the chart keeps changing"))
}
/// `new` was made from `old`, but someone has changed the chart to `now` while the models worked on
/// it. Whatever they touched stays as they left it.
fn keep_edits(old: &Chart, mut new: Chart, now: Chart) -> Chart {
    if now.lines != old.lines {
        let mut made: std::collections::HashMap<String, Line> =
            new.lines.drain(..).map(|l| (l.id.clone(), l)).collect();
        new.lines = now
            .lines
            .into_iter()
            .map(|l| if old.lines.contains(&l) { made.remove(&l.id).unwrap_or(l) } else { l })
            .collect();
    }
    if now.notes != old.notes {
        new.notes = now.notes
    }
    Chart {
        offset_ms: now.offset_ms,
        beats_ms: now.beats_ms,
        downbeats_ms: now.downbeats_ms,
        ..new
    }
}

/// Replaces the lyrics. Notes are linked again by the stages that follow.
async fn set_lines(
    p: &Arc<Pipeline>,
    j: &Arc<Job>,
    song: &Song,
    mut lines: Vec<Line>,
    lang: Lang,
    ev: &Evidence,
    conflicts: Vec<kara_core::LyricConflict>,
) -> Result<()> {
    let (id, dur, ev) = (song.id.clone(), song.duration_ms, ev.clone());
    let (p2, j) = (p.clone(), j.clone());
    let song = blocking(move || {
        let lib = &p2.library;
        let keep: Evidence = lib.work(&id, EVIDENCE)?.unwrap_or_default();
        let sheets: Vec<Sheet> = lib.work(&id, SHEETS)?.unwrap_or_default();
        let read = p2.lyrics.read_from(&mut lines, lang, &sheets);
        if read > 0 {
            tracing::info!(song = %id, words = read, "took readings from the romaji of the lyrics")
        }
        let notes = lib.work::<Vec<Note>>(&id, NOTES)?;
        let chart = revise(&p2, &j, &id, |old| {
            // The offset belongs to the user: stored times stay as measured and the offset is only
            // added on playback.
            let (offset_ms, beats_ms, downbeats_ms) =
                old.map(|c| (c.offset_ms, c.beats_ms, c.downbeats_ms)).unwrap_or_default();
            let mut chart = Chart {
                version: PACKAGE_VERSION,
                song_id: id.clone(),
                lines: lines.clone(),
                notes: vec![],
                offset_ms,
                beats_ms,
                downbeats_ms,
            };
            // Lines without any time yet would all sit at zero, and `tidy` keeps their order.
            post::tidy(&mut chart, dur);
            // Notes of the earlier chart stay visible until the words are aligned.
            if let Some(n) = &notes {
                chart.notes = post::map_notes(&chart.lines, n.clone())
            }
            Ok(chart)
        })?;
        lib.save_work(
            &id,
            EVIDENCE,
            &Evidence {
                bpm: keep.bpm,
                beats_ms: keep.beats_ms,
                downbeats_ms: keep.downbeats_ms,
                lang: ev.lang.clone().or(keep.lang),
                ..ev.clone()
            },
        )?;
        lib.save_conflicts(&id, &conflicts)?;
        lib.save_work(&id, EDITED, &false)?;
        lib.save_work(&id, READINGS, &Vec::<ByHand>::new())?;
        lib.save_work(&id, SINGERS, &Singers::default())?;
        let open = conflicts.iter().filter(|c| !c.resolved).count() as u32;
        // The user may have named another language in the meantime.
        let lang = SourceInfo::read(lib, &id)?.lang.unwrap_or(lang);
        lib.update(&id, |s| {
            if lang != Lang::Unknown {
                s.lang = lang
            }
            s.readiness.lyrics = !chart.lines.is_empty();
            s.readiness.timing = false;
            s.parts = post::count_parts(&chart.lines);
            s.quality = post::quality(
                &chart,
                ev.origin,
                post::Evidence {
                    match_score: ev.match_score,
                    trusted: ev.trusted,
                    doubtful: ev.doubtful,
                    wordless: ev.wordless,
                    conflicts: open,
                },
            );
        })
    })
    .await?;
    publish(p, song);
    Ok(())
}

// ---- recognition ----

async fn transcribe(
    p: Arc<Pipeline>,
    j: Arc<Job>,
    id: String,
    mut ctx: TaskCtx,
) -> Result<Outcome> {
    let song = p.library.require(&id)?;
    let caps = p.engine.capabilities().await;
    let (answer, asked) = {
        let r = lock(&j.rec);
        (r.models, r.lang.clone())
    };
    if caps.transcribe == Quality::None || answer == Some(ModelAnswer::LyricsOnly) {
        return Ok(Skipped);
    }
    // Recognising the full mix gives more errors than words, which would only mislead verification.
    let Some(input) = vocals(&p.library, &song) else { return Ok(Skipped) };
    let sheets: Vec<Sheet> = p.library.work(&id, SHEETS)?.unwrap_or_default();
    let signals = signals(&p, &song, &sheets)?;
    // What a model heard before is still true; what followed from a name may not be.
    let before = p.library.language(&id)?.filter(|b| b.by == LangBy::Model && b.certain);
    let mut decision = signals.decide();
    // The script of a title says nothing about a cover in another language. Only a model that is
    // there already is asked.
    if asked.is_none()
        && caps.detect_language == Quality::High
        && let Some(d) = decision.as_mut().filter(|d| d.by == LangBy::Title)
        && p.engine.needs(Work::DetectLanguage).await.missing.is_empty()
    {
        let all = p.library.stem(&song, StemKind::Vocals).unwrap_or_else(|| input.clone());
        match p.engine.detect_language(all, &ctx).await {
            Ok(said) => *d = signals.confirm(d.clone(), said),
            Err(e) if matches!(e, kara_ml::MlError::Cancelled) => return Err(e.into()),
            Err(e) => tracing::warn!(error = %e, "language detection failed"),
        }
    }
    let mut known = match asked.clone().or(decision).or(before) {
        Some(d) => Some(d).filter(|d| d.lang != Lang::Unknown),
        None => {
            let mut said = None;
            let mut listen = ctx.clone();
            let go = if caps.detect_language == Quality::None {
                Gate::Leave
            } else {
                gate(&p, &j, Stage::Transcribe, Work::DetectLanguage, None, &mut listen).await
            };
            if let Gate::Ask(a) = go {
                return Ok(Outcome::Ask(a));
            }
            if let Gate::Go { .. } = go {
                // All voices together: a quiet lead alone may say little.
                let all = p.library.stem(&song, StemKind::Vocals).unwrap_or_else(|| input.clone());
                match p.engine.detect_language(all, &listen).await {
                    Ok(l) => said = Some(l),
                    Err(e) if matches!(e, kara_ml::MlError::Cancelled) => return Err(e.into()),
                    Err(e) => tracing::warn!(error = %e, "language detection failed"),
                }
            }
            signals.settle(
                said,
                caps.detect_language == Quality::High && !matches!(go, Gate::Go { instead: true }),
                &caps.languages,
            )
        }
    };
    if known.is_none() && song.lang != Lang::Unknown {
        known = Some(SongLanguage {
            lang: song.lang,
            by: LangBy::Before,
            certain: false,
            lyrics: None,
            title: None,
            model: None,
        })
    }
    let lang = known.as_ref().map_or(Lang::Unknown, |k| k.lang);
    if let Gate::Ask(a) =
        gate(&p, &j, Stage::Transcribe, Work::Transcribe(lang), Some(lang), &mut ctx).await
    {
        // The recording need not be listened to again after the answer.
        let k = known.unwrap_or(SongLanguage {
            lang,
            by: LangBy::Recognizer,
            certain: false,
            lyrics: None,
            title: None,
            model: None,
        });
        p.change(&j, true, |r| r.lang = Some(k));
        return Ok(Outcome::Ask(a));
    }
    let mut t = p.engine.transcribe(TranscribeRequest { input: input.clone(), lang }, &ctx).await?;
    // Lyrics or a title of something else may have named the wrong language. The words tell.
    if signals.user.is_none() && known.as_ref().is_some_and(|k| k.by != LangBy::User) {
        let words = |t: &kara_ml::Transcript| {
            t.segments.iter().map(|s| s.text.as_str()).collect::<Vec<_>>().join(" ")
        };
        if let Some(l) = heard_as(&words(&t), lang) {
            tracing::info!(song = %id, told = ?lang, heard = ?l, "the words are in another language");
            if p.engine.needs(Work::Transcribe(l)).await.missing.is_empty() {
                match p.engine.transcribe(TranscribeRequest { input, lang: l }, &ctx).await {
                    Ok(again) => t = again,
                    Err(e) if matches!(e, kara_ml::MlError::Cancelled) => return Err(e.into()),
                    Err(e) => tracing::warn!(error = %e, "the song was not listened to again"),
                }
            }
            let k = known.take();
            known = Some(SongLanguage {
                lang: l,
                by: LangBy::Recognizer,
                certain: signals.title == Some(l) || k.as_ref().is_some_and(|k| k.model == Some(l)),
                lyrics: k.as_ref().and_then(|k| k.lyrics),
                title: signals.title,
                model: k.and_then(|k| k.model),
            });
        }
    }
    // Told a language, the recogniser has no say in it.
    let known = known.unwrap_or(SongLanguage {
        lang: t.lang,
        by: LangBy::Recognizer,
        certain: false,
        lyrics: None,
        title: None,
        model: None,
    });
    let lang = known.lang;
    tracing::info!(song = %id, ?lang, by = ?known.by, certain = known.certain, "language");
    let ev: Evidence = p.library.work(&id, EVIDENCE)?.unwrap_or_default();
    p.library.save_work(&id, EVIDENCE, &Evidence { lang: Some(known), ..ev })?;
    p.library.save_work(&id, HEARD, &Heard { lang, quality: t.quality, segments: t.segments })?;
    if lang != Lang::Unknown && lang != song.lang {
        publish(&p, p.library.update(&id, |s| s.lang = lang)?)
    }
    Ok(Done)
}

/// What is written about the language of a song.
fn signals(p: &Pipeline, song: &Song, sheets: &[Sheet]) -> Result<Signals> {
    let info = SourceInfo::read(&p.library, &song.id)?;
    let titled = info.name(song) != Name::Unknown;
    let found = p.library.candidates(&song.id)?;
    // Lyrics that came with the recording, or with the same title, artist and length.
    let belongs = |s: &Sheet| {
        matches!(s.origin, LyricOrigin::User | LyricOrigin::Embedded)
            || s.same_artist
                && s.duration_ms.is_some_and(|d| d.abs_diff(song.duration_ms) <= SAME_LENGTH_MS)
                && found.iter().any(|c| {
                    c.origin == s.origin
                        && c.external_id == s.external_id
                        && titled
                        && p.lyrics.title_fit(&song.title, &c.title) >= 0.9
                })
    };
    let known = |s: &&Sheet| !matches!(s.lang, Lang::Unknown | Lang::Other);
    let same = |a: Lang, b: Lang| {
        let zh = |l| matches!(l, Lang::Zh | Lang::Yue | Lang::Nan);
        a == b || zh(a) && zh(b)
    };
    let sure: Vec<Lang> =
        sheets.iter().filter(known).filter(|s| belongs(s)).map(|s| s.lang).collect();
    let lyrics = match sure.first() {
        Some(l) => Some((*l, sure.iter().all(|x| same(*x, *l)))),
        None => sheets.iter().find(known).map(|s| (s.lang, false)),
    };
    let mut texts: Vec<&str> = vec![&song.title, &song.artist];
    texts.extend(song.album.as_deref());
    if let Some(q) = &info.about {
        texts.push(&q.title);
        texts.extend(q.file_name.as_deref());
        texts.extend(q.tags.iter().map(|t| t.1.as_str()))
    }
    Ok(Signals {
        user: info.lang,
        lyrics,
        title: script(&song.title).filter(|_| titled),
        hint: chinese_hint(texts),
    })
}

// ---- verification ----

async fn verify(
    p: Arc<Pipeline>,
    j: Arc<Job>,
    id: String,
    what: JobKind,
    ctx: TaskCtx,
) -> Result<Outcome> {
    let mut song = p.library.require(&id)?;
    let mut sheets: Vec<Sheet> = p.library.work(&id, SHEETS)?.unwrap_or_default();
    // Songs from a .kara file come without the sources of their lyrics. Those are better than
    // recognition alone.
    if sheets.is_empty()
        && song.readiness.lyrics
        && !matches!(song.quality.origin, LyricOrigin::None | LyricOrigin::Model)
    {
        return Ok(Skipped);
    }
    let heard: Option<Heard> = p.library.work(&id, HEARD)?;
    let before: Evidence = p.library.work(&id, EVIDENCE)?.unwrap_or_default();
    // A choice made earlier stays valid when only the recognition runs again.
    let info = SourceInfo::read(&p.library, &id)?;
    let choice = match &what {
        JobKind::Lyrics { choice } => Some(choice),
        _ => info.choice.as_ref(),
    };
    let only_heard = choice == Some(&LyricsChoice::Heard);
    let chosen = choice.is_some()
        || (before.trusted && sheets.first().is_some_and(|s| s.origin == before.origin));
    let lang = match (&heard, song.lang) {
        (_, l) if l != Lang::Unknown => l,
        (Some(h), _) if h.lang != Lang::Unknown => h.lang,
        _ => sheets.first().map_or(Lang::Unknown, |s| s.lang),
    };
    // Lyrics from the user tell the language too, unless something surer did.
    let mut decided = before.lang.clone();
    let own = sheets.first().filter(|s| {
        (chosen || s.origin == LyricOrigin::User) && matches!(s.lang, Lang::Ja | Lang::Ko)
    });
    let lang = match (&mut decided, own) {
        (Some(d), Some(s)) if !d.certain => {
            (d.lang, d.by, d.certain, d.lyrics) = (s.lang, LangBy::Lyrics, true, Some(s.lang));
            s.lang
        }
        _ => lang,
    };
    let lang = info.lang.unwrap_or(lang);
    let silent = heard.as_ref().is_some_and(Heard::nobody_sings);
    let usable = heard.filter(|h| h.chars() >= 8);

    let mut picked = if only_heard {
        as_heard(&p, usable.clone(), lang).await?
    } else {
        pick(&p, &song, sheets.clone(), usable.clone(), lang, chosen, &ctx).await?
    };
    let fitted = |x: &Picked| matches!(x.2.verdict, Some(Verdict::Accept | Verdict::Patch));
    if !chosen && !only_heard && usable.is_some() && !fitted(&picked) {
        let mut more = search_again(&p, &song, &ctx).await?;
        more.retain(|s| {
            !sheets.iter().any(|x| x.origin == s.origin && x.external_id == s.external_id)
        });
        if !more.is_empty() {
            sheets.extend(more);
            p.library.save_work(&id, SHEETS, &sheets)?;
            picked = pick(&p, &song, sheets.clone(), usable.clone(), lang, chosen, &ctx).await?
        }
    }
    if !chosen
        && !only_heard
        && picked.2.origin == LyricOrigin::Model
        && let Some(x) = by_pattern(&p, &song, &sheets, lang, &picked.3, &ctx).await?
    {
        picked = x
    }
    score(&p, &id, &picked.3)?;
    let asked = name_heard(&p, &song, &p.library.candidates(&id)?, &picked.2)?;
    song = p.library.require(&id)?;
    // Nobody knows the name, or the lyrics found with it are not what is sung.
    let info = SourceInfo::read(&p.library, &id)?;
    let name = info.name(&song);
    let unknown =
        name == Name::Unknown || name == Name::Guessed && picked.2.origin == LyricOrigin::Model;
    if unknown && let Some(more) = identify(&p, &j, &song, usable.as_ref(), lang, &ctx).await? {
        for s in more {
            if !sheets.iter().any(|x| x.origin == s.origin && x.external_id == s.external_id) {
                sheets.push(s)
            }
        }
        song = p.library.require(&id)?;
        let mut c = p.library.candidates(&id)?;
        for s in &sheets {
            if !c.iter().any(|x| x.origin == s.origin && x.external_id == s.external_id) {
                c.push(describe(s, &song))
            }
        }
        p.library.save_candidates(&id, &c)?;
        p.library.save_work(&id, SHEETS, &sheets)?;
        picked = pick(&p, &song, sheets, usable, lang, chosen, &ctx).await?;
    }
    let (lines, conflicts, mut ev, scores, mut lang) = picked;
    ev.wordless = silent && lines.is_empty();
    // Lyrics that fit what was heard confirm the language it was heard in. Chinese characters fit
    // several.
    let fits = matches!(ev.verdict, Some(Verdict::Accept | Verdict::Patch))
        && !ev.doubtful
        && matches!(lang, Lang::Ja | Lang::Ko | Lang::En);
    if let Some(d) = decided.as_mut().filter(|d| fits && d.lang == lang) {
        d.certain = true
    }
    ev.lang = decided;
    // The language came from lyrics of other songs with that title.
    if ev.wordless && info.lang.is_none() {
        lang = Lang::Unknown;
        ev.lang = None;
        song = p.library.update(&id, |s| s.lang = Lang::Unknown)?
    }
    let c = score(&p, &id, &scores)?;
    set_lines(&p, &j, &song, lines, lang, &ev, conflicts).await?;
    if !unknown
        && !asked
        && info.as_read(&song).artist.trim().is_empty()
        && !ev.trusted
        && !ev.doubtful
    {
        find_artist(&p, &song, &c, &ev, lang)?
    }
    // Neither the recording nor the user has said what it is.
    if name == Name::Guessed && !unknown && !asked && !ev.trusted {
        name_unheard(&p, &song, &c)?
    }
    Ok(Done)
}
type Scores = Vec<(LyricOrigin, String, Option<f32>)>;
/// Notes at the candidates how well they fit.
fn score(p: &Pipeline, id: &str, scores: &Scores) -> Result<Vec<LyricCandidate>> {
    let mut c = p.library.candidates(id)?;
    for (origin, ext, score) in scores {
        for x in c.iter_mut().filter(|x| x.origin == *origin && x.external_id == *ext) {
            x.match_score = *score
        }
    }
    p.library.save_candidates(id, &c)?;
    Ok(c)
}
/// Titles of videos often leave out the singer. The lyrics that fit the whole recording name one:
/// if all those for this length agree, it is filled in, otherwise the user chooses.
fn find_artist(
    p: &Arc<Pipeline>,
    song: &Song,
    all: &[LyricCandidate],
    ev: &Evidence,
    lang: Lang,
) -> Result<()> {
    let Some(best) = ev.match_score.filter(|s| *s >= 0.75) else { return Ok(()) };
    let off = |c: &LyricCandidate| c.duration_ms.map_or(u32::MAX, |d| d.abs_diff(song.duration_ms));
    let mut fit: Vec<&LyricCandidate> = all
        .iter()
        .filter(|c| {
            c.match_score.is_some_and(|s| s > best - 0.05)
                && (ev.cut || off(c) <= SAME_LENGTH_MS)
                && !c.artist.trim().is_empty()
        })
        .collect();
    fit.sort_by_key(|c| off(c));
    let Some(first) = fit.first() else { return Ok(()) };
    let about = SourceInfo::read(&p.library, &song.id)?.about;
    let sings = |a: &str| naming::performer(&*p.lyrics, about.as_ref(), a.trim());
    // The words of a short version do not tell whether this is the original or a cover, and its
    // length neither. The text of the video may.
    let sure = (!ev.cut || naming::names_artist(about.as_ref(), &first.artist))
        && fit.iter().all(|c| p.lyrics.same_artist(&first.artist, &c.artist))
        && fit.iter().any(|c| p.lyrics.title_fit(&song.title, &c.title) >= 0.75);
    let mut guesses: Vec<SongGuess> = vec![];
    for c in &fit {
        let title = names::without_translation(&c.title, lang);
        if !guesses.iter().any(|g| {
            names::same(&g.title, &naming::titled(about.as_ref(), title))
                && (g.artist == sings(&c.artist) || p.lyrics.same_artist(&g.artist, &c.artist))
        }) {
            guesses.push(SongGuess {
                title: naming::titled(about.as_ref(), title),
                artist: sings(&c.artist),
                source: GuessSource::Heard,
                confidence: c.match_score.unwrap_or(best),
                origin: Some(c.origin),
            })
        }
    }
    guesses.truncate(5);
    let _one = lock(&p.naming);
    // Perhaps the user has answered in the meantime.
    let now = p.library.require(&song.id)?;
    if now.title != song.title || !now.artist.trim().is_empty() {
        return Ok(());
    }
    if SourceInfo::read(&p.library, &song.id)?.by_user {
        return Ok(());
    }
    let artist = sings(&first.artist);
    let sure = sure && artist == first.artist.trim();
    let s = if sure { p.library.update(&song.id, |s| s.artist = artist)? } else { now };
    p.name_jobs(&s, (!sure).then_some(InfoRequest { guesses }));
    if sure {
        publish(p, s)
    }
    Ok(())
}

type Picked = (Vec<Line>, Vec<kara_core::LyricConflict>, Evidence, Scores, Lang);
/// Nothing but what was heard, because the user wants none of the lyrics that were found.
async fn as_heard(p: &Arc<Pipeline>, usable: Option<Heard>, lang: Lang) -> Result<Picked> {
    let Some(h) = usable else { return Ok((vec![], vec![], Evidence::default(), vec![], lang)) };
    let port = p.lyrics.clone();
    blocking(move || {
        Ok((
            port.heard_lines(&h.segments, lang)?,
            vec![],
            Evidence {
                origin: LyricOrigin::Model,
                match_score: Some(if h.quality == Quality::High { 0.8 } else { 0.4 }),
                trusted: true,
                ..Default::default()
            },
            vec![],
            lang,
        ))
    })
    .await
}
/// The lyrics that fit the recording best.
async fn pick(
    p: &Arc<Pipeline>,
    song: &Song,
    sheets: Vec<Sheet>,
    usable: Option<Heard>,
    lang: Lang,
    chosen: bool,
    ctx: &TaskCtx,
) -> Result<Picked> {
    let port = p.lyrics.clone();
    let (dur, cancel) = (song.duration_ms, ctx.cancel.clone());
    let about = SourceInfo::read(&p.library, &song.id)?.about;
    let silent = [
        Some(&song.title),
        about.as_ref().map(|q| &q.title),
        about.as_ref().and_then(|q| q.file_name.as_ref()),
    ]
    .into_iter()
    .flatten()
    .any(|t| kara_media::title::parse_title(t, None).flags.karaoke);
    blocking(move || {
        let mut scores = vec![];
        // The user's choice, or lyrics supplied with the import, are not up for discussion.
        let trusted = sheets.first().filter(|s| chosen || s.origin == LyricOrigin::User);
        if let Some(s) = trusted {
            let l = pick_lang(lang, s);
            let v = usable.as_ref().and_then(|h| port.verify(s, &h.segments, l, dur, &cancel).inspect_err(|e| tracing::warn!(error = %e, "comparison failed")).ok());
            if cancel.is_cancelled() { return Err(PipelineError::cancelled()) }
            let (score, verdict) = (v.as_ref().map(|v| v.fit), v.as_ref().map(|v| v.verdict));
            scores.push((s.origin, s.external_id.clone(), score));
            // Verified lines carry better times, but words the model wants to add are left out.
            let lines = match v { Some(v) if v.verdict == Verdict::Accept => v.lines, _ => port.lines(s, l)? };
            return Ok((lines, vec![], Evidence { match_score: score, verdict, trusted: true, ..Evidence::of(s) }, scores, l));
        }
        // Nothing to compare with: take the best search result and ask for a check.
        let by_name = |scores| -> Result<Picked> {
            let likely = |s: &&Sheet| s.same_artist || s.origin == LyricOrigin::Embedded || s.duration_ms.is_some_and(|d| d.abs_diff(dur) <= SAME_LENGTH_MS);
            let best = sheets.iter().filter(likely).filter(|s| !s.text.trim().is_empty()).min_by_key(|s| (s.duration_ms.map_or(5000, |d| d.abs_diff(dur)) / 3000, !s.has_word_sync, !s.has_line_sync));
            Ok(match best {
                // Nobody sings in an instrumental, so silence is no reason for doubt. A name and a
                // length are still no proof.
                Some(s) if silent => { let l = pick_lang(lang, s); (port.lines(s, l)?, vec![], Evidence { match_score: Some(0.7), ..Evidence::of(s) }, scores, l) }
                Some(s) => { let l = pick_lang(lang, s); (port.lines(s, l)?, vec![], Evidence { doubtful: true, ..Evidence::of(s) }, scores, l) }
                None => (vec![], vec![], Evidence::default(), scores, lang),
            })
        };
        let Some(h) = usable else { return by_name(scores) };
        let mut all = vec![];
        for s in &sheets {
            if cancel.is_cancelled() { return Err(PipelineError::cancelled()) }
            match port.verify(s, &h.segments, lang, dur, &cancel) {
                Ok(v) => { scores.push((s.origin, s.external_id.clone(), Some(v.fit))); all.push((s, v)) }
                Err(e) if e.is_cancelled() => return Err(e),
                Err(e) => tracing::warn!(error = %e, origin = ?s.origin, "comparison failed"),
            }
        }
        // A slightly lower score is fine for a source with word timing: if it disagrees with the
        // recording, the aligner's times are used anyway. Of the same text, take the one made for a
        // recording of this length.
        let length = |s: &Sheet| 0.02 * (1.0 - s.duration_ms.map_or(1.0, |d| d.abs_diff(dur) as f32 / 10_000.0).min(1.0));
        let rank = |s: &Sheet, v: &crate::ports::Verified| match v.verdict { Verdict::Accept => 2.0, Verdict::Patch => 1.0, Verdict::Reject => 0.0 } + v.fit + if s.has_word_sync { 0.03 } else { 0.0 } + length(s) - if port.mistyped(s, lang) { 0.15 } else { 0.0 };
        let best = all.into_iter().max_by(|a, b| rank(a.0, &a.1).total_cmp(&rank(b.0, &b.1)));
        let from_model = |scores| -> Result<_> { Ok((port.heard_lines(&h.segments, lang)?, vec![], Evidence { origin: LyricOrigin::Model, match_score: Some(if h.quality == Quality::High { 0.8 } else { 0.4 }), doubtful: true, ..Default::default() }, scores, lang)) };
        match best {
            Some((s, v)) if v.verdict != Verdict::Reject => Ok((v.lines, v.conflicts, Evidence { match_score: Some(v.fit), verdict: Some(v.verdict), doubtful: v.unsure, cut: v.cut, ..Evidence::of(s) }, scores, lang)),
            // A weak recogniser cannot prove that lyrics of the right length are wrong.
            Some((s, v)) if h.quality != Quality::High && v.score >= 0.1 && s.duration_ms.is_some_and(|d| d.abs_diff(dur) < 5000) => Ok((port.lines(s, lang)?, vec![], Evidence { match_score: Some(v.score), verdict: Some(v.verdict), doubtful: true, ..Evidence::of(s) }, scores, lang)),
            // A word here and there in minutes of music is what recognisers make up when nobody
            // sings.
            Some((s, _)) if h.chars() * 8 < s.text.chars().filter(|c| c.is_alphanumeric()).count() && (h.chars() as f32) < 40.0 * dur as f32 / 60_000.0 => by_name(scores),
            _ => from_model(scores),
        }
    }).await
}

/// Voices that are cut up, distorted or sped up mean nothing to a recogniser, but the video may say
/// what song it is. If its lyrics have the singing and the rests where the recording has them, they
/// are the right ones, in the source's own times.
async fn by_pattern(
    p: &Arc<Pipeline>,
    song: &Song,
    sheets: &[Sheet],
    lang: Lang,
    scores: &Scores,
    ctx: &TaskCtx,
) -> Result<Option<Picked>> {
    let about = SourceInfo::read(&p.library, &song.id)?.about;
    let found = p.library.candidates(&song.id)?;
    let named = |s: &&Sheet| {
        s.has_line_sync
            && found.iter().any(|c| {
                c.origin == s.origin
                    && c.external_id == s.external_id
                    && p.lyrics.title_fit(&song.title, &c.title) >= 0.95
                    && naming::names_artist(about.as_ref(), &c.artist)
            })
    };
    let mut sheets: Vec<Sheet> = sheets.iter().filter(named).cloned().collect();
    let Some(path) = p.library.stem(song, StemKind::Vocals).filter(|_| !sheets.is_empty()) else {
        return Ok(None);
    };
    sheets.sort_by_key(|s| !s.has_word_sync);
    let x = p.media.samples(&path, 16_000, &ctx.cancel).await?;
    let (port, dur, mut scores) = (p.lyrics.clone(), song.duration_ms, scores.clone());
    let id = song.id.clone();
    blocking(move || {
        let db = energy::rms_db(&x, 160);
        let mut found: Vec<(&Sheet, Vec<Line>, i32)> = vec![];
        for s in &sheets {
            let mut lines = port.lines(s, pick_lang(lang, s))?;
            let Some(by) = post::same_start(&db, &lines) else { continue };
            for x in scores.iter_mut().filter(|x| x.0 == s.origin && x.1 == s.external_id) { x.2 = Some(0.8) }
            let at = |ms: u32| (i64::from(ms) + i64::from(by)).max(0) as u32;
            lines.retain(|l| at(l.start_ms) + 500 < dur);
            for l in &mut lines {
                (l.start_ms, l.end_ms, l.confidence) = (at(l.start_ms), at(l.end_ms).min(dur), 0.5);
                for t in &mut l.tokens { (t.start_ms, t.end_ms, t.confidence) = (at(t.start_ms).min(dur), at(t.end_ms).min(dur), 0.5) }
            }
            found.push((s, lines, by));
        }
        let mut found = found.into_iter();
        let Some((s, mut lines, by)) = found.next() else { return Ok(None) };
        tracing::info!(song = %id, origin = ?s.origin, offset_ms = by, "the words were not understood, but the lyrics are sung where the recording has a voice");
        for (o, more, _) in found {
            let n = post::fill_holes(&db, &mut lines, more);
            if n > 0 { tracing::info!(song = %id, origin = ?o.origin, lines = n, "lines that were missing came from another source") }
        }
        let cut = s.duration_ms.is_some_and(|d| d > dur + SAME_LENGTH_MS);
        let l = pick_lang(lang, s);
        Ok(Some((lines, vec![], Evidence { match_score: Some(0.8), verdict: Some(Verdict::Accept), cut, by_pattern: true, ..Evidence::of(s) }, scores, l)))
    }).await
}

/// Looks for the song by the words that were heard. If the lyrics of a song match from beginning to
/// end, takes its name and returns lyrics for it. Otherwise asks the user, and the import goes on
/// with what there is.
async fn identify(
    p: &Arc<Pipeline>,
    j: &Arc<Job>,
    song: &Song,
    heard: Option<&Heard>,
    lang: Lang,
    ctx: &TaskCtx,
) -> Result<Option<Vec<Sheet>>> {
    let providers = p.settings().lyric_providers;
    let mut named = match heard {
        Some(h) if !providers.is_empty() => match p
            .lyrics
            .identify(&h.segments, lang, song.duration_ms, &providers, &ctx.cancel)
            .await
        {
            Ok(n) => n,
            Err(e) if e.is_cancelled() => return Err(e),
            Err(e) => {
                tracing::warn!(job = %j.id, error = %e, "the song could not be looked up by its words");
                vec![]
            }
        },
        _ => vec![],
    };
    let translated: Vec<String> = named.iter().map(|n| n.guess.title.trim().to_string()).collect();
    for n in &mut named {
        n.guess.title = names::without_translation(&n.guess.title, lang).to_string()
    }
    named.retain(|n| !n.guess.title.is_empty());
    let (port, segments, dur, cancel) = (
        p.lyrics.clone(),
        heard.map(|h| h.segments.clone()).unwrap_or_default(),
        song.duration_ms,
        ctx.cancel.clone(),
    );
    // Compared here with the whole recording, whatever the search thinks of its result.
    let mut named: Vec<(Named, bool)> = blocking(move || {
        Ok(named
            .into_iter()
            .map(|mut n| {
                let v = n
                    .sheet
                    .as_ref()
                    .and_then(|s| port.verify(s, &segments, lang, dur, &cancel).ok());
                if let Some(v) = v.as_ref().filter(|v| v.verdict == Verdict::Reject) {
                    n.guess.confidence = n.guess.confidence.min(v.score)
                }
                let sure = v.is_some_and(|v| v.verdict == Verdict::Accept && !v.unsure);
                (n, sure)
            })
            .collect())
    })
    .await?;
    if ctx.cancel.is_cancelled() {
        return Err(PipelineError::cancelled());
    }
    let off = |n: &Named| {
        n.sheet.as_ref().and_then(|s| s.duration_ms).map_or(u32::MAX, |d| d.abs_diff(dur))
    };
    // Lyrics tell the title. Among recordings of the same song, the length tells the singer.
    named.sort_by(|(a, x), (b, y)| {
        y.cmp(x)
            .then_with(|| (*x && off(a) > SAME_LENGTH_MS).cmp(&(*y && off(b) > SAME_LENGTH_MS)))
            .then_with(|| b.guess.confidence.total_cmp(&a.guess.confidence))
    });
    let mut guesses: Vec<SongGuess> = vec![];
    let known = SourceInfo::read(&p.library, &song.id)?;
    let best = named.first().filter(|n| n.1).map(|n| n.0.clone());
    let found = p.library.candidates(&song.id)?;
    if best.is_none() && known.name(song) == Name::Guessed {
        guesses.extend(choices(p, song, &known, &found).guesses)
    }
    for (n, _) in &named {
        if !guesses.iter().any(|g| {
            names::same(&g.title, &n.guess.title) && names::same(&g.artist, &n.guess.artist)
        }) {
            guesses.push(n.guess.clone())
        }
    }
    guesses.truncate(naming::CHOICES);
    let singer = best.as_ref().filter(|b| {
        b.only_singer
            && off(b) <= SAME_LENGTH_MS
            && !named.iter().any(|(n, sure)| {
                *sure && off(n) <= SAME_LENGTH_MS && !names::same(&n.guess.artist, &b.guess.artist)
            })
    });
    let singer = singer
        .map(|b| b.guess.artist.trim().to_string())
        .filter(|a| naming::performer(&*p.lyrics, known.about.as_ref(), a) == *a);
    let ask = (singer.is_none()).then_some(InfoRequest { guesses });
    // The form with a translation finds more at the sites that use it.
    let aliases: Vec<(String, String)> = best
        .iter()
        .flat_map(|b| {
            translated
                .iter()
                .filter(|t| {
                    **t != b.guess.title && names::without_translation(t, lang) == b.guess.title
                })
                .map(|t| (t.clone(), b.guess.artist.clone()))
        })
        .take(1)
        .collect();
    let song = {
        let _one = lock(&p.naming);
        // The user was faster.
        let now = p.library.require(&song.id)?;
        if SourceInfo::read(&p.library, &song.id)?.name(&now) == Name::Sure {
            return Ok(None);
        }
        let Some(b) = &best else {
            p.name_jobs(&now, ask);
            return Ok(None);
        };
        let title = naming::titled(known.about.as_ref(), &b.guess.title);
        p.library.save_work(
            &song.id,
            SOURCE,
            &SourceInfo {
                name: Name::Sure,
                title: title.clone(),
                aliases: aliases.clone(),
                ..known
            },
        )?;
        let s = p.library.update(&song.id, |s| {
            s.title = title;
            if let Some(a) = singer {
                s.artist = a
            }
        })?;
        p.name_jobs(&s, ask);
        s
    };
    publish(p, song.clone());
    let mut sheets: Vec<Sheet> =
        named.into_iter().filter(|n| n.1).filter_map(|n| n.0.sheet).collect();
    // With the name, the usual search may find better timing.
    match search(p, &song, &SourceInfo { aliases, ..Default::default() }, &[], ctx).await {
        Ok((more, ..)) => sheets.extend(more),
        Err(e) if e.is_cancelled() => return Err(e),
        Err(e) => tracing::warn!(job = %j.id, error = %e, "no further lyrics"),
    }
    Ok(Some(sheets))
}

// ---- alignment ----

fn timed(l: &Line) -> bool {
    l.end_ms > l.start_ms
}

/// Where the words are, by the aligner. Choirs are missing from the lead, so lines that it leaves
/// open are looked for in the whole voice as well. `man` is his part if the two singers of a duet
/// have stems, `pair` two voices without names.
async fn locate(
    p: &Arc<Pipeline>,
    song: &Song,
    input: &std::path::Path,
    lines: &[Line],
    man: Option<Part>,
    pair: Option<&[PathBuf; 2]>,
    ctx: &TaskCtx,
) -> kara_ml::Result<kara_ml::Alignment> {
    let name = |p: Part| p.letter().to_string();
    let voices = man
        .map(|m| [(StemKind::Male, m), (StemKind::Female, Singers::other(m))])
        .into_iter()
        .flatten()
        .filter_map(|(k, part)| Some((name(part), p.library.stem(song, k)?)))
        .collect::<std::collections::BTreeMap<_, _>>();
    let req: Vec<AlignLine> = lines
        .iter()
        .filter(|l| !l.tokens.is_empty())
        .map(|l| AlignLine {
            id: l.id.clone(),
            text: text_of(l),
            tokens: l.tokens.iter().map(|t| t.text.clone()).collect(),
            start_ms: timed(l).then_some(l.start_ms),
            end_ms: timed(l).then_some(l.end_ms),
            kana: p.lyrics.unusual(l, song.lang),
            voice: (l.part != Part::All).then(|| name(l.part)),
        })
        .collect();
    let ask = |input: PathBuf, voices, pair| {
        p.engine
            .align(AlignRequest { input, lang: song.lang, lines: req.clone(), voices, pair }, ctx)
    };
    let mut found = ask(input.into(), voices, pair.cloned()).await?;
    let whole = p.library.stem(song, StemKind::Vocals).filter(|v| v != input);
    let sure = |l: &AlignedLine| {
        l.tokens.iter().map(|t| t.confidence).sum::<f32>() / l.tokens.len().max(1) as f32
    };
    if let Some(i) = whole
        && found.lines.iter().any(|l| sure(l) < 0.5)
    {
        match ask(i, Default::default(), None).await {
            Ok(a) => {
                for l in a.lines {
                    if let Some(f) = found.lines.iter_mut().find(|f| f.id == l.id)
                        && f.tokens.len() == l.tokens.len()
                        && sure(&l) > sure(f) + 0.05
                    {
                        *f = AlignedLine { fits: f.fits, ..l }
                    }
                }
            }
            Err(e) if e.allows_fallback() => {
                tracing::warn!(song = %song.id, error = %e, "lines were looked for in the lead only")
            }
            Err(e) => return Err(e),
        }
    }
    Ok(found)
}

/// A dictionary knows how a word is usually read, not how it is sung: 春風 is はるかぜ in songs. Compares
/// the possible readings with the recording and returns the lines with those that certainly fit
/// better, or `None`.
async fn reread(
    p: &Arc<Pipeline>,
    song: &Song,
    input: &std::path::Path,
    lines: &[Line],
    found: &[AlignedLine],
    ctx: &TaskCtx,
) -> Result<Option<Vec<Line>>> {
    let mut lines = lines.to_vec();
    let mut at = lines.clone();
    // Lines that were not found have no times to look at.
    at.iter_mut().for_each(|l| {
        for t in &mut l.tokens {
            (t.start_ms, t.end_ms) = (0, 0)
        }
    });
    for l in &mut at {
        let Some(a) = found.iter().find(|a| a.id == l.id && a.tokens.len() == l.tokens.len())
        else {
            continue;
        };
        for (t, n) in l.tokens.iter_mut().zip(&a.tokens) {
            (t.start_ms, t.end_ms) = (n.start_ms, n.end_ms)
        }
    }
    let (p2, lang, id) = (p.clone(), song.lang, song.id.clone());
    let (choices, req) = blocking(move || {
        let kept = kept_readings(&p2, &id, &at, lang)?;
        let sheets = p2.library.work::<Vec<Sheet>>(&id, SHEETS)?.unwrap_or_default();
        let mut c = p2.lyrics.choices(&at, lang, &kept, &sheets);
        c.retain(|c| {
            at[c.line].tokens[c.tokens.0..c.tokens.1].iter().any(|t| t.end_ms > t.start_ms)
        });
        let sung = at
            .iter()
            .map(|l| ReadingLine {
                tokens: l
                    .tokens
                    .iter()
                    .zip(p2.lyrics.sound(l))
                    .map(|(t, kana)| SungToken { start_ms: t.start_ms, end_ms: t.end_ms, kana })
                    .collect(),
            })
            .collect();
        Ok((c, sung))
    })
    .await?;
    if choices.is_empty() {
        return Ok(None);
    }
    let words = choices
        .iter()
        .map(|c| WordReadings {
            line: c.line,
            tokens: c.tokens,
            readings: c.readings.iter().map(|r| r.kana.clone()).collect(),
        })
        .collect();
    let models = p
        .engine
        .score_readings(
            ReadingsRequest { input: input.into(), lang, lines: req, choices: words },
            ctx,
        )
        .await?;
    let by: Vec<Vec<Judged>> = (0..choices.len())
        .map(|i| {
            models
                .iter()
                .filter_map(|m| {
                    Some(Judged {
                        scores: m.scores.get(i)?.clone(),
                        fit: m.fit.get(i)?.clone(),
                        exact: m.exact,
                    })
                })
                .collect()
        })
        .collect();
    let n = p.lyrics.choose(&mut lines, lang, &choices, &by);
    tracing::info!(song = %song.id, words = choices.len(), changed = n, "compared the readings with the recording");
    Ok((n > 0).then_some(lines))
}

async fn align(p: Arc<Pipeline>, j: Arc<Job>, id: String, mut ctx: TaskCtx) -> Result<Outcome> {
    let mut song = p.library.require(&id)?;
    if !song.readiness.lyrics {
        return Ok(Skipped);
    }
    let mut chart = p.library.chart(&id)?;
    let seen = chart.clone();
    if chart.lines.iter().all(|l| l.tokens.is_empty()) {
        return Ok(Skipped);
    }
    song = split_voices(&p, song, &ctx).await?;
    let two = levels(&p, &song, &ctx).await?;
    let mut singers: Singers = p.library.work(&id, SINGERS)?.unwrap_or_default();
    let open = singers.open(&chart.lines);
    let at_once = singers.at_once.get_or_insert_with(|| duet::at_once(&seen.lines)).clone();
    let pair = if two.is_none() {
        split_pair(&p, &song, &seen.lines, &at_once, &ctx).await?
    } else {
        None
    };
    let nobody = |p: &Pipeline| {
        Ok::<_, PipelineError>(
            p.library.work::<Split>(&id, VOICES)?.is_some_and(|s| s.done == Some(false))
                || p.library.work::<Duo>(&id, PAIR)?.is_some_and(|s| s.done == Some(false)),
        )
    };
    if two.is_none() && pair.is_none() && open && !singers.given.is_empty() && nobody(&p)? {
        // Another recording, in which there are no two singers after all.
        chart.lines.iter_mut().for_each(|l| l.part = Part::A);
        singers = Singers { at_once: Some(at_once.clone()), ..Default::default() };
    }
    // Known before the lines are placed, and once they are, they may no longer overlap as much.
    if pair.is_some() && open && singers.own.is_none() {
        duet::part_overlaps(&mut chart.lines, &at_once)
    }
    let files = pair.as_ref().map(|x| &x.0);
    let man = |lines: &[Line]| two.as_ref().and_then(|t| t.man(lines));
    // Who sings what follows from where the lines are.
    let give = |lines: &mut [Line], at: &[Line]| {
        let Some(t) = two.as_ref().filter(|_| open) else { return false };
        let mut at = at.to_vec();
        if t.assign(&mut at).is_none() {
            return false;
        }
        let mut other = false;
        for (l, a) in lines.iter_mut().zip(at) {
            other |= l.part != a.part;
            l.part = a.part
        }
        other
    };
    let input = vocals(&p.library, &song);
    let mut failure = None;
    let mut found = None;
    // An aligner looks for the same sounds that the recogniser could not make out.
    let by_pattern = p.library.work::<Evidence>(&id, EVIDENCE)?.is_some_and(|e| e.by_pattern)
        && chart.lines.iter().all(timed);
    let mut can =
        !by_pattern && input.is_some() && p.engine.capabilities().await.align != Quality::None;
    if can {
        match gate(&p, &j, Stage::Align, Work::Align(song.lang), None, &mut ctx).await {
            Gate::Go { .. } => {}
            Gate::Leave => can = false,
            Gate::Ask(a) => return Ok(Outcome::Ask(a)),
        }
    }
    if let Some(i) = input.clone().filter(|_| can) {
        match locate(&p, &song, &i, &chart.lines, man(&chart.lines), files, &ctx).await {
            Ok(a) => {
                // Guessed times say nothing about sounds.
                let new = if a.quality == Quality::High {
                    reread(&p, &song, &i, &chart.lines, &a.lines, &ctx).await
                } else {
                    Ok(None)
                };
                // The dictionary's readings do as well.
                let new = match new {
                    Err(e) if e.is_cancelled() => return Err(e),
                    Err(e) => {
                        tracing::debug!(song = %id, error = %e, "the readings were not compared with the recording");
                        None
                    }
                    Ok(n) => n,
                };
                let at = duet::placed(&chart.lines, &a.lines);
                let given = give(&mut chart.lines, &at);
                found = Some(a.lines);
                // With other words, or when it is known who sings them, there may be a better
                // place.
                if new.is_some() || given {
                    let mut lines = new.unwrap_or_else(|| chart.lines.clone());
                    let mut at = at;
                    for ((l, a), c) in lines.iter_mut().zip(&mut at).zip(&chart.lines) {
                        (l.part, a.part) = (c.part, c.part)
                    }
                    match locate(&p, &song, &i, &lines, man(&at), files, &ctx).await {
                        Ok(a) => (chart.lines, found) = (lines, Some(a.lines)),
                        Err(e) if e.allows_fallback() => {
                            tracing::warn!(song = %id, error = %e, "the readings stay as they are")
                        }
                        Err(e) => return Err(e.into()),
                    }
                }
            }
            Err(e) if e.allows_fallback() => failure = Some(PipelineError::from(e)),
            Err(e) => return Err(e.into()),
        }
    }
    let aligner = found.is_some();
    let words_timed =
        |l: &Line| l.tokens.len() > 1 && l.tokens.windows(2).any(|w| w[1].start_ms > w[0].start_ms);
    if found.is_none() {
        // Without an aligner: words from the source if it has them, otherwise by loudness.
        if !by_pattern && !chart.lines.iter().any(words_timed) {
            let path = input
                .or_else(|| p.library.stem(&song, StemKind::Original))
                .ok_or_else(|| PipelineError::not_found("audio"))?;
            let x = p.media.samples(&path, 16_000, &ctx.cancel).await?;
            let req: Vec<AlignLine> = chart
                .lines
                .iter()
                .filter(|l| !l.tokens.is_empty())
                .map(|l| AlignLine {
                    id: l.id.clone(),
                    text: text_of(l),
                    tokens: l.tokens.iter().map(|t| t.text.clone()).collect(),
                    start_ms: timed(l).then_some(l.start_ms),
                    end_ms: timed(l).then_some(l.end_ms),
                    ..Default::default()
                })
                .collect();
            found = blocking(move || {
                Ok(energy::align(&req, &energy::phrases(&energy::rms_db(&x, 160), 10.0, 350.0)))
            })
            .await?;
        }
        if found.is_none() && !chart.lines.iter().any(timed) {
            return Err(failure.unwrap_or_else(|| {
                PipelineError::new(ErrorCode::ModelMissing, "no timing for these lyrics")
            }));
        }
    }
    // Only from the aligner; guessing by loudness is no judge of anything.
    let source = aligner.then(|| chart.lines.clone());
    let word_sync = p.library.work::<Evidence>(&id, EVIDENCE)?.unwrap_or_default().word_sync;
    let overlap = post::overlapping(&chart.lines);
    let fits = found.iter().flatten().filter_map(|a| Some((a.id.clone(), a.fits?))).collect();
    for a in found.into_iter().flatten() {
        let Some(l) =
            chart.lines.iter_mut().find(|l| l.id == a.id && l.tokens.len() == a.tokens.len())
        else {
            continue;
        };
        let sure =
            a.tokens.iter().map(|t| t.confidence).sum::<f32>() / a.tokens.len().max(1) as f32;
        let start = a.tokens.first().map_or(0, |t| t.start_ms);
        // An uncertain result far from where the line should be is worse than the source's own
        // time.
        if timed(l) && sure < 0.3 && words_timed(l) && start.abs_diff(l.start_ms) > 700 {
            continue;
        }
        // Two lines at once that could not be told apart: the aligner puts one after the other.
        if sure < 0.3 && overlap.contains(&l.id) && start.abs_diff(l.start_ms) > 300 {
            let (n, ms) = (l.tokens.len() as u32, l.end_ms - l.start_ms);
            for (k, t) in (0..).zip(&mut l.tokens) {
                (t.start_ms, t.end_ms, t.confidence) =
                    (l.start_ms + ms * k / n, l.start_ms + ms * (k + 1) / n, sure)
            }
            l.confidence = sure;
            continue;
        }
        for (t, n) in l.tokens.iter_mut().zip(&a.tokens) {
            t.start_ms = n.start_ms;
            t.end_ms = n.end_ms;
            t.confidence = n.confidence
        }
        l.start_ms = start;
        l.end_ms = a.tokens.iter().map(|t| t.end_ms).max().unwrap_or(start);
        l.confidence = sure;
    }
    let mut times = source
        .as_ref()
        .filter(|_| word_sync)
        .and_then(|s| post::prefer_source(s, &mut chart.lines));
    if let Some(s) = &source {
        let moved = post::rescue(s, &mut chart.lines);
        if !moved.is_empty() {
            tracing::info!(song = %id, lines = moved.len(), "lines the aligner lost are where the source has them");
            let t = times.get_or_insert_with(Default::default);
            t.differ.retain(|l| !moved.contains(l));
            t.lines.extend(moved);
        }
    }
    if by_pattern {
        times = Some(post::SourceTiming {
            lines: chart.lines.iter().map(|l| l.id.clone()).collect(),
            ..Default::default()
        })
    }
    if let Some(t) = &times {
        tracing::info!(song = %id, offset_ms = t.offset_ms, spread_ms = t.spread_ms, lines = t.lines.len(), differ = t.differ.len(), "using the word times of the source")
    }
    p.library.save_work(&id, TIMING, &times.unwrap_or_default())?;
    if aligner || chart.lines.iter().all(timed) {
        let at = chart.lines.clone();
        give(&mut chart.lines, &at);
    }
    singers.man = man(&chart.lines);
    singers.own = match &pair {
        Some(([a, b], duo)) => {
            let equal = levels_of(&p, [a, b], &ctx).await?.equal(&chart.lines);
            Some(duet::Owners { equal, ..duet::follow(&mut chart.lines, &fits, &duo.breaks, open) })
        }
        None => None,
    };
    if open && singers.own.is_some() {
        singers.given = chart.lines.iter().map(|l| (l.id.clone(), l.part)).collect()
    }
    if open && two.is_some() {
        singers.given = if post::count_parts(&chart.lines) > 1 {
            chart.lines.iter().map(|l| (l.id.clone(), l.part)).collect()
        } else {
            Default::default()
        }
    }
    p.library.save_work(&id, SINGERS, &singers)?;
    let p2 = p.clone();
    let song = blocking(move || {
        // Hints are in the lyrics as they came.
        let offer = duet_model(&p2, &song, &seen.lines)?;
        let chart = compose(&p2, &j, &song, &seen, chart)?;
        p2.library.update(&song.id, |s| {
            s.duet_model = offer;
            s.readiness.timing = true;
            s.parts = post::count_parts(&chart.lines)
        })
    })
    .await?;
    publish(&p, song);
    match failure {
        Some(e) => Err(e),
        None => Ok(Done),
    }
}

/// Joins words, pitch curve and notes into the final chart and stores it. `chart` was made from
/// `seen`.
fn compose(p: &Pipeline, j: &Job, song: &Song, seen: &Chart, mut chart: Chart) -> Result<Chart> {
    let lib = &p.library;
    let f0 = lib.f0(&song.id).ok();
    if let Some(f0) = &f0 {
        let t: post::SourceTiming = lib.work(&song.id, TIMING)?.unwrap_or_default();
        post::hold_words(&mut chart.lines, f0, &t.lines)
    }
    let notes = lib.work::<Vec<Note>>(&song.id, NOTES)?;
    let sung: Sung = lib.work(&song.id, VOICE_NOTES)?.unwrap_or_default();
    let singers = lib
        .work::<Singers>(&song.id, SINGERS)?
        .filter(|_| sung.iter().all(|v| !v.is_empty()))
        .unwrap_or_default();
    let map = |lines: &[Line], n: &Vec<Note>| match (singers.man, &singers.own) {
        (Some(m), _) => duet::notes(lines, m, sung.clone(), n.clone()),
        (_, Some(o)) => duet::pair_notes(lines, o, &sung, n.clone()),
        _ => post::map_notes(lines, n.clone()),
    };
    let talk = lib.work::<Option<Vec<(u32, u32)>>>(&song.id, TALK)?.flatten().zip(f0.as_ref());
    let by_hand = lib.work::<bool>(&song.id, EDITED)?.unwrap_or(false);
    if let Some((talk, f0)) = &talk {
        if let Some(n) = &notes {
            chart.notes = map(&chart.lines, n)
        }
        post::mark_talk(&mut chart, f0, talk, !by_hand, false);
    }
    revise(p, j, &song.id, |now| {
        let edited = now.as_ref().is_some_and(|n| n.notes != seen.notes);
        let mut c = match now {
            Some(now) => keep_edits(seen, chart.clone(), now),
            None => chart.clone(),
        };
        if let Some(n) = notes.as_ref().filter(|_| !edited) {
            c.notes = map(&c.lines, n);
            if let Some((talk, f0)) = &talk {
                post::mark_talk(&mut c, f0, talk, false, true)
            }
        }
        post::tidy(&mut c, song.duration_ms);
        Ok(c)
    })
}

// ---- melody ----

/// Words that the karaoke model gave to the backing. With two singers it follows one of them, and a
/// verse of the other is then missing from the lead: no pitch there, and it plays along with the
/// backing. The lyrics tell which lines are the main ones.
fn stolen(lines: &[Line], vocals: &[f32], lead: &[f32]) -> Vec<(u32, u32)> {
    const HOP: u32 = 50;
    let level = |x: &[f32]| energy::rms_db(x, (LEVEL_RATE / 1000 * HOP) as usize);
    let (v, l) = (level(vocals), level(lead));
    let mut order = v.clone();
    order.sort_by(f32::total_cmp);
    let floor = order.get(order.len() * 95 / 100).map_or(-55.0, |p| (p - 25.0).max(-55.0));
    // Frames with a voice, and how many of them the lead has.
    let count = |a: u32, b: u32| {
        (a / HOP..b.div_ceil(HOP))
            .filter_map(|i| Some((*v.get(i as usize)?, *l.get(i as usize)?)))
            .filter(|x| x.0 > floor)
            .fold((0u32, 0u32), |n, (v, l)| (n.0 + 1, n.1 + u32::from(l > v - 15.0)))
    };
    let gone = |a: u32, b: u32| {
        let (sung, there) = count(a, b);
        sung * HOP >= 100 && there * 2 < sung
    };
    let mut out: Vec<(u32, u32)> = vec![];
    let main: Vec<&Line> =
        lines.iter().filter(|l| !l.background && l.end_ms > l.start_ms).collect();
    for l in &main {
        if gone(l.start_ms, l.end_ms) {
            out.push((l.start_ms, l.end_ms));
            continue;
        }
        // Part of a line, if it is more than a word or an echo.
        let words: Vec<_> = l
            .tokens
            .iter()
            .filter(|t| t.end_ms > t.start_ms && !t.text.trim().is_empty())
            .collect();
        for run in words.chunk_by(|a, b| gone(a.start_ms, a.end_ms) == gone(b.start_ms, b.end_ms)) {
            let (a, b) = (run[0].start_ms, run[run.len() - 1].end_ms);
            if b.saturating_sub(a) >= 800 && gone(a, b) {
                out.push((a, b))
            }
        }
    }
    out.sort_unstable();
    // A little room for breath and release, but not into what the lead sings before and after.
    let ends = |t: u32| main.iter().map(|l| l.end_ms).filter(|e| *e <= t).max().unwrap_or(0);
    let starts =
        |t: u32| main.iter().map(|l| l.start_ms).filter(|s| *s >= t).min().unwrap_or(u32::MAX);
    let mut joined: Vec<(u32, u32)> = vec![];
    for (a, b) in out {
        let (a, b) = (a.saturating_sub(120).max(ends(a)), (b + 200).min(starts(b)));
        match joined.last_mut() {
            Some(x) if a <= x.1 + 60 => x.1 = x.1.max(b),
            _ => joined.push((a, b)),
        }
    }
    joined
}
const LEVEL_RATE: u32 = 16_000;
/// Puts lines of the lyrics that ended up in the backing back into the lead.
async fn restore_lead(p: &Arc<Pipeline>, song: Arc<Song>, ctx: &TaskCtx) -> Result<Arc<Song>> {
    let [Some(lead), Some(backing), Some(vocals)] =
        [StemKind::Lead, StemKind::Backing, StemKind::Vocals].map(|k| p.library.stem(&song, k))
    else {
        return Ok(song);
    };
    let Ok(chart) = p.library.chart(&song.id) else { return Ok(song) };
    if !song.readiness.timing || lead == vocals {
        return Ok(song);
    }
    let (v, l) = (
        p.media.samples(&vocals, LEVEL_RATE, &ctx.cancel).await?,
        p.media.samples(&lead, LEVEL_RATE, &ctx.cancel).await?,
    );
    let spans = blocking(move || Ok(stolen(&chart.lines, &v, &l))).await?;
    if spans.is_empty() {
        return Ok(song);
    }
    tracing::info!(song = %song.id, parts = spans.len(), ms = spans.iter().map(|s| s.1 - s.0).sum::<u32>(), "the lead was taken for backing here");
    let dir = p.library.dir(&song.id)?.join(crate::library::WORK);
    tokio::fs::create_dir_all(&dir).await?;
    let new = [dir.join("lead.flac"), dir.join("backing.flac")];
    p.media.move_to_lead(&lead, &backing, &spans, [&new[0], &new[1]], &ctx.cancel).await?;
    let lib = p.library.clone();
    let song = blocking(move || {
        // The lead first. If the program ends in between, these lines are heard twice, but none is
        // lost.
        for (k, n) in [StemKind::Lead, StemKind::Backing].into_iter().zip(&new) {
            let (Some(old), Some(to)) = (song.stems.get(k.key()), lib.stem(&song, k)) else {
                continue;
            };
            crate::library::rename_retry(n, &to)?;
            let a = lib.asset(&song.id, &old.path, old.gain_db)?;
            lib.update(&song.id, |s| {
                s.stems.insert(k.key().into(), a);
            })?;
        }
        lib.require(&song.id)
    })
    .await?;
    publish(p, song.clone());
    Ok(song)
}

async fn melody(p: Arc<Pipeline>, j: Arc<Job>, id: String, mut ctx: TaskCtx) -> Result<Outcome> {
    let mut song = p.library.require(&id)?;
    // Only makes the result better, so a failure must not stop the song. A draft has the recordings
    // of its song.
    if !id.ends_with(crate::library::DRAFT) {
        match restore_lead(&p, song.clone(), &ctx).await {
            Ok(s) => song = s,
            Err(e) if e.is_cancelled() => return Err(e),
            Err(e) => tracing::warn!(song = %id, error = %e, "lines in the backing stay there"),
        }
    }
    if p.engine.capabilities().await.melody == Quality::None {
        return Ok(Skipped);
    }
    let Some(input) = vocals(&p.library, &song) else { return Ok(Skipped) };
    match gate(&p, &j, Stage::Melody, Work::Melody, None, &mut ctx).await {
        Gate::Go { .. } => {}
        Gate::Leave => return Ok(Skipped),
        Gate::Ask(a) => return Ok(Outcome::Ask(a)),
    }
    let mix = p.library.stem(&song, StemKind::Original);
    let empty = Chart {
        version: PACKAGE_VERSION,
        song_id: id.clone(),
        lines: vec![],
        notes: vec![],
        offset_ms: 0,
        beats_ms: vec![],
        downbeats_ms: vec![],
    };
    let seen = p.library.chart(&id).unwrap_or(empty);
    let m =
        p.engine.melody(MelodyRequest { input, mix, bpm: None, notes_only: false }, &ctx).await?;
    // One melody at a time is all that can be read from a recording, so each singer of a duet gets
    // a pass of their own.
    let voices = match melodies(&p, &song, &ctx).await {
        Ok(s) => s,
        Err(e) if e.is_cancelled() => return Err(e),
        Err(e) => {
            tracing::warn!(song = %id, error = %e, "one melody for both singers");
            Sung::default()
        }
    };
    let man = levels(&p, &song, &ctx).await?.and_then(|l| l.man(&seen.lines));
    let p2 = p.clone();
    let song = blocking(move || {
        let lib = &p2.library;
        let mut f0: F0Track = m.f0;
        // One value per hop for the whole song, whatever the model returned.
        let frames = (song.duration_ms as f32 / f0.hop_ms).ceil() as usize;
        f0.cents.resize(frames, 0);
        f0.rms_db.resize(frames, -120);
        lib.save_f0(&song.id, &f0)?;
        let mut notes = m.notes;
        // Without words, a few notes are what is left of the instruments. Long humming would be
        // worth singing.
        let sung =
            notes.iter().map(|n| u64::from(n.end_ms.saturating_sub(n.start_ms))).sum::<u64>();
        if lib.work::<Heard>(&song.id, HEARD)?.is_some_and(|h| h.nobody_sings())
            && sung * 10 < u64::from(song.duration_ms)
        {
            notes.clear()
        }
        lib.save_work(&song.id, NOTES, &notes)?;
        lib.save_work(&song.id, VOICE_NOTES, &voices)?;
        if man.is_some() {
            lib.save_work(
                &song.id,
                SINGERS,
                &Singers { man, ..lib.work(&song.id, SINGERS)?.unwrap_or_default() },
            )?
        }
        lib.save_work(&song.id, TALK, &m.talk)?;
        let mut ev: Evidence = lib.work(&song.id, EVIDENCE)?.unwrap_or_default();
        ev.bpm = m.bpm;
        ev.beats_ms = m.beats_ms;
        ev.downbeats_ms = m.downbeats_ms;
        lib.save_work(&song.id, EVIDENCE, &ev)?;
        let chart = compose(&p2, &j, &song, &seen, seen.clone())?;
        lib.update(&song.id, |s| {
            s.readiness.melody = !chart.notes.is_empty();
            derive(s, &chart)
        })
    })
    .await?;
    publish(&p, song);
    Ok(Done)
}

/// Notes of the man and of the woman, or of the two voices of a [`Duo`]. Both empty if there are no
/// two singers.
async fn melodies(p: &Pipeline, song: &Song, ctx: &TaskCtx) -> Result<Sung> {
    let [m, f] = match [StemKind::Male, StemKind::Female].map(|k| p.library.stem(song, k)) {
        [Some(m), Some(f)] => [m, f],
        _ => match pair_files(p, song)? {
            Some(f) => f,
            None => return Ok(Sung::default()),
        },
    };
    let one = |input| {
        p.engine.melody(MelodyRequest { input, mix: None, bpm: None, notes_only: true }, ctx)
    };
    Ok([one(m).await?.notes, one(f).await?.notes])
}

/// Fields of `Song` that follow from the chart alone.
pub(crate) fn derive(s: &mut Song, chart: &Chart) {
    // Nobody sings two melodies at once.
    let mut own = chart.clone();
    own.one_voice();
    let chart = &own;
    s.range = kara_dsp::analyze_range(&chart.sung_notes().cloned().collect::<Vec<_>>());
    s.difficulty =
        chart.sung_notes().next().is_some().then(|| kara_dsp::estimate_difficulty(chart));
    s.difficulty_parts = kara_dsp::difficulty_parts(chart);
    s.contour = kara_dsp::contour(chart, s.duration_ms);
    s.parts = post::count_parts(&chart.lines);
}

// ---- package ----

async fn package(p: Arc<Pipeline>, j: Arc<Job>, id: String, ctx: TaskCtx) -> Result<Outcome> {
    let song = p.library.require(&id)?;
    let src = p
        .library
        .stem(&song, StemKind::Original)
        .or_else(|| p.library.stem(&song, StemKind::Instrumental));
    let a = match src {
        Some(f) => {
            let x = p.media.samples(&f, analysis::RATE, &ctx.cancel).await?;
            ctx.progress(0.3);
            blocking(move || Ok(analysis::analyze(&x))).await?
        }
        None => Default::default(),
    };
    ctx.progress(0.8);
    let keep_original = p.settings().keep_original_audio;
    let p2 = p.clone();
    let song = blocking(move || {
        let lib = &p2.library;
        let ev: Evidence = lib.work(&id, EVIDENCE)?.unwrap_or_default();
        let (beats, down) = if ev.beats_ms.is_empty() {
            (a.beats_ms, vec![])
        } else {
            (ev.beats_ms, ev.downbeats_ms)
        };
        let chart = revise(&p2, &j, &id, |c| {
            Ok(Chart {
                beats_ms: beats.clone(),
                downbeats_ms: down.clone(),
                ..c.unwrap_or(Chart {
                    version: PACKAGE_VERSION,
                    song_id: id.clone(),
                    lines: vec![],
                    notes: vec![],
                    offset_ms: 0,
                    beats_ms: vec![],
                    downbeats_ms: vec![],
                })
            })
        })?;
        let open = lib.conflicts(&id)?.iter().filter(|c| !c.resolved).count() as u32;
        let drop_original = !keep_original && song.readiness.stems;
        let f0 = lib.f0(&id).ok();
        let song = lib.update(&id, |s| {
            derive(s, &chart);
            s.bpm = ev.bpm.or(a.bpm);
            s.musical_key = a.key.or(s.musical_key.take());
            let times = s.readiness.timing;
            let bars =
                if chart.downbeats_ms.is_empty() { &chart.beats_ms } else { &chart.downbeats_ms };
            (s.sections, s.preview_ms) = sections::sections(
                if times { &chart.lines } else { &[] },
                s.duration_ms,
                &a.curve,
                f0.as_ref(),
                bars,
                a.highlight_ms,
            );
            s.quality = post::quality(
                &chart,
                ev.origin,
                post::Evidence {
                    match_score: ev.match_score,
                    trusted: ev.trusted,
                    doubtful: ev.doubtful,
                    wordless: ev.wordless,
                    conflicts: open,
                },
            );
            if drop_original {
                s.stems.remove(StemKind::Original.key());
            }
        })?;
        if drop_original {
            let _ = std::fs::remove_file(lib.dir(&id)?.join("original.flac"));
        }
        Ok(song)
    })
    .await?;
    publish(&p, song);
    Ok(Done)
}

#[cfg(test)]
mod lead_check {
    use super::*;
    /// `KARA_SONGS=<library> KARA_OUT=<folder>`: what would be moved in real songs. Nothing in the
    /// library changes.
    #[tokio::test]
    #[ignore = "needs a library"]
    async fn real_songs() {
        let (lib, out) = (
            PathBuf::from(std::env::var("KARA_SONGS").unwrap()),
            PathBuf::from(std::env::var("KARA_OUT").unwrap()),
        );
        let ctx = TaskCtx::new(Default::default(), |_| {});
        let ff = std::path::Path::new("ffmpeg");
        for d in std::fs::read_dir(lib).unwrap().flatten().map(|d| d.path()) {
            let read = |n: &str| std::fs::read(d.join(n)).ok();
            let (Some(s), Some(c)) = (read("song.json"), read("chart.json")) else { continue };
            let (s, c): (Song, Chart) =
                (serde_json::from_slice(&s).unwrap(), serde_json::from_slice(&c).unwrap());
            let [Some(v), Some(l), Some(b)] =
                ["vocals", "lead", "backing"].map(|k| s.stems.get(k).map(|a| d.join(&a.path)))
            else {
                continue;
            };
            let t = std::time::Instant::now();
            let level = async |p: &std::path::Path| {
                kara_ml::native::ffmpeg::decode(ff, p, LEVEL_RATE, 1, &ctx).await.unwrap()
            };
            let spans = stolen(&c.lines, &level(&v).await, &level(&l).await);
            let to = out.join(&s.id);
            std::fs::create_dir_all(&to).unwrap();
            if !spans.is_empty() {
                kara_ml::native::ffmpeg::shift(
                    ff,
                    &l,
                    &b,
                    &spans,
                    [&to.join("lead.flac"), &to.join("backing.flac")],
                    &ctx,
                )
                .await
                .unwrap();
            }
            std::fs::write(to.join("spans.json"), serde_json::to_vec(&spans).unwrap()).unwrap();
            println!(
                "{} | {} parts, {} ms | {:?} | {spans:?}",
                s.title,
                spans.len(),
                spans.iter().map(|s| s.1 - s.0).sum::<u32>(),
                t.elapsed()
            );
        }
    }
}
