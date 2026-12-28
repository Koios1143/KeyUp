//! Switching the queue order and the per-person limit.
mod common;
use common::*;
use kara_core::*;
use reqwest::Method;
use serde_json::{Value, json};

/// In order, "whose song number", for example A1.
fn order(r: &Value) -> Vec<String> {
    r["queue"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| {
            format!(
                "{}{}",
                i["requested_by"]["name"].as_str().unwrap_or("-"),
                i["song"]["id"].as_str().unwrap().trim_start_matches("song-")
            )
        })
        .collect()
}
async fn rule(s: &Server, owner: &str, v: Value) {
    let r = s.call(Method::PATCH, "/settings", Some(owner), json!({"party": v})).await;
    assert_eq!(r.0, 200, "{}", r.1);
}
async fn add(w: &mut Ws, song: u8, next: bool) {
    let n = w.room["queue"].as_array().map_or(0, Vec::len);
    w.send(json!({"type": "enqueue", "song_id": format!("song-{song}"), "key": null, "next": next, "singers": []})).await;
    w.room = w.room("added", |r| r["queue"].as_array().unwrap().len() > n).await;
}

#[tokio::test]
async fn switching_the_rule_rearranges_the_waiting_songs() {
    let s = start(Opts {
        patch: json!({"party": {"autoplay": false, "fair_queue": false}}),
        ..Default::default()
    })
    .await;
    let (o, _) = s.owner().await;
    let mut host = s.ws(json!({"kind": "stage", "token": o})).await;
    let mut people = vec![];
    for n in ["A", "B", "C"] {
        let t = s.account(n, Role::Member).await.0;
        people.push(s.ws(json!({"kind": "remote", "token": t})).await);
    }
    // A is singing, so A's next song counts as the second round
    add(&mut people[0], 0, false).await;
    people[0].send(json!({"type": "play"})).await;
    host.room("singing", |r| r["phase"] == "singing").await;
    people[0].room = json!({});
    for p in &mut people {
        p.room = p.room("current", |r| r["phase"] == "singing" && r["queue"] == json!([])).await;
    }
    for (n, (who, song)) in [(0, 1), (0, 2), (1, 0), (1, 1), (1, 2), (2, 0)].into_iter().enumerate()
    {
        people[who].send(Ws::enqueue(&format!("song-{song}"))).await;
        host.room("queued", |r| r["queue"].as_array().unwrap().len() == n + 1).await;
    }
    let asked = ["A1", "A2", "B0", "B1", "B2", "C0"];
    rule(&s, &o, json!({"fair_queue": true})).await;
    // Only one change is sent, and no song is lost
    let r = host.room("new rule", |r| r["party"]["fair_queue"] == true).await;
    assert_eq!(order(&r), ["B0", "C0", "A1", "B1", "A2", "B2"]);
    assert_eq!((&r["current"]["song"]["id"], &r["can_undo"]), (&json!("song-0"), &json!(true)));
    // Songs added later follow the same order
    people[2].send(Ws::enqueue("song-1")).await;
    let r = host.room("one more", |r| r["queue"].as_array().unwrap().len() == 7).await;
    assert_eq!(order(&r), ["B0", "C0", "A1", "B1", "C1", "A2", "B2"]);
    rule(&s, &o, json!({"fair_queue": false})).await;
    let r = host.room("old rule", |r| r["party"]["fair_queue"] == false).await;
    assert_eq!(order(&r)[..6], asked);
    host.send(json!({"type": "undo_queue"})).await;
    let r = host.room("undone", |r| order(r)[0] == "B0").await;
    assert_eq!(order(&r), ["B0", "C0", "A1", "B1", "C1", "A2", "B2"]);
    // Other settings do not reorder
    host.send(json!({"type": "shuffle_queue"})).await;
    rule(&s, &o, json!({"show_result_ms": 9000})).await;
    let before = host.room("unrelated change", |r| r["party"]["show_result_ms"] == 9000).await;
    // Neither does a restart
    let s = start(Opts { dir: Some(s.pause().await), ..Default::default() }).await;
    assert_eq!(order(&s.get("/rooms/local", None).await.1), order(&before));
    s.stop().await;
}
#[tokio::test]
async fn songs_placed_by_hand_keep_their_place() {
    let s = start(Opts {
        patch: json!({"party": {"autoplay": false, "fair_queue": false}}),
        ..Default::default()
    })
    .await;
    let (o, _) = s.owner().await;
    let mut host = s.ws(json!({"kind": "stage", "token": o})).await;
    let mut people = vec![];
    for n in ["A", "B"] {
        let t = s.account(n, Role::Member).await.0;
        people.push(s.ws(json!({"kind": "remote", "token": t})).await);
    }
    let mut last = Value::Null;
    for (n, (who, song, next)) in
        [(0, 0, false), (0, 1, false), (0, 2, false), (1, 0, false), (1, 1, false), (0, 0, true)]
            .into_iter()
            .enumerate()
    {
        people[who].send(json!({"type": "enqueue", "song_id": format!("song-{song}"), "key": null, "next": next, "singers": []})).await;
        last = host.room("queued", |r| r["queue"].as_array().unwrap().len() == n + 1).await;
    }
    assert_eq!(order(&last), ["A0", "A0", "A1", "A2", "B0", "B1"]);
    // A0 was moved up with play next; drag B1 to third
    host.send(json!({"type": "move_item", "item_id": last["queue"][5]["id"], "index": 2})).await;
    host.room("moved", |r| order(r)[2] == "B1").await;
    let s = start(Opts { dir: Some(s.pause().await), ..Default::default() }).await;
    let mut host = s.ws(json!({"kind": "stage", "token": o})).await;
    rule(&s, &o, json!({"fair_queue": true})).await;
    let r = host.room("new rule", |r| r["party"]["fair_queue"] == true).await;
    // The first and third songs stay. Play next counts as one of A's songs, so B is up first, then
    // the two alternate.
    assert_eq!(order(&r), ["A0", "B0", "B1", "A0", "A1", "A2"]);
    assert_eq!(r["queue"][0]["id"], last["queue"][0]["id"]);
    s.stop().await;
}

