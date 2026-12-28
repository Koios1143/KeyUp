//! Songs that somebody asks for at a party: the name is asked during the download, and nothing
//! waits for anybody.
use crate::testing::*;
use kara_core::*;
use kara_ml::{TitleAnswer, Work};

fn party(mode: ConfirmMode) -> Rig {
    let mut r = Rig::new();
    r.settings.confirm = mode;
    r.p.configure(r.settings.clone());
    *r.script.about.lock().unwrap() = "Song by Singer".into();
    *r.engine.read.lock().unwrap() = Some(TitleAnswer {
        title: Some("Song".into()),
        artist: Some("Singer".into()),
        queries: vec!["Song Full".into()],
    });
    r
}
fn wanted(r: &Rig) -> String {
    r.p.submit(
        ImportRequest { for_room: true, ..request("https://example.com/abc") },
        Some("guest".into()),
    )
    .unwrap()
    .id
}
async fn question(r: &Rig, id: &str) -> InfoRequest {
    r.until("the name is asked", |p| p.get(id).unwrap().asks_name.is_some()).await;
    r.p.get(id).unwrap().asks_name.unwrap()
}
fn song(r: &Rig, id: &str) -> Song {
    (*r.p.library().get(r.p.get(id).unwrap().song_id.as_deref().unwrap()).unwrap()).clone()
}

#[tokio::test]
async fn the_name_is_asked_while_the_song_is_downloaded() {
    let r = party(ConfirmMode::Always);
    r.script.on("fetch", Act::Block);
    let id = wanted(&r);
    let q = question(&r, &id).await;
    let j = r.p.get(&id).unwrap();
    assert!(j.for_room && r.p.library().list().is_empty(), "there is no song yet");
    assert_eq!((q.guesses[0].title.as_str(), q.guesses[0].artist.as_str()), ("Song", "Singer"));
    assert!(
        q.guesses.iter().all(|g| g.title != "Song Full"),
        "a phrase to search for: {:?}",
        q.guesses
    );
    // Right as it is: the title is not read again, the lyrics are searched once, and there is
    // nothing left to ask.
    let j = r.p.answer_info(&id, "Song", "Singer", None, None).unwrap();
    assert!(j.id == id && j.asks_name.is_none());
    r.script.release();
    let j = r.end(&id).await;
    let s = song(&r, &id);
    assert_eq!(
        (j.state, s.title.as_str(), s.artist.as_str(), s.confirmed, j.review),
        (JobState::Done, "Song", "Singer", true, None)
    );
    assert_eq!((r.script.count("title"), r.lyrics.asked.lock().unwrap().len()), (1, 1));
}

#[tokio::test]
async fn another_name_is_searched_for() {
    let mut r = party(ConfirmMode::Always);
    r.script.on("fetch", Act::Block);
    let id = wanted(&r);
    question(&r, &id).await;
    r.p.answer_info(&id, " Other Song ", "", None, None).unwrap();
    // The answer survives a restart, and the question does not come back.
    r.restart().await;
    r.script.release();
    let j = r.end(&id).await;
    let s = song(&r, &id);
    assert_eq!((s.title.as_str(), s.artist.as_str(), j.asks_name), ("Other Song", "", None));
    assert_eq!(*r.lyrics.asked.lock().unwrap(), ["Other Song"]);
}

#[tokio::test]
async fn an_answer_after_the_download_counts_too() {
    for (name, searches) in [("Song", 1), ("Other Song", 2)] {
        let r = party(ConfirmMode::Always);
        r.script.on("separate", Act::Block);
        let id = wanted(&r);
        r.until("lyrics are chosen", |p| p.get(&id).unwrap().review.is_some()).await;
        question(&r, &id).await;
        r.p.answer_info(&id, name, "Singer", None, None).unwrap();
        r.script.release();
        r.end(&id).await;
        let s = song(&r, &id);
        assert_eq!(
            (s.title.as_str(), s.artist.as_str(), r.lyrics.asked.lock().unwrap().len()),
            (name, "Singer", searches)
        );
        assert!(s.confirmed && r.p.get(&id).unwrap().review.is_none(), "{name}");
    }
}

#[tokio::test]
async fn doubts_about_the_lyrics_remain_after_the_name() {
    let r = party(ConfirmMode::Always);
    r.lyrics.sheets.lock().unwrap().clear();
    let id = wanted(&r);
    question(&r, &id).await;
    r.p.answer_info(&id, "Song", "Singer", None, None).unwrap();
    let j = r.end(&id).await;
    // Nothing was found, so the words were heard, and the song is there all the same.
    let s = song(&r, &id);
    assert!(s.readiness.lyrics && s.quality.origin == LyricOrigin::Model);
    assert_eq!(j.review.unwrap().doubts, [Doubt::NoLyrics]);
}

