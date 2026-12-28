//! "The lyrics are wrong", for songs that are in the library.
use super::*;

use kara_core::{CandidateRef, ConfirmRequest, FixResult, JobNote, LyricSearch};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering::Relaxed},
};

const NEW: &str = "2000|quite another text\n8000|with other words here\n14000|until the very end";
async fn finished() -> (Rig, Song) {
    let r = Rig::new();
    let id = r.import().id;
    assert_eq!(r.end(&id).await.state, JobState::Done);
    let s = only_song(&r);
    assert!(s.confirmed);
    (r, s)
}
fn text(r: &Rig, id: &str) -> String {
    r.p.library().chart(id).unwrap().lines.iter().map(line_text).collect::<Vec<_>>().join("\n")
}
fn pasted(t: &str) -> ConfirmRequest {
    ConfirmRequest { lyrics: Some(t.into()), ..Default::default() }
}
fn named(t: &str, a: &str) -> ConfirmRequest {
    ConfirmRequest { title: Some(t.into()), artist: Some(a.into()), ..Default::default() }
}
fn listen() -> ConfirmRequest {
    ConfirmRequest {
        candidate: Some(CandidateRef { origin: LyricOrigin::Model, external_id: String::new() }),
        ..Default::default()
    }
}
async fn fix(r: &Rig, id: &str, c: ConfirmRequest) -> crate::Result<FixResult> {
    r.p.fix_song(id, c, Some("user2".into())).await
}
fn code<T: std::fmt::Debug>(r: crate::Result<T>) -> ErrorCode {
    r.unwrap_err().code
}
fn drafts(r: &Rig) -> bool {
    r.dir.path().join("library/.drafts").exists()
}
/// Corrects a word by hand, as the editor does.
fn edit(r: &Rig, id: &str) {
    let mut c = r.p.library().chart(id).unwrap();
    c.lines[0].tokens[0].text.insert_str(0, "corrected ");
    r.p.save_chart_if(c, None).unwrap();
}

#[tokio::test]
async fn the_old_lyrics_stay_until_the_new_ones_are_finished_and_can_come_back() {
    let (mut r, s) = finished().await;
    let old = text(&r, &s.id);
    let before = ["separate", "melody"].map(|t| r.script.count(t));
    r.p.report_song(&s.id).unwrap();
    assert!(only_song(&r).quality.needs_review);
    let q = r.p.review_song(&s.id).unwrap();
    assert!(!q.edited && !q.can_undo && q.job_id.is_none());
    let l = q.review.lyrics.unwrap();
    assert_eq!(
        (l.origin, l.lines, l.preview.lines().count(), q.review.title.as_str()),
        (LyricOrigin::Lrclib, 3, 3, "Song")
    );

    r.script.on("align", Act::Block);
    let n = r.script.count("align");
    r.events();
    let f = fix(&r, &s.id, ConfirmRequest { title: Some("Other".into()), ..pasted(NEW) })
        .await
        .unwrap();
    let job = f.job.unwrap().id;
    r.called("align", n + 1).await;
    // The name counts at once, the lyrics do not.
    let now = only_song(&r);
    assert_eq!(
        (now.title.as_str(), f.song.title.as_str(), text(&r, &s.id)),
        ("Other", "Other", old.clone())
    );
    assert!(
        now.readiness == s.readiness
            && now.contour == s.contour
            && r.p.library().check(&[]).is_empty()
    );
    let q = r.p.review_song(&s.id).unwrap();
    assert!(q.job_id.as_deref() == Some(&job) && q.can_undo);
    // Nobody is told about the copy.
    assert!(r.events().iter().all(|e| !matches!(e, PipelineEvent::SongUpdated(x) if x.id != s.id)));
    r.script.release();
    let j = r.end(&job).await;
    assert_eq!(
        (j.state, &j.error, j.song_id.as_deref(), j.requested_by.as_deref()),
        (JobState::Done, &None, Some(s.id.as_str()), Some("user2"))
    );
    let now = only_song(&r);
    assert_eq!(
        text(&r, &s.id),
        NEW.lines().map(|l| l.split_once('|').unwrap().1).collect::<Vec<_>>().join("\n")
    );
    assert!(
        now.quality.origin == LyricOrigin::User
            && !now.quality.needs_review
            && now.readiness.timing
            && now.readiness.melody
            && now.stems == s.stems
    );
    assert_eq!(r.p.library().chart(&s.id).unwrap().song_id, s.id);
    assert_eq!((["separate", "melody"].map(|t| r.script.count(t)), drafts(&r)), (before, false));
    assert_eq!(r.p.review_song(&s.id).unwrap().review.lyrics.unwrap().origin, LyricOrigin::User);

    r.restart().await;
    let u = r.p.undo_fix(&s.id, false).await.unwrap();
    assert!(
        u.job.is_none() && u.song.title == "Song" && u.song.quality.origin == LyricOrigin::Lrclib
    );
    assert_eq!(text(&r, &s.id), old);
    // One step only.
    assert!(!r.p.review_song(&s.id).unwrap().can_undo);
    assert_eq!(code(r.p.undo_fix(&s.id, false).await), ErrorCode::Conflict);
}

