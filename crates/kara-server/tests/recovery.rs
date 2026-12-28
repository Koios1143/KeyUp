//! When things go wrong, no data may be lost and no unwanted sound made: sleep, page reload,
//! unreadable files, failed imports, a disk that cannot be written.
mod common;
use common::*;
use kara_core::*;
use kara_server::{
    library,
    rooms::state::{Ctx, Gap, clock_gap},
    services::*,
    settings,
    state::Waiting,
    util::now_ms,
};
use reqwest::Method;
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    sync::{Arc, Mutex},
    time::Duration,
};

const HOUR: f64 = 3_600_000.0;
fn quiet() -> Value {
    json!({"party": {"autoplay": false}})
}
async fn sleep(ms: u64) {
    tokio::time::sleep(Duration::from_millis(ms)).await;
}
fn queue(r: &Value) -> Vec<&str> {
    r["queue"].as_array().unwrap().iter().map(|i| i["song"]["id"].as_str().unwrap()).collect()
}
async fn local(s: &Server) -> Value {
    s.get("/rooms/local", None).await.1
}
/// When only the playback state changes, the whole room is not sent, so read it directly.
async fn becomes(s: &Server, what: &str, f: impl Fn(&Value) -> bool) {
    for _ in 0..200 {
        if f(&local(s).await) {
            return;
        }
        sleep(20).await;
    }
    panic!("timeout waiting for {what}");
}
async fn singing(s: &Server, w: &mut Ws, song: &str) {
    w.send(Ws::enqueue(song)).await;
    w.send(json!({"type": "play"})).await;
    w.room("singing", |r| r["phase"] == "singing" && r["current"]["song"]["id"] == song).await;
    assert!(s.app().rooms.local().lock().room.transport.playing);
}

// ---- 1 Sleep and clock adjustment ----
#[test]
fn sleep_and_clock_corrections_are_told_apart_from_a_busy_host() {
    assert_eq!(clock_gap(100.0, 100.0), None);
    assert_eq!(clock_gap(9_000.0, 9_000.0), None, "a slow disk is not sleep");
    assert_eq!(clock_gap(HOUR, 100.0), Some(Gap { shift: HOUR, slept: true }));
    assert_eq!(clock_gap(HOUR, HOUR), Some(Gap { shift: HOUR, slept: true }));
    assert_eq!(clock_gap(-5_000.0, 100.0), Some(Gap { shift: -5_100.0, slept: false }));
}
#[tokio::test]
async fn waking_up_pauses_the_song_where_it_was() {
    let s = start(Opts { patch: quiet(), ..Default::default() }).await;
    let mut w = s.ws(json!({"kind": "stage"})).await;
    singing(&s, &mut w, "song-0").await;
    s.app().with_room(s.app().rooms.local(), |r, ctx, _| {
        let at = r.room.transport.position_at(ctx.now);
        let woke = ctx.now + HOUR;
        r.resync(ctx.now, woke, Gap { shift: HOUR, slept: true });
        r.tick(&Ctx { now: woke + 100.0, ..ctx.clone() }, &mut vec![]);
        assert_eq!(
            (r.room.phase, r.room.transport.playing),
            (RoomPhase::Singing, false),
            "paused, not finished"
        );
        assert!((r.room.transport.position_ms - at).abs() < 200.0);
    });
    s.stop().await;
}
#[tokio::test]
async fn a_corrected_clock_does_not_move_the_song() {
    let s = start(Opts { patch: quiet(), ..Default::default() }).await;
    let mut w = s.ws(json!({"kind": "stage"})).await;
    singing(&s, &mut w, "song-0").await;
    s.app().with_room(s.app().rooms.local(), |r, ctx, _| {
        let at = r.room.transport.position_at(ctx.now);
        r.resync(ctx.now, ctx.now + HOUR, Gap { shift: HOUR, slept: false });
        r.tick(&Ctx { now: ctx.now + HOUR + 100.0, ..ctx.clone() }, &mut vec![]);
        assert_eq!((r.room.phase, r.room.transport.playing), (RoomPhase::Singing, true));
        assert!((r.room.transport.position_at(ctx.now + HOUR) - at).abs() < 200.0);
    });
    s.stop().await;
}