#[tokio::test]
async fn nobody_has_to_answer() {
    let r = party(ConfirmMode::Always);
    let id = wanted(&r);
    let j = r.end(&id).await;
    assert!(
        j.state == JobState::Done && j.asks_name.is_none() && j.review.is_some(),
        "it can still be checked later"
    );
    assert!(r.p.answer_info(&id, "Song", "Singer", None, None).is_ok(), "in the earlier way");
    // "Not now" leaves everything as it was read, and is not taken for a yes.
    let r = party(ConfirmMode::Always);
    r.script.on("fetch", Act::Block);
    let id = wanted(&r);
    question(&r, &id).await;
    assert!(r.p.dismiss_name(&id) && !r.p.dismiss_name(&id));
    r.script.release();
    let j = r.end(&id).await;
    assert!(j.asks_name.is_none() && j.review.is_some() && !song(&r, &id).confirmed);
}

#[tokio::test]
async fn who_is_asked() {
    // Not when it was switched off, not when the name was typed in, and not about songs that are
    // only imported.
    for (mode, typed, room) in [
        (ConfirmMode::Never, false, true),
        (ConfirmMode::Unsure, false, true),
        (ConfirmMode::Always, true, true),
        (ConfirmMode::Always, false, false),
    ] {
        let mut r = party(mode);
        let id =
            r.p.submit(
                ImportRequest {
                    for_room: room,
                    title: typed.then(|| "Song".into()),
                    artist: typed.then(|| "Singer".into()),
                    ..request("https://example.com/abc")
                },
                None,
            )
            .unwrap()
            .id;
        r.end(&id).await;
        assert!(
            !r.events()
                .iter()
                .any(|e| matches!(e, crate::PipelineEvent::JobUpdated(j) if j.asks_name.is_some())),
            "{mode:?} {typed} {room}"
        );
    }
    // Without an artist it is unclear. Without a title model the rules have to do.
    let r = party(ConfirmMode::Unsure);
    *r.engine.read.lock().unwrap() = None;
    r.script.on("fetch", Act::Block);
    let id =
        r.p.submit(
            ImportRequest {
                for_room: true,
                temporary: true,
                mode: ImportMode::Simple,
                ..request("https://example.com/no-artist")
            },
            None,
        )
        .unwrap()
        .id;
    let q = question(&r, &id).await;
    assert_eq!((q.guesses[0].title.as_str(), q.guesses[0].artist.as_str()), ("Blue Sky", ""));
    // A one-off song takes the answer as well.
    r.p.answer_info(&id, "Blue Sky", "Band", None, None).unwrap();
    r.script.release();
    r.end(&id).await;
    assert_eq!((song(&r, &id).artist.as_str(), song(&r, &id).temporary), ("Band", true));
}

#[tokio::test]
async fn missing_models_do_not_stop_a_song_for_the_room() {
    // Others can do it, or nothing can.
    for others in [true, false] {
        let r = party(ConfirmMode::Never);
        *r.engine.missing.lock().unwrap() = vec![
            (Work::Separate, others),
            (Work::Transcribe(Lang::En), others),
            (Work::Align(Lang::En), others),
            (Work::Melody, false),
        ];
        let id = wanted(&r);
        let j = r.end(&id).await;
        let s = song(&r, &id);
        assert_eq!(
            (
                j.state,
                j.needs_models,
                j.notes,
                s.readiness.playable,
                s.readiness.stems,
                s.readiness.lyrics
            ),
            (JobState::Done, None, vec![JobNote::WithoutModels], true, others, true),
            "{others}"
        );
    }
    // A program for the download cannot be replaced, and what was agreed to is still downloaded.
    let r = party(ConfirmMode::Never);
    *r.engine.missing.lock().unwrap() = vec![(Work::Separate, true)];
    kara_ml::MlEngine::permit(&*r.engine, &["Separate".into(), format!("{:?}", Work::Separate)]);
    let id = wanted(&r);
    assert!(song_done(&r, &id).await.readiness.stems);
}
async fn song_done(r: &Rig, id: &str) -> Song {
    r.end(id).await;
    song(r, id)
}
#[tokio::test]
async fn a_song_that_is_too_long_is_not_downloaded() {
    let r = party(ConfirmMode::Never);
    // The fake video is half a minute long; zero minutes leave two seconds.
    let ask = |max_minutes| {
        r.p.submit(ImportRequest { max_minutes, ..request("https://example.com/abc") }, None)
            .unwrap()
            .id
    };
    let id = ask(Some(0));
    let j = r.end(&id).await;
    let e = j.error.unwrap();
    assert_eq!(
        (j.state, e.code, e.limit.unwrap().max, r.script.count("fetch")),
        (JobState::Failed, ErrorCode::SongTooLong, 0, 0)
    );
    // The rule has changed, or somebody else tries again.
    r.p.retry_limited(&id, None, Some(10)).unwrap();
    assert_eq!((r.end(&id).await.state, r.script.count("fetch")), (JobState::Done, 1));
    // The song is here now, which does not make it shorter.
    assert_eq!(r.end(&ask(Some(0))).await.error.unwrap().code, ErrorCode::SongTooLong);
    assert_eq!(r.end(&ask(None)).await.state, JobState::Done);
}
