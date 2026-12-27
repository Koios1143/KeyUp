mod common;
use common::*;
use kara_core::*;
use kara_server::{services::*, util::now_ms};
use reqwest::Method;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

#[tokio::test]
async fn full_song_flow_with_remote() {
    let s = start(Opts { patch: json!({"party": {"show_result_ms": 1500}}), ..Default::default() })
        .await;
    let (t, pid) = s.account("Singer", Role::Member).await;
    let mut stage = s.ws(json!({"kind": "stage"})).await;
    assert_eq!(stage.room["host"], json!(stage.id));
    let mut phone = s.ws_as(json!({"kind": "remote", "token": t}), None, &[LAN]).await;
    phone.send(json!({"type": "ping", "t": 5.0})).await;
    let pong = phone.until("pong", |m| m["type"] == "pong").await;
    assert!(pong["t"] == 5.0 && (pong["server_time"].as_f64().unwrap() - now_ms()).abs() < 2000.0);
    phone.send(Ws::enqueue("song-0")).await;
    phone.send(Ws::enqueue("song-1")).await;
    let r = stage
        .room("ready", |r| r["phase"] == "ready" && r["queue"].as_array().unwrap().len() == 1)
        .await;
    assert_eq!(
        (
            &r["current"]["song"]["id"],
            &r["current"]["requested_by"]["id"],
            &r["current"]["singers"][0]["mic_id"]
        ),
        (&json!("song-0"), &json!(pid), &json!("mic-1"))
    );
    // 自動開始
    let r = phone.room("singing", |r| r["phase"] == "singing").await;
    assert!(
        r["transport"]["playing"] == true && r["transport"]["mix"]["lead"].as_f64().unwrap() < 0.2
    );
    // 舞台回報真實位置 → 其他人收到修正
    tokio::time::sleep(Duration::from_millis(1600)).await;
    stage.send(json!({"type": "position", "position_ms": 9000.0, "playing": true})).await;
    let t1 = phone
        .until("transport", |m| m["type"] == "transport" && m["transport"]["position_ms"] == 9000.0)
        .await;
    assert_eq!(t1["transport"]["playing"], true);
    phone.send(json!({"type": "seek", "position_ms": 20000.0})).await;
    stage
        .until("seek", |m| m["type"] == "transport" && m["transport"]["position_ms"] == 20000.0)
        .await;
    // 剛跳轉時送達的舊位置不採用
    stage.send(json!({"type": "position", "position_ms": 9400.0, "playing": true})).await;
    phone.send(json!({"type": "pause"})).await;
    let p = phone
        .until("pause", |m| m["type"] == "transport" && m["transport"]["playing"] == false)
        .await["transport"]["position_ms"]
        .as_f64()
        .unwrap();
    assert!((20000.0..21500.0).contains(&p), "{p}");
    phone.send(json!({"type": "set_key", "key": -20})).await;
    assert_eq!(stage.room("key", |r| r["transport"]["key"] == -12).await["current"]["key"], -12);
    phone.send(json!({"type": "play"})).await;
    // 音高即時轉送，但不送回自己；遙控不能送
    stage.send(json!({"type": "pitch", "part": "a", "frames": [{"t_ms": 1.0, "midi": 60.0, "confidence": 1.0, "rms_db": -20.0}]})).await;
    assert_eq!(
        phone.until("pitch", |m| m["type"] == "pitch" && m["frames"][0]["midi"] == 60.0).await["member_id"],
        json!(stage.id)
    );
    phone.send(json!({"type": "pitch", "part": "a", "frames": []})).await;
    assert_eq!(phone.error().await, "forbidden");
    // 唱完：分數夾在範圍內、等級重算、記在歌手名下
    stage.send(json!({"type": "finished", "result": [result("song-0", "a", 250.0)]})).await;
    // 徽章在存檔後送出，早於成績畫面
    let b = phone.until("badge", |m| m["type"] == "badge_earned").await;
    assert_eq!((&b["badge"]["id"], &b["profile"]["id"]), (&json!("first_song"), &json!(pid)));
    assert!(b["badge"]["earned_at"].is_number());
    let m = phone.until("result", |m| m["type"] == "result").await;
    let perf = &m["performances"][0];
    assert_eq!(
        (
            &perf["profile_id"],
            &perf["score"]["total"],
            &perf["score"]["rank"],
            &perf["personal_best"],
            &perf["key"]
        ),
        (&json!(pid), &json!(100.0), &json!("sss_plus"), &json!(true), &json!(-12))
    );
    phone.room("result phase", |r| r["phase"] == "result").await;
    let r = phone.room("next song", |r| r["phase"] == "ready").await;
    assert_eq!(
        (&r["current"]["song"]["id"], &r["transport"]["position_ms"]),
        (&json!("song-1"), &json!(0.0))
    );
    // 次數、排行榜、個人統計
    assert_eq!(s.get("/songs/song-0", None).await.1["play_count"], 1);
    assert_eq!(s.get("/songs/song-0/leaderboard", None).await.1[0]["profile_id"], json!(pid));
    let st = s.get(&format!("/profiles/{pid}/stats"), Some(&t)).await.1;
    assert_eq!(
        (&st["songs_sung"], &st["streak_days"], &st["weekly"][11], &st["range"]["p10"]),
        (&json!(1), &json!(1), &json!(1), &json!(60.0))
    );
    phone.send(json!({"type": "skip"})).await;
    phone.room("idle", |r| r["phase"] == "idle" && r["current"].is_null()).await;
    phone.send(json!({"type": "skip"})).await;
    assert_eq!(phone.error().await, "not_found");
    s.stop().await;
}

#[tokio::test]
async fn guests_and_queue_rules() {
    let s = start(Opts {
        patch: json!({"party": {"autoplay": false, "max_per_person": 3, "fair_queue": true}}),
        ..Default::default()
    })
    .await;
    let (g1, _) = s.guest("G1").await;
    let (g2, _) = s.guest("G2").await;
    let (mt, _) = s.account("M", Role::Member).await;
    let mut a = s.ws_as(json!({"kind": "remote", "token": g1}), None, &[LAN]).await;
    let mut b = s.ws_as(json!({"kind": "remote", "token": g2}), None, &[LAN]).await;
    let mut m = s.ws_as(json!({"kind": "remote", "token": mt}), None, &[LAN]).await;
    for _ in 0..3 {
        a.send(Ws::enqueue("song-0")).await;
    }
    a.room("three", |r| r["queue"].as_array().unwrap().len() == 3).await;
    a.send(Ws::enqueue("song-0")).await;
    assert_eq!(a.error().await, "queue_limit");
    // 公平輪替：B 的第一首排在 A 的第二首之前
    b.send(Ws::enqueue("song-1")).await;
    let r = b.room("fair", |r| r["queue"].as_array().unwrap().len() == 4).await;
    let order: Vec<&str> = r["queue"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["requested_by"]["name"].as_str().unwrap())
        .collect();
    assert_eq!(order, ["G1", "G2", "G1", "G1"]);
    let first = r["queue"][0]["id"].clone();
    // 訪客不能動別人的歌、不能插播、不能調順序、不能改模式
    for bad in [
        json!({"type": "dequeue", "item_id": first}),
        json!({"type": "move_item", "item_id": first, "index": 3}),
        json!({"type": "enqueue", "song_id": "song-0", "key": null, "next": true, "singers": []}),
        json!({"type": "set_mode", "mode": "turns"}),
        json!({"type": "update_item", "item_id": first, "key": 2, "rate": null, "singers": null}),
    ] {
        b.send(bad.clone()).await;
        assert_eq!(b.error().await, "forbidden", "{bad}");
    }
    b.send(
        json!({"type": "enqueue", "song_id": "nope", "key": null, "next": false, "singers": []}),
    )
    .await;
    assert_eq!(b.error().await, "not_found");
    // 本人與成員可以
    a.send(
        json!({"type": "update_item", "item_id": first, "key": 2, "rate": 0.9, "singers": null}),
    )
    .await;
    a.room("updated", |r| r["queue"][0]["key"] == 2).await;
    m.send(json!({"type": "move_item", "item_id": first, "index": 3})).await;
    m.room("moved", |r| r["queue"][3]["id"] == first).await;
    m.send(json!({"type": "dequeue", "item_id": first})).await;
    m.room("removed", |r| r["queue"].as_array().unwrap().len() == 3).await;
    m.send(json!({"type": "enqueue", "song_id": "song-2", "key": 3, "next": true, "singers": []}))
        .await;
    m.room("next", |r| r["queue"][0]["song"]["id"] == "song-2" && r["queue"][0]["key"] == 3).await;
    // 訪客不能冒充舞台；沒有舞台時按播放會停在準備好的位置
    let fake = s.ws_as(json!({"kind": "stage", "token": g1}), None, &[LAN]).await;
    assert_eq!(fake.room["error"]["code"], "forbidden");
    m.send(json!({"type": "play"})).await;
    m.room("playing", |r| r["phase"] == "singing").await;
    b.send(json!({"type": "skip"})).await;
    assert_eq!(b.error().await, "forbidden");
    // 網際網路上的訪客要有房號
    let w = s.ws_as(json!({"kind": "remote", "token": g1}), None, &[WAN]).await;
    assert_eq!(w.room["error"]["code"], "room_code_required");
    s.stop().await;
}