#[tokio::test]
async fn a_new_name_alone_changes_no_lyrics() {
    let (r, s) = finished().await;
    r.p.report_song(&s.id).unwrap();
    // "Everything is right" is not a step to undo.
    let f = fix(&r, &s.id, ConfirmRequest::default()).await.unwrap();
    assert!(
        f.job.is_none()
            && !f.song.quality.needs_review
            && !r.p.review_song(&s.id).unwrap().can_undo
    );
    let (n, t) = (r.script.count("search"), text(&r, &s.id));
    let f = fix(&r, &s.id, named("Other", "")).await.unwrap();
    assert!(f.job.is_none() && (f.song.title.as_str(), f.song.artist.as_str()) == ("Other", ""));
    assert_eq!((r.script.count("search"), text(&r, &s.id)), (n, t));
    assert_eq!(r.p.undo_fix(&s.id, false).await.unwrap().song.artist, "Singer");
}

#[tokio::test]
async fn hand_corrections_are_only_lost_when_that_is_wanted() {
    let (r, s) = finished().await;
    edit(&r, &s.id);
    let edited = text(&r, &s.id);
    assert!(r.p.review_song(&s.id).unwrap().edited);
    for c in [pasted(NEW), listen(), ConfirmRequest { lang: Some(Lang::Ja), ..Default::default() }]
    {
        assert_eq!(code(fix(&r, &s.id, c).await), ErrorCode::Conflict)
    }
    assert!(text(&r, &s.id) == edited && r.p.list().len() == 1 && !drafts(&r));
    assert!(fix(&r, &s.id, named("Other", "Singer")).await.unwrap().job.is_none());
    let j = fix(&r, &s.id, ConfirmRequest { discard_edits: true, ..pasted(NEW) })
        .await
        .unwrap()
        .job
        .unwrap();
    assert_eq!(r.end(&j.id).await.state, JobState::Done);
    assert!(!r.p.review_song(&s.id).unwrap().edited);
    // Corrections made afterwards are protected in the same way, and the earlier ones come back.
    edit(&r, &s.id);
    assert_eq!(code(r.p.undo_fix(&s.id, false).await), ErrorCode::Conflict);
    r.p.undo_fix(&s.id, true).await.unwrap();
    assert_eq!(text(&r, &s.id), edited);
    assert!(r.p.review_song(&s.id).unwrap().edited);
}

#[tokio::test]
async fn an_edit_during_the_work_wins() {
    let (r, s) = finished().await;
    r.script.on("align", Act::Block);
    let n = r.script.count("align");
    let j = fix(&r, &s.id, pasted(NEW)).await.unwrap().job.unwrap();
    r.called("align", n + 1).await;
    edit(&r, &s.id);
    let edited = text(&r, &s.id);
    r.script.release();
    let j = r.end(&j.id).await;
    assert_eq!(
        (j.state, j.error.unwrap().code, text(&r, &s.id)),
        (JobState::Failed, ErrorCode::Conflict, edited)
    );
    // A new offset alone is not a conflict, and stays.
    r.script.on("align", Act::Block);
    let j = fix(&r, &s.id, ConfirmRequest { discard_edits: true, ..pasted(NEW) })
        .await
        .unwrap()
        .job
        .unwrap();
    r.called("align", n + 2).await;
    r.p.set_offset(&s.id, 250).unwrap();
    r.script.release();
    assert_eq!(r.end(&j.id).await.state, JobState::Done);
    assert!(
        text(&r, &s.id).starts_with("quite another")
            && r.p.library().chart(&s.id).unwrap().offset_ms == 250
    );
    r.p.undo_fix(&s.id, false).await.unwrap();
    assert_eq!(r.p.library().chart(&s.id).unwrap().offset_ms, 250);
}

