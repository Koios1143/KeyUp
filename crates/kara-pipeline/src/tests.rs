use crate::{
    LangBy, Library, LyricsChoice, PipelineError, PipelineEvent, ports::Sheet, testing::*,
};
use kara_core::*;
use kara_ml::{MlError, Quality, Work};
use std::time::Duration;

#[path = "file_tests.rs"]
mod file;
#[path = "fix_tests.rs"]
mod fix;
#[path = "review_tests.rs"]
mod review;

fn state(j: &ImportJob, s: Stage) -> StageState {
    j.stages.iter().find(|x| x.stage == s).unwrap().state
}
fn only_song(r: &Rig) -> Song {
    let l = r.p.library().list();
    assert_eq!(l.len(), 1);
    (*l[0]).clone()
}

#[tokio::test]
async fn full_import() {
    let mut r = Rig::new();
    let j = r.import();
    assert_eq!(j.state, JobState::Queued);
    let j = r.end(&j.id).await;
    assert_eq!((j.state, j.progress, &j.error), (JobState::Done, 1.0, &None));
    assert!(j.stages.iter().all(|s| s.state == StageState::Done), "{:?}", j.stages);

    let s = only_song(&r);
    assert_eq!(
        (s.title.as_str(), s.artist.as_str(), s.added_by.as_deref()),
        ("Song", "Singer", Some("user1"))
    );
    assert_eq!(
        s.readiness,
        Readiness {
            playable: true,
            stems: true,
            lyrics: true,
            timing: true,
            melody: true,
            video: true
        }
    );
    assert_eq!(s.stems["lead"].path, "vocals.flac");
    assert!(s.stems.values().all(|a| a.gain_db == -3.0));
    assert!(
        !s.quality.needs_review
            && s.range.is_some()
            && s.difficulty.is_some()
            && s.bpm == Some(120.0)
    );
    let c = r.p.library().chart(&s.id).unwrap();
    assert_eq!(
        c.lines.iter().map(line_text).collect::<Vec<_>>(),
        ["hello my world", "sing with me now", "hello my world"]
    );
    assert_eq!((c.lines[0].start_ms, c.lines[0].tokens[1].start_ms), (2000, 2700));
    assert!(c.notes.iter().all(|n| n.line.is_some()) && c.beats_ms.len() == 3);
    assert_eq!(c.downbeats_ms, [0]);
    assert_eq!(r.p.library().f0(&s.id).unwrap().cents.len(), 3000);
    assert!(r.p.library().check(&[]).is_empty());

    let ev = r.events();
    let ready: Vec<_> = ev
        .iter()
        .enumerate()
        .filter(|(_, e)| matches!(e, PipelineEvent::SongReady { .. }))
        .collect();
    assert_eq!(ready.len(), 1);
    let PipelineEvent::SongReady { song, enqueue_room, requested_by, .. } = ready[0].1 else {
        unreachable!()
    };
    assert!(
        song.readiness.stems
            && enqueue_room.as_deref() == Some("ROOM")
            && requested_by.as_deref() == Some("user1")
    );
    let mut last = 0.0;
    for e in &ev {
        if let PipelineEvent::JobUpdated(j) = e {
            assert!(j.progress >= last, "progress went back");
            last = j.progress
        }
    }
}

/// Two singers: the model followed one of them, and the second line went to the backing.
#[tokio::test]
async fn lines_taken_for_backing_return_to_the_lead() {
    let r = Rig::new();
    {
        let mut v = r.script.voices.lock().unwrap();
        v.insert("vocals.flac".into(), vec![(2000, 5000), (8000, 11000), (14000, 17000)]);
        v.insert("lead.flac".into(), vec![(2000, 5000), (14000, 17000)]);
    }
    let j = r.import();
    r.end(&j.id).await;
    let s = only_song(&r);
    let moved = r.script.moved.lock().unwrap().clone();
    assert!(
        moved.len() == 1
            && (7800..=8000).contains(&moved[0].0)
            && (10800..=11300).contains(&moved[0].1),
        "{moved:?}"
    );
    for k in ["lead", "backing"] {
        assert_eq!(
            std::fs::read_to_string(r.p.library().dir(&s.id).unwrap().join(&s.stems[k].path))
                .unwrap(),
            "restored"
        );
        assert_eq!((s.stems[k].bytes, s.stems[k].gain_db), (8.0, -3.0));
    }
    assert!(s.readiness.melody && r.p.library().check(&[]).is_empty());
}

#[tokio::test]
async fn playable_after_fetch_and_cancel_keeps_it() {
    let r = Rig::new();
    r.script.on("separate", Act::Block);
    let j = r.import();
    r.called("separate", 1).await;
    let s = only_song(&r);
    assert!(s.readiness.playable && !s.readiness.stems);
    r.p.cancel(&j.id).unwrap();
    let j = r.end(&j.id).await;
    assert_eq!((j.state, &j.error), (JobState::Cancelled, &None));
    assert_eq!(only_song(&r).id, s.id);
    // Continue where it stopped.
    r.p.retry(&j.id).unwrap();
    let j = r.end(&j.id).await;
    assert_eq!(j.state, JobState::Done);
    assert_eq!((r.script.count("fetch"), r.script.count("separate")), (1, 2));
    assert!(only_song(&r).readiness.melody);
}

#[tokio::test]
async fn cancel_during_download_leaves_nothing() {
    let r = Rig::new();
    r.script.on("fetch", Act::Block);
    let j = r.import();
    r.called("fetch", 1).await;
    r.p.cancel(&j.id).unwrap();
    let j = r.end(&j.id).await;
    assert_eq!((j.state, &j.song_id), (JobState::Cancelled, &None));
    r.until("folder is removed", |p| std::fs::read_dir(p.library().root()).unwrap().count() == 0)
        .await;
    r.p.cancel(&j.id).unwrap();
    assert!(r.p.list().is_empty(), "a finished job is removed from the list");
}

#[tokio::test]
async fn failed_download_can_be_retried() {
    let r = Rig::new();
    r.script
        .on("fetch", Act::Fail(|| PipelineError::new(ErrorCode::SourceNeedsLogin, "members only")));
    let j = r.end(&r.import().id).await;
    assert_eq!(
        (j.state, j.error.clone().unwrap().code, state(&j, Stage::Fetch)),
        (JobState::Failed, ErrorCode::SourceNeedsLogin, StageState::Failed)
    );
    assert!(r.p.library().list().is_empty());
    r.p.retry(&j.id).unwrap();
    assert_eq!(r.end(&j.id).await.state, JobState::Done);
}

#[tokio::test]
async fn continues_after_a_restart() {
    let mut r = Rig::new();
    r.script.on("transcribe", Act::Block);
    let j = r.import();
    r.called("transcribe", 1).await;
    r.restart().await;
    let j = r.end(&j.id).await;
    assert_eq!(
        (
            j.state,
            r.script.count("fetch"),
            r.script.count("separate"),
            r.script.count("transcribe")
        ),
        (JobState::Done, 1, 1, 2)
    );
    assert!(
        !r.events().iter().any(|e| matches!(e, PipelineEvent::SongReady { .. })),
        "the room must not get the song twice"
    );
    r.restart().await;
    assert_eq!(r.p.get(&j.id).unwrap().state, JobState::Done);

    // Interrupted while downloading: same job, same folder, no leftovers.
    r.script.on("fetch", Act::Block);
    let k = r.p.submit(request("https://example.com/def"), None).unwrap();
    r.called("fetch", 2).await;
    r.restart().await;
    assert_eq!(r.end(&k.id).await.state, JobState::Done);
    assert_eq!(std::fs::read_dir(r.p.library().root()).unwrap().count(), 2);
}

#[tokio::test]
async fn a_song_that_ends_the_program_does_so_only_twice() {
    let mut r = Rig::new();
    for _ in 0..5 {
        r.script.on("transcribe", Act::Block)
    }
    let j = r.import();
    r.called("transcribe", 1).await;
    r.crash().await;
    r.called("transcribe", 2).await;
    // Closing the program is no crash.
    r.restart().await;
    r.called("transcribe", 3).await;
    r.crash().await;
    let k = r.p.get(&j.id).unwrap();
    let e = k.error.unwrap();
    assert!(
        k.state == JobState::Failed
            && e.retryable
            && e.message.contains("2 times")
            && k.finished_at.is_some(),
        "{e:?}"
    );
    // It stays that way, and nothing runs.
    r.crash().await;
    assert_eq!(
        (r.p.get(&j.id).unwrap().state, r.script.count("transcribe")),
        (JobState::Failed, 3)
    );
    // Tried again by hand it starts afresh, from where it was.
    r.p.retry(&j.id).unwrap();
    r.called("transcribe", 4).await;
    r.crash().await;
    r.called("transcribe", 5).await;
    r.script.release();
    assert_eq!(
        (r.end(&j.id).await.state, r.script.count("fetch"), r.script.count("separate")),
        (JobState::Done, 1, 1)
    );
}

#[test]
fn every_decoder_has_the_same_limits() {
    use kara_media::decode as m;
    use kara_ml::native::ffmpeg as n;
    assert_eq!((m::FORMATS, m::MAX_LENGTH_MS), (n::FORMATS, n::MAX_SECONDS * 1000));
    let py = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../workers/ml/kara_worker/audio.py"
    ))
    .unwrap();
    assert!(
        py.contains(&format!("FORMATS = \"{}\"", m::FORMATS))
            && py.contains("MAX_SECONDS = 30 * 60")
    );
}

#[tokio::test]
async fn the_title_model_is_ready_when_the_download_ends() {
    let r = Rig::new();
    r.script.on("fetch", Act::Block);
    r.script.on("separate", Act::Block);
    let soon = || std::sync::Arc::strong_count(&r.engine.expected) - 1;
    let j = r.import();
    r.called("fetch", 1).await;
    assert_eq!((soon(), r.script.count("title")), (1, 0));
    r.script.release();
    r.until("lyrics", |p| state(&p.get(&j.id).unwrap(), Stage::Lyrics) == StageState::Done).await;
    assert_eq!(soon(), 0, "not kept for the rest of the import");
    r.p.cancel(&j.id).unwrap();
    // Nothing to read if the user gave the name, and nothing is kept for a download that fails.
    let mut named = request("https://example.com/2");
    named.title = Some("Song".into());
    r.end(&r.p.submit(named, None).unwrap().id).await;
    assert_eq!(r.script.count("expect"), 1);
    r.script.on("fetch", Act::Fail(|| PipelineError::invalid("x")));
    r.end(&r.p.submit(request("https://example.com/3"), None).unwrap().id).await;
    assert_eq!((soon(), r.script.count("expect")), (0, 2));
}

/// The question that a job waits with.
async fn question(r: &Rig, id: &str) -> ModelRequest {
    r.until("question", |p| {
        let j = p.get(id).unwrap();
        j.needs_models.is_some() && j.state == JobState::WaitingForModels
    })
    .await;
    r.p.get(id).unwrap().needs_models.unwrap()
}
fn ids(q: &ModelRequest) -> Vec<&str> {
    q.items.iter().map(|i| i.id.as_str()).collect()
}

#[tokio::test]
async fn nothing_is_downloaded_without_permission() {
    let mut r = Rig::new();
    *r.engine.missing.lock().unwrap() =
        vec![(Work::Melody, false), (Work::Separate, false), (Work::Transcribe(Lang::Ja), true)];
    let j = r.import();
    r.until("lyrics count", |p| {
        p.get(&j.id).unwrap().needs_models.is_some_and(|q| q.can_skip && q.items.len() == 2)
    })
    .await;
    // Everything that this song will want, once. The lyrics say that it is not Japanese.
    let q = question(&r, &j.id).await;
    assert_eq!((ids(&q), q.lang, q.can_use_installed), (vec!["Separate", "Melody"], None, false));
    // Others are not held up, and the question is still there after a restart.
    r.engine.missing.lock().unwrap().clear();
    r.until("solved elsewhere", |p| p.get(&j.id).unwrap().needs_models.is_none()).await;
    assert_eq!(r.end(&j.id).await.state, JobState::Done);
    r.engine.missing.lock().unwrap().push((Work::Separate, false));
    let a = r.p.submit(request("https://example.com/a"), None).unwrap().id;
    question(&r, &a).await;
    let mut simple = request("https://example.com/b");
    simple.mode = ImportMode::Simple;
    let b = r.p.submit(simple, None).unwrap().id;
    assert_eq!(r.end(&b).await.state, JobState::Done);
    r.restart().await;
    question(&r, &a).await;
    assert_eq!((r.script.count("install"), r.script.count("separate")), (0, 1));
    // Not possible here, and not accepted.
    assert!(
        r.p.answer_models(&a, ModelAnswer::UseInstalled, false).is_err()
            && r.p.answer_models(&b, ModelAnswer::Download, false).is_err()
    );
    // The first try fails: the reason is shown, and nothing is lost.
    r.script.on("install", Act::Ml(|| kara_ml::MlError::DiskFull("full".into())));
    r.p.answer_models(&a, ModelAnswer::Download, false).unwrap();
    r.until("reason", |p| {
        p.get(&a)
            .unwrap()
            .needs_models
            .is_some_and(|q| q.error.is_some_and(|e| e.code == ErrorCode::DiskFull))
    })
    .await;
    r.script.on("install", Act::Download);
    r.p.answer_models(&a, ModelAnswer::Download, false).unwrap();
    r.until("download", |p| p.get(&a).unwrap().state == JobState::DownloadingModel).await;
    r.script.release();
    let j = r.end(&a).await;
    assert_eq!(
        (j.state, j.needs_models, r.engine.permits.lock().unwrap().clone()),
        (JobState::Done, None, vec!["Separate".to_string(); 2])
    );
    assert!(r.engine.instead.lock().unwrap().is_empty());
}

