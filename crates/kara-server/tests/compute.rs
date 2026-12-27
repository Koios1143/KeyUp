//! 運算主機：兩台伺服器經由可以切斷的連線互相溝通。
mod common;
use common::*;
use kara_core::{Role, Song};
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

/// 兩台之間的網路。可以斷線，也可以在傳了一定的量之後切斷。
struct Link {
    port: u16,
    up: AtomicBool,
    cut: Mutex<CancellationToken>,
    /** 下一次大量下載傳到這裡就斷 */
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
/// 真的 FLAC：匯入時會檢查。雜訊壓不小，檔案才夠大可以傳到一半。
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
    // 完整的圖片：匯入時會真的解開來看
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
    let (home, away) = (start(Opts::default()).await, start(Opts::default()).await);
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
    // 預設關閉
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
    // 錯五次作廢，正確的也不能再用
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
    // 從網際網路以明文連線一律拒絕，連不上回 offline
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
    // 碼只能用一次
    assert_eq!(home.post("/compute/pair", None, json!({"code": c, "name": "y"})).await.0, 403);
    let t = token(&away);
    // 憑證不會出現在任何設定回應，也不能換到別的網址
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
    // 憑證只能用在運算端點；一般登入也不能當成憑證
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
    // 和訪客相同的網址限制，也不能讀這台的檔案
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
    // 沒開放的歌單與歌拿不到
    let l = home.post("/playlists", Some(&h), json!({"name": "秘密"})).await.1["id"]
        .as_str()
        .unwrap()
        .to_string();
    home.post(&format!("/playlists/{l}/items"), Some(&h), json!({"song_id": "song-0"})).await;
    assert_eq!(home.get("/compute/playlists", Some(&t)).await.1, json!([]));
    for p in [format!("/compute/playlists/{l}/songs"), "/compute/songs/song-0/archive".into()] {
        assert_eq!(home.get(&p, Some(&t)).await.0, 404);
    }
    // 關閉分享時拒絕，重新開啟後恢復
    home.call(Method::PATCH, "/compute/share", Some(&h), json!({"enabled": false})).await;
    assert_eq!(home.get("/compute/status", Some(&t)).await.1["code"], "feature_disabled");
    assert_eq!(away.get("/compute/host", Some(&a)).await.1["error"]["code"], "feature_disabled");
    let v = home.call(Method::PATCH, "/compute/share", Some(&h), json!({"enabled": true})).await.1;
    assert_eq!(home.get("/compute/status", Some(&t)).await.0, 200);
    // 撤銷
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
    // 下載 .kara 到一半斷線
    p.link.limit.store(700_000, SeqCst);
    let j = p.away.post("/imports", Some(&p.a), url("遠端")).await.1;
    assert!(j["host"].is_string());
    let done = poll("remote job", &p.away, &job(&j), &p.a, |v| v["state"] == "done").await;
    assert_eq!(
        (&done["id"], &done["title"], &done["progress"], &done["error"]),
        (&j["id"], &json!("遠端"), &json!(1.0), &json!(null))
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
    // 上傳的檔案
    let f = reqwest::multipart::Form::new()
        .part("file", reqwest::multipart::Part::bytes(vec![7u8; 300_000]).file_name("我的歌.mp3"));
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
    // 連不上時等待，恢復後自動接續
    p.link.set(false);
    let j = p.away.post("/imports", Some(&p.a), url("等待")).await.1;
    let v = poll("waiting", &p.away, &job(&j), &p.a, |v| v["state"] == "waiting_for_host").await;
    assert_eq!(v["error"]["code"], "offline");
    // 另外兩首不等了：簡易模式與在這台處理，工作編號不變
    let (x, y) = (
        p.away.post("/imports", Some(&p.a), url("簡易")).await.1,
        p.away.post("/imports", Some(&p.a), url("本機")).await.1,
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
    // 對方失敗時回報原因，取消會傳過去
    let j = p.away.post("/imports", Some(&p.a), url("fail")).await.1;
    assert_eq!(
        poll("failed", &p.away, &job(&j), &p.a, |v| v["state"] == "failed").await["error"]["code"],
        "source_unavailable"
    );
    let j = p.away.post("/imports", Some(&p.a), url("取消")).await.1;
    poll("running", &p.away, &job(&j), &p.a, |v| v["state"] == "running").await;
    p.away.call(Method::DELETE, &job(&j), Some(&p.a), Value::Null).await;
    poll("cancelled there", &p.home, "/imports", &p.h, |v| {
        v.as_array().unwrap().iter().any(|j| j["title"] == "取消" && j["state"] == "cancelled")
    })
    .await;
    // 補資訊：對方重做後重新抓回來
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
                json!({"title": "找到了", "artist": "某人"})
            )
            .await
            .0,
        202
    );
    let v = poll("named", &p.away, &job(&j), &p.a, |v| v["state"] == "done").await;
    assert_eq!((&v["title"], &v["needs_info"]), (&json!("找到了"), &json!(null)));
    assert_eq!(song(&p.away, &v["song_id"]).await.unwrap().title, "找到了");
    // 撤銷後送出的工作失敗並說明原因
    let id = p.home.get("/compute/share", Some(&p.h)).await.1["clients"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    p.home
        .call(Method::DELETE, &format!("/compute/share/clients/{id}"), Some(&p.h), Value::Null)
        .await;
    let j = p.away.post("/imports", Some(&p.a), url("撤銷後")).await.1;
    assert_eq!(
        poll("revoked", &p.away, &job(&j), &p.a, |v| v["state"] == "failed").await["error"]["code"],
        "unauthorized"
    );
    p.home.stop().await;
    p.away.stop().await;
}

/// 核對在現場的電腦進行；運算主機只轉交內容。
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
    // 做完還沒核對：不在曲庫，重新開啟後仍在
    let j = p.away.post("/imports", Some(&p.a), url("confirm-1")).await.1;
    let v = poll("done", &p.away, &job(&j), &p.a, |v| v["state"] == "done").await;
    assert!(review(&v) && v["review"]["original"].is_string(), "{v}");
    hidden(&v).await;
    let (st, r) = post(&j, "search", json!({"query": "關鍵字"})).await;
    assert_eq!((st.as_u16(), r["candidates"].as_array().unwrap().len()), (200, 3), "{r}");
    assert_eq!(p.away.get(&job(&j), Some(&p.a)).await.1["review"]["query"], "關鍵字");
    let n = p.link.saw("/confirm http");
    // 只是確認沒錯：連不上主機也可以
    p.link.set(false);
    assert_eq!(post(&j, "confirm", json!({})).await.0, 202);
    assert!(song(&p.away, &v["song_id"]).await.unwrap().confirmed);
    // 改歌名也可以
    let (st, x) = post(&j, "confirm", json!({"title": "改名"})).await;
    assert_eq!((st.as_u16(), &x["title"]), (202, &json!("改名")));
    assert_eq!(song(&p.away, &v["song_id"]).await.unwrap().title, "改名");
    assert_eq!(p.link.saw("/confirm http"), n);
    p.link.set(true);
    // 處理途中核對：歌名會傳給對方，之後對方送來的不會蓋掉，也不再詢問
    let j = p.away.post("/imports", Some(&p.a), url("confirm-2")).await.1;
    poll("asked while running", &p.away, &job(&j), &p.a, |v| review(v)).await;
    let (st, x) = post(&j, "confirm", json!({"title": "途中", "artist": "人"})).await;
    assert_eq!(
        (st.as_u16(), &x["review"], &x["title"]),
        (202, &Value::Null, &json!("途中")),
        "{x}"
    );
    let v = poll("done", &p.away, &job(&j), &p.a, |v| {
        assert!(!review(v) && v["title"] == "途中", "{v}");
        v["state"] == "done"
    })
    .await;
    let s = song(&p.away, &v["song_id"]).await.unwrap();
    assert!(s.confirmed && s.title == "途中" && s.artist == "人");
    // 換歌詞由對方重做，再抓回來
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
    // 不要這首歌
    let j = p.away.post("/imports", Some(&p.a), url("confirm-4")).await.1;
    let v = poll("done", &p.away, &job(&j), &p.a, |v| v["state"] == "done").await;
    assert_eq!(p.away.call(Method::DELETE, &job(&j), Some(&p.a), Value::Null).await.0, 204);
    assert!(
        song(&p.away, &v["song_id"]).await.is_none()
            && p.away.get(&job(&j), Some(&p.a)).await.0 == 404
    );
    // 一次性點歌與「從不詢問」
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
    // 沒回答的重新開啟後仍在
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
    // 對方讀到的歌名在這裡問，答案送回去。
    let j = p.away.post("/imports", Some(&p.a), ask("room")).await.1;
    assert!(j["host"].is_string() && j["for_room"] == true, "{j}");
    poll("the question comes over", &p.away, &job(&j), &p.a, |v| v["asks_name"].is_object()).await;
    let (st, v) = p
        .away
        .post(&format!("{}/info", job(&j)), Some(&p.a), json!({"title": "點的歌", "artist": "人"}))
        .await;
    assert_eq!(
        (st.as_u16(), &v["asks_name"], &v["title"]),
        (202, &Value::Null, &json!("點的歌")),
        "{v}"
    );
    let v = poll("made there", &p.away, &job(&j), &p.a, |v| v["state"] == "done").await;
    assert_eq!(
        (&v["title"], &v["asks_name"], &v["review"]),
        (&json!("點的歌"), &Value::Null, &Value::Null)
    );
    let s = song(&p.away, &v["song_id"]).await.unwrap();
    assert_eq!((s.title.as_str(), s.confirmed), ("點的歌", true));
    // 斷線太久就在這台做，工作編號不變，仍然會排進去。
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
    let j = p.away.post("/imports", Some(&p.a), url("重開")).await.1;
    poll("waiting", &p.away, &job(&j), &p.a, |v| v["state"] == "waiting_for_host").await;
    let away = start(Opts { dir: Some(p.away.pause().await), ..Default::default() }).await;
    p.link.set(true);
    let v = poll("after restart", &away, &job(&j), &p.a, |v| v["state"] == "done").await;
    assert_eq!(song(&away, &v["song_id"]).await.unwrap().title, "重開");
    away.stop().await;
    p.home.stop().await;
}

