//! Audio files with and without information about the song. The recordings are tones made here,
//! read by the real ffprobe; lyrics sources and models are scripted. Needs ffmpeg on PATH.
use super::*;
use crate::ports::{FetchPlan, Fetched, FileKind, MediaInput, MediaMeta, MediaPort, Progress};
use kara_core::{ConfirmRequest, Doubt, SongReview};
use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
};
use tokio_util::sync::CancellationToken;

/// Reads files as in real life; everything after that is scripted.
struct Files {
    real: crate::adapters::Media,
    fake: FakeMedia,
}
#[async_trait::async_trait]
impl MediaPort for Files {
    async fn probe(
        &self,
        input: &MediaInput,
        s: &ImportSettings,
        c: &CancellationToken,
    ) -> crate::Result<MediaMeta> {
        assert!(matches!(input, MediaInput::File(_)), "only files");
        let m = self.real.probe(input, s, c).await?;
        assert!(m.duration_ms.is_some_and(|d| d.abs_diff(1000) < 200) && m.url.is_none());
        Ok(MediaMeta { duration_ms: Some(DURATION), ..m })
    }
    async fn fetch(
        &self,
        plan: &FetchPlan,
        meta: MediaMeta,
        p: Progress,
        c: &CancellationToken,
    ) -> crate::Result<Fetched> {
        self.fake.fetch(plan, meta, p, c).await
    }
    async fn check(&self, f: &Path, k: FileKind, c: &CancellationToken) -> crate::Result<()> {
        self.fake.check(f, k, c).await
    }
    async fn samples(&self, f: &Path, r: u32, c: &CancellationToken) -> crate::Result<Vec<f32>> {
        self.fake.samples(f, r, c).await
    }
    async fn move_to_lead(
        &self,
        l: &Path,
        b: &Path,
        s: &[(u32, u32)],
        out: [&Path; 2],
        c: &CancellationToken,
    ) -> crate::Result<()> {
        self.fake.move_to_lead(l, b, s, out, c).await
    }
}
async fn rig() -> Option<Rig> {
    let mut r = Rig::new();
    let tools =
        kara_media::tools::Tools::new(r.dir.path().join("tools"), Default::default()).unwrap();
    let real = crate::adapters::Media::new(
        tools,
        kara_media::MediaCache::open(r.dir.path().join("cache")).unwrap(),
    );
    // It would be downloaded otherwise.
    let there = Command::new("ffmpeg").arg("-version").output().is_ok_and(|o| o.status.success());
    if !there || !real.missing(&MediaInput::File("x".into())).await.is_empty() {
        eprintln!("skipped: ffmpeg is not available");
        return None;
    }
    r.settings.confirm = ConfirmMode::Always;
    r.p.shutdown().await;
    let media = Arc::new(Files { real, fake: FakeMedia { script: r.script.clone() } });
    r.p = open_with(r.dir.path(), media, &r.lyrics, &r.engine, &r.settings);
    r.rx = r.p.subscribe();
    Some(r)
}
/// A second of a tone, named and tagged.
fn file(r: &Rig, name: &str, tags: &[&str]) -> PathBuf {
    let f = r.dir.path().join(name);
    let mut c = Command::new("ffmpeg");
    c.args(["-v", "error", "-y", "-f", "lavfi", "-i", "sine=f=220:d=1"]);
    for t in tags {
        c.args(["-metadata", t]);
    }
    assert!(c.arg(&f).status().unwrap().success());
    f
}
async fn import(r: &Rig, f: &Path) -> (String, SongReview) {
    let req = ImportRequest {
        source: ImportSource::File { path: f.to_string_lossy().into_owned() },
        enqueue_room: None,
        ..request("")
    };
    let id = r.p.submit(req, None).unwrap().id;
    let j = r.end(&id).await;
    assert_eq!((j.state, &j.error), (JobState::Done, &None));
    (id, j.review.expect("a question"))
}
fn nothing_found(r: &Rig) {
    r.lyrics.sheets.lock().unwrap().clear()
}