#[tokio::test]
async fn permission_from_the_settings_page_counts_for_these_models_only() {
    let r = Rig::new();
    *r.engine.missing.lock().unwrap() = vec![(Work::Separate, false)];
    r.engine.permits.lock().unwrap().push("Separate".into());
    let j = r.import();
    assert_eq!(r.end(&j.id).await.state, JobState::Done);
    assert_eq!(r.script.count("install"), 1);
    *r.engine.missing.lock().unwrap() = vec![(Work::Separate, false), (Work::Melody, false)];
    let j = r.p.submit(request("https://example.com/2"), None).unwrap().id;
    assert_eq!(ids(&question(&r, &j).await), ["Separate", "Melody"]);
    assert_eq!(r.script.count("install"), 1);
    // Cancelling works while it waits.
    r.p.cancel(&j).unwrap();
    let j = r.end(&j).await;
    assert!(j.state == JobState::Cancelled && j.needs_models.is_none());
}

#[tokio::test]
async fn installed_models_or_no_recognition() {
    let r = Rig::new();
    let missing = || {
        *r.engine.missing.lock().unwrap() = vec![
            (Work::Separate, true),
            (Work::Transcribe(Lang::En), true),
            (Work::Align(Lang::En), true),
        ]
    };
    missing();
    let (a, b) = (r.import().id, r.p.submit(request("https://example.com/2"), None).unwrap().id);
    for j in [&a, &b] {
        assert!(question(&r, j).await.can_use_installed)
    }
    r.p.answer_models(&a, ModelAnswer::UseInstalled, true).unwrap();
    for j in [&a, &b] {
        assert_eq!(r.end(j).await.state, JobState::Done)
    }
    assert_eq!(r.engine.instead.lock().unwrap().iter().filter(|t| **t == "transcribe").count(), 2);
    // Only for these songs.
    let c = r.p.submit(request("https://example.com/3"), None).unwrap().id;
    r.until("lyrics", |p| p.get(&c).unwrap().needs_models.is_some_and(|q| q.can_skip)).await;
    r.p.answer_models(&c, ModelAnswer::LyricsOnly, false).unwrap();
    let j = r.end(&c).await;
    assert_eq!(
        (
            j.state,
            state(&j, Stage::Transcribe),
            state(&j, Stage::Separate),
            r.script.count("transcribe")
        ),
        (JobState::Done, StageState::Skipped, StageState::Done, 2)
    );
    let s = r.p.library().require(&j.song_id.unwrap()).unwrap();
    assert!(s.readiness.lyrics && s.readiness.timing && s.quality.origin == LyricOrigin::Lrclib);
}

#[tokio::test]
async fn a_language_that_nobody_chose_is_asked_about() {
    let r = Rig::new();
    r.lyrics.sheets.lock().unwrap().clear();
    *r.engine.lid.lock().unwrap() = (Lang::Nan, 0.95);
    *r.engine.missing.lock().unwrap() = vec![
        (Work::Separate, true),
        (Work::Transcribe(Lang::Ja), true),
        (Work::Transcribe(Lang::Nan), true),
    ];
    let j = r.import().id;
    let q = question(&r, &j).await;
    assert_eq!(
        (ids(&q), q.lang, q.can_skip),
        (vec!["Separate", "Transcribe(Ja)"], None, false),
        "it may be any of the chosen languages"
    );
    r.p.answer_models(&j, ModelAnswer::UseInstalled, false).unwrap();
    // That was before the language was known.
    r.until("language", |p| p.get(&j).unwrap().needs_models.is_some_and(|q| q.lang.is_some()))
        .await;
    let q = question(&r, &j).await;
    assert_eq!(
        (ids(&q), q.lang, r.script.count("transcribe")),
        (vec!["Transcribe(Nan)"], Some(Lang::Nan), 0)
    );
    r.p.answer_models(&j, ModelAnswer::UseInstalled, false).unwrap();
    assert_eq!(r.end(&j).await.state, JobState::Done);
    // Heard once; the answer does not repeat that.
    assert_eq!(
        (r.script.count("lid"), r.engine.langs.lock().unwrap().clone()),
        (1, vec![Lang::Nan])
    );
}

#[tokio::test]
async fn waiting_for_the_gpu_is_visible() {
    let mut r = Rig::new();
    r.script.on("separate", Act::WaitGpu);
    let j = r.import();
    let id = j.id.clone();
    r.until("waiting", move |p| p.get(&id).unwrap().state == JobState::WaitingForGpu).await;
    tokio::time::sleep(Duration::from_millis(30)).await;
    r.script.release();
    let j = r.end(&j.id).await;
    assert_eq!(j.state, JobState::Done);
    let states: Vec<JobState> = r
        .events()
        .iter()
        .filter_map(|e| match e {
            PipelineEvent::JobUpdated(j) => Some(j.state),
            _ => None,
        })
        .collect();
    let w = states.iter().position(|s| *s == JobState::WaitingForGpu).unwrap();
    assert!(states[w..].contains(&JobState::Running));
}

#[tokio::test]
async fn a_wait_for_the_gpu_shows_the_memory_without_flooding() {
    let mut r = Rig::new();
    // 3.80 and 3.81 GB look the same.
    r.script.on("separate", Act::FullGpu(&[1000, 3900, 3910, 3900, 3910, 3900]));
    let id = r.import().id;
    let i = id.clone();
    r.until("offer", move |p| p.get(&i).unwrap().gpu.is_some_and(|g| g.try_smaller)).await;
    let i = id.clone();
    r.until("lyrics", move |p| state(&p.get(&i).unwrap(), Stage::Lyrics) == StageState::Done).await;
    r.events();
    tokio::time::sleep(Duration::from_millis(60)).await;
    assert!(r.events().is_empty(), "nothing on the screen would change");
    let g = r.p.get(&id).unwrap().gpu.unwrap();
    assert_eq!((g.needed_mb, g.free_mb / 100), (5068, 39));
    r.p.cancel(&id).unwrap();
    let j = r.end(&id).await;
    assert_eq!((j.state, j.gpu), (JobState::Cancelled, None));
}

#[tokio::test]
async fn smaller_models_take_over_a_wait_for_the_gpu() {
    let waits = async |r: &Rig, id: &str| {
        r.until("waiting", |p| p.get(id).unwrap().state == JobState::WaitingForGpu).await
    };
    // They are there.
    let r = Rig::new();
    r.script.on("transcribe", Act::FullGpu(&[1000]));
    let id = r.import().id;
    waits(&r, &id).await;
    r.p.models_changed();
    let j = r.end(&id).await;
    assert_eq!((j.state, j.gpu, j.error), (JobState::Done, None, None));
    assert_eq!(
        (r.script.count("separate"), r.script.count("transcribe")),
        (1, 2),
        "only the step that waited starts again"
    );
    // They have to be downloaded, also for a song that a room asked for: whoever chose them is
    // there to answer.
    for room in [false, true] {
        let r = Rig::new();
        r.script.on("transcribe", Act::FullGpu(&[1000]));
        let id = r
            .p
            .submit(ImportRequest { for_room: room, ..request("https://example.com/abc") }, None)
            .unwrap()
            .id;
        waits(&r, &id).await;
        r.engine.missing.lock().unwrap().push((Work::Transcribe(Lang::En), true));
        r.p.models_changed();
        question(&r, &id).await;
        assert_eq!(r.p.get(&id).unwrap().gpu, None);
        r.p.answer_models(&id, ModelAnswer::Download, false).unwrap();
        assert_eq!(r.end(&id).await.state, JobState::Done);
        assert_eq!((r.script.count("separate"), r.script.count("install")), (1, 1));
    }
    // A step that is really working is left alone.
    let r = Rig::new();
    r.script.on("separate", Act::Block);
    let id = r.import().id;
    r.called("separate", 1).await;
    r.p.models_changed();
    tokio::time::sleep(Duration::from_millis(30)).await;
    r.script.release();
    assert_eq!(r.end(&id).await.state, JobState::Done);
    assert_eq!(r.script.count("separate"), 1);
}

#[tokio::test]
async fn downloading_a_model_is_visible() {
    let mut r = Rig::new();
    r.script.on("separate", Act::Download);
    let id = r.import().id;
    let i = id.clone();
    r.until("downloading", move |p| {
        let j = p.get(&i).unwrap();
        j.state == JobState::DownloadingModel && state(&j, Stage::Lyrics) == StageState::Done
    })
    .await;
    let j = r.p.get(&id).unwrap();
    assert_eq!((j.stages[1].progress, j.eta_ms), (0.5, None));
    let before = j.progress;
    r.script.release();
    assert_eq!(r.end(&id).await.state, JobState::Done);
    let jobs: Vec<ImportJob> = r
        .events()
        .into_iter()
        .filter_map(|e| match e {
            PipelineEvent::JobUpdated(j) => Some(j),
            _ => None,
        })
        .collect();
    let next = &jobs[jobs.iter().rposition(|j| j.state == JobState::DownloadingModel).unwrap() + 1];
    assert_eq!((next.state, next.stages[1].progress), (JobState::Running, 0.0));
    // The download itself must not move the bar of the song.
    assert!((next.progress - before).abs() < 1e-3 && next.eta_ms.is_some());
}

#[tokio::test]
async fn a_failed_stage_leaves_a_usable_song() {
    let r = Rig::new();
    r.script.on("transcribe", Act::Ml(|| MlError::OutOfMemory("full".into())));
    let j = r.end(&r.import().id).await;
    assert_eq!(
        (j.state, state(&j, Stage::Transcribe), state(&j, Stage::Align)),
        (JobState::Done, StageState::Failed, StageState::Done)
    );
    assert!(j.error.is_some());
    let s = only_song(&r);
    assert!(s.readiness.timing && s.quality.needs_review, "unverified lyrics need a look");
    r.p.retry(&j.id).unwrap();
    let j = r.end(&j.id).await;
    assert_eq!((j.state, &j.error), (JobState::Done, &None));
    assert_eq!((r.script.count("separate"), r.script.count("align")), (1, 2));
    assert!(!only_song(&r).quality.needs_review);
}

#[tokio::test]
async fn a_panicking_stage_ends_the_job() {
    let r = Rig::new();
    r.script.on("melody", Act::Panic);
    let j = r.end(&r.import().id).await;
    assert_eq!((j.state, j.error.unwrap().code), (JobState::Failed, ErrorCode::Internal));
    assert!(only_song(&r).readiness.stems);
    r.p.retry(&j.id).unwrap();
    assert_eq!(r.end(&j.id).await.state, JobState::Done);
}

#[tokio::test]
async fn full_disk() {
    let r = Rig::new();
    r.script.on("separate", Act::Ml(|| MlError::DiskFull("full".into())));
    let j = r.end(&r.import().id).await;
    assert_eq!((j.state, j.error.unwrap().code), (JobState::Failed, ErrorCode::DiskFull));
    assert!(only_song(&r).readiness.playable);
    assert_eq!(r.script.count("transcribe"), 0, "no later stage may start");

    let r = Rig::new();
    r.script
        .on("fetch", Act::Fail(|| std::io::Error::from(std::io::ErrorKind::StorageFull).into()));
    let j = r.end(&r.import().id).await;
    assert_eq!(j.error.unwrap().code, ErrorCode::DiskFull);
    r.until("folder is removed", |p| std::fs::read_dir(p.library().root()).unwrap().count() == 0)
        .await;
}

#[tokio::test]
async fn storage_limit() {
    let r = Rig::new();
    r.p.configure(ImportSettings { storage_limit_gb: Some(0.0), ..r.settings.clone() });
    assert_eq!(r.end(&r.import().id).await.error.unwrap().code, ErrorCode::DiskFull);
}

#[tokio::test]
async fn wrong_lyrics_are_replaced_by_what_was_heard() {
    let r = Rig::new();
    *r.lyrics.sheets.lock().unwrap() = vec![sheet(
        LyricOrigin::Netease,
        "bad",
        "2000|completely different words\n9000|from another song",
    )];
    r.end(&r.import().id).await;
    let s = only_song(&r);
    assert_eq!((s.quality.origin, s.quality.needs_review), (LyricOrigin::Model, true));
    assert_eq!(line_text(&r.p.library().chart(&s.id).unwrap().lines[1]), "sing with me now");
    assert_eq!(r.p.library().candidates(&s.id).unwrap()[0].match_score, Some(0.0));
}

#[tokio::test]
async fn a_weak_recogniser_does_not_overrule_the_source() {
    let r = Rig::new();
    r.engine.caps.lock().unwrap().transcribe = Quality::Basic;
    *r.engine.heard.lock().unwrap() = "2000|hello mumble mumble\n8000|sin wit he no".into();
    r.end(&r.import().id).await;
    let s = only_song(&r);
    assert_eq!((s.quality.origin, s.quality.needs_review), (LyricOrigin::Lrclib, true));
}

#[tokio::test]
async fn no_lyrics_and_no_models() {
    let r = Rig::new();
    r.lyrics.sheets.lock().unwrap().clear();
    *r.engine.caps.lock().unwrap() = Default::default();
    let j = r.end(&r.import().id).await;
    assert_eq!(
        (
            j.state,
            state(&j, Stage::Separate),
            state(&j, Stage::Transcribe),
            state(&j, Stage::Melody)
        ),
        (JobState::Done, StageState::Skipped, StageState::Skipped, StageState::Skipped)
    );
    assert_eq!(j.error, None);
    let s = only_song(&r);
    assert!(
        s.readiness.playable && !s.readiness.stems && !s.readiness.lyrics && s.quality.needs_review
    );
    // Models were enabled later.
    *r.engine.caps.lock().unwrap() = kara_ml::Capabilities {
        separate: Quality::High,
        transcribe: Quality::High,
        align: Quality::High,
        melody: Quality::High,
        ..Default::default()
    };
    r.p.retry(&j.id).unwrap();
    r.end(&j.id).await;
    let s = only_song(&r);
    assert!(s.readiness.stems && s.readiness.melody && s.quality.origin == LyricOrigin::Model);
    assert_eq!(r.script.count("fetch"), 1);
}