#[tokio::test]
async fn playlists_are_copied_before_leaving() {
    let p = paired().await;
    // 對方有三首：一首這台已經有（同名同長度），兩首沒有
    let mut ids = vec![];
    for t in ["甲", "乙"] {
        let j = p.home.post("/imports", Some(&p.h), url(t)).await.1;
        ids.push(
            poll("prepared", &p.home, &job(&j), &p.h, |v| v["state"] == "done").await["song_id"]
                .as_str()
                .unwrap()
                .to_string(),
        );
    }
    let l = p.home.post("/playlists", Some(&p.h), json!({"name": "週末"})).await.1["id"]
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
        (&json!("週末"), &json!(3), &json!(2))
    );
    assert!(v[0]["missing_bytes"].as_f64().unwrap() > 0.0);
    assert_eq!(p.away.get("/compute/host/sync", Some(&p.a)).await.1, json!(null));
    // 中途斷線，重新啟動後接著抓
    p.link.limit.store(500_000, SeqCst);
    let (st, v) = p.away.post("/compute/host/sync", Some(&p.a), json!({"playlist_ids": [l]})).await;
    assert_eq!((st.as_u16(), &v["state"]), (202, &json!("running")));
    let v = poll("synced", &p.away, "/compute/host/sync", &p.a, |v| v["state"] == "done").await;
    assert_eq!((&v["done"], &v["total"], &v["error"]), (&json!(3), &json!(3), &json!(null)));
    assert_eq!(p.link.limit.load(SeqCst), 0);
    assert!(p.link.saw("range: bytes=") >= 1);
    let lists = p.away.get("/playlists", Some(&p.a)).await.1;
    assert_eq!((lists.as_array().unwrap().len(), &lists[0]["name"]), (1, &json!("週末")));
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
        ["甲".to_string(), mine, "乙".into()]
    );
    // 再同步一次沒有東西要抓，也不會多出歌單
    assert_eq!(p.away.get("/compute/host/playlists", Some(&p.a)).await.1[0]["missing"], 0);
    p.away.post("/compute/host/sync", Some(&p.a), json!({"playlist_ids": [l]})).await;
    poll("synced again", &p.away, "/compute/host/sync", &p.a, |v| v["state"] == "done").await;
    assert_eq!(p.away.get("/playlists", Some(&p.a)).await.1.as_array().unwrap().len(), 1);
    // 沒開放的歌單說明原因
    p.away.post("/compute/host/sync", Some(&p.a), json!({"playlist_ids": ["other"]})).await;
    assert_eq!(
        poll("not shared", &p.away, "/compute/host/sync", &p.a, |v| v["state"] == "failed").await["error"]
            ["code"],
        "not_found"
    );
    p.home.stop().await;
    p.away.stop().await;
}

