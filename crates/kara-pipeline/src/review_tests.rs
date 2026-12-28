//! The question to the person who adds a song: docs/CONTRACTS.md, Confirming imports.
use super::*;
use crate::archive::Control;
use kara_core::{CandidateRef, ConfirmMode, ConfirmRequest, Doubt, LyricSearch, SongReview};

const OTHER: &str = "2000|something else entirely\n8000|nobody sings this\n14000|not even once";
fn asking(mode: ConfirmMode) -> Rig {
    let mut r = Rig::new();
    r.settings.confirm = mode;
    r.p.configure(r.settings.clone());
    // The text of the page names the song as the lyrics sources do.
    *r.script.about.lock().unwrap() = "Song by Singer".into();
    r
}
fn always() -> Rig {
    asking(ConfirmMode::Always)
}
fn review(r: &Rig, id: &str) -> Option<SongReview> {
    r.p.get(id).unwrap().review
}
async fn asked_about(r: &Rig, id: &str) -> SongReview {
    r.until("the question", |p| p.get(id).unwrap().review.is_some()).await;
    review(r, id).unwrap()
}
async fn heard(r: &Rig, id: &str) -> SongReview {
    r.until("the question after listening", |p| p.get(id).unwrap().review.is_some_and(|q| q.heard))
        .await;
    review(r, id).unwrap()
}
fn hidden(r: &Rig) -> Song {
    let l = r.p.library().unconfirmed();
    assert_eq!(l.len(), 1);
    assert!(r.p.library().list().is_empty());
    (*l[0]).clone()
}
fn named(title: &str, artist: &str) -> ConfirmRequest {
    ConfirmRequest { title: Some(title.into()), artist: Some(artist.into()), ..Default::default() }
}
fn these(origin: LyricOrigin, id: &str) -> ConfirmRequest {
    ConfirmRequest {
        candidate: Some(CandidateRef { origin, external_id: id.into() }),
        ..Default::default()
    }
}
fn first_line(r: &Rig, s: &Song) -> String {
    line_text(&r.p.library().chart(&s.id).unwrap().lines[0])
}
fn counts(r: &Rig) -> [usize; 4] {
    ["separate", "transcribe", "melody", "align"].map(|t| r.script.count(t))
}

#[tokio::test]
async fn the_question_comes_early_and_nothing_waits_for_the_answer() {
    let mut r = always();
    r.script.on("separate", Act::Block);
    let id = r.import().id;
    // Lyrics are chosen while the separation still runs.
    let q = asked_about(&r, &id).await;
    assert_eq!(state(&r.p.get(&id).unwrap(), Stage::Separate), StageState::Running);
    assert_eq!(
        (q.title.as_str(), q.artist.as_str(), q.duration_ms, q.heard),
        ("Song", "Singer", DURATION, false)
    );
    let l = q.lyrics.unwrap();
    assert_eq!(
        (l.origin, l.external_id.as_str(), l.lines, l.has_line_sync, l.first_line_ms),
        (LyricOrigin::Lrclib, "good", 3, true, Some(2000))
    );
    assert!(
        l.preview.lines().count() == 3
            && q.original.as_deref() == Some("original.flac")
            && q.can_transcribe
            && q.doubts.is_empty(),
        "{:?}",
        q.doubts
    );
    r.script.release();
    // The same question is updated, and everything is finished without an answer.
    assert!(heard(&r, &id).await.doubts.is_empty());
    let j = r.end(&id).await;
    assert!(
        j.state == JobState::Done
            && j.review.is_some()
            && j.stages.iter().all(|s| s.state == StageState::Done)
    );
    let s = hidden(&r);
    assert!(!s.confirmed && s.readiness.melody && s.readiness.timing);
    // It can be sung in the room for which it was added.
    assert!(
        r.events()
            .iter()
            .any(|e| matches!(e, PipelineEvent::SongReady { enqueue_room: Some(_), .. }))
    );

    // "All correct" repeats nothing. Saying it twice does no harm.
    let before = counts(&r);
    for _ in 0..2 {
        let j = r.p.confirm(&id, ConfirmRequest::default()).unwrap();
        assert!(j.id == id && j.review.is_none() && j.finished_at.is_some())
    }
    let s = only_song(&r);
    assert!(s.confirmed && r.p.library().unconfirmed().is_empty());
    assert_eq!((counts(&r), r.p.list().len()), (before, 1));
    r.restart().await;
    assert!(review(&r, &id).is_none() && only_song(&r).confirmed);
}

