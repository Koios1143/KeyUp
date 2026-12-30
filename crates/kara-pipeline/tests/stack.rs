//! The real media and lyrics crates with a synthesised recording and no models. Needs ffmpeg on
//! PATH.

use kara_core::*;
use kara_pipeline::Stack;
use std::{path::Path, process::Command, time::Duration};

fn ffmpeg(args: &[&str], out: &Path) -> bool {
    Command::new("ffmpeg")
        .args(["-v", "error", "-y"])
        .args(args)
        .arg(out)
        .status()
        .is_ok_and(|s| s.success())
}

#[tokio::test]
async fn imports_a_file_into_the_chosen_library() {
    let d = tempfile::tempdir().unwrap();
    let f = d.path().join("clip.mp4");
    if !ffmpeg(
        &[
            "-f",
            "lavfi",
            "-i",
            "sine=f=220:d=20",
            "-f",
            "lavfi",
            "-i",
            "testsrc=s=320x180:r=15:d=20",
            "-map",
            "0",
            "-map",
            "1",
            "-pix_fmt",
            "yuv420p",
            "-metadata",
            "title=Synth",
            "-metadata",
            "artist=Tester",
        ],
        &f,
    ) {
        return eprintln!("skipped: ffmpeg is not available");
    }
    std::fs::write(
        d.path().join("clip.lrc"),
        "[00:02.00]hello my world\n[00:08.00]sing with me now\n[00:14.00]hello again\n",
    )
    .unwrap();
    let chosen = d.path().join("elsewhere/songs");
    let mut s =
        AppSettings::for_scenario(Scenario::Personal, chosen.to_string_lossy().into_owned());
    s.models.tier = ModelTier::Off;
    s.import.lyric_providers.clear();
    let stack = Stack::open(&d.path().join("data"), &d.path().join("models"), &s).await.unwrap();
    let p = &stack.pipeline;
    assert_eq!(p.library().root(), chosen);
    let req = ImportRequest {
        source: ImportSource::File { path: f.to_string_lossy().into_owned() },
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
    let id = p.submit(req, None).unwrap().id;
    let job = tokio::time::timeout(Duration::from_secs(90), async {
        loop {
            let j = p.get(&id).unwrap();
            if j.finished_at.is_some() {
                return j;
            }
            tokio::time::sleep(Duration::from_millis(50)).await
        }
    })
    .await
    .unwrap();
    assert_eq!((job.state, &job.error), (JobState::Done, &None));
    let song = p.library().require(&job.song_id.unwrap()).unwrap();
    assert_eq!((song.title.as_str(), song.artist.as_str()), ("Synth", "Tester"));
    assert!(
        song.readiness.playable
            && song.readiness.video
            && song.readiness.timing
            && !song.readiness.stems
    );
    assert!(song.duration_ms.abs_diff(20_000) < 100 && song.source.url.is_none());
    assert!(
        chosen.join(&song.id).join("song.json").is_file()
            && !d.path().join("data/library").exists()
    );
    let c = p.library().chart(&song.id).unwrap();
    assert_eq!(c.lines.iter().map(|l| l.start_ms).collect::<Vec<_>>(), [2000, 8000, 14000]);
    assert!(p.library().check(&[]).is_empty());
    stack.shutdown().await;
}
