use super::*;
use crate::testing::{Act, Rig, song};
use kara_core::{ImportMode, Lang, Line, LyricOrigin, Note, Part, Stage, Token};
use std::io::Cursor;
use zip::{ZipWriter, write::SimpleFileOptions};

const MS: u32 = 30_000;

/// A FLAC header for 30 s at 48 kHz, followed by recognisable filler.
fn flac(fill: u8) -> Vec<u8> {
    let samples = 48_000u32 * (MS / 1000);
    let rate = 48_000u32 << 4;
    let mut b = [
        b"fLaC".as_slice(),
        &[0x80, 0, 0, 34],
        &[0; 10],
        &rate.to_be_bytes()[1..],
        &[0xF0],
        &samples.to_be_bytes(),
        &[0; 16],
    ]
    .concat();
    b.extend(vec![fill; 300_000]);
    b
}
/// Puts a complete song into a library, with everything private that a song can have.
fn full(lib: &Library, id: &str, title: &str) -> Arc<Song> {
    let mut s = song(id);
    s.title = title.into();
    s.source.url = Some("https://www.youtube.com/watch?v=x".into());
    (s.added_by, s.play_count, s.last_played_at, s.added_at) =
        (Some("secret-user".into()), 7, Some(5.0), 1234.0);
    lib.insert(s).unwrap();
    let d = lib.dir(id).unwrap();
    for (i, f) in ["original.flac", "instrumental.flac", "vocals.flac"].iter().enumerate() {
        fs::write(d.join(f), flac(i as u8)).unwrap()
    }
    fs::write(d.join("video.mp4"), [b"\0\0\0\x18ftypmp42".as_slice(), &[7; 200_000]].concat())
        .unwrap();
    fs::write(d.join("cover.jpg"), b"\xff\xd8\xff cover").unwrap();
    fs::create_dir_all(d.join("work")).unwrap();
    fs::write(d.join("work/heard.json"), "{\"path\":\"C:/Users/secret-user\"}").unwrap();
    let t = |s: &str, a, b| Token {
        text: s.into(),
        start_ms: a,
        end_ms: b,
        ruby: Some("よ".into()),
        roman: None,
        confidence: 1.0,
    };
    lib.save_chart(&Chart {
        version: 1,
        song_id: id.into(),
        offset_ms: -80,
        beats_ms: vec![0, 500],
        downbeats_ms: vec![0],
        lines: vec![Line {
            id: "l0".into(),
            start_ms: 0,
            end_ms: 900,
            part: Part::A,
            background: false,
            spoken: None,
            tokens: vec![t("夜", 0, 400), t("に", 400, 900)],
            translations: Default::default(),
            origin: LyricOrigin::Lrclib,
            confidence: 1.0,
        }],
        notes: vec![Note {
            start_ms: 0,
            end_ms: 400,
            midi: 60.5,
            part: Part::A,
            line: Some(0),
            token: Some(0),
            confidence: 1.0,
        }],
    })
    .unwrap();
    lib.save_f0(id, &F0Track { hop_ms: 10.0, cents: vec![6000; 3000], rms_db: vec![-20; 3000] })
        .unwrap();
    let stem = |f: &str| lib.asset(id, f, -3.5).unwrap();
    lib.update(id, |s| {
        for (k, f) in [
            ("original", "original.flac"),
            ("instrumental", "instrumental.flac"),
            ("vocals", "vocals.flac"),
            ("lead", "vocals.flac"),
        ] {
            s.stems.insert(k.into(), stem(f));
        }
        s.video = Some(lib.asset(id, "video.mp4", 0.0).unwrap());
        s.cover = Some(lib.asset(id, "cover.jpg", 0.0).unwrap());
        s.color = Some("#aabbcc".into());
        s.readiness = Readiness {
            playable: true,
            stems: true,
            lyrics: true,
            timing: true,
            melody: true,
            video: true,
        };
        s.quality.origin = LyricOrigin::Lrclib;
    })
    .unwrap()
}
fn opts(ids: &[&str]) -> ExportOptions {
    ExportOptions {
        song_ids: ids.iter().map(|s| s.to_string()).collect(),
        playlist_id: None,
        video: true,
        original: true,
    }
}
fn save(p: &Pipeline, o: &ExportOptions, name: Option<&str>, to: &Path) -> Arc<Export> {
    let e = p.export(o, name, &Control::default()).unwrap();
    e.save(to, &Control::default()).unwrap();
    assert_eq!(fs::metadata(to).unwrap().len(), e.len());
    e
}
const ID: &str = "01a2a524-a3e0-767e-8f4f-d23176250d81";
async fn import(r: &Rig, f: &Path, d: OnDuplicate) -> Result<Imported> {
    r.p.import_archive_file(f, &[], d, Some("friend".into()), &Control::default()).await
}
/// Nothing but songs in the library folder.
fn tidy_root(r: &Rig) -> bool {
    fs::read_dir(r.p.library().root())
        .unwrap()
        .flatten()
        .all(|e| !e.file_name().to_string_lossy().starts_with('.'))
}