// ---- 2 Load failure, 6 new singer's microphone, 7 device not found ----
struct Engine {
    log: Mutex<Vec<String>>,
    broken: Mutex<HashSet<String>>,
    no_device: Mutex<bool>,
    tx: tokio::sync::broadcast::Sender<AudioEvent>,
}
impl Engine {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            log: Default::default(),
            broken: Default::default(),
            no_device: Default::default(),
            tx: tokio::sync::broadcast::channel(8).0,
        })
    }
    fn add(&self, s: String) {
        self.log.lock().unwrap().push(s);
    }
    fn take(&self) -> Vec<String> {
        std::mem::take(&mut self.log.lock().unwrap())
    }
    async fn wait(&self, what: &str) {
        for _ in 0..200 {
            if self.log.lock().unwrap().iter().any(|x| x == what) {
                return;
            }
            sleep(20).await;
        }
        panic!("no {what} in {:?}", self.log.lock().unwrap());
    }
}
#[async_trait::async_trait]
impl NativeAudio for Engine {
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
        if *self.no_device.lock().unwrap() {
            Err(ApiError::new(ErrorCode::NotFound, "microphone not found"))
        } else {
            Ok(())
        }
    }
    async fn load(&self, s: StageLoad) -> SvcResult<()> {
        self.add(format!("load {}", s.song.id));
        if self.broken.lock().unwrap().contains(&s.song.id) {
            Err(ApiError::new(ErrorCode::Internal, "damaged"))
        } else {
            Ok(())
        }
    }
    fn set_transport(&self, t: &Transport) {
        if t.playing {
            self.add("playing".into());
        }
    }
    fn set_mics(&self, _: &[MicConfig]) {}
    fn set_mic_fx(&self, _: &str, _: &VoiceFx) {}
    fn set_mic_gain(&self, _: &str, _: f32) {}
    fn set_singers(&self, _: &[SingerSlot], _: Difficulty) {}
    fn stop(&self) {
        self.add("stop".into());
    }
    fn subscribe(&self) -> tokio::sync::broadcast::Receiver<AudioEvent> {
        self.tx.subscribe()
    }
}
#[tokio::test]
async fn a_song_that_fails_to_load_waits_in_silence() {
    let audio = Engine::new();
    let s = start(Opts { native: true, audio: Some(audio.clone()), ..Default::default() }).await;
    let mut w = s.ws(json!({"kind": "stage"})).await;
    singing(&s, &mut w, "song-0").await;
    audio.wait("playing").await;
    w.send(Ws::enqueue("song-1")).await;
    w.send(Ws::enqueue("song-2")).await;
    w.room("queued", |r| queue(r) == ["song-1", "song-2"]).await;
    audio.broken.lock().unwrap().insert("song-1".into());
    audio.take();
    w.send(json!({"type": "skip"})).await;
    assert_eq!(w.error().await, "internal");
    // The autoplay countdown does not start, and it does not jump to the next song
    sleep(5000).await;
    let r = local(&s).await;
    assert_eq!(
        (&r["current"]["song"]["id"], &r["transport"]["playing"], queue(&r)),
        (&json!("song-1"), &json!(false), vec!["song-2"])
    );
    let log = audio.take();
    let after = &log[log.iter().position(|x| x == "load song-1").unwrap()..];
    assert_eq!(after, ["load song-1", "stop"], "the previous song is unloaded and nothing plays");
    // Press play to try again
    audio.broken.lock().unwrap().clear();
    w.send(json!({"type": "play"})).await;
    audio.wait("playing").await;
    assert_eq!(audio.take()[..2], ["load song-1", "playing"]);
    s.stop().await;
}
// A song without an intro: the screen starts first, and the sound comes after the four-second gap
#[tokio::test]
async fn a_song_without_an_intro_leaves_time_to_get_ready() {
    let audio = Engine::new();
    let s = start(Opts {
        native: true,
        audio: Some(audio.clone()),
        patch: json!({"party": {"start_countdown_s": 1}}),
        ..Default::default()
    })
    .await;
    let first = |song: &str, ms: u32| {
        let file = s.dir.join("library").join(song).join("chart.json");
        let mut c: Chart = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        (c.offset_ms, c.lines[0].start_ms) = (0, ms);
        c.lines.iter_mut().skip(1).for_each(|l| l.start_ms = l.start_ms.max(ms));
        std::fs::write(&file, serde_json::to_vec(&c).unwrap()).unwrap();
    };
    first("song-0", 2500);
    first("song-1", 9000);
    let position = || {
        let r = s.app().rooms.local().lock();
        (r.room.phase, r.room.transport.playing, r.position(now_ms()))
    };
    let mut w = s.ws(json!({"kind": "stage"})).await;
    w.send(Ws::enqueue("song-0")).await;
    w.room("singing", |r| r["phase"] == "singing").await;
    let (_, playing, at) = position();
    assert!(playing && (-1500.0..-1000.0).contains(&at), "{at}");
    // The engine reporting that it is stopped at the start does not end the gap early
    audio.tx.send(AudioEvent::Position { position_ms: 0.0, playing: false }).unwrap();
    sleep(300).await;
    assert!(position().2 < -500.0 && !audio.log.lock().unwrap().contains(&"playing".into()));
    // It can be paused during the gap, and counting continues on play
    w.send(json!({"type": "pause"})).await;
    becomes(&s, "paused", |r| r["transport"]["playing"] == false).await;
    let at = position().2;
    sleep(1500).await;
    assert!(
        at < 0.0 && position().2 == at && !audio.log.lock().unwrap().contains(&"playing".into())
    );
    w.send(json!({"type": "play"})).await;
    audio.wait("playing").await;
    assert!((0.0..200.0).contains(&position().2), "{}", position().2);
    // Singing again has the gap too; seeking further ahead does not wait
    w.send(json!({"type": "restart"})).await;
    becomes(&s, "restarted", |r| r["transport"]["position_ms"] == -1500.0).await;
    audio.take();
    w.send(json!({"type": "seek", "position_ms": 5000.0})).await;
    audio.wait("playing").await;
    assert!(position().2 >= 5000.0);
    // A song with a long enough intro starts as usual. Skip once more without waiting for the
    // previous score
    w.send(Ws::enqueue("song-1")).await;
    w.send(json!({"type": "skip"})).await;
    w.send(json!({"type": "skip"})).await;
    w.room("the next song", |r| r["phase"] == "singing" && r["current"]["song"]["id"] == "song-1")
        .await;
    assert!(position().2 >= 0.0);
    s.stop().await;
}
#[tokio::test]
async fn a_singer_who_joins_during_the_song_gets_a_microphone() {
    let s = start(Opts {
        native: true,
        audio: Some(Engine::new()),
        patch: quiet(),
        ..Default::default()
    })
    .await;
    let (a, _) = s.account("A", Role::Member).await;
    let (b, _) = s.account("B", Role::Member).await;
    let (pa, pb) = (
        s.get("/me", Some(&a)).await.1["profile"].clone(),
        s.get("/me", Some(&b)).await.1["profile"].clone(),
    );
    let mut w = s.ws(json!({"kind": "remote", "token": a})).await;
    singing(&s, &mut w, "song-0").await;
    let item = local(&s).await["current"]["id"].clone();
    let slot = |part: &str, p: &Value| json!({"part": part, "profile": p, "mic_id": null, "member_id": null});
    w.send(json!({"type": "update_item", "item_id": item, "key": null, "singers": [slot("a", &pa), slot("b", &pb)], "rate": null})).await;
    let r = w.room("two singers", |r| r["current"]["singers"].as_array().unwrap().len() == 2).await;
    let mics: HashSet<&str> = r["current"]["singers"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|x| x["mic_id"].as_str())
        .collect();
    assert_eq!(mics, HashSet::from(["mic-1", "mic-2"]));
    s.stop().await;
}
#[tokio::test]
async fn a_missing_microphone_does_not_block_other_settings() {
    let audio = Engine::new();
    let s = start(Opts { native: true, audio: Some(audio.clone()), ..Default::default() }).await;
    let (o, _) = s.owner().await;
    let mut w = s.ws(json!({"kind": "stage", "token": o})).await;
    *audio.no_device.lock().unwrap() = true;
    let r = s
        .call(
            Method::PATCH,
            "/settings",
            Some(&o),
            json!({"audio": {"master": 0.5}, "backgrounds": {"seconds": 33}}),
        )
        .await;
    assert_eq!((r.0.as_u16(), &r.1["backgrounds"]["seconds"]), (200, &json!(33)));
    w.until("the rest is applied", |m| {
        m["type"] == "backgrounds_changed" && m["backgrounds"]["settings"]["seconds"] == 33
    })
    .await;
    s.stop().await;
}

