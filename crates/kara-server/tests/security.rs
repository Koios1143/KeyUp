//! Security checks: what people from the internet, guests and members can each do.
mod common;
use common::*;
use kara_core::*;
use reqwest::Method;
use serde_json::{Value, json};
use std::{
    sync::atomic::{AtomicU64, Ordering::Relaxed},
    time::Duration,
};

type At = (&'static str, &'static str);
/// Send a request from a given address and return the status code and body.
async fn ask(
    s: &Server,
    m: Method,
    path: &str,
    at: At,
    token: Option<&str>,
    body: Value,
) -> (u16, Value) {
    let mut r = s.req(m, path).header(at.0, at.1);
    if let Some(t) = token {
        r = r.bearer_auth(t);
    }
    if !body.is_null() {
        r = r.json(&body);
    }
    let (st, v) = send(r).await;
    (st.as_u16(), v)
}
async fn code(w: &mut Ws, m: Value) -> String {
    w.send(m).await;
    w.error().await
}

// ---- 1 Origin ----
#[tokio::test]
async fn a_plain_tunnel_is_not_the_home_network() {
    let s = start(Opts { tunnel: true, ..Default::default() }).await;
    // The other end of a tunnel can add forwarding headers itself too.
    for at in [("x-nothing", "1"), LAN] {
        let (st, v) =
            ask(&s, Method::POST, "/profiles", at, None, json!({"name": "Mallory"})).await;
        assert_eq!((st, &v["code"]), (403, &json!("room_code_required")), "{at:?}");
        let w = s.ws_as(json!({"kind": "remote", "name": "x"}), None, &[at]).await;
        assert!(w.id.is_empty(), "joined the local room from {at:?}");
    }
    let (_, m) = s.account("NoPin", Role::Member).await;
    assert_eq!(s.post("/auth/login", None, json!({"profile_id": m})).await.0, 403);
    s.stop().await;
}

