//! Problems found while reviewing the security fixes. Each test describes the correct behavior and
//! fails until it is fixed.
//! The numbers correspond to `.cache/security-review.md`.
mod common;
use common::*;
use futures_util::{SinkExt, StreamExt};
use kara_core::*;
use reqwest::Method;
use serde_json::{Value, json};
use std::time::Duration;
use tokio_tungstenite::tungstenite::{Message, client::IntoClientRequest};

const MB: usize = 1 << 20;
/// Send a small piece first, and the rest after other requests have passed the quota check. No
/// Content-Length.
fn slow(head: Vec<u8>, rest: Vec<u8>) -> reqwest::Body {
    reqwest::Body::wrap_stream(futures_util::stream::iter([(0, head), (1000, rest)]).then(
        |(ms, b)| async move {
            tokio::time::sleep(Duration::from_millis(ms)).await;
            Ok::<_, std::io::Error>(b)
        },
    ))
}
/// The first error code after sending a message; an empty string when there is no error.
async fn refused(w: &mut Ws, m: Value) -> String {
    w.send(m).await;
    w.send(json!({"type": "ping", "t": 1.0})).await;
    let r = w.until("answer", |x| x["type"] == "error" || x["type"] == "pong").await;
    if r["type"] == "error" {
        w.until("pong", |x| x["type"] == "pong").await;
    }
    r["error"]["code"].as_str().unwrap_or("").into()
}

// ---- 20 Reconnecting with the same reconnect key after signing out ----
#[tokio::test]
async fn a_closed_session_does_not_come_back_through_the_reconnect_code() {
    let s = start(Opts::default()).await;
    let (o, id) = s.owner().await;
    let phone = {
        let i = id.clone();
        s.app()
            .db
            .write(move |c| {
                let p = kara_server::profiles::need(c, &i)?;
                kara_server::profiles::issue_token(c, &p)
            })
            .await
            .unwrap()
    };
    let mut w = s
        .ws_as(json!({"kind": "remote", "token": phone}), Some("the-phone-of-the-owner"), &[LAN])
        .await;
    assert_eq!(s.post("/auth/logout", Some(&phone), Value::Null).await.0, 204);
    while !w.next().await.is_null() {}
    // Not signed in, only a reconnect key
    let mut w = s.ws_as(json!({"kind": "remote"}), Some("the-phone-of-the-owner"), &[LAN]).await;
    let me = w.room["members"].as_array().unwrap().iter().find(|m| m["id"] == json!(w.id)).unwrap()
        ["profile"]
        .clone();
    // After the owner changes any profile data, this connection's role changes with it
    assert_eq!(
        s.call(Method::PATCH, "/me", Some(&o), json!({"profile": {"bio": "hi"}})).await.0,
        200
    );
    let lock = refused(&mut w, json!({"type": "lock_queue", "on": true})).await;
    s.stop().await;
    assert_eq!(
        (lock.as_str(), &me),
        ("forbidden", &Value::Null),
        "a connection without a login acts as the owner"
    );
}

// ---- 21 A token revoked after the upgrade and before hello ----
#[tokio::test]
async fn a_token_revoked_before_hello_cannot_join() {
    let s = start(Opts::default()).await;
    let (o, id) = s.owner().await;
    let stolen = s
        .app()
        .db
        .write(move |c| {
            let p = kara_server::profiles::need(c, &id)?;
            kara_server::profiles::issue_token(c, &p)
        })
        .await
        .unwrap();
    let mut r = format!("ws://localhost:{}/api/v1/ws", s.port).into_client_request().unwrap();
    r.headers_mut().insert("authorization", format!("Bearer {stolen}").parse().unwrap());
    r.headers_mut().insert(LAN.0, LAN.1.parse().unwrap());
    let (ws, _) = tokio_tungstenite::connect_async(r).await.unwrap();
    let mut w = Ws { s: ws, id: String::new(), room: Value::Null };
    assert_eq!(s.call(Method::PATCH, "/me", Some(&o), json!({"pin": "135790"})).await.0, 200);
    assert_eq!(s.get("/me", Some(&stolen)).await.0, 401);
    w.s.send(Message::text(
        json!({"type": "hello", "kind": "remote", "room": null, "token": null, "name": null})
            .to_string(),
    ))
    .await
    .unwrap();
    let first = w.next().await;
    s.stop().await;
    assert_ne!(first["type"], "welcome", "joined with a token that no longer exists");
}