#[tokio::test]
async fn a_song_survives_the_round_trip() {
    let (a, mut b) = (Rig::new(), Rig::new());
    let before = full(a.p.library(), ID, "夜: 歌?");
    let f = a.dir.path().join("x.kara");
    let e = save(&a.p, &opts(&[ID]), None, &f);
    assert_eq!(e.file_name, "Artist - 夜 歌.kara");
    let raw = fs::read(&f).unwrap();
    assert!(!raw.windows(11).any(|w| w == b"secret-user"));

    let up = b.dir.path().join("uploads/up1");
    fs::create_dir_all(&up).unwrap();
    fs::copy(&f, up.join("x.kara")).unwrap();
    let i = b.p.inspect_archive("up1").await.unwrap();
    assert_eq!(
        (i.upload_id.as_str(), i.songs.len(), i.bytes, &i.playlist_name),
        ("up1", 1, raw.len() as f64, &None)
    );
    let s = &i.songs[0];
    assert!(
        s.title == "夜: 歌?"
            && s.has_video
            && s.duration_ms == MS
            && s.problem.is_none()
            && s.duplicate_of.is_none()
            && s.bytes > 900_000.0
    );

    let got = b
        .p
        .import_archive("up1", &[0], OnDuplicate::Skip, Some("friend".into()), &Control::default())
        .await
        .unwrap();
    assert!(got.failed.is_empty() && got.songs[0].2 == Outcome::Added);
    let after = b.p.library().require(ID).unwrap();
    assert!(
        after.added_by.as_deref() == Some("friend")
            && after.play_count == 0
            && after.last_played_at.is_none()
            && after.added_at > 1e12
    );
    let same = Song {
        added_at: before.added_at,
        added_by: before.added_by.clone(),
        play_count: 7,
        last_played_at: Some(5.0),
        ..(*after).clone()
    };
    assert_eq!(same, *before);
    let dirs = [a.p.library().dir(ID).unwrap(), b.p.library().dir(ID).unwrap()];
    for f in
        ["original.flac", "instrumental.flac", "vocals.flac", "video.mp4", "cover.jpg", CHART, F0]
    {
        assert_eq!(fs::read(dirs[0].join(f)).unwrap(), fs::read(dirs[1].join(f)).unwrap(), "{f}")
    }
    assert!(!dirs[1].join("work").exists() && b.p.library().check(&[]).is_empty() && tidy_root(&b));
    assert!(b.events().iter().any(|e| matches!(e, PipelineEvent::SongUpdated(s) if s.id == ID)));
    // And after a restart.
    b.restart().await;
    assert_eq!(b.p.library().get(ID).unwrap(), after);

    // Recognising again keeps the lyrics, because their source is not in the archive.
    let j = b.p.reprocess(ID, &[Stage::Transcribe], None).unwrap();
    assert_eq!(b.end(&j.id).await.error, None);
    assert_eq!(b.p.library().chart(ID).unwrap().lines[0].tokens[0].text, "夜");
}

#[tokio::test]
async fn leaves_out_what_was_not_asked_for() {
    let (a, b) = (Rig::new(), Rig::new());
    full(a.p.library(), ID, "T");
    let f = a.dir.path().join("x.kara");
    let small = ExportOptions { video: false, original: false, ..opts(&[ID]) };
    save(&a.p, &small, None, &f);
    let got = import(&b, &f, OnDuplicate::Skip).await.unwrap();
    let s = &got.songs[0].1;
    assert!(
        s.video.is_none()
            && !s.readiness.video
            && !s.stems.contains_key("original")
            && s.readiness.playable
            && s.readiness.stems
    );
    assert!(!b.p.library().dir(ID).unwrap().join("original.flac").exists());
    // A song without stems needs its original.
    a.p.library().update(ID, |s| s.stems.retain(|k, _| k == "original")).unwrap();
    save(&a.p, &small, None, &f);
    let b = Rig::new();
    let s = import(&b, &f, OnDuplicate::Skip).await.unwrap().songs[0].1.clone();
    assert!(s.readiness.playable && !s.readiness.stems);
}

