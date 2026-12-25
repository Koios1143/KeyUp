//! 接力與唱完之後：分配句子、錄音開關、混音與刪除。
mod common;
use common::*;
use kara_core::*;
use reqwest::Method;
use serde_json::{Value, json};
use std::time::Duration;

/// 單聲道或立體聲的正弦波，16 位元 WAV。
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
    for i in 0..n { let v = ((i as f64 / rate as f64 * hz * std::f64::consts::TAU).sin() * 8000.0) as i16; for _ in 0..channels { w.extend(v.to_le_bytes()); } }
    w
}
/// song-0 換成真的能解碼的音檔。
fn playable() -> std::path::PathBuf {
    let dir = temp();
    let song = dir.join("library/song-0");
    fixtures(&dir.join("library"));
    let mut s: Value = serde_json::from_slice(&std::fs::read(song.join("song.json")).unwrap()).unwrap();
    let secs = s["duration_ms"].as_f64().unwrap() / 1000.0;
    for (stem, hz) in [("instrumental", 220.0), ("lead", 440.0)] {
        std::fs::write(song.join(format!("{stem}.wav")), tone(secs, hz, 2)).unwrap();
        s["stems"][stem] = json!({"path": format!("{stem}.wav"), "mime": "audio/wav", "bytes": 0.0, "gain_db": 0.0});
    }
    std::fs::write(song.join("song.json"), s.to_string()).unwrap();
    dir
}
async fn slots(s: &Server, token: &str, who: &[(&str, &str)]) -> Vec<Value> {
    let mut v = vec![];
    for (id, part) in who { v.push(json!({"part": part, "profile": s.get(&format!("/profiles/{id}"), Some(token)).await.1})); }
    v
}
fn lines(s: &Server, song: &str) -> usize { let c: Value = serde_json::from_slice(&std::fs::read(s.dir.join("library").join(song).join("chart.json")).unwrap()).unwrap(); c["lines"].as_array().unwrap().len() }