// ---- 22 Read-only tokens ----
#[tokio::test]
async fn a_read_token_cannot_change_anything_over_the_socket() {
    let s = start(Opts {
        patch: json!({"features": {"public_api": true}, "party": {"autoplay": false}}),
        ..Default::default()
    })
    .await;
    let (m, _) = s.account("M", Role::Member).await;
    let read = s.post("/tokens", Some(&m), json!({"name": "x", "scope": "read"})).await.1["token"]
        .as_str()
        .unwrap()
        .to_string();
    let mut singer = s.ws_as(json!({"kind": "singer", "name": "S"}), None, &[LAN]).await;
    singer.send(Ws::enqueue("song-0")).await;
    singer.room("queued", |r| r["queue"].as_array().unwrap().len() == 1).await;
    let mut v = s.ws_as(json!({"kind": "viewer", "token": read}), None, &[LAN]).await;
    let mute = refused(&mut v, json!({"type": "set_member", "member_id": singer.id, "mic": false, "order": null, "latency_ms": null})).await;
    let save = refused(
        &mut v,
        json!({"type": "save_queue", "name": "made by a read token", "history": false}),
    )
    .await;
    s.stop().await;
    assert_eq!((mute.as_str(), save.as_str()), ("forbidden", "forbidden"));
}

// ---- 23 Simultaneous uploads without a declared length ----
#[tokio::test]
async fn parallel_uploads_share_one_quota() {
    let s = start(Opts::default()).await;
    let (g, _) = s.guest("G").await;
    // Only 1 MB of the 1 GB quota left
    let (st, v) = s
        .post(
            "/uploads/resumable",
            Some(&g),
            json!({"name": "a.mp4", "bytes": (1usize << 30) - MB}),
        )
        .await;
    assert_eq!(st, 201, "{v}");
    let mut jobs = tokio::task::JoinSet::new();
    for _ in 0..4 {
        let head =
            b"--x\r\nContent-Disposition: form-data; name=\"file\"; filename=\"b.mp3\"\r\n\r\n1"
                .to_vec();
        let rest = [vec![1u8; 900 * 1024], b"\r\n--x--\r\n".to_vec()].concat();
        let r = s
            .req(Method::POST, "/uploads")
            .bearer_auth(&g)
            .header("content-type", "multipart/form-data; boundary=x")
            .body(slow(head, rest));
        jobs.spawn(async move { send(r).await.0.as_u16() });
    }
    let codes = jobs.join_all().await;
    s.stop().await;
    assert!(
        codes.iter().filter(|c| **c == 201).count() <= 1,
        "{codes:?}: four files of 900 KB with 1 MB left"
    );
}
#[tokio::test]
async fn parallel_recordings_share_one_quota() {
    let s =
        start(Opts { patch: json!({"features": {"recording": true}}), ..Default::default() }).await;
    let (g, _) = s.guest("G").await;
    s.agree(&g).await;
    let mut ids = vec![];
    for _ in 0..5 {
        ids.push(
            s.post("/performances", Some(&g), result("song-0", "a", 80.0)).await.1["id"]
                .as_str()
                .unwrap()
                .to_string(),
        );
    }
    let put = |id: &str, body: reqwest::Body| {
        s.req(Method::PUT, &format!("/performances/{id}/recording"))
            .bearer_auth(&g)
            .header("content-type", "audio/webm")
            .body(body)
    };
    // Only 1 MB of the 500 MB quota left
    let first = ids.remove(0);
    assert_eq!(send(put(&first, vec![1u8; 10].into())).await.0, 200);
    let f = std::fs::OpenOptions::new()
        .write(true)
        .open(s.dir.join("recordings").join(format!("{first}.weba")))
        .unwrap();
    f.set_len((499 * MB) as u64).unwrap();
    drop(f);
    let mut jobs = tokio::task::JoinSet::new();
    for id in &ids {
        let r = put(id, slow(vec![1], vec![1; 900 * 1024]));
        jobs.spawn(async move { send(r).await.0.as_u16() });
    }
    let codes = jobs.join_all().await;
    s.stop().await;
    assert!(
        codes.iter().filter(|c| **c == 200).count() <= 1,
        "{codes:?}: four recordings of 900 KB with 1 MB left"
    );
}

