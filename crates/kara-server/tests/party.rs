//! Requesting a song the room does not have yet: from submission to appearing in the queue, nobody
//! is needed along the way.
mod common;
use common::*;
use kara_core::Role;
use reqwest::Method;
use serde_json::{Value, json};
use std::time::Duration;

fn quiet() -> Value {
    json!({"party": {"autoplay": false, "can_import": "everyone"}})
}
fn url(u: &str) -> Value {
    json!({"source": {"type": "url", "url": format!("https://www.youtube.com/watch?v={u}")}, "enqueue_room": "local"})
}
fn path(j: &Value) -> String {
    format!("/imports/{}", j["id"].as_str().unwrap())
}

#[tokio::test]
async fn the_song_joins_the_queue_when_it_can_be_sung() {
    let s = start(Opts { patch: quiet(), ..Default::default() }).await;
    s.template();
    let (g, _) = s.guest("G").await;
    let mut w = s.ws(json!({"room": "local", "token": g, "kind": "remote"})).await;
    let (st, j) = s.post("/imports", Some(&g), url("party")).await;
    assert_eq!((st.as_u16(), &j["for_room"]), (202, &json!(true)));
    let r = w.room("queued", ready(1)).await;
    let now = s.get(&path(&j), Some(&g)).await.1;
    let over = |x: &str| {
        now["stages"]
            .as_array()
            .unwrap()
            .iter()
            .find(|y| y["stage"] == x)
            .is_some_and(|y| y["state"] == "done")
    };
    // A song only downloaded has no backing track yet and cannot be queued.
    assert!(over("separate"), "{now}");
    assert_eq!(r["queue"].as_array().unwrap().len(), 1);
    s.stop().await;
}

#[tokio::test]
async fn whoever_asked_for_the_song_is_asked_which_one_it_is() {
    let s = start(Opts { patch: quiet(), ..Default::default() }).await;
    s.template();
    let ((g, _), (h, _)) = (s.guest("G").await, s.guest("H").await);
    let mut mine = s.ws(json!({"room": "local", "token": g, "kind": "remote"})).await;
    let j = s.post("/imports", Some(&g), url("which")).await.1;
    // Ask while it is still downloading.
    let q = mine
        .until("the question", |m| m["type"] == "job" && m["job"]["asks_name"].is_object())
        .await;
    assert!(
        q["job"]["asks_name"]["guesses"].as_array().unwrap().len() >= 2
            && q["job"]["song_id"].is_null(),
        "{q}"
    );
    // Other guests cannot see it or answer for them.
    let answer = json!({"title": "真正的歌名", "artist": "歌手"});
    assert_eq!(s.get(&path(&j), Some(&h)).await.1["asks_name"], Value::Null);
    assert_eq!(s.post(&format!("{}/info", path(&j)), Some(&h), answer.clone()).await.0, 403);
    let (st, v) = s.post(&format!("{}/info", path(&j)), Some(&g), answer).await;
    assert_eq!(
        (st.as_u16(), &v["title"], &v["artist"], &v["asks_name"]),
        (202, &json!("真正的歌名"), &json!("歌手"), &Value::Null),
        "{v}"
    );
    let r = mine.room("queued under that name", ready(1)).await;
    assert_eq!(r["queue"][0]["song"]["title"], "真正的歌名");
    s.stop().await;
}

#[tokio::test]
async fn only_the_server_says_that_a_song_is_for_the_room() {
    let s = start(Opts { patch: quiet(), ..Default::default() }).await;
    s.template();
    let t = s.account("A", Role::Member).await.0;
    let j = s.post("/imports", Some(&t), json!({"source": {"type": "url", "url": "https://www.youtube.com/watch?v=x"}, "for_room": true})).await.1;
    assert_eq!(j["for_room"], false);
    for _ in 0..400 {
        let v = s.get(&path(&j), Some(&t)).await.1;
        assert_eq!(v["asks_name"], Value::Null);
        if v["state"] == "done" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(
        s.call(Method::GET, "/rooms/local", Some(&t), Value::Null).await.1["queue"],
        json!([])
    );
    s.stop().await;
}
