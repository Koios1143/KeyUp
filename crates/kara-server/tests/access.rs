//! Parts of the second round of security fixes not covered by `security_review.rs`.
mod common;
use common::*;
use kara_core::*;
use reqwest::Method;
use serde_json::{Value, json};
use std::time::Duration;

const NONE: (&str, &str) = ("x-nothing", "1");
async fn ask(
    s: &Server,
    m: Method,
    path: &str,
    h: &[(&str, &str)],
    token: Option<&str>,
    body: Value,
) -> (u16, Value, Option<String>) {
    let mut r = s.req(m, path);
    for (k, v) in h {
        r = r.header(*k, *v);
    }
    if let Some(t) = token {
        r = r.bearer_auth(t);
    }
    if !body.is_null() {
        r = r.json(&body);
    }
    let r = r.send().await.unwrap();
    let device = r
        .headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find(|v| v.starts_with("kara_device="))
        .map(|v| v.split(';').next().unwrap().to_string());
    let st = r.status().as_u16();
    (st, serde_json::from_str(&r.text().await.unwrap()).unwrap_or(Value::Null), device)
}
/// The first error code; an empty string when there is no error.
async fn refused(w: &mut Ws, m: Value) -> String {
    w.send(m).await;
    w.send(json!({"type": "ping", "t": 1.0})).await;
    let r = w.until("answer", |x| x["type"] == "error" || x["type"] == "pong").await;
    if r["type"] == "error" {
        w.until("pong", |x| x["type"] == "pong").await;
    }
    r["error"]["code"].as_str().unwrap_or("").into()
}
async fn number(s: &Server) -> String {
    s.app().rooms.local().lock().full().code
}

// ---- 20 ----
#[tokio::test]
async fn another_account_does_not_inherit_the_seat() {
    let s = start(Opts::default()).await;
    let (a, _) = s.account("A", Role::Member).await;
    let (b, bid) = s.account("B", Role::Member).await;
    let first =
        s.ws_as(json!({"kind": "remote", "token": a}), Some("one-shared-tablet"), &[LAN]).await;
    // The same person reconnecting: still the same member
    let again =
        s.ws_as(json!({"kind": "remote", "token": a}), Some("one-shared-tablet"), &[LAN]).await;
    assert_eq!(first.id, again.id);
    let other =
        s.ws_as(json!({"kind": "remote", "token": b}), Some("one-shared-tablet"), &[LAN]).await;
    assert_ne!(other.id, again.id);
    let list = other.room["members"].as_array().unwrap();
    assert!(list.iter().all(|m| m["id"] != json!(again.id)), "the old seat is still there");
    assert_eq!(
        list.iter().find(|m| m["id"] == json!(other.id)).unwrap()["profile"]["id"],
        json!(bid)
    );
    s.stop().await;
}

// ---- 9 Songs still importing for a removed person ----
#[tokio::test]
async fn a_removed_guest_loses_the_songs_still_importing() {
    let s = start(Opts::default()).await;
    let (o, _) = s.owner().await;
    let (g, gid) = s.guest("G").await;
    let (k, kid) = s.guest("K").await;
    let mut host = s.ws(json!({"kind": "stage", "token": o})).await;
    let guest = s.ws_as(json!({"kind": "remote", "token": g}), None, &[LAN]).await;
    let _keeps = s.ws_as(json!({"kind": "remote", "token": k}), None, &[LAN]).await;
    let room = s.app().rooms.local().id.clone();
    for (job, id) in [("job-g", gid.clone()), ("job-k", kid)] {
        let by = s.app().db.read(move |c| kara_server::profiles::need(c, &id)).await.unwrap();
        s.app().pending_enqueue.lock().unwrap().insert(
            job.into(),
            vec![kara_server::state::Waiting {
                item: None,
                room: room.clone(),
                by: Some(by),
                trusted: false,
                since: 0.0,
                wish: Default::default(),
            }],
        );
    }
    assert_eq!(
        refused(&mut host, json!({"type": "remove_member", "member_id": guest.id})).await,
        ""
    );
    let left: Vec<String> = s.app().pending_enqueue.lock().unwrap().keys().cloned().collect();
    assert_eq!(left, ["job-k"]);
    // Ones that finish just as the removal happens are also blocked here
    assert!(s.app().rooms.local().lock().is_blocked(&gid, kara_server::util::now_ms()));
    s.stop().await;
}