#[tokio::test]
async fn an_answer_during_any_stage_counts() {
    for stage in ["separate", "transcribe", "align", "melody"] {
        let r = always();
        r.script.on(stage, Act::Block);
        let id = r.import().id;
        r.called(stage, 1).await;
        asked_about(&r, &id).await;
        let j = r.p.confirm(&id, named("My Song", "Singer")).unwrap();
        assert!(j.id == id && j.review.is_none() && j.title == "My Song", "{stage}");
        r.p.confirm(&id, named("My Song", "Singer")).unwrap();
        r.script.release();
        let j = r.end(&id).await;
        assert_eq!(
            (j.state, j.review, j.title.as_str(), r.p.list().len()),
            (JobState::Done, None, "My Song", 1),
            "{stage}"
        );
        let s = only_song(&r);
        assert_eq!(
            (
                s.title.as_str(),
                s.artist.as_str(),
                s.confirmed,
                r.script.count("separate"),
                r.script.count("transcribe"),
                r.script.count("melody")
            ),
            ("My Song", "Singer", true, 1, 1, 1),
            "{stage}"
        );
        assert!(s.readiness.timing && s.readiness.melody, "{stage}");
    }
}

#[tokio::test]
async fn what_the_user_confirmed_is_never_overwritten() {
    // Before the lyrics are searched, while the title model reads, and while the words are being
    // looked up.
    for (task, file) in
        [("title", "some name.mp3"), ("search", "some name.mp3"), ("identify", "audio.mp3")]
    {
        let r = always();
        // Read by the title model, except where the words have to tell.
        if task != "identify" {
            *r.engine.read.lock().unwrap() = Some(kara_ml::TitleAnswer {
                title: Some("Read".into()),
                artist: Some("Reader".into()),
                ..Default::default()
            })
        }
        *r.lyrics.known.lock().unwrap() =
            vec![("Found", "F", Some(sheet(LyricOrigin::Netease, "f", LYRICS)))];
        r.script.on(task, Act::Block);
        let id = r.p.submit(from_file(&r, file), None).unwrap().id;
        r.until(task, |p| r.script.count(task) > 0 || p.get(&id).unwrap().finished_at.is_some())
            .await;
        assert!(r.script.count(task) > 0, "{task} never ran");
        r.p.confirm(&id, named("Mine", "Me")).unwrap();
        r.script.release();
        let j = r.end(&id).await;
        let s = only_song(&r);
        assert_eq!(
            (s.title.as_str(), s.artist.as_str(), j.title.as_str(), j.review, j.needs_info),
            ("Mine", "Me", "Mine", None, None),
            "{task}"
        );
        // Nor by a later search.
        let j = r.p.reprocess(&s.id, &[Stage::Lyrics], None).unwrap();
        r.end(&j.id).await;
        assert_eq!(
            (only_song(&r).title.as_str(), only_song(&r).artist.as_str()),
            ("Mine", "Me"),
            "{task}"
        );
    }
    // An artist may also be confirmed as "none".
    let r = always();
    let id = r.import().id;
    r.end(&id).await;
    let j = r.p.confirm(&id, named("Song", "")).unwrap();
    r.end(&j.id).await;
    assert_eq!(only_song(&r).artist, "");
}