// ---- 2 Room codes ----
#[tokio::test]
async fn outsiders_need_the_room_code() {
    let s = start(Opts::default()).await;
    let room = s.get("/rooms/local", None).await.1;
    let (number, id) =
        (room["code"].as_str().unwrap().to_string(), room["id"].as_str().unwrap().to_string());
    assert_eq!(number.len(), 6);
    let sign_in = |room: Value| {
        ask(&s, Method::POST, "/auth/guest", WAN, None, json!({"name": "G", "room": room}))
    };
    for r in [Value::Null, json!("000000"), json!(id)] {
        let (st, v) = sign_in(r).await;
        assert_eq!((st, &v["code"]), (403, &json!("room_code_required")));
    }
    let (st, v) = sign_in(json!(number)).await;
    assert_eq!(st, 201, "{v}");
    // Room content is unavailable without the code, and the room id is no substitute
    let (g, _) = s.guest("G2").await;
    for p in ["/rooms/local".to_string(), "/rooms/local/chain".into(), format!("/rooms/{id}")] {
        let (st, v) = ask(&s, Method::GET, &p, WAN, Some(&g), Value::Null).await;
        assert_eq!((st, &v["code"]), (403, &json!("room_code_required")), "{p}");
    }
    assert_eq!(
        s.ws_as(json!({"kind": "remote", "token": g}), None, &[WAN]).await.room["error"]["code"],
        "room_code_required"
    );
    assert_eq!(ask(&s, Method::GET, "/rooms/local", LAN, Some(&g), Value::Null).await.0, 200);
    let (m, _) = s.account("M", Role::Member).await;
    assert_eq!(ask(&s, Method::GET, "/rooms/local", WAN, Some(&m), Value::Null).await.0, 200);
    // Looking up a room code requires signing in first
    assert_eq!(
        ask(&s, Method::GET, &format!("/rooms/{number}"), LAN, None, Value::Null).await.0,
        401
    );
    assert_eq!(
        s.ws_as(json!({"kind": "remote", "name": "x", "room": number}), None, &[LAN]).await.room["error"]
            ["code"],
        "unauthorized"
    );
    let w = s.ws_as(json!({"kind": "remote", "token": g, "room": number}), None, &[WAN]).await;
    assert!(!w.id.is_empty(), "{}", w.room);
    // After too many guesses, even a correct one is useless
    for i in 0..20 {
        ask(&s, Method::GET, &format!("/rooms/{}", 100_000 + i), WAN, Some(&g), Value::Null).await;
    }
    assert_eq!(
        ask(&s, Method::GET, &format!("/rooms/{number}"), WAN, Some(&g), Value::Null).await.0,
        429
    );
    assert_eq!(
        s.ws_as(json!({"kind": "remote", "token": g, "room": number}), None, &[WAN]).await.room["error"]
            ["code"],
        "rate_limited"
    );
    drop(w);
    s.stop().await;
}
#[tokio::test]
async fn outsiders_can_create_an_account() {
    let s = start(Opts::default()).await;
    let number = s.get("/rooms/local", None).await.1["code"].as_str().unwrap().to_string();
    for (at, outside) in [(WAN, true), (LAN, false)] {
        assert_eq!(
            ask(&s, Method::GET, "/info", at, None, Value::Null).await.1["outside"],
            outside
        );
    }
    let sign_up = |b: Value| ask(&s, Method::POST, "/profiles", WAN, None, b);
    for b in [
        json!({"name": "A", "pin": "135790"}),
        json!({"name": "A", "pin": "135790", "room": "000000"}),
    ] {
        let (st, v) = sign_up(b).await;
        assert_eq!((st, &v["code"]), (403, &json!("room_code_required")));
    }
    // Without a PIN, signing in from outside is no longer possible
    for pin in [Value::Null, json!("")] {
        let (st, v) = sign_up(json!({"name": "A", "pin": pin, "room": number})).await;
        assert_eq!((st, &v["code"]), (400, &json!("invalid_input")));
    }
    let (st, v) = sign_up(json!({"name": "A", "pin": "135790", "room": number})).await;
    assert_eq!((st, &v["me"]["profile"]["pending"]), (201, &json!(true)), "{v}");
    assert_eq!(
        ask(
            &s,
            Method::POST,
            "/auth/login",
            WAN,
            None,
            json!({"profile_id": v["me"]["profile"]["id"], "pin": "135790"})
        )
        .await
        .0,
        200
    );
    // A guest who already joined need not enter the room code again
    let (g, _) = s.guest("G").await;
    let (st, v) =
        ask(&s, Method::POST, "/profiles", WAN, Some(&g), json!({"name": "B", "pin": "135790"}))
            .await;
    assert_eq!(st, 201, "{v}");
    s.stop().await;
}
#[tokio::test]
async fn an_old_four_digit_code_is_replaced_once() {
    let s = start(Opts::default()).await;
    tokio::time::sleep(Duration::from_millis(2500)).await;
    let dir = s.pause().await;
    let old = |dir: &std::path::Path| rusqlite::Connection::open(dir.join("karaoke.db")).unwrap();
    assert_eq!(old(&dir).execute("UPDATE rooms SET code='1234' WHERE is_local=1", []).unwrap(), 1);
    let s = start(Opts { dir: Some(dir), ..Default::default() }).await;
    let new = s.get("/rooms/local", None).await.1["code"].as_str().unwrap().to_string();
    assert_eq!(new.len(), 6);
    let dir = s.pause().await;
    let s = start(Opts { dir: Some(dir), ..Default::default() }).await;
    assert_eq!(s.get("/rooms/local", None).await.1["code"], json!(new));
    s.stop().await;
}