/// 開放曲庫並連接。`jobs` 是交給對方的工作。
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

/// 歌曲存放在另一台：先列出來，點歌才下載，新歌送過去。
#[tokio::test]
async fn songs_live_on_the_other_computer() {
    let (home, away) = (start(Opts::default()).await, start(Opts::default()).await);
    template(&home);
    template(&away);
    let ((h, _), (a, _)) = (home.owner().await, away.owner().await);
    let (one, two) = (made(&home, &h, "甲").await, made(&home, &h, "乙").await);
    let before = made(&away, &a, "原有").await;
    let link = Link::to(home.port).await;
    // 沒有開放曲庫就不能當歌曲庫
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
    // 憑證不外流，也不能換網址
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
        listed(&away, &a, "甲").await.is_some() && listed(&away, &a, "乙").await.is_some()
    })
    .await;
    let s = listed(&away, &a, "甲").await.unwrap();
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
    // 點歌：抓完自動加入，升降調保留；中途斷線接著抓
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
    let s = listed(&away, &a, "甲").await.unwrap();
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
    // 新歌自動送過去；原有的等使用者決定
    made(&away, &a, "新歌").await;
    until("sent", async || listed(&home, &h, "新歌").await.is_some()).await;
    assert!(listed(&home, &h, "原有").await.is_none());
    away.post("/compute/library/sync", Some(&a), json!({"older": true})).await;
    until("older", async || listed(&home, &h, "原有").await.is_some()).await;
    // 歌曲庫改名：這台沒改過就跟著換，改過就保留
    home.call(Method::PATCH, &format!("/songs/{one}"), Some(&h), json!({"title": "甲改"})).await;
    // 正在播放就不換，播完再換
    for _ in 0..3 {
        sync(&away, &a).await;
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
    assert!(listed(&away, &a, "甲改").await.is_none());
    stage.send(json!({"type": "skip"})).await;
    stage.room("stopped", |r| r["current"].is_null()).await;
    until("not replaced while in use, then updated", async || {
        sync(&away, &a).await;
        listed(&away, &a, "甲改").await.is_some()
    })
    .await;
    away.call(Method::PATCH, &format!("/songs/{one}"), Some(&a), json!({"title": "自己改"})).await;
    home.call(Method::PATCH, &format!("/songs/{one}"), Some(&h), json!({"title": "再改"})).await;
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
        listed(&away, &a, "自己改").await.is_some() && listed(&away, &a, "再改").await.is_none()
    );
    // 改成全部下載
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
    until("everything", async || listed(&away, &a, "乙").await.is_some_and(|s| s["away"] == false))
        .await;
    // 刪掉這台的檔案：仍列在清單，而且不會又自己抓回來
    assert_eq!(
        away.call(Method::DELETE, &format!("/songs/{two}"), Some(&a), Value::Null).await.0,
        204
    );
    until("listed again", async || {
        listed(&away, &a, "乙").await.is_some_and(|s| s["away"] == true)
    })
    .await;
    sync(&away, &a).await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(listed(&away, &a, "乙").await.unwrap()["away"], true);
    // 重新掃描曲庫、重新開啟後都還在；斷線時已下載的歌照常
    away.app().scan_library(true).await.unwrap();
    assert!(listed(&away, &a, "乙").await.is_some());
    link.set(false);
    let away = start(Opts { dir: Some(away.pause().await), ..Default::default() }).await;
    assert_eq!(listed(&away, &a, "乙").await.unwrap()["away"], true);
    assert_eq!(listed(&away, &a, "新歌").await.unwrap()["readiness"]["playable"], true);
    until("offline", async || {
        away.get("/compute/library", Some(&a)).await.1["error"]["code"] == "offline"
    })
    .await;
    link.set(true);
    // 歌曲庫刪除：沒下載的消失，下載過的留著，也不會再送回去
    for t in ["乙", "新歌"] {
        let id = listed(&home, &h, t).await.unwrap()["id"].as_str().unwrap().to_string();
        assert_eq!(
            home.call(Method::DELETE, &format!("/songs/{id}"), Some(&h), Value::Null).await.0,
            204
        );
    }
    until("gone", async || {
        sync(&away, &a).await;
        listed(&away, &a, "乙").await.is_none()
    })
    .await;
    assert!(listed(&away, &a, "新歌").await.is_some() && listed(&home, &h, "新歌").await.is_none());
    // 中斷：只有清單的歌拿掉
    let three = made(&home, &h, "丙").await;
    away.call(
        Method::PATCH,
        "/settings",
        Some(&a),
        json!({"library_host": {"download": "on_demand"}}),
    )
    .await;
    until("丙", async || {
        sync(&away, &a).await;
        listed(&away, &a, "丙").await.is_some()
    })
    .await;
    assert_eq!(away.call(Method::DELETE, "/compute/library", Some(&a), Value::Null).await.0, 204);
    until("removed", async || away.get(&format!("/songs/{three}"), Some(&a)).await.0 == 404).await;
    assert!(
        listed(&away, &a, "自己改").await.is_some()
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

/// 現場 → 歌曲庫 → 處理：三台接力，核對在現場進行。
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
    // 同一台負責兩件事，只配對一次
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
    let j = stage.post("/imports", Some(&a), url("接力")).await.1;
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
            .any(|j| j["title"] == "接力"),
        "done by the worker"
    );
    until("kept in the library", async || listed(&store, &h, "接力").await.is_some()).await;
    // 核對只在現場問一次，之後歌曲庫也看得到
    let j = stage.post("/imports", Some(&a), url("confirm-8")).await.1;
    let v = poll("asked", &stage, &job(&j), &a, |v| v["state"] == "done").await;
    assert!(v["review"].is_object(), "{v}");
    assert!(listed(&store, &h, "confirm-8").await.is_none());
    assert_eq!(
        stage
            .post(
                &format!("{}/confirm", job(&j)),
                Some(&a),
                json!({"title": "核對過", "artist": "人"})
            )
            .await
            .0,
        202
    );
    until("checked", async || {
        sync(&stage, &a).await;
        listed(&store, &h, "核對過").await.is_some()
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
                .filter(|x| x["title"] == "接力" || x["title"] == "核對過")
                .count(),
            2
        );
    }
    // 取消一路傳到處理的那台
    let j = stage.post("/imports", Some(&a), url("取消")).await.1;
    until("at the worker", async || {
        worker
            .get("/imports", Some(&w))
            .await
            .1
            .as_array()
            .unwrap()
            .iter()
            .any(|j| j["title"] == "取消" && j["state"] == "running")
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
            .any(|j| j["title"] == "取消" && j["state"] == "cancelled")
    })
    .await;
    // 不能指回自己，也不能連成一圈
    let (st, v) = join(&worker, &w, &stage, &a, &at(&stage), &["process"], "all").await;
    assert_eq!((st, &v["code"]), (409, &json!("conflict")), "{v}");
    let (st, _) = join(&stage, &a, &stage, &a, &at(&stage), &["process"], "all").await;
    assert_eq!(st, 400);
    // 只當歌曲庫也可以，處理留在自己這台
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
    // 同一台再加回處理，不必重新配對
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