#[tokio::test]
async fn nothing_changes_while_the_song_is_sung() {
    let (mut r, s) = finished().await;
    let sung = Arc::new(AtomicBool::new(true));
    let watch = |r: &Rig| {
        let (f, id) = (sung.clone(), s.id.clone());
        r.p.watch_songs(Arc::new(move |x| x == id && f.load(Relaxed)))
    };
    watch(&r);
    let old = text(&r, &s.id);
    let j = fix(&r, &s.id, pasted(NEW)).await.unwrap().job.unwrap().id;
    r.until("it waits", |p| p.get(&j).unwrap().notes.contains(&JobNote::AfterSong)).await;
    assert_eq!(text(&r, &s.id), old);
    sung.store(false, Relaxed);
    let done = r.end(&j).await;
    assert!(done.state == JobState::Done && done.notes.is_empty(), "{:?}", done.error);
    assert!(text(&r, &s.id).starts_with("quite another") && !drafts(&r));
    sung.store(true, Relaxed);
    assert_eq!(code(r.p.undo_fix(&s.id, false).await), ErrorCode::Conflict);
    sung.store(false, Relaxed);
    r.p.undo_fix(&s.id, false).await.unwrap();
    assert_eq!(text(&r, &s.id), old);

    // The program ends while the finished lyrics wait.
    sung.store(true, Relaxed);
    let j = fix(&r, &s.id, pasted(NEW)).await.unwrap().job.unwrap().id;
    r.until("it waits", |p| p.get(&j).unwrap().notes.contains(&JobNote::AfterSong)).await;
    r.restart().await;
    let done = r.end(&j).await;
    assert!(done.state == JobState::Done && done.notes.is_empty(), "{:?}", done.error);
    assert!(text(&r, &s.id).starts_with("quite another") && !drafts(&r));
}

#[tokio::test]
async fn the_whole_song_can_be_transcribed_or_searched_for_by_keyword() {
    let (r, s) = finished().await;
    // What was heard at first is still there, so nothing listens again.
    let n = r.script.count("transcribe");
    let j = fix(&r, &s.id, listen()).await.unwrap().job.unwrap();
    assert_eq!(r.end(&j.id).await.state, JobState::Done);
    assert_eq!(
        (only_song(&r).quality.origin, r.script.count("transcribe")),
        (LyricOrigin::Model, n)
    );
    assert_eq!(r.p.review_song(&s.id).unwrap().review.lyrics.unwrap().origin, LyricOrigin::Model);

    r.lyrics.by_hand.lock().unwrap().push(sheet(LyricOrigin::Netease, "mine", LYRICS));
    let found = r
        .p
        .search_lyrics(&s.id, LyricSearch { query: Some("a keyword".into()), ..Default::default() })
        .await
        .unwrap();
    assert!(
        found.candidates.iter().any(|c| c.external_id == "mine")
            && r.lyrics.asked.lock().unwrap().last().unwrap() == "=a keyword"
    );
    assert_eq!(r.p.review_song(&s.id).unwrap().review.query, "a keyword");
    let from = |origin, id: &str| ConfirmRequest {
        candidate: Some(CandidateRef { origin, external_id: id.into() }),
        ..Default::default()
    };
    let j = fix(&r, &s.id, from(LyricOrigin::Netease, "mine")).await.unwrap().job.unwrap();
    assert_eq!(r.end(&j.id).await.state, JobState::Done);
    let now = only_song(&r);
    assert_eq!((now.quality.origin, now.title.as_str()), (LyricOrigin::Netease, "Song"));
    assert_eq!(code(fix(&r, &s.id, from(LyricOrigin::Qq, "none")).await), ErrorCode::NotFound);
}