// ---- 3, 4 Registering automatic requests ----
fn import(url: &str) -> Value {
    json!({"source": {"type": "url", "url": url}, "title": "歌", "artist": null, "lang": null, "keep_video": null, "lyrics": null, "enqueue_room": "local"})
}
#[tokio::test]
async fn a_failed_import_still_joins_the_queue_after_a_retry() {
    let s = start(Opts { patch: quiet(), ..Default::default() }).await;
    let t = s.account("I", Role::Member).await.0;
    s.template();
    let mut w = s.ws(json!({"kind": "stage"})).await;
    let (_, job) =
        s.post("/imports", Some(&t), import("https://www.youtube.com/watch?v=fail")).await;
    let id = job["id"].as_str().unwrap().to_string();
    w.until("failed", |m| m["type"] == "job" && m["job"]["state"] == "failed").await;
    let q = local(&s).await["queue"].clone();
    assert_eq!((q.as_array().unwrap().len(), &q[0]["job_id"]), (1, &json!(id)), "its place stays");
    let r = s.post(&format!("/imports/{id}/retry"), Some(&t), Value::Null).await;
    assert!(r.0.is_success(), "{r:?}");
    w.room("queued after the retry", ready(1)).await;
    for _ in 0..100 {
        if s.app().waiting().is_empty() {
            break;
        }
        sleep(20).await;
    }
    assert!(s.app().waiting().is_empty());
    s.stop().await;
}
#[tokio::test]
async fn waiting_songs_survive_a_restart_until_they_are_cancelled() {
    let s = start(Opts { patch: quiet(), ..Default::default() }).await;
    let (t, pid) = s.account("I", Role::Member).await;
    let mut w = s.ws(json!({"kind": "stage"})).await;
    let (_, job) =
        s.post("/imports", Some(&t), import("https://www.youtube.com/watch?v=fail")).await;
    let id = job["id"].as_str().unwrap().to_string();
    w.until("failed", |m| m["type"] == "job" && m["job"]["state"] == "failed").await;
    drop(w);
    let s = start(Opts { dir: Some(s.pause().await), ..Default::default() }).await;
    assert_eq!(
        s.app()
            .waiting()
            .get(&id)
            .map(|l| l.iter().map(|w| w.who().unwrap().clone()).collect::<Vec<_>>()),
        Some(vec![pid])
    );
    s.stop().await;
}
#[tokio::test]
async fn everyone_who_shares_a_link_gets_the_song() {
    let s = start(Opts { patch: quiet(), ..Default::default() }).await;
    let (t, a) = s.account("A", Role::Member).await;
    let (_, b) = s.account("B", Role::Member).await;
    s.template();
    let mut w = s.ws(json!({"kind": "stage"})).await;
    let (_, job) =
        s.post("/imports", Some(&t), import("https://www.youtube.com/watch?v=fail")).await;
    let id = job["id"].as_str().unwrap().to_string();
    w.until("failed", |m| m["type"] == "job" && m["job"]["state"] == "failed").await;
    // The demo importer does not merge identical links, so register the second person directly.
    let (b2, room) = (b.clone(), s.app().rooms.local().id.clone());
    let by = s.app().db.read(move |c| kara_server::profiles::need(c, &b2)).await.unwrap();
    s.app().waiting().get_mut(&id).unwrap().push(Waiting {
        item: None,
        room,
        by: Some(by),
        trusted: false,
        since: now_ms(),
        wish: Default::default(),
    });
    s.post(&format!("/imports/{id}/retry"), Some(&t), Value::Null).await;
    let r = w.room("both requests", |r| r["queue"].as_array().unwrap().len() == 2).await;
    let who: HashSet<&str> = r["queue"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|i| i["requested_by"]["id"].as_str())
        .collect();
    assert_eq!(who, HashSet::from([a.as_str(), b.as_str()]));
    s.stop().await;
}
#[tokio::test]
async fn failed_imports_do_not_use_up_the_limit_of_a_guest() {
    let mut patch = quiet();
    patch["party"]["can_import"] = json!("everyone");
    let s = start(Opts { patch, ..Default::default() }).await;
    let mut w = s.ws(json!({"kind": "stage"})).await;
    let (g, _) = s.guest("G").await;
    for i in 0..8 {
        let r = s
            .post("/imports", Some(&g), import(&format!("https://www.youtube.com/watch?v=fail{i}")))
            .await;
        assert_eq!(r.0, 202, "{i}: {}", r.1);
        let id = r.1["id"].clone();
        w.until("failed", |m| {
            m["type"] == "job" && m["job"]["id"] == id && m["job"]["state"] == "failed"
        })
        .await;
    }
    s.stop().await;
}