/// 一台現場的電腦與好幾台處理主機。主機一次處理一首。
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
    /// 那台收到的工作：(歌名, 狀態)。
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
    /// 正在處理這首歌的主機。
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
    for t in ["一", "二", "三", "四"] {
        all.push(f.send(t).await);
    }
    // 一台一首，其餘在這裡排隊，不堆到其中一台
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
    for (j, t) in all.iter().zip(["一", "二", "三", "四"]) {
        assert!(f.see("done", j, |v| v["state"] == "done").await["host"].is_string());
        assert_eq!(
            (f.copies(t).await, x.iter().chain(&y).filter(|j| j.0 == t).count()),
            (1, 1),
            "{t}"
        );
    }
    // 其中一台在忙自己的事，就交給另一台
    let busy = &f.hosts[0];
    for t in ["忙一", "忙二"] {
        busy.0.post("/imports", Some(&busy.1), url(t)).await;
    }
    until("noticed", async || {
        f.away.get("/compute/hosts", Some(&f.a)).await.1[0]["status"]["busy"] == 2
    })
    .await;
    f.send("讓開").await;
    assert_eq!(f.holder("讓開").await, 1);
    // 等使用者決定模型的工作不佔位置
    let j = f.send("nomodel").await;
    f.see("asks", &j, |v| v["needs_models"].is_object() || v["state"] == "waiting_for_models")
        .await;
    let j = f.send("之後").await;
    f.see("not blocked", &j, |v| v["state"] == "done").await;
    f.stop().await;
}

