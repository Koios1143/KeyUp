//! Playlists, multi-song import, simple and one-off requests, chunked uploads.
mod common;
use common::*;
use kara_core::Role;
use kara_server::{library, util::now_ms};
use reqwest::Method;
use serde_json::{Value, json};
use std::time::Duration;

/// Simulated imports need a synthesized template.
fn template(s: &Server) {
    let lib = s.dir.join("library");
    let d = lib.join("demo-01");
    std::fs::create_dir_all(&d).unwrap();
    for f in ["song.json", "chart.json", "f0.json"] {
        std::fs::copy(lib.join("song-0").join(f), d.join(f)).unwrap();
    }
    for f in ["original.flac", "instrumental.flac", "lead.flac", "backing.flac", "cover.jpg"] {
        std::fs::write(d.join(f), b"x").unwrap();
    }
}
async fn settled(s: &Server, job: &Value, t: &str) -> Value {
    for _ in 0..400 {
        let j = s.get(&format!("/imports/{}", job["id"].as_str().unwrap()), Some(t)).await.1;
        if ["done", "failed", "cancelled"].contains(&j["state"].as_str().unwrap()) {
            return j;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("import did not finish");
}
fn url(u: &str) -> Value {
    json!({"source": {"type": "url", "url": format!("https://www.youtube.com/watch?v={u}")}, "title": u})
}
fn titles(l: &Value) -> Vec<String> {
    l["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| {
            i["song"]["title"].as_str().or(i["job"]["title"].as_str()).unwrap_or("?").to_string()
        })
        .collect()
}

#[tokio::test]
async fn playlists_sharing_order_and_queue() {
    let s = start(Opts {
        patch: json!({"party": {"autoplay": false, "fair_queue": false}}),
        ..Default::default()
    })
    .await;
    let (owner, _) = s.owner().await;
    let (a, _) = s.account("A", Role::Member).await;
    let (b, _) = s.account("B", Role::Member).await;
    let (g, _) = s.guest("G").await;
    assert_eq!(s.post("/playlists", Some(&g), json!({"name": "x"})).await.0, 403);
    assert_eq!(s.post("/playlists", Some(&a), json!({"name": "  "})).await.0, 400);
    let (st, l) = s.post("/playlists", Some(&a), json!({"name": "明天"})).await;
    assert_eq!(
        (st.as_u16(), &l["name"], &l["shared"], &l["owner"]["name"]),
        (201, &json!("明天"), &json!(false), &json!("A"))
    );
    let p = format!("/playlists/{}", l["id"].as_str().unwrap());
    let items = format!("{p}/items");
    let mut w = s.ws(json!({"kind": "stage", "token": a})).await;
    for (i, k) in [(0, json!(null)), (1, json!(30)), (2, json!(null))] {
        assert_eq!(
            s.post(&items, Some(&a), json!({"song_id": format!("song-{i}"), "key": k})).await.0,
            201
        );
    }
    w.until("change notice", |m| m["type"] == "playlist_changed" && m["playlist_id"] == l["id"])
        .await;
    assert_eq!(s.post(&items, Some(&a), json!({"song_id": "nope"})).await.0, 404);
    let full = s.get(&p, Some(&a)).await.1;
    assert_eq!(
        (&full["count"], &full["ready"], &full["items"][1]["key"]),
        (&json!(3), &json!(3), &json!(12))
    );
    assert!(full["duration_ms"].as_f64().unwrap() > 0.0);
    let covers = json!([{"song_id": "song-0", "path": null, "color": null}, {"song_id": "song-1", "path": null, "color": null}, {"song_id": "song-2", "path": null, "color": null}]);
    assert_eq!(
        (&full["covers"], &s.get("/playlists", Some(&a)).await.1[0]["covers"]),
        (&covers, &covers)
    );
    // Not shared: others cannot see it, not even the server owner
    for t in [&b, &owner, &g] {
        assert_eq!(s.get(&p, Some(t)).await.0, 404);
        assert_eq!(s.get("/playlists", Some(t)).await.1, json!([]));
    }
    s.call(Method::PATCH, &p, Some(&a), json!({"shared": true})).await;
    // Shared: visible but not editable
    for (t, edit) in [(&b, 403), (&g, 403)] {
        assert_eq!(s.get(&p, Some(t)).await.0, 200);
        assert_eq!(s.post(&items, Some(t), json!({"song_id": "song-0"})).await.0.as_u16(), edit);
    }
    let (_, l2) = s.call(Method::PATCH, &p, Some(&a), json!({"collaborative": true})).await;
    assert_eq!((&l2["shared"], &l2["collaborative"]), (&json!(true), &json!(true)));
    assert_eq!(s.post(&items, Some(&g), json!({"song_id": "song-0"})).await.0, 403);
    assert_eq!(s.post(&items, Some(&b), json!({"song_id": "song-0"})).await.0, 201);
    assert_eq!(s.call(Method::PATCH, &p, Some(&b), json!({"name": "mine"})).await.0, 403);
    // Reorder, set key, remove
    let id = |v: &Value, i: usize| v["items"][i]["id"].clone();
    let v = s.get(&p, Some(&b)).await.1;
    assert_eq!(s.call(Method::PATCH, &items, Some(&b), json!({"order": ["x"]})).await.0, 400);
    let v =
        s.call(Method::PATCH, &items, Some(&b), json!({"order": [id(&v, 2), id(&v, 0)]})).await.1;
    assert_eq!(
        v["items"].as_array().unwrap().iter().map(|i| &i["song"]["id"]).collect::<Vec<_>>(),
        ["song-2", "song-0", "song-1", "song-0"]
    );
    let v = s
        .call(
            Method::PATCH,
            &format!("{items}/{}", id(&v, 0).as_str().unwrap()),
            Some(&b),
            json!({"key": -3}),
        )
        .await
        .1;
    assert_eq!(v["items"][0]["key"], -3);
    for want in [204, 404] {
        assert_eq!(
            s.call(
                Method::DELETE,
                &format!("{items}/{}", id(&v, 3).as_str().unwrap()),
                Some(&b),
                Value::Null
            )
            .await
            .0,
            want
        );
    }
    // Add the whole list to the queue; one undo
    w.send(json!({"type": "enqueue_playlist", "playlist_id": l["id"], "shuffle": false})).await;
    let r = w.room("list queued", |r| r["queue"].as_array().unwrap().len() == 3).await;
    assert_eq!(
        r["queue"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| (i["song"]["id"].as_str().unwrap(), i["scoring"].as_bool().unwrap()))
            .collect::<Vec<_>>(),
        [("song-2", true), ("song-0", true), ("song-1", true)]
    );
    assert_eq!((&r["queue"][0]["key"], &r["queue"][2]["key"]), (&json!(-3), &json!(12)));
    w.send(json!({"type": "save_queue", "name": "今晚", "history": false})).await;
    w.until("saved", |m| m["type"] == "playlist_changed").await;
    let saved = s
        .get("/playlists", Some(&a))
        .await
        .1
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["name"] == "今晚")
        .cloned()
        .unwrap();
    assert_eq!((&saved["count"], &saved["shared"]), (&json!(3), &json!(false)));
    // Guests can request from shared playlists, cannot save playlists and cannot use unshared ones
    let mut gw = s.ws(json!({"kind": "remote", "token": g})).await;
    gw.send(json!({"type": "save_queue", "name": "x", "history": false})).await;
    assert_eq!(gw.error().await, "forbidden");
    gw.send(json!({"type": "enqueue_playlist", "playlist_id": saved["id"], "shuffle": false}))
        .await;
    assert_eq!(gw.error().await, "not_found");
    // A deleted song disappears from playlists; deleting an account also deletes its unshared
    // playlists
    assert_eq!(s.call(Method::DELETE, "/songs/song-1", Some(&owner), Value::Null).await.0, 204);
    assert_eq!(s.get(&p, Some(&a)).await.1["count"], 2);
    assert_eq!(s.call(Method::DELETE, &p, Some(&b), Value::Null).await.0, 403);
    assert_eq!(s.call(Method::DELETE, &p, Some(&owner), Value::Null).await.0, 204);
    assert_eq!(s.get(&p, Some(&a)).await.0, 404);
    s.stop().await;
}

