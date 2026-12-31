//! Recording: only with consent from both the host and the singer; the singer and the owner can
//! delete it.
mod common;
use common::*;
use kara_core::*;
use kara_server::services::*;
use reqwest::Method;
use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

/// Only notes which microphones to record; `end` pretends the song finished and hands over
/// recording files.
struct Audio {
    plan: Mutex<Option<RecordPlan>>,
    loads: Mutex<usize>,
    configured: Mutex<usize>,
    tx: tokio::sync::broadcast::Sender<AudioEvent>,
}
#[async_trait::async_trait]
impl NativeAudio for Audio {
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
        *self.configured.lock().unwrap() += 1;
        Ok(())
    }
    async fn load(&self, _: StageLoad) -> SvcResult<()> {
        *self.plan.lock().unwrap() = None;
        *self.loads.lock().unwrap() += 1;
        Ok(())
    }
    fn set_transport(&self, _: &Transport) {}
    fn set_mics(&self, _: &[MicConfig]) {}
    fn set_mic_fx(&self, _: &str, _: &VoiceFx) {}
    fn set_mic_gain(&self, _: &str, _: f32) {}
    fn set_singers(&self, _: &[SingerSlot], _: Difficulty) {}
    fn set_recording(&self, p: Option<RecordPlan>) {
        *self.plan.lock().unwrap() = p;
    }
    fn stop(&self) {
        *self.plan.lock().unwrap() = None;
    }
    fn subscribe(&self) -> tokio::sync::broadcast::Receiver<AudioEvent> {
        self.tx.subscribe()
    }
}
impl Audio {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            plan: Default::default(),
            loads: Default::default(),
            configured: Default::default(),
            tx: tokio::sync::broadcast::channel(8).0,
        })
    }
    fn mics(&self) -> Option<Vec<String>> {
        self.plan
            .lock()
            .unwrap()
            .as_ref()
            .map(|p| p.mics.clone().unwrap_or_else(|| vec!["*".into()]))
    }
    async fn loaded(&self, n: usize) {
        for _ in 0..200 {
            if *self.loads.lock().unwrap() == n {
                tokio::time::sleep(Duration::from_millis(100)).await;
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("song {n} was not loaded");
    }
    /// Which singer the score belongs to. No file is handed over when not recording, the same as
    /// the real engine.
    fn end(&self, dir: &std::path::Path, singers: usize) -> Option<std::path::PathBuf> {
        let voices: Option<Vec<NativeVoice>> = self.plan.lock().unwrap().take().map(|p| {
            std::fs::create_dir_all(&p.dir).unwrap();
            p.mics
                .unwrap_or_else(|| vec!["mic-1".into()])
                .into_iter()
                .enumerate()
                .map(|(i, mic_id)| {
                    let path = p.dir.join(format!("{}-{}.flac", p.name, i + 1));
                    std::fs::write(&path, b"fLaC voice").unwrap();
                    NativeVoice { mic_id, path, heard_ms: 60_000.0 }
                })
                .collect()
        });
        let file = voices.as_ref().and_then(|v| v.first()).map(|v| v.path.clone());
        assert!(file.iter().all(|f| f.starts_with(dir)));
        let score: ScoreResult = serde_json::from_value(score(81.0)).unwrap();
        let scores = (0..singers)
            .map(|i| SingerScore {
                singer: Some(i),
                part: [Part::A, Part::B][i],
                score: score.clone(),
            })
            .collect();
        self.tx
            .send(AudioEvent::Ended {
                scores,
                recording: voices.map(|voices| NativeRecording {
                    voices,
                    rate: 1.0,
                    keys: vec![KeyMark { at_ms: 0.0, key: 0 }],
                }),
            })
            .unwrap();
        file
    }
}
fn agree(on: bool) -> Value {
    json!({"singer": {"save_recordings": on}})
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

#[tokio::test]
async fn only_people_who_agreed_are_recorded() {
    let audio = Audio::new();
    let s = start(Opts { native: true, audio: Some(audio.clone()), patch: json!({"features": {"recording": true}, "party": {"autoplay": false, "show_result_ms": 60000}}), ..Default::default() }).await;
    let (o, _) = s.owner().await;
    let (a, pa) = s.account("A", Role::Member).await;
    let (b, pb) = s.account("B", Role::Member).await;
    let set = async |t: &str, on: bool| {
        assert_eq!(s.call(Method::PATCH, "/me", Some(t), agree(on)).await.0, 200)
    };
    let mut stage = s.ws(json!({"kind": "stage", "token": o})).await;
    let mut n = 0;
    // Start a song and return the microphones to record after loading
    let mut sing = async |stage: &mut Ws, singers: Value| {
        n += 1;
        stage.send(json!({"type": "enqueue", "song_id": "song-0", "key": null, "next": true, "singers": singers})).await;
        if n > 1 {
            stage.send(json!({"type": "skip"})).await;
        }
        stage.send(json!({"type": "play"})).await;
        audio.loaded(n).await;
        audio.mics()
    };
    let both = json!([{"part": "a", "profile_id": pa}, {"part": "b", "profile_id": pb}]);
    let both = {
        let mut v = both;
        for x in v.as_array_mut().unwrap() {
            let id = x["profile_id"].take();
            *x = json!({"part": x["part"], "profile": s.get(&format!("/profiles/{}", id.as_str().unwrap()), Some(&o)).await.1});
        }
        v
    };
    let mics = |v: &[&str]| Some(v.iter().map(|s| s.to_string()).collect::<Vec<_>>());

    // The host has it on, but neither person has agreed
    assert_eq!(sing(&mut stage, both.clone()).await, None);
    // Only A agreed: record only A's microphone, and attach the recording only to A's score
    set(&a, true).await;
    assert_eq!(sing(&mut stage, both.clone()).await, mics(&["mic-1"]));
    assert_eq!(s.get("/rooms/local/recorded", Some(&o)).await.1, json!([pa]));
    let file = audio.end(&s.dir, 2).expect("a recording");
    let r = stage
        .until("result", |m| {
            m["type"] == "result" && m["performances"].as_array().unwrap().len() == 2
        })
        .await;
    let rec: Vec<_> = r["performances"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| (p["profile_id"].as_str().unwrap().to_string(), p["recording"].is_string()))
        .collect();
    assert_eq!(rec, [(pa.clone(), true), (pb.clone(), false)]);
    assert!(file.is_file());
    // Someone not signed in shares a microphone with A
    let with_visitor = json!([{"part": "a", "profile": both[0]["profile"], "mic_id": "mic-1"}, {"part": "b", "mic_id": "mic-1"}]);
    assert_eq!(sing(&mut stage, with_visitor).await, None);
    // Everyone shares one: each person must agree
    let wire = async |w: &str| {
        assert_eq!(
            s.call(
                Method::PATCH,
                "/settings",
                Some(&o),
                json!({"audio": {"mic_wiring": w, "monitor": "off"}})
            )
            .await
            .0,
            200
        )
    };
    wire("mixed").await;
    assert_eq!(sing(&mut stage, both.clone()).await, None);
    set(&b, true).await;
    assert_eq!(sing(&mut stage, both.clone()).await, mics(&["mic-1"]));
    // Someone turns off "Save recordings" midway: the whole file is discarded, the scores remain
    set(&b, false).await;
    assert!(wait(|| audio.mics().is_none()).await);
    assert!(audio.end(&s.dir, 2).is_none());
    let r = stage
        .until("result", |m| {
            m["type"] == "result" && m["performances"].as_array().unwrap().len() == 2
        })
        .await;
    assert!(r["performances"].as_array().unwrap().iter().all(|p| p["recording"].is_null()), "{r}");
    set(&b, true).await;
    assert_eq!(sing(&mut stage, both.clone()).await, mics(&["mic-1"]));
    // The same when saying no for just this song
    let item = s.app().rooms.local().lock().room.current.as_ref().unwrap().id.clone();
    stage.send(json!({"type": "set_record", "item_id": item, "on": false, "profile_id": pb})).await;
    assert!(wait(|| audio.mics().is_none()).await);
    assert!(audio.end(&s.dir, 2).is_none());
    let r = stage
        .until("result", |m| {
            m["type"] == "result" && m["performances"].as_array().unwrap().len() == 2
        })
        .await;
    assert!(r["performances"].as_array().unwrap().iter().all(|p| p["recording"].is_null()), "{r}");
    wire("channels").await;
    // Host turned it off
    set(&b, true).await;
    assert_eq!(
        s.call(Method::PATCH, "/settings", Some(&o), json!({"features": {"recording": false}}))
            .await
            .0,
        200
    );
    assert_eq!(sing(&mut stage, both.clone()).await, None);
    s.stop().await;
}

/// Skipping midway: scores and recordings up to that point are kept, and the next song starts only
/// after the score has been viewed.
#[tokio::test]
async fn a_song_that_is_cut_short_still_gets_its_score_and_recording() {
    let audio = Audio::new();
    let s = start(Opts { native: true, audio: Some(audio.clone()), patch: json!({"features": {"recording": true}, "party": {"autoplay": false, "show_result_ms": 60000}}), ..Default::default() }).await;
    let (o, _) = s.owner().await;
    let (a, pa) = s.account("A", Role::Member).await;
    s.call(Method::PATCH, "/me", Some(&a), agree(true)).await;
    let who = s.get(&format!("/profiles/{pa}"), Some(&o)).await.1;
    let mut stage = s.ws(json!({"kind": "stage", "token": o})).await;
    let songs = ["song-0", "song-1", "song-2", "song-0"];
    for id in songs {
        stage.send(json!({"type": "enqueue", "song_id": id, "key": null, "next": false, "singers": [{"part": "a", "profile": who}]})).await;
    }
    let queue =
        stage.room("queued", |r| r["queue"].as_array().unwrap().len() == 4).await["queue"].clone();
    let room = s.app().rooms.local().clone();
    let state = || {
        let g = room.lock();
        (g.room.current.as_ref().map(|c| c.song.id.clone()), g.room.phase)
    };
    // Goes to shortly before the end of the last word, or after it
    let sung = async |stage: &mut Ws, n: usize, whole: bool| {
        audio.loaded(n).await;
        let song = room.lock().room.current.as_ref().unwrap().song.clone();
        let chart: Chart = serde_json::from_slice(
            &std::fs::read(s.dir.join("library").join(&song.id).join("chart.json")).unwrap(),
        )
        .unwrap();
        let last = chart.lines.iter().filter(|l| !l.background).map(|l| l.end_ms).max().unwrap();
        let at = last as f64 + if whole { 50.0 } else { -3000.0 };
        assert!(at < song.duration_ms as f64);
        stage.send(json!({"type": "seek", "position_ms": at})).await;
        assert!(wait(|| room.lock().room.transport.position_ms >= at).await);
        song.duration_ms as f64
    };
    let ended = |end: f64| {
        let t = &room.lock().room.transport;
        t.playing && t.position_ms >= end
    };

    stage.send(json!({"type": "play"})).await;
    let end = sung(&mut stage, 1, false).await;
    stage.send(json!({"type": "pause"})).await;
    stage.send(json!({"type": "skip"})).await;
    assert!(wait(|| ended(end)).await, "goes to the end, also when paused");
    assert_eq!(state(), (Some("song-0".into()), RoomPhase::Singing), "waits for the score");
    assert!(audio.end(&s.dir, 1).expect("a recording").is_file());
    let r = stage.until("result", |m| m["type"] == "result").await;
    assert!(
        r["performances"][0]["score"].is_object() && r["performances"][0]["recording"].is_string(),
        "{r}"
    );
    assert_eq!(state(), (Some("song-0".into()), RoomPhase::Result));
    // Skipping on the score screen moves to the next song. It was not sung to the last word, so it
    // does not count as a play, but it is the song that was sung last
    stage.send(json!({"type": "skip"})).await;
    let r = stage.room("skipped", |r| r["phase"] == "idle").await;
    assert_eq!(
        (&r["history"][0]["skipped"], r["history"][0]["performances"].as_array().unwrap().len()),
        (&json!(true), 1)
    );
    let song = s.get("/songs/song-0", None).await.1;
    assert_eq!(song["play_count"], 0);
    assert!(song["last_played_at"].is_number(), "{song}");
    assert_eq!(s.get("/songs?sort=recent", None).await.1["items"][0]["id"], "song-0");

    // Skipped before singing started: there is no score to show
    stage.send(json!({"type": "play"})).await;
    audio.loaded(2).await;
    stage.send(json!({"type": "skip"})).await;
    assert!(wait(|| state() == (None, RoomPhase::Idle)).await);
    assert!(s.get("/songs/song-1", None).await.1["last_played_at"].is_null());

    // Play now on another song: show the score first, then start that one. Only the outro was left,
    // so this one counts as a play
    stage.send(json!({"type": "play"})).await;
    let end = sung(&mut stage, 3, true).await;
    stage.send(json!({"type": "play_now", "item_id": queue[3]["id"]})).await;
    assert!(wait(|| ended(end)).await);
    audio.end(&s.dir, 1);
    assert!(wait(|| state() == (Some("song-2".into()), RoomPhase::Result)).await);
    stage.send(json!({"type": "dismiss_result"})).await;
    assert!(wait(|| state() == (Some("song-0".into()), RoomPhase::Singing)).await);
    assert_eq!(s.get("/songs/song-2", None).await.1["play_count"], 1);
    assert!(!room.lock().history[0].skipped);

    // When the engine does not respond, pressing again moves on
    let end = sung(&mut stage, 4, false).await;
    stage.send(json!({"type": "skip"})).await;
    assert!(wait(|| ended(end)).await);
    stage.send(json!({"type": "skip"})).await;
    assert!(wait(|| state() == (None, RoomPhase::Idle)).await);
    s.stop().await;
}

/// Unscored songs: only people being recorded get a record.
#[tokio::test]
async fn songs_without_a_score_keep_only_recorded_singers() {
    let audio = Audio::new();
    let s = start(Opts { native: true, audio: Some(audio.clone()), patch: json!({"features": {"recording": true, "scoring": false}, "party": {"autoplay": false}}), ..Default::default() }).await;
    let (o, _) = s.owner().await;
    let (a, pa) = s.account("A", Role::Member).await;
    let (_, pb) = s.account("B", Role::Member).await;
    s.call(Method::PATCH, "/me", Some(&a), agree(true)).await;
    let mut stage = s.ws(json!({"kind": "stage", "token": o})).await;
    let mut singers = vec![];
    for (p, part) in [(&pa, "a"), (&pb, "b")] {
        singers.push(
            json!({"part": part, "profile": s.get(&format!("/profiles/{p}"), Some(&o)).await.1}),
        );
    }
    stage.send(json!({"type": "enqueue", "song_id": "song-0", "key": null, "next": false, "singers": singers})).await;
    let r = stage.room("queued", |r| r["queue"].as_array().unwrap().len() == 1).await;
    // With scoring off on the host, newly requested songs are not scored, whoever plays them
    assert_eq!(r["queue"][0]["scoring"], false);
    stage.send(json!({"type": "update_item", "item_id": r["queue"][0]["id"], "key": null, "rate": null, "scoring": true, "singers": null})).await;
    stage.send(json!({"type": "play"})).await;
    let r = stage.room("singing", |r| r["current"].is_object()).await;
    assert_eq!(r["current"]["scoring"], false);
    audio.loaded(1).await;
    assert_eq!(audio.mics(), Some(vec!["mic-1".into()]));
    assert!(audio.end(&s.dir, 0).is_some());
    stage.room("done", |r| r["current"].is_null() || r["phase"] == "result").await;
    let of = async |p: &str| {
        s.get(&format!("/profiles/{p}/performances"), Some(&o)).await.1["items"].clone()
    };
    let (x, y) = (of(&pa).await, of(&pb).await);
    assert_eq!(
        (x.as_array().unwrap().len(), x[0]["score"].is_null(), x[0]["recording"].is_string(), y),
        (1, true, true, json!([]))
    );
    // The same for practice without a room
    let mut p = result("song-0", "a", 90.0);
    p["profile_id"] = json!(pa);
    assert!(s.post("/performances", Some(&a), p).await.1["score"].is_null());
    s.stop().await;
}

/// The latest performance in the local room.
async fn p_take(s: &Server) -> String {
    s.app().rooms.local().lock().room.current.as_ref().expect("the song that ended").id.clone()
}

#[tokio::test]
async fn uploads_need_consent_and_can_be_deleted() {
    let s = start(Opts { patch: json!({"features": {"recording": true}, "party": {"autoplay": false, "show_result_ms": 60000}}), ..Default::default() }).await;
    let (o, _) = s.owner().await;
    let (host, _) = s.account("Host", Role::Member).await;
    let (a, pa) = s.account("A", Role::Member).await;
    let (b, _) = s.account("B", Role::Member).await;
    let mut stage = s.ws(json!({"kind": "stage", "token": host})).await;
    let profile = s.get(&format!("/profiles/{pa}"), Some(&o)).await.1;
    stage.send(json!({"type": "enqueue", "song_id": "song-0", "key": null, "next": false, "singers": [{"part": "a", "profile": profile}]})).await;
    stage.send(json!({"type": "play"})).await;
    stage.room("singing", |r| r["phase"] == "singing").await;
    let p = result("song-0", "a", 80.0);
    let id = p["id"].as_str().unwrap().to_string();
    stage.send(json!({"type": "finished", "result": [p]})).await;
    stage.until("result", |m| m["type"] == "result").await;
    let file = format!("/performances/{id}/recording");
    // Not connecting from the host itself
    let put = async |t: &str| {
        send(
            s.req(Method::PUT, &file)
                .header(LAN.0, LAN.1)
                .bearer_auth(t)
                .header("content-type", "audio/wav")
                .body(vec![1u8; 1000]),
        )
        .await
    };
    assert_eq!(put(&host).await.0, 403, "the singer did not agree");
    assert_eq!(put(&a).await.0, 403);
    assert_eq!(s.get("/rooms/local/recorded", Some(&host)).await.1, json!([]));
    let item = p_take(&s).await;
    stage.send(json!({"type": "set_record", "item_id": item, "on": true})).await;
    assert!(
        wait(|| s.app().rooms.local().lock().room.current.as_ref().is_none_or(|c| c.record)).await
    );
    assert_eq!(s.get("/rooms/local/recorded", Some(&host)).await.1, json!([pa]));
    assert_eq!(put(&b).await.0, 403, "somebody else");
    let (st, v) = put(&host).await;
    assert_eq!(st, 200, "{v}");
    assert_eq!(put(&host).await.0, 403, "the stage does not replace a recording");
    let on_disk = || std::fs::read_dir(s.dir.join("recordings")).unwrap().count();
    assert_eq!(on_disk(), 1);
    // Deleting recordings: the person themselves and the owner
    let del = async |t: &str, path: &str| {
        s.call(Method::DELETE, path, Some(t), Value::Null).await.0.as_u16()
    };
    assert_eq!((del(&b, &file).await, del(&host, &file).await), (403, 403));
    assert_eq!((del(&a, &file).await, on_disk()), (204, 0));
    let v = s.get(&format!("/performances/{id}"), Some(&a)).await.1;
    assert!(v["recording"].is_null() && v["score"].is_object(), "{v}");
    assert_eq!(put(&a).await.0, 200);
    let one = format!("/performances/{id}");
    assert_eq!((del(&b, &one).await, del(&o, &one).await, on_disk()), (403, 204, 0));
    assert_eq!(s.get(&one, Some(&a)).await.0, 404);
    assert_eq!(s.get(&format!("/profiles/{pa}/stats"), Some(&a)).await.1["xp"], json!(0.0));
    s.stop().await;
}

/// Two people share one microphone: one file, and both must agree.
#[tokio::test]
async fn one_upload_serves_everyone_on_the_microphone() {
    let s = start(Opts { patch: json!({"features": {"recording": true}, "party": {"autoplay": false, "show_result_ms": 60000}}), ..Default::default() }).await;
    let (o, _) = s.owner().await;
    let (host, _) = s.account("Host", Role::Member).await;
    let (a, pa) = s.account("A", Role::Member).await;
    let (b, pb) = s.account("B", Role::Member).await;
    s.agree(&a).await;
    let mut stage = s.ws(json!({"kind": "stage", "token": host})).await;
    let mut singers = vec![];
    for (p, part) in [(&pa, "a"), (&pb, "b")] {
        singers.push(
            json!({"part": part, "profile": s.get(&format!("/profiles/{p}"), Some(&o)).await.1}),
        );
    }
    stage.send(json!({"type": "enqueue", "song_id": "song-0", "key": null, "next": false, "singers": singers})).await;
    stage.send(json!({"type": "play"})).await;
    stage.room("singing", |r| r["phase"] == "singing").await;
    let (x, y) = (result("song-0", "a", 80.0), result("song-0", "b", 80.0));
    let (ix, iy) = (x["id"].as_str().unwrap().to_string(), y["id"].as_str().unwrap().to_string());
    stage.send(json!({"type": "finished", "result": [x, y]})).await;
    stage.until("result", |m| m["type"] == "result").await;
    let put = async |also: &str| {
        send(
            s.req(Method::PUT, &format!("/performances/{ix}/recording?also={also}"))
                .header(LAN.0, LAN.1)
                .bearer_auth(&host)
                .header("content-type", "audio/wav")
                .body(vec![1u8; 1000]),
        )
        .await
    };
    assert_eq!(put(&iy).await.0, 403, "B did not agree");
    let item = p_take(&s).await;
    let mut phone = s.ws(json!({"kind": "remote", "token": b})).await;
    phone.send(json!({"type": "set_record", "item_id": item, "on": true, "profile_id": pb})).await;
    assert!(
        wait(|| s
            .app()
            .rooms
            .local()
            .lock()
            .room
            .current
            .as_ref()
            .is_some_and(|c| c.unrecorded.is_empty()))
        .await
    );
    let alone = s.post("/performances", Some(&b), result("song-0", "a", 70.0)).await.1["id"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(put(&alone).await.0, 400, "another take");
    let (st, v) = put(&iy).await;
    assert_eq!(st, 200, "{v}");
    assert_eq!(std::fs::read_dir(s.dir.join("recordings")).unwrap().count(), 1);
    let v =
        send(s.req(Method::GET, &format!("/performances/{iy}/recording")).bearer_auth(&b)).await;
    assert_eq!(v.0, 200, "B hears the same file");
    s.stop().await;
}

/// Singing together has only one file: after one of them deletes it, the other cannot hear their
/// voice either, and scores do not change.
#[tokio::test]
async fn deleting_a_duet_recording_removes_it_for_everyone() {
    let s =
        start(Opts { patch: json!({"features": {"recording": true}}), ..Default::default() }).await;
    let (a, _) = s.account("A", Role::Member).await;
    let (b, _) = s.account("B", Role::Member).await;
    let mut ids = vec![];
    for t in [&a, &b] {
        ids.push(
            s.post("/performances", Some(t), result("song-0", "a", 80.0)).await.1["id"]
                .as_str()
                .unwrap()
                .to_string(),
        );
    }
    std::fs::create_dir_all(s.dir.join("recordings")).unwrap();
    std::fs::write(s.dir.join("recordings/duet.flac"), b"fLaC").unwrap();
    s.app()
        .db
        .write(|c| Ok(c.execute("UPDATE performances SET recording='duet.flac'", [])?))
        .await
        .unwrap();
    assert_eq!(
        s.call(Method::DELETE, &format!("/performances/{}", ids[0]), Some(&a), Value::Null).await.0,
        204
    );
    let v = s.get(&format!("/performances/{}", ids[1]), Some(&b)).await.1;
    assert!(v["recording"].is_null() && v["score"].is_object(), "{v}");
    assert!(!s.dir.join("recordings/duet.flac").exists());
    s.stop().await;
}

/// Changing feature switches during singing: this song's sound, microphones, scores and phone
/// connections stay as they are, and the change takes effect after it ends.
#[tokio::test]
async fn switches_wait_for_the_end_of_the_song() {
    let audio = Audio::new();
    let s = start(Opts {
        native: true,
        audio: Some(audio.clone()),
        patch: json!({"party": {"autoplay": false, "show_result_ms": 60000}}),
        ..Default::default()
    })
    .await;
    let (o, _) = s.owner().await;
    let (a, _) = s.account("A", Role::Member).await;
    let mut stage = s.ws(json!({"kind": "stage", "token": o})).await;
    let mut phone = s.ws_as(json!({"kind": "remote", "token": a}), None, &[LAN]).await;
    let mut here = s.ws(json!({"kind": "remote", "token": o})).await;
    let mics = || s.app().rooms.local().lock().room.mics.len();
    let (all, before) = (mics(), *audio.configured.lock().unwrap());
    assert!(all > 0);
    stage.send(json!({"type": "enqueue", "song_id": "song-0", "key": null, "next": true, "singers": []})).await;
    stage.send(json!({"type": "play"})).await;
    audio.loaded(1).await;
    assert!(wait(|| s.app().rooms.local().lock().room.phase == RoomPhase::Singing).await);
    let set = async |v: Value| {
        assert_eq!(
            s.call(Method::PATCH, "/settings", Some(&o), json!({"features": v})).await.0,
            200
        )
    };
    for f in ["public_api", "video", "scoring", "phone_remote", "microphone"] {
        let v = f == "public_api";
        set(json!({f: v})).await;
    }
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!((mics(), *audio.configured.lock().unwrap()), (all, before), "the song goes on");
    phone.send(json!({"type": "ping", "t": 7.0})).await;
    phone.until("still connected", |m| m["type"] == "pong").await;
    audio.end(&s.dir, 1);
    let m = stage.until("result", |m| m["type"] == "result").await;
    assert_eq!(m["performances"][0]["score"]["total"], 81.0, "{m}");
    assert!(
        wait(|| mics() == 0 && *audio.configured.lock().unwrap() == before + 1).await,
        "microphones off after the song"
    );
    let e = phone.until("closed", |m| m["type"] == "error").await;
    assert_eq!(e["error"]["code"], "feature_disabled");
    while !phone.next().await.is_null() {} // What remains are only messages queued before closing
    here.send(json!({"type": "ping", "t": 8.0})).await;
    here.until("devices on the host stay", |m| m["type"] == "pong").await;
    // Takes effect immediately when nothing is being sung
    set(json!({"microphone": true})).await;
    assert_eq!(mics(), all);
    set(json!({"microphone": false})).await;
    assert_eq!(mics(), 0);
    s.stop().await;
}

/// Turning off "Save recordings" takes effect at once, including for songs already requested and
/// relays; turning it back on only affects songs requested afterwards.
#[tokio::test]
async fn turning_the_setting_off_reaches_queued_songs() {
    let audio = Audio::new();
    let s = start(Opts { native: true, audio: Some(audio.clone()), patch: json!({"features": {"recording": true}, "party": {"autoplay": false, "show_result_ms": 60000}}), ..Default::default() }).await;
    let (o, _) = s.owner().await;
    let (a, pa) = s.account("A", Role::Member).await;
    let (b, pb) = s.account("B", Role::Member).await;
    for t in [&a, &b] {
        s.agree(t).await;
    }
    let mut stage = s.ws(json!({"kind": "stage", "token": o})).await;
    let mut who = vec![];
    for p in [&pa, &pb] {
        who.push(s.get(&format!("/profiles/{p}"), Some(&o)).await.1);
    }
    let two = json!([{"part": "a", "profile": who[0]}, {"part": "b", "profile": who[1]}]);
    let add = |singers: &Value, relay: Value| json!({"type": "enqueue", "song_id": "song-0", "key": null, "next": false, "singers": singers, "relay": relay});
    stage.send(add(&two, json!({"order": "line"}))).await;
    stage.send(add(&json!([two[1]]), Value::Null)).await;
    stage.send(add(&two, Value::Null)).await;
    stage.send(json!({"type": "play"})).await;
    audio.loaded(1).await;
    assert_eq!(audio.mics().map(|m| m.len()), Some(2));
    // When this switch was not changed, songs already requested stay the same
    assert_eq!(
        s.call(Method::PATCH, "/me", Some(&b), json!({"singer": {"guide_level": 0.3}})).await.0,
        200
    );
    let state = || {
        let g = s.app().rooms.local().lock();
        g.room
            .current
            .iter()
            .chain(&g.room.queue)
            .map(|i| (i.record, i.unrecorded.clone()))
            .collect::<Vec<_>>()
    };
    assert_eq!(state(), [(true, vec![]), (true, vec![]), (true, vec![])]);
    assert_eq!(s.call(Method::PATCH, "/me", Some(&b), agree(false)).await.0, 200);
    let off = [(true, vec![pb.clone()]), (false, vec![pb.clone()]), (true, vec![pb.clone()])];
    assert_eq!(state(), off);
    assert!(
        wait(|| audio.mics().is_some_and(|m| m.len() == 1)).await,
        "only the microphone of A goes on"
    );
    s.agree(&b).await;
    assert_eq!(state(), off);
    // Only A's recording after the song
    assert!(audio.end(&s.dir, 2).is_some());
    let r = stage
        .until("result", |m| {
            m["type"] == "result" && m["performances"].as_array().unwrap().len() == 2
        })
        .await;
    let rec: Vec<_> = r["performances"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| (p["profile_id"].as_str().unwrap().to_string(), p["recording"].is_string()))
        .collect();
    assert_eq!(rec, [(pa, true), (pb, false)]);
    s.stop().await;
}

/// An account deleted while singing: recordings nobody can manage are not kept.
#[tokio::test]
async fn a_deleted_account_leaves_no_recording() {
    let audio = Audio::new();
    let s = start(Opts { native: true, audio: Some(audio.clone()), patch: json!({"features": {"recording": true}, "party": {"autoplay": false, "show_result_ms": 60000}}), ..Default::default() }).await;
    let (o, _) = s.owner().await;
    let (a, pa) = s.account("A", Role::Member).await;
    s.agree(&a).await;
    let mut stage = s.ws(json!({"kind": "stage", "token": o})).await;
    let profile = s.get(&format!("/profiles/{pa}"), Some(&o)).await.1;
    stage.send(json!({"type": "enqueue", "song_id": "song-0", "key": null, "next": false, "singers": [{"part": "a", "profile": profile}]})).await;
    stage.send(json!({"type": "play"})).await;
    audio.loaded(1).await;
    assert!(audio.mics().is_some());
    s.app()
        .db
        .write(move |c| Ok(c.execute("DELETE FROM profiles WHERE id=?1", [pa])?))
        .await
        .unwrap();
    let file = audio.end(&s.dir, 1).expect("a recording");
    let r = stage.until("result", |m| m["type"] == "result").await;
    assert!(r["performances"][0]["recording"].is_null(), "{r}");
    assert!(wait(|| !file.exists()).await);
    s.stop().await;
}

/// Opting out during an upload: the file is not kept. When a song is sung twice, a recording can
/// belong to only one of them.
#[tokio::test]
async fn consent_is_checked_again_after_the_upload() {
    let s = start(Opts { patch: json!({"features": {"recording": true}, "party": {"autoplay": false, "show_result_ms": 60000}}), ..Default::default() }).await;
    let (o, _) = s.owner().await;
    let (a, _) = s.account("A", Role::Member).await;
    let mut stage = s.ws(json!({"kind": "stage", "token": o})).await;
    let mut phone = s.ws_as(json!({"kind": "remote", "token": a}), None, &[LAN]).await;
    s.agree(&a).await;
    phone.send(Ws::enqueue("song-0")).await;
    stage.room("queued", |r| r["queue"].as_array().unwrap().len() == 1).await;
    stage.send(json!({"type": "play"})).await;
    let mut ids = vec![];
    for n in 0..2 {
        if n > 0 {
            stage.send(json!({"type": "restart"})).await;
        }
        stage.room("singing", |r| r["phase"] == "singing").await;
        let p = result("song-0", "a", 80.0);
        ids.push(p["id"].as_str().unwrap().to_string());
        stage.send(json!({"type": "finished", "result": [p]})).await;
        stage.until("result", |m| m["type"] == "result").await;
    }
    let put = |path: String| {
        s.req(Method::PUT, &path).bearer_auth(&o).header("content-type", "audio/wav")
    };
    assert_eq!(
        send(
            put(format!("/performances/{}/recording?also={}", ids[1], ids[0]))
                .body(vec![1u8; 1000])
        )
        .await
        .0,
        400,
        "another take"
    );
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<Vec<u8>>();
    let body = futures_util::stream::unfold(rx, |mut rx| async move {
        rx.recv().await.map(|b| (Ok::<_, std::io::Error>(b), rx))
    });
    let sending = tokio::spawn(send(
        put(format!("/performances/{}/recording", ids[1])).body(reqwest::Body::wrap_stream(body)),
    ));
    tx.send(vec![1u8; 1000]).unwrap();
    let files = || std::fs::read_dir(s.dir.join("recordings")).into_iter().flatten().count();
    assert!(wait(|| files() == 1).await, "the upload has begun");
    assert_eq!(s.call(Method::PATCH, "/me", Some(&a), agree(false)).await.0, 200);
    drop(tx);
    assert_eq!(sending.await.unwrap().0, 403);
    assert!(wait(|| files() == 0).await);
    assert!(s.get(&format!("/performances/{}", ids[1]), Some(&a)).await.1["recording"].is_null());
    s.stop().await;
}