#[tokio::test]
async fn only_what_depends_on_the_change_runs_again() {
    use Stage::*;
    // Another name for the same lyrics changes nothing else.
    let r = always();
    let id = r.import().id;
    heard(&r, &id).await;
    r.end(&id).await;
    assert_eq!(r.p.confirm(&id, named("Song (Album)", "Singer")).unwrap().id, id);
    assert_eq!((counts(&r), only_song(&r).title.as_str()), ([1; 4], "Song (Album)"));

    // Other lyrics.
    let r = always();
    r.lyrics.sheets.lock().unwrap().push(sheet(
        LyricOrigin::Netease,
        "second",
        "2000|hello my old world\n8000|sing with me now\n14000|hello my world",
    ));
    let id = r.import().id;
    let q = heard(&r, &id).await;
    assert!(
        q.others.iter().any(|c| c.external_id == "second" && !c.preview.is_empty())
            && !q.others.iter().any(|c| c.external_id == "good")
    );
    r.end(&id).await;
    let j = r.p.confirm(&id, these(LyricOrigin::Netease, "second")).unwrap();
    assert_ne!(j.id, id);
    assert_eq!(done(&r.end(&j.id).await), [Lyrics, Verify, Align, Package]);
    let s = only_song(&r);
    assert_eq!(
        (s.quality.origin, first_line(&r, &s).as_str(), counts(&r)),
        (LyricOrigin::Netease, "hello my old world", [1, 1, 1, 2])
    );
    // The choice stays when something else is done again.
    let j = r.p.reprocess(&s.id, &[Transcribe], None).unwrap();
    r.end(&j.id).await;
    assert_eq!(first_line(&r, &s), "hello my old world");
    // Unless the user asks for a new search.
    let j = r.p.reprocess(&s.id, &[Lyrics], None).unwrap();
    r.end(&j.id).await;
    assert_eq!(first_line(&r, &s), "hello my world");

    // Lyrics of one's own.
    let r = always();
    let id = r.import().id;
    r.end(&id).await;
    let j =
        r.p.confirm(
            &id,
            ConfirmRequest {
                lyrics: Some("2000|own words here\n8000|sing with me now".into()),
                ..Default::default()
            },
        )
        .unwrap();
    r.end(&j.id).await;
    let s = only_song(&r);
    assert_eq!(
        (s.quality.origin, first_line(&r, &s).as_str(), counts(&r)[..3].to_vec()),
        (LyricOrigin::User, "own words here", vec![1; 3])
    );

    // None of them, only what is heard.
    let r = always();
    *r.engine.heard.lock().unwrap() =
        "2000|hello my heard world\n8000|sing with me now\n14000|hello my world".into();
    let id = r.import().id;
    r.end(&id).await;
    let j = r.p.confirm(&id, these(LyricOrigin::Model, "")).unwrap();
    r.end(&j.id).await;
    let s = only_song(&r);
    assert_eq!(
        (s.quality.origin, first_line(&r, &s).as_str(), counts(&r)[..3].to_vec()),
        (LyricOrigin::Model, "hello my heard world", vec![1; 3])
    );

    // Another language is listened for again, without another search.
    let r = always();
    let id = r.import().id;
    r.end(&id).await;
    let j =
        r.p.confirm(&id, ConfirmRequest { lang: Some(Lang::Ja), ..Default::default() }).unwrap();
    assert_eq!(done(&r.end(&j.id).await), [Transcribe, Verify, Align, Package]);
    assert_eq!(
        (only_song(&r).lang, counts(&r)[0], counts(&r)[2], r.script.count("search")),
        (Lang::Ja, 1, 1, 1)
    );

    // A wrong song: the right name finds other lyrics.
    let r = always();
    *r.lyrics.sheets.lock().unwrap() = vec![sheet(LyricOrigin::Lrclib, "bad", OTHER)];
    let id = r.import().id;
    let q = heard(&r, &id).await;
    assert!(q.doubts.contains(&Doubt::NoLyrics) && q.lyrics.unwrap().origin == LyricOrigin::Model);
    r.end(&id).await;
    *r.lyrics.sheets.lock().unwrap() = vec![sheet(LyricOrigin::Lrclib, "right", LYRICS)];
    let j = r.p.confirm(&id, named("Right", "Singer")).unwrap();
    r.end(&j.id).await;
    let s = only_song(&r);
    assert_eq!(
        (s.title.as_str(), s.quality.origin, counts(&r)[0]),
        ("Right", LyricOrigin::Lrclib, 1)
    );
}

#[tokio::test]
async fn invalid_answers() {
    let r = always();
    let id = r.import().id;
    r.end(&id).await;
    let bad = |c: ConfirmRequest| r.p.confirm(&id, c).unwrap_err().code;
    assert_eq!(bad(named(" ", "x")), ErrorCode::InvalidInput);
    assert_eq!(bad(named(&"x".repeat(301), "x")), ErrorCode::InvalidInput);
    assert_eq!(bad(these(LyricOrigin::Kugou, "nope")), ErrorCode::NotFound);
    assert_eq!(
        bad(ConfirmRequest { lyrics: Some("x".into()), ..these(LyricOrigin::Lrclib, "good") }),
        ErrorCode::InvalidInput
    );
    assert_eq!(r.p.confirm("nope", Default::default()).unwrap_err().code, ErrorCode::NotFound);
    assert!(review(&r, &id).is_some() && !hidden(&r).confirmed, "still open");
    // Nothing can listen in a simple song.
    let r = always();
    let id =
        r.p.submit(
            ImportRequest { mode: ImportMode::Simple, ..request("https://example.com/abc") },
            None,
        )
        .unwrap()
        .id;
    r.end(&id).await;
    assert!(!review(&r, &id).unwrap().can_transcribe);
    assert_eq!(
        r.p.confirm(&id, these(LyricOrigin::Model, "")).unwrap_err().code,
        ErrorCode::FeatureDisabled
    );
}