#[tokio::test]
async fn songs_move_when_a_computer_stops_working() {
    let f = Farm::new(2, 60).await;
    f.patience(600);
    // 做到一半關機：換一台從頭做
    let j = f.send("關機").await;
    let n = f.holder("關機").await;
    f.hosts[n].2.set(false);
    assert_eq!(
        f.see("waits first", &j, |v| v["state"] == "waiting_for_host").await["error"]["code"],
        "offline"
    );
    let v = f.see("moved", &j, |v| v["state"] == "done").await;
    assert_eq!((&v["id"], f.copies("關機").await), (&j["id"], 1));
    assert_eq!(f.jobs(1 - n).await, [("關機".to_string(), "done".to_string())]);
    // 還沒回來時，新歌直接給另一台
    let j = f.send("直接").await;
    assert_eq!(f.holder("直接").await, 1 - n);
    f.see("done", &j, |v| v["state"] == "done").await;
    // 兩台都不在時等，任何一台回來就接著做
    f.hosts[1 - n].2.set(false);
    let j = f.send("都不在").await;
    f.see("waiting", &j, |v| v["state"] == "waiting_for_host").await;
    f.hosts[1 - n].2.set(true);
    f.away.post(&format!("{}/retry", job(&j)), Some(&f.a), Value::Null).await;
    f.see("back", &j, |v| v["state"] == "done").await;
    f.hosts[n].2.set(true);
    // 替房間點的歌，沒有別台可用時改在這台做
    for h in &f.hosts {
        h.2.set(false);
    }
    f.away
        .call(Method::PATCH, "/settings", Some(&f.a), json!({"party": {"autoplay": false}}))
        .await;
    let j = f.away.post("/imports", Some(&f.a), json!({"source": {"type": "url", "url": "https://www.youtube.com/watch?v=party"}, "title": "房間", "enqueue_room": "local"})).await.1;
    assert_eq!(f.see("made here", &j, |v| v["state"] == "done").await["host"], Value::Null);
    f.stop().await;
}