// ---- 5 Disk space ----
static FREE: AtomicU64 = AtomicU64::new(0);
const GB: u64 = 1 << 30;
#[tokio::test]
async fn uploads_cannot_fill_the_disk() {
    FREE.store(50 * GB, Relaxed);
    let s =
        start(Opts { disk_free: Some(|_| Some(FREE.load(Relaxed))), ..Default::default() }).await;
    let (m, _) = s.account("M", Role::Member).await;
    let (g, _) = s.guest("G").await;
    let begin = async |t: &str, name: &str, bytes: u64| {
        s.post("/uploads/resumable", Some(t), json!({"name": name, "bytes": bytes})).await
    };
    // The parts not yet written count too
    let (st, big) = begin(&m, "a.kara", 40 * GB).await;
    assert_eq!(st, 201, "{big}");
    assert_eq!(begin(&m, "b.kara", 20 * GB).await.1["code"], "disk_full");
    let path = |v: &Value| format!("/uploads/{}", v["upload_id"].as_str().unwrap());
    assert_eq!(s.call(Method::DELETE, &path(&big), Some(&m), Value::Null).await.0, 204);
    let (st, second) = begin(&m, "b.kara", 20 * GB).await;
    assert_eq!(st, 201, "{second}");
    // Per-person total: very small for guests
    assert_eq!(begin(&g, "big.mp4", 3 * GB).await.1["code"], "upload_quota");
    let (st, own) = begin(&g, "one.mp4", GB / 2).await;
    assert_eq!(st, 201, "{own}");
    assert_eq!(begin(&g, "two.mp4", GB - 1000).await.1["code"], "upload_quota");
    // The disk fills up midway through writing
    FREE.store(GB / 2, Relaxed);
    let put = async |t: &str, v: &Value, n: usize| {
        send(s.req(Method::PUT, &format!("{}?offset=0", path(v))).bearer_auth(t).body(vec![0u8; n]))
            .await
    };
    assert_eq!(put(&g, &own, 1000).await.1["code"], "disk_full");
    let form = |n: usize| {
        reqwest::multipart::Form::new()
            .part("file", reqwest::multipart::Part::bytes(vec![1u8; n]).file_name("x.mp3"))
    };
    assert_eq!(
        send(s.req(Method::POST, "/uploads").bearer_auth(&m).multipart(form(1000))).await.1["code"],
        "disk_full"
    );
    let perf = s.post("/performances", Some(&m), result("song-0", "a", 80.0)).await.1["id"]
        .as_str()
        .unwrap()
        .to_string();
    s.agree(&m).await;
    let record = async || {
        send(
            s.req(Method::PUT, &format!("/performances/{perf}/recording"))
                .bearer_auth(&m)
                .header("content-type", "audio/webm")
                .body(vec![1u8; 1000]),
        )
        .await
    };
    assert_eq!(record().await.1["code"], "disk_full");
    FREE.store(50 * GB, Relaxed);
    assert_eq!(record().await.0, 200);
    let (st, up) =
        send(s.req(Method::POST, "/uploads").bearer_auth(&m).multipart(form(1000))).await;
    assert_eq!(st, 201, "{up}");
    s.template();
    // Used uploads are deleted once the song is done, freeing the quota
    let dir = s.dir.join("uploads").join(up["upload_id"].as_str().unwrap());
    let (st, j) = s.post("/imports", Some(&m), json!({"source": {"type": "upload", "upload_id": up["upload_id"]}, "title": "t", "artist": null, "lang": null, "keep_video": null, "lyrics": null, "enqueue_room": null})).await;
    assert_eq!(st, 202, "{j}");
    for _ in 0..200 {
        if !dir.exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(!dir.exists(), "the upload is kept after the import finished");
    s.stop().await;
}

// ---- 7 PIN ----
#[tokio::test]
async fn pin_guessing_is_slow_and_cannot_lock_out_the_owner() {
    let s = start(Opts::default()).await;
    let (o, id) = s.owner().await;
    // Once other devices can connect, the owner's PIN needs at least 6 characters
    assert_eq!(s.call(Method::PATCH, "/me", Some(&o), json!({"pin": "1234"})).await.0, 200);
    let public = json!({"network": {"public_url": "https://k.example"}});
    let (st, v) = s.call(Method::PATCH, "/settings", Some(&o), public.clone()).await;
    assert_eq!((st.as_u16(), &v["code"]), (400, &json!("pin_too_short")));
    assert_eq!(s.call(Method::PATCH, "/me", Some(&o), json!({"pin": "135790"})).await.0, 200);
    assert_eq!(s.call(Method::PATCH, "/settings", Some(&o), public).await.0, 200);
    assert_eq!(
        s.call(Method::PATCH, "/me", Some(&o), json!({"pin": "1234"})).await.1["code"],
        "pin_too_short"
    );
    // Network settings changes reopen the listener on the same port; `send` waits until it can
    // connect again
    tokio::time::sleep(Duration::from_millis(500)).await;
    let login = |at: &'static str, pin: &'static str, cookie: Option<String>| {
        let mut r = s
            .req(Method::POST, "/auth/login")
            .header("x-forwarded-for", at)
            .json(&json!({"profile_id": id, "pin": pin}));
        if let Some(c) = cookie {
            r = r.header("cookie", c);
        }
        r
    };
    // Having signed in once on this device, it has its own allowance afterwards
    let r = login("203.0.113.1", "135790", None).send().await.unwrap();
    assert_eq!(r.status(), 200);
    let device = r
        .headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find(|v| v.starts_with("kara_device="))
        .expect("device cookie")
        .to_string();
    assert!(device.contains("HttpOnly"));
    let device = device.split(';').next().unwrap().to_string();
    // Simultaneous guesses cannot exceed the limit: count first, then compare
    let mut tries = tokio::task::JoinSet::new();
    for _ in 0..12 {
        let r = login("203.0.113.5", "000000", None);
        tries.spawn(async move { r.send().await.unwrap().status().as_u16() });
    }
    let codes = tries.join_all().await;
    assert_eq!(codes.iter().filter(|c| **c == 401).count(), 5, "{codes:?}");
    // Changing addresses also hits a total limit, which still holds after a restart
    for at in ["203.0.113.21", "203.0.113.22", "203.0.113.23", "203.0.113.24"] {
        for _ in 0..4 {
            login(at, "000000", None).send().await.unwrap();
        }
    }
    assert_eq!(login("203.0.113.30", "135790", None).send().await.unwrap().status(), 429);
    let me = s.get("/me", Some(&o)).await.1;
    assert!(me["failed_logins"]["count"].as_u64().unwrap() >= 10, "{}", me["failed_logins"]);
    assert_eq!(
        login("203.0.113.40", "135790", Some(device)).send().await.unwrap().status(),
        200,
        "the owner's own device is locked out"
    );
    assert_eq!(
        s.call(Method::PATCH, "/me", Some(&o), json!({"failed_logins_seen": true})).await.1["failed_logins"],
        Value::Null
    );
    let dir = s.pause().await;
    let s = start(Opts { dir: Some(dir), ..Default::default() }).await;
    let r = s
        .req(Method::POST, "/auth/login")
        .header("x-forwarded-for", "203.0.113.31")
        .json(&json!({"profile_id": id, "pin": "135790"}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 429);
    s.stop().await;
}

// ---- 8 Connection count ----
#[tokio::test]
async fn one_device_cannot_fill_the_room() {
    let s = start(Opts::default()).await;
    let mut open = vec![];
    let mut refused = String::new();
    for i in 0..80 {
        let w = s
            .ws_as(
                json!({"kind": "remote", "name": format!("c{i}")}),
                Some(&format!("client-number-{i}")),
                &[LAN],
            )
            .await;
        if w.id.is_empty() {
            refused = w.room["error"]["code"].as_str().unwrap_or("").into();
            break;
        }
        open.push(w);
    }
    assert_eq!(refused, "too_many_connections", "{} sockets from one address", open.len());
    // Members and people at other addresses can still get in
    let (m, _) = s.account("M", Role::Member).await;
    let w = s.ws_as(json!({"kind": "remote", "token": m}), None, &[LAN]).await;
    assert!(!w.id.is_empty(), "{}", w.room);
    // The place is returned after leaving
    open.clear();
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let w = s.ws_as(json!({"kind": "remote", "name": "z"}), None, &[LAN]).await;
    assert!(!w.id.is_empty(), "{}", w.room);
    // The same account
    let (g, _) = s.guest("G").await;
    let mut own = vec![];
    for i in 0..30 {
        let w = s
            .ws_as(
                json!({"kind": "remote", "token": g}),
                Some(&format!("other-client-{i}")),
                &[("x-forwarded-for", "192.168.1.60")],
            )
            .await;
        if w.id.is_empty() {
            break;
        }
        own.push(w);
    }
    assert!(own.len() < 30, "one guest opened {} sockets", own.len());
    drop(own);
    s.stop().await;
}

// ---- 9 Requesting songs after import ----
#[tokio::test]
async fn importing_into_the_queue_follows_the_queue_rules() {
    let s = start(Opts {
        patch: json!({"party": {"autoplay": false, "max_per_person": 1, "can_import": "everyone"}}),
        ..Default::default()
    })
    .await;
    let (o, _) = s.owner().await;
    let (g, gid) = s.guest("G").await;
    s.template();
    let import = async |n: &str| {
        let body = json!({"source": {"type": "url", "url": format!("https://www.bilibili.com/video/{n}")}, "title": n, "artist": null, "lang": null, "keep_video": null, "lyrics": null, "enqueue_room": "local"});
        let (st, v) = ask(&s, Method::POST, "/imports", LAN, Some(&g), body).await;
        (st, v["code"].as_str().unwrap_or("").to_string())
    };
    assert_eq!(import("BV1").await, (403, "forbidden".into()), "the guest is not in the room");
    let mut w = s.ws_as(json!({"kind": "remote", "token": g}), None, &[LAN]).await;
    let mut host = s.ws(json!({"kind": "stage", "token": o})).await;
    host.send(json!({"type": "lock_queue", "on": true})).await;
    w.room("locked", |r| r["queue_locked"] == true).await;
    assert_eq!(import("BV2").await, (409, "queue_locked".into()));
    host.send(json!({"type": "lock_queue", "on": false})).await;
    w.room("unlocked", |r| r["queue_locked"] == false).await;
    assert_eq!(import("BV3").await.0, 202);
    // Ones still processing count too
    assert_eq!(import("BV4").await, (409, "queue_limit".into()));
    let r = host.room("queued", |r| r["queue"].as_array().unwrap().len() == 1).await;
    assert_eq!(r["queue"][0]["requested_by"]["id"], json!(gid));
    assert_eq!(import("BV5").await, (409, "queue_limit".into()));
    s.stop().await;
}

// ---- 10 New account approval ----
#[tokio::test]
async fn new_accounts_wait_for_the_owner() {
    assert_eq!(
        [Scenario::Console, Scenario::Server, Scenario::Personal]
            .map(|x| AppSettings::for_scenario(x, "/x".into()).features.approve_accounts),
        [true, true, false]
    );
    let s = start(Opts::default()).await;
    let (o, _) = s.owner().await;
    let (st, v) =
        ask(&s, Method::POST, "/profiles", LAN, None, json!({"name": "New", "pin": "2468"})).await;
    assert_eq!(st, 201, "{v}");
    let (t, id) = (
        v["token"].as_str().unwrap().to_string(),
        v["me"]["profile"]["id"].as_str().unwrap().to_string(),
    );
    assert_eq!(
        (&v["me"]["profile"]["role"], &v["me"]["profile"]["pending"]),
        (&json!("guest"), &json!(true))
    );
    // The same as a guest before approval
    let (st, e) = ask(&s, Method::POST, "/playlists", LAN, Some(&t), json!({"name": "a"})).await;
    assert_eq!((st, &e["code"]), (403, &json!("approval_pending")));
    // The name is reserved, it is not deleted when guests are cleared, and it can sign in again
    assert_eq!(ask(&s, Method::POST, "/profiles", LAN, None, json!({"name": "new"})).await.0, 409);
    s.app()
        .db
        .write(|c| {
            c.execute("DELETE FROM sessions", [])?;
            c.execute("UPDATE profiles SET created_at=1 WHERE name='New'", [])?;
            kara_server::profiles::purge(c)
        })
        .await
        .unwrap();
    let (st, v) =
        ask(&s, Method::POST, "/auth/login", LAN, None, json!({"profile_id": id, "pin": "2468"}))
            .await;
    assert_eq!(st, 200, "{v}");
    let t = v["token"].as_str().unwrap().to_string();
    let _ = o;
    let o = s.account("Second owner", Role::Owner).await.0;
    let mut w = s.ws_as(json!({"kind": "remote", "token": t}), None, &[LAN]).await;
    assert_eq!(code(&mut w, json!({"type": "lock_queue", "on": true})).await, "forbidden");
    let l = s.get("/profiles", Some(&o)).await.1;
    assert_eq!(l.as_array().unwrap().iter().filter(|p| p["pending"] == true).count(), 1);
    // Only the room owner can approve, and open connections are upgraded at once
    let approve = json!({"approve": true});
    assert_eq!(
        s.call(Method::PATCH, &format!("/profiles/{id}"), Some(&t), approve.clone()).await.0,
        403
    );
    let (st, p) = s.call(Method::PATCH, &format!("/profiles/{id}"), Some(&o), approve).await;
    assert_eq!((st.as_u16(), &p["role"], &p["pending"]), (200, &json!("member"), &json!(false)));
    w.send(json!({"type": "lock_queue", "on": true})).await;
    w.room("now a member", |r| r["queue_locked"] == true).await;
    assert_eq!(s.post("/playlists", Some(&t), json!({"name": "a"})).await.0, 201);
    // A guest turning into an account needs approval too
    let (g, _) = s.guest("G").await;
    assert_eq!(
        ask(&s, Method::POST, "/profiles", LAN, Some(&g), json!({"name": "Was guest"})).await.1["me"]
            ["profile"]["pending"],
        true
    );
    // Accounts created by the room owner need no further approval; nor after the setting is turned
    // off
    assert_eq!(
        s.post("/profiles", Some(&o), json!({"name": "Mine"})).await.1["me"]["profile"]["role"],
        "member"
    );
    s.call(Method::PATCH, "/settings", Some(&o), json!({"features": {"approve_accounts": false}}))
        .await;
    assert_eq!(
        ask(&s, Method::POST, "/profiles", LAN, None, json!({"name": "Free"})).await.1["me"]["profile"]
            ["role"],
        "member"
    );
    s.stop().await;
}

// ---- 11 Songs others are singing, 18 relay order, howl suppression ----
#[tokio::test]
async fn guests_leave_other_peoples_songs_alone() {
    let s = start(Opts::default()).await;
    let (o, _) = s.owner().await;
    let (a, _) = s.guest("A").await;
    let (b, _) = s.guest("B").await;
    let mut stage = s.ws(json!({"kind": "stage", "token": o})).await;
    let mut singer = s.ws(json!({"kind": "remote", "token": a})).await;
    let mut other = s.ws(json!({"kind": "remote", "token": b})).await;
    singer.send(Ws::enqueue("song-0")).await;
    singer.send(json!({"type": "play"})).await;
    other.room("singing", |r| r["phase"] == "singing").await;
    let mix = json!({"type": "set_mix", "mix": {"instrumental": 0.0, "lead": 0.0, "backing": 0.0, "mic": 0.0}});
    let all = [
        json!({"type": "pause"}),
        json!({"type": "set_key", "key": 5}),
        json!({"type": "set_rate", "rate": 0.5}),
        mix,
        json!({"type": "set_fill_in", "on": true}),
        json!({"type": "set_guide_voice", "voice": "male"}),
    ];
    // With no error message, the next pong arrives first
    for m in &all {
        other.send(m.clone()).await;
        other.send(json!({"type": "ping", "t": 1.0})).await;
        let r = other.until("answer", |x| x["type"] == "error" || x["type"] == "pong").await;
        assert_eq!(r["error"]["code"], "forbidden", "{m}");
        other.until("pong", |x| x["type"] == "pong").await;
    }
    singer.send(json!({"type": "set_key", "key": 2})).await;
    stage.room("the singer may", |r| r["transport"]["key"] == 2).await;
    singer.send(json!({"type": "set_guide_voice", "voice": "female"})).await;
    stage
        .until("one voice as a guide", |m| {
            m["type"] == "transport" && m["transport"]["guide_voice"] == "female"
        })
        .await;
    s.call(Method::PATCH, "/settings", Some(&o), json!({"party": {"guests_can_control": true}}))
        .await;
    other.room("rule", |r| r["party"]["can_control"] == "everyone").await;
    other.send(json!({"type": "set_key", "key": 3})).await;
    stage.room("open to everyone", |r| r["transport"]["key"] == 3).await;
    // The howl suppression switch follows the room and is saved to the settings
    assert_eq!(
        code(&mut other, json!({"type": "set_feedback_guard", "on": false})).await,
        "forbidden"
    );
    stage.send(json!({"type": "set_feedback_guard", "on": true})).await;
    other.room("guard on", |r| r["feedback"]["setting"] == true).await;
    assert_eq!(s.get("/settings", Some(&o)).await.1["audio"]["feedback_guard"], true);
    s.stop().await;
}
#[tokio::test]
async fn only_performers_between_songs_change_their_order() {
    let s = start(Opts::default()).await;
    let (a, _) = s.account("A", Role::Member).await;
    let (b, _) = s.account("B", Role::Member).await;
    let (c, _) = s.guest("C").await;
    let room = s.post("/rooms", Some(&a), json!({"name": "線上", "mode": "chain"})).await.1["code"]
        .as_str()
        .unwrap()
        .to_string();
    let mut host = s.ws(json!({"kind": "singer", "room": room, "token": a})).await;
    let mut singer = s.ws(json!({"kind": "singer", "room": room, "token": b})).await;
    let mut viewer = s.ws(json!({"kind": "viewer", "room": room, "token": c})).await;
    let order = json!({"type": "set_member", "mic": null, "order": 0, "latency_ms": null});
    assert_eq!(code(&mut viewer, order.clone()).await, "forbidden");
    let first = |r: &Value, id: &str| {
        r["members"].as_array().unwrap().iter().any(|m| m["id"] == json!(id) && m["order"] == 0)
    };
    singer.send(order.clone()).await;
    let sid = singer.id.clone();
    host.room("between songs", |r| first(r, &sid)).await;
    host.send(Ws::enqueue("song-0")).await;
    host.send(json!({"type": "play"})).await;
    singer.room("singing", |r| r["phase"] == "singing").await;
    assert_eq!(code(&mut singer, order.clone()).await, "forbidden");
    host.send(order).await;
    let hid = host.id.clone();
    host.room("the host may at any time", |r| first(r, &hid)).await;
    s.stop().await;
}

// ---- 12 Tokens ----
#[tokio::test]
async fn a_pin_change_ends_api_tokens_and_roles_reach_open_sockets() {
    let s = start(Opts { patch: json!({"features": {"public_api": true}}), ..Default::default() })
        .await;
    let (o, _) = s.owner().await;
    let (m, id) = s.account("M", Role::Member).await;
    let token = async |t: &str| {
        s.post("/tokens", Some(t), json!({"name": "x", "scope": "control"})).await.1["token"]
            .as_str()
            .unwrap()
            .to_string()
    };
    // The owner's API token has no owner permissions, also after data updates
    let api = token(&o).await;
    let mut w = s.ws_as(json!({"kind": "remote", "token": api}), None, &[LAN]).await;
    assert_eq!(
        s.call(Method::PATCH, "/me", Some(&o), json!({"profile": {"bio": "hi"}})).await.0,
        200
    );
    let g = s.ws(json!({"kind": "remote", "name": "guest"})).await;
    let gid = g.id.clone();
    w.send(json!({"type": "remove_member", "member_id": gid})).await;
    w.send(json!({"type": "ping", "t": 1.0})).await;
    assert_eq!(
        w.until("answer", |x| x["type"] == "error" || x["type"] == "pong").await["error"]["code"],
        "forbidden"
    );
    // Changing or clearing the PIN and deleting the account: API tokens become invalid and
    // connections drop
    let api = token(&m).await;
    let mut w = s.ws_as(json!({"kind": "remote", "token": api}), None, &[LAN]).await;
    assert_eq!(s.call(Method::PATCH, "/me", Some(&m), json!({"pin": "9753"})).await.0, 200);
    assert_eq!(s.get("/me", Some(&api)).await.0, 401);
    while !w.next().await.is_null() {}
    let api = token(&m).await;
    assert_eq!(
        s.call(Method::PATCH, &format!("/profiles/{id}"), Some(&o), json!({"reset_pin": true}))
            .await
            .0,
        200
    );
    assert_eq!(s.get("/me", Some(&api)).await.0, 401);
    let (m2, id2) = s.account("M2", Role::Member).await;
    let api = token(&m2).await;
    let mut w = s.ws_as(json!({"kind": "remote", "token": api}), None, &[LAN]).await;
    assert_eq!(
        s.call(Method::DELETE, &format!("/profiles/{id2}"), Some(&o), Value::Null).await.0,
        204
    );
    while !w.next().await.is_null() {}
    s.stop().await;
}

#[tokio::test]
async fn the_owner_sets_the_pin_of_a_member() {
    let s = start(Opts { patch: json!({"features": {"public_api": true}}), ..Default::default() })
        .await;
    let (o, oid) = s.owner().await;
    let (m, id) = s.account("M", Role::Member).await;
    let (n, _) = s.account("N", Role::Member).await;
    let set = async |by: &str, who: &str, b: Value| {
        s.call(Method::PATCH, &format!("/profiles/{who}"), Some(by), b).await
    };
    // Only the owner in person, not an API token
    let api =
        s.post("/tokens", Some(&o), json!({"name": "x", "scope": "control"})).await.1["token"]
            .as_str()
            .unwrap()
            .to_string();
    for by in [&n, &m, &api] {
        assert_eq!(set(by, &id, json!({"pin": "246810"})).await.0, 403);
    }
    // The rules are the same as elsewhere; the owner's PIN can only be changed by themselves, with
    // no promotion to owner along the way
    for b in [
        json!({"pin": "123"}),
        json!({"pin": ""}),
        json!({"pin": "1".repeat(33)}),
        json!({"pin": "246810", "reset_pin": true}),
        json!({"pin": "2468", "role": "owner"}),
    ] {
        assert_eq!(set(&o, &id, b.clone()).await.0, 400, "{b}");
    }
    for b in [json!({"pin": "246810"}), json!({"pin": "246810", "role": "member"})] {
        assert_eq!(set(&o, &oid, b).await.0, 400);
    }
    assert_eq!(s.get("/me", Some(&m)).await.0, 200, "nothing has changed so far");
    // The other side is signed out everywhere, connections drop and the earlier lockout is lifted
    let token =
        s.post("/tokens", Some(&m), json!({"name": "x", "scope": "control"})).await.1["token"]
            .as_str()
            .unwrap()
            .to_string();
    let mut w = s.ws_as(json!({"kind": "remote", "token": token}), None, &[LAN]).await;
    let login =
        async |pin: &str| s.post("/auth/login", None, json!({"profile_id": id, "pin": pin})).await;
    assert_eq!(set(&o, &id, json!({"pin": "135790"})).await.0, 200);
    while login("0000").await.0 != 429 {}
    let (st, p) = set(&o, &id, json!({"pin": "246810"})).await;
    assert_eq!(st, 200);
    assert!(p["has_pin"] == true && p.get("pin").is_none(), "{p}");
    for t in [&m, &token] {
        assert_eq!(s.get("/me", Some(t)).await.0, 401);
    }
    while !w.next().await.is_null() {}
    assert_eq!(login("135790").await.0, 401);
    let (st, me) = login("246810").await;
    assert_eq!(st, 200, "{me}");
    assert_eq!(s.get("/me", Some(&n)).await.0, 200, "others stay signed in");
    s.stop().await;
}

// ---- Lyrics size ----
#[tokio::test]
async fn pasted_lyrics_have_the_same_limit_everywhere() {
    let s = start(Opts::default()).await;
    let (m, _) = s.account("M", Role::Member).await;
    let import = |l: String| json!({"source": {"type": "url", "url": "https://www.bilibili.com/video/BV1"}, "title": "t", "artist": null, "lang": null, "keep_video": null, "lyrics": l, "enqueue_room": null});
    let (max, line) = (kara_lyrics::formats::limits::MAX_BYTES, "la la la\n");
    let ok = line.repeat(max / line.len());
    let big = line.repeat(max / line.len() + 1);
    assert_eq!(s.post("/imports", Some(&m), import(big.clone())).await.0, 400);
    let (st, j) = s.post("/imports", Some(&m), import(ok.clone())).await;
    assert_eq!(st, 202, "{j}");
    assert_eq!(s.post("/songs/song-0/lyrics/apply", Some(&m), json!({"text": big})).await.0, 400);
    assert_eq!(
        s.post(
            &format!("/imports/{}/info", j["id"].as_str().unwrap()),
            Some(&m),
            json!({"title": "t", "lyrics": big})
        )
        .await
        .0,
        400
    );
    assert_eq!(s.post("/songs/song-0/lyrics/apply", Some(&m), json!({"text": ok})).await.0, 202);
    // Editor save: the total text has a limit too
    let mut chart = s.get("/songs/song-0/chart", Some(&m)).await.1;
    let token = chart["lines"][0]["tokens"][0].clone();
    let mut long = token.clone();
    long["text"] = json!("啦".repeat(100));
    let mut lines = vec![];
    for i in 0..3 {
        let mut l = chart["lines"][0].clone();
        l["id"] = json!(format!("x{i}"));
        l["tokens"] = json!(vec![long.clone(); 400]);
        lines.push(l);
    }
    chart["notes"] = json!([]);
    chart["lines"] = json!(lines);
    let (st, v) = s.call(Method::PUT, "/songs/song-0/chart", Some(&m), chart).await;
    assert_eq!(
        (st.as_u16(), v["message"].as_str().unwrap_or("").contains("too large")),
        (400, true),
        "{v}"
    );
    s.stop().await;
}
