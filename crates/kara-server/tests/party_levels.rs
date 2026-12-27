//! 派對規則：每種權限、每種身分，以及開始倒數、主機名稱、新使用者的初始值。
mod common;
use common::*;
use kara_core::*;
use kara_server::{library, rooms::RoomCell, settings};
use reqwest::Method;
use serde_json::{Value, json};
use std::{sync::Arc, time::Duration};

async fn party(s: &Server, owner: &str, v: Value) -> Value {
    let r = s.call(Method::PATCH, "/settings", Some(owner), json!({"party": v})).await;
    assert_eq!(r.0, 200, "{}", r.1);
    r.1["party"].clone()
}
/// 直接在房間裡執行，回傳有沒有權限。其他錯誤代表測試寫錯。
fn may(s: &Server, room: &Arc<RoomCell>, id: &str, m: Value) -> bool {
    let what = m.to_string();
    match s.app().with_room(room, |r, ctx, _| r.apply(id, serde_json::from_value(m).unwrap(), ctx))
    {
        Ok(()) => true,
        Err(e) if e.code == ErrorCode::Forbidden => false,
        Err(e) => panic!("{what}: {e}"),
    }
}
struct Cast {
    room: Arc<RoomCell>,
    owner: String,
    tokens: Vec<(&'static str, String)>,
    ids: Vec<(&'static str, String)>,
    _open: Vec<Ws>,
}
/// 房主點了三首，第一首正在唱。`online` 時房主不在，房間由另一個成員建立。
async fn cast(s: &Server) -> Cast {
    let (owner, _) = s.owner().await;
    let (member, _) = s.account("M", Role::Member).await;
    let (other, _) = s.account("X", Role::Member).await;
    let (guest, _) = s.guest("G").await;
    let mut x = s.ws_as(json!({"kind": "remote", "token": other}), None, &[LAN]).await;
    let screen = s.ws(json!({"kind": "stage"})).await;
    let mut open = vec![];
    let mut ids = vec![("screen", screen.id.clone())];
    for (n, t) in [("owner", &owner), ("member", &member), ("guest", &guest)] {
        let w = s.ws_as(json!({"kind": "remote", "token": t}), None, &[LAN]).await;
        ids.push((n, w.id.clone()));
        open.push(w);
    }
    // 成員用自己的裝置打開舞台，不會因此變成主機
    let w = s.ws_as(json!({"kind": "stage", "token": member}), None, &[LAN]).await;
    ids.push(("member's stage", w.id.clone()));
    open.push(w);
    for i in 0..3 {
        x.send(Ws::enqueue(&format!("song-{i}"))).await;
    }
    x.send(json!({"type": "play"})).await;
    x.room("ready to test", |r| {
        r["phase"] == "singing" && r["queue"].as_array().unwrap().len() == 2
    })
    .await;
    open.extend([x, screen]);
    Cast {
        room: s.app().rooms.local().clone(),
        owner: owner.clone(),
        tokens: vec![("owner", owner), ("member", member), ("guest", guest)],
        ids,
        _open: open,
    }
}
fn expected(level: &str, who: &str) -> bool {
    match who {
        "owner" | "screen" => true,
        "guest" => level == "everyone",
        _ => level != "owner",
    }
}

#[tokio::test]
async fn every_permission_for_every_role() {
    let s = start(Opts {
        patch: json!({"party": {"autoplay": false, "show_result_ms": 60000}}),
        ..Default::default()
    })
    .await;
    let c = cast(&s).await;
    let first = |s: &Server| s.app().rooms.local().lock().room.queue[0].id.clone();
    for level in ["owner", "members", "everyone"] {
        for rule in [
            "can_skip",
            "can_reorder",
            "can_control",
            "can_sing",
            "can_clear",
            "can_lock",
            "can_insert",
        ] {
            // 其他權限設成相反的極端，確定每個動作只看自己的規則
            let rest = if level == "everyone" { "owner" } else { "everyone" };
            let mut v = json!({"can_skip": rest, "can_reorder": rest, "can_control": rest, "can_sing": rest, "can_clear": rest, "can_lock": rest, "can_insert": rest, "can_import": rest});
            v[rule] = json!(level);
            assert_eq!(party(&s, &c.owner, v).await[rule], level);
            for (who, id) in &c.ids {
                let actions = match rule {
                    "can_skip" => vec![
                        json!({"type": "seek", "position_ms": 1000.0}),
                        json!({"type": "restart"}),
                        json!({"type": "set_loop", "loop_ms": null}),
                    ],
                    "can_reorder" => vec![
                        json!({"type": "move_item", "item_id": first(&s), "index": 1}),
                        json!({"type": "shuffle_queue"}),
                    ],
                    "can_control" => vec![
                        json!({"type": "set_key", "key": 1}),
                        json!({"type": "pause"}),
                        json!({"type": "play"}),
                        json!({"type": "set_rate", "rate": 1.0}),
                        json!({"type": "update_item", "item_id": first(&s), "key": 2, "rate": null, "singers": null}),
                    ],
                    "can_sing" => vec![json!({"type": "sing_now", "replace": "a"})],
                    "can_clear" => vec![
                        json!({"type": "dequeue", "item_id": first(&s)}),
                        json!({"type": "clear_queue"}),
                    ],
                    "can_lock" => vec![
                        json!({"type": "lock_queue", "on": true}),
                        json!({"type": "lock_queue", "on": false}),
                    ],
                    _ => vec![],
                };
                // 沒有人登入的主機畫面沒有可以上場的人
                if rule == "can_sing" && *who == "screen" {
                    continue;
                }
                for a in actions {
                    // 正在播放時按播放不改變什麼，不需要權限
                    if a["type"] == "play" {
                        c.room.lock().room.transport.playing = false;
                    }
                    let ok = may(&s, &c.room, id, a.clone());
                    assert_eq!(ok, expected(level, who), "{rule}={level}, {who}: {a}");
                    if ok && rule == "can_clear" {
                        assert!(may(&s, &c.room, id, json!({"type": "undo_queue"})));
                    }
                }
                if rule == "can_insert" {
                    let ok =
                        !matches!(insert(&s, &c, id).await, Err(e) if e == ErrorCode::Forbidden);
                    assert_eq!(ok, expected(level, who), "{rule}={level}, {who}");
                }
            }
        }
        // 匯入是網址，不經過房間
        for (rule, patch) in [
            ("can_import", json!({"can_once": "owner", "can_import": level})),
            ("can_once", json!({"can_once": level, "can_import": "owner"})),
        ] {
            party(&s, &c.owner, patch).await;
            for (who, t) in &c.tokens {
                let post = async |p: &str, b: Value| {
                    send(s.req(Method::POST, p).bearer_auth(t).header(LAN.0, LAN.1).json(&b)).await
                };
                let add = |temporary: bool| json!({"source": {"type": "url", "url": format!("https://www.youtube.com/watch?v={rule}{level}{who}{temporary}")}, "temporary": temporary});
                let r =
                    post("/import/resolve", json!({"text": "https://www.youtube.com/watch?v=abc"}))
                        .await;
                assert_eq!(r.0 != 403, expected(level, who), "{rule}={level}, {who}: {}", r.1);
                // 可以匯入的人也可以點一次；只能點一次的人不能留在曲庫
                assert_eq!(
                    post("/imports", add(true)).await.0 == 202,
                    expected(level, who),
                    "once, {rule}={level}, {who}"
                );
                let keeps = if rule == "can_import" {
                    expected(level, who)
                } else {
                    expected("owner", who)
                };
                assert_eq!(
                    post("/imports", add(false)).await.0 == 202,
                    keeps,
                    "keep, {rule}={level}, {who}"
                );
            }
        }
    }
    s.stop().await;
}
/// 插播一首，成功時再拿掉。
async fn insert(s: &Server, c: &Cast, id: &str) -> Result<(), ErrorCode> {
    let profile = c.room.lock().member(id).unwrap().profile.clone();
    let song = s.app().db.read(|c| kara_server::library::need(c, "song-1")).await.unwrap();
    let item: QueueItem = serde_json::from_value(json!({"id": kara_server::util::new_id(), "song": song, "requested_by": profile, "singers": [], "key": 0, "rate": 1.0, "added_at": 0.0})).unwrap();
    let new = item.id.clone();
    s.app().with_room(&c.room, |r, ctx, _| {
        r.enqueue(Some(id), false, item, Default::default(), true, ctx).map_err(|e| e.code)?;
        assert_eq!(r.room.queue[0].id, new, "next in line");
        r.room.queue.remove(0);
        Ok(())
    })
}

#[tokio::test]
async fn skipping_and_playing_now_follow_their_rules() {
    let s = start(Opts {
        patch: json!({"party": {"autoplay": false, "show_result_ms": 60000}}),
        ..Default::default()
    })
    .await;
    let c = cast(&s).await;
    let id = |n: &str| c.ids.iter().find(|i| i.0 == n).unwrap().1.clone();
    let next = c.room.lock().room.queue[0].id.clone();
    // 立即播放會切掉正在唱的人，兩種權限都要有
    party(&s, &c.owner, json!({"can_insert": "everyone", "can_skip": "owner"})).await;
    assert!(!may(&s, &c.room, &id("member"), json!({"type": "play_now", "item_id": next})));
    party(&s, &c.owner, json!({"can_insert": "owner", "can_skip": "everyone"})).await;
    assert!(!may(&s, &c.room, &id("member"), json!({"type": "play_now", "item_id": next})));
    assert!(may(&s, &c.room, &id("guest"), json!({"type": "skip"})));
    s.stop().await;
}

#[tokio::test]
async fn your_own_song_stays_yours() {
    let s = start(Opts { patch: json!({"party": {"autoplay": false, "can_skip": "owner", "can_control": "owner", "can_clear": "owner", "can_reorder": "owner", "can_insert": "owner", "can_lock": "owner"}}), ..Default::default() }).await;
    let (g, _) = s.guest("G").await;
    let mut w = s.ws_as(json!({"kind": "remote", "token": g}), None, &[LAN]).await;
    let _screen = s.ws(json!({"kind": "stage"})).await;
    for i in 0..2 {
        w.send(Ws::enqueue(&format!("song-{i}"))).await;
    }
    w.send(json!({"type": "play"})).await;
    let r = w
        .room("singing", |r| r["phase"] == "singing" && r["queue"].as_array().unwrap().len() == 1)
        .await;
    let (room, item) = (s.app().rooms.local().clone(), &r["queue"][0]["id"]);
    for m in [
        json!({"type": "pause"}),
        json!({"type": "play"}),
        json!({"type": "set_key", "key": -2}),
        json!({"type": "seek", "position_ms": 500.0}),
        json!({"type": "restart"}),
        json!({"type": "update_item", "item_id": item, "key": 3, "rate": null, "singers": null}),
        json!({"type": "dequeue", "item_id": item}),
        json!({"type": "undo_queue"}),
        json!({"type": "skip"}),
    ] {
        assert!(may(&s, &room, &w.id, m.clone()), "{m}");
    }
    s.stop().await;
}

#[tokio::test]
async fn the_host_of_an_online_room_keeps_every_right() {
    let all = json!({"can_skip": "owner", "can_control": "owner", "can_clear": "owner", "can_reorder": "owner", "can_insert": "owner", "can_lock": "owner"});
    let s = start(Opts { patch: json!({"party": all}), ..Default::default() }).await;
    let (h, _) = s.account("H", Role::Member).await;
    let (m, _) = s.account("M", Role::Member).await;
    let code = s.post("/rooms", Some(&h), json!({"name": "線上", "mode": "turns"})).await.1["code"]
        .as_str()
        .unwrap()
        .to_string();
    let hello = |t: &str| json!({"kind": "singer", "room": code, "token": t});
    let host = s.ws(hello(&h)).await;
    let mut member = s.ws(hello(&m)).await;
    assert_eq!(member.room["is_local"], false, "{}", member.room);
    member.send(Ws::enqueue("song-0")).await;
    member.send(Ws::enqueue("song-1")).await;
    member.send(Ws::enqueue("song-2")).await;
    member
        .room("singing", |r| r["phase"] == "singing" && r["queue"].as_array().unwrap().len() == 2)
        .await;
    let room = s.app().rooms.all().into_iter().find(|r| !r.is_local).unwrap();
    for m in [
        json!({"type": "shuffle_queue"}),
        json!({"type": "lock_queue", "on": true}),
        json!({"type": "clear_queue"}),
    ] {
        assert!(!may(&s, &room, &member.id, m.clone()), "member: {m}");
        assert!(may(&s, &room, &host.id, m.clone()), "host: {m}");
    }
    assert!(may(&s, &room, &host.id, json!({"type": "seek", "position_ms": 900.0})));
    s.stop().await;
}

#[tokio::test]
async fn a_locked_queue_stops_members_only_when_the_owner_says_so() {
    let s =
        start(Opts { patch: json!({"party": {"autoplay": false}}), ..Default::default() }).await;
    let (o, _) = s.owner().await;
    let (m, _) = s.account("M", Role::Member).await;
    let (g, _) = s.guest("G").await;
    let mut owner = s.ws(json!({"kind": "remote", "token": o})).await;
    let mut member = s.ws_as(json!({"kind": "remote", "token": m}), None, &[LAN]).await;
    let mut guest = s.ws_as(json!({"kind": "remote", "token": g}), None, &[LAN]).await;
    owner.send(json!({"type": "lock_queue", "on": true})).await;
    owner.room("locked", |r| r["queue_locked"] == true).await;
    let mut n = 0;
    for (level, open) in [("members", true), ("everyone", true), ("owner", false)] {
        party(&s, &o, json!({"can_lock": level})).await;
        guest.send(Ws::enqueue("song-0")).await;
        assert_eq!(guest.error().await, "queue_locked", "{level}");
        member.send(Ws::enqueue("song-0")).await;
        if open {
            n += 1;
            member.room("added", |r| r["queue"].as_array().unwrap().len() == n).await;
        } else {
            assert_eq!(member.error().await, "queue_locked");
        }
    }
    owner.send(Ws::enqueue("song-0")).await;
    owner.room("the owner still can", |r| r["queue"].as_array().unwrap().len() == n + 1).await;
    s.stop().await;
}

// ---- 舊的設定與訊息 ----
#[tokio::test]
async fn old_names_are_still_understood() {
    let dir = temp();
    let old = json!({"scenario": "console", "setup_done": true, "party": {"guests_can_skip": true, "guests_can_import": false, "guests_can_insert": false, "guests_can_control": true, "max_per_person": 4}});
    std::fs::write(dir.join("settings.json"), old.to_string()).unwrap();
    let p = settings::load(&kara_server::ServerConfig::new(&dir)).unwrap().party;
    use PartyLevel::*;
    assert_eq!(
        (p.can_skip, p.can_once, p.can_import, p.can_insert, p.can_reorder, p.can_control),
        (Everyone, Members, Members, Members, Members, Everyone)
    );
    assert_eq!(
        (p.can_clear, p.can_lock, p.start_countdown_s, p.host_name.as_str(), p.max_per_person),
        (Members, Members, 4, PRODUCT_NAME, Some(4))
    );
    // 點一次以前算在匯入裡。「所有人」是當時的預設值：點一次照舊，匯入改用現在的預設值；選過的限制不變
    for (old, once, keep) in
        [("everyone", Everyone, Members), ("members", Members, Members), ("owner", Owner, Owner)]
    {
        std::fs::write(
            dir.join("settings.json"),
            json!({"scenario": "console", "setup_done": true, "party": {"can_import": old}})
                .to_string(),
        )
        .unwrap();
        let p = settings::load(&kara_server::ServerConfig::new(&dir)).unwrap().party;
        assert_eq!((p.can_once, p.can_import), (once, keep), "{old}");
    }
    let now = json!({"scenario": "console", "setup_done": true, "party": {"can_once": "owner", "can_import": "everyone"}});
    std::fs::write(dir.join("settings.json"), now.to_string()).unwrap();
    let p = settings::load(&kara_server::ServerConfig::new(&dir)).unwrap().party;
    assert_eq!((p.can_once, p.can_import), (Owner, Everyone));
    // 新舊名稱同時存在：以新的為準，不會讀不進來
    let both = json!({"scenario": "console", "setup_done": true, "party": {"guests_can_insert": true, "can_insert": "owner", "guests_can_skip": true}});
    std::fs::write(dir.join("settings.json"), both.to_string()).unwrap();
    let p = settings::load(&kara_server::ServerConfig::new(&dir)).unwrap().party;
    assert_eq!((p.can_insert, p.can_skip), (Owner, Everyone));
    // 舊版的房間狀態
    let p: PartySettings = serde_json::from_value(
        json!({"guests_can_skip": true, "guests_can_import": false, "autoplay": false}),
    )
    .unwrap();
    assert_eq!(
        (p.can_skip, p.can_import, p.can_reorder, p.autoplay),
        (Everyone, Members, Members, false)
    );
    // 舊版網頁送來的設定
    let s = start(Opts::default()).await;
    let (o, _) = s.owner().await;
    let p = party(&s, &o, json!({"guests_can_reorder": true, "guests_can_import": false})).await;
    assert_eq!(
        (&p["can_reorder"], &p["can_import"], p.get("guests_can_reorder")),
        (&json!("everyone"), &json!("members"), None)
    );
    for bad in [
        json!({"can_skip": "guests"}),
        json!({"guests_can_fly": true}),
        json!({"start_countdown_s": 16}),
        json!({"host_name": "x".repeat(41)}),
        json!({"singer_defaults": {"guide_level": 9.0}}),
    ] {
        assert_eq!(
            s.call(Method::PATCH, "/settings", Some(&o), json!({"party": bad})).await.0,
            400,
            "{bad}"
        );
    }
    s.stop().await;
}

// ---- 開始倒數、主機名稱、初始值 ----
#[tokio::test]
async fn the_countdown_can_be_changed_or_switched_off() {
    let s = start(Opts { patch: json!({"party": {"start_countdown_s": 0}}), ..Default::default() })
        .await;
    let (o, _) = s.owner().await;
    let mut w = s.ws(json!({"kind": "stage", "token": o})).await;
    w.send(Ws::enqueue("song-0")).await;
    w.room("ready", |r| r["phase"] == "ready" && r["party"]["start_countdown_s"] == 0).await;
    tokio::time::sleep(Duration::from_millis(4800)).await;
    assert_eq!(
        s.get("/rooms/local", None).await.1["phase"],
        "ready",
        "waits for someone to press start"
    );
    // 倒數中改設定：照新的秒數重新倒數
    let t = tokio::time::Instant::now();
    party(&s, &o, json!({"start_countdown_s": 2})).await;
    // 電腦忙的時候儲存設定本身就要一會兒，不算在上限裡
    let saved = tokio::time::Instant::now();
    w.room("started", |r| r["phase"] == "singing").await;
    assert!(
        t.elapsed().as_millis() >= 1700 && saved.elapsed().as_millis() < 3500,
        "{:?} {:?}",
        t.elapsed(),
        saved.elapsed()
    );
    // 不倒數時按開始
    party(&s, &o, json!({"start_countdown_s": 0, "autoplay": false})).await;
    w.send(Ws::enqueue("song-1")).await;
    w.send(json!({"type": "skip"})).await;
    w.send(json!({"type": "play"})).await;
    w.room("started by hand", |r| {
        r["phase"] == "singing" && r["current"]["song"]["id"] == "song-1"
    })
    .await;
    s.stop().await;
}
#[tokio::test]
async fn the_host_name_is_shown_and_can_be_reset() {
    let s = start(Opts::default()).await;
    let (o, _) = s.owner().await;
    let mut w = s.ws(json!({"kind": "stage", "token": o})).await;
    assert_eq!(
        (&w.room["name"], &s.get("/info", None).await.1["host_name"]),
        (&json!(PRODUCT_NAME), &json!(PRODUCT_NAME))
    );
    party(&s, &o, json!({"host_name": " 小明的包廂 "})).await;
    w.room("renamed", |r| r["name"] == "小明的包廂" && r["party"]["host_name"] == "小明的包廂")
        .await;
    assert_eq!(s.get("/info", None).await.1["host_name"], "小明的包廂");
    assert_eq!(party(&s, &o, json!({"host_name": "  "})).await["host_name"], PRODUCT_NAME);
    s.stop().await;
}
#[tokio::test]
async fn new_people_start_with_the_settings_of_the_host() {
    let s = start(Opts {
        patch: json!({"features": {"approve_accounts": false}}),
        ..Default::default()
    })
    .await;
    let (o, _) = s.owner().await;
    let (old, _) = s.guest("Old").await;
    party(&s, &o, json!({"singer_defaults": {"guide_level": 0.5, "fill_in": true}})).await;
    let singer = async |t: &str| {
        let v = s.get("/me", Some(t)).await.1["singer"].clone();
        (v["guide_level"].clone(), v["fill_in"].clone())
    };
    let want = (json!(0.5), json!(true));
    let (g, _) = s.guest("New").await;
    assert_eq!(singer(&g).await, want);
    let (st, v) =
        s.post("/profiles", Some(&o), json!({"name": "Member", "pin": null, "avatar": null})).await;
    assert_eq!(st, 201, "{v}");
    let t = v["token"].as_str().unwrap();
    assert_eq!(singer(t).await, want);
    let (a, b) = singer(&old).await;
    assert!((a.as_f64().unwrap() - 0.15).abs() < 1e-6 && b == false, "existing people keep theirs");
    // 訪客轉成成員時保留自己的設定
    let (st, v) =
        s.post("/profiles", Some(&old), json!({"name": "Kept", "pin": null, "avatar": null})).await;
    assert_eq!(st, 201, "{v}");
    assert_eq!(singer(v["token"].as_str().unwrap()).await.1, false);
    s.stop().await;
}

// ---- 手機反應 ----
/// 送出一串反應，回傳舞台實際收到的。
async fn react(
    s: &Server,
    room: &Arc<RoomCell>,
    from: &str,
    stage: &mut Ws,
    all: &[&str],
) -> Vec<String> {
    for e in all {
        s.app()
            .with_room(room, |r, ctx, _| {
                r.apply(from, ClientMessage::Reaction { emoji: (*e).into() }, ctx)
            })
            .unwrap();
    }
    stage.send(json!({"type": "ping", "t": 1.0})).await;
    let mut got = vec![];
    loop {
        let m = stage.next().await;
        if m["type"] == "pong" {
            return got;
        }
        if m["type"] == "reaction" {
            got.push(m["emoji"].as_str().unwrap().to_string());
        }
    }
}
#[tokio::test]
async fn reactions_follow_the_host_and_the_singer() {
    let s = start(Opts { patch: json!({"party": {"autoplay": false, "can_control": "owner", "show_result_ms": 60000}}), ..Default::default() }).await;
    let (owner, _) = s.owner().await;
    let (member, _) = s.account("M", Role::Member).await;
    let (guest, _) = s.guest("G").await;
    let mut stage = s.ws(json!({"kind": "stage"})).await;
    let mut m = s.ws_as(json!({"kind": "remote", "token": member}), None, &[LAN]).await;
    let mut g = s.ws_as(json!({"kind": "remote", "token": guest}), None, &[LAN]).await;
    let room = s.app().rooms.local().clone();
    let (mid, gid) = (m.id.clone(), g.id.clone());
    assert_eq!(m.room["party"]["reactions"], "full");
    assert_eq!(react(&s, &room, &gid, &mut stage, &["fire", "star"]).await, ["fire", "star"]);
    // 不能把文字送上舞台
    for bad in ["", "hello", "🔥", "Fire", " fire"] {
        g.send(json!({"type": "reaction", "emoji": bad})).await;
        assert_eq!(g.error().await, "invalid_input", "{bad}");
    }
    // 房主改了，每個人馬上知道
    party(&s, &owner, json!({"reactions": "off"})).await;
    g.room("off", |r| r["party"]["reactions"] == "off").await;
    assert!(react(&s, &room, &gid, &mut stage, &["fire"]).await.is_empty());
    party(&s, &owner, json!({"reactions": "float"})).await;
    assert_eq!(react(&s, &room, &gid, &mut stage, &["heart"]).await, ["heart"]);
    // 點歌時就說不要
    let mut quiet = Ws::enqueue("song-0");
    quiet["reactions"] = json!(false);
    m.send(quiet).await;
    m.send(Ws::enqueue("song-1")).await;
    let r = m.room("two songs", |r| r["queue"].as_array().unwrap().len() == 2).await;
    assert_eq!(
        (&r["queue"][0]["reactions"], &r["queue"][1]["reactions"]),
        (&json!(false), &json!(true))
    );
    let item = r["queue"][0]["id"].clone();
    let set = |on: bool| json!({"type": "update_item", "item_id": item, "key": null, "rate": null, "scoring": null, "singers": null, "reactions": on});
    // 還沒輪到這首，不影響
    assert_eq!(react(&s, &room, &gid, &mut stage, &["clap"]).await, ["clap"]);
    m.send(json!({"type": "play"})).await;
    m.room("singing", |r| r["phase"] == "singing").await;
    assert!(react(&s, &room, &gid, &mut stage, &["clap"]).await.is_empty());
    // 別人不能替他打開，本人唱到一半也能改
    assert!(!may(&s, &room, &gid, set(true)));
    assert!(may(&s, &room, &mid, set(true)));
    assert_eq!(react(&s, &room, &gid, &mut stage, &["clap"]).await, ["clap"]);
    assert!(may(&s, &room, &mid, set(false)));
    // 其他設定不會動到它
    assert!(may(
        &s,
        &room,
        &mid,
        json!({"type": "update_item", "item_id": item, "key": 1, "rate": null, "scoring": null, "singers": null})
    ));
    assert!(!room.lock().room.current.as_ref().unwrap().reactions);
    // 唱完就能拍手
    m.send(json!({"type": "skip"})).await;
    m.room("next", |r| r["current"]["id"] != item).await;
    assert_eq!(react(&s, &room, &gid, &mut stage, &["clap"]).await, ["clap"]);
    s.stop().await;
}
#[tokio::test]
async fn too_many_reactions_are_dropped() {
    let s = start(Opts::default()).await;
    let mut stage = s.ws(json!({"kind": "stage"})).await;
    let (a, b) = (s.ws(json!({"kind": "remote"})).await, s.ws(json!({"kind": "remote"})).await);
    let room = s.app().rooms.local().clone();
    let n = react(&s, &room, &a.id, &mut stage, &["fire"; 60]).await.len();
    assert!((12..=16).contains(&n), "{n}");
    // 每個人分開計算，過一會兒又能送
    assert_eq!(react(&s, &room, &b.id, &mut stage, &["heart"; 3]).await.len(), 3);
    tokio::time::sleep(Duration::from_millis(600)).await;
    let n = react(&s, &room, &a.id, &mut stage, &["fire"; 30]).await.len();
    assert!((4..=8).contains(&n), "{n}");
    s.stop().await;
}

// ---- 歌曲長度上限 ----
async fn ended(s: &Server, t: &str, id: &Value) -> Value {
    for _ in 0..400 {
        let j = s.get(&format!("/imports/{}", id.as_str().unwrap()), Some(t)).await.1;
        if j["state"] == "done" || j["state"] == "failed" {
            return j;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the import does not end");
}
#[tokio::test]
async fn long_songs_are_refused_except_for_the_owner() {
    let s = start(Opts {
        patch: json!({"party": {"autoplay": false, "can_import": "everyone"}}),
        ..Default::default()
    })
    .await;
    s.template();
    let (o, _) = s.owner().await;
    let (g, _) = s.guest("G").await;
    for bad in [4, 31] {
        assert_eq!(
            s.call(
                Method::PATCH,
                "/settings",
                Some(&o),
                json!({"party": {"max_song_minutes": bad}})
            )
            .await
            .0,
            400
        );
    }
    let mut w = s.ws_as(json!({"kind": "remote", "token": g}), None, &[LAN]).await;
    assert_eq!(w.room["party"]["max_song_minutes"], 30);
    party(&s, &o, json!({"max_song_minutes": 10})).await;
    w.room("the new limit", |r| r["party"]["max_song_minutes"] == 10).await;

    // 用戶端自己寫的上限不算
    let long = json!({"source": {"type": "url", "url": "https://www.youtube.com/watch?v=long"}, "temporary": true, "max_minutes": 30});
    let (st, j) = s.post("/imports", Some(&g), long.clone()).await;
    assert_eq!(st, 202, "{j}");
    let j = ended(&s, &g, &j["id"]).await;
    assert_eq!(
        (&j["state"], &j["error"]["code"], &j["error"]["limit"]["max"]),
        (&json!("failed"), &json!("song_too_long"), &json!(10))
    );
    let b = s.post("/imports/batch", Some(&g), json!({"items": [long, {"source": {"type": "url", "url": "https://www.youtube.com/watch?v=ok"}}]})).await.1;
    assert_eq!(ended(&s, &g, &b[0]["id"]).await["error"]["code"], "song_too_long");
    assert_eq!(ended(&s, &g, &b[1]["id"]).await["state"], "done");
    let mine = s.post("/imports", Some(&o), long).await.1;
    assert_eq!(ended(&s, &o, &mine["id"]).await["state"], "done");
    // 放寬之後再試，用新的上限
    party(&s, &o, json!({"max_song_minutes": 25})).await;
    assert_eq!(
        s.post(&format!("/imports/{}/retry", j["id"].as_str().unwrap()), Some(&g), json!({}))
            .await
            .0,
        202
    );
    assert_eq!(ended(&s, &g, &j["id"]).await["state"], "done");
    party(&s, &o, json!({"max_song_minutes": 10})).await;

    // 曲庫裡的歌
    s.app()
        .db
        .write(|c| {
            let mut x = library::need(c, "song-0")?;
            x.duration_ms = 11 * 60_000;
            Ok(c.execute(
                "UPDATE songs SET json=?1 WHERE id='song-0'",
                [serde_json::to_string(&x)?],
            )?)
        })
        .await
        .unwrap();
    w.send(Ws::enqueue("song-0")).await;
    let e = w.until("error", |m| m["type"] == "error").await;
    assert_eq!(
        (&e["error"]["code"], &e["error"]["limit"]["max"]),
        (&json!("song_too_long"), &json!(10))
    );
    w.send(Ws::enqueue("song-1")).await;
    w.room("the short one", |r| r["queue"].as_array().unwrap().len() == 1).await;
    let mut boss = s.ws_as(json!({"kind": "remote", "token": o}), None, &[LAN]).await;
    boss.send(Ws::enqueue("song-0")).await;
    w.room("the owner may", |r| r["queue"].as_array().unwrap().len() == 2).await;
    s.stop().await;
}