#[tokio::test]
async fn several_songs_and_duplicates() {
    let (a, b) = (Rig::new(), Rig::new());
    let lib = a.p.library();
    for (id, t) in [("x1", "One"), ("x2", "Two"), ("x3", "Three")] {
        full(lib, id, t);
    }
    lib.insert(song("unfinished")).unwrap();
    let f = a.dir.path().join("list.kara");
    let e = save(
        &a.p,
        &opts(&["x1", "x2", "missing", "x2", "unfinished", "x3"]),
        Some("Friday / 1"),
        &f,
    );
    assert_eq!(e.file_name, "Friday 1.kara");
    assert_eq!(
        e.skipped.iter().map(|s| (s.0.as_str(), s.1.code)).collect::<Vec<_>>(),
        [("missing", ErrorCode::NotFound), ("unfinished", ErrorCode::Conflict)]
    );

    let got =
        b.p.import_archive_file(&f, &[2, 0], OnDuplicate::Skip, None, &Control::default())
            .await
            .unwrap();
    assert_eq!(
        got.songs.iter().map(|s| (s.0, s.1.title.as_str())).collect::<Vec<_>>(),
        [(0, "One"), (2, "Three")]
    );
    assert!(
        got.songs.iter().all(|s| uuid::Uuid::parse_str(&s.1.id).is_ok()),
        "foreign ids are replaced"
    );
    // The first of the archive comes first in the library.
    assert_eq!(b.p.library().list()[0].title, "One");
    let one = got.songs[0].1.id.clone();
    let i = inspect(b.p.library(), &f, "u").await.unwrap();
    assert_eq!(i.playlist_name.as_deref(), Some("Friday / 1"));
    assert_eq!(
        i.songs.iter().map(|s| s.duplicate_of.is_some()).collect::<Vec<_>>(),
        [true, false, true]
    );

    let got = import(&b, &f, OnDuplicate::Skip).await.unwrap();
    assert_eq!(
        got.songs.iter().map(|s| s.2).collect::<Vec<_>>(),
        [Outcome::Existing, Outcome::Added, Outcome::Existing]
    );
    assert_eq!(got.songs[0].1.id, one);

    // Replacing keeps the id and the history.
    b.p.library()
        .update(&one, |s| {
            s.album = Some("mine".into());
            s.play_count = 3
        })
        .unwrap();
    let got =
        b.p.import_archive_file(&f, &[0], OnDuplicate::Replace, None, &Control::default())
            .await
            .unwrap();
    let s = b.p.library().require(&one).unwrap();
    assert_eq!(
        (
            got.songs[0].2,
            s.album.as_deref(),
            s.play_count,
            b.p.library().chart(&one).unwrap().song_id == one
        ),
        (Outcome::Replaced, None, 3, true)
    );
    let got =
        b.p.import_archive_file(&f, &[0], OnDuplicate::KeepBoth, None, &Control::default())
            .await
            .unwrap();
    assert!(got.songs[0].1.id != one && b.p.library().list().len() == 4 && tidy_root(&b));

    // Not while the song is being worked on.
    b.script.on("melody", Act::Block);
    let j = b.p.reprocess(&one, &[Stage::Melody], None).unwrap();
    b.called("melody", 1).await;
    let got =
        b.p.import_archive_file(&f, &[0], OnDuplicate::Replace, None, &Control::default())
            .await
            .unwrap();
    // Two copies exist now; whichever is found first, the busy one must stay.
    assert!(
        got.failed.iter().all(|e| e.1.code == ErrorCode::Conflict)
            && b.p.library().get(&one).is_some()
    );
    b.script.release();
    b.end(&j.id).await;
}

#[tokio::test]
async fn cancelling_and_media_checks() {
    let (a, b) = (Rig::new(), Rig::new());
    full(a.p.library(), "x1", "One");
    full(a.p.library(), "x2", "Two");
    let f = a.dir.path().join("x.kara");
    save(&a.p, &opts(&["x1", "x2"]), None, &f);
    let cancel = CancellationToken::new();
    let c = cancel.clone();
    let ctl = Control {
        cancel,
        progress: Arc::new(move |v| {
            if v > 0.5 {
                c.cancel()
            }
        }),
    };
    assert!(
        b.p.import_archive_file(&f, &[], OnDuplicate::Skip, None, &ctl)
            .await
            .unwrap_err()
            .is_cancelled()
    );
    assert!(b.p.library().list().is_empty() && tidy_root(&b));
    // One song does not hold its promise; the other one is still welcome.
    b.script.on("check", Act::Fail(|| PipelineError::invalid("not a video")));
    let got = import(&b, &f, OnDuplicate::Skip).await.unwrap();
    assert_eq!((got.songs.len(), got.failed.len(), got.failed[0].0), (1, 1, 0));
    assert!(tidy_root(&b));
    let ctl = Control { progress: Arc::new(|_| {}), cancel: CancellationToken::new() };
    ctl.cancel.cancel();
    assert!(a.p.export(&opts(&["x1"]), None, &ctl).is_err_and(|e| e.is_cancelled()));
}

/// Changes the entries of a good archive and packs them again with another program's writer.
fn repack(from: &Path, to: &Path, f: impl FnOnce(&mut Vec<(String, Vec<u8>)>)) {
    let mut z = ZipArchive::new(File::open(from).unwrap()).unwrap();
    let mut all: Vec<(String, Vec<u8>)> = (0..z.len())
        .map(|i| {
            let mut e = z.by_index(i).unwrap();
            let mut b = vec![];
            e.read_to_end(&mut b).unwrap();
            (e.name().unwrap().into_owned(), b)
        })
        .collect();
    f(&mut all);
    let mut w = ZipWriter::new(File::create(to).unwrap());
    for (n, b) in all {
        w.start_file(n, SimpleFileOptions::default()).unwrap();
        w.write_all(&b).unwrap()
    }
    w.finish().unwrap();
}
/// Replaces a file, with a manifest that agrees.
fn swap(all: &mut Vec<(String, Vec<u8>)>, name: &str, to: &str, body: Vec<u8>) {
    let mut m: Manifest = serde_json::from_slice(&all[0].1).unwrap();
    m.songs[0].files.retain(|f| f.name != name);
    m.songs[0].files.push(ListedFile {
        name: to.into(),
        bytes: body.len() as u64,
        sha256: kara_media::net::hex(&Sha256::digest(&body)),
    });
    all[0].1 = serde_json::to_vec(&m).unwrap();
    all.retain(|f| f.0 != entry_name(0, name));
    all.push((format!("songs/0/{to}"), body));
}
fn json(all: &[(String, Vec<u8>)], name: &str) -> serde_json::Value {
    serde_json::from_slice(&all.iter().find(|f| f.0 == entry_name(0, name)).unwrap().1).unwrap()
}