// ---- 5 Unreadable does not mean deleted ----
async fn songs(s: &Server) -> Vec<(String, u32)> {
    let mut v = s
        .app()
        .db
        .read(|c| {
            Ok(c.prepare("SELECT id,play_count FROM songs ORDER BY id")?
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<Result<Vec<_>, _>>()?)
        })
        .await
        .unwrap();
    v.sort();
    v
}
#[tokio::test]
async fn songs_stay_when_the_library_cannot_be_read() {
    let s = start(Opts::default()).await;
    // The marker file exists only after the first scan finishes
    let (lib, away) = (s.dir.join("library"), s.dir.join("unplugged"));
    for _ in 0..200 {
        if lib.join(".kara-library").exists() {
            break;
        }
        sleep(20).await;
    }
    s.app()
        .db
        .write(|c| {
            for i in 0..3 {
                library::mark_played(c, &format!("song-{i}"))?;
            }
            Ok(())
        })
        .await
        .unwrap();
    let all: Vec<(String, u32)> = (0..3).map(|i| (format!("song-{i}"), 1)).collect();
    let scan = async || library::scan(&s.app().db, &lib, false).await;

    // One file is broken or in use
    let file = lib.join("song-0/song.json");
    let good = std::fs::read(&file).unwrap();
    std::fs::write(&file, b"{").unwrap();
    assert!(scan().await.unwrap().removed.is_empty());
    assert_eq!(songs(&s).await, all, "unreadable file");
    std::fs::write(&file, good).unwrap();

    // Drive disconnected: the folder is missing, has become empty, or holds only one newly imported
    // song
    std::fs::rename(&lib, &away).unwrap();
    assert!(scan().await.is_err());
    assert!(library::reindex(&s.app().db, &lib, "song-1").await.is_err());
    assert_eq!(songs(&s).await, all, "missing folder");
    std::fs::create_dir(&lib).unwrap();
    assert!(scan().await.unwrap().removed.is_empty());
    assert!(library::reindex(&s.app().db, &lib, "song-1").await.is_err());
    assert_eq!(songs(&s).await, all, "empty folder");
    copy(&away.join("song-0"), &lib.join("song-0"));
    assert!(scan().await.unwrap().removed.is_empty());
    assert_eq!(songs(&s).await, all, "another folder in the same place");

    // Everything is as before after reconnecting; only songs really deleted are removed
    std::fs::remove_dir_all(&lib).unwrap();
    std::fs::rename(&away, &lib).unwrap();
    std::fs::remove_dir_all(lib.join("song-2")).unwrap();
    assert_eq!(scan().await.unwrap().removed, ["song-2"]);
    assert_eq!(songs(&s).await, all[..2]);
    s.stop().await;
}
fn copy(from: &std::path::Path, to: &std::path::Path) {
    std::fs::create_dir_all(to).unwrap();
    for f in std::fs::read_dir(from)
        .unwrap()
        .flatten()
        .filter(|f| !f.file_name().to_string_lossy().contains(".tmp-"))
    {
        std::fs::copy(f.path(), to.join(f.file_name()))
            .unwrap_or_else(|e| panic!("{}: {e}", f.path().display()));
    }
}
#[tokio::test]
async fn an_empty_folder_at_start_keeps_the_library() {
    let s = start(Opts::default()).await;
    let lib = s.dir.join("library");
    for _ in 0..200 {
        if lib.join(".kara-library").exists() {
            break;
        }
        sleep(20).await;
    }
    let dir = s.pause().await;
    std::fs::rename(dir.join("library"), dir.join("unplugged")).unwrap();
    std::fs::create_dir(dir.join("library")).unwrap();
    let s = start(Opts { dir: Some(dir), ..Default::default() }).await;
    sleep(1500).await;
    assert_eq!(songs(&s).await.len(), 3);
    s.stop().await;
}