// ---- 24 The Docker gateway is not a reverse proxy ----
#[test]
fn the_docker_gateway_is_not_a_trusted_proxy() {
    let file = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../packaging/docker/docker-compose.yml"
    ))
    .unwrap();
    let list = file
        .lines()
        .find_map(|l| l.trim().strip_prefix("KARAOKE_TRUSTED_PROXY:"))
        .unwrap()
        .trim()
        .trim_matches('"');
    // For people connecting through port 7800 on the host (Docker Desktop, and IPv6), the container
    // sees only the gateway's address
    let gateway = "172.30.78.1".parse().unwrap();
    for r in list.split(',') {
        assert!(
            !r.parse::<kara_server::config::Range>().unwrap().contains(gateway),
            "{r}: anyone who reaches port 7800 through the gateway chooses their own address"
        );
    }
}

// ---- 25 Memory limit for images ----
#[test]
fn the_image_memory_limit_is_enforced() {
    // 201 MB of pixels, with a limit of 160 MB
    let mut png = std::io::Cursor::new(vec![]);
    image::RgbImage::new(8192, 8192).write_to(&mut png, image::ImageFormat::Png).unwrap();
    assert!(
        kara_server::images::reencode(png.get_ref(), 512, 512).is_err(),
        "a {} KB file was decoded past max_alloc",
        png.get_ref().len() / 1024
    );
}

// ---- 26 Guests without a name ----
#[tokio::test]
async fn a_nameless_visitor_has_a_queue_limit_too() {
    let s = start(Opts {
        patch: json!({"party": {"autoplay": false, "max_per_person": 1}}),
        ..Default::default()
    })
    .await;
    let mut w = s.ws_as(json!({"kind": "remote"}), None, &[LAN]).await;
    assert!(!w.id.is_empty(), "{}", w.room);
    w.send(Ws::enqueue("song-0")).await;
    w.room("queued", |r| r["queue"].as_array().unwrap().len() == 1).await;
    let second = refused(&mut w, Ws::enqueue("song-1")).await;
    s.stop().await;
    assert_eq!(second, "queue_limit");
}

// ======== Final review: 27 onwards ========
/// How the server sees this connection under the settings: (local, home, shared address).
fn seen(proxies: &str, shared: &str, from: &str, xff: Option<&str>) -> (bool, bool, bool) {
    let mut c = kara_server::ServerConfig::new("unused");
    c.trusted_proxies = proxies.split(',').map(|x| x.parse().unwrap()).collect();
    c.shared_addresses = shared.split(',').map(|x| x.parse().unwrap()).collect();
    let mut r = axum::http::Request::builder().uri("/").header("host", "localhost:7800");
    if let Some(x) = xff {
        r = r.header("x-forwarded-for", x);
    }
    let mut p = r.body(()).unwrap().into_parts().0;
    p.extensions
        .insert(axum::extract::ConnectInfo(std::net::SocketAddr::new(from.parse().unwrap(), 9)));
    let p = c.peer(&p);
    (p.local, p.lan, p.shared)
}

// ---- 27 A direct connection from an address listed as shared ----
#[test]
fn a_shared_address_is_never_the_home_network() {
    // The Compose settings. IPv6 and Docker Desktop users connecting straight to 7800 without going
    // through Caddy all look like the gateway.
    assert_eq!(
        seen("172.30.78.2", "172.30.78.1", "172.30.78.2", Some("172.30.78.1")),
        (false, false, true)
    );
    let direct = seen("172.30.78.2", "172.30.78.1", "172.30.78.1", None);
    // When the proxy range includes the gateway, skipping the gateway would take the address the
    // user wrote.
    let range =
        seen("172.30.78.0/24", "172.30.78.1", "172.30.78.2", Some("192.168.1.7, 172.30.78.1"));
    assert!(
        !direct.1 && !range.1,
        "counted as home: direct {}, through a proxy range {}",
        direct.1,
        range.1
    );
}

// ---- 28 Deleting a score while its recording is uploading ----
#[tokio::test]
async fn a_recording_without_a_performance_is_not_kept() {
    let s =
        start(Opts { patch: json!({"features": {"recording": true}}), ..Default::default() }).await;
    let (g, _) = s.guest("G").await;
    s.agree(&g).await;
    let id = s.post("/performances", Some(&g), result("song-0", "a", 80.0)).await.1["id"]
        .as_str()
        .unwrap()
        .to_string();
    let put = s
        .req(Method::PUT, &format!("/performances/{id}/recording"))
        .bearer_auth(&g)
        .header("content-type", "audio/webm")
        .body(slow(vec![1], vec![1; MB]));
    let put = tokio::spawn(send(put));
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(
        s.call(Method::DELETE, &format!("/performances/{id}"), Some(&g), Value::Null).await.0,
        204
    );
    let answer = put.await.unwrap().0;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let left: Vec<String> = std::fs::read_dir(s.dir.join("recordings"))
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    s.stop().await;
    assert!(
        left.is_empty(),
        "answered {answer}, but {} file stays on disk and counts for nobody",
        left.len()
    );
}