#[tokio::test]
async fn reconnect_keeps_member_and_host_moves_on() {
    let s = start(Opts::default()).await;
    let (t1, _) = s.account("Host", Role::Member).await;
    let (t2, _) = s.account("Two", Role::Member).await;
    let (_, room) = s.post("/rooms", Some(&t1), json!({"name": "線上", "mode": "chain"})).await;
    let code = room["code"].as_str().unwrap();
    assert_eq!(code.len(), 6);
    let hello = |t: &str| json!({"kind": "singer", "room": code, "token": t});
    let mut b = s.ws_as(hello(&t2), Some("client-key-two"), &[]).await;
    let a = s.ws_as(hello(&t1), Some("client-key-one"), &[]).await;
    let (aid, bid) = (a.id.clone(), b.id.clone());
    b.room("creator is host", |r| r["host"] == json!(aid)).await;
    // 斷線重連：同一個 member_id，仍是主持人
    drop(a);
    b.room("offline", |r| {
        r["members"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["id"] == json!(aid) && m["connected"] == false)
    })
    .await;
    let mut a = s.ws_as(hello(&t1), Some("client-key-one"), &[]).await;
    assert_eq!((&a.id, &a.room["host"]), (&aid, &json!(aid)));
    // 沒有重連碼時，以帳號與類型認人
    drop(b);
    a.room("two offline", |r| {
        r["members"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["id"] == json!(bid) && m["connected"] == false)
    })
    .await;
    let mut b = s.ws(hello(&t2)).await;
    assert_eq!(b.id, bid);
    // 合唱接力的順序與延遲
    b.send(json!({"type": "set_member", "mic": null, "order": 0, "latency_ms": 80.0})).await;
    b.room("order", |r| {
        r["members"].as_array().unwrap().iter().any(|m| m["id"] == json!(bid) && m["order"] == 0)
    })
    .await;
    a.send(json!({"type": "set_member", "mic": null, "order": null, "latency_ms": 150.0})).await;
    a.room("latency", |r| {
        r["members"].as_array().unwrap().iter().any(|m| m["latency_ms"] == 150.0)
    })
    .await;
    let c = s.get(&format!("/rooms/{code}/chain"), None).await.1;
    assert_eq!(
        (&c[0]["member_id"], &c[0]["delay_ms"], &c[1]["delay_ms"]),
        (&json!(bid), &json!(0.0), &json!(150.0))
    );
    // WebRTC 交涉只轉送給指定的人
    a.send(json!({"type": "signal", "to": bid, "data": "offer"})).await;
    let m = b.until("signal", |m| m["type"] == "signal").await;
    assert_eq!((&m["from"], &m["data"]), (&json!(aid), &json!("offer")));
    a.send(json!({"type": "signal", "to": "nobody", "data": "x"})).await;
    assert_eq!(a.error().await, "not_found");
    // 兩個人都交成績才結算
    a.send(Ws::enqueue("song-0")).await;
    a.room("singing", |r| r["phase"] == "singing").await;
    a.send(json!({"type": "finished", "result": [result("song-0", "a", 90.0)]})).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(s.get(&format!("/rooms/{code}"), None).await.1["phase"], "singing");
    b.send(json!({"type": "finished", "result": [result("song-0", "b", 80.0)]})).await;
    let m = a.until("result", |m| m["type"] == "result").await;
    let who: Vec<_> =
        m["performances"].as_array().unwrap().iter().map(|p| p["profile_id"].clone()).collect();
    assert!(who.len() == 2 && who[0] != who[1] && who.iter().all(|w| w.is_string()));
    s.stop().await;
}

#[tokio::test]
async fn guest_becomes_member_and_keeps_results() {
    let s = start(Opts {
        patch: json!({"features": {"approve_accounts": false}}),
        ..Default::default()
    })
    .await;
    let (t, id) = s.guest("訪客").await;
    let mut p = result("song-0", "a", 91.0);
    p["profile_id"] = json!("someone-else");
    let (st, v) = s.post("/performances", Some(&t), p.clone()).await;
    assert_eq!((st.as_u16(), &v["profile_id"]), (201, &json!(id)));
    // 重送同一筆不會重複計算
    assert_eq!(s.post("/performances", Some(&t), p).await.0, 200);
    assert!(s.get("/songs/song-0/leaderboard", None).await.1.as_array().unwrap().is_empty());
    let (st, v) = s
        .post("/profiles", Some(&t), json!({"name": "新成員", "pin": "9999", "avatar": "preset:3"}))
        .await;
    assert_eq!(
        (
            st.as_u16(),
            &v["me"]["profile"]["id"],
            &v["me"]["profile"]["role"],
            &v["me"]["profile"]["avatar"]
        ),
        (201, &json!(id), &json!("member"), &json!("preset:3")),
        "{v}"
    );
    assert_eq!(s.get("/songs/song-0/leaderboard", None).await.1[0]["profile_id"], json!(id));
    let (_, list) = s.get(&format!("/profiles/{id}/performances"), v["token"].as_str()).await;
    let perf = list["items"][0]["id"].as_str().unwrap().to_string();
    assert_eq!(
        (list["total"].clone(), list["items"][0]["score"]["trace"].as_array().unwrap().len()),
        (json!(1), 0)
    );
    assert_eq!(
        s.get(&format!("/performances/{perf}"), Some(&t)).await.1["score"]["trace"]
            .as_array()
            .unwrap()
            .len(),
        1200
    );
    let b = s.get(&format!("/profiles/{id}/badges"), Some(&t)).await.1;
    let earned: Vec<_> = b
        .as_array()
        .unwrap()
        .iter()
        .filter(|b| !b["earned_at"].is_null())
        .map(|b| b["id"].as_str().unwrap())
        .collect();
    assert_eq!(earned, ["first_song", "score_90", "pitch_95"]);
    // 錄音：上傳、播放、別人不能聽
    s.agree(&t).await;
    let up = s
        .req(Method::PUT, &format!("/performances/{perf}/recording"))
        .bearer_auth(&t)
        .header("content-type", "audio/webm;codecs=opus")
        .body(vec![1u8; 5000]);
    assert_eq!(
        send(up).await.1["recording"],
        json!(format!("/api/v1/performances/{perf}/recording"))
    );
    assert_eq!(
        s.req(Method::GET, &format!("/performances/{perf}/recording"))
            .bearer_auth(&t)
            .send()
            .await
            .unwrap()
            .bytes()
            .await
            .unwrap()
            .len(),
        5000
    );
    let (x, _) = s.account("X", Role::Member).await;
    assert_eq!(s.get(&format!("/performances/{perf}/recording"), Some(&x)).await.0, 403);
    assert_eq!(
        s.call(Method::DELETE, &format!("/performances/{perf}"), Some(&x), Value::Null).await.0,
        403
    );
    assert_eq!(
        s.call(Method::DELETE, &format!("/performances/{perf}"), Some(&t), Value::Null).await.0,
        204
    );
    s.stop().await;
}