#[tokio::test]
async fn questions_survive_restarts_and_crashes() {
    let mut r = always();
    let id = r.import().id;
    r.end(&id).await;
    let q = review(&r, &id);
    r.restart().await;
    assert_eq!(review(&r, &id), q);
    r.crash().await;
    assert_eq!(review(&r, &id), q);
    // The job is gone, the song is not: somebody can still answer.
    r.p.cancel(&id).unwrap();
    hidden(&r);
    r.restart().await;
    r.until("the question again", |p| p.list().iter().any(|j| j.review.is_some())).await;
    let j = r.p.list().remove(0);
    assert!(j.requested_by.as_deref() == Some("user1") && j.finished_at.is_some());
    r.p.confirm(&j.id, named("After", "Singer")).unwrap();
    assert_eq!(only_song(&r).title, "After");

    // Interrupted while the models work, answered after the restart, and interrupted again.
    let mut r = always();
    r.script.on("transcribe", Act::Block);
    r.script.on("transcribe", Act::Block);
    let id = r.import().id;
    r.called("transcribe", 1).await;
    asked_about(&r, &id).await;
    r.crash().await;
    r.called("transcribe", 2).await;
    r.p.confirm(
        &id,
        ConfirmRequest {
            lyrics: Some("2000|own words here\n8000|sing with me now".into()),
            ..named("Mine", "Me")
        },
    )
    .unwrap();
    r.restart().await;
    let j = r.end(&id).await;
    let s = only_song(&r);
    assert_eq!(
        (
            j.state,
            j.review,
            s.title.as_str(),
            first_line(&r, &s).as_str(),
            r.script.count("separate")
        ),
        (JobState::Done, None, "Mine", "own words here", 1)
    );
}

#[tokio::test]
async fn many_finished_jobs_do_not_push_out_a_question() {
    let mut r = always();
    let id = r.import().id;
    r.end(&id).await;
    let file = std::fs::read_dir(r.dir.path().join("jobs"))
        .unwrap()
        .flatten()
        .find(|e| e.path().extension().is_some_and(|x| x == "json"))
        .unwrap()
        .path();
    let text = std::fs::read_to_string(&file).unwrap();
    r.p.shutdown().await;
    for i in 0..600 {
        let mut v: serde_json::Value = serde_json::from_str(&text).unwrap();
        let other = format!("01900000-0000-7000-8000-{i:012}");
        (v["job"]["id"], v["job"]["song_id"], v["job"]["review"], v["job"]["created_at"]) =
            (other.clone().into(), serde_json::Value::Null, serde_json::Value::Null, 4e12.into());
        std::fs::write(file.with_file_name(format!("{other}.json")), v.to_string()).unwrap();
    }
    r.restart().await;
    assert!(r.p.list().len() < 600);
    assert!(review(&r, &id).is_some());
}