#[tokio::test]
async fn a_tags_with_title_and_artist() {
    let Some(r) = rig().await else { return };
    let (id, q) =
        import(&r, &file(&r, "xyz.flac", &["title=Song", "artist=Singer", "album=Some Album"]))
            .await;
    assert_eq!(
        (q.title.as_str(), q.artist.as_str(), q.file_name.as_deref(), q.query.as_str()),
        ("Song", "Singer", Some("xyz.flac"), "Song Singer")
    );
    assert!(
        q.doubts.is_empty()
            && q.heard
            && q.lyrics.as_ref().unwrap().origin == LyricOrigin::Lrclib
            && q.first_voice_ms == Some(2000),
        "{:?}",
        q.doubts
    );
    r.p.confirm(&id, ConfirmRequest::default()).unwrap();
    assert_eq!(only_song(&r).title, "Song");
}

#[tokio::test]
async fn b_tags_with_lyrics() {
    let Some(r) = rig().await else { return };
    nothing_found(&r);
    let words = LYRICS.lines().map(|l| l.split_once('|').unwrap().1).collect::<Vec<_>>().join("\n");
    let (_, q) = import(
        &r,
        &file(&r, "xyz.flac", &["title=Song", "artist=Singer", &format!("lyrics={words}")]),
    )
    .await;
    let l = q.lyrics.unwrap();
    assert_eq!((l.origin, l.lines), (LyricOrigin::Embedded, 3));
    assert!(q.doubts.is_empty(), "{:?}", q.doubts);
    // An advertisement is not lyrics.
    let (_, q) = import(
        &r,
        &file(&r, "xyz2.flac", &["title=Song", "artist=Singer", "lyrics=www.example.com"]),
    )
    .await;
    assert_eq!(q.lyrics.unwrap().origin, LyricOrigin::Model);
}

#[tokio::test]
async fn c_only_a_useful_file_name() {
    let Some(r) = rig().await else { return };
    let (_, q) = import(&r, &file(&r, "Singer - Song.flac", &[])).await;
    assert_eq!(
        (q.title.as_str(), q.artist.as_str(), q.file_name.as_deref()),
        ("Song", "Singer", Some("Singer - Song.flac"))
    );
    assert_eq!(q.lyrics.unwrap().origin, LyricOrigin::Lrclib);
}

#[tokio::test]
async fn the_two_parts_of_a_file_name_in_either_order() {
    let entry = |id: &str, t: &str, a: &str, ms| LyricCandidate {
        origin: LyricOrigin::Netease,
        external_id: id.into(),
        title: t.into(),
        artist: a.into(),
        duration_ms: Some(ms),
        has_line_sync: true,
        has_word_sync: false,
        match_score: None,
        preview: String::new(),
    };
    // Files are called "Artist - Title" more often, so this one is read the wrong way round at
    // first.
    let (right, turned) = (
        entry("1", "Paper Boats", "Tin Harbor", DURATION),
        entry("2", "Tin Harbor", "Paper Boats", DURATION),
    );
    let too_long = LyricCandidate { duration_ms: Some(DURATION + 60_000), ..right.clone() };
    for (found, name, sure) in [
        (vec![right.clone()], ("Paper Boats", "Tin Harbor"), true),
        (vec![turned.clone()], ("Tin Harbor", "Paper Boats"), true),
        // Both exist, or neither: only the user can tell.
        (vec![right, turned.clone()], ("Tin Harbor", "Paper Boats"), false),
        (vec![too_long], ("Tin Harbor", "Paper Boats"), false),
        (vec![entry("3", "Somewhere", "Somebody", DURATION)], ("Tin Harbor", "Paper Boats"), false),
        (vec![], ("Tin Harbor", "Paper Boats"), false),
    ] {
        for mode in [ImportMode::Simple, ImportMode::Full] {
            let Some(r) = rig().await else { return };
            *r.lyrics.recorded.lock().unwrap() = found.clone();
            let f = file(&r, "Paper Boats - Tin Harbor.flac", &[]);
            let req = ImportRequest {
                source: ImportSource::File { path: f.to_string_lossy().into_owned() },
                enqueue_room: None,
                mode,
                ..request("")
            };
            if mode == ImportMode::Full {
                r.script.on("separate", Act::Block)
            }
            let id = r.p.submit(req, None).unwrap().id;
            r.until("the question", |p| p.get(&id).unwrap().review.is_some()).await;
            let q = r.p.get(&id).unwrap().review.unwrap();
            assert_eq!((q.title.as_str(), q.artist.as_str()), name, "{mode:?} {found:?}");
            assert_eq!(
                ![Doubt::TitleUnsure, Doubt::ArtistUnsure].iter().any(|d| q.doubts.contains(d)),
                sure,
                "{mode:?} {found:?} {:?}",
                q.doubts
            );
        }
    }
}