#[tokio::test]
async fn import_enqueues_when_playable_and_broadcasts() {
    let s =
        start(Opts { patch: json!({"party": {"autoplay": false}}), ..Default::default() }).await;
    let t = s.account("I", Role::Member).await.0;
    s.template();
    let mut w = s.ws(json!({"kind": "stage"})).await;
    let (_, job) = s.post("/imports", Some(&t), json!({"source": {"type": "url", "url": "https://www.bilibili.com/video/BV1"}, "title": "匯入測試", "artist": null, "lang": null, "keep_video": null, "lyrics": null, "enqueue_room": "local"})).await;
    w.until("job progress", |m| m["type"] == "job" && m["job"]["state"] == "running").await;
    let r = w.room("queued", |r| r["queue"].as_array().unwrap().len() == 1).await;
    assert_eq!(
        (&r["queue"][0]["song"]["title"], &r["queue"][0]["song"]["readiness"]["melody"]),
        (&json!("匯入測試"), &json!(false))
    );
    // 全部完成後，待唱清單內的歌曲資料也會更新
    // 房間狀態會合併成最新一份，和工作進度的先後順序不固定。
    let (mut ready, mut done) = (false, false);
    while !(ready && done) {
        let m = w
            .until("song updated and job done", |m| m["type"] == "job" || m["type"] == "room_state")
            .await;
        ready |= m["room"]["queue"][0]["song"]["readiness"]["melody"] == true;
        done |= m["job"]["state"] == "done";
        assert_ne!(m["job"]["state"], "failed", "{m}");
    }
    let id =
        s.get(&format!("/imports/{}", job["id"].as_str().unwrap()), Some(&t)).await.1["song_id"]
            .as_str()
            .unwrap()
            .to_string();
    assert_eq!(s.call(Method::DELETE, &format!("/songs/{id}"), Some(&t), Value::Null).await.0, 204);
    w.room("removed from queue", |r| r["queue"].as_array().unwrap().is_empty()).await;
    assert!(!s.dir.join("library").join(&id).exists());
    s.stop().await;
}