#[tokio::test]
async fn a_failure_leaves_the_song_as_it_was() {
    let (r, s) = finished().await;
    let (old, song) = (text(&r, &s.id), only_song(&r));
    r.script.on("align", Act::Ml(|| MlError::Internal("x".into())));
    let j = fix(&r, &s.id, pasted(NEW)).await.unwrap().job.unwrap();
    assert_eq!(r.end(&j.id).await.state, JobState::Failed);
    assert_eq!((text(&r, &s.id), only_song(&r).readiness), (old.clone(), song.readiness));
    // Trying again finishes it.
    let j = r.p.retry(&j.id).unwrap();
    assert_eq!(r.end(&j.id).await.state, JobState::Done);
    assert!(text(&r, &s.id).starts_with("quite another") && !drafts(&r));
    // Another language in which nothing is heard.
    r.p.undo_fix(&s.id, false).await.unwrap();
    r.lyrics.sheets.lock().unwrap().clear();
    *r.engine.heard.lock().unwrap() = String::new();
    let j = fix(&r, &s.id, ConfirmRequest { lang: Some(Lang::Ja), ..listen() })
        .await
        .unwrap()
        .job
        .unwrap();
    let j = r.end(&j.id).await;
    assert_eq!(
        (j.state, j.error.map(|e| e.code)),
        (JobState::Failed, Some(ErrorCode::LyricsNotFound))
    );
    assert_eq!((text(&r, &s.id), only_song(&r).lang), (old, song.lang));
}

#[tokio::test]
async fn a_second_correction_replaces_the_first_and_undo_stops_it() {
    let (r, s) = finished().await;
    let old = text(&r, &s.id);
    let n = r.script.count("align");
    r.script.on("align", Act::Block);
    let a = fix(&r, &s.id, pasted("2000|first try")).await.unwrap().job.unwrap();
    r.called("align", n + 1).await;
    // Other work on the song has to wait.
    assert_eq!(code(r.p.reprocess(&s.id, &[Stage::Align], None)), ErrorCode::Conflict);
    let b = fix(&r, &s.id, pasted(NEW)).await.unwrap().job.unwrap();
    assert_eq!(r.p.get(&a.id).unwrap().state, JobState::Cancelled);
    assert_eq!(r.end(&b.id).await.state, JobState::Done);
    assert!(text(&r, &s.id).starts_with("quite another"));
    r.p.undo_fix(&s.id, false).await.unwrap();
    assert_eq!(text(&r, &s.id), old);

    let n = r.script.count("align");
    r.script.on("align", Act::Block);
    let c = fix(&r, &s.id, ConfirmRequest { title: Some("Other".into()), ..pasted(NEW) })
        .await
        .unwrap()
        .job
        .unwrap();
    r.called("align", n + 1).await;
    let u = r.p.undo_fix(&s.id, false).await.unwrap();
    assert!(
        u.song.title == "Song"
            && r.p.get(&c.id).unwrap().state == JobState::Cancelled
            && !drafts(&r)
    );
    assert_eq!(text(&r, &s.id), old);
    // Deleting the song takes everything along.
    r.script.on("align", Act::Block);
    fix(&r, &s.id, pasted(NEW)).await.unwrap();
    r.called("align", n + 2).await;
    r.p.delete_song(&s.id).await.unwrap();
    assert!(r.p.library().list().is_empty() && !drafts(&r));
}

