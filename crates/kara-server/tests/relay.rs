//! Relay and after singing: line assignment, the recording switch, mixing and deletion.
mod common;
use common::*;
use kara_core::*;
use kara_server::services::{MixPlan, SvcResult, TakeSong, Takes};
use reqwest::Method;
use serde_json::{Value, json};
use std::{path::PathBuf, sync::Arc, time::Duration};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

/// A mono or stereo sine wave, 16-bit WAV.
fn tone(secs: f64, hz: f64, channels: u16) -> Vec<u8> {
    let (rate, n) = (48_000u32, (secs * 48_000.0) as u32);
    let bytes = n * channels as u32 * 2;
    let mut w = b"RIFF".to_vec();
    w.extend((36 + bytes).to_le_bytes());
    w.extend(b"WAVEfmt ");
    w.extend(16u32.to_le_bytes());
    w.extend(1u16.to_le_bytes());
    w.extend(channels.to_le_bytes());
    w.extend(rate.to_le_bytes());
    w.extend((rate * channels as u32 * 2).to_le_bytes());
    w.extend((channels * 2).to_le_bytes());
    w.extend(16u16.to_le_bytes());
    w.extend(b"data");
    w.extend(bytes.to_le_bytes());
    for i in 0..n {
        let v = ((i as f64 / rate as f64 * hz * std::f64::consts::TAU).sin() * 8000.0) as i16;
        for _ in 0..channels {
            w.extend(v.to_le_bytes());
        }
    }
    w
}
/// Replace song-0 with audio that really decodes.
fn playable() -> PathBuf {
    let dir = temp();
    let song = dir.join("library/song-0");
    fixtures(&dir.join("library"));
    let mut s: Value =
        serde_json::from_slice(&std::fs::read(song.join("song.json")).unwrap()).unwrap();
    let secs = s["duration_ms"].as_f64().unwrap() / 1000.0;
    for (stem, hz) in [("instrumental", 220.0), ("lead", 440.0)] {
        std::fs::write(song.join(format!("{stem}.wav")), tone(secs, hz, 2)).unwrap();
        s["stems"][stem] = json!({"path": format!("{stem}.wav"), "mime": "audio/wav", "bytes": 0.0, "gain_db": 0.0});
    }
    std::fs::write(song.join("song.json"), s.to_string()).unwrap();
    dir
}
async fn wait(f: impl Fn() -> bool) -> bool {
    for _ in 0..150 {
        if f() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    false
}
async fn slots(s: &Server, token: &str, who: &[(&str, &str)]) -> Vec<Value> {
    let mut v = vec![];
    for (id, part) in who {
        v.push(json!({"part": part, "profile": s.get(&format!("/profiles/{id}"), Some(token)).await.1}));
    }
    v
}
fn lines(s: &Server, song: &str) -> usize {
    let c: Value = serde_json::from_slice(
        &std::fs::read(s.dir.join("library").join(song).join("chart.json")).unwrap(),
    )
    .unwrap();
    c["lines"].as_array().unwrap().len()
}

#[tokio::test]
async fn the_lines_are_divided_until_the_song_starts() {
    let s = start(Opts {
        patch: json!({"features": {"recording": true}, "party": {"autoplay": false}}),
        ..Default::default()
    })
    .await;
    let (o, _) = s.owner().await;
    let (_, pa) = s.account("A", Role::Member).await;
    let (_, pb) = s.account("B", Role::Member).await;
    let mut w = s.ws(json!({"kind": "stage", "token": o})).await;
    let two = slots(&s, &o, &[(&pa, "a"), (&pb, "b")]).await;
    let n = lines(&s, "song-0");
    // New rooms default to relay, but choosing several people at request time without choosing
    // relay means singing together.
    w.send(json!({"type": "set_mode", "mode": "split"})).await;
    w.send(
        json!({"type": "enqueue", "song_id": "song-1", "key": null, "next": false, "singers": two}),
    )
    .await;
    w.send(json!({"type": "enqueue", "song_id": "song-0", "key": null, "next": false, "singers": two, "relay": {"order": "line"}})).await;
    let r = w.room("two songs", |r| r["queue"].as_array().unwrap().len() == 2).await;
    assert!(
        r["queue"][0]["relay"].is_null() && r["queue"][0]["record"] == false,
        "{}",
        r["queue"][0]
    );
    let (item, id) = (&r["queue"][1], r["queue"][1]["id"].clone());
    let plan = item["relay"]["plan"].as_str().unwrap().to_string();
    assert!(plan.len() == n && plan.contains('a') && plan.contains('b'), "{plan}");
    // A relay is recorded by default, and everyone can see they are in it.
    assert_eq!((&item["record"], &item["unrecorded"]), (&json!(true), &json!([])));
    // Manual assignment: the length must match the lyrics.
    let custom = |p: &str| json!({"type": "set_relay", "item_id": id, "relay": {"order": "custom", "plan": p}});
    w.send(custom("ab")).await;
    assert_eq!(w.error().await, "invalid_input");
    let mine = "b*".to_string() + &"a".repeat(n - 2);
    w.send(custom(&mine)).await;
    w.room("own plan", |r| r["queue"][1]["relay"]["plan"] == mine).await;
    // Change back to singing together, and recording returns to the usual default.
    w.send(json!({"type": "set_relay", "item_id": id, "relay": null})).await;
    w.room("together", |r| r["queue"][1]["relay"].is_null() && r["queue"][1]["record"] == false)
        .await;
    w.send(custom(&mine)).await;
    w.room("relay again", |r| r["queue"][1]["relay"]["plan"] == mine).await;
    // Lines cannot be reassigned after singing starts, but the person on a part can be changed.
    w.send(json!({"type": "play_now", "item_id": id})).await;
    w.send(json!({"type": "play"})).await;
    w.room("singing", |r| r["phase"] == "singing" && r["current"]["id"] == id).await;
    w.send(custom(&mine)).await;
    assert_eq!(w.error().await, "conflict");
    let swapped = slots(&s, &o, &[(&pb, "a"), (&pa, "b")]).await;
    w.send(json!({"type": "update_item", "item_id": id, "key": null, "rate": null, "scoring": null, "singers": swapped})).await;
    let r = w.room("swapped", |r| r["current"]["singers"][0]["profile"]["id"] == json!(pb)).await;
    assert_eq!(r["current"]["relay"]["plan"], json!(mine));
    s.stop().await;
}

/// Anyone can opt others out of recording; only the person themselves can turn it back on.
#[tokio::test]
async fn only_the_singer_agrees_to_be_recorded() {
    let s = start(Opts {
        patch: json!({"features": {"recording": true}, "party": {"autoplay": false}}),
        ..Default::default()
    })
    .await;
    let (o, _) = s.owner().await;
    let (a, pa) = s.account("A", Role::Member).await;
    let (b, pb) = s.account("B", Role::Member).await;
    let mut stage = s.ws(json!({"kind": "stage", "token": o})).await;
    let two = slots(&s, &o, &[(&pa, "a"), (&pb, "b")]).await;
    stage.send(json!({"type": "enqueue", "song_id": "song-0", "key": null, "next": false, "singers": two, "relay": {"order": "section"}})).await;
    let r = stage.room("queued", |r| r["queue"].as_array().unwrap().len() == 1).await;
    let id = r["queue"][0]["id"].clone();
    let set = |on: bool| json!({"type": "set_record", "item_id": id, "on": on, "profile_id": pb});
    let mut phone_b = s.ws_as(json!({"kind": "remote", "token": b}), None, &[LAN]).await;
    let mut phone_a = s.ws_as(json!({"kind": "remote", "token": a}), None, &[LAN]).await;
    phone_b.send(set(false)).await;
    phone_a.room("B is out", |r| r["queue"][0]["unrecorded"] == json!([pb])).await;
    phone_a.send(set(true)).await;
    assert_eq!(phone_a.error().await, "forbidden");
    phone_b.send(set(true)).await;
    phone_a.room("B is back", |r| r["queue"][0]["unrecorded"] == json!([])).await;
    s.stop().await;
}

/// After singing: everyone in that performance can see it and mix it; after someone deletes their
/// recording, old mixes are not kept either.
#[tokio::test]
async fn a_take_can_be_heard_mixed_and_deleted() {
    let s = start(Opts { dir: Some(playable()), patch: json!({"features": {"recording": true}, "party": {"autoplay": false, "show_result_ms": 60000}}), ..Default::default() }).await;
    let (o, _) = s.owner().await;
    let (a, pa) = s.account("A", Role::Member).await;
    let (b, pb) = s.account("B", Role::Member).await;
    let (c, _) = s.account("C", Role::Member).await;
    let mut stage = s.ws(json!({"kind": "stage", "token": o})).await;
    let two = slots(&s, &o, &[(&pa, "a"), (&pb, "b")]).await;
    stage.send(json!({"type": "enqueue", "song_id": "song-0", "key": null, "next": false, "singers": two, "relay": {"order": "line"}})).await;
    stage.send(json!({"type": "play"})).await;
    stage.room("singing", |r| r["phase"] == "singing").await;
    let (x, y) = (result("song-0", "a", 80.0), result("song-0", "b", 70.0));
    let (ix, iy) = (x["id"].as_str().unwrap().to_string(), y["id"].as_str().unwrap().to_string());
    stage.send(json!({"type": "finished", "result": [x, y]})).await;
    stage.until("result", |m| m["type"] == "result").await;
    let meta = json!({"rate": 1.0, "keys": [{"at_ms": 0.0, "key": 0}], "fx": null}).to_string();
    for (id, hz) in [(&ix, 330.0), (&iy, 550.0)] {
        let r = s
            .req(Method::PUT, &format!("/performances/{id}/recording"))
            .query(&[("meta", &meta)])
            .bearer_auth(&o)
            .header("content-type", "audio/wav")
            .body(tone(20.0, hz, 1));
        let (st, v) = send(r).await;
        assert_eq!(st, 200, "{v}");
    }
    let (st, take) = s.get(&format!("/performances/{ix}/take"), Some(&b)).await;
    assert_eq!(st, 200, "{take}");
    assert_eq!(
        (
            take["performances"].as_array().unwrap().len(),
            take["voices"].as_array().unwrap().len(),
            &take["fill"]
        ),
        (2, 2, &json!([]))
    );
    assert!(
        take["voices"].as_array().unwrap().iter().all(|v| !v["windows"]
            .as_array()
            .unwrap()
            .is_empty()
            && v["gain_db"].as_f64().unwrap().is_finite()),
        "{}",
        take["voices"]
    );
    assert_eq!(
        s.get(&format!("/performances/{ix}/take"), Some(&c)).await.0,
        403,
        "somebody who did not sing"
    );
    let mix = |voices: Value| json!({"instrumental": 1.0, "backing": 0.0, "lead": 0.0, "fill": true, "voices": voices, "format": "flac"});
    let one = |id: &str| json!({"performance_id": id, "gain": 1.0, "delay_ms": 0.0});
    let (st, m) = s
        .post(&format!("/performances/{ix}/mix"), Some(&a), mix(json!([one(&ix), one(&iy)])))
        .await;
    assert_eq!(st, 200, "{m}");
    let url = m["download_url"].as_str().unwrap().strip_prefix("/api/v1").unwrap().to_string();
    let got = s.req(Method::GET, &url).bearer_auth(&a).send().await.unwrap();
    assert_eq!(got.status(), 200);
    assert!(got.bytes().await.unwrap().starts_with(b"fLaC"));
    assert_eq!(s.get(&url, Some(&c)).await.0, 403);
    assert_eq!(
        s.post(&format!("/performances/{ix}/mix"), Some(&a), mix(json!([one("other")]))).await.0,
        400
    );
    // Just one section: shorter than the whole song; refused when outside the song or too short;
    // with both ends at the song's edges it is the whole song.
    let part = |more: Value| {
        let mut m = mix(json!([one(&ix), one(&iy)]));
        m.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        m
    };
    let (st, m) = s.post(&format!("/performances/{ix}/mix"), Some(&a), part(json!({"start_ms": 2000.0, "end_ms": 5000.0, "fade_in_ms": 300.0, "fade_out_ms": 800.0}))).await;
    assert_eq!(st, 200, "{m}");
    let bytes = s
        .req(Method::GET, m["download_url"].as_str().unwrap().strip_prefix("/api/v1").unwrap())
        .bearer_auth(&a)
        .send()
        .await
        .unwrap()
        .bytes()
        .await
        .unwrap();
    let samples = u64::from(bytes[21] & 15) << 32
        | u64::from(u32::from_be_bytes(bytes[22..26].try_into().unwrap()));
    assert_eq!(samples, 3 * 48000);
    let (_, m) = s
        .post(
            &format!("/performances/{ix}/mix"),
            Some(&a),
            part(json!({"start_ms": 0.0, "end_ms": null, "fade_in_ms": 300.0})),
        )
        .await;
    assert_eq!(m["download_url"].as_str().unwrap().strip_prefix("/api/v1").unwrap(), url);
    for bad in [
        json!({"start_ms": -1.0}),
        json!({"end_ms": 1e9}),
        json!({"start_ms": 3000.0, "end_ms": 3500.0}),
        json!({"start_ms": 4000.0, "end_ms": 2000.0}),
    ] {
        assert_eq!(
            s.post(&format!("/performances/{ix}/mix"), Some(&a), part(bad.clone())).await.0,
            400,
            "{bad}"
        );
    }
    // B deletes their recording: B's lines are filled with the original vocals, the old mix can no
    // longer be downloaded, and A's recording remains.
    assert_eq!(
        s.call(Method::DELETE, &format!("/performances/{iy}/recording"), Some(&b), Value::Null)
            .await
            .0,
        204
    );
    assert_eq!(s.get(&url, Some(&a)).await.0, 404);
    let take = s.get(&format!("/performances/{ix}/take"), Some(&a)).await.1;
    assert_eq!(
        (take["voices"].as_array().unwrap().len(), take["performances"].as_array().unwrap().len()),
        (1, 2)
    );
    assert!(!take["fill"].as_array().unwrap().is_empty());
    assert_eq!(
        s.post(&format!("/performances/{ix}/mix"), Some(&a), mix(json!([one(&ix)]))).await.0,
        200
    );
    tokio::time::sleep(Duration::from_millis(50)).await;
    s.stop().await;
}

/// A song sung together: only those who agreed are recorded, and someone else turning on the
/// whole-song switch cannot stand in for them. Someone who opted out stays unrecorded even after
/// being swapped out and back in.
#[tokio::test]
async fn nobody_agrees_for_somebody_else() {
    let s = start(Opts { patch: json!({"features": {"recording": true}, "party": {"autoplay": false, "can_control": "everyone"}}), ..Default::default() }).await;
    let (o, _) = s.owner().await;
    let (a, pa) = s.account("A", Role::Member).await;
    let (b, pb) = s.account("B", Role::Member).await;
    let (_, pc) = s.account("C", Role::Member).await;
    let mut stage = s.ws(json!({"kind": "stage", "token": o})).await;
    let mut phone_a = s.ws_as(json!({"kind": "remote", "token": a}), None, &[LAN]).await;
    let mut phone_b = s.ws_as(json!({"kind": "remote", "token": b}), None, &[LAN]).await;
    let all = slots(&s, &o, &[(&pa, "a"), (&pb, "b"), (&pc, "c")]).await;
    let add = |relay: Value, record: Value| json!({"type": "enqueue", "song_id": "song-0", "key": null, "next": false, "singers": all, "relay": relay, "record": record});
    let state = |n: usize| {
        let g = s.app().rooms.local().lock();
        let i = &g.room.queue[n];
        (i.record, i.unrecorded.clone())
    };
    let ids = |v: &[&String]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    stage.send(add(Value::Null, Value::Null)).await;
    let r = stage.room("queued", |r| r["queue"].as_array().unwrap().len() == 1).await;
    let id = r["queue"][0]["id"].clone();
    assert_eq!(state(0), (false, ids(&[&pa, &pb, &pc])));
    let whole = |on: bool| json!({"type": "set_record", "item_id": id, "on": on});
    let person =
        |p: &str, on: bool| json!({"type": "set_record", "item_id": id, "on": on, "profile_id": p});
    // A turns it on from a phone: agrees only for themselves
    phone_a.send(whole(true)).await;
    assert!(wait(|| state(0) == (true, ids(&[&pb, &pc]))).await, "{:?}", state(0));
    // Turned on from the host screen: C, who has no device of their own, counts too; B, who has a
    // phone, must press it themselves
    stage.send(whole(true)).await;
    assert!(wait(|| state(0) == (true, ids(&[&pb]))).await, "{:?}", state(0));
    phone_b.send(person(&pb, true)).await;
    assert!(wait(|| state(0) == (true, vec![])).await);
    // B opts out, is swapped out and then back in
    phone_b.send(person(&pb, false)).await;
    assert!(wait(|| state(0) == (true, ids(&[&pb]))).await);
    let update = |v: &[Value]| json!({"type": "update_item", "item_id": id, "key": null, "rate": null, "scoring": null, "singers": v});
    stage.send(update(&[all[0].clone()])).await;
    assert!(wait(|| state(0) == (true, vec![])).await);
    // Someone joining after the switch was touched must agree too; someone who opted out is not
    // recorded even if it changes to a relay
    let (_, pd) = s.account("D", Role::Member).await;
    let more = [all[0].clone(), all[1].clone(), slots(&s, &o, &[(&pd, "c")]).await.remove(0)];
    stage.send(update(&more)).await;
    assert!(wait(|| state(0) == (true, ids(&[&pb, &pd]))).await, "{:?}", state(0));
    stage.send(json!({"type": "set_relay", "item_id": id, "relay": {"order": "line"}})).await;
    assert!(wait(|| state(0) == (true, ids(&[&pb]))).await, "{:?}", state(0));
    // In a relay, turning the whole-song switch on again yourself does not undo opting out
    for on in [false, true] {
        phone_b.send(whole(on)).await;
        assert!(wait(|| state(0) == (on, ids(&[&pb]))).await, "{:?}", state(0));
    }
    // Choosing to record at request time follows the same rules
    phone_a.send(add(Value::Null, json!(true))).await;
    assert!(wait(|| s.app().rooms.local().lock().room.queue.len() == 2).await);
    assert_eq!(state(1), (true, ids(&[&pb, &pc])));
    s.stop().await;
}

/// A temporary guest who is not signed in has no account to manage recordings, so a relay does not
/// record them either.
#[tokio::test]
async fn visitors_without_an_account_are_never_recorded() {
    let s = start(Opts { patch: json!({"features": {"recording": true}, "party": {"autoplay": false, "can_control": "everyone"}}), ..Default::default() }).await;
    let (o, _) = s.owner().await;
    let (_, pa) = s.account("A", Role::Member).await;
    let mut stage = s.ws(json!({"kind": "stage", "token": o})).await;
    let mut visitor =
        s.ws_as(json!({"kind": "remote", "name": "V"}), Some("visitor-device-1"), &[]).await;
    let v = {
        let g = s.app().rooms.local().lock();
        g.member(&visitor.id).unwrap().profile.clone().unwrap()
    };
    let mut two = slots(&s, &o, &[(&pa, "a")]).await;
    two.push(json!({"part": "b", "profile": v, "member_id": visitor.id}));
    stage.send(json!({"type": "enqueue", "song_id": "song-0", "key": null, "next": false, "singers": two, "relay": {"order": "line"}})).await;
    let r = stage.room("queued", |r| r["queue"].as_array().unwrap().len() == 1).await;
    assert_eq!(
        (&r["queue"][0]["record"], &r["queue"][0]["unrecorded"]),
        (&json!(true), &json!([v.id]))
    );
    visitor.send(json!({"type": "set_record", "item_id": r["queue"][0]["id"], "on": true, "profile_id": v.id})).await;
    assert_eq!(visitor.error().await, "forbidden");
    s.stop().await;
}

/// The line count of the lyrics changed while singing: the current assignment stays, and only
/// singing again assigns by the new lines.
#[tokio::test]
async fn new_lyrics_wait_for_the_next_time() {
    let s = start(Opts {
        patch: json!({"party": {"autoplay": false, "show_result_ms": 60000}}),
        ..Default::default()
    })
    .await;
    let (o, _) = s.owner().await;
    let (_, pa) = s.account("A", Role::Member).await;
    let (_, pb) = s.account("B", Role::Member).await;
    let mut stage = s.ws(json!({"kind": "stage", "token": o})).await;
    let two = slots(&s, &o, &[(&pa, "a"), (&pb, "b")]).await;
    for _ in 0..2 {
        stage.send(json!({"type": "enqueue", "song_id": "song-0", "key": null, "next": false, "singers": two, "relay": {"order": "line"}})).await;
    }
    stage.send(json!({"type": "play"})).await;
    stage
        .room("singing", |r| r["phase"] == "singing" && r["queue"].as_array().unwrap().len() == 1)
        .await;
    let plans = || {
        let g = s.app().rooms.local().lock();
        g.room
            .current
            .iter()
            .chain(&g.room.queue)
            .map(|i| i.relay.as_ref().unwrap().plan.clone())
            .collect::<Vec<_>>()
    };
    let (before, n) = (plans(), lines(&s, "song-0"));
    let mut chart = s.get("/songs/song-0/chart", Some(&o)).await.1;
    chart["lines"].as_array_mut().unwrap().pop();
    chart["notes"]
        .as_array_mut()
        .unwrap()
        .retain(|x| x["line"].as_u64().is_none_or(|l| (l as usize) < n - 1));
    let (st, v) = s.call(Method::PUT, "/songs/song-0/chart", Some(&o), chart).await;
    assert_eq!(st, 200, "{v}");
    assert!(wait(|| plans()[1].len() == n - 1).await, "the waiting song is divided again");
    assert_eq!(plans()[0], before[0]);
    stage.send(json!({"type": "finished", "result": [result("song-0", "a", 80.0), result("song-0", "b", 80.0)]})).await;
    let r = stage.until("result", |m| m["type"] == "result").await;
    assert_eq!(r["performances"][0]["relay"], json!(before[0]));
    stage.send(json!({"type": "restart"})).await;
    stage
        .room("again", |r| {
            r["phase"] == "singing"
                && r["current"]["relay"]["plan"].as_str().unwrap().len() == n - 1
        })
        .await;
    s.stop().await;
}

/// Singing again is a separate performance: recordings do not pile onto each other. Old scores with
/// only an item id can still be read.
#[tokio::test]
async fn singing_again_is_another_take() {
    let s = start(Opts { patch: json!({"features": {"recording": true}, "party": {"autoplay": false, "show_result_ms": 60000}}), ..Default::default() }).await;
    let (o, po) = s.owner().await;
    let mut stage = s.ws(json!({"kind": "stage", "token": o})).await;
    s.agree(&o).await;
    stage.send(Ws::enqueue("song-0")).await;
    stage.send(json!({"type": "play"})).await;
    let mut takes = vec![];
    for n in 0..2 {
        if n > 0 {
            stage.send(json!({"type": "restart"})).await;
        }
        let item = stage.room("singing", |r| r["phase"] == "singing").await["current"]["id"]
            .as_str()
            .unwrap()
            .to_string();
        let p = result("song-0", "a", 80.0);
        let id = p["id"].as_str().unwrap().to_string();
        stage.send(json!({"type": "finished", "result": [p]})).await;
        let r = stage.until("result", |m| m["type"] == "result").await;
        let take = r["performances"][0]["take"].as_str().unwrap().to_string();
        assert!(
            s.app().rooms.local().lock().sung_item(&take).is_some_and(|i| i.id == item)
                && s.app().rooms.local().lock().sung_item(&item).is_some()
        );
        let (st, v) = send(
            s.req(Method::PUT, &format!("/performances/{id}/recording"))
                .query(&[("meta", json!({"rate": 1.0, "keys": [], "fx": null}).to_string())])
                .bearer_auth(&o)
                .header("content-type", "audio/wav")
                .body(tone(1.0, 330.0, 1)),
        )
        .await;
        assert_eq!(st, 200, "{v}");
        takes.push((id, take, item));
    }
    assert!(takes[0].1 != takes[1].1 && takes[0].2 == takes[1].2);
    for (id, take, _) in &takes {
        let t = s.get(&format!("/performances/{id}/take"), Some(&o)).await.1;
        assert_eq!(
            (
                &t["id"],
                t["performances"].as_array().unwrap().len(),
                &t["voices"][0]["performance_id"],
                t["voices"].as_array().unwrap().len()
            ),
            (&json!(take), 1, &json!(id), 1),
            "{po}"
        );
    }
    let (id, item) = (takes[0].0.clone(), takes[0].2.clone());
    s.app()
        .db
        .write({
            let (id, item) = (id.clone(), item.clone());
            move |c| {
                Ok(c.execute(
                    "UPDATE performances SET take=?2,json=json_set(json,'$.take',?2) WHERE id=?1",
                    [id, item],
                )?)
            }
        })
        .await
        .unwrap();
    assert_eq!(s.get(&format!("/performances/{id}/take"), Some(&o)).await.1["id"], json!(item));
    s.stop().await;
}

/// Mixing writes out the recording content unchanged; `mix` does not finish writing until released.
#[derive(Default)]
struct Slow {
    begun: Notify,
    go: Notify,
}
#[async_trait::async_trait]
impl Takes for Slow {
    async fn voice(
        &self,
        _: TakeSong,
        raw: PathBuf,
        _: Vec<KeyMark>,
        _: VoiceFx,
        _: bool,
        out: PathBuf,
        _: CancellationToken,
    ) -> SvcResult<()> {
        std::fs::copy(raw, out).unwrap();
        Ok(())
    }
    async fn stem(
        &self,
        _: TakeSong,
        _: StemKind,
        _: PathBuf,
        _: CancellationToken,
    ) -> SvcResult<bool> {
        Ok(false)
    }
    async fn mix(
        &self,
        _: TakeSong,
        _: MixPlan,
        out: PathBuf,
        _: CancellationToken,
    ) -> SvcResult<()> {
        self.begun.notify_one();
        self.go.notified().await;
        std::fs::write(out, b"fLaC mix").unwrap();
        Ok(())
    }
    async fn gains(
        &self,
        _: PathBuf,
        _: Song,
        v: Vec<(PathBuf, Vec<(f64, f64)>, f32)>,
    ) -> SvcResult<Vec<f32>> {
        Ok(vec![0.0; v.len()])
    }
}
/// After a recording is replaced or deleted, neither previously computed results nor ones being
/// computed can be fetched.
#[tokio::test]
async fn rendered_files_follow_the_recording() {
    let slow = Arc::new(Slow::default());
    let s = start(Opts { takes: Some(slow.clone()), patch: json!({"features": {"recording": true}, "party": {"autoplay": false, "show_result_ms": 60000}}), ..Default::default() }).await;
    let (o, _) = s.owner().await;
    let mut stage = s.ws(json!({"kind": "stage", "token": o})).await;
    s.agree(&o).await;
    stage.send(Ws::enqueue("song-0")).await;
    stage.send(json!({"type": "play"})).await;
    stage.room("singing", |r| r["phase"] == "singing").await;
    let p = result("song-0", "a", 80.0);
    let id = p["id"].as_str().unwrap().to_string();
    stage.send(json!({"type": "finished", "result": [p]})).await;
    stage.until("result", |m| m["type"] == "result").await;
    let file = format!("/performances/{id}/recording");
    let put = async |b: u8| {
        assert_eq!(
            send(
                s.req(Method::PUT, &file)
                    .query(&[("meta", json!({"rate": 1.0, "keys": [], "fx": null}).to_string())])
                    .bearer_auth(&o)
                    .header("content-type", "audio/wav")
                    .body(vec![b; 1000])
            )
            .await
            .0,
            200
        )
    };
    let voice = async || {
        s.req(Method::GET, &format!("/performances/{id}/voice"))
            .bearer_auth(&o)
            .send()
            .await
            .unwrap()
            .bytes()
            .await
            .unwrap()
    };
    let rendered = || std::fs::read_dir(s.dir.join("takes")).into_iter().flatten().count();
    put(1).await;
    assert!(voice().await.iter().all(|b| *b == 1) && rendered() == 1);
    // Another recording with the same size and file name
    put(2).await;
    assert_eq!(rendered(), 0, "the old voice is gone");
    assert!(voice().await.iter().all(|b| *b == 2));
    // Delete the recording while the mix is half done
    let mix = json!({"instrumental": 1.0, "backing": 0.0, "lead": 0.0, "fill": false, "voices": [{"performance_id": id, "gain": 1.0, "delay_ms": 0.0}], "format": "flac"});
    let making = tokio::spawn(send(
        s.req(Method::POST, &format!("/performances/{id}/mix")).bearer_auth(&o).json(&mix),
    ));
    slow.begun.notified().await;
    assert_eq!(s.call(Method::DELETE, &file, Some(&o), Value::Null).await.0, 204);
    slow.go.notify_one();
    assert_eq!(making.await.unwrap().0, 409);
    assert_eq!(rendered(), 0);
    s.stop().await;
}