// ---- 11 Preparing and score screen, 18 order before starting ----
#[tokio::test]
async fn play_does_not_start_or_skip_for_others() {
    let s =
        start(Opts { patch: json!({"party": {"autoplay": false}}), ..Default::default() }).await;
    let (a, _) = s.guest("A").await;
    let (b, _) = s.guest("B").await;
    let mut singer = s.ws(json!({"kind": "singer", "token": a})).await;
    let mut other = s.ws(json!({"kind": "singer", "token": b})).await;
    singer.send(Ws::enqueue("song-0")).await;
    singer.room("queued", |r| r["queue"].as_array().unwrap().len() == 1).await;
    let cell = s.app().rooms.local().clone();
    let order = json!({"type": "set_member", "mic": null, "order": 0, "latency_ms": null});
    assert_eq!(refused(&mut other, order.clone()).await, "", "idle");
    singer.send(json!({"type": "play"})).await;
    singer.room("started", |r| r["phase"] == "singing").await;
    for (phase, play, own) in
        [(RoomPhase::Ready, "forbidden", "forbidden"), (RoomPhase::Result, "forbidden", "")]
    {
        cell.lock().room.phase = phase;
        assert_eq!(refused(&mut other, json!({"type": "play"})).await, play, "play in {phase:?}");
        assert_eq!(refused(&mut other, order.clone()).await, own, "order in {phase:?}");
    }
    s.stop().await;
}

// ---- (a) PIN: home and outside counted separately ----
#[tokio::test]
async fn guessing_from_outside_does_not_lock_new_devices_at_home() {
    let s = start(Opts::default()).await;
    let (o, id) = s.owner().await;
    assert_eq!(s.call(Method::PATCH, "/me", Some(&o), json!({"pin": "135790"})).await.0, 200);
    let login = |at: String, pin: &'static str| {
        let r = s
            .req(Method::POST, "/auth/login")
            .header("x-forwarded-for", at)
            .json(&json!({"profile_id": id, "pin": pin}));
        async move { r.send().await.unwrap().status().as_u16() }
    };
    for i in 0..12 {
        login(format!("203.0.113.{i}"), "000000").await;
    }
    assert_eq!(login("203.0.113.99".into(), "135790").await, 429, "outside is locked");
    assert_eq!(login("192.168.1.77".into(), "135790").await, 200, "a new device at home");
    s.stop().await;
}

// ---- (b) Raw TCP tunnel ----
#[tokio::test]
async fn behind_a_plain_tunnel_a_guesser_only_blocks_strangers() {
    let s = start(Opts { tunnel: true, ..Default::default() }).await;
    let room = number(&s).await;
    let guest = |r: String| json!({"name": "G", "room": r});
    let (st, v, device) =
        ask(&s, Method::POST, "/auth/guest", &[NONE], None, guest(room.clone())).await;
    assert_eq!(st, 201, "{v}");
    let (token, device) =
        (v["token"].as_str().unwrap().to_string(), device.expect("device cookie"));
    let (m, _) = s.account("M", Role::Member).await;
    let mut last = 0;
    for _ in 0..25 {
        last = ask(&s, Method::POST, "/auth/guest", &[NONE], None, guest("000000".into())).await.0;
    }
    assert_eq!(last, 429);
    assert_eq!(
        ask(&s, Method::POST, "/auth/guest", &[NONE], None, guest(room.clone())).await.0,
        429,
        "strangers share one limit"
    );
    // A self-made device cookie does not work
    assert_eq!(
        ask(
            &s,
            Method::POST,
            "/auth/guest",
            &[("cookie", "kara_device=made-up-by-someone")],
            None,
            guest(room.clone())
        )
        .await
        .0,
        429
    );
    let (st, v, _) =
        ask(&s, Method::POST, "/auth/guest", &[("cookie", &device)], None, guest(room.clone()))
            .await;
    assert_eq!(st, 201, "a device that joined before: {v}");
    for t in [&token, &m] {
        assert_eq!(
            ask(&s, Method::GET, &format!("/rooms/{room}"), &[NONE], Some(t), Value::Null).await.0,
            200
        );
        assert!(
            !s.ws_as(json!({"kind": "remote", "token": t, "room": room}), None, &[])
                .await
                .id
                .is_empty()
        );
    }
    s.stop().await;
}