#[tokio::test]
async fn a_short_interruption_stays_on_the_same_computer() {
    let f = Farm::new(2, 60).await;
    let j = f.send("閃斷").await;
    let n = f.holder("閃斷").await;
    f.hosts[n].2.set(false);
    f.see("lost", &j, |v| v["state"] == "waiting_for_host").await;
    f.hosts[n].2.set(true);
    f.see("done", &j, |v| v["state"] == "done").await;
    assert_eq!(
        (
            f.jobs(n).await.len(),
            f.jobs(1 - n).await.len(),
            f.hosts[n].2.saw("post /api/v1/compute/jobs?"),
            f.copies("閃斷").await
        ),
        (1, 0, 1, 1)
    );
    // 重新開啟後也接著同一台
    let j = f.send("重開").await;
    let n = f.holder("重開").await;
    let Farm { away, a, hosts } = f;
    let away = start(Opts { dir: Some(away.pause().await), ..Default::default() }).await;
    let f = Farm { away, a, hosts };
    f.see("after restart", &j, |v| v["state"] == "done").await;
    assert!(f.jobs(1 - n).await.iter().all(|j| j.0 != "重開"));
    f.stop().await;
}

#[tokio::test]
async fn songs_move_when_a_pairing_ends() {
    let f = Farm::new(3, 60).await;
    // 對方取消配對
    let j = f.send("取消配對").await;
    let n = f.holder("取消配對").await;
    let (s, h, _) = &f.hosts[n];
    let id =
        s.get("/compute/share", Some(h)).await.1["clients"][0]["id"].as_str().unwrap().to_string();
    s.call(Method::DELETE, &format!("/compute/share/clients/{id}"), Some(h), Value::Null).await;
    f.see("moved", &j, |v| {
        assert_ne!(v["state"], "failed", "{v}");
        v["state"] == "done"
    })
    .await;
    assert_eq!((f.jobs(n).await[0].1.as_str(), f.copies("取消配對").await), ("cancelled", 1));
    // 這台移除其中一台
    let j = f.send("移除").await;
    let n = f.holder("移除").await;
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
        f.jobs(n).await.iter().any(|j| j.0 == "移除" && j.1 == "cancelled")
    })
    .await;
    let left = f.away.get("/compute/hosts", Some(&f.a)).await.1;
    assert!(
        left.as_array().unwrap().len() == 2
            && left.as_array().unwrap().iter().all(|h| h["url"] != f.at(n))
    );
    // 同一台換了網址時取代原本的，不算兩台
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
    // 全部中斷：沒做完的說明原因
    let j = f.send("最後").await;
    f.holder("最後").await;
    assert_eq!(f.away.call(Method::DELETE, "/compute/host", Some(&f.a), Value::Null).await.0, 204);
    assert_eq!(
        f.see("ended", &j, |v| v["state"] == "failed").await["error"]["code"],
        "worker_unavailable"
    );
    assert_eq!(f.away.get("/compute/hosts", Some(&f.a)).await.1, json!([]));
    f.stop().await;
}