#[tokio::test]
async fn confirmed_lyrics_that_nobody_sings_are_asked_about_once_more() {
    let mut r = always();
    *r.lyrics.sheets.lock().unwrap() = vec![sheet(LyricOrigin::Lrclib, "bad", OTHER)];
    r.script.on("separate", Act::Block);
    let id = r.import().id;
    assert_eq!(asked_about(&r, &id).await.lyrics.unwrap().external_id, "bad");
    r.p.confirm(&id, Default::default()).unwrap();
    r.script.release();
    let j = r.end(&id).await;
    let q = j.review.expect("asked again");
    assert!(q.doubts.contains(&Doubt::ChangedAfterConfirm) && q.heard);
    assert!(only_song(&r).confirmed, "the song stays in the library");
    r.restart().await;
    assert!(review(&r, &id).is_some());
    // The user insists. That is the end of it.
    let j = r.p.confirm(&id, these(LyricOrigin::Lrclib, "bad")).unwrap();
    assert!(r.end(&j.id).await.review.is_none() && review(&r, &id).is_none());
    let s = only_song(&r);
    assert_eq!(first_line(&r, &s), "something else entirely");
    let j = r.p.reprocess(&s.id, &[Stage::Transcribe], None).unwrap();
    assert!(r.end(&j.id).await.review.is_none() && review(&r, &id).is_none());

    // Lyrics that fit are not asked about again, and neither is anything that a weak model heard.
    for weak in [false, true] {
        let r = always();
        if weak {
            *r.lyrics.sheets.lock().unwrap() = vec![sheet(LyricOrigin::Lrclib, "bad", OTHER)];
            r.engine.caps.lock().unwrap().transcribe = Quality::Basic
        }
        r.script.on("separate", Act::Block);
        let id = r.import().id;
        asked_about(&r, &id).await;
        r.p.confirm(&id, Default::default()).unwrap();
        r.script.release();
        assert!(r.end(&id).await.review.is_none(), "weak: {weak}");
    }
}

#[tokio::test]
async fn unsure_asks_only_with_a_reason_and_never_does_not_ask() {
    let r = asking(ConfirmMode::Never);
    let id = r.import().id;
    assert!(r.end(&id).await.review.is_none() && only_song(&r).confirmed);

    let mut r = asking(ConfirmMode::Unsure);
    let id = r.import().id;
    assert!(r.end(&id).await.review.is_none() && only_song(&r).confirmed);
    assert!(
        !r.events().iter().any(|e| matches!(e, PipelineEvent::JobUpdated(j) if j.review.is_some()))
    );

    let r = asking(ConfirmMode::Unsure);
    r.lyrics.sheets.lock().unwrap().clear();
    let id = r.import().id;
    assert!(r.end(&id).await.review.unwrap().doubts.contains(&Doubt::NoLyrics));
    hidden(&r);
    // The setting may change while a question is open.
    let mut s = r.settings.clone();
    s.confirm = ConfirmMode::Never;
    r.p.configure(s);
    r.p.confirm(&id, Default::default()).unwrap();
    only_song(&r);
}

#[tokio::test]
async fn reasons_for_a_question() {
    async fn doubts(change: impl FnOnce(&Rig), req: ImportRequest) -> Vec<Doubt> {
        let r = always();
        change(&r);
        let id = r.p.submit(req, None).unwrap().id;
        r.end(&id).await.review.unwrap().doubts
    }
    // Nothing listens, and the user has said what it is.
    let simple = || ImportRequest {
        mode: ImportMode::Simple,
        title: Some("Song".into()),
        artist: Some("Singer".into()),
        ..request("https://example.com/abc")
    };
    let with = |d: u32, title: &'static str, artist: &'static str| {
        move |r: &Rig| {
            r.lyrics.sheets.lock().unwrap()[0].duration_ms = Some(d);
            *r.lyrics.title.lock().unwrap() = Some(title.into());
            *r.lyrics.artist.lock().unwrap() = Some(artist.into());
        }
    };
    assert_eq!(doubts(|_| {}, request("https://example.com/abc")).await, []);
    assert_eq!(
        doubts(with(DURATION - 15_000, "Song", "Singer"), simple()).await,
        [Doubt::LengthDiffers]
    );
    assert_eq!(
        doubts(with(DURATION + 8000, "Song", "Singer"), simple()).await,
        [Doubt::LengthDiffers]
    );
    assert_eq!(doubts(with(DURATION * 2, "Song", "Singer"), simple()).await, [], "cut short");
    assert_eq!(
        doubts(with(DURATION, "Song (Live)", "Singer"), simple()).await,
        [Doubt::OtherVersion]
    );
    // Another song of the same singer, as long as this one: nobody listens, so it is not shown.
    assert!(doubts(with(DURATION, "Other", "Singer"), simple()).await.contains(&Doubt::NoLyrics));
    assert!(
        doubts(|r| r.lyrics.sheets.lock().unwrap().clear(), simple())
            .await
            .contains(&Doubt::NoLyrics)
    );
    // What was heard fits, so neither length nor version matters.
    assert_eq!(
        doubts(
            with(DURATION - 15_000, "Song (Live)", "Singer"),
            request("https://example.com/abc")
        )
        .await,
        []
    );
    // A model that is not sure of the language says so, unless the user has said it.
    let murky = |r: &Rig| {
        *r.engine.lid.lock().unwrap() = (Lang::Ja, 0.3);
        r.lyrics.sheets.lock().unwrap().clear()
    };
    assert!(doubts(murky, request("https://example.com/abc")).await.contains(&Doubt::LangUnsure));
    assert!(
        !doubts(
            murky,
            ImportRequest { lang: Some(Lang::Ja), ..request("https://example.com/abc") }
        )
        .await
        .contains(&Doubt::LangUnsure)
    );
}