#[tokio::test]
async fn hostile_and_broken_archives_change_nothing() {
    let (a, b) = (Rig::new(), Rig::new());
    full(a.p.library(), ID, "T");
    let good = a.dir.path().join("good.kara");
    save(&a.p, &opts(&[ID]), None, &good);
    let bad = a.dir.path().join("bad.kara");
    type Files = Vec<(String, Vec<u8>)>;
    type Case = (&'static str, Box<dyn FnOnce(&mut Files)>);
    let edit = |name: &'static str, f: fn(&mut serde_json::Value)| -> Box<dyn FnOnce(&mut Files)> {
        Box::new(move |all| {
            let mut v = json(all, name);
            f(&mut v);
            swap(all, name, name, serde_json::to_vec(&v).unwrap())
        })
    };
    let cases: Vec<Case> = vec![
        ("path traversal", Box::new(|a| swap(a, "cover.jpg", "../../evil.jpg", b"x".to_vec()))),
        ("absolute path", Box::new(|a| swap(a, "cover.jpg", "C:\\evil.jpg", b"x".to_vec()))),
        ("alternate stream", Box::new(|a| swap(a, "cover.jpg", "cover.jpg:evil", b"x".to_vec()))),
        ("program", Box::new(|a| swap(a, "cover.jpg", "run.exe", b"MZ".to_vec()))),
        (
            "entry that is not listed",
            Box::new(|a| a.push(("songs/0/../../evil.txt".into(), b"x".to_vec()))),
        ),
        ("entry outside", Box::new(|a| a.push(("evil.txt".into(), b"x".to_vec())))),
        ("bomb", Box::new(|a| swap(a, "video.mp4", "video.mp4", vec![0; 40 << 20]))),
        (
            "changed content",
            Box::new(|a| {
                let f = a.iter_mut().find(|f| f.0.ends_with("vocals.flac")).unwrap();
                f.1[5000] ^= 1
            }),
        ),
        ("file missing", Box::new(|a| a.retain(|f| !f.0.ends_with("vocals.flac")))),
        (
            "no manifest",
            Box::new(|a| {
                a.remove(0);
            }),
        ),
        ("not audio", Box::new(|a| swap(a, "vocals.flac", "vocals.flac", b"<html>".to_vec()))),
        (
            "not a picture",
            Box::new(|a| swap(a, "cover.jpg", "cover.jpg", b"<svg onload=x>".to_vec())),
        ),
        (
            "other length",
            Box::new(|a| {
                let mut f = flac(1);
                f[23] ^= 4;
                swap(a, "vocals.flac", "vocals.flac", f)
            }),
        ),
        (
            "stem elsewhere",
            edit(SONG, |v| v["stems"]["vocals"]["path"] = "../../other/original.flac".into()),
        ),
        (
            "unknown stem",
            edit(SONG, |v| {
                let x = v["stems"]["vocals"].clone();
                v["stems"]["../x"] = x
            }),
        ),
        ("endless song", edit(SONG, |v| v["duration_ms"] = 4_000_000_000u32.into())),
        ("bad chart", edit(CHART, |v| v["notes"][0]["token"] = 99.into())),
        ("chart is no chart", edit(CHART, |v| *v = serde_json::json!([]))),
        ("no version", edit(SONG, |v| v["version"] = 0.into())),
        ("longer than an import may be", edit(SONG, |v| v["duration_ms"] = 1_900_000u32.into())),
        // Not packed too well, so only the limit for this file catches it.
        ("huge description", edit(SONG, |v| v["tags"] = noise(1 << 20).into())),
        ("huge chart", edit(CHART, |v| v["x"] = noise(8 << 20).into())),
        ("bad pitch", edit(F0, |v| v["hop_ms"] = 0.into())),
    ];
    for (name, f) in cases {
        repack(&good, &bad, f);
        let r = import(&b, &bad, OnDuplicate::Skip).await;
        let e = match r {
            Err(e) => e,
            Ok(mut o) => {
                assert!(o.songs.is_empty(), "{name} was imported");
                o.failed.remove(0).1
            }
        };
        assert_eq!(e.code, ErrorCode::InvalidInput, "{name}: {e}");
        assert!(b.p.library().list().is_empty() && tidy_root(&b), "{name}");
        assert!(!b.dir.path().join("evil.jpg").exists() && !b.dir.path().join("evil.txt").exists());
    }
    // Packed again without changes, it is fine.
    repack(&good, &bad, |_| {});
    assert_eq!(import(&b, &bad, OnDuplicate::Skip).await.unwrap().songs.len(), 1);

    // Newer versions are named as such.
    let b = Rig::new();
    repack(&good, &bad, |a| a[0].1 = br#"{"format":2,"songs":"different"}"#.to_vec());
    assert_eq!(
        import(&b, &bad, OnDuplicate::Skip).await.unwrap_err().code,
        ErrorCode::UnsupportedFormat
    );
    repack(&good, &bad, edit(SONG, |v| v["version"] = 99.into()));
    assert_eq!(
        inspect(b.p.library(), &bad, "u").await.unwrap().songs[0].problem.as_deref(),
        Some("too_new")
    );
    // Values that end up in the interface are cleaned.
    repack(
        &good,
        &bad,
        edit(SONG, |v| {
            v["color"] = "red;background:url(x)".into();
            v["source"]["url"] = "javascript:alert(1)".into();
            v["title"] = "a\u{0}b".into();
            v["bpm"] = (-1).into();
            v["readiness"]["video"] = false.into()
        }),
    );
    let s = import(&b, &bad, OnDuplicate::Skip).await.unwrap().songs[0].1.clone();
    assert!(
        s.color.is_none()
            && s.source.url.is_none()
            && s.title == "ab"
            && s.bpm.is_none()
            && s.readiness.video
    );
}

/// Text that hardly shrinks.
fn noise(n: usize) -> String {
    let mut x = 7u32;
    (0..n)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            char::from(b'a' + (x % 26) as u8)
        })
        .collect()
}