#[tokio::test]
async fn lyrics_without_an_aligner_follow_the_voice() {
    let r = Rig::new();
    *r.engine.caps.lock().unwrap() =
        kara_ml::Capabilities { separate: Quality::High, ..Default::default() };
    *r.lyrics.sheets.lock().unwrap() = vec![sheet(
        LyricOrigin::Lrclib,
        "plain",
        "hello my world\nsing with me now\nhello my world",
    )];
    r.end(&r.import().id).await;
    let s = only_song(&r);
    assert!(s.readiness.timing);
    let starts: Vec<u32> =
        r.p.library().chart(&s.id).unwrap().lines.iter().map(|l| l.start_ms).collect();
    for (a, b) in starts.iter().zip([2000u32, 8000, 14000]) {
        assert!(a.abs_diff(b) < 300, "{starts:?}")
    }
}

#[tokio::test]
async fn same_link_twice() {
    let mut r = Rig::new();
    r.script.on("fetch", Act::Block);
    let a = r.import();
    assert_eq!(r.import().id, a.id, "a running import is reused");
    r.called("fetch", 1).await;
    r.script.release();
    let a = r.end(&a.id).await;
    r.events();
    let b = r.end(&r.import().id).await;
    assert_ne!(a.id, b.id);
    assert_eq!((b.state, &b.song_id), (JobState::Done, &a.song_id));
    assert_eq!(r.script.count("fetch"), 1);
    assert_eq!(
        r.events().iter().filter(|e| matches!(e, PipelineEvent::SongReady { .. })).count(),
        1
    );
}

#[tokio::test]
async fn invalid_requests() {
    let r = Rig::new();
    for (s, code) in [
        (ImportSource::Url { url: "file:///etc/passwd".into() }, ErrorCode::InvalidInput),
        (ImportSource::File { path: "Z:/nothing.mp3".into() }, ErrorCode::NotFound),
        (ImportSource::Upload { upload_id: "../song".into() }, ErrorCode::NotFound),
    ] {
        assert_eq!(
            r.p.submit(ImportRequest { source: s, ..request("") }, None).unwrap_err().code,
            code
        );
    }
    assert_eq!(
        r.p.reprocess("nope", &[Stage::Melody], None).unwrap_err().code,
        ErrorCode::NotFound
    );
}

#[tokio::test]
async fn reprocess_and_other_lyrics() {
    let r = Rig::new();
    r.lyrics.sheets.lock().unwrap().push(sheet(
        LyricOrigin::Netease,
        "other",
        "2000|other words here",
    ));
    r.end(&r.import().id).await;
    let id = only_song(&r).id;

    let j = r.end(&r.p.reprocess(&id, &[Stage::Melody], None).unwrap().id).await;
    assert_eq!(
        (j.state, state(&j, Stage::Fetch), r.script.count("melody"), r.script.count("transcribe")),
        (JobState::Done, StageState::Skipped, 2, 1)
    );

    let choice =
        LyricsChoice::Candidate { origin: LyricOrigin::Netease, external_id: "other".into() };
    r.end(&r.p.apply_lyrics(&id, choice, None).unwrap().id).await;
    let c = r.p.library().chart(&id).unwrap();
    assert_eq!((c.lines.len(), line_text(&c.lines[0]).as_str()), (1, "other words here"));
    assert!(!c.notes.is_empty());
    assert_eq!(only_song(&r).quality.origin, LyricOrigin::Netease);

    // The choice survives a new recognition.
    r.end(&r.p.reprocess(&id, &[Stage::Transcribe], None).unwrap().id).await;
    assert_eq!(only_song(&r).quality.origin, LyricOrigin::Netease);

    r.end(
        &r.p.apply_lyrics(&id, LyricsChoice::Text { text: "my own text".into() }, None).unwrap().id,
    )
    .await;
    assert_eq!(line_text(&r.p.library().chart(&id).unwrap().lines[0]), "my own text");
    assert_eq!(r.script.count("separate"), 1);
    assert!(r.p.apply_lyrics(&id, LyricsChoice::Text { text: " \n".into() }, None).is_err());

    // A new search leaves the choice behind and times what it finds, without separating again.
    let j = r.end(&r.p.reprocess(&id, &[Stage::Lyrics], None).unwrap().id).await;
    assert_eq!(done(&j), [Stage::Lyrics, Stage::Verify, Stage::Align, Stage::Package]);
    let first = r.p.library().chart(&id).unwrap();
    assert!(line_text(&first.lines[0]) != "my own text" && !first.notes.is_empty());
    assert!(only_song(&r).quality.origin != LyricOrigin::User);
    assert_eq!(r.script.count("separate"), 1);
}

#[tokio::test]
async fn one_job_per_song() {
    let r = Rig::new();
    r.end(&r.import().id).await;
    let id = only_song(&r).id;
    r.script.on("melody", Act::Block);
    r.p.reprocess(&id, &[Stage::Melody], None).unwrap();
    r.called("melody", 2).await;
    assert_eq!(r.p.reprocess(&id, &[Stage::Separate], None).unwrap_err().code, ErrorCode::Conflict);
    r.p.delete_song(&id).await.unwrap();
    assert!(r.p.library().list().is_empty());
    assert_eq!(std::fs::read_dir(r.p.library().root()).unwrap().count(), 0);
}

#[tokio::test]
async fn conflicts_offset_and_edits() {
    let mut r = Rig::new();
    *r.lyrics.sheets.lock().unwrap() = vec![sheet(
        LyricOrigin::Lrclib,
        "a",
        "2000|hello my girl\n8000|sing with me now\n14000|hello my world",
    )];
    *r.engine.heard.lock().unwrap() =
        "2000|hello my world\n8000|sing with me now\n14000|hello my world".into();
    r.end(&r.import().id).await;
    let s = only_song(&r);
    assert_eq!((s.quality.conflicts, s.quality.needs_review), (1, true));
    let c = r.p.library().conflicts(&s.id).unwrap();
    // Based on an older chart: nothing is written.
    let (_, seen) = r.p.library().chart_revision(&s.id).unwrap();
    assert_eq!(
        r.p.resolve_conflict_if(&s.id, &c[0].id, true, Some("old")).unwrap_err().code,
        ErrorCode::Conflict
    );
    assert_eq!(
        (r.p.library().chart_revision(&s.id).unwrap().1, r.p.library().conflicts(&s.id).unwrap()),
        (seen.clone(), c.clone())
    );
    let (left, rev) = r.p.resolve_conflict_if(&s.id, &c[0].id, true, Some(&seen)).unwrap();
    assert_eq!(r.p.library().chart_revision(&s.id).unwrap().1, rev);
    assert!(left[0].resolved && left[0].use_heard);
    let chart = r.p.library().chart(&s.id).unwrap();
    assert_eq!(line_text(&chart.lines[0]), "hello my world");
    assert!(chart.notes.iter().any(|n| n.line == Some(0)));
    assert_eq!((only_song(&r).quality.conflicts, only_song(&r).quality.needs_review), (0, false));
    // Changing one's mind restores the source text.
    r.p.resolve_conflict(&s.id, &c[0].id, false).unwrap();
    assert_eq!(line_text(&r.p.library().chart(&s.id).unwrap().lines[0]), "hello my girl");

    let sections = (only_song(&r).sections, only_song(&r).preview_ms);
    r.events();
    assert_eq!(r.p.set_offset(&s.id, -120).unwrap().offset_ms, -120);
    assert!(matches!(r.events()[..], [PipelineEvent::SongUpdated(_)]));
    // The offset is never applied to stored times and survives new processing.
    let before = r.p.library().chart(&s.id).unwrap();
    assert_eq!((before.lines[0].start_ms, before.notes[0].start_ms), (2000, 2000));
    r.end(&r.p.reprocess(&s.id, &[Stage::Transcribe, Stage::Melody], None).unwrap().id).await;
    let mut chart = r.p.library().chart(&s.id).unwrap();
    assert_eq!(
        (chart.offset_ms, chart.lines[0].start_ms, chart.notes[0].start_ms, &chart.beats_ms),
        (-120, 2000, 2000, &before.beats_ms)
    );
    assert_eq!(
        (only_song(&r).sections, only_song(&r).preview_ms),
        sections,
        "sections follow the audio, not the offset"
    );
    chart.lines[2].part = Part::B;
    r.p.save_chart(chart.clone()).unwrap();
    assert_eq!(only_song(&r).parts, 2);
    chart.lines[0].end_ms = 0;
    assert_eq!(r.p.save_chart(chart).unwrap_err().code, ErrorCode::InvalidInput);
}

#[tokio::test]
async fn readings_follow_the_recording_but_not_against_a_person() {
    let r = Rig::new();
    *r.lyrics.reading.lock().unwrap() = Some("heard");
    let rubies = |r: &Rig| -> Vec<Option<String>> {
        r.p.library()
            .chart(&only_song(r).id)
            .unwrap()
            .lines
            .iter()
            .map(|l| l.tokens[0].ruby.clone())
            .collect()
    };
    let heard = Some("heard".to_string());
    r.end(&r.import().id).await;
    assert_eq!(rubies(&r), [heard.clone(), heard.clone(), heard.clone()]);
    // Once with the old readings, once with the new ones.
    assert_eq!((r.script.count("align"), r.script.count("readings")), (2, 1));

    let mut c = r.p.library().chart(&only_song(&r).id).unwrap();
    c.lines[1].tokens[0].ruby = Some("mine".into());
    c.lines[2].tokens[1].ruby = Some("mine too".into());
    r.p.save_chart(c.clone()).unwrap();
    *r.lyrics.reading.lock().unwrap() = Some("again");
    r.end(&r.p.reprocess(&c.song_id, &[Stage::Align], None).unwrap().id).await;
    assert_eq!(rubies(&r), [Some("again".into()), Some("mine".into()), Some("again".into())]);
    assert_eq!(
        r.p.library().chart(&c.song_id).unwrap().lines[2].tokens[1].ruby.as_deref(),
        Some("mine too")
    );

    // Without an answer everything stays.
    *r.lyrics.reading.lock().unwrap() = Some("third");
    r.script.on("readings", Act::Ml(|| MlError::Unsupported("no".into())));
    let j = r.end(&r.p.reprocess(&c.song_id, &[Stage::Align], None).unwrap().id).await;
    assert_eq!((j.state, rubies(&r)[0].as_deref()), (JobState::Done, Some("again")));
}

#[tokio::test]
async fn a_duet_has_two_parts_with_their_own_notes() {
    let r = Rig::new();
    {
        let mut v = r.script.voices.lock().unwrap();
        v.insert("female.flac".into(), vec![(2000, 5000), (14000, 17000)]);
        v.insert("male.flac".into(), vec![(8000, 11000), (14000, 17000)]);
    }
    r.end(&r.import().id).await;
    let (a, b, all) = (Part::A, Part::B, Part::All);
    let read = || {
        let s = only_song(&r);
        let c = r.p.library().chart(&s.id).unwrap();
        (s, c)
    };
    let parts = |c: &Chart| c.lines.iter().map(|l| l.part).collect::<Vec<_>>();
    let (s, c) = read();
    assert_eq!((parts(&c), s.parts), (vec![a, b, all], 2));
    for (k, gain) in [("male", -3.0), ("female", -3.0)] {
        assert_eq!(s.stems[k].gain_db, gain);
        assert!(r.p.library().dir(&s.id).unwrap().join(&s.stems[k].path).is_file())
    }
    let sung = |c: &Chart, line, part| {
        c.notes
            .iter()
            .filter(|n| n.line == Some(line) && n.part == part)
            .map(|n| n.midi)
            .fold(0.0, f32::max)
    };
    assert_eq!(
        [(0, a), (0, b), (1, a), (1, b), (2, a), (2, b), (2, all)].map(|(l, p)| sung(&c, l, p)),
        [72.0, 0.0, 0.0, 48.0, 72.0, 48.0, 0.0]
    );
    // Looked for once, the lines again when the singers were known, one melody more for each.
    assert_eq!(
        ["voices", "align", "align voices", "melody"].map(|t| r.script.count(t)),
        [1, 2, 1, 3]
    );

    // The words again: the singers are the same, so once is enough.
    r.end(&r.p.reprocess(&s.id, &[Stage::Align], None).unwrap().id).await;
    assert_eq!(
        (read().1.notes, ["voices", "align", "align voices"].map(|t| r.script.count(t))),
        (c.notes.clone(), [1, 3, 2])
    );
    // A person knows better.
    let mut mine = c.clone();
    mine.lines[2].part = b;
    r.p.save_chart(mine).unwrap();
    r.end(&r.p.reprocess(&s.id, &[Stage::Align, Stage::Melody], None).unwrap().id).await;
    let (_, c) = read();
    assert_eq!((parts(&c), sung(&c, 2, a), sung(&c, 2, b)), (vec![a, b, b], 0.0, 48.0));

    // Without the man in it, the next separation has one singer.
    r.script.voices.lock().unwrap().remove("male.flac");
    r.end(&r.p.reprocess(&s.id, &[Stage::Separate], None).unwrap().id).await;
    let s = only_song(&r);
    assert!(
        !s.stems.contains_key("male")
            && !r.p.library().dir(&s.id).unwrap().join("male.flac").exists()
    );
}

/// Two lines at once, one for everybody after them.
const ROUND: &str = "2000|hello world\n2500|another line\n14000|the last one";