#[tokio::test]
async fn missing_models_are_asked_about_once_per_song() {
    for answer in [ModelAnswer::UseInstalled, ModelAnswer::LyricsOnly] {
        let mut r = Rig::new();
        r.settings.confirm = ConfirmMode::Always;
        r.p.configure(r.settings.clone());
        *r.engine.missing.lock().unwrap() = vec![
            (Work::Transcribe(Lang::En), true),
            (Work::Align(Lang::En), true),
            (Work::Align(Lang::Ja), true),
            (Work::Transcribe(Lang::Ja), true),
        ];
        let id =
            r.p.submit(
                ImportRequest { lang: Some(Lang::En), ..request("https://example.com/abc") },
                None,
            )
            .unwrap()
            .id;
        r.until("the question", |p| p.get(&id).unwrap().needs_models.is_some_and(|q| q.can_skip))
            .await;
        r.p.answer_models(&id, answer, false).unwrap();
        assert_eq!(r.end(&id).await.state, JobState::Done);
        let s = r.p.get(&id).unwrap().song_id.unwrap();
        r.events();
        // The confirmation and a correction are about the same song, also after a restart.
        let j = r.p.confirm(&id, pasted(NEW)).unwrap().id;
        assert_eq!(r.end(&j).await.state, JobState::Done, "{answer:?}");
        assert!(
            r.events()
                .iter()
                .all(|e| !matches!(e, PipelineEvent::JobUpdated(j) if j.needs_models.is_some())),
            "{answer:?}"
        );
        r.restart().await;
        let j = fix(&r, &s, ConfirmRequest { discard_edits: true, ..pasted(LYRICS) })
            .await
            .unwrap()
            .job
            .unwrap()
            .id;
        assert_eq!(r.end(&j).await.state, JobState::Done, "{answer:?}");
        assert!(
            r.events()
                .iter()
                .all(|e| !matches!(e, PipelineEvent::JobUpdated(j) if j.needs_models.is_some())),
            "{answer:?}"
        );
        // Without models nothing can listen, so this is a new question; so is another language.
        if answer == ModelAnswer::LyricsOnly {
            let j = fix(&r, &s, listen()).await.unwrap().job.unwrap().id;
            r.until("asked again", |p| p.get(&j).unwrap().needs_models.is_some()).await;
        }
        let j = fix(&r, &s, ConfirmRequest { lang: Some(Lang::Ja), ..pasted(NEW) })
            .await
            .unwrap()
            .job
            .unwrap()
            .id;
        r.until("asked about the other language", |p| p.get(&j).unwrap().needs_models.is_some())
            .await;
        r.p.undo_fix(&s, false).await.unwrap();
        // Somebody wants everything done again.
        let j = r.p.reprocess(&s, &[Stage::Align], None).unwrap().id;
        r.until("asked again", |p| p.get(&j).unwrap().needs_models.is_some()).await;
    }
}

#[tokio::test]
async fn a_crash_is_no_problem() {
    let (mut r, s) = finished().await;
    r.script.on("align", Act::Block);
    let n = r.script.count("align");
    let j = fix(&r, &s.id, pasted(NEW)).await.unwrap().job.unwrap().id;
    r.called("align", n + 1).await;
    r.crash().await;
    assert_eq!(r.end(&j).await.state, JobState::Done);
    assert!(text(&r, &s.id).starts_with("quite another"));
    // A copy that no job will continue disappears.
    let left = r.dir.path().join("library/.drafts").join(&s.id);
    std::fs::create_dir_all(&left).unwrap();
    r.restart().await;
    assert!(!left.exists() && r.p.library().list().len() == 1);
}

#[tokio::test]
async fn songs_sung_once_or_still_in_question_can_be_corrected() {
    let mut r = Rig::new();
    let id =
        r.p.submit(ImportRequest { temporary: true, ..request("https://example.com/abc") }, None)
            .unwrap()
            .id;
    let s = r.end(&id).await.song_id.unwrap();
    assert!(
        fix(&r, &s, named("A", "B")).await.is_ok(),
        "people pick other lyrics for songs that are only sung once"
    );
    assert_eq!(code(fix(&r, "nothing", named("A", "B")).await), ErrorCode::NotFound);
    r.settings.confirm = ConfirmMode::Always;
    r.p.configure(r.settings.clone());
    let id = r.p.submit(request("https://example.com/def"), None).unwrap().id;
    let s = r.end(&id).await.song_id.unwrap();
    assert!(!r.p.library().get(&s).unwrap().confirmed);
    // Picking something for a song that waits for its confirmation answers the question.
    assert_eq!(fix(&r, &s, named("A", "B")).await.unwrap().job.map(|j| j.id), Some(id.clone()));
    r.end(&id).await;
    let now = r.p.library().get(&s).unwrap();
    assert_eq!((now.confirmed, &now.title[..]), (true, "A"));
    assert_eq!(
        code(fix(&r, &s, ConfirmRequest { title: Some(" ".into()), ..Default::default() }).await),
        ErrorCode::InvalidInput
    );
}