#[tokio::test]
async fn d_nothing_but_the_words_lead_to_the_song() {
    let Some(r) = rig().await else { return };
    nothing_found(&r);
    *r.lyrics.known.lock().unwrap() =
        vec![("Song", "Singer", Some(sheet(LyricOrigin::Netease, "known", LYRICS)))];
    let (_, q) = import(&r, &file(&r, "audio.flac", &[])).await;
    assert_eq!(q.lyrics.as_ref().unwrap().origin, LyricOrigin::Netease);
    assert_eq!((q.title.as_str(), r.script.count("identify")), ("Song", 1));
}

#[tokio::test]
async fn e_nothing_is_known_and_nothing_found() {
    let Some(r) = rig().await else { return };
    nothing_found(&r);
    let (id, q) = import(&r, &file(&r, "audio (3).flac", &[])).await;
    // The transcription serves as lyrics; the file name is shown as what it is.
    assert_eq!(
        (q.title.as_str(), q.artist.as_str(), q.query.as_str(), q.file_name.as_deref()),
        ("", "", "", Some("audio (3).flac"))
    );
    assert!(
        [Doubt::TitleUnsure, Doubt::ArtistUnsure, Doubt::NoLyrics]
            .iter()
            .all(|d| q.doubts.contains(d))
            && q.first_voice_ms == Some(2000),
        "{:?}",
        q.doubts
    );
    let l = q.lyrics.unwrap();
    assert!(l.origin == LyricOrigin::Model && l.lines == 3);
    let no = |c| r.p.confirm(&id, c).unwrap_err().code;
    let some = |t: &str| Some(t.to_string());
    assert_eq!(no(ConfirmRequest::default()), ErrorCode::InvalidInput);
    assert_eq!(
        no(ConfirmRequest { artist: some("Someone"), ..Default::default() }),
        ErrorCode::InvalidInput
    );
    // No artist is an answer, but not a silent one.
    assert_eq!(
        no(ConfirmRequest { title: some("Mine"), ..Default::default() }),
        ErrorCode::InvalidInput
    );
    assert!(r.p.library().list().is_empty());
    r.p.confirm(
        &id,
        ConfirmRequest { title: some("Mine"), artist: some(""), ..Default::default() },
    )
    .unwrap();
    r.until("the rest", |p| p.list().iter().all(|j| j.finished_at.is_some())).await;
    let s = only_song(&r);
    assert_eq!(
        (s.title.as_str(), s.artist.as_str(), s.quality.origin),
        ("Mine", "", LyricOrigin::Model)
    );
}

#[tokio::test]
async fn f_nobody_sings() {
    let Some(r) = rig().await else { return };
    nothing_found(&r);
    *r.engine.heard.lock().unwrap() = String::new();
    let (id, q) = import(&r, &file(&r, "xyz.flac", &["title=Song", "artist=Singer"])).await;
    assert!(
        q.lyrics.is_none()
            && !q.heard
            && q.first_voice_ms.is_none()
            && q.doubts == [Doubt::NoVoice],
        "{:?}",
        q.doubts
    );
    r.p.confirm(&id, ConfirmRequest::default()).unwrap();
    let s = only_song(&r);
    assert!(
        s.readiness.playable && s.readiness.stems && !s.readiness.lyrics && r.p.list().len() == 1
    );
}

#[tokio::test]
async fn junk_is_not_information() {
    let Some(r) = rig().await else { return };
    nothing_found(&r);
    for (i, tags) in [
        &["title=Track 01", "artist=Unknown Artist"][..],
        &["title=www.example.com", "artist=example.com"],
        &["title=未知歌曲", "artist=未知歌手"],
    ]
    .into_iter()
    .enumerate()
    {
        let (_, q) = import(&r, &file(&r, &format!("0{i}.flac"), tags)).await;
        assert_eq!((q.title.as_str(), q.artist.as_str()), ("", ""), "{tags:?}");
    }
    // A site next to real names, and a good file name behind bad tags.
    let (_, q) = import(
        &r,
        &file(&r, "7.flac", &["title=Song [www.example.com]", "artist=Singer - example.com"]),
    )
    .await;
    assert_eq!((q.title.as_str(), q.artist.as_str()), ("Song", "Singer"));
    let (_, q) =
        import(&r, &file(&r, "Singer - Song (example.com).flac", &["title=Track 01"])).await;
    assert_eq!((q.title.as_str(), q.artist.as_str()), ("Song", "Singer"));
}