#[tokio::test]
async fn batch_import_fills_a_playlist() {
    let s = start(Opts::default()).await;
    template(&s);
    let (a, _) = s.account("A", Role::Member).await;
    let (b, _) = s.account("B", Role::Member).await;
    let l = s.post("/playlists", Some(&a), json!({"name": "明天"})).await.1;
    let p = format!("/playlists/{}", l["id"].as_str().unwrap());
    let mut one = url("one");
    one["temporary"] = json!(true);
    let bad = json!({"source": {"type": "url", "url": "https://vimeo.com/1"}, "title": "bad"});
    let body = json!({"items": [one, url("fail"), bad, url("two")], "playlist_id": l["id"]});
    assert_eq!(
        s.post("/imports/batch", Some(&b), body.clone()).await.0,
        404,
        "someone else's private list"
    );
    assert_eq!(s.post("/imports/batch", Some(&a), json!({"items": []})).await.0, 400);
    let (st, jobs) = s.post("/imports/batch", Some(&a), body).await;
    assert_eq!(st, 202, "{jobs}");
    assert_eq!(
        jobs.as_array()
            .unwrap()
            .iter()
            .map(|j| (j["state"].as_str().unwrap(), j["error"]["code"].as_str().unwrap_or("")))
            .collect::<Vec<_>>(),
        [("queued", ""), ("queued", ""), ("failed", "forbidden"), ("queued", "")]
    );
    // Already in the playlist before processing finishes
    assert_eq!(titles(&s.get(&p, Some(&a)).await.1), ["one", "fail", "two"]);
    for i in [0, 1, 3] {
        settled(&s, &jobs[i], &a).await;
    }
    let v =
        wait(&s, &p, &a, |v| v["ready"] == 2 && v["items"][1]["job"]["state"] == "failed").await;
    assert_eq!(
        (titles(&v), &v["items"][0]["job"], &v["items"][0]["song"]["temporary"]),
        (vec!["one".into(), "fail".into(), "two".into()], &Value::Null, &json!(false))
    );
    // After a successful retry the same item becomes a playable song
    s.post(&format!("/imports/{}/retry", jobs[1]["id"].as_str().unwrap()), Some(&a), Value::Null)
        .await;
    wait(&s, &p, &a, |v| v["ready"] == 3 && v["items"][1]["job"].is_null()).await;
    // Cancelled jobs do not stay in the playlist
    let mut third = url("three");
    third["playlist_id"] = l["id"].clone();
    let j = s.post("/imports", Some(&a), third).await.1;
    s.call(
        Method::DELETE,
        &format!("/imports/{}", j["id"].as_str().unwrap()),
        Some(&a),
        Value::Null,
    )
    .await;
    wait(&s, &p, &a, |v| v["count"] == 3).await;
    s.stop().await;
}
async fn wait(s: &Server, p: &str, t: &str, f: impl Fn(&Value) -> bool) -> Value {
    let mut v = Value::Null;
    for _ in 0..200 {
        v = s.get(p, Some(t)).await.1;
        if f(&v) {
            return v;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("timeout: {v:#}");
}

#[tokio::test]
async fn links_are_expanded() {
    let s = start(Opts::default()).await;
    let (t, _) = s.account("A", Role::Member).await;
    let go = |text: &str| {
        let b = json!({"text": text});
        let t = t.clone();
        let s = &s;
        async move { s.post("/import/resolve", Some(&t), b).await }
    };
    let (st, v) = go(
        "清單 https://www.youtube.com/playlist?list=PL1234567890 還有 https://youtu.be/abcdefghijk",
    )
    .await;
    assert_eq!((st.as_u16(), v.as_array().unwrap().len()), (200, 25));
    assert_eq!(go("沒有連結").await.0, 400);
    assert_eq!(go("https://vimeo.com/1").await.0, 403);
    assert_eq!(
        go("https://www.youtube.com/watch?v=failfailfai").await.1["code"],
        "source_unavailable"
    );
    let d = s
        .post(
            "/import/resolve?detail=true",
            Some(&t),
            json!({"text": "https://www.youtube.com/playlist?list=PL1234567890"}),
        )
        .await
        .1;
    assert_eq!(
        (&d["links"][0]["title"], &d["unavailable"], d["hits"].as_array().unwrap().len()),
        (&json!("示範播放清單"), &json!(2), 24)
    );
    assert_eq!(
        send(
            s.req(Method::POST, "/import/resolve").header(LAN.0, LAN.1).json(&json!({"text": "x"}))
        )
        .await
        .0,
        401
    );
    s.stop().await;
}

#[tokio::test]
async fn one_time_songs_leave_no_trace() {
    let s =
        start(Opts { patch: json!({"party": {"autoplay": false}}), ..Default::default() }).await;
    template(&s);
    let (owner, _) = s.owner().await;
    let (t, _) = s.account("A", Role::Member).await;
    let (g, _) = s.guest("G").await;
    let mut w = s.ws(json!({"kind": "stage", "token": t})).await;
    let body = |u: &str| {
        let mut b = url(u);
        (b["mode"], b["temporary"], b["enqueue_room"]) =
            (json!("simple"), json!(true), json!("local"));
        b
    };
    let job = s.post("/imports", Some(&g), body("once")).await.1;
    assert_eq!(
        (
            &job["mode"],
            &job["temporary"],
            job["stages"]
                .as_array()
                .unwrap()
                .iter()
                .map(|x| x["stage"].as_str().unwrap())
                .collect::<Vec<_>>()
        ),
        (&json!("simple"), &json!(true), vec!["fetch", "lyrics", "package"])
    );
    let r = w.room("queued", ready(1)).await;
    let (song, item) = (r["queue"][0]["song"].clone(), r["queue"][0]["id"].clone());
    let id = song["id"].as_str().unwrap().to_string();
    assert_eq!(
        (
            &song["mode"],
            &song["temporary"],
            &r["queue"][0]["scoring"],
            &song["readiness"]["melody"]
        ),
        (&json!("simple"), &json!(true), &json!(false), &json!(false))
    );
    settled(&s, &job, &t).await;
    // Not in the library, but playable
    let all = s.get("/songs", Some(&t)).await.1;
    assert!(all["items"].as_array().unwrap().iter().all(|x| x["id"] != song["id"]), "{all}");
    assert_eq!(s.get(&format!("/songs/{id}"), Some(&t)).await.0, 200);
    // No score screen and no record after singing
    w.send(json!({"type": "play"})).await;
    let r = w.room("started", |r| r["phase"] != "idle").await;
    if r["phase"] == "ready" {
        w.send(json!({"type": "play"})).await;
        w.room("singing", |r| r["phase"] == "singing").await;
    }
    w.send(json!({"type": "finished", "result": [result(&id, "a", 90.0)]})).await;
    let r = w.room("finished", |r| r["current"].is_null()).await;
    assert_eq!(
        (
            &r["phase"],
            &r["history"][0]["item"]["id"],
            &r["history"][0]["skipped"],
            &r["history"][0]["performances"]
        ),
        (&json!("idle"), &item, &json!(false), &json!([]))
    );
    let (_, me) = s.get("/me", Some(&t)).await;
    assert_eq!(
        s.get(
            &format!("/profiles/{}/performances", me["profile"]["id"].as_str().unwrap()),
            Some(&t)
        )
        .await
        .1["total"],
        0
    );
    assert_eq!(s.post("/performances", Some(&t), result(&id, "a", 90.0)).await.0, 409);
    // Still within 24 hours: kept; deleted after that. Ones kept in the library are not deleted
    let other = s
        .post("/imports", Some(&t), {
            let mut b = body("kept");
            b["enqueue_room"] = Value::Null;
            b
        })
        .await
        .1;
    let kept = settled(&s, &other, &t).await["song_id"].as_str().unwrap().to_string();
    assert_eq!(
        s.call(Method::PATCH, &format!("/songs/{kept}"), Some(&g), json!({"temporary": false}))
            .await
            .0,
        403
    );
    assert_eq!(
        s.call(Method::PATCH, &format!("/songs/{kept}"), Some(&t), json!({"temporary": false}))
            .await
            .1["temporary"],
        false
    );
    assert_eq!(
        s.call(Method::PATCH, &format!("/songs/{kept}"), Some(&t), json!({"temporary": true}))
            .await
            .0,
        400
    );
    assert!(
        s.get("/songs", Some(&t)).await.1["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x["id"] == kept.as_str())
    );
    assert_eq!(library::remove_expired(s.app(), now_ms()).await.unwrap(), 0);
    assert_eq!(library::remove_expired(s.app(), now_ms() + 25.0 * 3_600_000.0).await.unwrap(), 1);
    assert_eq!(
        (
            s.get(&format!("/songs/{id}"), Some(&t)).await.0.as_u16(),
            s.get(&format!("/songs/{kept}"), Some(&t)).await.0.as_u16()
        ),
        (404, 200)
    );
    assert!(!s.dir.join("library").join(&id).exists());
    // A finished simple song can be changed to full production
    let r = s
        .post(
            &format!("/imports/{}/retry", other["id"].as_str().unwrap()),
            Some(&t),
            json!({"mode": "full"}),
        )
        .await;
    assert_eq!(
        (r.0.as_u16(), &r.1["mode"], r.1["stages"].as_array().unwrap().len()),
        (202, &json!("full"), 8)
    );
    settled(&s, &other, &t).await;
    assert_eq!(s.get(&format!("/songs/{kept}"), Some(&t)).await.1["mode"], "full");
    // One-off requests can be turned off separately
    s.call(Method::PATCH, "/settings", Some(&owner), json!({"party": {"can_once": "members"}}))
        .await;
    assert_eq!(s.post("/imports", Some(&g), body("again")).await.0, 403);
    s.stop().await;
}
#[tokio::test]
async fn scoring_can_be_switched_off_per_song() {
    let s = start(Opts {
        patch: json!({"party": {"autoplay": false}, "features": {"recording": false}}),
        ..Default::default()
    })
    .await;
    let (t, id) = s.account("A", Role::Member).await;
    let mut w = s.ws(json!({"kind": "stage", "token": t})).await;
    w.send(Ws::enqueue("song-0")).await;
    let r = w.room("queued", |r| r["queue"].as_array().unwrap().len() == 1).await;
    w.send(json!({"type": "update_item", "item_id": r["queue"][0]["id"], "key": null, "rate": null, "scoring": false, "singers": null})).await;
    w.room("scoring off", |r| r["queue"][0]["scoring"] == false).await;
    w.send(json!({"type": "play"})).await;
    let r = w.room("started", |r| r["phase"] != "idle").await;
    if r["phase"] == "ready" {
        w.send(json!({"type": "play"})).await;
        w.room("singing", |r| r["phase"] == "singing").await;
    }
    w.send(json!({"type": "finished", "result": [result("song-0", "a", 90.0)]})).await;
    let r = w.room("no result screen", |r| r["phase"] != "singing").await;
    assert_eq!(r["phase"], "idle");
    let h = s.get(&format!("/profiles/{id}/performances"), Some(&t)).await.1;
    assert_eq!(h["total"], 0, "unscored songs leave no performance");
    assert_eq!(s.get("/songs/song-0", Some(&t)).await.1["play_count"], 1);
    assert_eq!(s.get("/songs/song-0/leaderboard", Some(&t)).await.1, json!([]));
    s.stop().await;
}

#[tokio::test]
async fn unknown_songs_ask_for_details() {
    let s = start(Opts::default()).await;
    template(&s);
    let (t, _) = s.account("A", Role::Member).await;
    let job = s
        .post(
            "/imports",
            Some(&t),
            json!({"source": {"type": "url", "url": "https://www.youtube.com/watch?v=unknown"}}),
        )
        .await
        .1;
    let j = settled(&s, &job, &t).await;
    assert_eq!(
        (&j["state"], j["needs_info"]["guesses"].as_array().unwrap().len()),
        (&json!("done"), 3),
        "the job does not stop"
    );
    let p = format!("/imports/{}/info", j["id"].as_str().unwrap());
    assert_eq!(s.post(&p, Some(&t), json!({"artist": "x"})).await.0, 400);
    assert_eq!(s.post(&p, Some(&t), json!({"title": "新歌名", "artist": "歌手"})).await.0, 202);
    let j = settled(&s, &job, &t).await;
    assert_eq!(
        (&j["title"], &j["needs_info"], j["stages"].as_array().unwrap().len()),
        (&json!("新歌名"), &Value::Null, 4)
    );
    wait(&s, &format!("/songs/{}", j["song_id"].as_str().unwrap()), &t, |v| v["title"] == "新歌名")
        .await;
    assert_eq!(s.post(&p, Some(&t), json!({"dismiss": true})).await.0, 202);
    s.stop().await;
}

#[tokio::test]
async fn uploads_resume_after_a_break() {
    let s = start(Opts::default()).await;
    let (t, _) = s.account("A", Role::Member).await;
    let (b, _) = s.account("B", Role::Member).await;
    let data: Vec<u8> = (0..300_000u32).map(|x| (x % 253) as u8).collect();
    let new = |n: &str, z: u64| json!({"name": n, "bytes": z});
    assert_eq!(s.post("/uploads/resumable", Some(&t), new("x.exe", 5)).await.0, 400);
    assert_eq!(s.post("/uploads/resumable", Some(&t), new("x.mp3", 0)).await.0, 400);
    assert_eq!(s.post("/uploads/resumable", Some(&t), new("x.mp3", 5 << 30)).await.0, 413);
    let (st, u) = s.post("/uploads/resumable", Some(&t), new("../歌.mp3", data.len() as u64)).await;
    assert_eq!((st.as_u16(), &u["name"], &u["offset"]), (201, &json!("歌.mp3"), &json!(0)));
    let p = format!("/uploads/{}", u["upload_id"].as_str().unwrap());
    let put = |at: usize, d: &[u8], t: &str| {
        send(s.req(Method::PUT, &format!("{p}?offset={at}")).bearer_auth(t).body(d.to_vec()))
    };
    assert_eq!(put(0, &data[..100_000], &t).await.1["offset"], 100_000);
    assert_eq!(put(0, &data[..100_000], &t).await.0, 409, "wrong offset");
    assert_eq!(
        (put(100_000, &data[..9], &b).await.0.as_u16(), s.get(&p, Some(&b)).await.0.as_u16()),
        (404, 404),
        "someone else's upload"
    );
    // Disconnect halfway through the transfer
    {
        use tokio::io::AsyncWriteExt;
        let mut c = tokio::net::TcpStream::connect(("127.0.0.1", s.port)).await.unwrap();
        c.write_all(format!("PUT /api/v1{p}?offset=100000 HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {t}\r\nContent-Length: 200000\r\n\r\n").as_bytes()).await.unwrap();
        c.write_all(&data[100_000..150_000]).await.unwrap();
        c.flush().await.unwrap();
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    let v = s.get(&p, Some(&t)).await.1;
    assert_eq!((&v["offset"], &v["done"]), (&json!(150_000), &json!(false)));
    let imp = json!({"source": {"type": "upload", "upload_id": u["upload_id"]}});
    assert_eq!(s.post("/imports", Some(&t), imp.clone()).await.0, 404, "not complete yet");
    assert_eq!(put(150_000, &data, &t).await.0, 400, "too much");
    let at = s.get(&p, Some(&t)).await.1["offset"].as_u64().unwrap() as usize;
    assert!(at >= 150_000);
    assert_eq!(put(at, &data[at..], &t).await.1["done"], true);
    assert_eq!(
        std::fs::read(s.dir.join("uploads").join(u["upload_id"].as_str().unwrap()).join("歌.mp3"))
            .unwrap()
            .len(),
        data.len()
    );
    assert_eq!(s.post("/imports", Some(&t), imp).await.0, 202);
    assert_eq!(
        s.get(&format!("/archives/{}", u["upload_id"].as_str().unwrap()), Some(&t)).await.0,
        404,
        "not an archive"
    );
    assert_eq!(s.call(Method::DELETE, &p, Some(&t), Value::Null).await.0, 204);
    assert_eq!(s.get(&p, Some(&t)).await.0, 404);
    s.stop().await;
}

#[tokio::test]
async fn a_second_editor_does_not_overwrite_the_first() {
    let s = start(Opts::default()).await;
    let (t, _) = s.account("A", Role::Member).await;
    let p = "/songs/song-0/chart";
    let r = s.req(Method::GET, p).bearer_auth(&t).send().await.unwrap();
    let v1 = r.headers()["etag"].to_str().unwrap().to_string();
    let mut ch: Value = r.json().await.unwrap();
    ch["lines"][0]["start_ms"] = json!(ch["lines"][0]["start_ms"].as_u64().unwrap() + 1);
    let put = |v: &str, ch: &Value| {
        s.req(Method::PUT, p).bearer_auth(&t).header("if-match", v).json(ch).send()
    };
    let r = put(&v1, &ch).await.unwrap();
    assert_eq!(r.status(), 200);
    let v2 = r.headers()["etag"].to_str().unwrap().to_string();
    assert_ne!(v1, v2);
    // Someone holding an old version cannot overwrite
    let mut other = ch.clone();
    (other["lines"], other["notes"]) = (json!([]), json!([]));
    let r = put(&v1, &other).await.unwrap();
    assert_eq!(
        (r.status().as_u16(), r.json::<Value>().await.unwrap()["code"].clone()),
        (409, json!("conflict"))
    );
    let now = s.req(Method::GET, p).bearer_auth(&t).send().await.unwrap();
    assert_eq!(now.headers()["etag"].to_str().unwrap(), v2);
    assert_eq!(
        now.json::<Value>().await.unwrap()["lines"][0]["start_ms"],
        ch["lines"][0]["start_ms"]
    );
    // It can be saved with some lines not yet timed, but does not count as fully timed
    let n = ch["lines"].as_array().unwrap().len();
    assert!(n > 2);
    for k in ["start_ms", "end_ms"] {
        ch["lines"][1][k] = json!(0);
    }
    for x in ch["lines"][1]["tokens"].as_array_mut().unwrap() {
        for k in ["start_ms", "end_ms"] {
            x[k] = json!(0);
        }
    }
    let r = put(&format!("W/{v2}"), &ch).await.unwrap();
    assert_eq!(r.status(), 200, "{}", r.text().await.unwrap());
    assert_eq!(s.get("/songs/song-0", Some(&t)).await.1["readiness"]["timing"], false);
    // Without a version, save directly as before
    assert_eq!(s.call(Method::PUT, p, Some(&t), ch).await.0, 200);
    s.stop().await;
}

#[tokio::test]
async fn leaderboard_can_be_limited_to_a_period() {
    let s = start(Opts::default()).await;
    let (a, id) = s.account("A", Role::Member).await;
    assert_eq!(s.post("/performances", Some(&a), result("song-0", "a", 95.0)).await.0, 201);
    let old = kara_server::util::now_ms() - 40.0 * 86_400_000.0;
    s.app()
        .db
        .write(move |c| {
            Ok(c.execute(
                "UPDATE performances SET sung_at=?1, json=json_set(json,'$.sung_at',?1)",
                [old],
            )?)
        })
        .await
        .unwrap();
    assert_eq!(s.post("/performances", Some(&a), result("song-0", "a", 80.0)).await.0, 201);
    let best = async |q: &str| s.get(&format!("/songs/song-0/leaderboard{q}"), Some(&a)).await.1;
    let (all, month) = (best("").await, best(&format!("?since={}", old + 1000.0)).await);
    assert_eq!(
        (&all[0]["score"]["total"], &month[0]["score"]["total"], &month[0]["profile_id"]),
        (&json!(95.0), &json!(80.0), &json!(id))
    );
    assert_eq!(best(&format!("?since={}", old * 2.0)).await, json!([]));
    s.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn resolving_and_replacing_lyrics_check_the_version() {
    let s = start(Opts::default()).await;
    let (t, _) = s.account("A", Role::Member).await;
    let p = "/songs/song-1/chart";
    let read = || async {
        let r = s.req(Method::GET, p).bearer_auth(&t).send().await.unwrap();
        (r.headers()["etag"].to_str().unwrap().to_string(), r.json::<Value>().await.unwrap())
    };
    let post = |p: String, v: Option<String>, b: Value| {
        let r = s.req(Method::POST, &p).bearer_auth(&t).json(&b);
        async move {
            let r = match v {
                Some(v) => r.header("if-match", v),
                None => r,
            }
            .send()
            .await
            .unwrap();
            (
                r.status().as_u16(),
                r.headers().get("etag").map(|v| v.to_str().unwrap().to_string()),
                r.json::<Value>().await.unwrap(),
            )
        }
    };
    let line = s.get(p, Some(&t)).await.1["lines"][0].clone();
    let text = line["tokens"][0]["text"].clone();
    let c = json!({"id": "c1", "line_id": line["id"], "start_ms": line["start_ms"], "end_ms": line["end_ms"], "source_text": text, "heard_text": "換", "use_heard": false, "confidence": 0.5, "resolved": false});
    std::fs::write(s.dir.join("library/song-1/conflicts.json"), json!([c]).to_string()).unwrap();
    let c = s.get("/songs/song-1/conflicts", Some(&t)).await.1[0].clone();
    let (resolve, apply) = (
        format!("/songs/song-1/conflicts/{}", c["id"].as_str().unwrap()),
        "/songs/song-1/lyrics/apply".to_string(),
    );
    let (v1, mut ch) = read().await;
    // Someone else saved first
    ch["lines"][0]["start_ms"] = json!(ch["lines"][0]["start_ms"].as_u64().unwrap() + 1);
    assert_eq!(s.call(Method::PUT, p, Some(&t), ch).await.0, 200);
    let (v2, theirs) = read().await;
    let jobs = s.get("/imports", Some(&t)).await.1.as_array().unwrap().len();
    for (path, body) in
        [(&resolve, json!({"use_heard": true})), (&apply, json!({"text": "新的歌詞"}))]
    {
        let r = post(path.clone(), Some(v1.clone()), body).await;
        assert_eq!((r.0, &r.2["code"]), (409, &json!("conflict")), "{path}");
    }
    assert_eq!(read().await, (v2.clone(), theirs));
    assert_eq!(s.get("/songs/song-1/conflicts", Some(&t)).await.1[0], c);
    assert_eq!(s.get("/imports", Some(&t)).await.1.as_array().unwrap().len(), jobs);
    // When the version matches, do it and return the new version for the next step
    let r = post(resolve.clone(), Some(format!("W/{v2}")), json!({"use_heard": true})).await;
    assert_eq!(
        (r.0, &r.2[0]["resolved"], &r.2[0]["use_heard"]),
        (200, &json!(true), &json!(true)),
        "{}",
        r.2
    );
    let v3 = r.1.unwrap();
    assert_ne!(v3, v2);
    assert_eq!(read().await.0, v3);
    assert_eq!(post(resolve.clone(), Some(v2.clone()), json!({"use_heard": false})).await.0, 409);
    // Without a version, as before
    assert_eq!(post(resolve, None, json!({"use_heard": false})).await.0, 200);
    assert_eq!(post(apply.clone(), Some(v3), json!({"text": "新的歌詞"})).await.0, 409);
    assert_eq!(post(apply.clone(), Some(read().await.0), json!({"text": "新的歌詞"})).await.0, 202);
    assert_eq!(post(apply, None, json!({"text": "新的歌詞"})).await.0, 202);
    s.stop().await;
}

/// After the owner turns on "keep sung songs in the library", one-off songs are kept once sung and
/// their scores recorded; ones removed before singing are not kept.
#[tokio::test]
async fn sung_requests_stay_when_the_owner_says_so() {
    let s = start(Opts { patch: json!({"party": {"autoplay": false, "keep_requests": true}, "features": {"recording": true}}), ..Default::default() }).await;
    template(&s);
    let (o, _) = s.owner().await;
    let (g, _) = s.guest("G").await;
    let mut w = s.ws(json!({"kind": "stage", "token": o})).await;
    let mut ids = vec![];
    for u in ["sung", "removed"] {
        let mut b = url(u);
        (b["temporary"], b["enqueue_room"]) = (json!(true), json!("local"));
        let job = s.post("/imports", Some(&g), b).await.1;
        ids.push(settled(&s, &job, &o).await["song_id"].as_str().unwrap().to_string());
    }
    let r = w.room("both queued", ready(2)).await;
    let last =
        r["queue"].as_array().unwrap().iter().find(|i| i["song"]["id"] == ids[1].as_str()).unwrap()
            ["id"]
            .clone();
    // Songs that will be kept can be recorded
    w.send(json!({"type": "set_record", "item_id": last, "on": true})).await;
    w.room("recorded", |r| {
        r["queue"].as_array().unwrap().iter().any(|i| i["id"] == last && i["record"] == true)
    })
    .await;
    w.send(json!({"type": "dequeue", "item_id": last})).await;
    w.room("removed", |r| r["queue"].as_array().unwrap().len() == 1).await;
    w.send(json!({"type": "play"})).await;
    let r = w.room("started", |r| r["phase"] != "idle").await;
    if r["phase"] == "ready" {
        w.send(json!({"type": "play"})).await;
        w.room("singing", |r| r["phase"] == "singing").await;
    }
    w.send(json!({"type": "finished", "result": [result(&ids[0], "a", 90.0)]})).await;
    let r = w.room("results", |r| r["phase"] == "result" || r["current"].is_null()).await;
    if !r["current"].is_null() {
        assert_eq!(r["current"]["song"]["temporary"], false);
    }
    let song = |id: String| {
        let (s, o) = (&s, &o);
        async move { s.get(&format!("/songs/{id}"), Some(o)).await.1 }
    };
    assert_eq!(song(ids[0].clone()).await["temporary"], false);
    assert_eq!(song(ids[1].clone()).await["temporary"], true);
    // The score is written only after the song is kept
    for i in 0.. {
        let sung = ids[0].clone();
        if s.app()
            .db
            .read(move |c| {
                Ok(c.query_row(
                    "SELECT COUNT(*) FROM performances WHERE song_id=?1",
                    [sung],
                    |r| r.get::<_, i64>(0),
                )?)
            })
            .await
            .unwrap()
            == 1
        {
            break;
        }
        assert!(i < 200, "the score is not recorded");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    // Kept songs are not cleared even long afterwards
    library::remove_expired(s.app(), now_ms() + 2.0 * 86_400_000.0).await.unwrap();
    assert!(
        s.get("/songs", Some(&o)).await.1["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x["id"] == ids[0].as_str())
    );
    s.stop().await;
}