#[tokio::test]
async fn archives_are_read_one_at_a_time() {
    let (a, b) = (Rig::new(), Rig::new());
    full(a.p.library(), ID, "T");
    let f = a.dir.path().join("x.kara");
    save(&a.p, &opts(&[ID]), None, &f);
    // The first import has to look into the audio file for a while.
    b.script.on("check", Act::Block);
    let (p, g) = (b.p.clone(), f.clone());
    let first = tokio::spawn(async move {
        p.import_archive_file(&g, &[], OnDuplicate::Skip, None, &Control::default()).await
    });
    b.called("check", 1).await;
    let (lib, g) = (b.p.library().clone(), f.clone());
    let look = tokio::spawn(async move { inspect(&lib, &g, "u").await });
    let ctl = Control::default();
    let (p, g, c) = (b.p.clone(), f.clone(), ctl.clone());
    let second =
        tokio::spawn(
            async move { p.import_archive_file(&g, &[], OnDuplicate::Skip, None, &c).await },
        );
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!look.is_finished() && !second.is_finished() && b.script.count("check") == 1);
    // Waiting can be given up.
    ctl.cancel.cancel();
    assert!(second.await.unwrap().is_err_and(|e| e.is_cancelled()));
    b.script.release();
    assert_eq!(first.await.unwrap().unwrap().songs.len(), 1);
    assert_eq!(look.await.unwrap().unwrap().songs.len(), 1);
}

#[test]
fn waiting_for_an_archive_does_not_occupy_a_thread() {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .max_blocking_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let d = tempfile::tempdir().unwrap();
    let lib = Library::open(d.path()).unwrap();
    rt.block_on(async {
        let turn = lib.archives.clone().acquire_owned().await.unwrap();
        let waiting: Vec<_> = (0..5)
            .map(|_| {
                let l = lib.clone();
                tokio::spawn(async move { inspect(&l, Path::new("missing"), "u").await })
            })
            .collect();
        tokio::time::sleep(Duration::from_millis(100)).await;
        tokio::time::timeout(Duration::from_secs(5), tokio::task::spawn_blocking(|| ()))
            .await
            .expect("the only thread is free")
            .unwrap();
        assert!(waiting.iter().all(|w| !w.is_finished()));
        drop(turn);
        for w in waiting {
            assert!(w.await.unwrap().is_err())
        }
    });
}

#[tokio::test]
async fn truncated_or_damaged_anywhere() {
    let (a, b) = (Rig::new(), Rig::new());
    full(a.p.library(), ID, "T");
    let f = a.dir.path().join("x.kara");
    save(&a.p, &opts(&[ID]), None, &f);
    let all = fs::read(&f).unwrap();
    for n in [0, 3, 21, all.len() / 2, all.len() - 23, all.len() - 1] {
        fs::write(&f, &all[..n]).unwrap();
        assert!(inspect(b.p.library(), &f, "u").await.is_err(), "{n} bytes");
    }
    // Any flipped bit is noticed or harmless, and never a crash.
    let mut state = 7u64;
    for _ in 0..60 {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let mut x = all.clone();
        // Half of them in the directory at the end, where the structure is.
        let at = if state & 1 == 0 {
            (state >> 8) as usize % x.len()
        } else {
            x.len() - 1 - (state >> 8) as usize % 1200
        };
        x[at] ^= 1 << (state >> 4 & 7);
        fs::write(&f, &x).unwrap();
        if let Ok(got) = import(&b, &f, OnDuplicate::Skip).await {
            for (_, s, _) in got.songs {
                assert_eq!(
                    fs::read(b.p.library().stem(&s, StemKind::Vocals).unwrap()).unwrap(),
                    flac(2)
                );
                b.p.library().delete(&s.id).unwrap()
            }
        }
        assert!(tidy_root(&b));
    }
}

