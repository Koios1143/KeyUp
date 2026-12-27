//! Songs that still need preparing: they enter the queue as soon as they are requested, and the
//! ones behind are sung first until they are ready.
mod common;
use common::*;
use kara_core::Role;
use reqwest::Method;
use serde_json::{Value, json};
use std::time::Duration;

fn body(u: &str) -> Value {
    json!({"source": {"type": "url", "url": format!("https://www.youtube.com/watch?v={u}")}, "title": u, "temporary": true, "enqueue_room": "local", "duration_ms": 200_000})
}
fn party(v: Value) -> Value {
    let mut p = json!({"autoplay": false, "can_import": "everyone", "allow_duplicates": true});
    for (k, v) in v.as_object().unwrap() {
        p[k] = v.clone();
    }
    json!({"party": p})
}
fn queue(r: &Value) -> Vec<String> {
    r["queue"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["song"]["title"].as_str().unwrap().to_string())
        .collect()
}
async fn local(s: &Server, t: &str) -> Value {
    s.get("/rooms/local", Some(t)).await.1
}
/// Each step is slow and does not finish during the test.
async fn slow(p: Value) -> Server {
    let s = start(Opts { patch: p, step: 60_000, ..Default::default() }).await;
    s.template();
    s
}
async fn state(s: &Server, t: &str, job: &Value) -> Value {
    s.get(&format!("/imports/{}", job["id"].as_str().unwrap()), Some(t)).await.1["state"].clone()
}

#[tokio::test]
async fn a_song_takes_its_place_at_once_and_later_ones_are_sung_first() {
    let s = slow(party(json!({}))).await;
    let (g, _) = s.guest("G").await;
    let mut host = s.ws(json!({"kind": "stage"})).await;
    let mut w = s.ws(json!({"room": "local", "token": g, "kind": "remote"})).await;
    let (st, j) = s.post("/imports", Some(&g), body("新歌")).await;
    assert_eq!(st, 202, "{j}");
    let q = local(&s, &g).await["queue"].clone();
    assert_eq!(
        (
            &q[0]["job_id"],
            &q[0]["song"]["title"],
            &q[0]["song"]["duration_ms"],
            &q[0]["requested_by"]["name"],
            &q[0]["song"]["readiness"]["playable"]
        ),
        (&j["id"], &json!("新歌"), &json!(200_000), &json!("G"), &json!(false))
    );
    // Explain why when none are ready.
    host.send(json!({"type": "play"})).await;
    assert_eq!(host.error().await, "song_not_ready");
    host.send(json!({"type": "play_now", "item_id": q[0]["id"]})).await;
    assert_eq!(host.error().await, "song_not_ready");
    // If one further back can be sung, sing it first and leave the unready one in place.
    w.send(Ws::enqueue("song-0")).await;
    w.room("both", |r| queue(r).len() == 2).await;
    host.send(json!({"type": "play"})).await;
    let r = host.room("the later one first", |r| !r["current"].is_null()).await;
    assert_eq!(
        (&r["current"]["song"]["id"], queue(&r)),
        (&json!("song-0"), vec!["新歌".to_string()])
    );
    s.stop().await;
}

#[tokio::test]
async fn settings_made_while_it_is_prepared_stay() {
    let s = start(Opts { patch: party(json!({})), step: 60, ..Default::default() }).await;
    s.template();
    let (g, _) = s.guest("G").await;
    let mut w = s.ws(json!({"room": "local", "token": g, "kind": "remote"})).await;
    s.post("/imports", Some(&g), body("一")).await;
    w.send(Ws::enqueue("song-1")).await;
    let r = w.room("both", |r| r["queue"].as_array().unwrap().len() == 2).await;
    let item = r["queue"][0]["id"].clone();
    assert!(r["queue"][0]["job_id"].is_string());
    w.send(json!({"type": "update_item", "item_id": item, "key": -2, "rate": null, "scoring": null, "singers": null})).await;
    let r = w.room("can be sung", ready(2)).await;
    assert_eq!(
        (
            &r["queue"][0]["id"],
            &r["queue"][0]["key"],
            &r["queue"][0]["song"]["title"],
            &r["queue"][0]["song"]["readiness"]["playable"]
        ),
        (&item, &json!(-2), &json!("一"), &json!(true))
    );
    s.stop().await;
}