// ---- 8 Songs in the queue that no longer exist ----
#[tokio::test]
async fn songs_removed_by_a_scan_leave_the_queue() {
    let s = start(Opts { patch: quiet(), ..Default::default() }).await;
    let (o, _) = s.owner().await;
    let mut w = s.ws(json!({"kind": "stage", "token": o})).await;
    for i in 0..3 {
        w.send(Ws::enqueue(&format!("song-{i}"))).await;
    }
    w.room("queued", |r| r["queue"].as_array().unwrap().len() == 3).await;
    std::fs::remove_dir_all(s.dir.join("library/song-1")).unwrap();
    assert_eq!(s.post("/library/rescan", Some(&o), Value::Null).await.0, 200);
    w.room("song-1 is gone", |r| queue(r) == ["song-0", "song-2"]).await;
    // Switch to another library folder
    let other = s.dir.join("other");
    copy(&s.dir.join("library/song-2"), &other.join("song-2"));
    let r = s
        .call(
            Method::PATCH,
            "/settings",
            Some(&o),
            json!({"library_path": other.to_string_lossy()}),
        )
        .await;
    assert_eq!(r.0, 200, "{}", r.1);
    w.room("only the songs of the new folder", |r| queue(r) == ["song-2"]).await;
    s.stop().await;
}