#[tokio::test]
async fn one_off_songs_and_songs_in_the_library_are_not_asked_about() {
    let r = always();
    for mode in [ImportMode::Simple, ImportMode::Full] {
        let url = format!("https://example.com/{mode:?}");
        let once = ImportRequest { temporary: true, mode, ..request(&url) };
        let id = r.p.submit(once, None).unwrap().id;
        let j = r.end(&id).await;
        let song = j.song_id.unwrap();
        assert!(j.review.is_none() && r.p.library().get(&song).unwrap().confirmed);
        assert_eq!(r.p.confirm(&id, Default::default()).unwrap_err().code, ErrorCode::Conflict);
        // Added for good later on, it is new to the library.
        let id = r.p.submit(ImportRequest { mode, ..request(&url) }, None).unwrap().id;
        assert!(r.end(&id).await.review.is_some());
        assert!(!r.p.library().get(&song).unwrap().confirmed);
        r.p.confirm(&id, Default::default()).unwrap();
        // Now it is there, and the same link asks nothing.
        let id =
            r.p.submit(ImportRequest { mode, ..request(&url) }, Some("user2".into())).unwrap().id;
        assert!(r.end(&id).await.review.is_none() && r.p.library().get(&song).unwrap().confirmed);
        let j = r.p.reprocess(&song, &[Stage::Lyrics], None).unwrap();
        assert!(r.end(&j.id).await.review.is_none());
    }
}

#[tokio::test]
async fn everyone_who_added_the_song_is_asked() {
    let r = always();
    let a = r.import().id;
    r.end(&a).await;
    let b = r.p.submit(request("https://example.com/abc"), Some("user2".into())).unwrap().id;
    assert!(r.end(&b).await.review.is_some() && review(&r, &a).is_some());
    // One of them does not want it: it stays for the other.
    r.p.discard(&b).await.unwrap();
    assert!(review(&r, &a).is_some());
    hidden(&r);
    let b = r.p.submit(request("https://example.com/abc"), Some("user2".into())).unwrap().id;
    r.end(&b).await;
    r.p.confirm(&b, Default::default()).unwrap();
    assert!(review(&r, &a).is_none() && review(&r, &b).is_none());
    only_song(&r);
}

#[tokio::test]
async fn giving_up_removes_the_song() {
    let r = always();
    let id = r.import().id;
    r.end(&id).await;
    r.p.discard(&id).await.unwrap();
    assert!(r.p.library().unconfirmed().is_empty() && r.p.list().is_empty());
    // While it is still being processed.
    r.script.on("transcribe", Act::Block);
    let id = r.import().id;
    r.called("transcribe", 2).await;
    r.p.discard(&id).await.unwrap();
    let j = r.end(&id).await;
    assert!(
        j.state == JobState::Cancelled
            && j.song_id.is_none()
            && j.review.is_none()
            && r.p.library().unconfirmed().is_empty()
    );
    r.p.retry(&id).unwrap();
    assert!(r.end(&id).await.state == JobState::Done);
    // A confirmed song stays.
    r.p.confirm(&id, Default::default()).unwrap();
    r.p.discard(&id).await.unwrap();
    only_song(&r);
}

