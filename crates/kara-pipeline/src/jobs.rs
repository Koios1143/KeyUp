//! Import jobs on disk, one file each, so that they survive a restart.

use crate::{
    Result, SongLanguage,
    library::{read_json, write_json},
    ports::MediaInput,
};
use kara_core::{
    ApiError, ImportJob, ImportMode, ImportRequest, JobState, Lang, LyricOrigin, ModelAnswer,
    Stage, StageState, StageStatus,
};
use kara_ml::Work;
use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf};

pub const STAGES: [Stage; 8] = [
    Stage::Fetch,
    Stage::Separate,
    Stage::Lyrics,
    Stage::Transcribe,
    Stage::Verify,
    Stage::Align,
    Stage::Melody,
    Stage::Package,
];
/// What `ImportMode::Simple` runs: no models at all.
pub const SIMPLE: [Stage; 3] = [Stage::Fetch, Stage::Lyrics, Stage::Package];
/// Finished jobs beyond this number are forgotten, oldest first.
const KEEP_FINISHED: usize = 200;

/// Which lyrics to use instead of the current ones.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum LyricsChoice {
    /// From `Library::candidates`.
    Candidate { origin: LyricOrigin, external_id: String },
    /// Plain text or any supported format.
    Text { text: String },
    /// None of those that were found: only what the model hears.
    Heard,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum JobKind {
    Import { request: ImportRequest, input: MediaInput },
    Reprocess,
    Lyrics { choice: LyricsChoice },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JobRecord {
    pub job: ImportJob,
    pub what: JobKind,
    /// Length of the song, once known; used for the time estimate.
    #[serde(default)]
    pub song_ms: Option<u32>,
    /// `SongReady` was sent; it must not be sent again after a restart or retry.
    #[serde(default)]
    pub ready_sent: bool,
    /// Playlists that wait for this song.
    #[serde(default)]
    pub playlists: Vec<String>,
    /// The person who asked for the song was asked which one it is, see `ImportJob::asks_name`.
    /// That happens once.
    #[serde(default)]
    pub name_asked: bool,
    /// They have answered, so the name is settled. What is left to ask is what they could not see:
    /// the lyrics.
    #[serde(default)]
    pub named: bool,
    /// The user named the song while the job was running: the lyrics have to be found again.
    #[serde(default)]
    pub renamed: bool,
    /// Stages that have to run again because the user has changed what they depend on.
    #[serde(default)]
    pub redo: Vec<Stage>,
    /// Works on a copy of the song, which replaces its lyrics at the end.
    #[serde(default)]
    pub draft: bool,
    /// Takes the place of the old lyrics even while somebody sings the song.
    #[serde(default)]
    pub at_once: bool,
    /// For another computer: its user is asked, nobody here.
    #[serde(default)]
    pub passive: bool,
    /// The user named another language while the job was running: the words have to be recognised
    /// again as well.
    #[serde(default)]
    pub relisten: bool,
    /// The only chart that this job may replace: the one its user has seen, then the ones it wrote
    /// itself. `None` replaces any.
    #[serde(default)]
    pub expected: Option<String>,
    /// How often in a row the program ended in the middle of the same stages.
    #[serde(default)]
    pub interrupted: u32,
    /// What the user decided about missing models, for this song.
    #[serde(default)]
    pub models: Option<ModelAnswer>,
    /// What the user has answered about models for this song, and the models that were in question.
    /// Without others, the question does not come again.
    #[serde(default)]
    pub answered: Option<Answered>,
    /// The open question about models; what is shown is in `job.needs_models`.
    #[serde(default)]
    pub asked: Option<Asked>,
    /// The language, decided before the question came up.
    #[serde(default)]
    pub lang: Option<SongLanguage>,
    /// The user was told that the song is in this language, which is not one of the chosen ones.
    #[serde(default)]
    pub told: Option<Lang>,
    /// What the import has taken from its request so far. A later request for the same link can add
    /// to it.
    #[serde(default)]
    pub used: Option<Said>,
    /// The program was closed properly, so this was not a crash.
    #[serde(default)]
    pub closed: bool,
}
/// What a request says about the song itself.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Said {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub lang: Option<Lang>,
    pub lyrics: Option<String>,
}
fn given(v: &Option<String>) -> Option<String> {
    v.as_deref().map(str::trim).filter(|v| !v.is_empty()).map(String::from)
}
impl Said {
    pub fn of(r: &ImportRequest) -> Self {
        Self {
            title: given(&r.title),
            artist: given(&r.artist),
            lang: r.lang.filter(|l| *l != Lang::Unknown),
            lyrics: given(&r.lyrics),
        }
    }
}
/// Takes from a later request for the same link what the first one left open.
pub fn add_missing(first: &mut ImportRequest, more: &ImportRequest) {
    let more = Said::of(more);
    // An artist that belongs to another title would name a song that does not exist.
    if given(&first.title).is_none() || given(&first.title) == more.title {
        if given(&first.title).is_none() && more.title.is_some() {
            (first.title, first.artist) = (more.title, more.artist.or(first.artist.take()))
        } else if given(&first.artist).is_none() {
            first.artist = more.artist
        }
    }
    if first.lang.is_none_or(|l| l == Lang::Unknown) {
        first.lang = more.lang
    }
    if given(&first.lyrics).is_none() {
        first.lyrics = more.lyrics
    }
}
/// Two people want the same song: whoever may have the longer one decides.
pub fn longer_limit(first: Option<u32>, more: Option<u32>) -> Option<u32> {
    Some(first?.max(more?))
}
/// A stage that waits for models, and what it wants to do with them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Asked {
    pub stage: Stage,
    pub work: Vec<Work>,
    pub lang: Option<Lang>,
}
/// A song that crashes the program must not do so at every start.
pub const MAX_INTERRUPTED: u32 = 2;
/// What depends on the name of a song. Stems and melody do not.
pub const BY_NAME: [Stage; 4] = [Stage::Lyrics, Stage::Verify, Stage::Align, Stage::Package];