#[tokio::test]
async fn two_singers_without_names() {
    let r = Rig::new();
    let import = async || {
        let mut q = request("https://example.com/abc");
        q.lyrics = Some(ROUND.into());
        r.end(&r.p.submit(q, None).unwrap().id).await;
        only_song(&r)
    };
    let s = import().await;
    assert_eq!((s.duet_model.as_deref(), s.parts), (Some("duo"), 1), "the usual one first");
    {
        let mut v = r.script.voices.lock().unwrap();
        v.insert("voice-1.flac".into(), vec![(2000, 5000), (14_000, 17_000)]);
        v.insert("voice-2.flac".into(), vec![(2500, 5500), (14_000, 17_000)]);
    }
    let again = async |stages: &[Stage]| {
        r.end(&r.p.reprocess(&s.id, stages, None).unwrap().id).await;
        let s = only_song(&r);
        let c = r.p.library().chart(&s.id).unwrap();
        (s, c)
    };
    let both = [Stage::Align, Stage::Melody];
    let (a, b, all) = (Part::A, Part::B, Part::All);
    let parts = |c: &Chart| c.lines.iter().map(|l| l.part).collect::<Vec<_>>();
    let sung = |c: &Chart, line| {
        let mut v: Vec<_> = c
            .notes
            .iter()
            .filter(|n| n.line == Some(line))
            .map(|n| (n.part, n.midi as u32))
            .collect();
        v.sort();
        v.dedup();
        v
    };
    let (s, c) = again(&both).await;
    assert_eq!((parts(&c), s.parts, s.duet_model.clone()), (vec![a, b, all], 2, None));
    assert_eq!(
        [0, 1, 2].map(|i| sung(&c, i)),
        [vec![(a, 65)], vec![(b, 69)], vec![(a, 65), (b, 69)]]
    );
    assert_eq!(s.stems.len(), 4, "nobody could choose one of them");
    let dir = r.p.library().dir(&s.id).unwrap().join("work");
    assert!(dir.join("voice-1.flac").is_file() && dir.join("voice-2.flac").is_file());
    // Heard once, and the same again.
    assert_eq!((again(&both).await.1.notes, r.script.count("pair")), (c.notes.clone(), 1));
    // Whoever says that there is one singer is right.
    r.p.library().update(&s.id, |s| s.duet = Some(false)).unwrap();
    let (s, c) = again(&both).await;
    assert_eq!(
        (parts(&c), s.parts, s.duet_model.clone(), dir.join("voice-1.flac").exists()),
        (vec![a; 3], 1, None, false)
    );
    // Nobody heard: not asked again.
    r.p.library().update(&s.id, |s| s.duet = None).unwrap();
    r.script.voices.lock().unwrap().insert("voice-1.flac".into(), vec![]);
    again(&both).await;
    assert_eq!(
        (again(&both).await.0.duet_model.as_deref(), r.script.count("pair")),
        (Some("duo"), 2)
    );
}
#[tokio::test]
async fn nobody_looks_for_two_voices_without_a_reason() {
    let r = Rig::new();
    r.script.voices.lock().unwrap().insert("voice-1.flac".into(), vec![(2000, 5000)]);
    r.end(&r.import().id).await;
    assert_eq!((r.script.count("pair"), only_song(&r).parts), (0, 1));
}

#[tokio::test]
async fn a_missing_duet_model_is_only_an_offer() {
    let r = Rig::new();
    r.end(&r.import().id).await;
    let s = only_song(&r);
    assert_eq!((s.duet_model.clone(), s.parts), (None, 1), "nothing points to two singers");
    let again = async |duet| {
        r.p.library().update(&s.id, |s| s.duet = duet).unwrap();
        let j =
            r.end(&r.p.reprocess(&s.id, &[Stage::Align, Stage::Melody], None).unwrap().id).await;
        assert_eq!(j.state, JobState::Done);
        only_song(&r)
    };
    assert_eq!(again(Some(true)).await.duet_model.as_deref(), Some("duo"));
    // Installed.
    {
        let mut v = r.script.voices.lock().unwrap();
        v.insert("female.flac".into(), vec![(2000, 5000)]);
        v.insert("male.flac".into(), vec![(8000, 11000), (14000, 17000)]);
    }
    let two = again(Some(true)).await;
    assert_eq!((two.duet_model, two.parts, two.stems.contains_key("male")), (None, 2, true));
    let one = again(Some(false)).await;
    let c = r.p.library().chart(&s.id).unwrap();
    assert!(
        one.parts == 1
            && !one.stems.contains_key("male")
            && c.lines.iter().all(|l| l.part == Part::A)
            && c.notes.iter().all(|n| n.part == Part::A)
    );
    assert_eq!(again(None).await.parts, 2);
}

#[tokio::test]
async fn dropping_the_original() {
    let r = Rig::new();
    r.p.configure(ImportSettings { keep_original_audio: false, ..r.settings.clone() });
    r.end(&r.import().id).await;
    let s = only_song(&r);
    assert!(
        !s.stems.contains_key("original")
            && !r.p.library().dir(&s.id).unwrap().join("original.flac").exists()
    );
    // The rest can still be redone.
    let j =
        r.end(&r.p.reprocess(&s.id, &[Stage::Transcribe, Stage::Melody], None).unwrap().id).await;
    assert_eq!((j.state, &j.error), (JobState::Done, &None));
    let j = r.end(&r.p.reprocess(&s.id, &[Stage::Separate], None).unwrap().id).await;
    assert_eq!(j.error.unwrap().code, ErrorCode::InvalidInput);
    assert!(only_song(&r).readiness.stems, "the old stems stay");
}

#[tokio::test]
async fn a_song_is_finished_before_the_next_one_starts() {
    let r = Rig::new();
    r.script.on("separate", Act::Block);
    let a = r.import();
    r.called("separate", 1).await;
    let b = r.p.submit(request("https://example.com/def"), None).unwrap();
    r.called("search", 2).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(r.script.count("separate"), 1, "one model at a time");
    r.script.release();
    r.called("melody", 1).await;
    assert_eq!(r.script.count("separate"), 1, "the second song waits for its turn");
    r.end(&a.id).await;
    r.end(&b.id).await;
    assert_eq!(r.script.count("separate"), 2);
}

/// A long list for the library must not keep a party waiting.
#[tokio::test]
async fn songs_for_the_room_go_first() {
    let mut r = Rig::new();
    r.script.on("separate", Act::Block);
    let a = r.import().id;
    r.called("separate", 1).await;
    let b = r.p.submit(request("https://example.com/def"), None).unwrap().id;
    let c =
        r.p.submit(ImportRequest { for_room: true, ..request("https://example.com/ghi") }, None)
            .unwrap()
            .id;
    r.called("search", 3).await;
    // Long enough for both to stand in line.
    tokio::time::sleep(Duration::from_millis(100)).await;
    r.events();
    r.script.release();
    for id in [&a, &b, &c] {
        r.end(id).await;
    }
    let mut order = vec![];
    for e in r.events() {
        let PipelineEvent::JobUpdated(j) = e else { continue };
        for s in [Stage::Separate, Stage::Melody] {
            let x = (j.id.clone(), s);
            if state(&j, s) == StageState::Done && !order.contains(&x) {
                order.push(x)
            }
        }
    }
    let step = |id: &String, s| (id.clone(), s);
    // The first song goes on once the party has what it asked for, and the list waits for both.
    assert_eq!(
        order,
        [
            step(&a, Stage::Separate),
            step(&c, Stage::Separate),
            step(&c, Stage::Melody),
            step(&a, Stage::Melody),
            step(&b, Stage::Separate),
            step(&b, Stage::Melody)
        ]
    );
}

#[test]
fn unfinished_folders_are_cleared_but_foreign_ones_stay() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        let mut r = Rig::new();
        let root = r.p.library().root().to_path_buf();
        let (left, foreign) = (root.join(crate::new_id()), root.join("my-music"));
        for d in [&left, &foreign] {
            std::fs::create_dir_all(d).unwrap();
            std::fs::write(d.join("original.flac.part"), "x").unwrap()
        }
        let mixed = root.join(crate::new_id());
        std::fs::create_dir_all(&mixed).unwrap();
        std::fs::write(mixed.join("notes.txt"), "mine").unwrap();
        r.restart().await;
        assert!(!left.exists() && foreign.exists() && mixed.exists());
        assert!(Library::open(&root).unwrap().list().is_empty());
    });
}

// ---- a list of songs prepared in advance ----

fn offline() -> PipelineError {
    PipelineError::new(ErrorCode::Offline, "no network")
}
fn gone() -> PipelineError {
    PipelineError::new(ErrorCode::SourceGeoBlocked, "not here")
}

#[tokio::test]
async fn one_bad_song_does_not_hold_up_the_others() {
    let mut r = Rig::new();
    r.script.on("fetch", Act::Fail(gone));
    r.script.on("separate", Act::Panic);
    let ids: Vec<String> = (0..6)
        .map(|i| r.p.submit(request(&format!("https://example.com/{i}")), None).unwrap().id)
        .collect();
    let mut states = vec![];
    for id in &ids {
        states.push(r.end(id).await.state)
    }
    assert_eq!(states.iter().filter(|s| **s == JobState::Failed).count(), 2, "{states:?}");
    assert_eq!(states.iter().filter(|s| **s == JobState::Done).count(), 4);
    assert!(r.events().iter().any(|e| matches!(e, PipelineEvent::SongReady { .. })));
}

#[tokio::test]
async fn songs_are_prepared_in_the_order_they_were_added() {
    let mut r = Rig::new();
    // Everything waits behind the first song.
    r.script.on("separate", Act::Block);
    let ids: Vec<String> = (0..8)
        .map(|i| r.p.submit(request(&format!("https://example.com/{i}")), None).unwrap().id)
        .collect();
    r.called("separate", 1).await;
    r.called("fetch", 8).await;
    let ids2 = ids.clone();
    r.until("all downloaded", move |p| {
        ids2.iter().all(|i| state(&p.get(i).unwrap(), Stage::Fetch) == StageState::Done)
    })
    .await;
    // Long enough for every job to stand in line.
    tokio::time::sleep(Duration::from_millis(100)).await;
    r.events();
    r.script.release();
    for id in &ids {
        r.end(id).await;
    }
    let mut order = vec![];
    for e in r.events() {
        if let PipelineEvent::JobUpdated(j) = e
            && state(&j, Stage::Separate) == StageState::Done
            && !order.contains(&j.id)
        {
            order.push(j.id)
        }
    }
    // The first one may have been any of the two that were downloaded at the same time.
    assert_eq!(order[2..], ids[2..]);
}

#[tokio::test]
async fn network_errors_are_tried_again() {
    let mut r = Rig::new();
    for _ in 0..3 {
        r.script.on("fetch", Act::Fail(offline))
    }
    r.script.on("search", Act::Fail(offline));
    r.script.on("separate", Act::Ml(|| MlError::Offline("model".into())));
    let id = r.import().id;
    let j = r.end(&id).await;
    assert_eq!((j.state, j.error), (JobState::Done, None));
    assert_eq!(
        (r.script.count("fetch"), r.script.count("search"), r.script.count("separate")),
        (4, 2, 2)
    );
    // The reason is visible while it waits.
    assert!(r.events().iter().any(|e| matches!(e, PipelineEvent::JobUpdated(j) if j.state == JobState::Queued && j.error.as_ref().is_some_and(|e| e.code == ErrorCode::Offline))));

    // Not forever, and not for errors that will not go away.
    for _ in 0..3 {
        r.script.on("fetch", Act::Fail(|| PipelineError::new(ErrorCode::SourceUnavailable, "404")))
    }
    let id = r.p.submit(request("https://example.com/removed"), None).unwrap().id;
    let j = r.end(&id).await;
    assert_eq!(
        (j.state, j.error.unwrap().code, r.script.count("fetch")),
        (JobState::Failed, ErrorCode::SourceUnavailable, 7)
    );
}

#[tokio::test]
async fn waiting_for_the_network_frees_the_queue_and_can_be_cut_short() {
    let r = Rig::new();
    // With the test's time scale, the sixth failure in a row means a wait of 36 s.
    for _ in 0..12 {
        r.script.on("fetch", Act::Fail(offline))
    }
    let bad: Vec<String> = (0..2)
        .map(|i| r.p.submit(request(&format!("https://example.com/bad{i}")), None).unwrap().id)
        .collect();
    r.called("fetch", 12).await;
    let b = bad.clone();
    r.until("both wait", move |p| b.iter().all(|i| p.get(i).unwrap().state == JobState::Queued))
        .await;
    let good = r.p.submit(request("https://example.com/good"), None).unwrap().id;
    assert_eq!(r.end(&good).await.state, JobState::Done);
    assert!(r.p.get(&bad[0]).unwrap().finished_at.is_none());
    let t = std::time::Instant::now();
    // On a busy computer the wait can be over by now; then it is running already.
    if let Err(e) = r.p.retry(&bad[0]) {
        assert_eq!(e.code, ErrorCode::Conflict)
    }
    // The same link again has the same effect as "try now".
    r.p.submit(request("https://example.com/bad1"), None).unwrap();
    for i in &bad {
        assert_eq!(r.end(i).await.state, JobState::Done)
    }
    assert!(t.elapsed() < Duration::from_secs(20));
}

#[tokio::test]
async fn a_stage_that_hangs_is_given_up() {
    let r = Rig::new();
    r.p.patience_ms.store(1500, std::sync::atomic::Ordering::Relaxed);
    r.script.on("separate", Act::Block);
    let a = r.import().id;
    let b = r.p.submit(request("https://example.com/next"), None).unwrap().id;
    assert_eq!(r.end(&b).await.state, JobState::Done);
    let j = r.end(&a).await;
    let failed = [&j, &r.p.get(&b).unwrap()]
        .into_iter()
        .filter(|j| state(j, Stage::Separate) == StageState::Failed)
        .count();
    assert_eq!(failed, 1);
}

fn ready_for(r: &mut Rig) -> Vec<String> {
    r.events()
        .into_iter()
        .find_map(|e| match e {
            PipelineEvent::SongReady { playlists, .. } => Some(playlists),
            _ => None,
        })
        .unwrap()
}