#[tokio::test]
async fn a_removed_song_can_come_back_for_a_while() {
    let s = slow(party(json!({}))).await;
    let (g, _) = s.guest("G").await;
    let mut w = s.ws(json!({"room": "local", "token": g, "kind": "remote"})).await;
    let j = s.post("/imports", Some(&g), body("一")).await.1;
    let item = w.room("queued", |r| queue(r).len() == 1).await["queue"][0]["id"].clone();
    w.send(json!({"type": "dequeue", "item_id": item})).await;
    w.room("removed", |r| queue(r).is_empty()).await;
    let app = s.app().clone();
    kara_server::events::tidy_preparing(&app, kara_server::util::now_ms() + 6000.0).await;
    assert_ne!(state(&s, &g, &j).await, "cancelled");
    w.send(json!({"type": "undo_queue"})).await;
    w.room("back", |r| queue(r).len() == 1 && r["queue"][0]["job_id"] == j["id"]).await;
    // No longer wanted: stop preparing after a while.
    w.send(json!({"type": "dequeue", "item_id": item})).await;
    w.room("removed again", |r| queue(r).is_empty()).await;
    kara_server::events::tidy_preparing(&app, kara_server::util::now_ms() + 61_000.0).await;
    assert_eq!(state(&s, &g, &j).await, "cancelled");
    assert!(app.waiting().is_empty());
    // Cancelling the job directly removes the place too.
    let j = s.post("/imports", Some(&g), body("二")).await.1;
    w.room("queued", |r| queue(r).len() == 1).await;
    s.call(
        Method::DELETE,
        &format!("/imports/{}", j["id"].as_str().unwrap()),
        Some(&g),
        Value::Null,
    )
    .await;
    w.room("gone with the job", |r| queue(r).is_empty()).await;
    drop(app);
    s.stop().await;
}