impl JobRecord {
    /// `stages` are the ones to run. The job lists all stages of the mode, the others as skipped.
    pub fn new(what: JobKind, mode: ImportMode, stages: &[Stage], now: f64) -> Self {
        let stages = of_mode(mode)
            .iter()
            .map(|s| StageStatus {
                stage: *s,
                state: if stages.contains(s) { StageState::Pending } else { StageState::Skipped },
                progress: 0.0,
                done: None,
                total: None,
            })
            .collect();
        Self {
            what,
            song_ms: None,
            ready_sent: false,
            playlists: vec![],
            name_asked: false,
            named: false,
            renamed: false,
            relisten: false,
            redo: vec![],
            draft: false,
            at_once: false,
            passive: false,
            answered: None,
            expected: None,
            used: None,
            interrupted: 0,
            closed: false,
            models: None,
            asked: None,
            lang: None,
            told: None,
            job: ImportJob {
                library_song: None,
                needs_info: None,
                for_room: false,
                asks_name: None,
                review: None,
                needs_models: None,
                gpu: None,
                notes: vec![],
                host: None,
                mode,
                temporary: false,
                id: crate::library::new_id(),
                song_id: None,
                title: String::new(),
                artist: String::new(),
                thumbnail: None,
                state: JobState::Queued,
                stages,
                progress: 0.0,
                eta_ms: None,
                error: None,
                requested_by: None,
                created_at: now,
                finished_at: None,
            },
        }
    }
    /// The song that the stages work on.
    pub fn subject(&self) -> Option<String> {
        self.job
            .song_id
            .as_deref()
            .map(|s| if self.draft { crate::library::draft_of(s) } else { s.into() })
    }
    pub fn stage(&self, s: Stage) -> &StageStatus {
        self.job.stages.iter().find(|x| x.stage == s).unwrap_or(&NOT_LISTED)
    }
    pub fn stage_mut(&mut self, s: Stage) -> &mut StageStatus {
        let i = self.job.stages.iter().position(|x| x.stage == s).unwrap_or_else(|| {
            let i = self
                .job
                .stages
                .iter()
                .position(|x| index(x.stage) > index(s))
                .unwrap_or(self.job.stages.len());
            self.job.stages.insert(i, StageStatus { stage: s, ..NOT_LISTED });
            i
        });
        &mut self.job.stages[i]
    }
    /// Does the same song in the other way. Downloads and, for a full song, search results are
    /// kept.
    pub fn set_mode(&mut self, mode: ImportMode) {
        if self.job.mode == mode {
            return;
        }
        self.job.mode = mode;
        let old = std::mem::take(&mut self.job.stages);
        self.job.stages =
            of_mode(mode)
                .iter()
                .map(|s| {
                    let keep = |x: &&StageStatus| {
                        x.stage == Stage::Fetch
                            || mode == ImportMode::Full
                                && x.stage == Stage::Lyrics
                                && matches!(x.state, StageState::Done | StageState::Running)
                    };
                    old.iter().find(|x| x.stage == *s).filter(keep).cloned().unwrap_or(
                        StageStatus { stage: *s, state: StageState::Pending, ..NOT_LISTED },
                    )
                })
                .collect();
    }
    /// Puts the stages back in line that depend on what the user has changed: the name, or
    /// something in the question about the song.
    pub fn follow_name(&mut self) {
        let mut again = std::mem::take(&mut self.redo);
        if std::mem::take(&mut self.renamed) {
            again.extend(BY_NAME);
            if std::mem::take(&mut self.relisten) {
                again.push(Stage::Transcribe)
            }
        }
        if again.is_empty() {
            return;
        }
        // The answer decides, not lyrics that were chosen before.
        if again.contains(&Stage::Lyrics) && matches!(self.what, JobKind::Lyrics { .. }) {
            self.what = JobKind::Reprocess
        }
        if again.contains(&Stage::Transcribe) {
            self.lang = None
        }
        for s in &mut self.job.stages {
            if again.contains(&s.stage) {
                *s = StageStatus { stage: s.stage, state: StageState::Pending, ..NOT_LISTED }
            }
        }
    }
    /// Something changed that has to be known before the lyrics are compared with the recording.
    pub fn look_again(&self) -> bool {
        self.renamed || self.redo.iter().any(|s| matches!(s, Stage::Lyrics | Stage::Transcribe))
    }
    pub fn finished(&self) -> bool {
        matches!(self.job.state, JobState::Done | JobState::Failed | JobState::Cancelled)
    }
    /// Interrupted and failed stages run again, and those that had to work without their results.
    /// Other finished stages are kept.
    pub fn rewind(&mut self) {
        let mut again: Vec<Stage> = self
            .job
            .stages
            .iter()
            .filter(|s| matches!(s.state, StageState::Running | StageState::Failed))
            .map(|s| s.stage)
            .collect();
        // The stages that a simple import leaves out are not missing.
        let import =
            matches!(self.what, JobKind::Import { .. }) && self.job.mode == ImportMode::Full;
        // Asked to try a finished import again: do what was impossible then, e.g. before models
        // were enabled. Imports of a song that was there already have no finished `Package`.
        if import && self.stage(Stage::Package).state == StageState::Done {
            again.extend(
                self.job.stages.iter().filter(|s| s.state == StageState::Skipped).map(|s| s.stage),
            )
        }
        if !again.is_empty() {
            // In an import every stage was wanted, so a skipped one may have lacked its input.
            if import && again.contains(&Stage::Separate) {
                again.extend([Stage::Transcribe, Stage::Melody])
            }
            again = with_dependents(&again);
        }
        for s in &mut self.job.stages {
            if again.contains(&s.stage) && (import || s.state != StageState::Skipped) {
                *s = StageStatus {
                    state: StageState::Pending,
                    progress: 0.0,
                    done: None,
                    total: None,
                    ..s.clone()
                }
            }
        }
        self.follow_name();
        self.job.state = JobState::Queued;
        self.job.error = None;
        self.job.finished_at = None;
        self.job.eta_ms = None;
        self.job.gpu = None;
    }
    /// Counts a start that finds the job in the middle of its work. False if it must not go on by
    /// itself any more.
    pub fn may_continue(&mut self, now: f64) -> bool {
        let running = self.job.stages.iter().any(|s| s.state == StageState::Running);
        if running && !std::mem::take(&mut self.closed) {
            self.interrupted += 1
        }
        self.closed = false;
        if self.interrupted < MAX_INTERRUPTED {
            return true;
        }
        for s in &mut self.job.stages {
            if s.state == StageState::Running {
                s.state = StageState::Failed
            }
        }
        self.job.state = JobState::Failed;
        self.job.error = Some(ApiError {
            retryable: true,
            ..ApiError::new(
                kara_core::ErrorCode::Internal,
                format!(
                    "the program ended {} times while working on this song, so it is not continued by itself; it can be tried again",
                    self.interrupted
                ),
            )
        });
        self.job.finished_at = Some(now);
        self.job.eta_ms = None;
        false
    }
    /// Forgets the question about models and the answer, so that it is asked again if it still
    /// matters.
    pub fn forget_models(&mut self) {
        self.answered = None;
        (self.models, self.asked, self.lang, self.told, self.job.needs_models) =
            (None, None, None, None, None)
    }
    /// The user wants something that only models can do.
    pub fn do_with_models(&mut self) {
        if self.models == Some(ModelAnswer::LyricsOnly) {
            self.models = None
        }
        self.answered.take_if(|a| a.answer == ModelAnswer::LyricsOnly);
    }
    pub fn fail(&mut self, e: ApiError) {
        self.job.error.get_or_insert(e);
    }
}
/// See `JobRecord::answered`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Answered {
    pub answer: ModelAnswer,
    pub models: Vec<String>,
}
const NOT_LISTED: StageStatus = StageStatus {
    stage: Stage::Package,
    state: StageState::Skipped,
    progress: 0.0,
    done: None,
    total: None,
};
fn of_mode(m: ImportMode) -> &'static [Stage] {
    match m {
        ImportMode::Full => &STAGES,
        ImportMode::Simple => &SIMPLE,
    }
}
fn index(s: Stage) -> usize {
    STAGES.iter().position(|x| *x == s).unwrap_or(0)
}