#[tokio::test]
async fn playlists_stay_with_the_job() {
    let mut r = Rig::new();
    r.script.on("fetch", Act::Block);
    let ask = |l: &str| ImportRequest {
        playlist_id: Some(l.into()),
        ..request("https://example.com/abc")
    };
    let id = r.p.submit(ask("p1"), None).unwrap().id;
    assert_eq!(r.p.submit(ask("p2"), None).unwrap().id, id);
    r.called("fetch", 1).await;
    r.restart().await;
    assert_eq!(r.p.playlists(&id).unwrap(), ["p1", "p2"]);
    r.end(&id).await;
    assert_eq!(ready_for(&mut r), ["p1", "p2"]);
    // In the library already.
    let id = r.p.submit(ask("p3"), None).unwrap().id;
    r.end(&id).await;
    assert_eq!(ready_for(&mut r), ["p3"]);
}

// ---- without models ----

const SIMPLE: [Stage; 3] = [Stage::Fetch, Stage::Lyrics, Stage::Package];
fn no_models(r: &Rig) -> bool {
    ["separate", "transcribe", "align", "melody", "models"].iter().all(|m| r.script.count(m) == 0)
}
fn simple(url: &str) -> ImportRequest {
    ImportRequest { mode: ImportMode::Simple, ..request(url) }
}
fn listed(j: &ImportJob) -> Vec<Stage> {
    j.stages.iter().map(|s| s.stage).collect()
}
fn done(j: &ImportJob) -> Vec<Stage> {
    j.stages.iter().filter(|s| s.state == StageState::Done).map(|s| s.stage).collect()
}

#[tokio::test]
async fn simple_songs_never_touch_a_model() {
    let mut r = Rig::new();
    let j = r.p.submit(simple("https://example.com/abc"), None).unwrap();
    assert_eq!((j.mode, j.temporary, listed(&j)), (ImportMode::Simple, false, SIMPLE.to_vec()));
    let j = r.end(&j.id).await;
    assert_eq!((j.state, j.progress, done(&j)), (JobState::Done, 1.0, SIMPLE.to_vec()));
    let s = only_song(&r);
    assert!(
        s.mode == ImportMode::Simple
            && !s.temporary
            && s.readiness.playable
            && s.readiness.video
            && s.readiness.lyrics
            && s.readiness.timing
            && !s.readiness.stems
            && !s.readiness.melody
    );
    let c = r.p.library().chart(&s.id).unwrap();
    assert_eq!(c.lines.iter().map(|l| l.start_ms).collect::<Vec<_>>(), [2000, 8000, 14000]);
    assert!(c.notes.is_empty() && s.quality.origin == LyricOrigin::Lrclib);
    // Playable before the lyrics are there.
    let ev = r.events();
    let ready = ev.iter().position(|e| matches!(e, PipelineEvent::SongReady { .. })).unwrap();
    assert!(ev[..ready].iter().all(|e| !matches!(e, PipelineEvent::JobUpdated(j) if state(j, Stage::Lyrics) != StageState::Pending)));
    // Trying again does not bring in the models, and neither does another search or a restart.
    r.restart().await;
    r.p.retry(&j.id).unwrap();
    r.end(&j.id).await;
    let j = r.p.reprocess(&s.id, &[Stage::Lyrics], None).unwrap();
    assert_eq!(done(&r.end(&j.id).await), [Stage::Lyrics, Stage::Package]);
    assert!(no_models(&r) && only_song(&r).mode == ImportMode::Simple);
}

#[tokio::test]
async fn simple_songs_do_not_wait_for_the_others() {
    let r = Rig::new();
    r.script.on("separate", Act::WaitGpu);
    let first = r.import().id;
    r.called("separate", 1).await;
    // Both ordinary download slots are taken as well.
    for _ in 0..2 {
        r.script.on("fetch", Act::Block)
    }
    for i in 0..4 {
        r.p.submit(request(&format!("https://example.com/{i}")), None).unwrap();
    }
    r.called("fetch", 3).await;
    let id = r.p.submit(simple("https://example.com/now"), None).unwrap().id;
    assert_eq!(r.end(&id).await.state, JobState::Done);
    assert_eq!(r.p.get(&first).unwrap().state, JobState::WaitingForGpu);
}

#[tokio::test]
async fn simple_songs_use_only_lyrics_that_fit() {
    let word = |s: Sheet| Sheet { has_word_sync: true, ..s };
    let len = |d: Option<u32>, s: Sheet| Sheet { duration_ms: d, ..s };
    let of = |id: &str, t: &str| sheet(LyricOrigin::Lrclib, id, t);
    let (synced, plain) = ("2000|synced words", "plain words");
    let cases = [
        // What there is, the first word that is shown, and whether it has times.
        (
            vec![len(Some(40_000), of("a", "2000|other version")), of("b", synced)],
            Some("synced "),
            true,
        ),
        (vec![of("a", synced), word(of("b", "2000|exact words"))], Some("exact "), true),
        (
            vec![len(Some(DURATION + 1800), word(of("a", "2000|nearly fits"))), of("b", synced)],
            Some("synced "),
            true,
        ),
        (vec![len(None, of("a", "2000|unknown length"))], Some("unknown "), false),
        (
            vec![len(Some(40_000), of("a", "2000|other version")), of("b", plain)],
            Some("other "),
            false,
        ),
        (vec![of("b", plain)], Some("plain "), false),
        (vec![], None, false),
    ];
    for (i, (sheets, first, timed)) in cases.into_iter().enumerate() {
        let r = Rig::new();
        *r.lyrics.sheets.lock().unwrap() = sheets;
        let id = r.p.submit(simple("https://example.com/abc"), None).unwrap().id;
        assert_eq!(r.end(&id).await.state, JobState::Done, "{i}");
        let s = only_song(&r);
        let c = r.p.library().chart(&s.id).unwrap();
        assert_eq!(
            (
                c.lines.first().map(|l| l.tokens[0].text.as_str()),
                s.readiness.timing,
                s.readiness.lyrics
            ),
            (first, timed, first.is_some()),
            "{i}"
        );
        assert!(timed || c.lines.iter().all(|l| l.end_ms == 0));
    }
    // A person may take one that does not fit.
    let r = Rig::new();
    *r.lyrics.sheets.lock().unwrap() =
        vec![of("b", synced), len(Some(40_000), of("a", "3000|other version"))];
    let id = r.p.submit(simple("https://example.com/abc"), None).unwrap().id;
    r.end(&id).await;
    let s = only_song(&r).id;
    r.p.set_offset(&s, 250).unwrap();
    let j =
        r.p.apply_lyrics(
            &s,
            LyricsChoice::Candidate { origin: LyricOrigin::Lrclib, external_id: "a".into() },
            None,
        )
        .unwrap();
    assert_eq!(done(&r.end(&j.id).await), [Stage::Lyrics, Stage::Package]);
    let c = r.p.library().chart(&s).unwrap();
    assert!(
        c.lines[0].start_ms == 3000
            && c.offset_ms == 250
            && only_song(&r).readiness.timing
            && no_models(&r)
    );
}

#[tokio::test]
async fn a_simple_song_becomes_a_full_one() {
    let is_full = |r: &Rig| {
        let s = only_song(r);
        s.mode == ImportMode::Full
            && s.readiness.stems
            && s.readiness.timing
            && s.readiness.melody
            && s.range.is_some()
    };
    // On request, by adding the same link again, and by repeating the job. Nothing is downloaded
    // twice.
    for way in 0..3 {
        let r = Rig::new();
        let id = r.p.submit(simple("https://example.com/abc"), None).unwrap().id;
        r.end(&id).await;
        let j = match way {
            0 => r.p.reprocess(&only_song(&r).id, &[Stage::Separate], None).unwrap(),
            1 => r.import(),
            _ => r.p.retry_as(&id, Some(ImportMode::Full)).unwrap(),
        };
        assert_eq!((j.mode, j.stages.len()), (ImportMode::Full, 8));
        let j = r.end(&j.id).await;
        assert_eq!((j.state, j.error), (JobState::Done, None), "{way}");
        assert!(is_full(&r) && r.script.count("fetch") == 1, "{way}");
    }
    // While it is still being made, at any moment.
    for wait in ["fetch", "search"] {
        let mut r = Rig::new();
        r.script.on(wait, Act::Block);
        let id = r
            .p
            .submit(ImportRequest { temporary: true, ..simple("https://example.com/abc") }, None)
            .unwrap()
            .id;
        r.called(wait, 1).await;
        let j = r.import();
        assert_eq!(
            (j.id.as_str(), j.mode, j.temporary, j.stages.len()),
            (id.as_str(), ImportMode::Full, false, 8)
        );
        r.script.release();
        assert_eq!(r.end(&id).await.state, JobState::Done);
        assert!(is_full(&r) && r.script.count("fetch") == 1, "{wait}");
        assert_eq!(
            r.events().iter().filter(|e| matches!(e, PipelineEvent::SongReady { .. })).count(),
            1
        );
    }
    // If nothing comes of it, it stays simple.
    let r = Rig::new();
    let id = r.p.submit(simple("https://example.com/abc"), None).unwrap().id;
    r.end(&id).await;
    *r.engine.caps.lock().unwrap() = kara_ml::Capabilities::default();
    let j = r.p.reprocess(&only_song(&r).id, &[Stage::Separate], None).unwrap();
    r.end(&j.id).await;
    let s = only_song(&r);
    assert!(s.mode == ImportMode::Simple && s.readiness.playable && s.readiness.lyrics);
}

#[tokio::test]
async fn a_full_job_can_be_repeated_as_a_simple_one() {
    // The download failed.
    let r = Rig::new();
    r.script.on("fetch", Act::Fail(gone));
    let id = r.import().id;
    assert_eq!(r.end(&id).await.state, JobState::Failed);
    let j = r.p.retry_as(&id, Some(ImportMode::Simple)).unwrap();
    assert_eq!((j.mode, listed(&j), j.error), (ImportMode::Simple, SIMPLE.to_vec(), None));
    assert_eq!(r.end(&id).await.state, JobState::Done);
    assert!(no_models(&r) && only_song(&r).mode == ImportMode::Simple);
    // The recogniser heard nonsense.
    let r = Rig::new();
    *r.engine.heard.lock().unwrap() = "2000|bla bla bla bla".into();
    let id = r.import().id;
    r.end(&id).await;
    assert_eq!(only_song(&r).quality.origin, LyricOrigin::Model);
    let n = r.script.count("transcribe");
    r.p.retry_as(&id, Some(ImportMode::Simple)).unwrap();
    assert_eq!(done(&r.end(&id).await), SIMPLE);
    let s = only_song(&r);
    assert_eq!(
        (
            s.mode,
            s.quality.origin,
            s.readiness.timing,
            r.script.count("fetch"),
            r.script.count("transcribe")
        ),
        (ImportMode::Simple, LyricOrigin::Lrclib, true, 1, n)
    );
}

#[tokio::test]
async fn one_off_songs_disappear_again() {
    let mut r = Rig::new();
    let ask = |u: &str| ImportRequest { temporary: true, ..simple(u) };
    let mut songs = vec![];
    for i in 0..5 {
        let j = r.p.submit(ask(&format!("https://example.com/{i}")), None).unwrap();
        assert!(j.temporary);
        songs.push(r.end(&j.id).await.song_id.unwrap())
    }
    let lib = r.p.library().clone();
    assert!(
        lib.list().is_empty()
            && lib.temporary().len() == 5
            && lib.storage().songs == 0
            && lib.get(&songs[0]).unwrap().temporary
    );
    let day = Duration::from_secs(86_400);
    assert!(r.p.remove_temporary(&[], day).await.is_empty(), "too early");
    for s in &songs {
        lib.update(s, |s| s.added_at -= 2.0 * 86_400_000.0).unwrap();
    }
    // One was sung an hour ago, one is in the queue, one is kept, one is wanted permanently.
    lib.update(&songs[0], |s| s.last_played_at = Some(s.added_at + 1.96 * 86_400_000.0)).unwrap();
    r.p.keep_song(&songs[2]).unwrap();
    let j = r.p.submit(simple("https://example.com/3"), None).unwrap();
    assert_eq!(r.end(&j.id).await.song_id.as_ref(), Some(&songs[3]));
    r.events();
    assert_eq!(r.p.remove_temporary(&songs[1..2], day).await, songs[4..]);
    assert!(
        r.events().iter().any(|e| matches!(e, PipelineEvent::SongRemoved(s) if *s == songs[4]))
    );
    assert_eq!((lib.list().len(), lib.temporary().len()), (2, 2));
    assert!(!lib.dir(&songs[4]).unwrap().exists());
    // Requests for one evening do not wait for hours for the network.
    for _ in 0..4 {
        r.script.on("fetch", Act::Fail(offline))
    }
    let j = r.p.submit(ask("https://example.com/off"), None).unwrap();
    assert_eq!(r.end(&j.id).await.state, JobState::Failed);
}

// ---- files without a name ----

fn from_file(r: &Rig, name: &str) -> ImportRequest {
    let p = r.dir.path().join(name);
    std::fs::write(&p, b"x").unwrap();
    ImportRequest {
        source: ImportSource::File { path: p.to_string_lossy().into_owned() },
        ..request("")
    }
}
/// How often the expensive stages ran.
fn heavy(r: &Rig) -> [usize; 4] {
    ["fetch", "separate", "transcribe", "melody"].map(|t| r.script.count(t))
}
fn asked(r: &Rig) -> Vec<String> {
    std::mem::take(&mut *r.lyrics.asked.lock().unwrap())
}

