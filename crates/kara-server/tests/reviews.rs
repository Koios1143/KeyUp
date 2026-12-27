//! The review before a new song joins the library: "Confirming imports" in docs/CONTRACTS.md.
mod common;
use common::*;
use kara_core::Role;
use reqwest::Method;
use serde_json::{Value, json};
use std::time::Duration;

fn url(u: &str) -> Value {
    json!({"source": {"type": "url", "url": format!("https://www.youtube.com/watch?v={u}")}, "title": u})
}
fn path(j: &Value) -> String {
    format!("/imports/{}", j["id"].as_str().unwrap())
}
async fn poll(what: &str, s: &Server, p: &str, t: &str, f: impl Fn(&Value) -> bool) -> Value {
    let mut v = Value::Null;
    for _ in 0..400 {
        v = s.get(p, Some(t)).await.1;
        if f(&v) {
            return v;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("timeout: {what}: {v}");
}
async fn import(s: &Server, t: &str, body: Value) -> Value {
    let (st, j) = s.post("/imports", Some(t), body).await;
    assert_eq!(st, 202, "{j}");
    poll("import", s, &path(&j), t, |v| v["state"] == "done").await
}
async fn listed(s: &Server, t: &str, q: &str) -> Vec<String> {
    s.get(&format!("/songs?limit=200{q}"), Some(t)).await.1["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x["id"].as_str().unwrap().to_string())
        .collect()
}
async fn everyone_may_import(s: &Server) -> (String, String) {
    let (o, id) = s.owner().await;
    assert_eq!(
        s.call(Method::PATCH, "/settings", Some(&o), json!({"party": {"can_import": "everyone"}}))
            .await
            .0,
        200
    );
    (o, id)
}

#[tokio::test]
async fn new_songs_stay_out_of_the_library_until_somebody_has_checked_them() {
    let s = start(Opts::default()).await;
    s.template();
    let (o, _) = s.owner().await;
    let before = listed(&s, &o, "").await;
    let j = import(&s, &o, url("confirm")).await;
    let id = j["song_id"].as_str().unwrap().to_string();
    assert_eq!(
        (&j["review"]["title"], &j["review"]["heard"], &j["review"]["lyrics"]["origin"]),
        (&json!("confirm"), &json!(true), &json!("lrclib"))
    );
    poll("song", &s, &format!("/songs/{id}"), &o, |v| v["confirmed"] == false).await;
    assert_eq!(listed(&s, &o, "").await, before);
    assert!(listed(&s, &o, "&q=confirm").await.is_empty());
    // The title can be changed during review; doing the same thing twice is fine
    for _ in 0..2 {
        let (st, v) = s
            .post(
                &format!("{}/confirm", path(&j)),
                Some(&o),
                json!({"title": " 新的歌名 ", "artist": "歌手"}),
            )
            .await;
        assert_eq!(
            (st.as_u16(), &v["review"], &v["title"]),
            (202, &Value::Null, &json!("新的歌名")),
            "{v}"
        );
    }
    poll("in the library", &s, "/songs?limit=200", &o, |v| v["total"] == before.len() + 1).await;
    assert_eq!(listed(&s, &o, "&q=新的歌名").await, [id]);
    // No fields and no content
    let k = import(&s, &o, url("confirm-2")).await;
    assert_eq!(s.post(&format!("{}/confirm", path(&k)), Some(&o), json!({})).await.0, 202);
    // Incomplete or contradictory answers
    let k = import(&s, &o, url("confirm-3")).await;
    for bad in [
        json!({"title": " "}),
        json!({"lyrics": "a", "candidate": {"origin": "lrclib", "external_id": "x"}}),
        json!({"title": 5}),
    ] {
        assert_eq!(s.post(&format!("{}/confirm", path(&k)), Some(&o), bad).await.0, 400);
    }
    assert_eq!(s.post("/imports/nope/confirm", Some(&o), json!({})).await.0, 404);
    assert!(s.get(&path(&k), Some(&o)).await.1["review"].is_object());
    s.stop().await;
}

#[tokio::test]
async fn songs_added_from_a_room_are_sung_without_a_question() {
    let s = start(Opts::default()).await;
    s.template();
    let (o, _) = s.owner().await;
    let mut w = s.ws(json!({"room": "local", "token": o, "kind": "remote"})).await;
    let mut body = url("confirm");
    body["enqueue_room"] = json!("local");
    let j = import(&s, &o, body).await;
    let id = j["song_id"].as_str().unwrap().to_string();
    let r = w
        .room("the song is queued", |r| {
            r["queue"]
                .as_array()
                .unwrap()
                .iter()
                .chain([&r["current"]])
                .any(|i| i["song"]["id"] == id.as_str())
        })
        .await;
    assert!(!r.to_string().contains("doubts"));
    // Awaiting review, but someone wants to sing it, so it cannot be deleted
    assert!(s.get(&path(&j), Some(&o)).await.1["review"].is_object());
    let (st, v) = s.call(Method::DELETE, &path(&j), Some(&o), Value::Null).await;
    assert_eq!((st.as_u16(), &v["code"]), (409, &json!("conflict")));
    assert_eq!(s.get(&format!("/songs/{id}"), Some(&o)).await.0, 200);
    // The one in the queue is updated after review too
    s.post(&format!("{}/confirm", path(&j)), Some(&o), json!({"title": "改好了"})).await;
    w.room("renamed", |r| {
        r["queue"]
            .as_array()
            .unwrap()
            .iter()
            .chain([&r["current"]])
            .any(|i| i["song"]["title"] == "改好了")
    })
    .await;
    // One-off requests are never asked about
    let mut once = url("confirm-once");
    once["temporary"] = json!(true);
    let j = import(&s, &o, once).await;
    assert_eq!(j["review"], Value::Null);
    assert_eq!(s.post(&format!("{}/confirm", path(&j)), Some(&o), json!({})).await.0, 409);
    s.stop().await;
}

#[tokio::test]
async fn only_the_importer_and_the_owner_check_a_song() {
    let s = start(Opts::default()).await;
    s.template();
    let (o, _) = everyone_may_import(&s).await;
    let (m, _) = s.account("M", Role::Member).await;
    let ((g, _), (h, _)) = (s.guest("G").await, s.guest("H").await);
    let mut other = s.ws(json!({"room": "local", "token": h, "kind": "remote"})).await;
    let mut mine = s.ws(json!({"room": "local", "token": g, "kind": "remote"})).await;
    let j = import(&s, &g, url("confirm")).await;
    assert!(j["review"].is_object());
    // Another guest can see the job but not the content under review
    let seen = |v: Value| {
        v.as_array().unwrap().iter().find(|x| x["id"] == j["id"]).unwrap()["review"].clone()
    };
    assert_eq!(
        (
            seen(s.get("/imports", Some(&h)).await.1),
            s.get(&path(&j), Some(&h)).await.1["review"].clone()
        ),
        (Value::Null, Value::Null)
    );
    assert!(
        seen(s.get("/imports", Some(&m)).await.1).is_object()
            && seen(s.get("/imports", Some(&g)).await.1).is_object()
    );
    mine.until("own review", |x| x["type"] == "job" && x["job"]["review"].is_object()).await;
    loop {
        let x = other.next().await;
        if x["type"] == "job" {
            assert_eq!(x["job"]["review"], Value::Null);
            if x["job"]["state"] == "done" {
                break;
            }
        }
    }
    // Others cannot answer, search or delete on their behalf
    for t in [&h, &m] {
        assert_eq!(s.post(&format!("{}/confirm", path(&j)), Some(t), json!({})).await.0, 403);
        assert_eq!(
            s.post(&format!("{}/search", path(&j)), Some(t), json!({"query": "x"})).await.0,
            403
        );
        assert_eq!(s.call(Method::DELETE, &path(&j), Some(t), Value::Null).await.0, 403);
    }
    let k = import(&s, &g, url("confirm-2")).await;
    let q = import(&s, &m, url("confirm-3")).await;
    // Several songs at once: report each separately
    let (st, v) =
        s.post("/imports/confirm", Some(&g), json!({"ids": [j["id"], q["id"], "nope"]})).await;
    assert_eq!(st, 200);
    assert_eq!(
        (
            &v[0]["error"],
            &v[0]["job"]["review"],
            &v[1]["error"]["code"],
            &v[1]["job"],
            &v[2]["error"]["code"]
        ),
        (&Value::Null, &Value::Null, &json!("forbidden"), &Value::Null, &json!("not_found"))
    );
    assert_eq!(
        s.post(&format!("{}/confirm", path(&k)), Some(&o), json!({})).await.0,
        202,
        "the owner may"
    );
    assert_eq!(s.post("/imports/confirm", Some(&g), json!({"ids": []})).await.0, 400);
    assert_eq!(s.post("/imports/confirm", None, json!({"ids": ["x"]})).await.0, 401);
    s.stop().await;
}

#[tokio::test]
async fn lyrics_can_be_searched_for_by_hand() {
    let s = start(Opts::default()).await;
    s.template();
    let (o, _) = s.owner().await;
    let j = import(&s, &o, url("confirm")).await;
    let p = format!("{}/search", path(&j));
    let (st, v) = s.post(&p, Some(&o), json!({"query": "我的 關鍵字"})).await;
    assert_eq!(
        (st.as_u16(), v["candidates"].as_array().unwrap().len(), &v["failed"][0]["code"]),
        (200, 3, &json!("rate_limited")),
        "{v}"
    );
    let r = s.get(&path(&j), Some(&o)).await.1["review"].clone();
    assert_eq!(
        (&r["query"], &r["title"]),
        (&json!("我的 關鍵字"), &json!("confirm")),
        "a keyword is not a name"
    );
    // Ask to wait when it is too frequent
    let mut last = 200;
    for _ in 0..40 {
        last = s.post(&p, Some(&o), json!({})).await.0.as_u16();
        if last != 200 {
            break;
        }
    }
    assert_eq!(last, 429);
    s.stop().await;
}

#[tokio::test]
async fn songs_in_the_library_can_be_corrected() {
    let s = start(Opts::default()).await;
    s.template();
    let (o, _) = s.owner().await;
    let (m, _) = s.account("M", Role::Member).await;
    let (g, _) = s.guest("G").await;
    let j = import(&s, &o, url("a-song")).await;
    let song = format!("/songs/{}", j["song_id"].as_str().unwrap());
    poll("song", &s, &song, &o, |v| v["readiness"]["lyrics"] == true).await;
    // Guests can only report
    let p = |x: &str| format!("{song}{x}");
    assert_eq!(s.get(&p("/review"), Some(&g)).await.0, 403);
    for x in ["/fix", "/fix/undo", "/lyrics/search"] {
        assert_eq!(s.post(&p(x), Some(&g), json!({})).await.0, 403, "{x}");
        assert_eq!(s.post(&p(x), None, json!({})).await.0, 401, "{x}");
    }
    assert_eq!(s.post(&p("/report"), None, json!({})).await.0, 401);
    for t in [&g, &m, &o] {
        assert_eq!(s.post(&p("/report"), Some(t), json!({})).await.0, 204);
    }
    poll("reported", &s, &song, &o, |v| v["quality"]["needs_review"] == true).await;

    let (st, v) = s.get(&p("/review"), Some(&m)).await;
    assert_eq!(
        (st.as_u16(), &v["review"]["title"], &v["edited"], &v["can_undo"], &v["job_id"]),
        (200, &json!("a-song"), &json!(false), &json!(false), &Value::Null),
        "{v}"
    );
    assert!(v["review"]["lyrics"]["preview"].as_str().is_some_and(|p| !p.is_empty()));
    let (st, v) = s.post(&p("/lyrics/search"), Some(&m), json!({"query": "關鍵字"})).await;
    assert_eq!((st.as_u16(), v["candidates"].as_array().unwrap().len()), (200, 3), "{v}");
    // Only the name changed: done at once, with no job
    let (st, v) = s.post(&p("/fix"), Some(&m), json!({"title": " 正確的歌名 "})).await;
    assert_eq!(
        (st.as_u16(), &v["song"]["title"], &v["job"], &v["song"]["quality"]["needs_review"]),
        (200, &json!("正確的歌名"), &Value::Null, &json!(false)),
        "{v}"
    );
    assert_eq!(listed(&s, &o, "&q=正確的歌名").await.len(), 1);
    let (st, v) = s.post(&p("/fix"), Some(&m), json!({"lyrics": "第一行\n第二行"})).await;
    assert_eq!((st.as_u16(), &v["job"]["song_id"]), (202, &j["song_id"]), "{v}");
    let job = path(&v["job"]);
    poll("fixed", &s, &job, &m, |v| v["state"] == "done").await;
    // The body can be omitted
    let r = send(s.req(Method::POST, &p("/fix/undo")).bearer_auth(&m)).await;
    assert_eq!((r.0.as_u16(), &r.1["job"]), (200, &Value::Null), "{}", r.1);
    assert_eq!(s.post(&p("/fix/undo"), Some(&m), json!({"discard_edits": true})).await.0, 409);
    for bad in [
        json!({"title": ""}),
        json!({"lyrics": "a", "candidate": {"origin": "lrclib", "external_id": "x"}}),
    ] {
        assert_eq!(s.post(&p("/fix"), Some(&m), bad).await.0, 400);
    }
    assert_eq!(s.post("/songs/nope/fix", Some(&m), json!({})).await.0, 404);
    s.stop().await;
}

#[tokio::test]
async fn unwanted_songs_are_removed_with_their_import() {
    let s = start(Opts::default()).await;
    s.template();
    let (o, _) = s.owner().await;
    let l = s.post("/playlists", Some(&o), json!({"name": "清單"})).await.1;
    let mut body = url("confirm");
    body["playlist_id"] = l["id"].clone();
    let j = import(&s, &o, body).await;
    let song = format!("/songs/{}", j["song_id"].as_str().unwrap());
    poll("song", &s, &song, &o, |v| v["id"].is_string()).await;
    assert_eq!(s.call(Method::DELETE, &path(&j), Some(&o), Value::Null).await.0, 204);
    assert_eq!(
        (s.get(&song, Some(&o)).await.0.as_u16(), s.get(&path(&j), Some(&o)).await.0.as_u16()),
        (404, 404)
    );
    assert_eq!(
        s.get(&format!("/playlists/{}", l["id"].as_str().unwrap()), Some(&o)).await.1["items"],
        json!([])
    );
    // A reviewed song does not disappear with the job
    let j = import(&s, &o, url("confirm")).await;
    s.post(&format!("{}/confirm", path(&j)), Some(&o), json!({})).await;
    let song = format!("/songs/{}", j["song_id"].as_str().unwrap());
    poll("confirmed", &s, &song, &o, |v| v["confirmed"] == true).await;
    assert_eq!(s.call(Method::DELETE, &path(&j), Some(&o), Value::Null).await.0, 204);
    assert_eq!(s.get(&song, Some(&o)).await.0, 200);
    s.stop().await;
}