// ---- 9 Main screen reload ----
async fn stage(s: &Server, code: &str) -> Ws {
    s.ws_as(json!({"kind": "stage"}), Some(code), &[]).await
}
#[tokio::test]
async fn a_refreshed_stage_keeps_the_sound_and_its_position() {
    let s = start(Opts { patch: quiet(), ..Default::default() }).await;
    let mut main = stage(&s, "client-key-main").await;
    let mut second = stage(&s, "client-key-second").await;
    let id = main.id.clone();
    second.room("first stage is the main one", |r| r["host"] == json!(id)).await;
    singing(&s, &mut main, "song-0").await;
    sleep(1700).await;
    let left = 20_000.0;
    main.send(json!({"type": "position", "position_ms": left, "playing": true})).await;
    sleep(300).await;
    drop(main);
    let off = |r: &Value, on: bool| {
        r["members"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["id"] == json!(id) && m["connected"] == json!(on))
    };
    let r = second.room("offline", |r| off(r, false)).await;
    assert_eq!(r["host"], json!(id), "no takeover during a refresh");
    sleep(2000).await;
    let mut main = stage(&s, "client-key-main").await;
    assert_eq!((&main.id, &main.room["host"]), (&id, &json!(id)));
    // The audio never stopped: the position reported by the main screen wins, and it is not pulled
    // back to the position at disconnect
    main.send(json!({"type": "position", "position_ms": left + 2400.0, "playing": true})).await;
    sleep(200).await;
    let p = s.app().rooms.local().lock().room.transport.position_at(now_ms());
    assert!((p - left - 2600.0).abs() < 500.0, "position {p}");
    s.stop().await;
}
#[tokio::test]
async fn a_seek_while_the_stage_was_away_wins() {
    let s = start(Opts { patch: quiet(), ..Default::default() }).await;
    let (o, _) = s.owner().await;
    let mut main = stage(&s, "client-key-main").await;
    let mut phone = s.ws(json!({"kind": "remote", "token": o})).await;
    singing(&s, &mut main, "song-0").await;
    drop(main);
    sleep(300).await;
    phone.send(json!({"type": "seek", "position_ms": 40_000.0})).await;
    becomes(&s, "moved", |r| r["transport"]["position_ms"].as_f64().unwrap() >= 40_000.0).await;
    let mut main = stage(&s, "client-key-main").await;
    main.send(json!({"type": "position", "position_ms": 3000.0, "playing": true})).await;
    sleep(200).await;
    let p = s.app().rooms.local().lock().room.transport.position_at(now_ms());
    assert!(p >= 39_000.0, "position {p}");
    s.stop().await;
}
#[tokio::test]
async fn another_stage_takes_over_when_asked_or_when_the_main_one_stays_away() {
    let s = start(Opts { patch: quiet(), ..Default::default() }).await;
    let mut main = stage(&s, "client-key-main").await;
    let mut second = stage(&s, "client-key-second").await;
    let mut phone = s.ws(json!({"kind": "remote"})).await;
    let (a, b) = (main.id.clone(), second.id.clone());
    singing(&s, &mut main, "song-0").await;
    phone.send(json!({"type": "make_main_stage"})).await;
    assert_eq!(phone.error().await, "forbidden");
    let before = s.app().rooms.local().lock().room.transport.position_at(now_ms());
    second.send(json!({"type": "make_main_stage"})).await;
    let r = main.room("second is the main stage", |r| r["host"] == json!(b)).await;
    assert!(
        (r["transport"]["position_ms"].as_f64().unwrap() - before).abs() < 1000.0
            && r["transport"]["playing"] == true,
        "{}",
        r["transport"]
    );
    main.send(json!({"type": "make_main_stage"})).await;
    becomes(&s, "and back", |r| r["host"] == json!(a)).await;
    // Reopen in another tab: the newly opened stage does not have to wait
    drop(main);
    phone
        .room("offline", |r| {
            r["members"]
                .as_array()
                .unwrap()
                .iter()
                .any(|m| m["id"] == json!(a) && m["connected"] == false)
        })
        .await;
    let third = s.ws(json!({"kind": "stage"})).await;
    assert_eq!(third.room["host"], json!(third.id));
    // The main screen did not come back: switch only after the waiting time
    let t = third.id.clone();
    drop(third);
    second
        .room("still waiting", |r| {
            r["host"] == json!(t)
                && r["members"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|m| m["id"] == json!(t) && m["connected"] == false)
        })
        .await;
    let end = tokio::time::Instant::now() + Duration::from_secs(20);
    while local(&s).await["host"] != json!(b) {
        assert!(tokio::time::Instant::now() < end, "nobody took over");
        sleep(250).await;
    }
    s.stop().await;
}

// ---- 10 Settings file ----
#[tokio::test]
async fn bad_settings_do_not_keep_the_server_from_starting() {
    let s = start(Opts::default()).await;
    let (o, _) = s.owner().await;
    assert_eq!(s.call(Method::PATCH, "/settings", Some(&o), json!({"locale": "ja"})).await.0, 200);
    let dir = s.pause().await;
    let file = dir.join("settings.json");
    // The certificate files are missing, and another value is unreasonable
    let mut v: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    v["network"]["https"] = json!("custom");
    (v["network"]["cert_path"], v["network"]["key_path"]) =
        (json!("C:/none/cert.pem"), json!("C:/none/key.pem"));
    v["import"]["max_video_height"] = json!(7);
    v["import"]["keep_original_audio"] = json!(false);
    std::fs::write(&file, v.to_string()).unwrap();
    let s = start(Opts { dir: Some(dir), ..Default::default() }).await;
    let n = s.app().settings();
    assert_eq!((n.setup_done, n.locale.as_str(), n.import.max_video_height), (true, "ja", 1080));
    assert_eq!(
        (n.network.https, n.network.cert_path.as_deref()),
        (HttpsMode::Custom, Some("C:/none/cert.pem")),
        "the certificate setting is kept"
    );
    let dir = s.pause().await;
    // Power cut midway through writing
    let good = std::fs::read(&file).unwrap();
    std::fs::write(&file, &good[..good.len() / 2]).unwrap();
    let s = start(Opts { dir: Some(dir), ..Default::default() }).await;
    let n = s.app().settings();
    assert_eq!((n.setup_done, n.locale.as_str()), (true, "ja"), "setup is not opened again");
    assert!(s.dir.join("settings.damaged.json").exists());
    s.stop().await;
}
#[test]
fn damaged_settings_without_a_backup_stop_with_an_explanation() {
    let dir = temp();
    std::fs::write(dir.join("settings.json"), b"{").unwrap();
    let e = settings::load(&kara_server::ServerConfig::new(&dir)).unwrap_err().to_string();
    assert!(e.contains("settings.json") && e.contains("first setup"), "{e}");
}