// ---- 29 Open connections after a token expires ----
#[tokio::test]
async fn a_socket_ends_when_its_token_expires() {
    let s = start(Opts { patch: json!({"features": {"public_api": true}}), ..Default::default() })
        .await;
    let (m, _) = s.account("M", Role::Member).await;
    let (c, t) = s
        .post("/tokens", Some(&m), json!({"name": "x", "scope": "control", "expires_days": 1}))
        .await;
    assert_eq!(c, 201, "{t}");
    let t = t["token"].as_str().unwrap().to_string();
    let mut w = s.ws_as(json!({"kind": "remote", "token": t}), None, &[LAN]).await;
    s.app().db.write(|c| Ok(c.execute("UPDATE api_tokens SET expires_at=1", [])?)).await.unwrap();
    assert_eq!(s.get("/me", Some(&t)).await.0, 401);
    // Allow a little over a minute at most. As long as commands other than the host's are accepted,
    // it is still valid.
    let mut ended = false;
    for _ in 0..15 {
        tokio::time::sleep(Duration::from_secs(5)).await;
        if w.s.send(Message::text(Ws::enqueue("song-0").to_string())).await.is_err() {
            ended = true;
            break;
        }
        // The close can be read when the connection ends; while open there are only ordinary
        // messages
        while let Ok(m) = tokio::time::timeout(Duration::from_millis(200), w.s.next()).await {
            if !matches!(m, Some(Ok(Message::Text(_) | Message::Ping(_) | Message::Pong(_)))) {
                ended = true;
                break;
            }
        }
        if ended {
            break;
        }
    }
    let queued = {
        let c = s.app().rooms.local().clone();
        let g = c.lock();
        g.room.queue.len() + g.room.current.iter().count()
    };
    s.stop().await;
    assert!(
        ended,
        "75 seconds after the token expired its socket is still open; songs it added: {queued}"
    );
}

// ---- 30 A recording that stops sending data ----
#[tokio::test]
async fn a_stalled_recording_gives_its_reservation_back() {
    let s =
        start(Opts { patch: json!({"features": {"recording": true}}), ..Default::default() }).await;
    let (g, _) = s.guest("G").await;
    s.agree(&g).await;
    let id = s.post("/performances", Some(&g), result("song-0", "a", 80.0)).await.1["id"]
        .as_str()
        .unwrap()
        .to_string();
    let body = reqwest::Body::wrap_stream(
        futures_util::stream::once(async { Ok::<_, std::io::Error>(vec![1u8]) })
            .chain(futures_util::stream::pending()),
    );
    let put = tokio::spawn(send(
        s.req(Method::PUT, &format!("/performances/{id}/recording"))
            .bearer_auth(&g)
            .header("content-type", "audio/webm")
            .body(body),
    ));
    // An ordinary upload ends after stalling for 30 seconds
    let ended = tokio::time::timeout(Duration::from_secs(45), put).await.is_ok();
    s.stop().await;
    assert!(ended, "300 MB stay reserved for as long as the connection is open");
}

// ---- 31 Someone inside drops while others are guessing room codes ----
#[tokio::test]
async fn a_guest_who_was_just_here_can_return_while_others_guess() {
    let s = start(Opts::default()).await;
    let code = s.app().rooms.local().lock().room.code.clone();
    let (st, v) = send(
        s.req(Method::POST, "/auth/guest")
            .header(WAN.0, WAN.1)
            .json(&json!({"name": "G", "room": code})),
    )
    .await;
    assert_eq!(st, 201, "{v}");
    let hello = json!({"kind": "remote", "token": v["token"], "room": code});
    let w = s.ws_as(hello.clone(), Some("phone-of-the-guest"), &[WAN]).await;
    assert!(!w.id.is_empty());
    // People who joined before guess from several addresses and use up that group's total
    for _ in 0..600 {
        let _ = s.app().limiter.check("room:known", 600, 600.0);
    }
    let w = s.ws_as(hello, Some("phone-of-the-guest"), &[WAN]).await;
    let got = w.room["error"]["code"].clone();
    s.stop().await;
    assert!(got.is_null(), "reconnecting to the same room: {got}");
}