#[tokio::test]
async fn the_lines_are_divided_until_the_song_starts() {
    let s = start(Opts { patch: json!({"features": {"recording": true}, "party": {"autoplay": false}}), ..Default::default() }).await;
    let (o, _) = s.owner().await;
    let (_, pa) = s.account("A", Role::Member).await;
    let (_, pb) = s.account("B", Role::Member).await;
    let mut w = s.ws(json!({"kind": "stage", "token": o})).await;
    let two = slots(&s, &o, &[(&pa, "a"), (&pb, "b")]).await;
    let n = lines(&s, "song-0");
    // 新房間預設接力，但點歌時選了幾個人而沒有選接力，就是一起唱。
    w.send(json!({"type": "set_mode", "mode": "split"})).await;
    w.send(json!({"type": "enqueue", "song_id": "song-1", "key": null, "next": false, "singers": two})).await;
    w.send(json!({"type": "enqueue", "song_id": "song-0", "key": null, "next": false, "singers": two, "relay": {"order": "line"}})).await;
    let r = w.room("two songs", |r| r["queue"].as_array().unwrap().len() == 2).await;
    assert!(r["queue"][0]["relay"].is_null() && r["queue"][0]["record"] == false, "{}", r["queue"][0]);
    let (item, id) = (&r["queue"][1], r["queue"][1]["id"].clone());
    let plan = item["relay"]["plan"].as_str().unwrap().to_string();
    assert!(plan.len() == n && plan.contains('a') && plan.contains('b'), "{plan}");
    // 接力預設要錄，每個人都看得到自己在裡面。
    assert_eq!((&item["record"], &item["unrecorded"]), (&json!(true), &json!([])));
    // 自己分配：長度要和歌詞相同。
    let custom = |p: &str| json!({"type": "set_relay", "item_id": id, "relay": {"order": "custom", "plan": p}});
    w.send(custom("ab")).await;
    assert_eq!(w.error().await, "invalid_input");
    let mine = "b*".to_string() + &"a".repeat(n - 2);
    w.send(custom(&mine)).await;
    w.room("own plan", |r| r["queue"][1]["relay"]["plan"] == mine).await;
    // 改回一起唱，錄音跟著回到平常的預設。
    w.send(json!({"type": "set_relay", "item_id": id, "relay": null})).await;
    w.room("together", |r| r["queue"][1]["relay"].is_null() && r["queue"][1]["record"] == false).await;
    w.send(custom(&mine)).await;
    w.room("relay again", |r| r["queue"][1]["relay"]["plan"] == mine).await;
    // 開始唱之後不能重新分配，同一個聲部可以換人。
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

/// 任何人都能替別人退出錄音，改回要錄只有本人可以。
#[tokio::test]
async fn only_the_singer_agrees_to_be_recorded() {
    let s = start(Opts { patch: json!({"features": {"recording": true}, "party": {"autoplay": false}}), ..Default::default() }).await;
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

/// 唱完：同一次演唱的人都看得到，可以混音；有人刪掉自己的錄音後，舊的混音也不留。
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
        let r = s.req(Method::PUT, &format!("/performances/{id}/recording")).query(&[("meta", &meta)]).bearer_auth(&o).header("content-type", "audio/wav").body(tone(20.0, hz, 1));
        let (st, v) = send(r).await;
        assert_eq!(st, 200, "{v}");
    }
    let (st, take) = s.get(&format!("/performances/{ix}/take"), Some(&b)).await;
    assert_eq!(st, 200, "{take}");
    assert_eq!((take["performances"].as_array().unwrap().len(), take["voices"].as_array().unwrap().len(), &take["fill"]), (2, 2, &json!([])));
    assert!(take["voices"].as_array().unwrap().iter().all(|v| !v["windows"].as_array().unwrap().is_empty() && v["gain_db"].as_f64().unwrap().is_finite()), "{}", take["voices"]);
    assert_eq!(s.get(&format!("/performances/{ix}/take"), Some(&c)).await.0, 403, "somebody who did not sing");
    let mix = |voices: Value| json!({"instrumental": 1.0, "backing": 0.0, "lead": 0.0, "fill": true, "voices": voices, "format": "flac"});
    let one = |id: &str| json!({"performance_id": id, "gain": 1.0, "delay_ms": 0.0});
    let (st, m) = s.post(&format!("/performances/{ix}/mix"), Some(&a), mix(json!([one(&ix), one(&iy)]))).await;
    assert_eq!(st, 200, "{m}");
    let url = m["download_url"].as_str().unwrap().strip_prefix("/api/v1").unwrap().to_string();
    let got = s.req(Method::GET, &url).bearer_auth(&a).send().await.unwrap();
    assert_eq!(got.status(), 200);
    assert!(got.bytes().await.unwrap().starts_with(b"fLaC"));
    assert_eq!(s.get(&url, Some(&c)).await.0, 403);
    assert_eq!(s.post(&format!("/performances/{ix}/mix"), Some(&a), mix(json!([one("other")]))).await.0, 400);
    // B 刪除錄音：B 的句子改用原唱補，舊的混音不能再下載，A 的錄音還在。
    assert_eq!(s.call(Method::DELETE, &format!("/performances/{iy}/recording"), Some(&b), Value::Null).await.0, 204);
    assert_eq!(s.get(&url, Some(&a)).await.0, 404);
    let take = s.get(&format!("/performances/{ix}/take"), Some(&a)).await.1;
    assert_eq!((take["voices"].as_array().unwrap().len(), take["performances"].as_array().unwrap().len()), (1, 2));
    assert!(!take["fill"].as_array().unwrap().is_empty());
    assert_eq!(s.post(&format!("/performances/{ix}/mix"), Some(&a), mix(json!([one(&ix)]))).await.0, 200);
    tokio::time::sleep(Duration::from_millis(50)).await;
    s.stop().await;
}