/// 超過上限時移除最久沒唱的檔案；還在用、改過或沒有確認過的都留著。
#[tokio::test]
async fn downloaded_songs_are_cleaned_up_by_when_they_were_sung() {
    let (home, away) = (start(Opts::default()).await, start(Opts::default()).await);
    template(&home);
    template(&away);
    let ((h, _), (a, _)) = (home.owner().await, away.owner().await);
    let mut ids = vec![];
    for t in ["老", "新", "沒唱過", "改過", "排隊中", "處理中", "播放中"] {
        ids.push(made(&home, &h, t).await);
    }
    let [old, new, never, edited, queued, working, playing] = &ids[..] else { unreachable!() };
    let own = made(&away, &a, "只在這台").await;
    // 之後的重新處理要做很久
    let away =
        start(Opts { dir: Some(away.pause().await), step: 3000, ..Default::default() }).await;
    let link = Link::to(home.port).await;
    assert_eq!(join(&away, &a, &home, &h, &link.url(), &["library"], "all").await.0, 200);
    // 新連接時預設 20 GB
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
    // 剛下載的先不動，所以往前調
    set(format!("UPDATE library_songs SET got_at=got_at-{day}")).await;
    let now = kara_server::util::now_ms();
    // 兩台本來就有的相同示範歌曲，當作剛唱過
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
    away.call(Method::PATCH, &format!("/songs/{edited}"), Some(&a), json!({"title": "在這台改過"}))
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
    let list = away.post("/playlists", Some(&a), json!({"name": "單"})).await.1["id"]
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
    // 全部下載時不清理；沒有上限也不清理；連不上時不清理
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
    // 連上後從最久沒唱的開始，剛好低於上限就停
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
        (&json!("老"), &json!(3), &json!(false), &json!({})),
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
    // 上限很小：能移除的只有沒唱過與唱過較近的那兩首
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
    // 剛唱完的也先留著
    stage.send(json!({"type": "play"})).await;
    stage.room("singing", |r| r["current"]["song"]["id"] == json!(queued)).await;
    stage.send(json!({"type": "skip"})).await;
    stage.room("sung", |r| r["current"].is_null()).await;
    away.app().services.imports.housekeeping().await;
    settle().await;
    assert!(here(queued).await);
    let _ = away.app().services.imports.cancel(&j.id).await;
    // 測試用的匯入與匯出各有一份曲庫快取，匯出時才會重新讀取
    let only = kara_core::ExportOptions {
        song_ids: vec![own.clone()],
        playlist_id: None,
        video: false,
        original: false,
    };
    away.app().services.archives.export(only, None).await.unwrap();
    // 點歌會再下載回來，而且不會馬上又被移除
    stage.send(json!({"type": "enqueue", "song_id": old, "next": false, "singers": []})).await;
    let back = |i: &Value| i["song"]["id"] == json!(old) && i["job_id"].is_null();
    stage
        .room("downloaded again", |r| {
            back(&r["current"]) || r["queue"].as_array().unwrap().iter().any(back)
        })
        .await;
    settle().await;
    assert!(here(old).await);
    // 歌曲庫已經刪掉的歌是唯一的一份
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

/// 早就在用的不突然清理；之後設了上限，較早下載的也算在內。
#[tokio::test]
async fn an_existing_library_has_no_limit_until_one_is_chosen() {
    let (home, away) = (start(Opts::default()).await, start(Opts::default()).await);
    template(&home);
    let ((h, _), (a, _)) = (home.owner().await, away.owner().await);
    let id = made(&home, &h, "以前下載的").await;
    let at = format!("127.0.0.1:{}", home.port);
    assert_eq!(join(&away, &a, &home, &h, &at, &["library"], "all").await.0, 200);
    let here = async |away: &Server| {
        listed(away, &a, "以前下載的").await.is_some_and(|s| s["away"] == false)
    };
    until("downloaded", async || here(&away).await).await;
    // 歌曲包經過一次匯出匯入後，內容就不再變動，和真的製作出來的一樣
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
    // 更新前的資料：沒有上限，也沒有記下載時間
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
    // 同一台再連一次，不會改掉原本的選擇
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