// ---- Old room codes after changing the code (should pass) ----
#[tokio::test]
async fn the_old_code_only_brings_back_the_same_person() {
    let s = start(Opts::default()).await;
    let (o, _) = s.owner().await;
    let old = s.app().rooms.local().lock().room.code.clone();
    let join = |name: &str| {
        s.req(Method::POST, "/auth/guest")
            .header(WAN.0, WAN.1)
            .json(&json!({"name": name, "room": old}))
    };
    let (a, b, c) = (send(join("A")).await.1, send(join("B")).await.1, send(join("C")).await.1);
    let hello = |v: &Value| json!({"kind": "remote", "token": v["token"], "room": old});
    let first = s.ws_as(hello(&a), Some("client-of-a"), &[WAN]).await;
    let third = s.ws_as(hello(&c), Some("client-of-c"), &[WAN]).await;
    let mut boss = s.ws_as(json!({"kind": "remote", "token": o}), None, &[LAN]).await;
    assert_eq!(s.post("/rooms/local/code", Some(&o), json!({})).await.0, 200);
    let new = s.app().rooms.local().lock().room.code.clone();
    assert_ne!(old, new);
    // Newcomers: guest sign-in, HTTP, and B, who is signed in but not in the room
    assert_eq!(send(join("D")).await.0, 403);
    let (st, v) = send(
        s.req(Method::GET, &format!("/rooms/{old}"))
            .header(WAN.0, WAN.1)
            .bearer_auth(b["token"].as_str().unwrap()),
    )
    .await;
    assert_eq!(st, 404, "{v}");
    let refused_as = |w: &Ws| w.room["error"]["code"].clone();
    assert_eq!(refused_as(&s.ws_as(hello(&b), Some("client-of-b"), &[WAN]).await), "not_found");
    // Has A's reconnect key but is not A
    assert_eq!(refused_as(&s.ws_as(hello(&b), Some("client-of-a"), &[WAN]).await), "not_found");
    // A in person, but without the reconnect key
    assert_eq!(refused_as(&s.ws_as(hello(&a), None, &[WAN]).await), "not_found");
    // C is removed
    boss.send(json!({"type": "remove_member", "member_id": third.id})).await;
    boss.room("C is gone", |r| {
        r["members"].as_array().unwrap().iter().all(|m| m["id"] != json!(third.id))
    })
    .await;
    let c2 = s.ws_as(hello(&c), Some("client-of-c"), &[WAN]).await;
    assert!(c2.id.is_empty(), "{:?}", c2.room);
    let (id, back) = (first.id.clone(), s.ws_as(hello(&a), Some("client-of-a"), &[WAN]).await);
    let same = back.id == id;
    s.stop().await;
    assert!(same, "A comes back as the same member: {}", back.room);
}

// ---- 35 How many times each person can make the server read song files ----
#[tokio::test]
async fn a_guest_cannot_have_an_archive_read_without_end() {
    let s =
        start(Opts { patch: json!({"party": {"can_import": "everyone"}}), ..Default::default() })
            .await;
    let (g, _) = s.guest("G").await;
    let file = reqwest::multipart::Form::new()
        .part("file", reqwest::multipart::Part::bytes(vec![0u8; 1000]).file_name("a.kara"));
    let (st, up) = send(s.req(Method::POST, "/uploads").bearer_auth(&g).multipart(file)).await;
    assert_eq!(st, 201, "{up}");
    let path = format!("/archives/{}", up["upload_id"].as_str().unwrap());
    let (mut look, mut import) = (json!(null), json!(null));
    for _ in 0..100 {
        look = s.get(&path, Some(&g)).await.1["code"].clone();
        if look == "rate_limited" {
            break;
        }
    }
    // Uploads are kept on failure, so it can be retried forever; only one is processed at a time
    // and everyone else must wait.
    for _ in 0..100 {
        import = s
            .post(&format!("{path}/import"), Some(&g), json!({"on_duplicate": "skip"}))
            .await
            .1["code"]
            .clone();
        if import == "rate_limited" {
            break;
        }
    }
    s.stop().await;
    assert_eq!(
        (look, import),
        (json!("rate_limited"), json!("rate_limited")),
        "(looking, importing) 100 times in a row"
    );
}

