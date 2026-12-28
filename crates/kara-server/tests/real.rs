//! With the real importer: upload synthesized audio → decode → playable. No model downloads and no
//! network.
mod common;
use common::*;
use kara_core::{ModelTier, Role};
use kara_server::{ServerConfig, demo, util::write_atomic};
use reqwest::Method;
use serde_json::{Value, json};
use std::time::Duration;

/// It must end whether stuck or failed: the server still has background threads, and waiting for
/// all of them to stop would hang the whole test suite here.
#[test]
fn upload_becomes_a_playable_song() {
    let rt =
        tokio::runtime::Builder::new_multi_thread().worker_threads(4).enable_all().build().unwrap();
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        rt.block_on(async { tokio::time::timeout(Duration::from_secs(300), whole_way()).await })
    }));
    rt.shutdown_timeout(Duration::from_secs(5));
    match r {
        Ok(r) => r.expect("no end after five minutes"),
        Err(e) => std::panic::resume_unwind(e),
    }
}
async fn whole_way() {
    if std::process::Command::new("ffmpeg").arg("-version").output().is_err() {
        eprintln!("skipped: ffmpeg is not installed");
        return;
    }
    let dir = temp();
    let media = dir.join("media");
    std::fs::create_dir_all(&media).unwrap();
    let c = demo::synth::compose(&demo::songs::SONGS[0], "x", 1);
    demo::synth::render(&c, &media).unwrap();
    let mut s = demo::settings(dir.join("library").to_string_lossy().into(), false);
    s.models.tier = ModelTier::Off;
    s.party.autoplay = false;
    s.audio.engine = kara_core::AudioEngine::Browser;
    write_atomic(&dir.join("settings.json"), serde_json::to_string(&s).unwrap().as_bytes())
        .unwrap();
    let mut cfg = ServerConfig::new(&dir);
    (cfg.port, cfg.https_port, cfg.mdns) = (Some(0), Some(0), false);
    let handle = kara_server::run(cfg).await.unwrap();
    let port = handle.addr().unwrap().port();
    let s = Server {
        handle: Some(handle),
        base: format!("http://localhost:{port}/api/v1"),
        port,
        dir: dir.clone(),
        http: reqwest::Client::builder().no_proxy().build().unwrap(),
    };
    let (t, _) = s.account("U", Role::Member).await;
    let (owner, _) = s.owner().await;
    assert!(!s.get("/models", Some(&t)).await.1.as_array().unwrap().is_empty());
    assert!(s.get("/hardware", Some(&owner)).await.1["cores"].as_u64().unwrap() > 0);
    // This tier does not use Python, so reinstalling must say so clearly and not pretend to start.
    assert_eq!(
        s.post("/models/python-env/repair", Some(&owner), json!({})).await.1["code"],
        "feature_disabled"
    );

    let form = reqwest::multipart::Form::new().part(
        "file",
        reqwest::multipart::Part::bytes(std::fs::read(media.join("original.flac")).unwrap())
            .file_name("測試歌曲.flac"),
    );
    let (st, up) = send(s.req(Method::POST, "/uploads").bearer_auth(&t).multipart(form)).await;
    assert_eq!(st, 201, "{up}");
    phone_video_as_background(&s, &owner, &media).await;
    let mut w = s.ws(json!({"kind": "stage"})).await;
    let lyrics = "[00:04.00]第一句測試歌詞\n[00:08.00]第二句測試歌詞\n";
    let (st, job) = s.post("/imports", Some(&t), json!({"source": {"type": "upload", "upload_id": up["upload_id"]}, "title": "我的測試", "artist": "測試歌手", "lang": "zh", "keep_video": false, "lyrics": lyrics, "enqueue_room": "local"})).await;
    assert_eq!(st, 202, "{job}");
    let r = w
        .room("queued as soon as it can be played", |r| {
            r["queue"].as_array().unwrap().len() == 1 && r["queue"][0]["job_id"].is_null()
        })
        .await;
    let id = r["queue"][0]["song"]["id"].as_str().unwrap().to_string();
    let path = format!("/imports/{}", job["id"].as_str().unwrap());
    let mut last = Value::Null;
    for _ in 0..240 {
        last = s.get(&path, Some(&t)).await.1;
        if ["done", "failed"].contains(&last["state"].as_str().unwrap()) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    println!("{last:#}");
    let song = s.get(&format!("/songs/{id}"), Some(&t)).await.1;
    println!("{song:#}");
    assert_eq!(
        (&song["title"], &song["artist"], &song["readiness"]["playable"]),
        (&json!("我的測試"), &json!("測試歌手"), &json!(true))
    );
    assert!((song["duration_ms"].as_f64().unwrap() - c.duration_ms as f64).abs() < 100.0);
    let file = s
        .req(
            Method::GET,
            &format!("/songs/{id}/files/{}", song["stems"]["original"]["path"].as_str().unwrap()),
        )
        .bearer_auth(&t)
        .header("range", "bytes=0-3")
        .send()
        .await
        .unwrap();
    assert_eq!(
        (file.status().as_u16(), file.bytes().await.unwrap().as_ref()),
        (206, b"fLaC".as_slice())
    );
    // The importer and the editor write the same file, and both see the changes
    assert_eq!(
        s.call(Method::PATCH, &format!("/songs/{id}"), Some(&t), json!({"title": "改過的標題"}))
            .await
            .1["title"],
        "改過的標題"
    );
    let (st, mut chart) = s.get(&format!("/songs/{id}/chart"), Some(&t)).await;
    assert_eq!(st, 200, "{chart}");
    for f in ["lrc", "elrc", "ass", "ttml", "srt"] {
        let (st, b) = s.get(&format!("/songs/{id}/export?format={f}"), Some(&t)).await;
        assert!(st == 200 && b.to_string().contains("測試"), "{f}: {b}");
    }
    chart["lines"][1]["part"] = json!("b");
    let (st, b) = s.call(Method::PUT, &format!("/songs/{id}/chart"), Some(&t), chart).await;
    assert_eq!(st, 200, "{b}");
    assert_eq!(s.get(&format!("/songs/{id}/chart"), Some(&t)).await.1["lines"][1]["part"], "b");
    // Changing lyrics checks the version too: no job is created with an old version
    let old = s
        .req(Method::GET, &format!("/songs/{id}/chart"))
        .bearer_auth(&t)
        .send()
        .await
        .unwrap()
        .headers()["etag"]
        .clone();
    let mut chart = s.get(&format!("/songs/{id}/chart"), Some(&t)).await.1;
    chart["lines"][0]["part"] = json!("b");
    assert_eq!(
        s.call(Method::PUT, &format!("/songs/{id}/chart"), Some(&t), chart.clone()).await.0,
        200
    );
    let jobs = s.get("/imports", Some(&t)).await.1.as_array().unwrap().len();
    let (st, b) = send(
        s.req(Method::POST, &format!("/songs/{id}/lyrics/apply"))
            .bearer_auth(&t)
            .header("if-match", &old)
            .json(&json!({"text": lyrics})),
    )
    .await;
    assert!(st == 409 && b["code"] == "conflict", "{st} {b}");
    assert_eq!(s.get("/imports", Some(&t)).await.1.as_array().unwrap().len(), jobs);
    // The importer handles conflicts: an old version is blocked, while the current one is written
    // and the new version returned
    let l = &chart["lines"][0];
    std::fs::write(dir.join("library").join(&id).join("conflicts.json"), json!([{"id": "c1", "line_id": l["id"], "start_ms": l["start_ms"], "end_ms": l["end_ms"], "source_text": "第一句", "heard_text": "第二句", "use_heard": false, "confidence": 0.5, "resolved": false}]).to_string()).unwrap();
    let now = s
        .req(Method::GET, &format!("/songs/{id}/chart"))
        .bearer_auth(&t)
        .send()
        .await
        .unwrap()
        .headers()["etag"]
        .clone();
    let resolve = |v| {
        s.req(Method::POST, &format!("/songs/{id}/conflicts/c1"))
            .bearer_auth(&t)
            .header("if-match", v)
            .json(&json!({"use_heard": true}))
            .send()
    };
    assert_eq!(resolve(old).await.unwrap().status(), 409);
    let r = resolve(now.clone()).await.unwrap();
    assert_eq!(r.status(), 200);
    let r = r.headers()["etag"].clone();
    assert_ne!(r, now);
    let g = s.req(Method::GET, &format!("/songs/{id}/chart")).bearer_auth(&t).send().await.unwrap();
    assert_eq!(g.headers()["etag"], r);
    let first: String = g.json::<Value>().await.unwrap()["lines"][0]["tokens"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x["text"].as_str().unwrap())
        .collect();
    assert_eq!(first, "第二句測試歌詞");
    archive_round_trip(&s, &t, &id).await;
    fix_lyrics(&s, &t, &id, job["id"].as_str().unwrap(), &mut w).await;
    let on_disk: Value = serde_json::from_slice(
        &std::fs::read(dir.join("library").join(&id).join("song.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(on_disk["title"], "改過的標題");
    assert_eq!(s.call(Method::DELETE, &format!("/songs/{id}"), Some(&t), Value::Null).await.0, 204);
    assert!(!dir.join("library").join(&id).join("song.json").exists());
    // After the library folder changes, the importer changes with it
    let other = dir.join("second");
    let (st, v) =
        s.call(Method::PATCH, "/settings", Some(&owner), json!({"library_path": other})).await;
    assert_eq!(st, 200, "{v}");
    tokio::time::sleep(Duration::from_millis(500)).await;
    let form = reqwest::multipart::Form::new().part(
        "file",
        reqwest::multipart::Part::bytes(std::fs::read(media.join("original.flac")).unwrap())
            .file_name("第二首.flac"),
    );
    let up = send(s.req(Method::POST, "/uploads").bearer_auth(&t).multipart(form)).await.1;
    let (st, job) = s.post("/imports", Some(&t), json!({"source": {"type": "upload", "upload_id": up["upload_id"]}, "title": "第二首", "keep_video": false, "lyrics": lyrics, "lang": "zh"})).await;
    assert_eq!(st, 202, "{job}");
    let path = format!("/imports/{}", job["id"].as_str().unwrap());
    for _ in 0..240 {
        last = s.get(&path, Some(&t)).await.1;
        if ["done", "failed"].contains(&last["state"].as_str().unwrap()) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    assert!(
        other.join(last["song_id"].as_str().expect("song id")).join("song.json").exists(),
        "{last}"
    );
    s.stop().await;
}

/// Change the lyrics of a library song: confirm first if edited by hand, wait until it ends if
/// being sung, and undo is possible.
async fn fix_lyrics(s: &Server, t: &str, id: &str, import: &str, w: &mut Ws) {
    // The review from import is still unanswered, so replacing from here counts as answering.
    assert!(s.get(&format!("/imports/{import}"), Some(t)).await.1["review"].is_object());
    assert_eq!(s.post(&format!("/songs/{id}/fix"), Some(t), json!({})).await.0, 202);
    assert!(s.get(&format!("/imports/{import}"), Some(t)).await.1["review"].is_null());
    let words = || async {
        let c = s.get(&format!("/songs/{id}/chart"), Some(t)).await.1;
        c["lines"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| {
                l["tokens"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|x| x["text"].as_str().unwrap())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    let old = words().await;
    let q = s.get(&format!("/songs/{id}/review"), Some(t)).await.1;
    assert_eq!(
        (&q["edited"], &q["can_undo"], &q["review"]["file_name"]),
        (&json!(true), &json!(false), &json!("測試歌曲.flac")),
        "{q}"
    );
    let new = "[00:04.00]換過的第一句\n[00:08.00]換過的第二句\n";
    let (st, v) = s.post(&format!("/songs/{id}/fix"), Some(t), json!({"lyrics": new})).await;
    assert_eq!((st.as_u16(), &v["code"]), (409, &json!("conflict")), "{v}");
    // Being sung on the stage
    w.send(json!({"type": "play"})).await;
    w.room("on stage", |r| r["current"]["song"]["id"] == id).await;
    let (st, v) = s
        .post(&format!("/songs/{id}/fix"), Some(t), json!({"lyrics": new, "discard_edits": true}))
        .await;
    assert_eq!(st, 202, "{v}");
    let job = format!("/imports/{}", v["job"]["id"].as_str().unwrap());
    let until = |f: fn(&Value) -> bool| {
        let job = job.clone();
        async move {
            for _ in 0..240 {
                let v = s.get(&job, Some(t)).await.1;
                if f(&v) {
                    return v;
                }
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
            panic!("timeout: {}", s.get(&job, Some(t)).await.1)
        }
    };
    until(|v| v["notes"].as_array().is_some_and(|n| n.contains(&json!("after_song")))).await;
    assert_eq!(words().await, old);
    w.send(json!({"type": "skip"})).await;
    let v = until(|v| v["state"] == "done" || v["state"] == "failed").await;
    assert_eq!((&v["state"], &v["error"]), (&json!("done"), &Value::Null));
    assert_eq!(words().await, "換過的第一句\n換過的第二句");
    let (st, v) = s.post(&format!("/songs/{id}/fix/undo"), Some(t), json!({})).await;
    assert_eq!((st.as_u16(), &v["song"]["title"]), (200, &json!("改過的標題")), "{v}");
    assert_eq!(words().await, old);
}

/// iPhone .mov and HEVC: convert to an MP4 every browser can play.
async fn phone_video_as_background(s: &Server, owner: &str, dir: &std::path::Path) {
    let make = |name: &str, args: &[&str]| {
        let p = dir.join(name);
        let ok = std::process::Command::new("ffmpeg")
            .args([
                "-y",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc=s=2560x1440:r=30:d=1",
                "-f",
                "lavfi",
                "-i",
                "sine=d=1",
            ])
            .args(args)
            .arg(&p)
            .status()
            .unwrap()
            .success();
        ok.then(|| std::fs::read(p).unwrap())
    };
    let put = |b: Vec<u8>| {
        send(
            s.req(Method::POST, "/backgrounds").bearer_auth(owner).multipart(
                reqwest::multipart::Form::new()
                    .part("file", reqwest::multipart::Part::bytes(b).file_name("IMG_0001.MOV")),
            ),
        )
    };
    for (name, codec) in [("a.mov", "libx265"), ("b.mov", "mpeg4"), ("c.mkv", "libx264")] {
        let Some(b) = make(
            name,
            &[
                "-c:v",
                codec,
                "-pix_fmt",
                "yuv420p",
                "-metadata",
                "location=SECRET-PLACE",
                "-shortest",
            ],
        ) else {
            eprintln!("skipped {codec}: this ffmpeg cannot write it");
            continue;
        };
        let (st, v) = put(b).await;
        assert_eq!(
            (st.as_u16(), &v["kind"], &v["width"], &v["height"]),
            (201, &json!("video"), &json!(1920), &json!(1080)),
            "{codec}: {v}"
        );
        assert!((v["duration_ms"].as_f64().unwrap() - 1000.0).abs() < 100.0, "{v}");
        let f = std::fs::read(
            s.dir.join("backgrounds").join(format!("{}.mp4", v["id"].as_str().unwrap())),
        )
        .unwrap();
        let has = |x: &[u8]| f.windows(x.len()).any(|w| w == x);
        assert!(has(b"avc1") && !has(b"mp4a") && !has(b"SECRET-PLACE"), "{codec}");
    }
    let (st, v) = put([&b"\0\0\0\x14ftypqt  \0\0\0\0qt  "[..], &[0; 500]].concat()).await;
    assert_eq!((st.as_u16(), &v["code"]), (400, &json!("unsupported_format")), "{v}");
}

/// Export → download in chunks → resumable upload to another server → import → identical content.
async fn archive_round_trip(s: &Server, t: &str, id: &str) {
    let l = s.post("/playlists", Some(t), json!({"name": "週末"})).await.1;
    s.post(
        &format!("/playlists/{}/items", l["id"].as_str().unwrap()),
        Some(t),
        json!({"song_id": id}),
    )
    .await;
    assert_eq!(
        s.post(
            "/songs/export",
            Some(t),
            json!({"song_ids": [], "playlist_id": null, "video": true, "original": true})
        )
        .await
        .0,
        400
    );
    let (st, e) = s
        .post(
            "/songs/export",
            Some(t),
            json!({"song_ids": [id], "playlist_id": l["id"], "video": true, "original": true}),
        )
        .await;
    assert_eq!(st, 201, "{e}");
    let u = e["download_url"].as_str().unwrap().strip_prefix("/api/v1").unwrap();
    let r = s.req(Method::GET, u).bearer_auth(t).send().await.unwrap();
    assert!(
        r.headers()["content-disposition"].to_str().unwrap().contains("filename*=UTF-8''"),
        "{:?}",
        r.headers()
    );
    assert!(r.headers().get("content-encoding").is_none());
    let whole = r.bytes().await.unwrap();
    assert_eq!(whole.len() as f64, e["bytes"].as_f64().unwrap());
    let r =
        s.req(Method::GET, u).bearer_auth(t).header("range", "bytes=1000-").send().await.unwrap();
    assert_eq!((r.status().as_u16(), r.bytes().await.unwrap() == whole[1000..]), (206, true));
    assert_eq!(s.req(Method::GET, u).header(LAN.0, LAN.1).send().await.unwrap().status(), 401);
    let b = start(Opts::default()).await;
    let (bt, bid) = b.account("B", Role::Member).await;
    let up = b
        .post("/uploads/resumable", Some(&bt), json!({"name": "週末.kara", "bytes": whole.len()}))
        .await
        .1;
    let up_id = up["upload_id"].as_str().unwrap();
    for r in [0..1000, 1000..whole.len()] {
        let (st, v) = send(
            b.req(Method::PUT, &format!("/uploads/{up_id}?offset={}", r.start))
                .bearer_auth(&bt)
                .body(whole.slice(r)),
        )
        .await;
        assert_eq!(st, 200, "{v}");
    }
    assert_eq!(
        b.post("/imports", Some(&bt), json!({"source": {"type": "upload", "upload_id": up_id}}))
            .await
            .0,
        404,
        "an archive is not a media file"
    );
    let (st, info) = b.get(&format!("/archives/{up_id}"), Some(&bt)).await;
    assert_eq!(
        (st.as_u16(), &info["songs"][0]["title"], &info["playlist_name"]),
        (200, &json!("改過的標題"), &json!("週末")),
        "{info}"
    );
    let (st, songs) = b
        .post(
            &format!("/archives/{up_id}/import"),
            Some(&bt),
            json!({"indexes": [], "on_duplicate": "skip", "playlist_name": "週末"}),
        )
        .await;
    assert_eq!(st, 200, "{songs}");
    let new = songs[0]["id"].as_str().unwrap();
    assert_eq!((&songs[0]["title"], &songs[0]["added_by"]), (&json!("改過的標題"), &json!(bid)));
    let list = &b.get("/playlists", Some(&bt)).await.1[0];
    assert_eq!((&list["name"], &list["ready"]), (&json!("週末"), &json!(1)));
    let f = |s: &Server, id: &str| s.dir.join("library").join(id).join("original.flac");
    assert_eq!(std::fs::read(f(s, id)).unwrap(), std::fs::read(f(&b, new)).unwrap());
    assert_eq!(b.get(&format!("/archives/{up_id}"), Some(&bt)).await.0, 404, "removed after use");
    b.stop().await;
}