#[tokio::test]
async fn searching_by_hand() {
    let mut r = always();
    let id = r.import().id;
    r.end(&id).await;
    *r.lyrics.by_hand.lock().unwrap() = vec![sheet(
        LyricOrigin::Kugou,
        "hand",
        "2000|hello my own world\n8000|sing with me now\n14000|hello my world",
    )];
    r.lyrics.failing.lock().unwrap().push((LyricOrigin::Netease, ErrorCode::RateLimited));
    asked(&r);
    // As typed, and one source that refuses does not matter.
    let f =
        r.p.search_lyrics(
            &id,
            LyricSearch { query: Some(" (Live) old name  ".into()), ..Default::default() },
        )
        .await
        .unwrap();
    assert_eq!(asked(&r), ["=(Live) old name"]);
    assert_eq!(f.candidates.iter().map(|c| c.external_id.as_str()).collect::<Vec<_>>(), ["hand"]);
    assert!(
        f.candidates[0].preview.contains("hello my own world")
            && f.candidates[0].preview.lines().count() == 3
    );
    assert_eq!(
        (f.failed[0].origin, f.failed[0].code),
        (LyricOrigin::Netease, ErrorCode::RateLimited)
    );
    // Nothing is applied: not the name, not the lyrics, not the list. Only the keyword is
    // remembered.
    let q = review(&r, &id).unwrap();
    assert_eq!(
        (q.query.as_str(), q.title.as_str(), q.lyrics.unwrap().external_id.as_str()),
        ("(Live) old name", "Song", "good")
    );
    assert!(
        !q.others.iter().any(|c| c.external_id == "hand")
            && r.p
                .library()
                .candidates(&hidden(&r).id)
                .unwrap()
                .iter()
                .all(|c| c.external_id != "hand")
    );
    r.restart().await;
    assert_eq!(review(&r, &id).unwrap().query, "(Live) old name");
    // All sources fail: still an answer.
    r.lyrics.by_hand.lock().unwrap().clear();
    let f =
        r.p.search_lyrics(&id, LyricSearch { query: Some("x".into()), ..Default::default() })
            .await
            .unwrap();
    assert!(f.candidates.is_empty() && f.failed.len() == 1);
    // Without a keyword: title and artist.
    r.p.search_lyrics(&id, LyricSearch { title: Some("Other".into()), ..Default::default() })
        .await
        .unwrap();
    assert_eq!(asked(&r), ["=x", "Other"]);
    assert_eq!(review(&r, &id).unwrap().query, "Other Singer");
    // The result of an earlier search can be used, and the keyword does not become the name.
    let j = r.p.confirm(&id, these(LyricOrigin::Kugou, "hand")).unwrap();
    r.end(&j.id).await;
    let s = only_song(&r);
    assert_eq!(
        (s.title.as_str(), s.quality.origin, first_line(&r, &s).as_str()),
        ("Song", LyricOrigin::Kugou, "hello my own world")
    );
    // It also works for a song that was finished long ago.
    assert_eq!(
        r.p.search_lyrics(&s.id, LyricSearch { query: Some("y".into()), ..Default::default() })
            .await
            .unwrap()
            .failed
            .len(),
        1
    );
    assert!(review(&r, &id).is_none());
}

#[tokio::test]
async fn a_new_search_ends_the_one_before() {
    let r = always();
    let id = r.import().id;
    r.end(&id).await;
    asked(&r);
    let find = |q: &str| {
        let (p, id, q) = (r.p.clone(), id.clone(), q.to_string());
        tokio::spawn(async move {
            p.search_lyrics(&id, LyricSearch { query: Some(q), ..Default::default() }).await
        })
    };
    // Pressed quickly, only the last one reaches the sources.
    let (a, b) = (find("a"), find("ab"));
    tokio::task::yield_now().await;
    let c = find("abc");
    assert_eq!(a.await.unwrap().unwrap_err().code, ErrorCode::Cancelled);
    assert_eq!(b.await.unwrap().unwrap_err().code, ErrorCode::Cancelled);
    c.await.unwrap().unwrap();
    assert_eq!(asked(&r), ["=abc"]);
    // One that is being answered is stopped too.
    r.script.on("search", Act::Block);
    let n = r.script.count("search");
    let a = find("slow");
    r.called("search", n + 1).await;
    let b = find("fast");
    assert_eq!(a.await.unwrap().unwrap_err().code, ErrorCode::Cancelled);
    b.await.unwrap().unwrap();
    assert!(r.p.searches.lock().unwrap().is_empty());
}

