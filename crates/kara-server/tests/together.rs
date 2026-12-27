//! "Sing together" in an online room: waiting room, ready and countdown, individual keys, watching,
//! scores and tonight's totals.
mod common;
use common::*;
use kara_core::*;
use kara_server::util::now_ms;
use serde_json::{Value, json};
use std::time::Duration;

fn me(v: Value) -> Value {
    let mut m = json!({"type": "set_member", "mic": null, "order": null, "latency_ms": null});
    for (k, x) in v.as_object().unwrap() {
        m[k] = x.clone();
    }
    m
}
fn go() -> Value {
    me(json!({"ready": true, "loaded": 100}))
}
fn who<'a>(r: &'a Value, id: &str) -> &'a Value {
    r["members"].as_array().unwrap().iter().find(|m| m["id"] == json!(id)).unwrap()
}
fn singers(r: &Value) -> Vec<String> {
    r["current"]["singers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["member_id"].as_str().unwrap().to_string())
        .collect()
}
fn sings(r: &Value, id: &str) -> bool {
    singers(r).iter().any(|m| m == id)
}
struct Party {
    s: Server,
    code: String,
    owner: String,
    t: Vec<String>,
    p: Vec<String>,
}
/// A room and n accounts; the first person is the host.
async fn party(n: usize) -> Party {
    let s = start(Opts::default()).await;
    let owner = s.owner().await.0;
    let (mut t, mut p) = (vec![], vec![]);
    for i in 0..n {
        let (a, b) = s.account(&format!("P{i}"), Role::Member).await;
        t.push(a);
        p.push(b);
    }
    let r = s.post("/rooms", Some(&t[0]), json!({"name": "線上", "mode": "together"})).await.1;
    Party { code: r["code"].as_str().unwrap().into(), s, owner, t, p }
}
impl Party {
    async fn set(&self, v: Value) {
        assert_eq!(
            self.s.call(reqwest::Method::PATCH, "/settings", Some(&self.owner), v).await.0,
            200
        );
    }
    async fn join(&self, i: usize, kind: &str) -> Ws {
        self.s.ws(json!({"kind": kind, "room": self.code, "token": self.t[i]})).await
    }
}

#[tokio::test]
async fn everyone_ready_starts_the_countdown() {
    let p = party(3).await;
    let (mut a, mut b) = (p.join(0, "singer").await, p.join(1, "singer").await);
    // Goes to the waiting room even with autoplay off
    p.set(json!({"party": {"autoplay": false, "start_countdown_s": 1}})).await;
    b.send(json!({"type": "enqueue", "song_id": "song-0", "key": 3, "next": false, "singers": []}))
        .await;
    let r = a.room("waiting room", |r| r["phase"] == "ready").await;
    // Both are on the list with one part each; the key chosen by the requester applies only to them
    assert_eq!(
        (
            singers(&r).len(),
            r["round"].as_u64(),
            &r["transport"]["key"],
            &who(&r, &b.id)["key"],
            &who(&r, &a.id)["key"]
        ),
        (2, Some(1), &json!(0), &json!(3), &Value::Null)
    );
    assert_ne!(r["current"]["singers"][0]["part"], r["current"]["singers"][1]["part"]);
    // The earlier countdown does not start by itself; pressing ready before the song has loaded is
    // not enough either
    a.send(go()).await;
    b.send(me(json!({"ready": true, "loaded": 60}))).await;
    a.room("b ready", |r| who(r, &b.id)["ready"] == true && who(r, &b.id)["loaded"] == 60).await;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let r = p.s.get(&format!("/rooms/{}", p.code), Some(&p.t[0])).await.1;
    assert_eq!((&r["phase"], &r["starts_at"]), (&json!("ready"), &Value::Null));
    b.send(me(json!({"loaded": 100}))).await;
    let r = a.room("counting", |r| r["starts_at"].is_number()).await;
    let left = r["starts_at"].as_f64().unwrap() - now_ms();
    assert!((2500.0..=4100.0).contains(&left), "{left}");
    // Stop if someone changes their mind
    b.send(me(json!({"ready": false}))).await;
    a.room("stopped", |r| r["starts_at"].is_null() && r["phase"] == "ready").await;
    // Someone arrives during the countdown: wait for them
    b.send(me(json!({"ready": true}))).await;
    a.room("counting again", |r| r["starts_at"].is_number()).await;
    let mut c = p.join(2, "singer").await;
    a.room("third", |r| r["starts_at"].is_null() && sings(r, &c.id)).await;
    // A phone without the stage open cannot press ready
    let mut phone = p.join(2, "remote").await;
    phone.send(go()).await;
    assert_eq!(phone.error().await, "conflict");
    c.send(go()).await;
    let r = c.room("singing", |r| r["phase"] == "singing").await;
    // The same person's phone does not count separately
    assert_eq!(
        (singers(&r).len(), &r["starts_at"], &r["transport"]["playing"]),
        (3, &Value::Null, &json!(true))
    );
    p.s.stop().await;
}

#[tokio::test]
async fn singers_cannot_disturb_each_other() {
    let p = party(3).await;
    let (mut a, mut b, mut c) =
        (p.join(0, "singer").await, p.join(1, "singer").await, p.join(2, "singer").await);
    b.send(Ws::enqueue("song-0")).await;
    a.room("ready", |r| r["phase"] == "ready").await;
    // Others cannot press ready for them; the host can set someone to watch but cannot add someone
    a.send(me(json!({"member_id": b.id, "ready": true}))).await;
    assert_eq!(a.error().await, "forbidden");
    b.send(me(json!({"member_id": a.id, "watching": true}))).await;
    assert_eq!(b.error().await, "forbidden");
    a.send(me(json!({"member_id": c.id, "watching": true}))).await;
    a.room("c watches", |r| who(r, &c.id)["watching"] == true && !sings(r, &c.id)).await;
    a.send(me(json!({"member_id": c.id, "watching": false}))).await;
    assert_eq!(a.error().await, "forbidden");
    // Individual keys, also with the old command
    b.send(json!({"type": "set_key", "key": -4})).await;
    let r = a.room("own key", |r| who(r, &b.id)["key"] == -4).await;
    assert_eq!((&r["transport"]["key"], &who(&r, &a.id)["key"]), (&json!(0), &Value::Null));
    // A phone remote changes the device the same person is using
    let mut phone = p.join(1, "remote").await;
    phone.send(json!({"type": "set_key", "key": 5})).await;
    a.room("key from the phone", |r| who(r, &b.id)["key"] == 5).await;
    a.send(go()).await;
    b.send(go()).await;
    let r = a.room("singing", |r| r["phase"] == "singing").await;
    assert_eq!(singers(&r).len(), 2);
    // Singers cannot pause, skip sections or switch songs; mixing does not affect others
    for m in [
        json!({"type": "pause"}),
        json!({"type": "seek", "position_ms": 9000.0}),
        json!({"type": "skip"}),
        json!({"type": "restart"}),
        json!({"type": "set_rate", "rate": 1.2}),
    ] {
        b.send(m.clone()).await;
        assert_eq!(b.error().await, "forbidden", "{m}");
    }
    b.send(json!({"type": "set_mix", "mix": {"instrumental": 0.1, "lead": 1.0, "backing": 0.0, "mic": 0.0}})).await;
    // Everyone sees the scores, with parts decided by the server; pitch goes only to watchers
    let part = r["current"]["singers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["member_id"] == json!(b.id))
        .unwrap()["part"]
        .clone();
    let frames = json!([{"t_ms": 1.0, "midi": 60.0, "confidence": 1.0, "rms_db": -20.0}]);
    b.send(json!({"type": "pitch", "part": "h", "frames": frames})).await;
    b.send(json!({"type": "live", "score": {"part": "h", "total": 50.0, "combo": 1, "last_line": null, "techniques": []}})).await;
    let m = c.until("pitch", |m| m["type"] == "pitch").await;
    assert_eq!((&m["member_id"], &m["part"]), (&json!(b.id), &part));
    let m =
        a.until("live, no pitch before it", |m| m["type"] == "live" || m["type"] == "pitch").await;
    assert_eq!((&m["type"], &m["score"]["part"]), (&json!("live"), &part));
    // Scores and results sent by a watcher do not count
    c.send(json!({"type": "live", "score": {"part": "a", "total": 99.0, "combo": 1, "last_line": null, "techniques": []}})).await;
    c.send(json!({"type": "finished", "result": [result("song-0", "a", 99.0)]})).await;
    assert_eq!(c.error().await, "forbidden");
    let t = p.s.get(&format!("/rooms/{}", p.code), Some(&p.t[0])).await.1["transport"].clone();
    assert!(t["playing"] == true && t["mix"]["lead"].as_f64().unwrap() < 0.9 && t["rate"] == 1.0);
    // Leaving midway: this song no longer waits for them, and the others continue
    b.send(me(json!({"watching": true}))).await;
    a.room("b left", |r| !sings(r, &b.id) && r["phase"] == "singing").await;
    a.send(json!({"type": "finished", "result": [result("song-0", "a", 80.0)]})).await;
    let r = a.room("result", |r| r["phase"] == "result").await;
    assert_eq!(r["tonight"].as_array().unwrap().len(), 1);
    p.s.stop().await;
}

#[tokio::test]
async fn results_add_up_and_the_next_song_waits() {
    let p = party(3).await;
    let (mut a, mut b) = (p.join(0, "singer").await, p.join(1, "singer").await);
    for i in 0..3 {
        a.send(Ws::enqueue(&format!("song-{i}"))).await;
    }
    a.room("queued", |r| r["phase"] == "ready" && r["queue"].as_array().unwrap().len() == 2).await;
    b.send(me(json!({"key": 2}))).await;
    a.send(go()).await;
    b.send(go()).await;
    a.room("singing", |r| r["phase"] == "singing").await;
    // Someone arriving midway watches this song and sings the next
    let mut c = p.join(2, "singer").await;
    assert!(!sings(&c.room, &c.id));
    a.send(json!({"type": "finished", "result": [result("song-0", "a", 90.0)]})).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(p.s.get(&format!("/rooms/{}", p.code), Some(&p.t[0])).await.1["phase"], "singing");
    b.send(json!({"type": "finished", "result": [result("song-0", "a", 95.0)]})).await;
    let m = a
        .until("result", |m| {
            m["type"] == "result" && m["performances"].as_array().unwrap().len() == 2
        })
        .await;
    let of = |who: &str| {
        m["performances"]
            .as_array()
            .unwrap()
            .iter()
            .find(|x| x["profile_id"] == json!(who))
            .unwrap()
            .clone()
    };
    // Each score records its own key, and all belong to the same performance
    assert_eq!(
        (&of(&p.p[0])["key"], &of(&p.p[1])["key"], &of(&p.p[0])["take"]),
        (&json!(0), &json!(2), &of(&p.p[1])["take"])
    );
    let r = a.room("result phase", |r| r["phase"] == "result").await;
    let t = r["tonight"].as_array().unwrap();
    assert_eq!(
        (&t[0]["profile"]["id"], &t[0]["rank"], &t[0]["was"], &t[1]["total"]),
        (&json!(p.p[1]), &json!(1), &Value::Null, &json!(90.0))
    );
    // Returning to the waiting room first does not affect others; once everyone has, move to the
    // next song and everyone gets ready again
    a.send(json!({"type": "dismiss_result"})).await;
    b.send(json!({"type": "dismiss_result"})).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(p.s.get(&format!("/rooms/{}", p.code), Some(&p.t[0])).await.1["phase"], "result");
    c.send(json!({"type": "dismiss_result"})).await;
    let r =
        a.room("next", |r| r["phase"] == "ready" && r["current"]["song"]["id"] == "song-1").await;
    assert_eq!((singers(&r).len(), r["round"].as_u64()), (3, Some(2)));
    assert!(
        r["members"]
            .as_array()
            .unwrap()
            .iter()
            .all(|m| m["ready"] == false && m["loaded"].is_null() && m["key"].is_null())
    );
    // The host stops waiting: those not ready watch this song. It cannot start when nobody is ready
    a.send(json!({"type": "play"})).await;
    assert_eq!(a.error().await, "conflict");
    b.send(json!({"type": "play"})).await;
    assert_eq!(b.error().await, "forbidden");
    a.send(go()).await;
    a.send(json!({"type": "play"})).await;
    let r = b.room("forced", |r| r["phase"] == "singing").await;
    assert!(singers(&r) == [a.id.clone()] && who(&r, &b.id)["watching"] == false);
    a.send(json!({"type": "finished", "result": [result("song-1", "a", 70.0)]})).await;
    let r =
        a.room("second result", |r| r["phase"] == "result" && r["tonight"][0]["songs"] == 2).await;
    let t = r["tonight"].as_array().unwrap();
    assert_eq!(
        (&t[0]["profile"]["id"], &t[0]["total"], &t[0]["was"], &t[1]["was"]),
        (&json!(p.p[0]), &json!(160.0), &json!(2), &json!(1))
    );
    // The requester can replace a song that has not started; an unsung song does not count
    a.send(json!({"type": "skip"})).await;
    let r = a.room("third", |r| r["phase"] == "ready").await;
    assert_eq!(r["round"].as_u64(), Some(3));
    a.send(json!({"type": "skip"})).await;
    let r = a.room("empty", |r| r["phase"] == "idle").await;
    assert_eq!(r["tonight"][0]["total"], 160.0);
    p.s.stop().await;
}

#[tokio::test]
async fn a_lost_connection_neither_blocks_nor_loses_the_song() {
    let p = party(2).await;
    let mut a = p.join(0, "singer").await;
    let b =
        p.s.ws_as(
            json!({"kind": "singer", "room": p.code, "token": p.t[1]}),
            Some("client-key-two"),
            &[],
        )
        .await;
    a.send(Ws::enqueue("song-0")).await;
    a.room("ready", |r| r["phase"] == "ready" && singers(r).len() == 2).await;
    a.send(go()).await;
    // Someone not yet ready disconnected, so do not wait for them
    let bid = b.id.clone();
    drop(b);
    a.room("counting", |r| r["starts_at"].is_number()).await;
    // Wait again once they reconnect
    let mut b =
        p.s.ws_as(
            json!({"kind": "singer", "room": p.code, "token": p.t[1]}),
            Some("client-key-two"),
            &[],
        )
        .await;
    assert_eq!(b.id, bid);
    a.room("waits", |r| r["starts_at"].is_null() && sings(r, &bid)).await;
    b.send(go()).await;
    a.room("singing", |r| r["phase"] == "singing").await;
    // Dropping and returning midway keeps the same part
    drop(b);
    a.room("gone", |r| who(r, &bid)["connected"] == false).await;
    let mut b =
        p.s.ws_as(
            json!({"kind": "singer", "room": p.code, "token": p.t[1]}),
            Some("client-key-two"),
            &[],
        )
        .await;
    assert!(sings(&b.room, &bid));
    b.send(json!({"type": "finished", "result": [result("song-0", "a", 60.0)]})).await;
    a.send(json!({"type": "finished", "result": [result("song-0", "a", 90.0)]})).await;
    let r = a.room("result", |r| r["phase"] == "result").await;
    assert_eq!(r["tonight"].as_array().unwrap().len(), 2);
    p.s.stop().await;
}

#[tokio::test]
async fn eight_sing_and_the_rest_watch() {
    let p = party(9).await;
    let mut all = vec![];
    for i in 0..9 {
        all.push(p.join(i, "singer").await);
    }
    all[0].send(Ws::enqueue("song-0")).await;
    let last = all[8].id.clone();
    let r =
        all[0].room("full", |r| r["phase"] == "ready" && who(r, &last)["watching"] == true).await;
    assert_eq!(singers(&r).len(), 8);
    let mut parts: Vec<_> = r["current"]["singers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["part"].as_str().unwrap().to_string())
        .collect();
    parts.sort();
    parts.dedup();
    assert_eq!(parts.len(), 8);
    all[8].send(me(json!({"watching": false}))).await;
    assert_eq!(all[8].error().await, "room_full");
    // Someone gives up their place
    all[3].send(me(json!({"watching": true}))).await;
    all[8].room("free", |r| singers(r).len() == 7).await;
    all[8].send(me(json!({"watching": false}))).await;
    all[8].room("in", |r| sings(r, &last)).await;
    p.s.stop().await;
}

#[tokio::test]
async fn everyone_decides_about_their_own_recording() {
    let p = party(2).await;
    p.set(json!({"features": {"recording": true}})).await;
    p.s.agree(&p.t[1]).await;
    let (mut a, _b) = (p.join(0, "singer").await, p.join(1, "singer").await);
    a.send(Ws::enqueue("song-0")).await;
    let r = a.room("ready", |r| r["phase"] == "ready").await;
    let item = r["current"]["id"].clone();
    a.room("only the one who agreed", |r| {
        r["current"]["record"] == true && r["current"]["unrecorded"] == json!([p.p[0]])
    })
    .await;
    // Cannot turn it on for someone else
    a.send(json!({"type": "set_record", "item_id": item, "on": true, "profile_id": p.p[1]})).await;
    assert_eq!(a.error().await, "forbidden");
    a.send(json!({"type": "set_record", "item_id": item, "on": true, "profile_id": null})).await;
    a.room("me too", |r| {
        r["current"]["record"] == true
            && !r["current"]["unrecorded"].as_array().unwrap().contains(&json!(p.p[0]))
    })
    .await;
    a.send(json!({"type": "set_record", "item_id": item, "on": false})).await;
    a.room("not me", |r| r["current"]["unrecorded"].as_array().unwrap().contains(&json!(p.p[0])))
        .await;
    p.s.stop().await;
}

#[tokio::test]
async fn the_way_of_singing_changes_between_songs_only() {
    let p = party(2).await;
    let (mut a, _b) = (p.join(0, "singer").await, p.join(1, "singer").await);
    let aid = a.id.clone();
    a.send(json!({"type": "set_mode", "mode": "turns"})).await;
    a.room("turns", |r| r["mode"] == "turns").await;
    p.set(json!({"party": {"start_countdown_s": 0}})).await;
    a.send(Ws::enqueue("song-0")).await;
    a.room("ready", |r| r["phase"] == "ready" && singers(r).len() == 1).await;
    a.send(json!({"type": "set_mode", "mode": "together"})).await;
    a.room("both", |r| r["mode"] == "together" && singers(r).len() == 2).await;
    a.send(json!({"type": "set_mode", "mode": "split"})).await;
    a.room("one again", |r| r["mode"] == "split" && singers(r) == [aid.clone()]).await;
    a.send(json!({"type": "set_mode", "mode": "together"})).await;
    a.send(go()).await;
    a.send(json!({"type": "play"})).await;
    a.room("singing", |r| r["phase"] == "singing").await;
    a.send(json!({"type": "set_mode", "mode": "turns"})).await;
    assert_eq!(a.error().await, "conflict");
    p.s.stop().await;
}

/// The host skips or switches songs: everyone first sees the score up to that point, then returns
/// to the waiting room.
#[tokio::test]
async fn a_song_that_is_cut_short_still_shows_the_ranking() {
    let p = party(2).await;
    let (mut a, mut b) = (p.join(0, "singer").await, p.join(1, "singer").await);
    for i in 0..3 {
        a.send(Ws::enqueue(&format!("song-{i}"))).await;
    }
    let mut now = a
        .room("queued", |r| r["phase"] == "ready" && r["queue"].as_array().unwrap().len() == 2)
        .await;
    let queue = now["queue"].clone();
    for (song, how) in [
        ("song-0", json!({"type": "play_now", "item_id": queue[1]["id"]})),
        ("song-2", json!({"type": "skip"})),
    ] {
        if now["current"]["song"]["id"] != song {
            now = a
                .room("the next song", |r| {
                    r["phase"] == "ready" && r["current"]["song"]["id"] == song
                })
                .await;
        }
        a.send(go()).await;
        b.send(go()).await;
        let r = a
            .room("singing", |r| r["phase"] == "singing" && r["current"]["song"]["id"] == song)
            .await;
        let end = r["current"]["song"]["duration_ms"].as_f64().unwrap();
        a.send(json!({"type": "seek", "position_ms": end / 2.0})).await;
        b.send(how.clone()).await;
        assert_eq!(b.error().await, "forbidden");
        a.send(how).await;
        b.room("the end", |r| r["transport"]["position_ms"].as_f64().unwrap() >= end).await;
        a.send(json!({"type": "finished", "result": [result(song, "a", 80.0)]})).await;
        b.send(json!({"type": "finished", "result": [result(song, "a", 60.0)]})).await;
        b.room("ranking", |r| {
            r["phase"] == "result" && r["tonight"].as_array().unwrap().len() == 2
        })
        .await;
        for w in [&mut a, &mut b] {
            w.send(json!({"type": "dismiss_result"})).await;
        }
    }
    // The chosen song is moved to the front, but still waits for everyone to get ready
    let r = a
        .room("the last one", |r| r["phase"] == "ready" && r["current"]["song"]["id"] == "song-1")
        .await;
    assert_eq!(
        (&r["tonight"][0]["total"], &r["history"][0]["skipped"], &r["round"]),
        (&json!(160.0), &json!(true), &json!(3))
    );
    p.s.stop().await;
}