// ---- (c) Changing the room code ----
#[tokio::test]
async fn a_new_room_code_keeps_the_people_inside() {
    let s = start(Opts::default()).await;
    let old = number(&s).await;
    let (m, _) = s.account("M", Role::Member).await;
    let (st, v, device) =
        ask(&s, Method::POST, "/auth/guest", &[WAN], None, json!({"name": "G", "room": old})).await;
    assert_eq!(st, 201, "{v}");
    let g = v["token"].as_str().unwrap().to_string();
    let hello = json!({"kind": "remote", "token": g, "room": old});
    let mut inside = s.ws_as(hello.clone(), Some("guest-phone-0001"), &[WAN]).await;
    let path = format!("/rooms/{old}/code");
    assert_eq!(
        ask(&s, Method::POST, &path, &[WAN], Some(&g), Value::Null).await.0,
        403,
        "guests may not"
    );
    assert_eq!(ask(&s, Method::POST, "/rooms/local/code", &[LAN], None, Value::Null).await.0, 401);
    let (st, v, _) =
        ask(&s, Method::POST, "/rooms/local/code", &[LAN], Some(&m), Value::Null).await;
    assert_eq!(st, 200, "{v}");
    let new = v["code"].as_str().unwrap().to_string();
    assert!(new.len() == 6 && new != old);
    inside.room("the new code", |r| r["code"] == json!(new)).await;
    let id = inside.id.clone();
    drop(inside);
    // Reconnecting with the old code after dropping is only for the same person
    let back = s.ws_as(hello.clone(), Some("guest-phone-0001"), &[WAN]).await;
    assert_eq!(back.id, id, "{}", back.room);
    assert!(
        s.ws_as(hello, Some("another-phone-01"), &[WAN]).await.id.is_empty(),
        "the old code still works"
    );
    let cookie = device.unwrap();
    for h in [vec![WAN], vec![WAN, ("cookie", cookie.as_str())]] {
        assert_eq!(
            ask(&s, Method::POST, "/auth/guest", &h, None, json!({"name": "X", "room": old}))
                .await
                .0,
            403
        );
    }
    assert_eq!(
        ask(&s, Method::POST, "/auth/guest", &[WAN], None, json!({"name": "X", "room": new}))
            .await
            .0,
        201
    );
    // Still the new room code after a restart
    let dir = s.pause().await;
    let s = start(Opts { dir: Some(dir), ..Default::default() }).await;
    assert_eq!(number(&s).await, new);
    // Only the local room can be changed
    let online =
        s.post("/rooms", Some(&m), json!({"name": "線上", "mode": "chain"})).await.1["code"]
            .as_str()
            .unwrap()
            .to_string();
    assert_eq!(s.post(&format!("/rooms/{online}/code"), Some(&m), Value::Null).await.0, 403);
    s.stop().await;
}

// ---- 23 An upload that drops midway must return its quota ----
#[tokio::test]
async fn an_aborted_upload_gives_its_quota_back() {
    let s = start(Opts::default()).await;
    let (g, _) = s.guest("G").await;
    let part = b"--x\r\nContent-Disposition: form-data; name=\"file\"; filename=\"b.mp3\"\r\n\r\n1"
        .to_vec();
    let body = futures_util::StreamExt::chain(
        futures_util::stream::iter([Ok::<_, std::io::Error>(part)]),
        futures_util::stream::pending(),
    );
    let r = s
        .req(Method::POST, "/uploads")
        .bearer_auth(&g)
        .header("content-type", "multipart/form-data; boundary=x")
        .body(reqwest::Body::wrap_stream(body))
        .send();
    assert!(tokio::time::timeout(Duration::from_secs(1), r).await.is_err());
    let whole = json!({"name": "a.mp4", "bytes": 1u64 << 30});
    let mut st = 0;
    for _ in 0..40 {
        st = s.post("/uploads/resumable", Some(&g), whole.clone()).await.0.as_u16();
        if st == 201 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    assert_eq!(st, 201, "the aborted upload still counts");
    s.stop().await;
}