// ---- 11 Adjusted guide vocals and vocal assist are remembered ----
#[tokio::test]
async fn guide_vocals_are_kept_for_the_person_or_for_the_stage() {
    let s = start(Opts { patch: json!({"party": {"autoplay": false, "fair_queue": false, "singer_defaults": {"guide_level": 0.25}}}), ..Default::default() }).await;
    let (a, _) = s.account("A", Role::Member).await;
    let (b, _) = s.account("B", Role::Member).await;
    let own = async |who: &str, level: f64| {
        assert_eq!(send(s.req(Method::PATCH, "/me").bearer_auth(who).json(&json!({"singer": {"guide_level": level, "fill_in": false, "save_recordings": false, "public_scores": true}}))).await.0.as_u16(), 200)
    };
    own(&a, 0.25).await;
    own(&b, 0.5).await;
    let (mut a, bt) = (s.ws(json!({"kind": "remote", "token": a})).await, b.clone());
    let mut b = s.ws(json!({"kind": "remote", "token": b})).await;
    let mut host = s.ws(json!({"kind": "stage"})).await;
    let mix = local(&s).await["transport"]["mix"].clone();
    let is = |r: &Value, v: (f64, bool)| {
        r["transport"]["mix"]["lead"] == v.0 && r["transport"]["fill_in"] == v.1
    };
    // Someone at the host adjusts it for them; it counts for this song's singer
    let tune = async |host: &mut Ws, v: (f64, bool)| {
        let mut m = mix.clone();
        (m["lead"], m["instrumental"]) = (json!(v.0), json!(0.5));
        host.send(json!({"type": "set_mix", "mix": m})).await;
        host.send(json!({"type": "set_fill_in", "on": v.1})).await;
        becomes(&s, "tuned", |r| is(r, v)).await;
    };
    let sings = async |ws: &mut Ws, song: &str, want: (f64, bool)| {
        ws.send(Ws::enqueue(song)).await;
        ws.send(json!({"type": "play"})).await;
        becomes(&s, song, |r| r["phase"] == "singing" && r["current"]["song"]["id"] == song).await;
        let r = local(&s).await;
        assert!(is(&r, want), "{song}: {} instead of {want:?}", r["transport"]);
    };
    let skip = async |host: &mut Ws| {
        host.send(json!({"type": "skip"})).await;
        becomes(&s, "idle", |r| r["current"].is_null()).await;
    };

    sings(&mut a, "song-0", (0.25, false)).await;
    tune(&mut host, (0.75, true)).await;
    skip(&mut host).await;
    sings(&mut b, "song-1", (0.5, false)).await;
    tune(&mut host, (0.0, false)).await;
    skip(&mut host).await;
    // Someone not signed in gets the defaults, not anyone else's
    sings(&mut host, "song-2", (0.25, false)).await;
    assert_eq!(
        local(&s).await["transport"]["mix"]["instrumental"],
        0.5,
        "the other volumes belong to the stage"
    );
    skip(&mut host).await;
    sings(&mut a, "song-1", (0.75, true)).await;
    skip(&mut host).await;
    sings(&mut b, "song-0", (0.0, false)).await;
    skip(&mut host).await;
    own(&bt, 1.0).await;
    sings(&mut b, "song-2", (1.0, false)).await;
    skip(&mut host).await;

    assert_eq!(
        s.call(
            Method::PATCH,
            "/settings",
            Some(&s.owner().await.0),
            json!({"party": {"stage_tuning": "stage"}})
        )
        .await
        .0,
        200
    );
    sings(&mut a, "song-0", (0.25, false)).await;
    tune(&mut host, (0.6, true)).await;
    skip(&mut host).await;
    sings(&mut b, "song-1", (0.6, true)).await;
    s.stop().await;
}

// ---- 12 Search attempts counted per account ----
#[tokio::test]
async fn friends_behind_one_address_do_not_share_the_search_limit() {
    let s = start(Opts::default()).await;
    let (a, _) = s.account("A", Role::Member).await;
    let (b, _) = s.account("B", Role::Member).await;
    let search = async |t: &str| {
        send(s.req(Method::GET, "/search?q=x").bearer_auth(t).header(WAN.0, WAN.1)).await.0.as_u16()
    };
    let mut n = 0;
    while search(&a).await == 200 {
        n += 1;
        assert!(n < 100, "no limit");
    }
    assert!(n >= 30, "{n}");
    assert_eq!(search(&b).await, 200);
    s.stop().await;
}