/// The requested stages plus those that depend on their results.
pub fn with_dependents(stages: &[Stage]) -> Vec<Stage> {
    let mut out = stages.to_vec();
    let has = |o: &[Stage], s| o.contains(&s);
    if has(&out, Stage::Lyrics) || has(&out, Stage::Transcribe) {
        out.push(Stage::Verify)
    }
    if has(&out, Stage::Verify) {
        out.push(Stage::Align)
    }
    out.push(Stage::Package);
    STAGES.into_iter().filter(|s| out.contains(s)).collect()
}

pub struct JobStore {
    dir: PathBuf,
}
impl JobStore {
    pub fn open(dir: PathBuf) -> Result<Self> {
        fs::create_dir_all(&dir)?;
        Ok(Self { dir })
    }
    /// Oldest first. Unreadable files are renamed, not deleted.
    pub fn load(&self) -> Result<Vec<JobRecord>> {
        let mut out: Vec<JobRecord> = vec![];
        for e in fs::read_dir(&self.dir)?.flatten() {
            let p = e.path();
            if p.extension().is_none_or(|x| x != "json") {
                continue;
            }
            match read_json::<JobRecord>(&p) {
                Ok(Some(r))
                    if r.job
                        .stages
                        .iter()
                        .map(|s| s.stage)
                        .eq(of_mode(r.job.mode).iter().copied()) =>
                {
                    out.push(r)
                }
                Ok(None) => {}
                r => {
                    tracing::warn!(file = %p.display(), error = ?r.err(), "setting aside an unreadable job");
                    let _ = fs::rename(&p, p.with_extension("bad"));
                }
            }
        }
        out.sort_by(|a, b| {
            a.job.created_at.total_cmp(&b.job.created_at).then_with(|| a.job.id.cmp(&b.job.id))
        });
        // Questions stay until they are answered.
        let finished: Vec<String> = out
            .iter()
            .filter(|r| r.finished() && r.job.review.is_none())
            .map(|r| r.job.id.clone())
            .collect();
        for id in finished.iter().take(finished.len().saturating_sub(KEEP_FINISHED)) {
            self.remove(id);
            out.retain(|r| r.job.id != *id)
        }
        Ok(out)
    }
    pub fn save(&self, r: &JobRecord) -> Result<()> {
        write_json(&self.dir.join(format!("{}.json", r.job.id)), r)
    }
    pub fn remove(&self, id: &str) {
        let _ = fs::remove_file(self.dir.join(format!("{id}.json")));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dependents() {
        use Stage::*;
        assert_eq!(with_dependents(&[Melody]), [Melody, Package]);
        assert_eq!(with_dependents(&[Transcribe]), [Transcribe, Verify, Align, Package]);
        assert_eq!(
            with_dependents(&[Separate, Lyrics]),
            [Separate, Lyrics, Verify, Align, Package]
        );
    }
    #[test]
    fn rewind_repeats_what_depended_on_a_failure() {
        let states = |r: &JobRecord| {
            r.job
                .stages
                .iter()
                .filter(|s| s.state == StageState::Pending)
                .map(|s| s.stage)
                .collect::<Vec<_>>()
        };
        let request = ImportRequest {
            source: kara_core::ImportSource::Url { url: "https://x".into() },
            title: None,
            artist: None,
            lang: None,
            keep_video: None,
            lyrics: None,
            enqueue_room: None,
            playlist_id: None,
            mode: Default::default(),
            temporary: false,
            for_room: false,
            max_minutes: None,
            duration_ms: None,
            shown_title: None,
            keep: None,
            duet: None,
            again: false,
        };
        let mut r = JobRecord::new(
            JobKind::Import { request, input: MediaInput::Url("https://x".into()) },
            ImportMode::Full,
            &STAGES,
            0.0,
        );
        for s in &mut r.job.stages {
            s.state = StageState::Done
        }
        r.stage_mut(Stage::Transcribe).state = StageState::Skipped;
        r.stage_mut(Stage::Separate).state = StageState::Failed;
        r.rewind();
        use Stage::*;
        assert_eq!(states(&r), [Separate, Transcribe, Verify, Align, Melody, Package]);
        let mut r = JobRecord::new(JobKind::Reprocess, ImportMode::Full, &[Melody, Package], 0.0);
        r.stage_mut(Melody).state = StageState::Failed;
        r.stage_mut(Package).state = StageState::Done;
        r.rewind();
        assert_eq!(states(&r), [Melody, Package]);
    }
    #[test]
    fn unreadable_jobs_are_set_aside_and_old_ones_dropped() {
        let d = tempfile::tempdir().unwrap();
        let s = JobStore::open(d.path().into()).unwrap();
        fs::write(d.path().join("x.json"), "{").unwrap();
        for i in 0..KEEP_FINISHED + 5 {
            let mut r = JobRecord::new(JobKind::Reprocess, ImportMode::Full, &STAGES, i as f64);
            r.job.state = JobState::Done;
            s.save(&r).unwrap()
        }
        let live = JobRecord::new(JobKind::Reprocess, ImportMode::Full, &STAGES, 0.0);
        s.save(&live).unwrap();
        let l = s.load().unwrap();
        assert_eq!(l.len(), KEEP_FINISHED + 1);
        assert!(l.iter().any(|r| r.job.id == live.job.id));
        assert!(d.path().join("x.bad").exists());
    }
}