#[tokio::test]
async fn unnamed_file_is_found_by_its_words() {
    let r = Rig::new();
    let found = |id: &str, off: u32| {
        let mut s = sheet(LyricOrigin::Netease, id, LYRICS);
        s.duration_ms = Some(DURATION + off);
        Some(s)
    };
    *r.lyrics.known.lock().unwrap() = vec![
        ("Other Song", "Nobody", Some(sheet(LyricOrigin::Qq, "o", "0|quite different words here"))),
        ("My World", "Cover Band", found("cover", 9000)),
        ("My World (翻譯)", "Real Singer", found("real", 500)),
    ];
    let id = r.p.submit(from_file(&r, "audio.mp3"), None).unwrap().id;
    let j = r.end(&id).await;
    let s = only_song(&r);
    assert_eq!(
        (s.title.as_str(), s.artist.as_str(), s.readiness.timing),
        ("My World", "Real Singer", true)
    );
    assert_eq!(
        (j.title.as_str(), j.artist.as_str(), j.needs_info),
        ("My World", "Real Singer", None)
    );
    // The usual search ran once, and never with the name of the file.
    assert_eq!(asked(&r), ["My World"]);
    assert_eq!(heavy(&r), [1; 4]);
}

#[tokio::test]
async fn unsure_names_are_only_suggested() {
    let mut r = Rig::new();
    // Two singers with recordings of the same length: the title is certain, the singer is not.
    let same = |id| Some(sheet(LyricOrigin::Netease, id, LYRICS));
    *r.lyrics.known.lock().unwrap() =
        vec![("My World", "A", same("a")), ("My World", "B", same("b"))];
    let id = r.p.submit(from_file(&r, "track 01.mp3"), None).unwrap().id;
    let j = r.end(&id).await;
    let s = only_song(&r);
    assert_eq!(
        (s.title.as_str(), s.artist.as_str(), j.needs_info.unwrap().guesses.len()),
        ("My World", "", 2)
    );
    assert!(s.readiness.timing && s.quality.origin != LyricOrigin::Model);

    // Lyrics that do not match, or cannot be compared, are suggestions. The song is finished with
    // what was heard.
    let r2 = Rig::new();
    *r2.lyrics.known.lock().unwrap() = vec![
        ("Wrong", "X", Some(sheet(LyricOrigin::Qq, "x", "0|quite different words here"))),
        ("Maybe", "Y", None),
        ("maybe!", "y", None),
        ("", "Z", None),
    ];
    let id = r2.p.submit(from_file(&r2, "録音 3.mp3"), None).unwrap().id;
    let j = r2.end(&id).await;
    let s = only_song(&r2);
    assert_eq!(
        (j.state, s.title.as_str(), s.quality.origin, s.readiness.timing, s.readiness.melody),
        (JobState::Done, "録音 3", LyricOrigin::Model, true, true)
    );
    let g = j.needs_info.unwrap().guesses;
    assert!(g.len() == 2 && g[0].title == "Maybe" && g[1].confidence < 0.3, "{g:?}");
    assert!(asked(&r2).is_empty(), "nothing to search with");
    r2.p.dismiss_info(&id).unwrap();
    assert!(r2.p.get(&id).unwrap().needs_info.is_none());

    // A lookup that fails costs the song nothing.
    r.script.on("identify", Act::Fail(offline));
    let id = r.p.submit(from_file(&r, "aaa.mp3"), None).unwrap().id;
    let j = r.end(&id).await;
    assert_eq!(
        (j.state, j.error, j.needs_info),
        (JobState::Done, None, Some(InfoRequest::default()))
    );
    r.restart().await;
    assert!(r.p.get(&id).unwrap().needs_info.is_some());
}

#[tokio::test]
async fn naming_a_finished_song_runs_only_the_lyrics_again() {
    let mut r = Rig::new();
    let id = r.p.submit(from_file(&r, "audio.mp3"), None).unwrap().id;
    assert!(r.end(&id).await.needs_info.is_some());
    let song = only_song(&r);
    let stems = song.stems.clone();
    assert_eq!((heavy(&r), song.quality.origin), ([1; 4], LyricOrigin::Model));
    r.p.set_offset(&song.id, 40).unwrap();
    r.events();
    assert_eq!(r.p.set_info(&id, " ", "", None, None).unwrap_err().code, ErrorCode::InvalidInput);
    let j = r.p.set_info(&id, " Song ", "Singer", Some(Lang::En), None).unwrap();
    assert!(j.id != id && j.title == "Song");
    assert!(r.p.get(&id).unwrap().needs_info.is_none(), "answered");
    use Stage::*;
    assert_eq!(done(&r.end(&j.id).await), [Lyrics, Verify, Align, Package]);
    let s = only_song(&r);
    assert_eq!((heavy(&r), asked(&r)), ([1; 4], vec!["Song".to_string()]));
    assert_eq!(
        (
            s.title.as_str(),
            s.artist.as_str(),
            s.quality.origin,
            s.readiness.timing,
            s.readiness.melody
        ),
        ("Song", "Singer", LyricOrigin::Lrclib, true, true)
    );
    assert!(
        s.stems == stems
            && !r.p.library().chart(&s.id).unwrap().notes.is_empty()
            && r.p.library().chart(&s.id).unwrap().offset_ms == 40
    );
    assert!(
        !r.events().iter().any(|e| matches!(e, PipelineEvent::SongReady { .. })),
        "it was ready long ago"
    );

    // From the song page, with lyrics: no search at all. A later correction of the name keeps them.
    let j =
        r.p.set_info(
            &s.id,
            "Song",
            "Someone",
            None,
            Some("2000|own words here\n8000|sing with me now".into()),
        )
        .unwrap();
    r.end(&j.id).await;
    let j = r.p.set_info(&s.id, "Song 2", "Someone", None, None).unwrap();
    r.end(&j.id).await;
    assert!(asked(&r).is_empty());
    let (s, c) = (only_song(&r), r.p.library().chart(&s.id).unwrap());
    assert_eq!(
        (s.title.as_str(), s.quality.origin, line_text(&c.lines[0]).as_str(), heavy(&r)),
        ("Song 2", LyricOrigin::User, "own words here", [1; 4])
    );
    assert_eq!(r.p.set_info("nope", "a", "b", None, None).unwrap_err().code, ErrorCode::NotFound);
}

#[tokio::test]
async fn naming_a_song_while_it_is_being_processed() {
    let mut r = Rig::new();
    r.script.on("melody", Act::Block);
    let id = r.p.submit(from_file(&r, "audio.mp3"), None).unwrap().id;
    r.called("melody", 1).await;
    assert!(r.p.get(&id).unwrap().needs_info.is_some(), "asks before the end");
    let j = r.p.set_info(&id, "Song", "Singer", None, None).unwrap();
    assert!(j.id == id && j.needs_info.is_none() && j.finished_at.is_none());
    // The answer survives a restart.
    r.restart().await;
    r.script.release();
    let j = r.end(&id).await;
    assert_eq!((j.state, j.needs_info, j.title.as_str()), (JobState::Done, None, "Song"));
    let s = only_song(&r);
    assert_eq!(
        (s.title.as_str(), s.quality.origin, asked(&r)),
        ("Song", LyricOrigin::Lrclib, vec!["Song".to_string()])
    );
    assert_eq!(
        (r.script.count("separate"), r.script.count("transcribe"), r.p.list().len()),
        (1, 1, 1)
    );

    // The user answers while the words are being looked up: the answer wins.
    let r = Rig::new();
    *r.lyrics.known.lock().unwrap() =
        vec![("Found", "F", Some(sheet(LyricOrigin::Netease, "f", LYRICS)))];
    r.script.on("identify", Act::Block);
    let id = r.p.submit(from_file(&r, "audio.mp3"), None).unwrap().id;
    r.called("identify", 1).await;
    r.p.set_info(&id, "Song", "Singer", None, None).unwrap();
    r.script.release();
    assert!(r.end(&id).await.needs_info.is_none());
    assert_eq!(
        (only_song(&r).title.as_str(), asked(&r), heavy(&r)),
        ("Song", vec!["Song".to_string()], [1; 4])
    );
}

#[tokio::test]
async fn file_names_that_mean_something_are_searched() {
    let r = Rig::new();
    *r.lyrics.title.lock().unwrap() = Some("Lemon".into());
    let id = r.p.submit(from_file(&r, "Lemon.mp3"), None).unwrap().id;
    assert!(r.end(&id).await.needs_info.is_none());
    assert_eq!((asked(&r), r.script.count("identify")), (vec!["Lemon".to_string()], 0));
    // Nothing found under that name is sung: the name may be wrong.
    let r = Rig::new();
    r.lyrics.sheets.lock().unwrap().clear();
    let id = r.p.submit(from_file(&r, "Practice at home.mp3"), None).unwrap().id;
    let g = r.end(&id).await.needs_info.unwrap().guesses;
    assert_eq!(
        (g.len(), g[0].title.as_str(), g[0].source),
        (1, "Practice at home", GuessSource::FileName)
    );
    // A name from the user is not questioned.
    let id = r
        .p
        .submit(ImportRequest { title: Some("My own".into()), ..from_file(&r, "audio.mp3") }, None)
        .unwrap()
        .id;
    assert!(r.end(&id).await.needs_info.is_none());
    // Without models nobody can listen, but the user can still tell.
    let id =
        r.p.submit(ImportRequest { mode: ImportMode::Simple, ..from_file(&r, "002.mp3") }, None)
            .unwrap()
            .id;
    let j = r.end(&id).await;
    assert_eq!((j.state, j.needs_info), (JobState::Done, Some(InfoRequest::default())));
    r.lyrics.sheets.lock().unwrap().push(sheet(LyricOrigin::Lrclib, "good", LYRICS));
    let j = r.p.set_info(&id, "Song", "Singer", None, None).unwrap();
    assert_eq!(done(&r.end(&j.id).await), [Stage::Lyrics, Stage::Package]);
    let s = r.p.library().get(j.song_id.as_ref().unwrap()).unwrap();
    assert!(s.mode == ImportMode::Simple && s.readiness.timing);
}

#[tokio::test]
async fn another_artist_with_the_same_title_is_not_shown_unchecked() {
    let r = Rig::new();
    *r.lyrics.artist.lock().unwrap() = Some("Somebody Else".into());
    r.lyrics.sheets.lock().unwrap()[0].duration_ms = Some(DURATION + 5000);
    let j = r.p.submit(simple("https://example.com/abc"), None).unwrap();
    assert_eq!(r.end(&j.id).await.state, JobState::Done);
    let s = only_song(&r);
    assert!(
        !s.readiness.lyrics && r.p.library().candidates(&s.id).unwrap().len() == 1,
        "still there to be chosen by hand"
    );
    // Full import without a recogniser: the same. With one, the words decide.
    for (q, found) in [(kara_ml::Quality::None, false), (kara_ml::Quality::High, true)] {
        let r = Rig::new();
        *r.lyrics.artist.lock().unwrap() = Some("Somebody Else".into());
        r.lyrics.sheets.lock().unwrap()[0].duration_ms = Some(DURATION + 5000);
        r.engine.caps.lock().unwrap().transcribe = q;
        let j = r.import();
        r.end(&j.id).await;
        assert_eq!(only_song(&r).readiness.lyrics, found);
    }
}

#[tokio::test]
async fn saving_a_chart_updates_readiness_and_notices_other_editors() {
    let r = Rig::new();
    // Lyrics without any time, as from a simple import of another length.
    r.lyrics.sheets.lock().unwrap()[0].duration_ms = Some(DURATION + 9000);
    let j = r.p.submit(simple("https://example.com/abc"), None).unwrap();
    r.end(&j.id).await;
    let s = only_song(&r);
    assert!(s.readiness.lyrics && !s.readiness.timing);
    let lib = r.p.library().clone();
    let (mut c, rev) = lib.chart_revision(&s.id).unwrap();
    assert_eq!(lib.chart_revision(&s.id).unwrap().1, rev);
    // One line tapped is not enough, all of them are.
    let tap = |c: &mut Chart, n: usize| {
        for (i, l) in c.lines.iter_mut().enumerate().take(n) {
            let a = 1000 + i as u32 * 4000;
            (l.start_ms, l.end_ms) = (a, a + 3000);
            for t in &mut l.tokens {
                (t.start_ms, t.end_ms) = (a, a + 3000)
            }
        }
    };
    tap(&mut c, 1);
    let (song, rev2) = r.p.save_chart_if(c.clone(), Some(&rev)).unwrap();
    assert!(!song.readiness.timing && rev2 != rev);
    let all = c.lines.len();
    tap(&mut c, all);
    // The other editor still has the first version.
    assert_eq!(r.p.save_chart_if(c.clone(), Some(&rev)).unwrap_err().code, ErrorCode::Conflict);
    let (song, rev3) = r.p.save_chart_if(c.clone(), Some(&rev2)).unwrap();
    assert!(song.readiness.timing && !song.readiness.melody);
    c.notes = vec![Note {
        start_ms: 1000,
        end_ms: 1500,
        midi: 60.0,
        part: Part::A,
        line: None,
        token: None,
        confidence: 1.0,
    }];
    assert!(r.p.save_chart(c.clone()).unwrap().readiness.melody);
    r.p.set_offset(&s.id, 30).unwrap();
    assert_ne!(lib.chart_revision(&s.id).unwrap().1, rev3);
    (c.lines, c.notes) = (vec![], vec![]);
    let x = r.p.save_chart(c).unwrap().readiness.clone();
    assert!(!x.lyrics && !x.timing && !x.melody && x.playable);
}

#[tokio::test]
async fn equal_lyrics_are_chosen_by_length_and_word_timing() {
    // Name, difference in length, word timing. The best one is never last.
    for (sheets, best) in [
        (vec![("far", 9000, true), ("same", 100, true), ("near", 3000, true)], "same"),
        (vec![("line", 0, false), ("word", 3000, true), ("other", 9500, false)], "word"),
        (vec![("line", 0, false), ("later", 3000, false)], "line"),
    ] {
        let r = Rig::new();
        *r.lyrics.sheets.lock().unwrap() = sheets
            .iter()
            .map(|(n, d, w)| {
                let mut s = sheet(LyricOrigin::Kugou, n, LYRICS);
                s.duration_ms = Some(DURATION + d);
                s.has_word_sync = *w;
                s
            })
            .collect();
        let j = r.import();
        r.end(&j.id).await;
        let e: serde_json::Value =
            r.p.library().work(&only_song(&r).id, "evidence.json").unwrap().unwrap();
        assert_eq!(e["external_id"], best);
    }
}