#[test]
fn overlapping_entries_are_refused() {
    // Two names for the same stored data.
    let e = |n: &str| {
        Entry::new(n.into(), crc32fast::hash(b"data"), Body::Bytes(b"data".to_vec())).unwrap()
    };
    let (seg, _) = layout(vec![e("a"), e("b")]);
    let mut raw: Vec<u8> = seg
        .into_iter()
        .flat_map(|s| match s.source {
            Source::Bytes(b) => b,
            _ => unreachable!(),
        })
        .collect();
    let second = raw.windows(4).rposition(|w| w == b"PK\x01\x02").unwrap();
    raw[second + 42..second + 46].fill(0);
    assert!(Archive::open(Cursor::new(raw)).is_err());
}

#[test]
fn ranges_are_parts_of_the_whole() {
    let d = tempfile::tempdir().unwrap();
    let lib = Library::open(d.path().join("lib")).unwrap();
    full(&lib, ID, "T");
    let e = Arc::new(export(&lib, &opts(&[ID]), None, &Control::default()).unwrap());
    let mut all = vec![];
    e.reader().read_to_end(&mut all).unwrap();
    assert_eq!(all.len() as u64, e.len());
    let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
    for (a, b) in [(0, 10), (5, 700_123), (299_990, 300_100), (all.len() - 7, all.len())] {
        use futures_util::TryStreamExt;
        let got: Vec<Vec<u8>> = rt.block_on(e.stream(a as u64, b as u64).try_collect()).unwrap();
        assert!(got.concat() == all[a..b], "{a}-{b}");
    }
    // Not a mix of old and new content.
    fs::write(lib.dir(ID).unwrap().join("vocals.flac"), "other").unwrap();
    assert!(e.reader().read_to_end(&mut vec![]).is_err());
    assert!(
        e.save(&d.path().join("y.kara"), &Control::default()).is_err()
            && !d.path().join("y.kara.part").exists()
    );
}

#[test]
fn archives_beyond_four_gigabytes() {
    // The large file is simulated, so nothing is written to disk.
    let big = (4u64 << 30) + 12_345;
    let zeros = Body::Zeros(big);
    let (crc, _) = zeros.sums(&Control::default(), &mut |_| {}).unwrap();
    let text = b"after the large one".to_vec();
    let entries = vec![
        Entry::new("small".into(), crc32fast::hash(b"x"), Body::Bytes(b"x".to_vec())).unwrap(),
        Entry::new("big".into(), crc, zeros).unwrap(),
        Entry::new("last".into(), crc32fast::hash(&text), Body::Bytes(text.clone())).unwrap(),
    ];
    let (segments, len) = layout(entries);
    let e = Arc::new(Export { segments, len, file_name: String::new(), skipped: vec![] });
    let mut z = ZipArchive::new(e.reader()).unwrap();
    assert_eq!(z.by_index_raw(1).unwrap().size(), big);
    let mut got = vec![];
    z.by_name("last").unwrap().read_to_end(&mut got).unwrap();
    assert_eq!(got, text);
    // Reads to the end, which compares the checksum.
    assert_eq!(io::copy(&mut z.by_name("big").unwrap(), &mut io::sink()).unwrap(), big);
    assert!(!z.has_overlapping_entries().unwrap());
}

#[test]
fn many_entries_need_the_large_directory() {
    let (segments, len) = layout(
        (0..70_000).map(|i| Entry::new(i.to_string(), 0, Body::Bytes(vec![])).unwrap()).collect(),
    );
    let e = Arc::new(Export { segments, len, file_name: String::new(), skipped: vec![] });
    assert_eq!(ZipArchive::new(io::BufReader::new(e.reader())).unwrap().len(), 70_000);
}

/// Counts what is read.
struct Counted(ExportReader, u64);
impl Read for Counted {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        let n = self.0.read(b)?;
        self.1 += n as u64;
        Ok(n)
    }
}
impl Seek for Counted {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.0.seek(to)
    }
}

#[test]
fn too_many_files_are_refused_before_reading_them() {
    let make = |names: Vec<String>| {
        let (segments, len) = layout(
            names.into_iter().map(|n| Entry::new(n, 0, Body::Bytes(vec![])).unwrap()).collect(),
        );
        Counted(
            Arc::new(Export { segments, len, file_name: String::new(), skipped: vec![] }).reader(),
            0,
        )
    };
    let numbers = |n: u64| (0..n).map(|i| i.to_string()).collect::<Vec<_>>();
    // Both forms of the record, and few files with endless names.
    for names in [
        numbers(MAX_ENTRIES + 1),
        numbers(70_000),
        (0..200).map(|i| format!("{i:050000}")).collect(),
    ] {
        let mut r = make(names);
        let e = check_end(&mut r).unwrap_err();
        assert!(e.message.contains("too many files") && r.1 < 200, "{e}, {} bytes", r.1);
        // This is what importing calls.
        assert!(Archive::open(r).err().unwrap().message.contains("too many files"));
    }
    check_end(&mut make(numbers(MAX_ENTRIES))).unwrap();
}