// ---- 13 Singing again while waiting for scores ----
#[tokio::test]
async fn going_back_while_results_arrive_does_not_end_the_song() {
    let s = start(Opts::default()).await;
    let (t1, _) = s.account("Host", Role::Member).await;
    let (t2, _) = s.account("Two", Role::Member).await;
    let code =
        s.post("/rooms", Some(&t1), json!({"name": "線上", "mode": "chain"})).await.1["code"]
            .as_str()
            .unwrap()
            .to_string();
    let hello = |t: &str| json!({"kind": "singer", "room": code, "token": t});
    let mut a = s.ws(hello(&t1)).await;
    let _b = s.ws(hello(&t2)).await;
    a.send(Ws::enqueue("song-0")).await;
    a.room("singing", |r| r["phase"] == "singing").await;
    let room = s.app().rooms.all().into_iter().find(|r| !r.is_local).unwrap();
    for (what, playing) in
        [(json!({"type": "seek", "position_ms": 1000.0}), true), (json!({"type": "pause"}), false)]
    {
        a.send(json!({"type": "finished", "result": [result("song-0", "a", 90.0)]})).await;
        sleep(200).await;
        a.send(what).await;
        sleep(200).await;
        s.app().with_room(&room, |r, ctx, _| {
            // The song runs at least this much longer before ending by itself
            r.tick(&Ctx { now: ctx.now + 20_000.0, ..ctx.clone() }, &mut vec![]);
            assert_eq!((r.room.phase, r.room.transport.playing), (RoomPhase::Singing, playing));
        });
    }
    s.stop().await;
}

// ---- 14 A failed save is retried ----
#[tokio::test]
async fn a_failed_save_is_repeated() {
    let s = start(Opts { patch: quiet(), ..Default::default() }).await;
    let mut w = s.ws(json!({"kind": "stage"})).await;
    s.app().db.write(|c| Ok(c.execute_batch("CREATE TRIGGER full_i BEFORE INSERT ON rooms BEGIN SELECT RAISE(ABORT,'disk full'); END; CREATE TRIGGER full_u BEFORE UPDATE ON rooms BEGIN SELECT RAISE(ABORT,'disk full'); END;")?)).await.unwrap();
    w.send(Ws::enqueue("song-1")).await;
    w.room("queued", |r| queue(r) == ["song-1"]).await;
    sleep(2600).await;
    s.app()
        .db
        .write(|c| Ok(c.execute_batch("DROP TRIGGER full_i; DROP TRIGGER full_u;")?))
        .await
        .unwrap();
    sleep(2600).await;
    let saved: i64 = s
        .app()
        .db
        .read(|c| {
            Ok(c.query_row(
                "SELECT COUNT(*) FROM rooms WHERE is_local=1 AND json LIKE '%song-1%'",
                [],
                |r| r.get(0),
            )?)
        })
        .await
        .unwrap();
    assert_eq!(saved, 1);
    s.stop().await;
}

// ---- Rooms saved by old versions ----
#[tokio::test]
async fn a_room_saved_with_a_retired_option_still_loads() {
    let s = start(Opts { patch: quiet(), ..Default::default() }).await;
    let mut w = s.ws(json!({"kind": "stage"})).await;
    w.send(Ws::enqueue("song-1")).await;
    w.room("queued", |r| queue(r) == ["song-1"]).await;
    drop(w);
    let dir = s.pause().await;
    let n = rusqlite::Connection::open(dir.join("karaoke.db")).unwrap().execute(r#"UPDATE rooms SET json=replace(json,'"rate":','"chorus_only":true,"rate":') WHERE is_local=1 AND json LIKE '%"rate":%'"#, []).unwrap();
    assert_eq!(n, 1);
    let s = start(Opts { dir: Some(dir), ..Default::default() }).await;
    assert_eq!(queue(&local(&s).await), ["song-1"]);
    s.stop().await;
}

// ---- Zhuyin search ----
#[tokio::test]
async fn songs_are_found_by_zhuyin() {
    let s = start(Opts::default()).await;
    let (o, _) = s.owner().await;
    let find = async |q: &str| {
        let r = send(s.req(Method::GET, "/songs").query(&[("q", q)]).bearer_auth(&o)).await;
        assert_eq!(r.0, 200, "{}", r.1);
        r.1["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x["id"].as_str().unwrap().to_string())
            .collect::<Vec<_>>()
    };
    for q in ["ㄇㄅㄔ", "ㄇㄛˋ ㄅㄢ", "末ㄅㄔ", "ㄇㄅㄔ 北站"] {
        assert_eq!(find(q).await, ["song-0"], "{q}");
    }
    assert_eq!(find("ㄩㄊㄗ").await, ["song-1"]);
    assert_eq!(find("ㄌㄧㄣˊㄧˇㄑㄧㄥˊ").await, ["song-1"], "artist");
    assert!(find("ㄇㄅㄗ").await.is_empty());
    let u = s.get("/storage", Some(&o)).await.1;
    assert!(u["categories"].as_array().unwrap().iter().any(|x| x["id"] == "backgrounds"));
    s.stop().await;
}