#[tokio::test]
async fn another_computer_asks_for_itself() {
    let mut r = always();
    let id =
        r.p.submit_for_client(
            ImportRequest { enqueue_room: None, ..request("https://example.com/abc") },
            Some("client".into()),
        )
        .unwrap()
        .id;
    r.until("the question", |p| p.review(&id).is_some()).await;
    let j = r.end(&id).await;
    // Nobody here is asked, and the song is in the library here.
    assert!(j.review.is_none() && only_song(&r).confirmed && r.p.review(&id).unwrap().heard);
    assert!(
        !r.events().iter().any(|e| matches!(e, PipelineEvent::JobUpdated(j) if j.review.is_some()))
    );
    let j = r.p.confirm(&id, named("Theirs", "Singer")).unwrap();
    assert!(j.title == "Theirs" && r.p.review(&id).is_none());
    r.p.confirm(&id, Default::default()).unwrap();
    assert_eq!(only_song(&r).title, "Theirs");
    // Added here as well: it is there already.
    let id = r.import().id;
    assert!(r.end(&id).await.review.is_none());
}

#[tokio::test]
async fn the_earlier_way_to_answer_still_works() {
    let r = always();
    let id = r.p.submit(from_file(&r, "audio.mp3"), None).unwrap().id;
    let j = r.end(&id).await;
    let q = j.review.unwrap();
    assert!(
        j.needs_info.is_some()
            && q.doubts.contains(&Doubt::TitleUnsure)
            && q.doubts.contains(&Doubt::ArtistUnsure)
    );
    let j = r.p.answer_info(&id, "Song", "Singer", None, None).unwrap();
    assert!(r.end(&j.id).await.review.is_none() && review(&r, &id).is_none());
    assert_eq!(
        (only_song(&r).title.as_str(), only_song(&r).quality.origin),
        ("Song", LyricOrigin::Lrclib)
    );
}

#[tokio::test]
async fn packages_from_others_need_no_confirmation() {
    let r = always();
    let id = r.import().id;
    r.end(&id).await;
    let s = hidden(&r);
    // Packages only take real FLAC files, at least by their headers.
    let samples = (DURATION * 48).to_be_bytes();
    for a in s.stems.values() {
        std::fs::write(
            r.p.library().dir(&s.id).unwrap().join(&a.path),
            [
                b"fLaC".as_slice(),
                &[0x80, 0, 0, 34],
                &[0; 10],
                &[0x0B, 0xB8, 0x00, 0xF0],
                &samples,
                &[0; 16],
            ]
            .concat(),
        )
        .unwrap()
    }
    let file = r.dir.path().join("out.kara");
    let ctl = Control::default();
    let o = ExportOptions {
        song_ids: vec![s.id.clone()],
        playlist_id: None,
        video: false,
        original: true,
    };
    r.p.export(&o, None, &ctl).unwrap().save(&file, &ctl).unwrap();
    r.p.discard(&id).await.unwrap();
    let got = r.p.import_archive_file(&file, &[], OnDuplicate::Skip, None, &ctl).await.unwrap();
    assert_eq!(r.p.library().list().len(), 1, "{got:?}");
    assert!(only_song(&r).confirmed);
}

#[test]
fn first_lines_are_never_logged() {
    #[derive(Clone, Default)]
    struct Out(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);
    impl std::io::Write for Out {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let out = Out::default();
    let o = out.clone();
    let log = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_writer(move || o.clone())
        .finish();
    tracing::subscriber::with_default(log, || {
        tracing::trace!("the log works");
        tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(
            async {
                let mut r = always();
                r.script.on("melody", Act::Ml(|| MlError::Internal("broken".into())));
                let id = r.import().id;
                r.end(&id).await;
                r.restart().await;
                r.script.on("fetch_lyrics", Act::Fail(offline));
                r.lyrics.by_hand.lock().unwrap().push(sheet(LyricOrigin::Kugou, "hand", LYRICS));
                let _ =
                    r.p.search_lyrics(
                        &id,
                        LyricSearch {
                            query: Some("hello my keyword".into()),
                            ..Default::default()
                        },
                    )
                    .await;
                let j =
                    r.p.confirm(
                        &id,
                        ConfirmRequest { lyrics: Some(LYRICS.into()), ..Default::default() },
                    )
                    .unwrap();
                r.end(&j.id).await;
            },
        )
    });
    let text = String::from_utf8(out.0.lock().unwrap().clone()).unwrap();
    assert!(text.contains("the log works"));
    for w in ["hello my", "sing with me"] {
        assert!(!text.contains(w), "{w}: {text}")
    }
}