#[tokio::test]
async fn only_the_last_end_record_counts() {
    let a = Rig::new();
    full(a.p.library(), ID, "T");
    let f = a.dir.path().join("x.kara");
    save(&a.p, &opts(&[ID]), None, &f);
    let good = fs::read(&f).unwrap();
    let open = |b: &[u8]| Archive::open(io::Cursor::new(b)).map(|_| ());
    open(&good).unwrap();
    let end = good.len() - 22;
    let patched = |at: usize, v: &[u8]| {
        let mut b = good.clone();
        b[end + at..end + at + v.len()].copy_from_slice(v);
        b
    };
    // A second record that leads nowhere must not send the reader back to the first one.
    let mut empty = [0; 22];
    empty[..4].copy_from_slice(b"PK\x05\x06");
    let mut wrong = good[end..].to_vec();
    wrong[8..12].copy_from_slice(&[9, 0, 9, 0]);
    for (name, b) in [
        ("record after the record", [&good, wrong.as_slice()].concat()),
        ("empty record after the record", [&good, empty.as_slice()].concat()),
        ("something after the record", [&good, b"x".as_slice()].concat()),
        ("comment with a record", [&patched(20, &[22, 0]), empty.as_slice()].concat()),
        ("something in front", [b"MZ", good.as_slice()].concat()),
        ("fewer files than there are bytes for", patched(8, &[1, 0, 2, 0])),
        ("more files than there are bytes for", patched(8, &[0, 100, 0, 100])),
        ("table of contents elsewhere", patched(16, &[0; 4])),
        ("64-bit form that is missing", patched(8, &[0xff; 4])),
    ] {
        assert_eq!(open(&b).unwrap_err().code, ErrorCode::InvalidInput, "{name}")
    }
    // The same archive with the larger record is fine.
    let (n, size, start) = (
        u16::from_le_bytes([good[end + 10], good[end + 11]]),
        &good[end + 12..end + 16],
        &good[end + 16..end + 20],
    );
    let large = |n: u64, record: u64| {
        let mut b = good[..end].to_vec();
        b.extend(b"PK\x06\x06");
        b.extend(44u64.to_le_bytes());
        b.extend([45, 0, 45, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        for _ in 0..2 {
            b.extend(n.to_le_bytes())
        }
        for v in [size, start] {
            b.extend(v);
            b.extend([0; 4])
        }
        b.extend(b"PK\x06\x07\0\0\0\0");
        b.extend(record.to_le_bytes());
        b.extend(1u32.to_le_bytes());
        b.extend(b"PK\x05\x06\0\0\0\0");
        b.extend([0xff; 12]);
        b.extend([0, 0]);
        b
    };
    open(&large(n.into(), end as u64)).unwrap();
    assert!(open(&large(20_000_000, end as u64)).unwrap_err().message.contains("too many files"));
    assert!(open(&large(n.into(), 0)).is_err());
}

#[test]
fn an_interrupted_replacement_is_undone() {
    let d = tempfile::tempdir().unwrap();
    let lib = Library::open(d.path()).unwrap();
    full(&lib, "a", "T");
    full(&lib, "b", "T");
    drop(lib);
    fs::rename(d.path().join("a"), d.path().join(".old-a")).unwrap();
    fs::create_dir(d.path().join(".old-b")).unwrap();
    fs::create_dir(d.path().join(".import-x")).unwrap();
    fs::create_dir(d.path().join(".something else")).unwrap();
    let lib = Library::open(d.path()).unwrap();
    assert_eq!(lib.list().len(), 2);
    assert!(
        !d.path().join(".old-b").exists()
            && !d.path().join(".import-x").exists()
            && d.path().join(".something else").exists()
    );
}

#[test]
fn names_and_sources() {
    assert_eq!(safe_name(" a/b\\c:*?\"<>|  d. "), "a b c d");
    assert_eq!(safe_name("..."), "songs");
    let s = |platform, url: &str| {
        public_source(SourceRef {
            platform,
            url: Some(url.into()),
            external_id: Some("C:\\x".into()),
            uploader: Some("me".into()),
        })
    };
    assert_eq!(s(Platform::Other, "https://h/x?token=1#a").url.as_deref(), Some("https://h/x"));
    assert_eq!(s(Platform::Other, "https://u:p@h/x").url, None);
    assert_eq!(
        s(Platform::Youtube, "https://y/watch?v=1").url.as_deref(),
        Some("https://y/watch?v=1")
    );
    let l = s(Platform::Local, "file:///C:/x");
    assert!(l.url.is_none() && l.uploader.is_none() && l.external_id.is_none());
    // Older versions would refuse the whole archive because of a platform they do not know.
    assert_eq!(s(Platform::Jellyfin, "library://0123456789ab/1"), l);
}

/// Takes back what another computer has made of song `ID` of `r`: other lyrics times and notes.
async fn redone(r: &Rig, edit: impl Fn(&mut Song, &mut Chart), how: Redone) -> Result<Arc<Song>> {
    let other = Rig::new();
    let lib = other.p.library();
    full(lib, ID, "original");
    let mut c = lib.chart(ID).unwrap();
    let s = lib
        .update(ID, |s| {
            (s.video, s.cover, s.lang) = (None, None, Lang::Ja);
            (s.mode, s.quality.origin) = (ImportMode::Full, LyricOrigin::User);
            edit(s, &mut c)
        })
        .unwrap();
    (c.lines[0].start_ms, c.offset_ms) = (111, 0);
    lib.save_chart(&c).unwrap();
    let d = lib.dir(ID).unwrap();
    fs::write(d.join("instrumental.flac"), flac(9)).unwrap();
    lib.update(ID, |x| x.readiness = s.readiness.clone()).unwrap();
    let f = r.dir.path().join("redone.kara");
    save(&other.p, &opts(&[ID]), None, &f);
    r.p.import_redone(&f, how, &Control::default()).await
}
fn how(keep_chart: bool, new_lyrics: bool) -> Redone {
    Redone { song: "mine".into(), keep_chart, new_lyrics }
}
#[tokio::test]
async fn a_song_made_elsewhere_keeps_what_belongs_to_this_library() {
    let r = Rig::new();
    let lib = r.p.library();
    full(lib, "mine", "My title");
    let old = lib
        .update("mine", |s| {
            s.mode = ImportMode::Simple;
            (s.tags, s.duet) = (vec!["party".into()], Some(true));
        })
        .unwrap();
    // Found by a search and never compared, so the other side searches again.
    assert_eq!(r.p.lyrics_to_send("mine").unwrap(), None);
    let user = |c: &mut Chart| c.lines[0].origin = LyricOrigin::User;
    let s = redone(&r, |_, c| user(c), how(false, false)).await.unwrap();
    assert_eq!(
        (s.id.as_str(), s.title.as_str(), s.play_count, s.added_at, &s.tags, s.duet, s.mode),
        ("mine", "My title", 7, old.added_at, &old.tags, Some(true), ImportMode::Full)
    );
    assert_eq!((&s.source, &s.video, &s.cover), (&old.source, &old.video, &old.cover));
    assert_eq!(s.quality.origin, LyricOrigin::User);
    let dir = lib.dir("mine").unwrap();
    assert_eq!(fs::read(dir.join("instrumental.flac")).unwrap(), flac(9));
    assert!(lib.check(&[]).is_empty() && tidy_root(&r) && s.readiness.video);
    let c = lib.chart("mine").unwrap();
    assert_eq!((c.song_id.as_str(), c.lines[0].start_ms, c.offset_ms), ("mine", 111, -80));

    // Now a full song: its lyrics go along, and corrections by hand come back.
    let mut c = lib.chart("mine").unwrap();
    c.lines[0].translations.insert("en".into(), "At night".into());
    c.lines[0].tokens[0].ruby = Some("やぶん".into());
    r.p.save_chart_if(c, None).unwrap();
    let sent = r.p.lyrics_to_send("mine").unwrap().unwrap();
    assert!(sent.starts_with("[00:00.03]夜に") && !sent.contains("night"), "{sent}");
    let other = |_: &mut Song, c: &mut Chart| c.lines[0].id = "x7".into();
    redone(&r, other, how(false, false)).await.unwrap();
    let c = lib.chart("mine").unwrap();
    assert_eq!(c.lines[0].id, "x7");
    assert_eq!(c.lines[0].translations["en"], "At night");
    assert_eq!(c.lines[0].tokens[0].ruby.as_deref(), Some("やぶん"));
    // They still count as chosen by a person the next time.
    assert!(r.p.lyrics_to_send("mine").unwrap().is_some());
}
#[tokio::test]
async fn only_new_voices_leave_the_chart_alone() {
    let r = Rig::new();
    let lib = r.p.library();
    let old = full(lib, "mine", "My title");
    let chart = lib.chart("mine").unwrap();
    let s = redone(&r, |_, c| c.notes.clear(), how(true, false)).await.unwrap();
    assert_eq!(lib.chart("mine").unwrap(), chart);
    assert_eq!((&s.quality, s.lang, s.readiness.melody), (&old.quality, old.lang, true));
    let dir = lib.dir("mine").unwrap();
    assert_eq!(fs::read(dir.join("instrumental.flac")).unwrap(), flac(9));
    assert!(dir.join("work/heard.json").is_file());
    // Another recording, or a song that was deleted meanwhile, changes nothing.
    let long = |s: &mut Song, _: &mut Chart| s.duration_ms += 900;
    lib.update("mine", |s| s.duration_ms -= 900).unwrap();
    assert!(redone(&r, long, how(false, false)).await.is_err());
    lib.delete("mine").unwrap();
    let e = redone(&r, |_, _| {}, how(false, false)).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::NotFound);
    assert!(tidy_root(&r));
}