#[tokio::test]
async fn places_come_back_after_a_restart() {
    let s = slow(party(json!({}))).await;
    let (g, _) = s.guest("G").await;
    let mut w = s.ws(json!({"room": "local", "token": g, "kind": "remote"})).await;
    s.post("/imports", Some(&g), body("一")).await;
    w.send(Ws::enqueue("song-1")).await;
    w.room("both", |r| r["queue"].as_array().unwrap().len() == 2).await;
    for _ in 0..100 {
        if s.app().waiting().len() == 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    drop(w);
    // Demo jobs are not kept, so the place has no registered job to wait for.
    let s = start(Opts { dir: Some(s.pause().await), ..Default::default() }).await;
    let q = local(&s, &g).await["queue"].clone();
    assert_eq!(q[0]["song"]["title"], "一", "{q}");
    assert!(q[0]["job_id"].is_string());
    s.stop().await;
}

#[tokio::test]
async fn the_queue_has_a_length_limit() {
    let s = slow(party(json!({"max_queue": 3, "max_per_person": null}))).await;
    let ((o, _), (g, _)) = (s.owner().await, s.guest("G").await);
    let mut w = s.ws_as(json!({"room": "local", "token": g, "kind": "remote"}), None, &[LAN]).await;
    assert_eq!(w.room["party"]["max_queue"], 3);
    let ask = async |u: &str, t: &str| {
        send(s.req(Method::POST, "/imports").bearer_auth(t).header(LAN.0, LAN.1).json(&body(u)))
            .await
    };
    assert_eq!(ask("一", &g).await.0, 202);
    w.send(Ws::enqueue("song-0")).await;
    w.send(Ws::enqueue("song-1")).await;
    w.room("full", |r| queue(r).len() == 3).await;
    w.send(Ws::enqueue("song-2")).await;
    assert_eq!(w.error().await, "queue_full");
    let (st, v) = ask("二", &g).await;
    assert_eq!((st.as_u16(), &v["code"]), (409, &json!("queue_full")), "{v}");
    // The owner is not limited.
    let mut me = s.ws(json!({"room": "local", "token": o, "kind": "remote"})).await;
    me.send(Ws::enqueue("song-2")).await;
    me.room("the owner may", |r| queue(r).len() == 4).await;
    for bad in [0, 201] {
        assert_eq!(
            s.call(Method::PATCH, "/settings", Some(&o), json!({"party": {"max_queue": bad}}))
                .await
                .0,
            400
        );
    }
    // null means unlimited, and changing other settings later does not revert it to the default.
    let (st, v) = s
        .call(
            Method::PATCH,
            "/settings",
            Some(&o),
            json!({"party": {"max_queue": null, "max_list_songs": null}}),
        )
        .await;
    assert_eq!(
        (st.as_u16(), &v["party"]["max_queue"], &v["party"]["max_list_songs"]),
        (200, &Value::Null, &Value::Null),
        "{v}"
    );
    let v =
        s.call(Method::PATCH, "/settings", Some(&o), json!({"party": {"autoplay": false}})).await.1;
    assert_eq!(
        (&v["party"]["max_queue"], &v["party"]["max_list_songs"]),
        (&Value::Null, &Value::Null)
    );
    w.send(Ws::enqueue("song-2")).await;
    w.room("no limit", |r| queue(r).len() == 5).await;
    s.stop().await;
}

#[tokio::test]
async fn only_a_few_songs_of_a_list_are_added_at_once() {
    let s = slow(party(json!({"max_list_songs": 2, "max_per_person": null}))).await;
    let ((o, _), (t, _)) = (s.owner().await, s.account("A", Role::Member).await);
    let mut w = s.ws(json!({"room": "local", "token": t, "kind": "remote"})).await;
    assert_eq!(w.room["party"]["max_list_songs"], 2);
    let items = |n: usize, room: Value| json!({"items": (0..n).map(|i| { let mut b = body(&format!("單{i}")); b["enqueue_room"] = room.clone(); b }).collect::<Vec<_>>()});
    let (st, v) = s.post("/imports/batch", Some(&t), items(3, json!("local"))).await;
    assert_eq!((st.as_u16(), &v["code"]), (400, &json!("invalid_input")), "{v}");
    assert_eq!(queue(&local(&s, &t).await).len(), 0);
    // Ones only added to the library do not count; the owner is not limited.
    assert!(s.post("/imports/batch", Some(&t), items(3, Value::Null)).await.0.is_success());
    assert!(s.post("/imports/batch", Some(&t), items(2, json!("local"))).await.0.is_success());
    w.room("two of them", |r| queue(r).len() == 2).await;
    assert!(s.post("/imports/batch", Some(&o), items(3, json!("local"))).await.0.is_success());
    w.room("all of the owner's", |r| queue(r).len() == 5).await;
    // The same for library playlists.
    let l = s.post("/playlists", Some(&t), json!({"name": "單"})).await.1["id"]
        .as_str()
        .unwrap()
        .to_string();
    for i in 0..3 {
        s.post(&format!("/playlists/{l}/items"), Some(&t), json!({"song_id": format!("song-{i}")}))
            .await;
    }
    w.send(json!({"type": "enqueue_playlist", "playlist_id": l, "shuffle": false})).await;
    let r = w.room("two from the playlist", |r| queue(r).len() > 5).await;
    assert_eq!(queue(&r).len(), 7);
    s.stop().await;
}

#[tokio::test]
async fn the_host_decides_whether_models_are_used() {
    let s = slow(json!({"import": {"mode": "simple"}, "party": {"autoplay": false}})).await;
    let (t, _) = s.account("A", Role::Member).await;
    let mut b = body("一");
    b["mode"] = json!("full");
    b["enqueue_room"] = Value::Null;
    assert_eq!(s.post("/imports", Some(&t), b).await.1["mode"], "simple");
    s.stop().await;
}

#[tokio::test]
async fn guests_correct_the_lyrics_of_their_own_requests() {
    let s = start(Opts { patch: party(json!({})), ..Default::default() }).await;
    s.template();
    let ((g, _), (h, _)) = (s.guest("G").await, s.guest("H").await);
    let mut w = s.ws(json!({"room": "local", "token": g, "kind": "remote"})).await;
    s.post("/imports", Some(&g), body("我的歌")).await;
    let id =
        w.room("queued", ready(1)).await["queue"][0]["song"]["id"].as_str().unwrap().to_string();
    let at = |x: &str| format!("/songs/{id}/{x}");
    let v = s.get(&at("review"), Some(&g)).await;
    assert_eq!(v.0, 200, "{}", v.1);
    assert_eq!(
        (
            s.get(&at("review"), Some(&h)).await.0.as_u16(),
            s.get("/songs/song-0/review", Some(&g)).await.0.as_u16()
        ),
        (403, 403)
    );
    assert_eq!(s.post(&at("fix"), Some(&h), json!({"hide_lyrics": true})).await.0, 403);
    // Hide the lyrics, then show them again.
    let (st, v) = s.post(&at("fix"), Some(&g), json!({"hide_lyrics": true})).await;
    assert_eq!(
        (st.as_u16(), &v["song"]["hide_lyrics"], &v["job"]),
        (200, &json!(true), &Value::Null),
        "{v}"
    );
    w.room("the queue knows", |r| r["queue"][0]["song"]["hide_lyrics"] == true).await;
    // Changing to different lyrics shows them again.
    let (st, v) = s
        .post(
            &at("fix"),
            Some(&g),
            json!({"candidate": {"origin": "netease", "external_id": "demo-1"}, "now": true}),
        )
        .await;
    assert!(st.is_success() && v["job"].is_object() && v["song"]["hide_lyrics"] == false, "{v}");
    s.stop().await;
}

/// The requester can decide at any time whether to keep the song in the library after singing;
/// someone who cannot import into the library cannot keep it.
#[tokio::test]
async fn a_request_can_be_kept_after_singing() {
    let s = start(Opts {
        patch: json!({"party": {"autoplay": false}}),
        step: 60,
        ..Default::default()
    })
    .await;
    s.template();
    let ((t, _), (g, _)) = (s.account("A", Role::Member).await, s.guest("G").await);
    let mut w = s.ws(json!({"kind": "stage", "token": t})).await;
    let mut guest =
        s.ws_as(json!({"room": "local", "token": g, "kind": "remote"}), None, &[LAN]).await;
    s.post("/imports", Some(&t), body("留")).await;
    let r = w.room("queued", |r| queue(r).len() == 1).await;
    let (item, url) = (r["queue"][0]["id"].clone(), r["queue"][0]["song"]["source"]["url"].clone());
    assert_eq!(
        (&r["queue"][0]["keep"], url),
        (&json!(false), json!("https://www.youtube.com/watch?v=留"))
    );
    let set = |item: &Value, on: bool| json!({"type": "update_item", "item_id": item, "key": null, "rate": null, "scoring": null, "singers": null, "keep": on});
    w.send(set(&item, true)).await;
    w.room("kept", |r| r["queue"][0]["keep"] == true).await;
    let r = w.room("still kept when it can be sung", ready(1)).await;
    assert_eq!(r["queue"][0]["keep"], true);
    let song = r["queue"][0]["song"]["id"].as_str().unwrap().to_string();
    let mut b = body("不留");
    b.as_object_mut().unwrap().remove("title");
    (b["keep"], b["shown_title"]) = (json!(true), json!("影片的標題"));
    s.post("/imports", Some(&g), b).await;
    let r = guest.room("the guest's", |r| queue(r).len() == 2).await;
    assert_eq!(
        (&r["queue"][1]["keep"], &r["queue"][1]["song"]["title"]),
        (&json!(false), &json!("影片的標題"))
    );
    guest.send(set(&r["queue"][1]["id"], true)).await;
    assert_eq!(guest.error().await, "forbidden");
    w.send(json!({"type": "play"})).await;
    let r = w.room("started", |r| r["phase"] != "idle").await;
    if r["phase"] == "ready" {
        w.send(json!({"type": "play"})).await;
        w.room("singing", |r| r["phase"] == "singing").await;
    }
    w.send(json!({"type": "finished", "result": [result(&song, "a", 90.0)]})).await;
    w.room("results", |r| r["phase"] != "singing").await;
    assert_eq!(s.get(&format!("/songs/{song}"), Some(&t)).await.1["temporary"], false);
    // Sung while still processing, so it must still be kept when processing finishes.
    tokio::time::sleep(Duration::from_millis(1200)).await;
    assert_eq!(s.get(&format!("/songs/{song}"), Some(&t)).await.1["temporary"], false);
    s.stop().await;
}

/// Before the video information has been read, the job's name is just the link; the queue must keep
/// showing the title seen at request time.
#[tokio::test]
async fn the_title_seen_when_asking_stays_until_the_video_is_read() {
    let s = slow(party(json!({}))).await;
    let (g, _) = s.guest("G").await;
    let mut b = body("連結");
    b.as_object_mut().unwrap().remove("title");
    b["shown_title"] = json!("影片的標題");
    let (_, j) = s.post("/imports", Some(&g), b).await;
    for _ in 0..100 {
        if state(&s, &g, &j).await == "running" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(state(&s, &g, &j).await, "running");
    for _ in 0..10 {
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(queue(&local(&s, &g).await), ["影片的標題"]);
    }
    s.stop().await;
}