fn reads(r: &Rig, title: &str, artist: &str) {
    *r.script.about.lock().unwrap() = "Song, Blue Sky, Other, Singer, Band, Nobody".into();
    *r.engine.read.lock().unwrap() = Some(kara_ml::TitleAnswer {
        title: Some(title.into()),
        artist: Some(artist.to_string()).filter(|a| !a.is_empty()),
        queries: vec!["Other words".into()],
    })
}
fn name(r: &Rig) -> (String, String) {
    let s = only_song(r);
    (s.title.clone(), s.artist.clone())
}
fn pair(t: &str, a: &str) -> (String, String) {
    (t.into(), a.into())
}

#[tokio::test]
async fn lyrics_that_fit_the_recording_confirm_the_name() {
    let go = async |r: &Rig, url: &str| {
        let j = r.p.submit(request(url), None).unwrap();
        r.end(&j.id).await
    };
    // Only the model's reading is searched for, not that of the rules.
    let r = Rig::new();
    reads(&r, "song", "singer");
    let j = go(&r, "https://example.com/no-artist").await;
    assert_eq!((name(&r), j.title.as_str(), j.needs_info), (pair("Song", "Singer"), "Song", None));
    assert_eq!(*r.lyrics.asked.lock().unwrap(), ["song"]);
    let e: serde_json::Value =
        r.p.library().work(&only_song(&r).id, "evidence.json").unwrap().unwrap();
    assert_eq!(e["verdict"], "accept");
    // Read wrongly, but the lyrics have a name that the text contains.
    let r = Rig::new();
    reads(&r, "Blue Sky", "Nobody");
    assert_eq!(
        (go(&r, "https://example.com/abc").await.needs_info, name(&r)),
        (None, pair("Song", "Singer"))
    );
    // Nobody is named in the text.
    let r = Rig::new();
    reads(&r, "Blue Sky", "");
    (*r.lyrics.title.lock().unwrap(), *r.lyrics.artist.lock().unwrap()) =
        (Some("Blue Sky".into()), Some("Real Group".into()));
    assert_eq!(
        (go(&r, "https://example.com/abc").await.needs_info, name(&r)),
        (None, pair("Blue Sky", "Real Group"))
    );
    // Another artist than in the text: perhaps a cover.
    let r = Rig::new();
    reads(&r, "Song", "Nobody");
    *r.lyrics.artist.lock().unwrap() = Some("Real Group".into());
    let g = go(&r, "https://example.com/abc").await.needs_info.unwrap().guesses;
    assert_eq!(
        g.iter().map(|g| (g.title.as_str(), g.artist.as_str())).collect::<Vec<_>>(),
        [("Song", "Real Group"), ("Song", "Nobody")]
    );
}

/// Misreadings that pass the check for invented names, because the words are in the title.
#[tokio::test]
async fn a_misread_artist_is_never_stored() {
    let all = crate::testing::Recorded::all();
    for (text, title, misread, right) in [
        ("01 前前前世 movie ver", "前前前世", "movie", "RADWIMPS"),
        ("ed sheeran perfect lyrics", "perfect", "Sheeran", "Ed Sheeran"),
        ("【MAD】CLANNAD ED だんご大家族 茶太 HD", "だんご大家族", "CLANNAD", "茶太"),
    ] {
        let case = all.iter().find(|c| c.title == text).unwrap();
        // The recording is as long as the song that was meant, and as long as something else that
        // was found.
        let own = case
            .found()
            .iter()
            .find(|c| crate::adapters::same_artist(right, &c.artist) && c.duration_ms.is_some())
            .unwrap()
            .duration_ms
            .unwrap();
        let other = case
            .found()
            .iter()
            .find(|c| {
                !crate::adapters::same_artist(right, &c.artist)
                    && c.duration_ms.is_some_and(|d| d.abs_diff(own) > 3000)
            })
            .unwrap()
            .duration_ms
            .unwrap();
        for (length, mode, listens) in [
            (own, ImportMode::Simple, false),
            (other, ImportMode::Simple, false),
            (own, ImportMode::Full, true),
        ] {
            let mut r = Rig::new();
            *r.script.about.lock().unwrap() = text.into();
            *r.engine.read.lock().unwrap() = Some(kara_ml::TitleAnswer {
                title: Some(title.into()),
                artist: Some(misread.into()),
                queries: vec![],
            });
            let mut found = case.found();
            // Songs in tests are 30 s long.
            for c in &mut found {
                c.duration_ms = c.duration_ms.map(|d| (DURATION + d).saturating_sub(length))
            }
            *r.lyrics.sheets.lock().unwrap() = found
                .iter()
                .map(|c| Sheet {
                    duration_ms: c.duration_ms,
                    ..sheet(
                        c.origin,
                        &c.external_id,
                        if crate::adapters::same_artist(right, &c.artist) {
                            LYRICS
                        } else {
                            "2000|something else"
                        },
                    )
                })
                .collect();
            *r.lyrics.recorded.lock().unwrap() = found;
            if !listens {
                r.engine.caps.lock().unwrap().transcribe = Quality::None
            }
            let j = r
                .p
                .submit(ImportRequest { mode, ..request("https://example.com/no-artist") }, None)
                .unwrap();
            // Not even for a moment.
            let j = r.end(&j.id).await;
            let shown: Vec<String> = r
                .events()
                .into_iter()
                .filter_map(|e| match e {
                    PipelineEvent::SongUpdated(s) => Some(s.artist),
                    PipelineEvent::JobUpdated(j) => Some(j.artist),
                    _ => None,
                })
                .collect();
            let what =
                format!("{text} {length} {mode:?} {listens}: {:?} {:?}", name(&r), j.needs_info);
            assert!(
                shown.iter().chain([&name(&r).1, &j.artist]).all(|a| a.is_empty()
                    || crate::adapters::same_artist(right, a) && !crate::names::same(a, misread)),
                "{what} {shown:?}"
            );
            assert_eq!(
                name(&r).1.is_empty(),
                j.needs_info.as_ref().is_some_and(|i| !i.guesses.is_empty()),
                "{what}"
            );
            // What was heard is known, or at least offered first.
            let best = j.needs_info.as_ref().map_or(name(&r).1, |i| i.guesses[0].artist.clone());
            assert!(!listens || crate::adapters::same_artist(right, &best), "{what}");
        }
    }
}

#[tokio::test]
async fn without_proof_the_user_chooses() {
    let r = Rig::new();
    reads(&r, "Other", "Band");
    *r.engine.heard.lock().unwrap() =
        "2000|nothing like it\n8000|at all really\n14000|entirely different".into();
    let j = r.import();
    let g = r.end(&j.id).await.needs_info.unwrap().guesses;
    assert_eq!((g[0].title.as_str(), g[1].title.as_str(), g.len()), ("Other", "Song", 2));
    // The same without a model that could listen.
    let r = Rig::new();
    reads(&r, "Other", "Band");
    r.engine.caps.lock().unwrap().transcribe = Quality::None;
    let j = r.import();
    assert_eq!(r.end(&j.id).await.needs_info.unwrap().guesses.len(), 2);
    // Nothing listens to a simple song.
    for (title, artist, off, want) in [
        ("song", "Singer", 0, Ok(pair("Song", "Singer"))),
        ("Song", "Band", 0, Err(2)),
        ("Song", "Singer", 5000, Err(1)),
    ] {
        let r = Rig::new();
        reads(&r, title, artist);
        r.lyrics.sheets.lock().unwrap()[0].duration_ms = Some(DURATION + off);
        let j = r.p.submit(simple("https://example.com/no-artist"), None).unwrap();
        let got = match r.end(&j.id).await.needs_info {
            None => Ok(name(&r)),
            Some(i) => Err(i.guesses.len()),
        };
        assert_eq!(got, want, "{title} {artist} {off}");
        assert!(no_models(&r));
    }
}

#[tokio::test]
async fn reading_the_title_never_holds_up_or_fails_an_import() {
    let r = Rig::new();
    reads(&r, "Song", "Singer");
    r.script.on("title", Act::Ml(|| kara_ml::MlError::Timeout("x".into())));
    let j = r.import();
    let j = r.end(&j.id).await;
    assert_eq!((j.state, j.error, name(&r)), (JobState::Done, None, pair("Song", "Singer")));
    assert_eq!(j.notes, [kara_core::JobNote::TitleByRules]);
    // Not installed or switched off is nothing to tell for every song.
    let r = Rig::new();
    reads(&r, "Song", "Singer");
    r.script.on("title", Act::Ml(|| kara_ml::MlError::ModelMissing("x".into())));
    let j = r.import();
    assert_eq!(r.end(&j.id).await.notes, []);
    // Stems are made at the same time, and a name from the user wins over one that comes later.
    let r = Rig::new();
    reads(&r, "Wrong", "Wrong Band");
    r.script.on("title", Act::Block);
    let j = r.import();
    r.until("stems", |p| p.library().list().first().is_some_and(|s| s.readiness.stems)).await;
    r.p.set_info(&j.id, "My Name", "Me", None, None).unwrap();
    r.script.release();
    let j = r.end(&j.id).await;
    assert_eq!((j.needs_info, name(&r)), (None, pair("My Name", "Me")));
    // Nothing to read if the user says it.
    let r = Rig::new();
    reads(&r, "Wrong", "Wrong Band");
    let j =
        r.p.submit(
            ImportRequest { title: Some("Mine".into()), ..request("https://example.com/abc") },
            None,
        )
        .unwrap();
    r.end(&j.id).await;
    assert_eq!((r.script.count("title"), name(&r).0.as_str()), (0, "Mine"));
}

#[tokio::test]
async fn written_signals_decide_the_language_before_any_model() {
    let decided = |r: &Rig| {
        let l = r.p.library().language(&only_song(r).id).unwrap().unwrap();
        (l.lang, l.by, l.certain)
    };
    // Same title, artist and length.
    let r = Rig::new();
    (r.lyrics.sheets.lock().unwrap()[0].lang, *r.engine.lid.lock().unwrap()) =
        (Lang::Ja, (Lang::En, 1.0));
    let j = r.import();
    r.end(&j.id).await;
    assert_eq!(
        (
            decided(&r),
            r.script.count("lid"),
            only_song(&r).lang,
            r.engine.langs.lock().unwrap().clone()
        ),
        ((Lang::Ja, LangBy::Lyrics, true), 0, Lang::Ja, vec![Lang::Ja])
    );
    // Of another recording: the model is asked. A recogniser that takes its place does not beat
    // kana.
    for (quality, want) in [
        (Quality::High, (Lang::Zh, LangBy::Model, false)),
        (Quality::Basic, (Lang::Ja, LangBy::Lyrics, false)),
    ] {
        let r = Rig::new();
        {
            let s = &mut r.lyrics.sheets.lock().unwrap()[0];
            (s.lang, s.duration_ms, s.text) =
                (Lang::Ja, Some(DURATION + 9000), "0|nothing alike".into())
        }
        *r.engine.lid.lock().unwrap() = (Lang::Zh, 1.0);
        r.engine.caps.lock().unwrap().detect_language = quality;
        let j = r.import();
        r.end(&j.id).await;
        assert_eq!((decided(&r), r.script.count("lid")), (want, 1));
    }
    // Nothing is known: the recogniser decides, until the user says otherwise.
    let r = Rig::new();
    r.lyrics.sheets.lock().unwrap().clear();
    r.engine.caps.lock().unwrap().detect_language = Quality::None;
    let j = r.import();
    r.end(&j.id).await;
    assert_eq!(decided(&r), (Lang::En, LangBy::Recognizer, false));
    let id = only_song(&r).id.clone();
    let j = r.p.set_info(&id, "Song", "Singer", Some(Lang::Ko), None).unwrap();
    r.end(&j.id).await;
    assert_eq!((decided(&r), only_song(&r).lang), ((Lang::Ko, LangBy::User, true), Lang::Ko));
    // The same language again: nothing to listen to. It also stays for good.
    let j = r.p.set_info(&id, "Song", "Other", Some(Lang::Ko), None).unwrap();
    r.end(&j.id).await;
    let j = r.p.reprocess(&id, &[Stage::Transcribe], None).unwrap();
    r.end(&j.id).await;
    assert_eq!(
        (decided(&r).0, r.engine.langs.lock().unwrap().clone()),
        (Lang::Ko, vec![Lang::Unknown, Lang::Ko, Lang::Ko])
    );
}

#[tokio::test]
async fn applying_lyrics_keeps_edits_that_its_user_has_not_seen() {
    let r = Rig::new();
    let j = r.import();
    r.end(&j.id).await;
    let id = only_song(&r).id.clone();
    let lib = r.p.library().clone();
    let text = |t: &str| LyricsChoice::Text { text: t.into() };
    let edit = |word: &str| {
        let mut c = lib.chart(&id).unwrap();
        c.lines[0].tokens[0].text = word.into();
        r.p.save_chart(c).unwrap();
    };
    let rev = || lib.chart_revision(&id).unwrap().1;
    // Changed before the request: no job.
    let old = rev();
    edit("Mine ");
    assert_eq!(
        r.p.apply_lyrics_if(&id, text("new words"), None, Some(&old)).unwrap_err().code,
        ErrorCode::Conflict
    );
    assert_eq!(
        (r.p.list().len(), r.p.apply_lyrics_if(&id, text("new words"), None, Some("")).is_err()),
        (1, true)
    );
    // Nothing changes: the writes of the job itself are no conflict.
    let j = r.p.apply_lyrics_if(&id, text("new words"), None, Some(&rev())).unwrap();
    let j = r.end(&j.id).await;
    assert_eq!(
        (j.state, j.error, line_text(&lib.chart(&id).unwrap().lines[0])),
        (JobState::Done, None, "new words".into())
    );
    // Changed while the words are being timed: the edit stays and the job says why it stopped.
    r.script.on("align", Act::Block);
    let n = r.script.count("align");
    let j = r.p.apply_lyrics_if(&id, text("other words"), None, Some(&rev())).unwrap();
    r.called("align", n + 1).await;
    edit("Kept ");
    let mine = rev();
    r.script.release();
    let j = r.end(&j.id).await;
    assert_eq!(
        (j.state, j.error.unwrap().code, rev()),
        (JobState::Failed, ErrorCode::Conflict, mine)
    );
    // Without a revision it replaces whatever is there.
    let j = r.p.apply_lyrics(&id, text("last words"), None).unwrap();
    assert_eq!(
        (r.end(&j.id).await.state, line_text(&lib.chart(&id).unwrap().lines[0])),
        (JobState::Done, "last words".into())
    );
}

