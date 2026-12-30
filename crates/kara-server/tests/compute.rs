//! Compute host: two servers communicating through a connection that can be cut.
mod common;
use common::*;
use kara_core::{Asset, ImportMode, PACKAGE_VERSION, Platform, Readiness, Role, Song, SourceRef};
use kara_server::library;
use reqwest::Method;
use serde_json::{Value, json};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst},
    },
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};
use tokio_util::sync::CancellationToken;

/// The network between the two. It can be disconnected, or cut after a certain amount has been
/// transferred.
struct Link {
    port: u16,
    up: AtomicBool,
    cut: Mutex<CancellationToken>,
    /** The next large download breaks off when it reaches this */
    limit: AtomicUsize,
    seen: Mutex<String>,
}
impl Link {
    async fn to(target: u16) -> Arc<Self> {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let me = Arc::new(Self {
            port: l.local_addr().unwrap().port(),
            up: AtomicBool::new(true),
            cut: Default::default(),
            limit: AtomicUsize::new(0),
            seen: Default::default(),
        });
        let m = me.clone();
        tokio::spawn(async move {
            while let Ok((a, _)) = l.accept().await {
                if !m.up.load(SeqCst) {
                    continue;
                }
                let m = m.clone();
                tokio::spawn(async move {
                    let Ok(b) = TcpStream::connect(("127.0.0.1", target)).await else { return };
                    let cut = m.cut.lock().unwrap().clone();
                    let ((mut ar, mut aw), (mut br, mut bw)) = (a.into_split(), b.into_split());
                    let up = async {
                        let mut b = [0; 4096];
                        loop {
                            let Ok(n @ 1..) = ar.read(&mut b).await else { return };
                            m.seen.lock().unwrap().push_str(&String::from_utf8_lossy(&b[..n]));
                            if bw.write_all(&b[..n]).await.is_err() {
                                return;
                            }
                        }
                    };
                    let down = async {
                        let (mut b, mut all) = ([0; 4096], 0);
                        loop {
                            let Ok(n @ 1..) = br.read(&mut b).await else { return };
                            if aw.write_all(&b[..n]).await.is_err() {
                                return;
                            }
                            all += n;
                            let l = m.limit.load(SeqCst);
                            if l > 0 && all > l {
                                m.limit.store(0, SeqCst);
                                m.drop_all();
                                return;
                            }
                        }
                    };
                    tokio::select! { _ = cut.cancelled() => {} _ = up => {} _ = down => {} }
                });
            }
        });
        me
    }
    fn drop_all(&self) {
        std::mem::take(&mut *self.cut.lock().unwrap()).cancel();
    }
    fn set(&self, up: bool) {
        self.up.store(up, SeqCst);
        if !up {
            self.drop_all();
        }
    }
    fn url(&self) -> String {
        format!("127.0.0.1:{}", self.port)
    }
    fn saw(&self, s: &str) -> usize {
        self.seen.lock().unwrap().to_ascii_lowercase().matches(s).count()
    }
}
/// Real FLAC: import checks it. Noise does not compress much, so the file is large enough to
/// transfer halfway.
static NOISE: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
fn noise(ms: u32) -> Vec<u8> {
    use flacenc::{component::BitRepr, error::Verify};
    let pcm: Vec<i32> =
        (0..ms * 8).map(|x| (x.wrapping_mul(2_654_435_761) >> 18) as i32 - 8192).collect();
    let c = flacenc::config::Encoder::default().into_verified().unwrap();
    let f = flacenc::encode_with_fixed_block_size(
        &c,
        flacenc::source::MemSource::from_samples(&pcm, 1, 16, 8000),
        c.block_size,
    )
    .unwrap();
    let mut out = flacenc::bitsink::ByteSink::new();
    f.write(&mut out).unwrap();
    out.as_slice().to_vec()
}
fn template(s: &Server) {
    let lib = s.dir.join("library");
    let d = lib.join("demo-01");
    std::fs::create_dir_all(&d).unwrap();
    for f in ["song.json", "chart.json", "f0.json"] {
        std::fs::copy(lib.join("song-0").join(f), d.join(f)).unwrap();
    }
    let ms = library::read_json::<Song>(&d.join("song.json")).unwrap().unwrap().duration_ms;
    let big = NOISE.get_or_init(|| noise(ms));
    for f in ["original.flac", "instrumental.flac", "lead.flac", "backing.flac"] {
        std::fs::write(d.join(f), big).unwrap();
    }
    // A complete image: import actually decodes it
    let made = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", "color=red:s=64x64", "-frames:v", "1"])
        .arg(d.join("cover.jpg"))
        .status()
        .is_ok_and(|s| s.success());
    if !made {
        std::fs::write(d.join("cover.jpg"), [&b"\xff\xd8\xff\xe0"[..], &big[100..2000]].concat())
            .unwrap();
        return;
    }
    let mut v: Value = library::read_json(&d.join("song.json")).unwrap().unwrap();
    v["cover"] =
        json!({"path": "cover.jpg", "mime": "image/jpeg", "bytes": 1904.0, "gain_db": 0.0});
    library::write_json(&d.join("song.json"), &v).unwrap();
}
async fn poll(what: &str, s: &Server, path: &str, t: &str, f: impl Fn(&Value) -> bool) -> Value {
    let mut v = Value::Null;
    for _ in 0..600 {
        v = s.get(path, Some(t)).await.1;
        if f(&v) {
            return v;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("timeout: {what}: {v}");
}
fn url(u: &str) -> Value {
    json!({"source": {"type": "url", "url": format!("https://www.youtube.com/watch?v={u}")}, "title": u})
}
fn job(v: &Value) -> String {
    format!("/imports/{}", v["id"].as_str().unwrap())
}
struct Pair {
    home: Server,
    away: Server,
    link: Arc<Link>,
    h: String,
    a: String,
}
async fn code(home: &Server, h: &str) -> String {
    let (st, v) =
        home.call(Method::PATCH, "/compute/share", Some(h), json!({"enabled": true})).await;
    assert_eq!(st, 200, "{v}");
    home.post("/compute/share/code", Some(h), Value::Null).await.1["code"]
        .as_str()
        .unwrap()
        .to_string()
}
async fn paired() -> Pair {
    paired_as(Opts::default()).await
}
async fn paired_as(away: Opts) -> Pair {
    let (home, away) = (start(Opts::default()).await, start(away).await);
    template(&home);
    template(&away);
    let ((h, _), (a, _)) = (home.owner().await, away.owner().await);
    let link = Link::to(home.port).await;
    let c = code(&home, &h).await;
    let (st, v) = away.post("/compute/host", Some(&a), json!({"url": link.url(), "code": c})).await;
    assert_eq!((st.as_u16(), &v["online"]), (200, &json!(true)), "{v}");
    assert_eq!(
        away.call(
            Method::PATCH,
            "/settings",
            Some(&a),
            json!({"models": {"compute_host": {"prefer": true}}})
        )
        .await
        .0,
        200
    );
    Pair { home, away, link, h, a }
}
fn token(s: &Server) -> String {
    s.app().settings().models.compute_hosts[0].token.clone()
}
/// A music server with one song.
struct OneSong(std::path::PathBuf);
#[async_trait::async_trait]
impl kara_server::services::MediaSearch for OneSong {
    async fn search(
        &self,
        _: &str,
        _: Option<Platform>,
        _: usize,
    ) -> kara_server::services::SvcResult<Vec<kara_core::SearchHit>> {
        Ok(vec![])
    }
    async fn resolve(
        &self,
        _: &str,
    ) -> kara_server::services::SvcResult<kara_server::services::Resolved> {
        Ok(Default::default())
    }
    async fn pull(
        &self,
        url: &str,
    ) -> kara_server::services::SvcResult<kara_server::services::Pulled> {
        Ok(kara_server::services::Pulled {
            file: self.0.clone(),
            title: "From home".into(),
            artist: "Band".into(),
            thumbnail: None,
            source: SourceRef {
                platform: Platform::Jellyfin,
                url: Some(url.into()),
                external_id: Some("0123456789ab-1".into()),
                uploader: None,
            },
        })
    }
}
#[tokio::test]
async fn songs_from_a_music_server_are_sent_as_files() {
    let dir = temp();
    let file = dir.join("song.flac");
    std::fs::write(&file, vec![7u8; 300_000]).unwrap();
    kara_server::demo::seed_server(&dir).unwrap();
    let p = paired_as(Opts {
        search: Some(Arc::new(OneSong(file))),
        dir: Some(dir),
        ..Default::default()
    })
    .await;
    let url = "library://de300000de30/1";
    let j =
        p.away.post("/imports", Some(&p.a), json!({"source": {"type": "url", "url": url}})).await.1;
    assert!(j["host"].is_string(), "{j}");
    let done = poll("remote job", &p.away, &job(&j), &p.a, |v| v["state"] == "done").await;
    let s = song(&p.away, &done["song_id"]).await.unwrap();
    assert_eq!((s.title.as_str(), s.artist.as_str()), ("From home", "Band"));
    assert_eq!(s.source.platform, Platform::Jellyfin);
    assert_eq!(s.source.url.as_deref(), Some(url));
    // The other computer only got a file. It neither knows the address nor would use it.
    assert_eq!(p.link.saw("library://"), 0);
    let (st, v) = send(
        p.home
            .req(Method::POST, "/compute/jobs?key=k-1")
            .bearer_auth(token(&p.away))
            .json(&json!({"source": {"type": "url", "url": url}})),
    )
    .await;
    assert!(st.is_client_error(), "{v}");
}
async fn song(s: &Server, id: &Value) -> Option<Song> {
    let id = id.as_str().unwrap().to_string();
    s.app().db.read(move |c| library::get(c, &id)).await.unwrap()
}

#[tokio::test]
async fn pairing_codes_tokens_and_revocation() {
    let (home, away) = (start(Opts::default()).await, start(Opts::default()).await);
    let ((h, _), (a, _)) = (home.owner().await, away.owner().await);
    let (m, _) = home.account("M", Role::Member).await;
    let at = format!("127.0.0.1:{}", home.port);
    // Off by default
    let v = home.get("/compute/share", Some(&h)).await.1;
    assert_eq!(
        (&v["enabled"], &v["keep"], &v["code"], &v["clients"]),
        (&json!(false), &json!(true), &json!(null), &json!([]))
    );
    assert_eq!(
        home.post("/compute/share/code", Some(&h), Value::Null).await.1["code"],
        "feature_disabled"
    );
    assert_eq!(
        home.post("/compute/pair", None, json!({"code": "000000", "name": "x"})).await.1["code"],
        "feature_disabled"
    );
    for p in ["/compute/share", "/compute/host", "/compute/host/sync"] {
        assert_eq!(
            (home.get(p, Some(&m)).await.0.as_u16(), home.get(p, None).await.0.as_u16()),
            (403, 401),
            "{p}"
        );
    }
    // Five wrong tries void it, and even the correct one no longer works
    let c = code(&home, &h).await;
    let bad = if c == "111111" { "222222" } else { "111111" };
    for _ in 0..5 {
        assert_eq!(
            away.post("/compute/host", Some(&a), json!({"url": at, "code": bad})).await.1["code"],
            "forbidden"
        );
    }
    assert_eq!(
        away.post("/compute/host", Some(&a), json!({"url": at, "code": c})).await.1["code"],
        "forbidden"
    );
    assert_eq!(home.get("/compute/share", Some(&h)).await.1["code"], json!(null));
    assert_eq!(away.get("/compute/host", Some(&a)).await.1, json!(null));
    // Plaintext connections from the internet are always refused; unreachable returns offline
    let c = code(&home, &h).await;
    let r = send(
        home.req(Method::POST, "/compute/pair")
            .header(WAN.0, WAN.1)
            .json(&json!({"code": c, "name": "x"})),
    )
    .await;
    assert_eq!(r.0, 403);
    assert_eq!(
        away.post("/compute/host", Some(&a), json!({"url": "127.0.0.1:1", "code": c})).await.1["code"],
        "offline"
    );
    assert_eq!(
        away.post("/compute/host", Some(&a), json!({"url": "http://8.8.8.8", "code": c})).await.1["code"],
        "invalid_input"
    );
    let (st, v) = away.post("/compute/host", Some(&a), json!({"url": at, "code": c})).await;
    assert_eq!(st, 200, "{v}");
    // A code can only be used once
    assert_eq!(home.post("/compute/pair", None, json!({"code": c, "name": "y"})).await.0, 403);
    let t = token(&away);
    // Credentials do not appear in any settings response and cannot be moved to another URL
    for v in [
        away.get("/settings", Some(&a)).await.1,
        away.call(
            Method::PATCH,
            "/settings",
            Some(&a),
            json!({"models": {"compute_host": {"prefer": true, "token": ""}}}),
        )
        .await
        .1,
    ] {
        assert_eq!(v["models"]["compute_hosts"][0]["token"], "");
        assert!(!v.to_string().contains(&t));
    }
    for p in [
        json!({"url": "http://127.0.0.1:9"}),
        json!({"token": "x"}),
        json!({"url": "http://127.0.0.1:9", "token": t}),
    ] {
        assert_eq!(
            away.call(Method::PATCH, "/settings", Some(&a), json!({"models": {"compute_host": p}}))
                .await
                .0,
            400
        );
    }
    let mut two = away.app().settings().models.compute_hosts.clone();
    two.push(kara_core::ComputeHost {
        id: String::new(),
        url: "http://127.0.0.1:9".into(),
        name: "x".into(),
        token: "t".into(),
    });
    assert_eq!(
        away.call(Method::PATCH, "/settings", Some(&a), json!({"models": {"compute_hosts": two}}))
            .await
            .0,
        400
    );
    assert_eq!((token(&away), away.app().settings().models.prefer_hosts), (t.clone(), true));
    let saved = home
        .app()
        .db
        .read(|c| {
            Ok(c.query_row("SELECT token_hash FROM compute_clients", [], |r| {
                r.get::<_, String>(0)
            })?)
        })
        .await
        .unwrap();
    assert_eq!(saved, kara_server::util::sha256_hex(t.as_bytes()));
    // Credentials work only on compute endpoints; an ordinary sign-in cannot serve as a credential
    // either
    for p in ["/settings", "/profiles", "/songs", "/imports", "/compute/share", "/me"] {
        assert_eq!(home.get(p, Some(&t)).await.0, 401, "{p}");
    }
    assert_eq!(
        (
            home.get("/compute/status", Some(&t)).await.0.as_u16(),
            home.get("/compute/status", Some(&h)).await.0.as_u16(),
            home.get("/compute/status", None).await.0.as_u16()
        ),
        (200, 401, 401)
    );
    // The same URL restrictions as guests, and no reading this computer's files
    for s in [
        json!({"type": "url", "url": "http://127.0.0.1/x"}),
        json!({"type": "url", "url": "http://192.168.1.1/x"}),
        json!({"type": "url", "url": "https://example.com/a.mp3"}),
        json!({"type": "file", "path": "C:\\Windows\\win.ini"}),
        json!({"type": "upload", "upload_id": "nope"}),
    ] {
        let st = home.post("/compute/jobs?key=k", Some(&t), json!({"source": s})).await.0.as_u16();
        assert!([400, 403, 404].contains(&st), "{s}: {st}");
    }
    // Playlists and songs that are not shared cannot be fetched
    let l = home.post("/playlists", Some(&h), json!({"name": "Secret"})).await.1["id"]
        .as_str()
        .unwrap()
        .to_string();
    home.post(&format!("/playlists/{l}/items"), Some(&h), json!({"song_id": "song-0"})).await;
    assert_eq!(home.get("/compute/playlists", Some(&t)).await.1, json!([]));
    for p in [format!("/compute/playlists/{l}/songs"), "/compute/songs/song-0/archive".into()] {
        assert_eq!(home.get(&p, Some(&t)).await.0, 404);
    }
    // Refused while sharing is off, restored when it is turned back on
    home.call(Method::PATCH, "/compute/share", Some(&h), json!({"enabled": false})).await;
    assert_eq!(home.get("/compute/status", Some(&t)).await.1["code"], "feature_disabled");
    assert_eq!(away.get("/compute/host", Some(&a)).await.1["error"]["code"], "feature_disabled");
    let v = home.call(Method::PATCH, "/compute/share", Some(&h), json!({"enabled": true})).await.1;
    assert_eq!(home.get("/compute/status", Some(&t)).await.0, 200);
    // Revoke
    let id = v["clients"][0]["id"].as_str().unwrap().to_string();
    let v = home
        .call(Method::DELETE, &format!("/compute/share/clients/{id}"), Some(&h), Value::Null)
        .await
        .1;
    assert_eq!(v["clients"], json!([]));
    assert_eq!(home.get("/compute/status", Some(&t)).await.0, 401);
    let v = away.get("/compute/host", Some(&a)).await.1;
    assert_eq!((&v["online"], &v["error"]["code"]), (&json!(false), &json!("unauthorized")));
    assert_eq!(away.call(Method::DELETE, "/compute/host", Some(&a), Value::Null).await.0, 204);
    assert_eq!(away.get("/compute/host", Some(&a)).await.1, json!(null));
    home.stop().await;
    away.stop().await;
}

#[tokio::test]
async fn jobs_run_on_the_other_computer_and_survive_a_dropped_connection() {
    let p = paired().await;
    // Disconnect halfway through downloading a .kara
    p.link.limit.store(700_000, SeqCst);
    let j = p.away.post("/imports", Some(&p.a), url("Remote")).await.1;
    assert!(j["host"].is_string());
    let done = poll("remote job", &p.away, &job(&j), &p.a, |v| v["state"] == "done").await;
    assert_eq!(
        (&done["id"], &done["title"], &done["progress"], &done["error"]),
        (&j["id"], &json!("Remote"), &json!(1.0), &json!(null))
    );
    assert_eq!(p.link.limit.load(SeqCst), 0, "the download was interrupted");
    assert!(p.link.saw("range: bytes=") >= 1, "the download continued");
    assert_eq!(p.link.saw("post /api/v1/compute/jobs?"), 1, "the job was sent once");
    let s = song(&p.away, &done["song_id"]).await.unwrap();
    assert!(s.readiness.playable && !s.temporary);
    let (a, b) = (
        std::fs::read(p.away.dir.join("library").join(&s.id).join("instrumental.flac")).unwrap(),
        std::fs::read(p.home.dir.join("library/demo-01/instrumental.flac")).unwrap(),
    );
    assert!(a == b, "same bytes");
    assert_eq!(
        std::fs::read_dir(p.away.dir.join("compute")).unwrap().count(),
        0,
        "temporary files are removed"
    );
    // Uploaded files
    let f = reqwest::multipart::Form::new()
        .part("file", reqwest::multipart::Part::bytes(vec![7u8; 300_000]).file_name("my song.mp3"));
    let up = send(p.away.req(Method::POST, "/uploads").bearer_auth(&p.a).multipart(f)).await.1;
    let j = p
        .away
        .post(
            "/imports",
            Some(&p.a),
            json!({"source": {"type": "upload", "upload_id": up["upload_id"]}, "temporary": true}),
        )
        .await
        .1;
    let v = poll("uploaded file", &p.away, &job(&j), &p.a, |v| v["state"] == "done").await;
    assert!(song(&p.away, &v["song_id"]).await.unwrap().temporary, "one-time song stays one-time");
    // Wait while unreachable and resume automatically once restored
    p.link.set(false);
    let j = p.away.post("/imports", Some(&p.a), url("Waiting")).await.1;
    let v = poll("waiting", &p.away, &job(&j), &p.a, |v| v["state"] == "waiting_for_host").await;
    assert_eq!(v["error"]["code"], "offline");
    // Stop waiting for the other two: simple mode and processing here, with the job ids unchanged
    let (x, y) = (
        p.away.post("/imports", Some(&p.a), url("Simple")).await.1,
        p.away.post("/imports", Some(&p.a), url("Local")).await.1,
    );
    for (j, how, mode) in
        [(&x, json!({"mode": "simple"}), "simple"), (&y, json!({"local": true}), "full")]
    {
        poll("waiting", &p.away, &job(j), &p.a, |v| v["state"] == "waiting_for_host").await;
        let (st, v) = p.away.post(&format!("{}/retry", job(j)), Some(&p.a), how).await;
        assert_eq!((st.as_u16(), &v["id"], &v["host"]), (202, &j["id"], &json!(null)), "{v}");
        assert_eq!(
            poll("handled here", &p.away, &job(j), &p.a, |v| v["state"] == "done").await["mode"],
            mode
        );
    }
    assert_eq!(
        p.away.get("/imports", Some(&p.a)).await.1.as_array().unwrap().len(),
        5,
        "no duplicates"
    );
    p.link.set(true);
    p.away.post(&format!("{}/retry", job(&j)), Some(&p.a), Value::Null).await;
    poll("continued", &p.away, &job(&j), &p.a, |v| v["state"] == "done").await;
    // Report the reason when the other side fails, and a cancel is passed on
    let j = p.away.post("/imports", Some(&p.a), url("fail")).await.1;
    assert_eq!(
        poll("failed", &p.away, &job(&j), &p.a, |v| v["state"] == "failed").await["error"]["code"],
        "source_unavailable"
    );
    let j = p.away.post("/imports", Some(&p.a), url("Cancelled")).await.1;
    poll("running", &p.away, &job(&j), &p.a, |v| v["state"] == "running").await;
    p.away.call(Method::DELETE, &job(&j), Some(&p.a), Value::Null).await;
    poll("cancelled there", &p.home, "/imports", &p.h, |v| {
        v.as_array().unwrap().iter().any(|j| j["title"] == "Cancelled" && j["state"] == "cancelled")
    })
    .await;
    // Add information: fetched again after the other side redoes it
    let j = p
        .away
        .post(
            "/imports",
            Some(&p.a),
            json!({"source": {"type": "url", "url": "https://www.youtube.com/watch?v=unknown"}}),
        )
        .await
        .1;
    let v = poll("unknown song", &p.away, &job(&j), &p.a, |v| v["state"] == "done").await;
    assert_eq!(v["needs_info"]["guesses"].as_array().unwrap().len(), 3);
    assert_eq!(
        p.away
            .post(
                &format!("{}/info", job(&j)),
                Some(&p.a),
                json!({"title": "Found", "artist": "Somebody"})
            )
            .await
            .0,
        202
    );
    let v = poll("named", &p.away, &job(&j), &p.a, |v| v["state"] == "done").await;
    assert_eq!((&v["title"], &v["needs_info"]), (&json!("Found"), &json!(null)));
    assert_eq!(song(&p.away, &v["song_id"]).await.unwrap().title, "Found");
    // Jobs submitted after revocation fail and explain why
    let id = p.home.get("/compute/share", Some(&p.h)).await.1["clients"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    p.home
        .call(Method::DELETE, &format!("/compute/share/clients/{id}"), Some(&p.h), Value::Null)
        .await;
    let j = p.away.post("/imports", Some(&p.a), url("After revoking")).await.1;
    assert_eq!(
        poll("revoked", &p.away, &job(&j), &p.a, |v| v["state"] == "failed").await["error"]["code"],
        "unauthorized"
    );
    p.home.stop().await;
    p.away.stop().await;
}

/// Puts a finished simple song with its recording into the library of `s`.
async fn simple(s: &Server, id: &str, title: &str) -> Song {
    let lib = s.dir.join("library");
    let (from, d) = (lib.join("demo-01"), lib.join(id));
    std::fs::create_dir_all(&d).unwrap();
    std::fs::copy(from.join("original.flac"), d.join("original.flac")).unwrap();
    let mut x: Song = library::read_json(&from.join("song.json")).unwrap().unwrap();
    let bytes = std::fs::metadata(d.join("original.flac")).unwrap().len() as f64;
    let original =
        Asset { path: "original.flac".into(), mime: "audio/flac".into(), bytes, gain_db: 0.0 };
    x.stems = [("original".to_string(), original)].into();
    (x.id, x.title, x.artist, x.mode) = (id.into(), title.into(), "Me".into(), ImportMode::Simple);
    (x.video, x.cover, x.play_count, x.tags) = (None, None, 3, vec!["mine".into()]);
    x.readiness = Readiness { playable: true, ..Default::default() };
    library::write_json(
        &d.join("song.json"),
        &library::SongFile { version: PACKAGE_VERSION, song: x.clone() },
    )
    .unwrap();
    library::reindex(&s.app().db, &lib, id).await.unwrap();
    x
}
fn all_stages() -> Value {
    json!({"stages": ["separate", "transcribe", "verify", "align", "melody"]})
}
#[tokio::test]
async fn songs_are_reprocessed_on_the_other_computer() {
    let p = paired().await;
    let old = simple(&p.away, "song-mine", "Again").await;
    let redo = async || p.away.post("/songs/song-mine/reprocess", Some(&p.a), all_stages()).await;
    // It waits for a computer that is away, and says so
    p.link.set(false);
    let (st, j) = redo().await;
    assert_eq!((st.as_u16(), &j["song_id"]), (202, &json!("song-mine")), "{j}");
    poll("waiting", &p.away, &job(&j), &p.a, |v| v["state"] == "waiting_for_host").await;
    let (st, _) =
        p.away.post(&format!("{}/retry", job(&j)), Some(&p.a), json!({"mode": "simple"})).await;
    assert_eq!(st, 409, "it is simple already");
    assert_eq!(redo().await.0, 409, "once at a time");
    p.link.set(true);
    p.away.post(&format!("{}/retry", job(&j)), Some(&p.a), Value::Null).await;
    let v = poll("redone", &p.away, &job(&j), &p.a, |v| v["state"] == "done").await;
    assert_eq!((&v["song_id"], &v["review"]), (&json!("song-mine"), &json!(null)));
    let s = song(&p.away, &json!("song-mine")).await.unwrap();
    assert!(s.mode == ImportMode::Full && s.readiness.stems && s.readiness.melody);
    assert_eq!(
        (&s.title, &s.artist, &s.tags, s.play_count, &s.source),
        (&old.title, &old.artist, &old.tags, 3, &old.source)
    );
    // The other computer does not keep it
    let there = p.home.get("/imports", Some(&p.h)).await.1;
    let there = there.as_array().unwrap().iter().find(|j| j["title"] == "Again").unwrap();
    assert!(song(&p.home, &there["song_id"]).await.unwrap().temporary);
    assert_eq!(
        p.away.get("/songs?limit=200", Some(&p.a)).await.1["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|x| x["title"] == "Again")
            .count(),
        1
    );
    // Without any models and any other computer there is nobody to do it
    simple(&p.away, "song-mine", "Again").await;
    p.away.call(Method::DELETE, "/compute/host", Some(&p.a), Value::Null).await;
    p.away.call(Method::PATCH, "/settings", Some(&p.a), json!({"models": {"tier": "off"}})).await;
    let (st, v) = redo().await;
    assert!(!st.is_success() && v["code"] == "model_missing", "{st} {v}");
    p.home.stop().await;
    p.away.stop().await;
}
/// Room → song library → processing: the song passes through and leaves the copy there alone.
#[tokio::test]
async fn reprocessing_passes_through_another_computer() {
    let (stage, store, worker) =
        (start(Opts::default()).await, start(Opts::default()).await, start(Opts::default()).await);
    for s in [&stage, &store, &worker] {
        template(s);
    }
    let ((a, _), (h, _), (w, _)) = (stage.owner().await, store.owner().await, worker.owner().await);
    let prefer = json!({"models": {"compute_host": {"prefer": true}}});
    for (s, t, to, o) in [(&store, &h, &worker, &w), (&stage, &a, &store, &h)] {
        let c = code(to, o).await;
        let at = format!("127.0.0.1:{}", to.port);
        assert_eq!(s.post("/compute/host", Some(t), json!({"url": at, "code": c})).await.0, 200);
        s.call(Method::PATCH, "/settings", Some(t), prefer.clone()).await;
    }
    simple(&stage, "song-mine", "Relayed").await;
    let theirs = simple(&store, "song-theirs", "Relayed").await;
    let j = stage.post("/songs/song-mine/reprocess", Some(&a), all_stages()).await.1;
    poll("relayed", &stage, &job(&j), &a, |v| v["state"] == "done").await;
    let mine = song(&stage, &json!("song-mine")).await.unwrap();
    assert!(mine.mode == ImportMode::Full && mine.readiness.stems);
    assert_eq!(song(&store, &json!("song-theirs")).await.unwrap().mode, theirs.mode);
    let done = worker.get("/imports", Some(&w)).await.1;
    assert!(done.as_array().unwrap().iter().any(|j| j["title"] == "Relayed"), "by the worker");
    for s in [stage, store, worker] {
        s.stop().await;
    }
}

/// Review happens on the computer in the room; the compute host only relays content.
#[tokio::test]
async fn songs_from_the_other_computer_are_checked_here() {
    let p = paired().await;
    let review = |v: &Value| v["review"].is_object();
    let hidden = async |v: &Value| {
        let s = song(&p.away, &v["song_id"]).await.unwrap();
        assert!(!s.confirmed);
        assert!(!p.away.get("/songs?limit=200", Some(&p.a)).await.1.to_string().contains(&s.id));
    };
    let post = async |j: &Value, what: &str, body: Value| {
        p.away.post(&format!("{}/{what}", job(j)), Some(&p.a), body).await
    };
    // Finished but not yet reviewed: not in the library, and still there after reopening
    let j = p.away.post("/imports", Some(&p.a), url("confirm-1")).await.1;
    let v = poll("done", &p.away, &job(&j), &p.a, |v| v["state"] == "done").await;
    assert!(review(&v) && v["review"]["original"].is_string(), "{v}");
    hidden(&v).await;
    let (st, r) = post(&j, "search", json!({"query": "keywords"})).await;
    assert_eq!((st.as_u16(), r["candidates"].as_array().unwrap().len()), (200, 3), "{r}");
    assert_eq!(p.away.get(&job(&j), Some(&p.a)).await.1["review"]["query"], "keywords");
    let n = p.link.saw("/confirm http");
    // Just confirming it is right: works even when the host is unreachable
    p.link.set(false);
    assert_eq!(post(&j, "confirm", json!({})).await.0, 202);
    assert!(song(&p.away, &v["song_id"]).await.unwrap().confirmed);
    // Renaming the song works too
    let (st, x) = post(&j, "confirm", json!({"title": "Renamed"})).await;
    assert_eq!((st.as_u16(), &x["title"]), (202, &json!("Renamed")));
    assert_eq!(song(&p.away, &v["song_id"]).await.unwrap().title, "Renamed");
    assert_eq!(p.link.saw("/confirm http"), n);
    p.link.set(true);
    // Review during processing: the title is sent to the other side, what it sends later does not
    // overwrite it, and it does not ask again
    let j = p.away.post("/imports", Some(&p.a), url("confirm-2")).await.1;
    poll("asked while running", &p.away, &job(&j), &p.a, |v| review(v)).await;
    let (st, x) = post(&j, "confirm", json!({"title": "Halfway", "artist": "Someone"})).await;
    assert_eq!(
        (st.as_u16(), &x["review"], &x["title"]),
        (202, &Value::Null, &json!("Halfway")),
        "{x}"
    );
    let v = poll("done", &p.away, &job(&j), &p.a, |v| {
        assert!(!review(v) && v["title"] == "Halfway", "{v}");
        v["state"] == "done"
    })
    .await;
    let s = song(&p.away, &v["song_id"]).await.unwrap();
    assert!(s.confirmed && s.title == "Halfway" && s.artist == "Someone");
    // Changing lyrics is redone by the other side and fetched back
    let j = p.away.post("/imports", Some(&p.a), url("confirm-3")).await.1;
    poll("done", &p.away, &job(&j), &p.a, |v| v["state"] == "done").await;
    assert_eq!(
        post(&j, "confirm", json!({"candidate": {"origin": "netease", "external_id": "demo-1"}}))
            .await
            .0,
        202
    );
    let v = poll("again", &p.away, &job(&j), &p.a, |v| v["state"] == "done" && !review(v)).await;
    assert!(song(&p.away, &v["song_id"]).await.unwrap().confirmed);
    // Reject this song
    let j = p.away.post("/imports", Some(&p.a), url("confirm-4")).await.1;
    let v = poll("done", &p.away, &job(&j), &p.a, |v| v["state"] == "done").await;
    assert_eq!(p.away.call(Method::DELETE, &job(&j), Some(&p.a), Value::Null).await.0, 204);
    assert!(
        song(&p.away, &v["song_id"]).await.is_none()
            && p.away.get(&job(&j), Some(&p.a)).await.0 == 404
    );
    // One-off requests and "never ask"
    let mut once = url("confirm-5");
    once["temporary"] = json!(true);
    let j = p.away.post("/imports", Some(&p.a), once).await.1;
    assert!(!review(&poll("done", &p.away, &job(&j), &p.a, |v| v["state"] == "done").await));
    let j6 = p.away.post("/imports", Some(&p.a), url("confirm-6")).await.1;
    let v6 = poll("done", &p.away, &job(&j6), &p.a, |v| v["state"] == "done").await;
    assert_eq!(
        p.away
            .call(Method::PATCH, "/settings", Some(&p.a), json!({"import": {"confirm": "never"}}))
            .await
            .0,
        200
    );
    let j = p.away.post("/imports", Some(&p.a), url("confirm-7")).await.1;
    let v = poll("done", &p.away, &job(&j), &p.a, |v| v["state"] == "done").await;
    assert!(!review(&v) && song(&p.away, &v["song_id"]).await.unwrap().confirmed);
    // Unanswered ones are still there after reopening
    let away = start(Opts { dir: Some(p.away.pause().await), ..Default::default() }).await;
    assert!(
        review(&away.get(&job(&j6), Some(&p.a)).await.1)
            && !song(&away, &v6["song_id"]).await.unwrap().confirmed
    );
    away.stop().await;
    p.home.stop().await;
}

#[tokio::test]
async fn songs_for_the_room_do_not_wait_for_the_other_computer() {
    let p = paired().await;
    p.away
        .call(Method::PATCH, "/settings", Some(&p.a), json!({"party": {"autoplay": false}}))
        .await;
    let ask = |u: &str| json!({"source": {"type": "url", "url": format!("https://www.youtube.com/watch?v={u}")}, "enqueue_room": "local"});
    // The title the other side read is asked about here, and the answer is sent back.
    let j = p.away.post("/imports", Some(&p.a), ask("room")).await.1;
    assert!(j["host"].is_string() && j["for_room"] == true, "{j}");
    poll("the question comes over", &p.away, &job(&j), &p.a, |v| v["asks_name"].is_object()).await;
    let (st, v) = p
        .away
        .post(
            &format!("{}/info", job(&j)),
            Some(&p.a),
            json!({"title": "Requested", "artist": "Someone"}),
        )
        .await;
    assert_eq!(
        (st.as_u16(), &v["asks_name"], &v["title"]),
        (202, &Value::Null, &json!("Requested")),
        "{v}"
    );
    let v = poll("made there", &p.away, &job(&j), &p.a, |v| v["state"] == "done").await;
    assert_eq!(
        (&v["title"], &v["asks_name"], &v["review"]),
        (&json!("Requested"), &Value::Null, &Value::Null)
    );
    let s = song(&p.away, &v["song_id"]).await.unwrap();
    assert_eq!((s.title.as_str(), s.confirmed), ("Requested", true));
    // Disconnected too long, so do it here; the job id stays the same and it is still queued.
    p.away.app().remote.alone_ms.store(0, SeqCst);
    p.link.set(false);
    let j = p.away.post("/imports", Some(&p.a), ask("alone")).await.1;
    let v = poll("made here", &p.away, &job(&j), &p.a, |v| v["state"] == "done").await;
    assert_eq!((&v["id"], &v["host"]), (&j["id"], &Value::Null));
    let n = async || {
        p.away.app().rooms.local().lock().full().queue.iter().filter(|q| q.job_id.is_none()).count()
    };
    until("both are queued", async || n().await == 2).await;
    p.home.stop().await;
    p.away.stop().await;
}

#[tokio::test]
async fn waiting_jobs_continue_after_a_restart() {
    let p = paired().await;
    p.link.set(false);
    let j = p.away.post("/imports", Some(&p.a), url("Restart")).await.1;
    poll("waiting", &p.away, &job(&j), &p.a, |v| v["state"] == "waiting_for_host").await;
    let away = start(Opts { dir: Some(p.away.pause().await), ..Default::default() }).await;
    p.link.set(true);
    let v = poll("after restart", &away, &job(&j), &p.a, |v| v["state"] == "done").await;
    assert_eq!(song(&away, &v["song_id"]).await.unwrap().title, "Restart");
    away.stop().await;
    p.home.stop().await;
}

#[tokio::test]
async fn playlists_are_copied_before_leaving() {
    let p = paired().await;
    // The other side has three songs: this computer already has one (same name and length) and
    // lacks two
    let mut ids = vec![];
    for t in ["Alpha", "Beta"] {
        let j = p.home.post("/imports", Some(&p.h), url(t)).await.1;
        ids.push(
            poll("prepared", &p.home, &job(&j), &p.h, |v| v["state"] == "done").await["song_id"]
                .as_str()
                .unwrap()
                .to_string(),
        );
    }
    let l = p.home.post("/playlists", Some(&p.h), json!({"name": "Weekend"})).await.1["id"]
        .as_str()
        .unwrap()
        .to_string();
    for s in [&ids[0], "song-1", &ids[1]] {
        assert_eq!(
            p.home
                .post(&format!("/playlists/{l}/items"), Some(&p.h), json!({"song_id": s}))
                .await
                .0,
            201
        );
    }
    assert_eq!(
        p.home
            .call(Method::PATCH, "/compute/share", Some(&p.h), json!({"playlists": ["nope"]}))
            .await
            .0,
        404
    );
    p.home.call(Method::PATCH, "/compute/share", Some(&p.h), json!({"playlists": [l]})).await;
    let v = p.away.get("/compute/host/playlists", Some(&p.a)).await.1;
    assert_eq!(
        (&v[0]["name"], &v[0]["count"], &v[0]["missing"]),
        (&json!("Weekend"), &json!(3), &json!(2))
    );
    assert!(v[0]["missing_bytes"].as_f64().unwrap() > 0.0);
    assert_eq!(p.away.get("/compute/host/sync", Some(&p.a)).await.1, json!(null));
    // Disconnect midway and continue fetching after a restart
    p.link.limit.store(500_000, SeqCst);
    let (st, v) = p.away.post("/compute/host/sync", Some(&p.a), json!({"playlist_ids": [l]})).await;
    assert_eq!((st.as_u16(), &v["state"]), (202, &json!("running")));
    let v = poll("synced", &p.away, "/compute/host/sync", &p.a, |v| v["state"] == "done").await;
    assert_eq!((&v["done"], &v["total"], &v["error"]), (&json!(3), &json!(3), &json!(null)));
    assert_eq!(p.link.limit.load(SeqCst), 0);
    assert!(p.link.saw("range: bytes=") >= 1);
    let lists = p.away.get("/playlists", Some(&p.a)).await.1;
    assert_eq!((lists.as_array().unwrap().len(), &lists[0]["name"]), (1, &json!("Weekend")));
    let path = format!("/playlists/{}", lists[0]["id"].as_str().unwrap());
    let names = |v: &Value| {
        v["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["song"]["title"].as_str().unwrap().to_string())
            .collect::<Vec<_>>()
    };
    let mine =
        p.away.get("/songs/song-1", Some(&p.a)).await.1["title"].as_str().unwrap().to_string();
    assert_eq!(
        names(&p.away.get(&path, Some(&p.a)).await.1),
        ["Alpha".to_string(), mine, "Beta".into()]
    );
    // Syncing again fetches nothing and adds no extra playlists
    assert_eq!(p.away.get("/compute/host/playlists", Some(&p.a)).await.1[0]["missing"], 0);
    p.away.post("/compute/host/sync", Some(&p.a), json!({"playlist_ids": [l]})).await;
    poll("synced again", &p.away, "/compute/host/sync", &p.a, |v| v["state"] == "done").await;
    assert_eq!(p.away.get("/playlists", Some(&p.a)).await.1.as_array().unwrap().len(), 1);
    // Explain why for playlists that are not shared
    p.away.post("/compute/host/sync", Some(&p.a), json!({"playlist_ids": ["other"]})).await;
    assert_eq!(
        poll("not shared", &p.away, "/compute/host/sync", &p.a, |v| v["state"] == "failed").await["error"]
            ["code"],
        "not_found"
    );
    p.home.stop().await;
    p.away.stop().await;
}

/// Share the library and connect. `jobs` is the jobs handed to the other side.
async fn join(
    from: &Server,
    t: &str,
    to: &Server,
    h: &str,
    at: &str,
    jobs: &[&str],
    download: &str,
) -> (u16, Value) {
    assert_eq!(
        to.call(Method::PATCH, "/compute/share", Some(h), json!({"library": true})).await.0,
        200
    );
    let c = code(to, h).await;
    let (st, v) = from
        .post(
            "/compute/host",
            Some(t),
            json!({"url": at, "code": c, "for": jobs, "download": download}),
        )
        .await;
    (st.as_u16(), v)
}
async fn made(s: &Server, t: &str, title: &str) -> String {
    let j = s.post("/imports", Some(t), url(title)).await.1;
    poll("made", s, &job(&j), t, |v| v["state"] == "done").await["song_id"]
        .as_str()
        .unwrap()
        .to_string()
}
async fn listed(s: &Server, t: &str, title: &str) -> Option<Value> {
    s.get("/songs?limit=200", Some(t)).await.1["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["title"] == title)
        .cloned()
}
async fn until(what: &str, f: impl AsyncFn() -> bool) {
    for _ in 0..600 {
        if f().await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("timeout: {what}");
}
async fn sync(s: &Server, t: &str) {
    assert_eq!(s.post("/compute/library/sync", Some(t), json!({})).await.0, 200);
}

/// Songs stored on the other computer: listed first, downloaded only when requested, and new songs
/// are sent over.
#[tokio::test]
async fn songs_live_on_the_other_computer() {
    let (home, away) = (start(Opts::default()).await, start(Opts::default()).await);
    template(&home);
    template(&away);
    let ((h, _), (a, _)) = (home.owner().await, away.owner().await);
    let (one, two) = (made(&home, &h, "Alpha").await, made(&home, &h, "Beta").await);
    let before = made(&away, &a, "Original").await;
    let link = Link::to(home.port).await;
    // Without a shared library it cannot be the library host
    let c = code(&home, &h).await;
    assert_eq!(
        away.post(
            "/compute/host",
            Some(&a),
            json!({"url": link.url(), "code": c, "for": ["library"]})
        )
        .await
        .1["code"],
        "feature_disabled"
    );
    assert_eq!(
        home.get("/compute/share", Some(&h)).await.1["clients"],
        json!([]),
        "no unused pairing is left behind"
    );
    let (st, v) = join(&away, &a, &home, &h, &link.url(), &["library"], "on_demand").await;
    assert_eq!(st, 200, "{v}");
    assert_eq!(
        away.get("/compute/host", Some(&a)).await.1,
        json!(null),
        "only the library, not the processing"
    );
    // Credentials do not leak and the URL cannot be changed
    let v = away.get("/settings", Some(&a)).await.1;
    assert_eq!(
        (&v["library_host"]["token"], &v["library_host"]["download"]),
        (&json!(""), &json!("on_demand"))
    );
    assert_eq!(
        away.call(
            Method::PATCH,
            "/settings",
            Some(&a),
            json!({"library_host": {"url": "http://127.0.0.1:9"}})
        )
        .await
        .0,
        400
    );
    until("listed", async || {
        listed(&away, &a, "Alpha").await.is_some() && listed(&away, &a, "Beta").await.is_some()
    })
    .await;
    let s = listed(&away, &a, "Alpha").await.unwrap();
    assert_eq!(
        (&s["away"], &s["readiness"]["playable"], &s["stems"]),
        (&json!(true), &json!(false), &json!({}))
    );
    assert_eq!(away.get(&format!("/songs/{one}/files/cover.jpg"), Some(&a)).await.0, 200);
    assert_eq!(away.get(&format!("/songs/{one}/files/original.flac"), Some(&a)).await.0, 404);
    let v = away.get("/compute/library", Some(&a)).await.1;
    assert_eq!(
        (&v["online"], &v["older"], &v["to_send"]),
        (&json!(true), &json!(1), &json!(0)),
        "{v}"
    );
    assert!(v["missing_bytes"].as_f64().unwrap() > 0.0);
    assert!(!away.dir.join("library").join(&one).exists());
    // Request a song: add automatically after fetching, keeping the key change; continue after a
    // disconnect
    link.limit.store(500_000, SeqCst);
    let mut stage = away.ws(json!({"kind": "stage", "token": a})).await;
    stage
        .send(json!({"type": "enqueue", "song_id": one, "key": 3, "next": false, "singers": []}))
        .await;
    let r = stage
        .room("queued", |r| {
            r["current"]["song"]["id"] == json!(one)
                || r["queue"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|q| q["song"]["id"] == json!(one) && q["job_id"].is_null())
        })
        .await;
    let item = r["queue"]
        .as_array()
        .unwrap()
        .iter()
        .find(|q| q["song"]["id"] == json!(one))
        .cloned()
        .unwrap_or(r["current"].clone());
    assert_eq!(item["key"], 3, "{item}");
    assert!(link.saw("range: bytes=") >= 1);
    let s = listed(&away, &a, "Alpha").await.unwrap();
    assert_eq!((&s["away"], &s["readiness"]["playable"]), (&json!(false), &json!(true)));
    assert!(
        away.get("/imports", Some(&a))
            .await
            .1
            .as_array()
            .unwrap()
            .iter()
            .any(|j| j["library_song"] == json!(one)),
        "the queue can show the download"
    );
    // New songs are sent over automatically; existing ones wait for the user to decide
    made(&away, &a, "New song").await;
    until("sent", async || listed(&home, &h, "New song").await.is_some()).await;
    assert!(listed(&home, &h, "Original").await.is_none());
    away.post("/compute/library/sync", Some(&a), json!({"older": true})).await;
    until("older", async || listed(&home, &h, "Original").await.is_some()).await;
    // Renamed on the library host: follow if unchanged here, keep if changed
    home.call(Method::PATCH, &format!("/songs/{one}"), Some(&h), json!({"title": "Alpha changed"}))
        .await;
    // Do not replace while playing; replace after playback
    for _ in 0..3 {
        sync(&away, &a).await;
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
    assert!(listed(&away, &a, "Alpha changed").await.is_none());
    stage.send(json!({"type": "skip"})).await;
    stage.room("stopped", |r| r["current"].is_null()).await;
    until("not replaced while in use, then updated", async || {
        sync(&away, &a).await;
        listed(&away, &a, "Alpha changed").await.is_some()
    })
    .await;
    away.call(Method::PATCH, &format!("/songs/{one}"), Some(&a), json!({"title": "Changed here"}))
        .await;
    home.call(Method::PATCH, &format!("/songs/{one}"), Some(&h), json!({"title": "Changed again"}))
        .await;
    until("kept", async || {
        sync(&away, &a).await;
        let i = one.clone();
        away.app()
            .db
            .read(move |c| {
                Ok(c.query_row(
                    "SELECT rev=latest AND rev<>local_rev FROM library_songs WHERE id=?1",
                    [i],
                    |r| r.get::<_, bool>(0),
                )?)
            })
            .await
            .unwrap()
    })
    .await;
    assert!(
        listed(&away, &a, "Changed here").await.is_some()
            && listed(&away, &a, "Changed again").await.is_none()
    );
    // Change to download everything
    assert_eq!(
        away.call(
            Method::PATCH,
            "/settings",
            Some(&a),
            json!({"library_host": {"download": "all"}})
        )
        .await
        .0,
        200
    );
    until("everything", async || {
        listed(&away, &a, "Beta").await.is_some_and(|s| s["away"] == false)
    })
    .await;
    // Delete the file on this computer: still listed, and not fetched back by itself
    assert_eq!(
        away.call(Method::DELETE, &format!("/songs/{two}"), Some(&a), Value::Null).await.0,
        204
    );
    until("listed again", async || {
        listed(&away, &a, "Beta").await.is_some_and(|s| s["away"] == true)
    })
    .await;
    sync(&away, &a).await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(listed(&away, &a, "Beta").await.unwrap()["away"], true);
    // Still there after rescanning the library and reopening; downloaded songs work as usual while
    // disconnected
    away.app().scan_library(true).await.unwrap();
    assert!(listed(&away, &a, "Beta").await.is_some());
    link.set(false);
    let away = start(Opts { dir: Some(away.pause().await), ..Default::default() }).await;
    assert_eq!(listed(&away, &a, "Beta").await.unwrap()["away"], true);
    assert_eq!(listed(&away, &a, "New song").await.unwrap()["readiness"]["playable"], true);
    until("offline", async || {
        away.get("/compute/library", Some(&a)).await.1["error"]["code"] == "offline"
    })
    .await;
    link.set(true);
    // Deleted on the library host: ones not downloaded disappear, downloaded ones stay and are not
    // sent back
    for t in ["Beta", "New song"] {
        let id = listed(&home, &h, t).await.unwrap()["id"].as_str().unwrap().to_string();
        assert_eq!(
            home.call(Method::DELETE, &format!("/songs/{id}"), Some(&h), Value::Null).await.0,
            204
        );
    }
    until("gone", async || {
        sync(&away, &a).await;
        listed(&away, &a, "Beta").await.is_none()
    })
    .await;
    assert!(
        listed(&away, &a, "New song").await.is_some()
            && listed(&home, &h, "New song").await.is_none()
    );
    // Disconnect: songs that are only listed are removed
    let three = made(&home, &h, "Gamma").await;
    away.call(
        Method::PATCH,
        "/settings",
        Some(&a),
        json!({"library_host": {"download": "on_demand"}}),
    )
    .await;
    until("Gamma", async || {
        sync(&away, &a).await;
        listed(&away, &a, "Gamma").await.is_some()
    })
    .await;
    assert_eq!(away.call(Method::DELETE, "/compute/library", Some(&a), Value::Null).await.0, 204);
    until("removed", async || away.get(&format!("/songs/{three}"), Some(&a)).await.0 == 404).await;
    assert!(
        listed(&away, &a, "Changed here").await.is_some()
            && away.dir.join("library").join(&before).exists()
    );
    assert_eq!(away.get("/compute/library", Some(&a)).await.1, json!(null));
    until("unpaired", async || {
        home.get("/compute/share", Some(&h)).await.1["clients"] == json!([])
    })
    .await;
    home.stop().await;
    away.stop().await;
}

/// Room → library host → processing: a relay of three computers, with review in the room.
#[tokio::test]
async fn new_songs_pass_through_the_library_to_the_worker() {
    let (stage, store, worker) =
        (start(Opts::default()).await, start(Opts::default()).await, start(Opts::default()).await);
    for s in [&stage, &store, &worker] {
        template(s);
    }
    let ((a, _), (h, _), (w, _)) = (stage.owner().await, store.owner().await, worker.owner().await);
    let at = |s: &Server| format!("127.0.0.1:{}", s.port);
    let c = code(&worker, &w).await;
    assert_eq!(
        store.post("/compute/host", Some(&h), json!({"url": at(&worker), "code": c})).await.0,
        200
    );
    store
        .call(
            Method::PATCH,
            "/settings",
            Some(&h),
            json!({"models": {"compute_host": {"prefer": true}}}),
        )
        .await;
    // One computer doing two jobs is paired only once
    let (st, v) = join(&stage, &a, &store, &h, &at(&store), &["process", "library"], "all").await;
    assert_eq!((st, v["path"].as_array().unwrap().len()), (200, 2), "{v}");
    assert_eq!(
        store.get("/compute/share", Some(&h)).await.1["clients"].as_array().unwrap().len(),
        1
    );
    stage
        .call(
            Method::PATCH,
            "/settings",
            Some(&a),
            json!({"models": {"compute_host": {"prefer": true}}}),
        )
        .await;
    let j = stage.post("/imports", Some(&a), url("Relay")).await.1;
    let v = poll("relayed", &stage, &job(&j), &a, |v| v["state"] == "done").await;
    assert!(song(&stage, &v["song_id"]).await.unwrap().readiness.playable);
    assert!(
        worker
            .get("/imports", Some(&w))
            .await
            .1
            .as_array()
            .unwrap()
            .iter()
            .any(|j| j["title"] == "Relay"),
        "done by the worker"
    );
    until("kept in the library", async || listed(&store, &h, "Relay").await.is_some()).await;
    // Review is asked only once in the room, and the library host can see it too afterwards
    let j = stage.post("/imports", Some(&a), url("confirm-8")).await.1;
    let v = poll("asked", &stage, &job(&j), &a, |v| v["state"] == "done").await;
    assert!(v["review"].is_object(), "{v}");
    assert!(listed(&store, &h, "confirm-8").await.is_none());
    assert_eq!(
        stage
            .post(
                &format!("{}/confirm", job(&j)),
                Some(&a),
                json!({"title": "Reviewed", "artist": "Someone"})
            )
            .await
            .0,
        202
    );
    until("checked", async || {
        sync(&stage, &a).await;
        listed(&store, &h, "Reviewed").await.is_some()
    })
    .await;
    until("one copy", async || stage.get("/compute/library", Some(&a)).await.1["to_send"] == 0)
        .await;
    for (s, t) in [(&stage, &a), (&store, &h)] {
        assert_eq!(
            s.get("/songs?limit=200", Some(t)).await.1["items"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|x| x["title"] == "Relay" || x["title"] == "Reviewed")
                .count(),
            2
        );
    }
    // A cancel is passed all the way to the processing computer
    let j = stage.post("/imports", Some(&a), url("Cancelled")).await.1;
    until("at the worker", async || {
        worker
            .get("/imports", Some(&w))
            .await
            .1
            .as_array()
            .unwrap()
            .iter()
            .any(|j| j["title"] == "Cancelled" && j["state"] == "running")
    })
    .await;
    stage.call(Method::DELETE, &job(&j), Some(&a), Value::Null).await;
    until("cancelled there", async || {
        worker
            .get("/imports", Some(&w))
            .await
            .1
            .as_array()
            .unwrap()
            .iter()
            .any(|j| j["title"] == "Cancelled" && j["state"] == "cancelled")
    })
    .await;
    // Cannot point back to itself or form a loop
    let (st, v) = join(&worker, &w, &stage, &a, &at(&stage), &["process"], "all").await;
    assert_eq!((st, &v["code"]), (409, &json!("conflict")), "{v}");
    let (st, _) = join(&stage, &a, &stage, &a, &at(&stage), &["process"], "all").await;
    assert_eq!(st, 400);
    // Acting only as the library host is fine too, with processing kept on this computer
    assert_eq!(stage.call(Method::DELETE, "/compute/host", Some(&a), Value::Null).await.0, 204);
    sync(&stage, &a).await;
    until("still paired", async || {
        stage.get("/compute/library", Some(&a)).await.1["online"] == true
    })
    .await;
    assert_eq!(
        store.get("/compute/share", Some(&h)).await.1["clients"].as_array().unwrap().len(),
        1
    );
    // Adding processing back on the same computer needs no new pairing
    assert_eq!(
        stage
            .post("/compute/host", Some(&a), json!({"url": at(&store), "for": ["process"]}))
            .await
            .0,
        200
    );
    for s in [stage, store, worker] {
        s.stop().await;
    }
}

/// One computer in the room and several processing hosts. A host processes one song at a time.
struct Farm {
    away: Server,
    a: String,
    hosts: Vec<(Server, String, Arc<Link>)>,
}
impl Farm {
    async fn new(n: usize, step: u64) -> Self {
        let away = start(Opts::default()).await;
        template(&away);
        let (a, _) = away.owner().await;
        let mut hosts = vec![];
        for _ in 0..n {
            let s = start(Opts {
                step,
                patch: json!({"models": {"parallel_jobs": 1}}),
                ..Default::default()
            })
            .await;
            template(&s);
            let (h, _) = s.owner().await;
            let link = Link::to(s.port).await;
            let c = code(&s, &h).await;
            let (st, v) =
                away.post("/compute/host", Some(&a), json!({"url": link.url(), "code": c})).await;
            assert_eq!(st, 200, "{v}");
            hosts.push((s, h, link));
        }
        Self { away, a, hosts }
    }
    fn at(&self, n: usize) -> String {
        format!("http://{}", self.hosts[n].2.url())
    }
    async fn send(&self, title: &str) -> Value {
        let (st, v) = self.away.post("/imports", Some(&self.a), url(title)).await;
        assert_eq!(st, 202, "{v}");
        v
    }
    async fn see(&self, what: &str, j: &Value, f: impl Fn(&Value) -> bool) -> Value {
        poll(what, &self.away, &job(j), &self.a, f).await
    }
    /// The jobs that computer received: (title, state).
    async fn jobs(&self, n: usize) -> Vec<(String, String)> {
        let (s, h, _) = &self.hosts[n];
        s.get("/imports", Some(h))
            .await
            .1
            .as_array()
            .unwrap()
            .iter()
            .map(|j| (j["title"].as_str().unwrap().into(), j["state"].as_str().unwrap().into()))
            .collect()
    }
    /// The host processing this song.
    async fn holder(&self, title: &str) -> usize {
        for _ in 0..400 {
            for n in 0..self.hosts.len() {
                if self.jobs(n).await.iter().any(|j| j.0 == title && j.1 == "running") {
                    return n;
                }
            }
            tokio::time::sleep(Duration::from_millis(15)).await;
        }
        panic!("nobody works on {title}");
    }
    async fn copies(&self, title: &str) -> usize {
        self.away.get("/songs?limit=200", Some(&self.a)).await.1["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|x| x["title"] == title)
            .count()
    }
    fn patience(&self, ms: u64) {
        self.away.app().remote.alone_ms.store(ms, SeqCst);
    }
    async fn stop(self) {
        self.away.stop().await;
        for (s, _, _) in self.hosts {
            s.stop().await;
        }
    }
}

#[tokio::test]
async fn several_computers_share_the_new_songs() {
    let f = Farm::new(2, 25).await;
    let v = f.away.get("/compute/hosts", Some(&f.a)).await.1;
    assert_eq!(
        (
            v.as_array().unwrap().len(),
            &v[0]["url"],
            &v[1]["url"],
            &v[1]["status"]["online"],
            &v[1]["status"]["parallel"]
        ),
        (2, &json!(f.at(0)), &json!(f.at(1)), &json!(true), &json!(1)),
        "{v}"
    );
    for h in &f.away.app().settings().models.compute_hosts {
        assert!(!v.to_string().contains(&h.token) && !h.id.is_empty());
    }
    let (m, _) = f.away.account("M", Role::Member).await;
    assert_eq!(
        (
            f.away.get("/compute/hosts", Some(&m)).await.0.as_u16(),
            f.away.get("/compute/hosts", None).await.0.as_u16()
        ),
        (403, 401)
    );
    let mut all = vec![];
    for t in ["One", "Two", "Three", "Four"] {
        all.push(f.send(t).await);
    }
    // One song per host and the rest queue here, not piled onto one of them
    let mut most = [0, 0];
    loop {
        for (n, most) in most.iter_mut().enumerate() {
            *most = (*most).max(
                f.jobs(n)
                    .await
                    .iter()
                    .filter(|j| ["queued", "running"].contains(&j.1.as_str()))
                    .count(),
            );
        }
        let v = f.away.get("/imports", Some(&f.a)).await.1;
        assert!(v.as_array().unwrap().iter().all(|j| j["state"] != "failed"), "{v}");
        if v.as_array().unwrap().iter().all(|j| j["state"] == "done") {
            break;
        }
    }
    assert_eq!(most, [1, 1]);
    let (x, y) = (f.jobs(0).await, f.jobs(1).await);
    assert_eq!((x.len(), y.len()), (2, 2), "{x:?} {y:?}");
    for (j, t) in all.iter().zip(["One", "Two", "Three", "Four"]) {
        assert!(f.see("done", j, |v| v["state"] == "done").await["host"].is_string());
        assert_eq!(
            (f.copies(t).await, x.iter().chain(&y).filter(|j| j.0 == t).count()),
            (1, 1),
            "{t}"
        );
    }
    // One is busy with its own work, so give it to the other
    let busy = &f.hosts[0];
    for t in ["Busy one", "Busy two"] {
        busy.0.post("/imports", Some(&busy.1), url(t)).await;
    }
    until("noticed", async || {
        f.away.get("/compute/hosts", Some(&f.a)).await.1[0]["status"]["busy"] == 2
    })
    .await;
    f.send("Make way").await;
    assert_eq!(f.holder("Make way").await, 1);
    // Jobs waiting for the user to decide on a model take no slot
    let j = f.send("nomodel").await;
    f.see("asks", &j, |v| v["needs_models"].is_object() || v["state"] == "waiting_for_models")
        .await;
    let j = f.send("Later").await;
    f.see("not blocked", &j, |v| v["state"] == "done").await;
    f.stop().await;
}

#[tokio::test]
async fn songs_move_when_a_computer_stops_working() {
    let f = Farm::new(2, 60).await;
    f.patience(600);
    // Shut down midway: start over on another one
    let j = f.send("Shutdown").await;
    let n = f.holder("Shutdown").await;
    f.hosts[n].2.set(false);
    assert_eq!(
        f.see("waits first", &j, |v| v["state"] == "waiting_for_host").await["error"]["code"],
        "offline"
    );
    let v = f.see("moved", &j, |v| v["state"] == "done").await;
    assert_eq!((&v["id"], f.copies("Shutdown").await), (&j["id"], 1));
    assert_eq!(f.jobs(1 - n).await, [("Shutdown".to_string(), "done".to_string())]);
    // While it is not back yet, new songs go straight to the other one
    let j = f.send("Direct").await;
    assert_eq!(f.holder("Direct").await, 1 - n);
    f.see("done", &j, |v| v["state"] == "done").await;
    // Wait when both are gone, and continue when either returns
    f.hosts[1 - n].2.set(false);
    let j = f.send("Neither").await;
    f.see("waiting", &j, |v| v["state"] == "waiting_for_host").await;
    f.hosts[1 - n].2.set(true);
    f.away.post(&format!("{}/retry", job(&j)), Some(&f.a), Value::Null).await;
    f.see("back", &j, |v| v["state"] == "done").await;
    f.hosts[n].2.set(true);
    // Songs requested for a room are done here when no other host is available
    for h in &f.hosts {
        h.2.set(false);
    }
    f.away
        .call(Method::PATCH, "/settings", Some(&f.a), json!({"party": {"autoplay": false}}))
        .await;
    let j = f.away.post("/imports", Some(&f.a), json!({"source": {"type": "url", "url": "https://www.youtube.com/watch?v=party"}, "title": "Room", "enqueue_room": "local"})).await.1;
    assert_eq!(f.see("made here", &j, |v| v["state"] == "done").await["host"], Value::Null);
    f.stop().await;
}

#[tokio::test]
async fn a_short_interruption_stays_on_the_same_computer() {
    let f = Farm::new(2, 60).await;
    let j = f.send("Dropout").await;
    let n = f.holder("Dropout").await;
    f.hosts[n].2.set(false);
    f.see("lost", &j, |v| v["state"] == "waiting_for_host").await;
    f.hosts[n].2.set(true);
    f.see("done", &j, |v| v["state"] == "done").await;
    assert_eq!(
        (
            f.jobs(n).await.len(),
            f.jobs(1 - n).await.len(),
            f.hosts[n].2.saw("post /api/v1/compute/jobs?"),
            f.copies("Dropout").await
        ),
        (1, 0, 1, 1)
    );
    // Continue with the same one after reopening
    let j = f.send("Restart").await;
    let n = f.holder("Restart").await;
    let Farm { away, a, hosts } = f;
    let away = start(Opts { dir: Some(away.pause().await), ..Default::default() }).await;
    let f = Farm { away, a, hosts };
    f.see("after restart", &j, |v| v["state"] == "done").await;
    assert!(f.jobs(1 - n).await.iter().all(|j| j.0 != "Restart"));
    f.stop().await;
}

#[tokio::test]
async fn songs_move_when_a_pairing_ends() {
    let f = Farm::new(3, 60).await;
    // The other side unpairs
    let j = f.send("Unpaired").await;
    let n = f.holder("Unpaired").await;
    let (s, h, _) = &f.hosts[n];
    let id =
        s.get("/compute/share", Some(h)).await.1["clients"][0]["id"].as_str().unwrap().to_string();
    s.call(Method::DELETE, &format!("/compute/share/clients/{id}"), Some(h), Value::Null).await;
    f.see("moved", &j, |v| {
        assert_ne!(v["state"], "failed", "{v}");
        v["state"] == "done"
    })
    .await;
    assert_eq!((f.jobs(n).await[0].1.as_str(), f.copies("Unpaired").await), ("cancelled", 1));
    // This computer removes one of them
    let j = f.send("Removed").await;
    let n = f.holder("Removed").await;
    assert_eq!(
        f.away
            .call(Method::DELETE, "/compute/host?url=http://10.0.0.9", Some(&f.a), Value::Null)
            .await
            .0,
        404
    );
    assert_eq!(
        f.away
            .call(
                Method::DELETE,
                &format!("/compute/host?url={}", f.at(n)),
                Some(&f.a),
                Value::Null
            )
            .await
            .0,
        204
    );
    f.see("moved", &j, |v| {
        assert_ne!(v["state"], "failed", "{v}");
        v["state"] == "done"
    })
    .await;
    until("stopped there", async || {
        f.jobs(n).await.iter().any(|j| j.0 == "Removed" && j.1 == "cancelled")
    })
    .await;
    let left = f.away.get("/compute/hosts", Some(&f.a)).await.1;
    assert!(
        left.as_array().unwrap().len() == 2
            && left.as_array().unwrap().iter().all(|h| h["url"] != f.at(n))
    );
    // The same computer with a new URL replaces the old entry and does not count as two
    let (s, h, _) = &f.hosts[n];
    for _ in 0..2 {
        let link = Link::to(s.port).await;
        let c = code(s, h).await;
        assert_eq!(
            f.away.post("/compute/host", Some(&f.a), json!({"url": link.url(), "code": c})).await.0,
            200
        );
        let v = f.away.get("/compute/hosts", Some(&f.a)).await.1;
        assert_eq!(
            (v.as_array().unwrap().len(), &v[2]["url"]),
            (3, &json!(format!("http://{}", link.url())))
        );
    }
    // All disconnected: unfinished ones explain why
    let j = f.send("Last").await;
    f.holder("Last").await;
    assert_eq!(f.away.call(Method::DELETE, "/compute/host", Some(&f.a), Value::Null).await.0, 204);
    assert_eq!(
        f.see("ended", &j, |v| v["state"] == "failed").await["error"]["code"],
        "worker_unavailable"
    );
    assert_eq!(f.away.get("/compute/hosts", Some(&f.a)).await.1, json!([]));
    f.stop().await;
}

/// Over the limit, remove the files not sung for the longest; ones in use, changed or not confirmed
/// are all kept.
#[tokio::test]
async fn downloaded_songs_are_cleaned_up_by_when_they_were_sung() {
    let (home, away) = (start(Opts::default()).await, start(Opts::default()).await);
    template(&home);
    template(&away);
    let ((h, _), (a, _)) = (home.owner().await, away.owner().await);
    let mut ids = vec![];
    for t in ["Old", "New", "Never sung", "Changed", "Queued", "Processing", "Playing"] {
        ids.push(made(&home, &h, t).await);
    }
    let [old, new, never, edited, queued, working, playing] = &ids[..] else { unreachable!() };
    let own = made(&away, &a, "Only here").await;
    // The later reprocessing takes a long time
    let away =
        start(Opts { dir: Some(away.pause().await), step: 3000, ..Default::default() }).await;
    let link = Link::to(home.port).await;
    assert_eq!(join(&away, &a, &home, &h, &link.url(), &["library"], "all").await.0, 200);
    // A new connection defaults to 20 GB
    assert_eq!(away.get("/settings", Some(&a)).await.1["library_host"]["keep_gb"], 20.0);
    away.call(Method::PATCH, "/settings", Some(&a), json!({"party": {"autoplay": false}})).await;
    let file = |id: &str| away.dir.join("library").join(id).join("song.json").exists();
    let here = async |id: &str| {
        away.get(&format!("/songs/{id}"), Some(&a)).await.1["away"] == false && file(id)
    };
    let gone = async |id: &str| {
        away.get(&format!("/songs/{id}"), Some(&a)).await.1["away"] == true && !file(id)
    };
    until("all here", async || {
        for id in &ids {
            if !here(id).await {
                return false;
            }
        }
        true
    })
    .await;
    let day = 86_400_000.0;
    let set =
        async |sql: String| away.app().db.write(move |c| Ok(c.execute_batch(&sql)?)).await.unwrap();
    // Recently downloaded ones are left alone, so backdate them
    set(format!("UPDATE library_songs SET got_at=got_at-{day}")).await;
    let now = kara_server::util::now_ms();
    // Treat the identical demo songs both computers already had as just sung
    set(format!("UPDATE songs SET last_played_at={now}")).await;
    set(format!("UPDATE songs SET last_played_at=NULL WHERE id='{never}'")).await;
    for (id, at) in
        [(old, 9.0), (new, 2.0), (edited, 30.0), (queued, 40.0), (working, 50.0), (playing, 60.0)]
    {
        set(format!(
            "UPDATE songs SET play_count=3,last_played_at={} WHERE id='{id}'",
            now - at * day
        ))
        .await;
    }
    set(format!("UPDATE library_songs SET got_at={} WHERE id='{never}'", now - 5.0 * day)).await;
    away.call(
        Method::PATCH,
        &format!("/songs/{edited}"),
        Some(&a),
        json!({"title": "Edited here"}),
    )
    .await;
    let mut stage = away.ws(json!({"kind": "stage", "token": a})).await;
    stage.send(json!({"type": "enqueue", "song_id": queued, "next": false, "singers": []})).await;
    stage.room("queued", |r| r.to_string().contains(queued.as_str())).await;
    assert_eq!(
        away.get(&format!("/songs/{playing}/files/instrumental.flac"), Some(&a)).await.0,
        200
    );
    assert!(
        [201, 204, 200].contains(
            &away
                .call(Method::PUT, &format!("/me/favorites/{old}"), Some(&a), Value::Null)
                .await
                .0
                .as_u16()
        )
    );
    let list = away.post("/playlists", Some(&a), json!({"name": "Single"})).await.1["id"]
        .as_str()
        .unwrap()
        .to_string();
    away.post(&format!("/playlists/{list}/items"), Some(&a), json!({"song_id": old})).await;
    let size = away.app().db.read(|c| Ok(c.query_row("SELECT MIN(bytes),MAX(bytes) FROM library_songs WHERE id<>'song-0' AND id IN (SELECT id FROM songs)", [], |r| Ok((r.get::<_, f64>(0)?, r.get::<_, f64>(1)?)))?)).await.unwrap();
    let used =
        async || away.get("/compute/library", Some(&a)).await.1["used_bytes"].as_f64().unwrap();
    let total = used().await;
    assert!(total >= 7.0 * size.1 * 0.9, "{total} {size:?}");
    let limit = async |bytes: f64, how: &str| {
        assert_eq!(
            away.call(
                Method::PATCH,
                "/settings",
                Some(&a),
                json!({"library_host": {"keep_gb": bytes / 1e9, "download": how}})
            )
            .await
            .0,
            200
        )
    };
    let settle = async || {
        for _ in 0..4 {
            sync(&away, &a).await;
            tokio::time::sleep(Duration::from_millis(120)).await;
        }
    };
    // No cleanup when downloading everything, with no limit, or while unreachable
    limit(1.0, "all").await;
    settle().await;
    assert_eq!(used().await, total);
    link.set(false);
    until("offline", async || {
        sync(&away, &a).await;
        away.get("/compute/library", Some(&a)).await.1["online"] == false
    })
    .await;
    limit(total - 1000.0, "on_demand").await;
    settle().await;
    assert_eq!(used().await, total);
    // Once connected, start with the longest unsung and stop as soon as it is under the limit
    let j = away
        .app()
        .services
        .imports
        .reprocess(working, vec![kara_core::Stage::Align], None)
        .await
        .unwrap();
    link.set(true);
    until("the oldest is removed", async || {
        sync(&away, &a).await;
        gone(old).await
    })
    .await;
    settle().await;
    for id in &ids[1..] {
        assert!(here(id).await, "{id}");
    }
    let v = away.get(&format!("/songs/{old}"), Some(&a)).await.1;
    assert_eq!(
        (&v["title"], &v["play_count"], &v["readiness"]["playable"], &v["stems"]),
        (&json!("Old"), &json!(3), &json!(false), &json!({})),
        "{v}"
    );
    assert_eq!(
        away.get(&format!("/playlists/{list}"), Some(&a)).await.1["items"][0]["song"]["id"],
        json!(old)
    );
    assert!(
        away.app()
            .db
            .read({
                let i = old.clone();
                move |c| Ok(c.prepare("SELECT 1 FROM favorites WHERE song_id=?1")?.exists([i])?)
            })
            .await
            .unwrap()
    );
    link.set(false);
    assert_eq!(
        away.get(&format!("/songs/{old}/files/cover.jpg"), Some(&a)).await.0,
        200,
        "the cover stays"
    );
    link.set(true);
    // A tiny limit: only the two never sung and sung more recently can be removed
    limit(1.0, "on_demand").await;
    until("the rest", async || {
        sync(&away, &a).await;
        gone(new).await && gone(never).await
    })
    .await;
    settle().await;
    for (id, why) in [
        (edited, "changed here"),
        (working, "being processed"),
        (queued, "in the queue"),
        (playing, "being played"),
        (&own, "only here"),
    ] {
        assert!(here(id).await, "{why}");
    }
    // The one just sung is also kept for now
    stage.send(json!({"type": "play"})).await;
    stage.room("singing", |r| r["current"]["song"]["id"] == json!(queued)).await;
    stage.send(json!({"type": "skip"})).await;
    stage.room("sung", |r| r["current"].is_null()).await;
    away.app().services.imports.housekeeping().await;
    settle().await;
    assert!(here(queued).await);
    let _ = away.app().services.imports.cancel(&j.id).await;
    // The test import and export each have their own library cache, which is reread only on export
    let only = kara_core::ExportOptions {
        song_ids: vec![own.clone()],
        playlist_id: None,
        video: false,
        original: false,
    };
    away.app().services.archives.export(only, None).await.unwrap();
    // Requesting it downloads it again, and it is not removed again right away
    stage.send(json!({"type": "enqueue", "song_id": old, "next": false, "singers": []})).await;
    let back = |i: &Value| i["song"]["id"] == json!(old) && i["job_id"].is_null();
    stage
        .room("downloaded again", |r| {
            back(&r["current"]) || r["queue"].as_array().unwrap().iter().any(back)
        })
        .await;
    settle().await;
    assert!(here(old).await);
    // A song already deleted on the library host is the only copy
    for id in [new, never] {
        let (st, j) = away
            .post("/imports", Some(&a), json!({"source": {"type": "library", "song_id": id}}))
            .await;
        assert_eq!(st, 202, "{j}");
        poll("fetched", &away, &job(&j), &a, |v| v["state"] == "done").await;
        assert!(here(id).await);
    }
    assert_eq!(
        home.call(Method::DELETE, &format!("/songs/{new}"), Some(&h), Value::Null).await.0,
        204
    );
    set(format!("UPDATE library_songs SET got_at=got_at-{day} WHERE got_at>0")).await;
    away.app().services.imports.housekeeping().await;
    until("still in the library", async || {
        sync(&away, &a).await;
        gone(never).await
    })
    .await;
    assert_eq!((here(new).await, here(old).await), (true, true));
    away.stop().await;
    home.stop().await;
}

/// Songs in use from before are not suddenly cleaned up; after a limit is set, ones downloaded
/// earlier count too.
#[tokio::test]
async fn an_existing_library_has_no_limit_until_one_is_chosen() {
    let (home, away) = (start(Opts::default()).await, start(Opts::default()).await);
    template(&home);
    let ((h, _), (a, _)) = (home.owner().await, away.owner().await);
    let id = made(&home, &h, "Downloaded before").await;
    let at = format!("127.0.0.1:{}", home.port);
    assert_eq!(join(&away, &a, &home, &h, &at, &["library"], "all").await.0, 200);
    let here = async |away: &Server| {
        listed(away, &a, "Downloaded before").await.is_some_and(|s| s["away"] == false)
    };
    until("downloaded", async || here(&away).await).await;
    // A song package no longer changes after one export and import, like a really produced one
    std::fs::copy(
        away.dir.join("library").join(&id).join("song.json"),
        home.dir.join("library").join(&id).join("song.json"),
    )
    .unwrap();
    home.app().scan_library(true).await.unwrap();
    until("same version", async || {
        sync(&away, &a).await;
        let i = id.clone();
        away.app()
            .db
            .read(move |c| {
                Ok(c.query_row(
                    "SELECT rev=latest AND rev=local_rev FROM library_songs WHERE id=?1",
                    [i],
                    |r| r.get::<_, bool>(0),
                )?)
            })
            .await
            .unwrap()
    })
    .await;
    // Data from before the update: no limit and no download times
    away.app().db.write(|c| Ok(c.execute("UPDATE library_songs SET got_at=0", [])?)).await.unwrap();
    assert_eq!(
        away.call(
            Method::PATCH,
            "/settings",
            Some(&a),
            json!({"library_host": {"download": "on_demand"}})
        )
        .await
        .0,
        200
    );
    let dir = away.pause().await;
    let p = dir.join("settings.json");
    let mut v: Value = serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
    v["library_host"].as_object_mut().unwrap().remove("keep_gb").unwrap();
    std::fs::write(&p, v.to_string()).unwrap();
    let away = start(Opts { dir: Some(dir), ..Default::default() }).await;
    assert_eq!(away.get("/settings", Some(&a)).await.1["library_host"]["keep_gb"], Value::Null);
    away.app().services.imports.housekeeping().await;
    for _ in 0..4 {
        sync(&away, &a).await;
        tokio::time::sleep(Duration::from_millis(120)).await;
    }
    assert!(here(&away).await);
    // Connecting the same computer again does not change the earlier choices
    assert_eq!(join(&away, &a, &home, &h, &at, &["library"], "on_demand").await.0, 200);
    assert_eq!(away.get("/settings", Some(&a)).await.1["library_host"]["keep_gb"], Value::Null);
    for bad in [0.0, -5.0] {
        assert_eq!(
            away.call(
                Method::PATCH,
                "/settings",
                Some(&a),
                json!({"library_host": {"keep_gb": bad}})
            )
            .await
            .0,
            400
        );
    }
    for g in [json!(20), Value::Null, json!(0.000001)] {
        assert_eq!(
            away.call(
                Method::PATCH,
                "/settings",
                Some(&a),
                json!({"library_host": {"keep_gb": g}})
            )
            .await
            .0,
            200
        );
        if g.is_null() {
            assert_eq!(away.app().settings().library_host.as_ref().unwrap().keep_gb, None);
        }
    }
    until("removed", async || {
        sync(&away, &a).await;
        !here(&away).await
    })
    .await;
    assert!(!away.dir.join("library").join(&id).exists());
    away.stop().await;
    home.stop().await;
}