// ---- 36 A guest given a job pointing to a library song cannot change that song ----
#[tokio::test]
async fn a_guest_cannot_rewrite_a_song_through_an_import() {
    let s =
        start(Opts { patch: json!({"party": {"can_import": "everyone"}}), ..Default::default() })
            .await;
    s.template();
    let (o, _) = s.owner().await;
    let (g, _) = s.guest("G").await;
    let import = async |t: &str, v: &str| {
        let (st, j) = s.post("/imports", Some(t), json!({"source": {"type": "url", "url": format!("https://www.youtube.com/watch?v={v}")}, "title": v})).await;
        assert_eq!(st, 202, "{j}");
        let p = format!("/imports/{}", j["id"].as_str().unwrap());
        for _ in 0..400 {
            let j = s.get(&p, Some(t)).await.1;
            if j["state"] == "done" {
                return (p, j["song_id"].as_str().unwrap().to_string());
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("the import does not end");
    };
    let confirmed = async |song: &str| {
        for _ in 0..400 {
            let v = s.get(&format!("/songs/{song}"), Some(&o)).await.1;
            if v["confirmed"] == true {
                return v["title"].clone();
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("the song does not reach the library");
    };
    // A song they brought that is not yet reviewed can be answered
    let (own, song) = import(&g, "confirm-own").await;
    assert_eq!(s.post(&format!("{own}/confirm"), Some(&g), json!({"title": "right"})).await.0, 202);
    assert_eq!(confirmed(&song).await, "right");
    // Already in the library: from any endpoint
    let mut open = vec![];
    for (end, body) in [
        ("confirm", json!({"title": "wrong", "lyrics": "wrong"})),
        ("info", json!({"title": "wrong", "lyrics": "wrong"})),
        ("search", json!({"query": "wrong"})),
    ] {
        let r = s.post(&format!("{own}/{end}"), Some(&g), body).await;
        if r.0 != 403 {
            open.push((end, r));
        }
    }
    let many = s
        .post("/imports/confirm", Some(&g), json!({"ids": [own.rsplit('/').next().unwrap()]}))
        .await
        .1;
    let title = confirmed(&song).await;
    // Switching to a song someone else brought: redoing is refused; their own is allowed
    let again = json!({"mode": "simple"});
    let owner_id = s.get("/me", Some(&o)).await.1["profile"]["id"].as_str().unwrap().to_string();
    let sid = song.clone();
    s.app()
        .db
        .write(move |c| {
            Ok(c.execute(
                "UPDATE songs SET added_by=?1, json=json_set(json,'$.added_by',?1) WHERE id=?2",
                [owner_id, sid],
            )?)
        })
        .await
        .unwrap();
    let redo = s.post(&format!("{own}/retry"), Some(&g), again.clone()).await;
    if redo.0 != 403 {
        open.push(("retry", redo));
    }
    let (other, _) = import(&g, "confirm-other").await;
    let redo_own = s.post(&format!("{other}/retry"), Some(&g), again).await.0.as_u16();
    // The owner is not affected
    let owner =
        s.post(&format!("{own}/confirm"), Some(&o), json!({"title": "by the owner"})).await.0;
    s.stop().await;
    assert!(open.is_empty(), "{open:?}");
    assert_eq!(
        (&many[0]["error"]["code"], title, redo_own, owner.as_u16()),
        (&json!("forbidden"), json!("right"), 202, 202)
    );
}

/// Guests using batch import are subject to the per-song count limit too; members are not.
#[tokio::test]
async fn a_guest_cannot_fill_the_line_with_batches() {
    let s = start(Opts::default()).await;
    s.template();
    let (o, _) = s.owner().await;
    let (g, _) = s.guest("G").await;
    let items = |n: usize, tag: &str| json!({"items": (0..n).map(|i| json!({"source": {"type": "url", "url": format!("https://www.youtube.com/watch?v={tag}{i}")}, "title": format!("{tag}{i}")})).collect::<Vec<_>>()});
    let limited = |v: &Value| {
        v.as_array().unwrap().iter().filter(|j| j["error"]["code"] == "rate_limited").count()
    };
    let (st, r) = s.post("/imports/batch", Some(&g), items(70, "g")).await;
    assert_eq!(st, 202, "{r}");
    assert_eq!(limited(&r), 10, "{r}");
    assert_eq!(s.post("/imports", Some(&g), json!({"source": {"type": "url", "url": "https://www.youtube.com/watch?v=one"}, "title": "one"})).await.0, 429);
    assert_eq!(limited(&s.post("/imports/batch", Some(&o), items(70, "o")).await.1), 0);
}
