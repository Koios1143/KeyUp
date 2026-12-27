//! Singing without creating an account: a guest who gave no name, renaming later, and two guests
//! singing together on the host.
mod common;
use common::*;
use kara_core::*;
use reqwest::Method;
use serde_json::{Value, json};
use std::collections::BTreeSet;

async fn join(s: &Server, b: Value) -> (String, String, String) {
    let (st, r) = s.post("/auth/guest", None, b).await;
    assert_eq!(st, 201, "{r}");
    let p = &r["me"]["profile"];
    (
        r["token"].as_str().unwrap().into(),
        p["id"].as_str().unwrap().into(),
        p["name"].as_str().unwrap().into(),
    )
}
async fn next(s: &Server) -> String {
    s.get("/auth/guest", None).await.1["name"].as_str().unwrap().into()
}

#[tokio::test]
async fn numbers_are_the_lowest_free_ones() {
    let s = start(Opts::default()).await;
    let (o, _) = s.owner().await;
    assert_eq!(next(&s).await, "訪客 1");
    let (_, one, name) = join(&s, json!({})).await;
    assert_eq!(name, "訪客 1");
    // A member named "訪客 2" and another guest who named themselves "訪客 4": both are skipped
    s.account("訪客 2", Role::Member).await;
    assert_eq!(join(&s, json!({"name": "訪客 4"})).await.2, "訪客 4");
    assert_eq!(next(&s).await, "訪客 3");
    for (b, want) in [
        (json!({"name": ""}), "訪客 3"),
        (json!({"name": "  "}), "訪客 5"),
        (json!({"name": null}), "訪客 6"),
        (json!({"name": "小美"}), "小美"),
    ] {
        assert_eq!(join(&s, b).await.2, want);
    }
    // The guest is gone, so the number can be used again
    assert_eq!(
        s.call(Method::DELETE, &format!("/profiles/{one}"), Some(&o), Value::Null).await.0,
        204
    );
    assert_eq!(join(&s, json!({})).await.2, "訪客 1");
    // English interface
    assert_eq!(s.call(Method::PATCH, "/settings", Some(&o), json!({"locale": "en"})).await.0, 200);
    s.account("GUEST 1", Role::Member).await;
    assert_eq!(join(&s, json!({})).await.2, "Guest 2");
    // Outsiders without a room code cannot see it or join
    for m in [Method::GET, Method::POST] {
        assert_eq!(
            send(s.req(m, "/auth/guest").header(WAN.0, WAN.1).json(&json!({}))).await.1["code"],
            "room_code_required"
        );
    }
    assert_eq!(
        s.call(Method::PATCH, "/settings", Some(&o), json!({"features": {"guests": false}}))
            .await
            .0,
        200
    );
    assert_eq!(s.get("/auth/guest", None).await.1["code"], "feature_disabled");
    s.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn many_people_join_at_once() {
    let s = start(Opts::default()).await;
    let got = futures_util::future::join_all((0..20).map(|_| join(&s, json!({})))).await;
    let names: BTreeSet<String> = got.into_iter().map(|x| x.2).collect();
    assert_eq!(names, (1..=20).map(|n| format!("訪客 {n}")).collect());
    s.stop().await;
}

#[tokio::test]
async fn a_new_name_shows_in_the_queue_and_in_old_scores() {
    let s =
        start(Opts { patch: json!({"party": {"autoplay": false}}), ..Default::default() }).await;
    let (g, id, _) = join(&s, json!({})).await;
    assert_eq!(s.post("/performances", Some(&g), result("song-0", "all", 90.0)).await.0, 201);
    let mut w = s.ws(json!({"kind": "remote", "token": g})).await;
    w.send(Ws::enqueue("song-1")).await;
    w.room("queued", |r| r["queue"][0]["requested_by"]["name"] == "訪客 1").await;
    assert_eq!(
        s.call(Method::PATCH, "/me", Some(&g), json!({"profile": {"name": "小美"}})).await.0,
        200
    );
    let r = w.room("renamed", |r| r["queue"][0]["requested_by"]["name"] == "小美").await;
    assert_eq!(r["queue"][0]["singers"][0]["profile"]["name"], "小美");
    let board = s.get("/songs/song-0/leaderboard", Some(&g)).await.1;
    // Scores record only who, and names are always read from the current one
    assert_eq!(board[0]["profile_id"], json!(id), "{board}");
    assert_eq!(s.get(&format!("/profiles/{id}"), Some(&g)).await.1["name"], "小美");
    // Renaming frees the number
    assert_eq!(next(&s).await, "訪客 1");
    s.stop().await;
}

/// The owner adds two guests on the host to sing together, neither signed in.
#[tokio::test]
async fn two_guests_sing_a_duet_on_the_host() {
    let s = start(Opts {
        patch: json!({"party": {"autoplay": false, "show_result_ms": 60000}}),
        ..Default::default()
    })
    .await;
    let (o, oid) = s.owner().await;
    let mut singers = vec![];
    for part in ["a", "b"] {
        let r =
            s.req(Method::POST, "/guests").bearer_auth(&o).json(&json!({})).send().await.unwrap();
        // No token is issued, and one's own sign-in is untouched
        assert!(r.status() == 201 && r.headers().get("set-cookie").is_none());
        let p: Value = r.json().await.unwrap();
        assert!(p.get("token").is_none() && p["role"] == "guest", "{p}");
        singers.push(json!({"part": part, "profile": p}));
    }
    assert_eq!(s.get("/me", Some(&o)).await.1["profile"]["id"], json!(oid));
    let id = |i: usize| singers[i]["profile"]["id"].as_str().unwrap().to_string();
    assert_eq!(s.app().db.read(|c| Ok(c.query_row("SELECT COUNT(*) FROM sessions s JOIN profiles p ON p.id=s.profile_id WHERE p.local_guest=1", [], |r| r.get::<_, i64>(0))?)).await.unwrap(), 0);
    let mut stage = s.ws(json!({"kind": "stage", "token": o})).await;
    stage.send(json!({"type": "enqueue", "song_id": "song-0", "key": null, "next": false, "singers": singers})).await;
    // A rename appears in the list at once
    stage
        .room("queued", |r| r["queue"].as_array().unwrap().len() == 1 || r["current"].is_object())
        .await;
    assert_eq!(
        s.call(Method::PATCH, &format!("/guests/{}", id(1)), Some(&o), json!({"name": "阿姨"}))
            .await
            .1["name"],
        "阿姨"
    );
    stage.send(json!({"type": "play"})).await;
    let r = stage.room("singing", |r| r["current"].is_object() && r["phase"] == "singing").await;
    let slot = |i: usize| {
        (
            r["current"]["singers"][i]["profile"]["name"].as_str(),
            r["current"]["singers"][i]["mic_id"].as_str(),
        )
    };
    assert_eq!((slot(0).0, slot(1).0), (Some("訪客 1"), Some("阿姨")), "{r}");
    assert!(
        slot(0).1.is_some() && slot(1).1.is_some() && slot(0).1 != slot(1).1,
        "{}",
        r["current"]
    );
    stage.send(json!({"type": "finished", "result": [result("song-0", "a", 91.0), result("song-0", "b", 72.0)]})).await;
    stage
        .until("result", |m| {
            m["type"] == "result" && m["performances"].as_array().unwrap().len() == 2
        })
        .await;
    for (id, total) in [(id(0), 91.0), (id(1), 72.0)] {
        let h = s.get(&format!("/profiles/{id}/performances"), Some(&o)).await.1;
        assert_eq!(
            (h["total"].as_u64(), h["items"][0]["score"]["total"].as_f64()),
            (Some(1), Some(total)),
            "{h}"
        );
    }
    // Someone joining by phone later is a different person and is not merged automatically
    let (_, phone, name) = join(&s, json!({})).await;
    assert!(phone != id(0) && phone != id(1) && name == "訪客 2");
    assert_eq!(s.get("/guests", Some(&o)).await.1.as_array().unwrap().len(), 2);
    assert_eq!(
        s.call(Method::PATCH, &format!("/guests/{phone}"), Some(&o), json!({"name": "x"})).await.0,
        404
    );
    s.stop().await;
}

#[tokio::test]
async fn who_may_add_guests_and_how_many() {
    let s = start(Opts::default()).await;
    let ((o, oid), (m, _)) = (s.owner().await, s.account("M", Role::Member).await);
    let (g, _, _) = join(&s, json!({"name": "G"})).await;
    let add = async |t: Option<&str>| s.post("/guests", t, json!({})).await.0.as_u16();
    // A screen on the host with no sign-in and members can; guests and outsiders without a sign-in
    // cannot
    assert_eq!((add(None).await, add(Some(&m)).await, add(Some(&g)).await), (201, 201, 403));
    assert_eq!(
        send(s.req(Method::POST, "/guests").header(LAN.0, LAN.1).json(&json!({}))).await.0,
        401
    );
    // When only the owner may adjust other people's songs, members cannot add guests either
    let set =
        async |b: Value| assert_eq!(s.call(Method::PATCH, "/settings", Some(&o), b).await.0, 200);
    set(json!({"party": {"can_control": "owner"}})).await;
    assert_eq!(
        (add(Some(&m)).await, add(Some(&o)).await, s.get("/guests", Some(&m)).await.0.as_u16()),
        (403, 201, 403)
    );
    set(json!({"party": {"can_control": "everyone"}})).await;
    assert_eq!((add(Some(&m)).await, add(Some(&g)).await), (201, 403));
    // This endpoint cannot change members
    assert_eq!(
        s.call(Method::PATCH, &format!("/guests/{oid}"), Some(&o), json!({"name": "x"})).await.0,
        404
    );
    assert_eq!(s.post("/guests", Some(&o), json!({"name": "小美"})).await.1["name"], "小美");
    while s.get("/guests", Some(&o)).await.1.as_array().unwrap().len() < 24 {
        assert_eq!(add(Some(&o)).await, 201);
    }
    assert_eq!(s.post("/guests", Some(&o), json!({})).await.1["code"], "conflict");
    // Cleared after 24 hours without use; the time starts over once used
    let kept = s.get("/guests", Some(&o)).await.1[5]["id"].as_str().unwrap().to_string();
    let k = kept.clone();
    s.app().db.write(move |c| {
        c.execute("UPDATE profiles SET created_at=created_at-90000000, last_seen_at=last_seen_at-90000000 WHERE local_guest=1", [])?;
        kara_server::profiles::touch_local_guest(c, &k)?;
        kara_server::profiles::purge(c)
    }).await.unwrap();
    let left = s.get("/guests", Some(&o)).await.1;
    assert_eq!((left.as_array().unwrap().len(), &left[0]["id"]), (1, &json!(kept)));
    set(json!({"features": {"guests": false}})).await;
    assert_eq!(s.post("/guests", Some(&o), json!({})).await.1["code"], "feature_disabled");
    s.stop().await;
}