#[tokio::test]
async fn an_account_can_have_its_own_limit() {
    let s = start(Opts {
        patch: json!({"party": {"autoplay": false, "max_per_person": 2}}),
        ..Default::default()
    })
    .await;
    s.template();
    let (o, oid) = s.owner().await;
    let (a, aid) = s.account("A", Role::Member).await;
    let (g, gid) = s.guest("G").await;
    let mut host = s.ws(json!({"kind": "stage", "token": o})).await;
    let mut w = s.ws_as(json!({"kind": "remote", "token": a}), None, &[LAN]).await;
    let mut x = s.ws_as(json!({"kind": "remote", "token": g}), None, &[LAN]).await;
    let refused = async |w: &mut Ws| {
        w.send(Ws::enqueue("song-0")).await;
        w.until("refused", |m| m["type"] == "error").await["error"].clone()
    };
    let set = async |v: Value| {
        let r = s.call(Method::PATCH, &format!("/profiles/{aid}"), Some(&o), v).await;
        assert_eq!(r.0, 200, "{}", r.1);
        r.1["queue_limit"].clone()
    };
    let count = async |n: usize| host_count(&s, n).await;

    // Without a separate setting the general rule applies, the same for members and guests
    for _ in 0..2 {
        w.send(Ws::enqueue("song-0")).await;
    }
    let e = refused(&mut w).await;
    assert_eq!(
        (&e["code"], &e["limit"]),
        (&json!("queue_limit"), &json!({"max": 2, "personal": false, "name": "A"}))
    );
    for _ in 0..2 {
        x.send(Ws::enqueue("song-1")).await;
    }
    assert_eq!(refused(&mut x).await["limit"]["personal"], false);
    count(4).await;

    // Higher, lower, unlimited, restored
    assert_eq!(set(json!({"queue_limit": 3})).await, 3);
    w.send(Ws::enqueue("song-0")).await;
    let e = refused(&mut w).await;
    assert_eq!(e["limit"], json!({"max": 3, "personal": true, "name": "A"}));
    assert!(e["message"].as_str().unwrap().contains("A can have 3"), "{e}");
    let import = |i: u8| json!({"source": {"type": "url", "url": format!("https://www.youtube.com/watch?v=x{i}")}, "enqueue_room": "local"});
    let post = async |i| {
        send(s.req(Method::POST, "/imports").bearer_auth(&a).header(LAN.0, LAN.1).json(&import(i)))
            .await
    };
    let r = post(1).await;
    assert_eq!(
        (r.0.as_u16(), &r.1["limit"]["max"]),
        (409, &json!(3)),
        "songs being imported count too"
    );
    assert_eq!(set(json!({"queue_limit": 0})).await, 0);
    for _ in 0..5 {
        w.send(Ws::enqueue("song-0")).await;
    }
    count(10).await;
    assert_eq!(post(2).await.0, 202);
    assert_eq!(set(json!({"name": "A2"})).await, 0, "a missing field changes nothing");
    assert_eq!(set(json!({"queue_limit": null})).await, Value::Null);
    assert_eq!(refused(&mut w).await["limit"]["max"], 2);
    // The room owner and screens on the host are not limited
    for _ in 0..4 {
        host.send(Ws::enqueue("song-2")).await;
    }
    host.room("host is unlimited", |r| {
        r["queue"].as_array().unwrap().iter().filter(|i| i["song"]["id"] == "song-2").count() == 4
    })
    .await;

    // Permissions and display
    set(json!({"queue_limit": 7})).await;
    let seen = async |t: &str| {
        s.get("/profiles", Some(t))
            .await
            .1
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["id"] == json!(aid))
            .unwrap()
            .get("queue_limit")
            .cloned()
    };
    assert_eq!((seen(&o).await, seen(&a).await), (Some(json!(7)), None));
    let r = s
        .call(Method::PATCH, &format!("/profiles/{aid}"), Some(&a), json!({"queue_limit": 0}))
        .await;
    assert_eq!(r.0, 403);
    for (id, v) in [(&aid, json!(100)), (&aid, json!(-1)), (&gid, json!(5))] {
        assert_eq!(
            s.call(Method::PATCH, &format!("/profiles/{id}"), Some(&o), json!({"queue_limit": v}))
                .await
                .0,
            400,
            "{id} {v}"
        );
    }
    assert_eq!(
        s.get("/rooms/local", Some(&o)).await.1["members"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|m| m["profile"].get("queue_limit").is_some())
            .count(),
        0
    );
    let _ = oid;
    // Still in effect after a restart
    let s = start(Opts { dir: Some(s.pause().await), ..Default::default() }).await;
    let mut w = s.ws_as(json!({"kind": "remote", "token": a}), None, &[LAN]).await;
    assert_eq!(refused(&mut w).await["limit"], json!({"max": 7, "personal": true, "name": "A2"}));
    s.stop().await;
}
async fn host_count(s: &Server, n: usize) {
    for _ in 0..200 {
        if s.app().rooms.local().lock().room.queue.len() == n {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    panic!("{} songs instead of {n}", s.app().rooms.local().lock().room.queue.len());
}