/// 只記錄收到哪些呼叫的音訊引擎。
struct Recorder {
    log: std::sync::Mutex<Vec<String>>,
    tx: tokio::sync::broadcast::Sender<AudioEvent>,
}
impl Recorder {
    fn add(&self, s: String) {
        self.log.lock().unwrap().push(s);
    }
    async fn wait(&self, s: &str) {
        for _ in 0..200 {
            if self.has(s) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("no {s}: {:?}", self.log.lock().unwrap());
    }
    fn has(&self, s: &str) -> bool {
        self.log.lock().unwrap().iter().any(|x| x == s)
    }
    fn count(&self, s: &str) -> usize {
        self.log.lock().unwrap().iter().filter(|x| x.starts_with(s)).count()
    }
}
#[async_trait::async_trait]
impl NativeAudio for Recorder {
    fn available(&self) -> bool {
        true
    }
    async fn devices(&self) -> SvcResult<Vec<AudioDevice>> {
        Ok(vec![])
    }
    async fn calibrate(&self, _: AudioSettings, _: Option<String>) -> SvcResult<Calibration> {
        Err(ApiError::new(ErrorCode::Internal, "unused"))
    }
    async fn configure(&self, _: &AudioSettings) -> SvcResult<()> {
        Ok(())
    }
    async fn load(&self, s: StageLoad) -> SvcResult<()> {
        self.add(format!("load {}", s.song.id));
        Ok(())
    }
    fn set_chart(&self, s: StageLoad) {
        self.add(format!("chart {} {}", s.song.id, s.chart.is_some_and(|c| !c.notes.is_empty())));
    }
    fn set_transport(&self, _: &Transport) {}
    fn set_mics(&self, _: &[MicConfig]) {
        self.add("mics".into());
    }
    fn set_mic_fx(&self, m: &str, f: &VoiceFx) {
        self.add(format!("fx {m} {}", f.reverb));
    }
    fn set_mic_gain(&self, m: &str, g: f32) {
        self.add(format!("gain {m} {g}"));
    }
    fn set_singers(&self, s: &[SingerSlot], _: Difficulty) {
        self.add(format!("singers {}", s[0].mic_id.as_deref().unwrap_or("-")));
    }
    fn stop(&self) {}
    fn subscribe(&self) -> tokio::sync::broadcast::Receiver<AudioEvent> {
        self.tx.subscribe()
    }
}
// 歌還在分析就先唱：音高算好時要交給正在播放的引擎，不然會一直是 0 分
#[tokio::test]
async fn a_melody_finished_while_singing_reaches_the_engine() {
    let audio = std::sync::Arc::new(Recorder {
        log: Default::default(),
        tx: tokio::sync::broadcast::channel(8).0,
    });
    let s = start(Opts { native: true, audio: Some(audio.clone()), ..Default::default() }).await;
    let (o, _) = s.owner().await;
    let file = s.dir.join("library/song-0/chart.json");
    let done = std::fs::read(&file).unwrap();
    let mut c: Value = serde_json::from_slice(&done).unwrap();
    c["notes"] = json!([]);
    std::fs::write(&file, serde_json::to_vec(&c).unwrap()).unwrap();
    let mut w = s.ws(json!({"kind": "stage", "token": o})).await;
    w.send(Ws::enqueue("song-0")).await;
    w.send(json!({"type": "play"})).await;
    w.room("singing", |r| r["phase"] == "singing").await;
    audio.wait("load song-0").await;
    std::fs::write(&file, &done).unwrap();
    assert_eq!(
        s.call(Method::PATCH, "/songs/song-0", Some(&o), json!({"artist": "changed"})).await.0,
        200
    );
    audio.wait("chart song-0 true").await;
    // 已經在評分的歌，改資料時不重來
    assert_eq!(
        s.call(Method::PATCH, "/songs/song-0", Some(&o), json!({"artist": "again"})).await.0,
        200
    );
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(audio.log.lock().unwrap().iter().filter(|x| x.starts_with("chart")).count(), 1);
    s.stop().await;
}
#[tokio::test]
async fn microphone_effects() {
    let audio = std::sync::Arc::new(Recorder {
        log: Default::default(),
        tx: tokio::sync::broadcast::channel(8).0,
    });
    let s = start(Opts { native: true, audio: Some(audio.clone()), ..Default::default() }).await;
    let (owner, _) = s.owner().await;
    let (member, mid) = s.account("Singer", Role::Member).await;
    let (guest, gid) = s.account("Guest", Role::Guest).await;
    let fx = |reverb: f32| json!({"preset": "custom", "reverb": reverb, "echo_feedback": 9.0});
    let set = |v: f32| json!({"type": "set_mic_fx", "mic_id": "mic-1", "fx": fx(v)});
    let close = |v: &Value, want: f64| (v.as_f64().unwrap() - want).abs() < 1e-5;
    let mut o = s.ws(json!({"kind": "remote", "token": owner})).await;
    let mut m = s.ws(json!({"kind": "remote", "token": member})).await;
    let mut g = s.ws(json!({"kind": "remote", "token": guest})).await;

    // 權限：訪客只能調自己手上的麥克風
    g.send(set(0.9)).await;
    assert_eq!(g.until("denied", |m| m["type"] == "error").await["error"]["code"], "forbidden");
    o.send(json!({"type": "set_mic_fx", "mic_id": "nope", "fx": fx(0.1)})).await;
    assert_eq!(
        o.until("unknown mic", |m| m["type"] == "error").await["error"]["code"],
        "not_found"
    );
    g.send(json!({"type": "assign_mic", "mic_id": "mic-1", "profile_id": gid})).await;
    g.send(set(0.5)).await;
    let r = o.room("guest changed own mic", |r| close(&r["mics"][0]["fx"]["reverb"], 0.5)).await;
    assert!(close(&r["mics"][0]["fx"]["echo_feedback"], 0.85), "values are limited");
    g.send(json!({"type": "set_mic_gain", "mic_id": "mic-1", "gain_db": 99.0})).await;
    o.room("gain is limited", |r| r["mics"][0]["gain_db"] == 24.0).await;
    g.send(json!({"type": "assign_mic", "mic_id": "mic-1", "profile_id": null})).await;
    // 麥克風本身的設定會存檔
    let v = s.get("/settings", Some(&owner)).await.1;
    assert!(
        close(&v["audio"]["mics"][0]["fx"]["reverb"], 0.5)
            && v["audio"]["mics"][0]["gain_db"] == 24.0,
        "{v}"
    );

    // 登入者唱歌時套用自己的效果，唱完還原
    let (st, me) =
        s.call(Method::PATCH, "/me", Some(&member), json!({"singer": {"fx": fx(0.7)}})).await;
    assert_eq!(st, 200, "{me}");
    assert!(close(&me["singer"]["fx"]["echo_feedback"], 0.85));
    m.send(json!({"type": "enqueue", "song_id": "song-0", "key": null, "next": false, "singers": [{"part": "a", "profile": s.get("/me", Some(&member)).await.1["profile"], "mic_id": "mic-1", "member_id": null}]})).await;
    m.send(json!({"type": "play"})).await;
    o.room("own effect while singing", |r| {
        r["phase"] == "singing" && close(&r["mics"][0]["fx"]["reverb"], 0.7)
    })
    .await;
    // 唱歌時自己調整：記在個人設定，不動麥克風設定
    m.send(set(0.8)).await;
    o.room("singer changed it", |r| close(&r["mics"][0]["fx"]["reverb"], 0.8)).await;
    assert!(close(&s.get("/me", Some(&member)).await.1["singer"]["fx"]["reverb"], 0.8));
    // 別人調整：只到這首歌結束
    o.send(set(0.2)).await;
    o.room("host changed it", |r| close(&r["mics"][0]["fx"]["reverb"], 0.2)).await;
    assert!(close(&s.get("/me", Some(&member)).await.1["singer"]["fx"]["reverb"], 0.8));
    // 改其他設定不會蓋掉正在用的效果
    assert_eq!(
        s.call(Method::PATCH, "/settings", Some(&owner), json!({"audio": {"master": 0.5}})).await.0,
        200
    );
    s.call(Method::PATCH, "/me", Some(&member), json!({"singer": {"fx": fx(0.6)}})).await;
    let r = o
        .room("changed from the profile page", |r| close(&r["mics"][0]["fx"]["reverb"], 0.6))
        .await;
    assert_eq!(r["phase"], "singing");
    o.send(json!({"type": "assign_mic", "mic_id": "mic-2", "profile_id": mid})).await;
    o.room("effect moves with the singer", |r| {
        close(&r["mics"][0]["fx"]["reverb"], 0.5) && close(&r["mics"][1]["fx"]["reverb"], 0.6)
    })
    .await;
    o.send(json!({"type": "skip"})).await;
    o.room("restored", |r| r["current"].is_null() && !close(&r["mics"][1]["fx"]["reverb"], 0.6))
        .await;
    let v = s.get("/settings", Some(&owner)).await.1;
    assert!(
        close(&v["audio"]["mics"][0]["fx"]["reverb"], 0.5)
            && !close(&v["audio"]["mics"][1]["fx"]["reverb"], 0.6),
        "{v}"
    );

    // 引擎只收到效果變更，沒有重開裝置；連續變更時中間值可能略過
    for x in [
        "fx mic-1 0.5",
        "gain mic-1 24",
        "load song-0",
        "fx mic-1 0.2",
        "fx mic-2 0.6",
        "singers mic-2",
    ] {
        assert!(audio.has(x), "{x}: {:?}", audio.log.lock().unwrap());
    }
    assert!(audio.count("mics") == 0, "{:?}", audio.log.lock().unwrap());
    s.stop().await;
}

#[tokio::test]
async fn queue_commands_undo_and_permissions() {
    let s = start(Opts {
        patch: json!({"party": {"autoplay": false, "allow_duplicates": false}}),
        ..Default::default()
    })
    .await;
    let (owner, _) = s.owner().await;
    let (guest, _) = s.account("Guest", Role::Guest).await;
    let mut o = s.ws(json!({"kind": "stage", "token": owner})).await;
    let mut g = s.ws(json!({"kind": "remote", "token": guest})).await;
    let ids = |r: &Value| {
        r["queue"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["song"]["id"].as_str().unwrap()[5..].to_string())
            .collect::<String>()
    };
    async fn code(w: &mut Ws, m: Value) -> Value {
        w.send(m).await;
        w.until("error", |m| m["type"] == "error").await["error"]["code"].clone()
    }
    for i in ["song-0", "song-1", "song-2"] {
        g.send(Ws::enqueue(i)).await;
    }
    let r = o.room("three songs", |r| ids(r) == "012" && r["can_undo"] == false).await;
    let item = |i: usize| r["queue"][i]["id"].clone();
    assert_eq!(code(&mut g, Ws::enqueue("song-0")).await, "queue_duplicate");
    // 訪客預設不能插播、排序、清空、洗牌、鎖定
    let mut next = Ws::enqueue("song-0");
    next["next"] = json!(true);
    for m in [
        json!({"type": "play_now", "item_id": item(1)}),
        json!({"type": "move_item", "item_id": item(1), "index": 0}),
        json!({"type": "clear_queue"}),
        json!({"type": "shuffle_queue"}),
        json!({"type": "lock_queue", "on": true}),
    ] {
        assert_eq!(code(&mut g, m.clone()).await, "forbidden", "{m}");
    }
    s.call(
        Method::PATCH,
        "/settings",
        Some(&owner),
        json!({"party": {"guests_can_reorder": true}}),
    )
    .await;
    g.room("party rules reach every client", |r| {
        r["party"]["can_reorder"] == "everyone" && r["party"]["allow_duplicates"] == false
    })
    .await;
    g.send(json!({"type": "move_item", "item_id": item(2), "index": 0})).await;
    o.room("guest may reorder now", |r| ids(r) == "201" && r["can_undo"] == true).await;
    g.send(json!({"type": "dequeue", "item_id": item(0)})).await;
    o.room("removed", |r| ids(r) == "21").await;
    o.send(json!({"type": "clear_queue"})).await;
    o.room("cleared", |r| ids(r).is_empty()).await;
    // 復原到刪除之前；中途新點的歌留在最後
    o.send(Ws::enqueue("song-0")).await;
    o.room("added after clearing", |r| ids(r) == "0").await;
    assert_eq!(
        code(&mut g, json!({"type": "undo_queue"})).await,
        "forbidden",
        "only the person who did it, or a host"
    );
    o.send(json!({"type": "undo_queue"})).await;
    o.room("clear undone", |r| ids(r) == "210").await;
    g.send(json!({"type": "undo_queue"})).await;
    o.room("removal undone", |r| ids(r) == "2010").await;
    g.send(json!({"type": "undo_queue"})).await;
    o.room("move undone", |r| ids(r) == "0120" && r["can_undo"] == false).await;
    assert_eq!(code(&mut o, json!({"type": "undo_queue"})).await, "not_found");
    // 立即播放
    o.send(
        json!({"type": "update_item", "item_id": item(1), "key": 2, "rate": null, "singers": null}),
    )
    .await;
    o.send(json!({"type": "play_now", "item_id": item(1)})).await;
    let r = o.room("plays at once", |r| r["phase"] == "singing" && ids(r) == "020").await;
    assert_eq!(
        (&r["current"]["song"]["id"], &r["transport"]["key"]),
        (&json!("song-1"), &json!(2))
    );
    o.send(json!({"type": "play_now", "item_id": item(2)})).await;
    let r = o.room("replaces the current song", |r| r["current"]["song"]["id"] == "song-2").await;
    assert_eq!(
        (&r["history"][0]["item"]["id"], &r["history"][0]["skipped"]),
        (&item(1), &json!(true))
    );
    o.send(json!({"type": "lock_queue", "on": true})).await;
    o.room("locked", |r| r["queue_locked"] == true).await;
    assert_eq!(code(&mut g, Ws::enqueue("song-1")).await, "queue_locked");
    // 還沒重新整理的頁面送出已移除的操作或欄位：不回錯誤，其他部分照常。沒有錯誤訊息時，下一則 pong 會先到
    for m in [
        json!({"type": "set_chorus_only", "on": true}),
        json!({"type": "update_item", "item_id": item(0), "key": 3, "rate": null, "chorus_only": true, "singers": null}),
    ] {
        o.send(m.clone()).await;
        o.send(json!({"type": "ping", "t": 1.0})).await;
        assert_eq!(
            o.until("answer", |x| x["type"] == "error" || x["type"] == "pong").await["type"],
            "pong",
            "{m}"
        );
    }
    // 還不能播放的歌
    let p = s.dir.join("library/song-0/song.json");
    let mut v: Value = serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
    v["readiness"]["playable"] = json!(false);
    std::fs::write(&p, v.to_string()).unwrap();
    kara_server::library::reindex(&s.app().db, &s.dir.join("library"), "song-0").await.unwrap();
    assert_eq!(code(&mut o, Ws::enqueue("song-0")).await, "song_not_ready");
    o.send(json!({"type": "shuffle_queue"})).await;
    o.room("shuffled", |r| r["can_undo"] == true && r["queue"].as_array().unwrap().len() == 2)
        .await;
    s.stop().await;
}

#[tokio::test]
async fn calibration_is_stored_only_for_the_devices_in_use() {
    let s = start(Opts { native: true, ..Default::default() }).await;
    let (owner, _) = s.owner().await;
    let stored =
        async || s.get("/settings", Some(&owner)).await.1["audio"]["round_trip_ms"].clone();
    let (st, r) = s
        .post("/audio/calibrate", Some(&owner), json!({"output_device": "some-other-device"}))
        .await;
    assert_eq!((st.as_u16(), r["round_trip_ms"].as_f64()), (200, Some(41.5)));
    assert!(stored().await.is_null());
    assert_eq!(s.post("/audio/calibrate", Some(&owner), json!({})).await.0, 200);
    assert_eq!(stored().await, 41.5);
    s.stop().await;
}

#[tokio::test]
async fn native_audio_drives_the_stage() {
    let s = start(Opts {
        native: true,
        patch: json!({"party": {"show_result_ms": 60000}}),
        ..Default::default()
    })
    .await;
    assert_eq!(s.get("/info", None).await.1["native_audio"], true);
    let mut w = s.ws(json!({"kind": "stage"})).await;
    w.send(Ws::enqueue("song-0")).await;
    w.send(json!({"type": "play"})).await;
    w.room("singing", |r| r["phase"] == "singing").await;
    let ms = s.get("/songs/song-0", None).await.1["duration_ms"].as_f64().unwrap();
    w.send(json!({"type": "seek", "position_ms": ms - 6000.0})).await;
    w.until("pitch from engine", |m| {
        m["type"] == "pitch" && m["frames"][0]["t_ms"].as_f64().unwrap() > ms - 6500.0
    })
    .await;
    // 介面回報的位置與成績都不採用，以引擎為準
    w.send(json!({"type": "position", "position_ms": 10.0, "playing": true})).await;
    w.until("live from engine", |m| m["type"] == "live").await;
    let m = w.until("result from engine", |m| m["type"] == "result").await;
    assert_eq!(m["performances"].as_array().unwrap().len(), 1);
    assert_eq!(
        w.room("result", |r| r["phase"] == "result").await["current"]["song"]["id"],
        "song-0"
    );
    s.stop().await;
}

#[tokio::test]
async fn queue_survives_restart_and_ports_change_live() {
    let s =
        start(Opts { patch: json!({"party": {"autoplay": false}}), ..Default::default() }).await;
    let (t, _) = s.owner().await;
    let mut w = s.ws(json!({"kind": "stage"})).await;
    w.send(Ws::enqueue("song-1")).await;
    let code =
        w.room("queued", |r| r["queue"].as_array().unwrap().len() == 1).await["code"].clone();
    // 登出後，同一個憑證的連線立即中斷
    let mut mine = s.ws(json!({"kind": "remote", "token": t})).await;
    s.post("/auth/logout", Some(&t), json!({})).await;
    while !mine.next().await.is_null() {}
    let dir = s.pause().await;
    while !w.next().await.is_null() {}
    let s = start(Opts { dir: Some(dir), ..Default::default() }).await;
    let r = s.get("/rooms/local", None).await.1;
    assert_eq!(
        (&r["code"], &r["queue"][0]["song"]["id"], &r["members"]),
        (&code, &json!("song-1"), &json!([]))
    );
    // 唱到一半重新啟動：同一首從頭、暫停；演唱紀錄還在
    let mut w = s.ws(json!({"kind": "stage"})).await;
    w.send(Ws::enqueue("song-0")).await;
    w.send(Ws::enqueue("song-2")).await;
    w.send(json!({"type": "play"})).await;
    w.send(json!({"type": "skip"})).await;
    w.send(json!({"type": "play"})).await;
    w.send(json!({"type": "lock_queue", "on": true})).await;
    w.room("second song", |r| {
        r["phase"] == "singing"
            && r["current"]["song"]["id"] == "song-0"
            && r["queue_locked"] == true
    })
    .await;
    let s = start(Opts { dir: Some(s.pause().await), ..Default::default() }).await;
    let mut w = s.ws(json!({"kind": "stage"})).await;
    tokio::time::sleep(Duration::from_millis(4500)).await;
    let r = s.get("/rooms/local", None).await.1;
    assert_eq!(
        (&r["phase"], &r["transport"]["playing"], &r["transport"]["position_ms"]),
        (&json!("ready"), &json!(false), &json!(0.0))
    );
    assert_eq!(
        (&r["current"]["song"]["id"], &r["queue"][0]["song"]["id"], &r["queue_locked"]),
        (&json!("song-0"), &json!("song-2"), &json!(true))
    );
    assert_eq!(
        (&r["history"][0]["item"]["song"]["id"], &r["history"][0]["skipped"]),
        (&json!("song-1"), &json!(true))
    );
    w.send(json!({"type": "play"})).await;
    w.room("continues", |r| r["phase"] == "singing").await;
    s.stop().await;
}

/// 50 個用戶端，其中一個完全不讀取：其他人不能被拖慢，也不能漏掉最終狀態。
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn fifty_clients_with_one_stalled() {
    let s =
        start(Opts { patch: json!({"party": {"autoplay": false}}), ..Default::default() }).await;
    let mut stage = s.ws(json!({"kind": "stage"})).await;
    let stalled = s.ws(json!({"kind": "viewer", "name": "slow"})).await;
    let mut clients = vec![];
    for i in 0..48 {
        clients.push(s.ws(json!({"kind": "remote", "name": format!("c{i}")})).await);
    }
    let readers: Vec<_> = clients
        .into_iter()
        .map(|mut c| {
            tokio::spawn(async move {
                let (mut pitch, mut worst) = (0, 0f64);
                loop {
                    let m = c.next().await;
                    match m["type"].as_str() {
                        Some("pitch") => {
                            pitch += 1;
                            worst = worst.max(now_ms() - m["frames"][0]["t_ms"].as_f64().unwrap());
                        }
                        Some("room_state")
                            if m["room"]["queue"].as_array().unwrap().len() == 20 =>
                        {
                            return (pitch, worst);
                        }
                        None => panic!("disconnected"),
                        _ => {}
                    }
                }
            })
        })
        .collect();
    let begin = Instant::now();
    for i in 0..300 {
        let frames: Vec<Value> = (0..5)
            .map(|_| json!({"t_ms": now_ms(), "midi": 60.0, "confidence": 1.0, "rms_db": -20.0}))
            .collect();
        stage.send(json!({"type": "pitch", "part": "a", "frames": frames})).await;
        if i % 15 == 0 {
            stage.send(Ws::enqueue("song-0")).await;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let mut worst = 0f64;
    for r in readers {
        let (n, w) = tokio::time::timeout(Duration::from_secs(20), r)
            .await
            .expect("client finished")
            .unwrap();
        assert!(n >= 200, "only {n} pitch messages arrived");
        worst = worst.max(w);
    }
    println!("50 clients: {:?}, worst pitch latency {worst:.1} ms", begin.elapsed());
    assert!(worst < 1000.0, "pitch latency {worst} ms");
    let (st, r) = s.get("/rooms/local", None).await;
    assert_eq!((st.as_u16(), r["members"].as_array().unwrap().len()), (200, 50));
    drop(stalled);
    s.stop().await;
}

/// 單房間模式：打開時關閉線上房間，之後不能再開；主機的房間不受影響。
#[tokio::test]
async fn single_room_mode_closes_the_online_rooms() {
    let s = start(Opts::default()).await;
    let (o, _) = s.owner().await;
    let (_, [a, ..], [mut w, ..]) = online(&s).await;
    let mut local = s.ws(json!({"kind": "stage"})).await;
    s.call(Method::PATCH, "/settings", Some(&o), json!({"features": {"online_rooms": false}}))
        .await;
    assert_eq!(close_code(&mut w).await, 4410);
    assert_eq!(
        s.post("/rooms", Some(&a), json!({"name": "再一間"})).await.1["code"],
        "feature_disabled"
    );
    assert_eq!(s.get("/rooms", Some(&a)).await.1.as_array().unwrap().len(), 1);
    local.send(json!({"type": "ping", "t": 1.0})).await;
    local.until("still here", |m| m["type"] == "pong").await;
    s.stop().await;
}
/// 人進了線上房間，主機的房間還在播：不必換房間也能暫停。
#[tokio::test]
async fn the_local_room_can_be_paused_from_another_room() {
    let s = start(Opts::default()).await;
    let (a, _) = s.account("A", Role::Member).await;
    let (g, _) = s.guest("G").await;
    let (o, _) = s.owner().await;
    let mut stage = s.ws(json!({"kind": "stage"})).await;
    let mut phone = s.ws_as(json!({"kind": "remote", "token": a}), None, &[LAN]).await;
    phone.send(Ws::enqueue("song-0")).await;
    stage.room("singing", |r| r["phase"] == "singing" && r["transport"]["playing"] == true).await;
    let code = s.post("/rooms", Some(&a), json!({"name": "線上"})).await.1["code"]
        .as_str()
        .unwrap()
        .to_string();
    let mut away = s
        .ws_as(json!({"kind": "remote", "room": code, "token": a}), Some("client-away-1"), &[LAN])
        .await;
    // 主機以外的人照派對規則，自己點的歌一律可以。
    s.call(Method::PATCH, "/settings", Some(&o), json!({"party": {"can_control": "owner"}})).await;
    let from = |t: String| {
        let r = s
            .req(Method::POST, "/rooms/local/pause")
            .header("x-forwarded-for", LAN.1)
            .bearer_auth(t)
            .json(&json!({}));
        async move { r.send().await.unwrap().status().as_u16() }
    };
    assert_eq!(from(g).await, 403);
    assert_eq!(s.get("/rooms/local", None).await.1["transport"]["playing"], true);
    assert_eq!(from(a.clone()).await, 204);
    stage.until("pause", |m| m["type"] == "transport" && m["transport"]["playing"] == false).await;
    // 每個房間都知道主機什麼時候在出聲。
    away.until("host stops", |m| m["type"] == "host_playing" && m["playing"] == false).await;
    assert_eq!(s.post(&format!("/rooms/{code}/pause"), Some(&a), json!({})).await.0, 403);
    s.stop().await;
}

const TURN: &str = "turn:turn.example:3478";
/// 線上房間：主持人與兩位成員，另有擁有者。
async fn online(s: &Server) -> (String, [String; 3], [Ws; 3]) {
    let (a, _) = s.account("Host", Role::Member).await;
    let (b, _) = s.account("B", Role::Member).await;
    let (c, _) = s.guest("C").await;
    let code = s.post("/rooms", Some(&a), json!({"name": "線上", "mode": "chain"})).await.1["code"]
        .as_str()
        .unwrap()
        .to_string();
    let mut w = vec![];
    for (t, k) in [(&a, "client-host-1"), (&b, "client-member-b"), (&c, "client-guest-c")] {
        w.push(s.ws_as(json!({"kind": "remote", "room": code, "token": t}), Some(k), &[LAN]).await);
    }
    let w: [Ws; 3] = w.try_into().ok().unwrap();
    for x in &w {
        assert!(!x.id.is_empty(), "{}", x.room);
    }
    (code, [a, b, c], w)
}
fn set(member: Option<&str>, mic: Option<bool>, order: Option<i32>) -> Value {
    json!({"type": "set_member", "member_id": member, "mic": mic, "order": order, "latency_ms": null})
}
/// 讀到關閉為止，回傳關閉碼。
async fn close_code(w: &mut Ws) -> u16 {
    use futures_util::StreamExt;
    use tokio_tungstenite::tungstenite::Message;
    loop {
        match tokio::time::timeout(Duration::from_secs(5), w.s.next()).await.unwrap() {
            Some(Ok(Message::Close(Some(f)))) => return f.code.into(),
            Some(Ok(_)) => {}
            x => panic!("no close frame: {x:?}"),
        }
    }
}

#[tokio::test]
async fn the_host_manages_members_of_an_online_room() {
    let s = start(Opts { patch: json!({"features": {"online_rooms": true}, "network": {"ice_servers": [{"urls": ["stun:stun.example:3478"]}, {"urls": [TURN], "username": "u", "credential": "secret"}]}}), ..Default::default() }).await;
    let (code, [_, b, _], [mut host, mut mb, mut guest]) = online(&s).await;
    let mic = |r: &Value, id: &str| {
        r["members"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["id"] == json!(id))
            .map(|m| m["mic"].clone())
    };
    // 自己開麥克風；主持人可以關，不能替別人開
    mb.send(set(None, Some(true), None)).await;
    let bid = mb.id.clone();
    host.room("mic on", |r| mic(r, &bid) == Some(json!(true))).await;
    guest.send(set(Some(&bid), Some(false), None)).await;
    assert_eq!(guest.error().await, "forbidden");
    host.send(set(Some(&bid), Some(false), None)).await;
    mb.room("muted", |r| mic(r, &bid) == Some(json!(false))).await;
    host.send(set(Some(&bid), Some(true), None)).await;
    assert_eq!(host.error().await, "forbidden");
    host.send(set(Some("nobody"), Some(false), None)).await;
    assert_eq!(host.error().await, "not_found");
    // 移出：收到原因，五分鐘內不能再進來，其他人不受影響
    guest.send(json!({"type": "remove_member", "member_id": bid})).await;
    assert_eq!(guest.error().await, "forbidden");
    let hid = host.id.clone();
    host.send(json!({"type": "remove_member", "member_id": hid})).await;
    assert_eq!(host.error().await, "invalid_input");
    host.send(json!({"type": "remove_member", "member_id": bid})).await;
    assert_eq!(mb.error().await, "removed_from_room");
    assert_eq!(close_code(&mut mb).await, 4403);
    host.room("gone", |r| mic(r, &bid).is_none()).await;
    for k in ["client-member-b", "another-device"] {
        assert_eq!(
            s.ws_as(json!({"kind": "remote", "room": code, "token": b}), Some(k), &[LAN])
                .await
                .room["error"]["code"],
            "removed_from_room"
        );
    }
    // 關閉房間
    guest.send(json!({"type": "close_room"})).await;
    assert_eq!(guest.error().await, "forbidden");
    host.send(json!({"type": "close_room"})).await;
    assert_eq!(guest.error().await, "room_closed");
    assert_eq!(close_code(&mut guest).await, 4410);
    assert_eq!(
        s.ws_as(json!({"kind": "remote", "room": code, "token": b}), None, &[LAN]).await.room["error"]
            ["code"],
        "not_found"
    );
    // 本機房間不能關
    let (o, _) = s.owner().await;
    let mut l = s.ws(json!({"kind": "stage", "token": o})).await;
    l.send(json!({"type": "close_room"})).await;
    assert_eq!(l.error().await, "forbidden");
    s.stop().await;
}

#[tokio::test]
async fn turn_credentials_reach_only_signed_in_members() {
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::{Message, client::IntoClientRequest};
    let s = start(Opts { patch: json!({"features": {"online_rooms": true}, "network": {"ice_servers": [{"urls": ["stun:stun.example:3478"]}, {"urls": [TURN], "username": "u", "credential": "secret"}]}}), ..Default::default() }).await;
    let (o, _) = s.owner().await;
    let code = s.post("/rooms", Some(&o), json!({"name": "線上", "mode": "chain"})).await.1["code"]
        .as_str()
        .unwrap()
        .to_string();
    let welcome = async |room: Value, token: Value| {
        let mut r = format!("ws://localhost:{}/api/v1/ws", s.port).into_client_request().unwrap();
        r.headers_mut().insert(LAN.0, LAN.1.parse().unwrap());
        let (mut w, _) = tokio_tungstenite::connect_async(r).await.unwrap();
        w.send(Message::text(
            json!({"type": "hello", "kind": "remote", "room": room, "token": token, "name": "x"})
                .to_string(),
        ))
        .await
        .unwrap();
        let m = w.next().await.unwrap().unwrap().into_text().unwrap().to_string();
        assert!(m.contains("welcome"), "{m}");
        m
    };
    assert!(welcome(json!(code), json!(o)).await.contains("secret"));
    assert_eq!(
        s.ws_as(json!({"kind": "remote", "room": code}), None, &[LAN]).await.room["error"]["code"],
        "unauthorized"
    );
    for m in [welcome(Value::Null, json!(o)).await, s.get("/info", None).await.1.to_string()] {
        assert!(
            !m.contains("secret") && !m.contains(TURN) && m.contains("stun:stun.example"),
            "{m}"
        );
    }
    // 網址與帳號密碼要完整
    for bad in [json!([{"urls": ["https://x"]}]), json!([{"urls": [TURN]}]), json!([{"urls": []}])]
    {
        assert_eq!(
            s.call(Method::PATCH, "/settings", Some(&o), json!({"network": {"ice_servers": bad}}))
                .await
                .0,
            400
        );
    }
    // 每人開房的上限有自己的代碼
    for i in 1..5 {
        assert_eq!(
            s.post("/rooms", Some(&o), json!({"name": format!("r{i}"), "mode": "chain"})).await.0,
            201
        );
    }
    let r = s.post("/rooms", Some(&o), json!({"name": "r6", "mode": "chain"})).await;
    assert_eq!((r.0.as_u16(), &r.1["code"]), (409, &json!("room_limit")));
    s.stop().await;
}

#[tokio::test]
async fn a_phone_can_become_a_microphone() {
    let s =
        start(Opts { patch: json!({"party": {"autoplay": false}}), ..Default::default() }).await;
    let (t, pid) = s.account("A", Role::Member).await;
    let mut stage = s.ws(json!({"kind": "stage"})).await;
    let key = "phone-client-key-1";
    let mut phone = s.ws_as(json!({"kind": "remote", "token": t}), Some(key), &[LAN]).await;
    let app = s.app().clone();
    assert!(app.phone_mic_member("some-other-key").is_none());
    let m = app.phone_mic_member(key).unwrap();
    assert_eq!(
        (&m.member_id, m.profile_id.as_deref(), m.name.as_str()),
        (&phone.id, Some(pid.as_str()), "A")
    );
    phone.send(Ws::enqueue("song-0")).await;
    stage.room("queued", |r| r["queue"].as_array().unwrap().len() == 1).await;
    phone.send(json!({"type": "play"})).await;
    stage.room("current", |r| r["current"].is_object()).await;
    let mic = app.attach_phone_mic(&m.member_id).unwrap();
    assert_eq!(
        (mic.id.as_str(), mic.device_id.as_str(), mic.profile_id.as_deref()),
        (format!("phone-{}", m.member_id).as_str(), "external", Some(pid.as_str()))
    );
    assert_eq!(app.attach_phone_mic(&m.member_id).unwrap().id, mic.id);
    let id = mic.id.clone();
    stage.room("uses the phone", |r| r["current"]["singers"][0]["mic_id"] == json!(id)).await;
    // 不寫進設定；改設定後仍在房間裡
    let (o, _) = s.owner().await;
    let v = s
        .call(Method::PATCH, "/settings", Some(&o), json!({"party": {"show_result_ms": 4000}}))
        .await
        .1;
    assert!(!v["audio"]["mics"].to_string().contains("external"));
    app.sync_rooms();
    // 主持人（舞台）可以靜音；本人只能切換喇叭，瀏覽器播放時沒有喇叭可切
    let set = |sp: Option<bool>, mu: Option<bool>| json!({"type": "set_phone_mic", "mic_id": id, "speaker": sp, "muted": mu});
    let (g, _) = s.guest("G").await;
    let mut other = s.ws(json!({"kind": "remote", "token": g})).await;
    for x in [set(Some(true), None), set(None, Some(true))] {
        other.send(x).await;
        assert_eq!(other.error().await, "forbidden");
    }
    phone.send(set(Some(true), None)).await;
    assert_eq!(phone.error().await, "feature_disabled");
    stage.send(set(None, Some(true))).await;
    let muted = |r: &Value| {
        (
            r["phone_mics"][0]["muted"].clone(),
            r["mics"]
                .as_array()
                .unwrap()
                .iter()
                .find(|x| x["id"] == json!(id))
                .map(|x| x["enabled"].clone()),
        )
    };
    stage.room("muted", |r| muted(r) == (json!(true), Some(json!(false)))).await;
    app.report_phone_mic(&m.member_id, 42.0, true);
    stage
        .room("quality", |r| {
            (&r["phone_mics"][0]["latency_ms"], &r["phone_mics"][0]["weak"])
                == (&json!(42.0), &json!(true))
        })
        .await;
    // 重新接上仍是靜音
    app.detach_phone_mic(&m.member_id);
    assert!(!app.attach_phone_mic(&m.member_id).unwrap().enabled);
    stage.send(set(None, Some(false))).await;
    stage.room("unmuted", |r| muted(r) == (json!(false), Some(json!(true)))).await;
    let has = || app.rooms.local().lock().room.mics.iter().filter(|x| x.id == mic.id).count();
    assert_eq!(has(), 1);
    app.detach_phone_mic(&m.member_id);
    assert_eq!(has(), 0);
    stage
        .room("back to a real microphone", |r| r["current"]["singers"][0]["mic_id"] != json!(id))
        .await;
    assert!(app.attach_phone_mic("nobody").is_err());
    drop(phone);
    for _ in 0..100 {
        if app.phone_mic_member(key).is_none() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(app.phone_mic_member(key).is_none(), "disconnected phones are not microphones");
    drop(app);
    s.stop().await;
}

/// 正在抑制嘯叫的麥克風顯示在房間裡；關閉功能或移除麥克風後不會殘留。
#[tokio::test]
async fn feedback_state_follows_the_microphones() {
    let audio = std::sync::Arc::new(Recorder {
        log: Default::default(),
        tx: tokio::sync::broadcast::channel(8).0,
    });
    let s = start(Opts { native: true, audio: Some(audio.clone()), ..Default::default() }).await;
    let (owner, _) = s.owner().await;
    let mut o = s.ws(json!({"kind": "remote", "token": owner})).await;
    let mic = o.room["mics"][0]["id"].as_str().unwrap().to_string();
    let hear = |active| {
        let _ = audio.tx.send(AudioEvent::Feedback {
            mic_id: mic.clone(),
            active,
            hz: 2500.0,
            reduced_db: 12.0,
        });
    };
    let on = |r: &Value| r["feedback"]["active"] == json!([mic]);
    let off = |r: &Value| r["feedback"]["active"] == json!([]);
    hear(true);
    o.room("howling", on).await;
    hear(false);
    o.room("stopped", off).await;
    hear(true);
    o.room("howling again", on).await;
    o.send(json!({"type": "set_feedback_guard", "on": false})).await;
    o.room("switched off", |r| off(r) && r["feedback"]["setting"] == false).await;
    o.send(json!({"type": "set_feedback_guard", "on": null})).await;
    o.room("automatic", |r| r["feedback"]["setting"].is_null()).await;
    hear(true);
    o.room("howling once more", on).await;
    assert_eq!(
        s.call(Method::PATCH, "/settings", Some(&owner), json!({"audio": {"mics": []}})).await.0,
        200
    );
    o.room("microphone removed", |r| off(r) && r["mics"] == json!([])).await;
    s.stop().await;
}

/// 日式包廂的接法：每人一支、所有人一支、手機收現場聲音、完全不收音。
#[tokio::test]
async fn microphones_of_an_amplifier() {
    let audio = std::sync::Arc::new(Recorder {
        log: Default::default(),
        tx: tokio::sync::broadcast::channel(8).0,
    });
    let s = start(Opts {
        native: true,
        audio: Some(audio.clone()),
        patch: json!({"party": {"autoplay": false, "show_result_ms": 60000}}),
        ..Default::default()
    })
    .await;
    let app = s.app().clone();
    let (o, _) = s.owner().await;
    let (a, pa) = s.account("A", Role::Member).await;
    let (b, pb) = s.account("B", Role::Member).await;
    let mut stage = s.ws(json!({"kind": "stage", "token": o})).await;
    let one = s.ws(json!({"kind": "remote", "token": a})).await;
    let two = s.ws(json!({"kind": "remote", "token": b})).await;
    let wire =
        async |v: Value| assert_eq!(s.call(Method::PATCH, "/settings", Some(&o), v).await.0, 200);
    // 用某支手機校正：只限擁有者，而且要在房間裡
    assert_eq!(s.post("/audio/calibrate", Some(&a), json!({"mic_id": "mic-1"})).await.0, 403);
    assert_eq!(
        s.post("/audio/calibrate", Some(&o), json!({"mic_id": "phone-nobody"})).await.0,
        404
    );
    let slot = |part: &str, m: &str| json!({"part": part, "member_id": m});
    stage.send(json!({"type": "enqueue", "song_id": "song-0", "key": null, "next": false, "singers": [slot("a", &one.id), slot("b", &two.id)]})).await;
    stage.room("queued", |r| r["queue"].as_array().unwrap().len() == 1).await;
    stage.send(json!({"type": "play"})).await;
    let used = |r: &Value| {
        r["current"]["singers"]
            .as_array()
            .map(|v| v.iter().map(|s| s["mic_id"].clone()).collect::<Vec<_>>())
    };
    // 每人一支
    stage
        .room("one each", |r| {
            r["shared_mic"] == false && used(r) == Some(vec![json!("mic-1"), json!("mic-2")])
        })
        .await;
    // 擴大機只有一路輸出
    wire(json!({"audio": {"mic_wiring": "mixed", "monitor": "off"}})).await;
    stage
        .room("one for all", |r| {
            r["shared_mic"] == true && used(r) == Some(vec![json!("mic-1"), json!("mic-1")])
        })
        .await;
    // 包廂裡只有手機；唱歌的人接上手機後所有人都用它，而且不能從喇叭播放
    wire(json!({"audio": {"mic_wiring": "room", "monitor": "software"}})).await;
    assert_eq!(
        app.live_audio().monitor,
        MonitorMode::Off,
        "a microphone in the room is never played"
    );
    let id = app.attach_phone_mic(&two.id).unwrap().id;
    stage.room("the phone for all", |r| used(r) == Some(vec![json!(id), json!(id)])).await;
    stage
        .send(json!({"type": "set_phone_mic", "mic_id": id, "speaker": true, "muted": null}))
        .await;
    assert_eq!(stage.error().await, "feature_disabled");
    // 共同的分數記在每個人名下
    let score: ScoreResult = serde_json::from_value(common::score(81.0)).unwrap();
    for _ in 0..50 {
        if audio.log.lock().unwrap().iter().any(|l| l.starts_with("load")) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let _ = audio.tx.send(AudioEvent::Ended {
        scores: [(0, Part::A), (1, Part::B)]
            .map(|(i, part)| SingerScore { singer: Some(i), part, score: score.clone() })
            .into(),
        recording: None,
    });
    let r = stage.until("result", |m| m["type"] == "result").await;
    let who: Vec<_> = r["performances"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            (
                p["profile_id"].as_str().unwrap(),
                p["partners"][0].as_str().unwrap(),
                p["score"]["total"].as_f64().unwrap(),
            )
        })
        .collect();
    assert_eq!(who, [(pa.as_str(), pb.as_str(), 81.0), (pb.as_str(), pa.as_str(), 81.0)]);
    // 只播放：一支都不開
    wire(json!({"features": {"microphone": false, "scoring": false}})).await;
    stage
        .room("no microphones", |r| {
            r["mics"].as_array().unwrap().iter().all(|m| m["device_id"] == "external")
        })
        .await;
    app.detach_phone_mic(&two.id);
    assert!(app.live_audio().mics.is_empty());
    // 改回來時設定還在
    wire(json!({"features": {"microphone": true, "scoring": true}, "audio": {"mic_wiring": "channels"}})).await;
    stage
        .room("back", |r| r["shared_mic"] == false && r["mics"].as_array().unwrap().len() == 2)
        .await;
    drop((app, one, two));
    s.stop().await;
}

/// 兩支麥克風傳來傳去：固定給別人的那支也要輪得到，手機上按一下就換人。
#[tokio::test]
async fn two_microphones_are_passed_around() {
    let s = start(Opts {
        patch: json!({"party": {"autoplay": false}}),
        native: true,
        ..Default::default()
    })
    .await;
    let (owner, oid) = s.owner().await;
    let (a, aid) = s.account("A", Role::Guest).await;
    let (b, bid) = s.account("B", Role::Guest).await;
    let mut stage = s.ws(json!({"kind": "stage", "token": owner})).await;
    let mut pa = s.ws(json!({"kind": "remote", "token": a})).await;
    let mut pb = s.ws(json!({"kind": "remote", "token": b})).await;
    let cast = |r: &Value| {
        r["current"]["singers"]
            .as_array()
            .map(|v| {
                v.iter()
                    .map(|s| {
                        (
                            s["profile"]["id"].as_str().unwrap_or("").to_owned(),
                            s["mic_id"].as_str().unwrap_or("").to_owned(),
                        )
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
    };
    let is = |r: &Value, want: &[(&str, &str)]| {
        cast(r) == want.iter().map(|(p, m)| (p.to_string(), m.to_string())).collect::<Vec<_>>()
    };
    // A 把兩支都碰過，最後固定拿第一支；第二支固定給 B
    pa.send(json!({"type": "assign_mic", "mic_id": "mic-1", "profile_id": aid})).await;
    pb.send(json!({"type": "assign_mic", "mic_id": "mic-2", "profile_id": bid})).await;
    stage
        .room("both are taken", |r| {
            r["mics"][0]["profile_id"] == json!(aid) && r["mics"][1]["profile_id"] == json!(bid)
        })
        .await;
    stage.send(Ws::enqueue("song-0")).await;
    stage.send(json!({"type": "play"})).await;
    stage
        .room("the next singer still gets one", |r| {
            r["phase"] == "singing" && is(r, &[(&oid, "mic-1")])
        })
        .await;
    // B 在手機上接手：用他自己的那支
    pb.send(json!({"type": "sing_now", "replace": "a"})).await;
    stage.room("B took over", |r| is(r, &[(&bid, "mic-2")])).await;
    // A 加入一起唱
    pa.send(json!({"type": "sing_now", "replace": null})).await;
    let r = stage.room("A joined", |r| is(r, &[(&bid, "mic-2"), (&aid, "mic-1")])).await;
    assert_eq!(
        (&r["phase"], &r["current"]["singers"][1]["part"]),
        (&json!("singing"), &json!("b"))
    );
    // 已經在唱的人再按一次沒有影響；指定的部沒有人時說明原因
    pa.send(json!({"type": "sing_now", "replace": "a"})).await;
    stage.send(json!({"type": "sing_now", "replace": "d"})).await;
    assert_eq!(stage.error().await, "not_found");
    stage.send(json!({"type": "set_key", "key": 2})).await;
    stage
        .room("nothing else changed", |r| {
            r["transport"]["key"] == 2 && is(r, &[(&bid, "mic-2"), (&aid, "mic-1")])
        })
        .await;
    s.stop().await;
}

/// 線上房間變成 local 時，只有主持人那台會播放伴奏，其他人都聽不到。
#[tokio::test]
async fn an_online_room_is_never_local() {
    let s = start(Opts::default()).await;
    let (h, _) = s.account("H", Role::Member).await;
    let r = s.post("/rooms", Some(&h), json!({"name": "線上", "mode": "local"})).await.1;
    assert_eq!((&r["mode"], &r["is_local"]), (&json!("together"), &json!(false)));
    let mut w = s.ws(json!({"kind": "singer", "room": r["code"], "token": h})).await;
    w.send(json!({"type": "set_mode", "mode": "chain"})).await;
    w.room("chain", |r| r["mode"] == "chain").await;
    w.send(json!({"type": "set_mode", "mode": "local"})).await;
    w.room("together", |r| r["mode"] == "together").await;
    s.stop().await;
}