#[tokio::test]
async fn an_artist_missing_from_the_title_comes_from_the_lyrics() {
    let r = Rig::new();
    *r.lyrics.title.lock().unwrap() = Some("Blue Sky".into());
    let j = r.p.submit(request("https://example.com/no-artist"), None).unwrap();
    let j = r.end(&j.id).await;
    assert_eq!(
        (only_song(&r).artist.as_str(), j.artist.as_str(), j.needs_info),
        ("Singer", "Singer", None)
    );
    // Two names for the same recording: the user chooses, and the closest length comes first.
    let r = Rig::new();
    *r.lyrics.title.lock().unwrap() = Some("Blue Sky".into());
    let more = |id: &str, off: u32| {
        let mut s = sheet(LyricOrigin::Kugou, id, LYRICS);
        s.duration_ms = Some(DURATION + off);
        s
    };
    r.lyrics.sheets.lock().unwrap().insert(0, more("other", 1500));
    let j = r.p.submit(request("https://example.com/no-artist"), None).unwrap();
    let j = r.end(&j.id).await;
    let g = j.needs_info.unwrap().guesses;
    assert_eq!(
        (only_song(&r).artist.as_str(), g.len(), g[0].artist.as_str(), g[1].artist.as_str()),
        ("", 2, "Singer", "Composer")
    );
}

// ---- what must not get lost ----

fn off() -> PipelineError {
    PipelineError::new(ErrorCode::Offline, "no network")
}

#[tokio::test]
async fn lyrics_that_were_found_but_not_fetched_are_tried_again() {
    for e in
        [off as fn() -> PipelineError, || PipelineError::new(ErrorCode::RateLimited, "slow down")]
    {
        let r = Rig::new();
        r.script.on("fetch_lyrics", Act::Fail(e));
        let j = r.end(&r.import().id).await;
        assert_eq!(
            (j.state, only_song(&r).quality.origin, r.script.count("search")),
            (JobState::Done, LyricOrigin::Lrclib, 2)
        );
    }
    // The network does not come back: the reason is shown, and the list stays for choosing by hand.
    let r = Rig::new();
    for _ in 0..3 {
        r.script.on("fetch_lyrics", Act::Fail(off))
    }
    let j = r.end(&r.import().id).await;
    assert_eq!(
        (state(&j, Stage::Lyrics), j.error.map(|e| e.code)),
        (StageState::Failed, Some(ErrorCode::Offline))
    );
    assert_eq!(r.p.library().candidates(&only_song(&r).id).unwrap().len(), 1);
    // Another source answered: no reason to wait.
    let r = Rig::new();
    r.lyrics.sheets.lock().unwrap().push(sheet(LyricOrigin::Netease, "too", LYRICS));
    r.script.on("fetch_lyrics", Act::Fail(off));
    r.end(&r.import().id).await;
    assert_eq!((r.script.count("search"), only_song(&r).readiness.lyrics), (1, true));
}

#[tokio::test]
async fn sources_that_did_not_answer_are_asked_again_when_nothing_fits() {
    let bad = |origin, id: &str| sheet(origin, id, "2000|completely different words\n9000|again");
    // Another one answers after a while.
    let r = Rig::new();
    *r.lyrics.sheets.lock().unwrap() = vec![bad(LyricOrigin::Netease, "bad")];
    *r.lyrics.failing.lock().unwrap() = vec![(LyricOrigin::Qq, ErrorCode::RateLimited)];
    r.script.on("transcribe", Act::Block);
    let id = r.import().id;
    r.called("transcribe", 1).await;
    r.lyrics.sheets.lock().unwrap().push(sheet(LyricOrigin::Qq, "good", LYRICS));
    r.lyrics.failing.lock().unwrap().clear();
    r.script.release();
    r.end(&id).await;
    let s = only_song(&r);
    assert_eq!((s.quality.origin, r.script.count("search")), (LyricOrigin::Qq, 2));
    assert_eq!(r.p.library().candidates(&s.id).unwrap().len(), 2);

    // More was found than is compared at first.
    let r = Rig::new();
    let mut all: Vec<_> = (0..7).map(|i| bad(LyricOrigin::Netease, &format!("bad {i}"))).collect();
    all.push(sheet(LyricOrigin::Lrclib, "good", LYRICS));
    *r.lyrics.sheets.lock().unwrap() = all;
    r.end(&r.import().id).await;
    assert_eq!((only_song(&r).quality.origin, r.script.count("search")), (LyricOrigin::Lrclib, 1));
}

#[tokio::test]
async fn a_second_request_adds_what_the_first_left_out() {
    let more = || ImportRequest {
        title: Some("My Title".into()),
        artist: Some("My Artist".into()),
        lyrics: Some("2000|my own words".into()),
        ..request("https://example.com/abc")
    };
    for at in ["fetch", "separate"] {
        let r = Rig::new();
        r.script.on(at, Act::Block);
        let id = r.import().id;
        r.called(at, 1).await;
        assert_eq!(r.p.submit(more(), None).unwrap().id, id, "{at}");
        // What the first one said stays.
        r.p.submit(ImportRequest { title: Some("Third".into()), ..more() }, None).unwrap();
        r.script.release();
        r.end(&id).await;
        let s = only_song(&r);
        assert_eq!((s.title.as_str(), s.artist.as_str()), ("My Title", "My Artist"), "{at}");
        assert_eq!(
            line_text(&r.p.library().chart(&s.id).unwrap().lines[0]),
            "my own words",
            "{at}"
        );
    }
}

#[tokio::test]
async fn separating_again_also_does_what_was_impossible_without_stems() {
    let r = Rig::new();
    r.script.on("separate", Act::Ml(|| MlError::Internal("broken".into())));
    r.end(&r.import().id).await;
    let s = only_song(&r);
    assert!(!s.readiness.stems && !s.readiness.melody);
    // Nothing half-finished stays on the disk.
    assert!(!r.p.library().dir(&s.id).unwrap().join("work/stems").exists());
    r.end(&r.p.reprocess(&s.id, &[Stage::Separate], None).unwrap().id).await;
    let s = only_song(&r);
    assert!(s.readiness.stems && s.readiness.melody && s.readiness.timing);
    assert_eq!((r.script.count("transcribe"), r.script.count("melody")), (1, 1));
    // The next time everything is there, so only the stems are made.
    r.end(&r.p.reprocess(&s.id, &[Stage::Separate], None).unwrap().id).await;
    assert_eq!((r.script.count("transcribe"), r.script.count("melody")), (1, 1));
}

#[tokio::test]
async fn edits_made_while_the_words_are_timed_stay() {
    let r = Rig::new();
    r.end(&r.import().id).await;
    let id = only_song(&r).id;
    for task in ["align", "melody"] {
        r.script.on(task, Act::Block);
        let n = r.script.count(task);
        let j = r
            .p
            .reprocess(&id, &[if task == "align" { Stage::Verify } else { Stage::Melody }], None)
            .unwrap();
        r.called(task, n + 1).await;
        let off = if task == "align" { 140 } else { -90 };
        r.p.set_offset(&id, off).unwrap();
        let mut c = r.p.library().chart(&id).unwrap();
        c.lines[1].tokens[0].text = format!("{task} ");
        r.p.save_chart(c).unwrap();
        r.script.release();
        r.end(&j.id).await;
        let c = r.p.library().chart(&id).unwrap();
        assert_eq!((c.offset_ms, c.lines[1].tokens[0].text.trim()), (off, task));
        // The other lines have the new times.
        assert_eq!(c.lines[0].tokens[1].start_ms, 2700, "{task}");
    }
}

#[tokio::test]
async fn lyrics_nobody_could_hear_are_marked() {
    // A recogniser that hears nothing makes something up.
    let r = Rig::new();
    *r.lyrics.sheets.lock().unwrap() = vec![sheet(
        LyricOrigin::Lrclib,
        "good",
        &(0..8)
            .map(|i| format!("{}|every line of this song is long enough", 2000 + i * 3000))
            .collect::<Vec<_>>()
            .join("\n"),
    )];
    *r.engine.heard.lock().unwrap() = "2000|thanks viewers".into();
    r.end(&r.import().id).await;
    assert_eq!(
        (only_song(&r).quality.origin, only_song(&r).quality.needs_review),
        (LyricOrigin::Lrclib, true)
    );
    for (file, heard, review) in [
        ("Song.mp3", "2000|la", true),
        ("Song (Instrumental).mp3", "2000|la", false),
        ("Song.mp3", LYRICS, false),
    ] {
        let r = Rig::new();
        *r.engine.heard.lock().unwrap() = heard.into();
        let id = r.p.submit(from_file(&r, file), None).unwrap().id;
        r.end(&id).await;
        let s = only_song(&r);
        assert_eq!((s.readiness.lyrics, s.quality.needs_review), (true, review), "{file} {heard}");
    }
}

/// Instead of lyrics of another song with the same title, a language taken from those, and a few
/// stray notes.
#[tokio::test]
async fn a_song_without_a_voice_is_left_alone() {
    let r = Rig::new();
    let mut other = sheet(LyricOrigin::Lrclib, "other", LYRICS);
    (other.same_artist, other.duration_ms, other.lang) = (false, Some(DURATION + 60_000), Lang::En);
    *r.lyrics.sheets.lock().unwrap() = vec![other];
    *r.engine.heard.lock().unwrap() = String::new();
    r.end(&r.import().id).await;
    let s = only_song(&r);
    assert_eq!(
        (s.lang, s.readiness.lyrics, s.quality.needs_review, s.quality.origin),
        (Lang::Unknown, false, false, LyricOrigin::None)
    );
}

#[test]
fn a_voice_actor_named_in_the_text_is_the_singer() {
    let q = kara_ml::TitleQuestion {
        title: "Anime ED「Song」".into(),
        uploader: Some("Studio".into()),
        description: Some("歌:くるみ(CV:鈴木愛奈) 編曲：Crew".into()),
        ..Default::default()
    };
    let named = |a| crate::naming::names_artist(Some(&q), a);
    assert!(
        named("鈴木愛奈 / Crew")
            && named("鈴木愛奈")
            && !named("Studio")
            && !named("Someone")
            && !named("")
    );
}

#[tokio::test]
async fn two_links_to_one_video_make_one_song() {
    let mut r = Rig::new();
    for _ in 0..2 {
        r.script.on("fetch", Act::Block)
    }
    let a = r.import().id;
    let b = r.p.submit(request("https://example.org/watch/abc"), None).unwrap().id;
    assert_ne!(a, b);
    r.called("fetch", 2).await;
    r.script.release();
    tokio::time::sleep(Duration::from_millis(20)).await;
    r.script.release();
    for id in [&a, &b] {
        assert_eq!(r.end(id).await.state, JobState::Done)
    }
    let s = only_song(&r);
    assert_eq!(std::fs::read_dir(r.p.library().root()).unwrap().count(), 1);
    assert!([&a, &b].iter().all(|i| r.p.get(i).unwrap().song_id.as_deref() == Some(&s.id)));
    // Both rooms get it.
    assert_eq!(
        r.events().iter().filter(|e| matches!(e, PipelineEvent::SongReady { .. })).count(),
        2
    );
}

#[tokio::test]
async fn a_title_in_kana_is_confirmed_by_listening() {
    for (quality, heard, want, calls) in [
        (Quality::High, (Lang::Ja, 0.9), (Lang::Ja, LangBy::Title, true), 1),
        // A cover in another language under the original title.
        (Quality::High, (Lang::En, 0.95), (Lang::En, LangBy::Model, false), 1),
        (Quality::High, (Lang::En, 0.7), (Lang::Ja, LangBy::Title, false), 1),
        // Nothing reliable is installed.
        (Quality::Basic, (Lang::En, 1.0), (Lang::Ja, LangBy::Title, true), 0),
        (Quality::None, (Lang::En, 1.0), (Lang::Ja, LangBy::Title, true), 0),
    ] {
        let r = Rig::new();
        r.lyrics.sheets.lock().unwrap().clear();
        *r.engine.lid.lock().unwrap() = heard;
        r.engine.caps.lock().unwrap().detect_language = quality;
        let j =
            r.p.submit(
                ImportRequest {
                    title: Some("ロキ".into()), ..request("https://example.com/abc")
                },
                None,
            )
            .unwrap();
        r.end(&j.id).await;
        let l = r.p.library().language(&only_song(&r).id).unwrap().unwrap();
        assert_eq!(
            ((l.lang, l.by, l.certain), r.script.count("lid")),
            (want, calls),
            "{quality:?} {heard:?}"
        );
    }
    // Nobody is asked to download a model for this.
    let r = Rig::new();
    r.lyrics.sheets.lock().unwrap().clear();
    r.engine.missing.lock().unwrap().push((Work::DetectLanguage, false));
    let j =
        r.p.submit(
            ImportRequest { title: Some("ロキ".into()), ..request("https://example.com/abc") },
            None,
        )
        .unwrap();
    assert_eq!((r.end(&j.id).await.state, r.script.count("lid")), (JobState::Done, 0));
}
