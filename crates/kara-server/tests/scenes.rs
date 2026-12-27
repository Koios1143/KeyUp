//! Usage scenarios: switch everything at once, remember it, and never cross the security rules.
mod common;
use common::*;
use kara_core::*;
use serde_json::{Value, json};

async fn go(s: &Server, owner: &str, body: Value) -> (u16, Value) {
    let (st, v) = s.post("/settings/scenes", Some(owner), body).await;
    (st.as_u16(), v)
}
fn scene<'a>(v: &'a Value, id: &str) -> &'a Value {
    v["scenes"].as_array().unwrap().iter().find(|x| x["id"] == id).unwrap()
}

#[tokio::test]
async fn the_preview_is_exactly_what_happens() {
    let s = start(Opts::default()).await;
    let (owner, member) = (s.owner().await.0, s.account("M", Role::Member).await.0);
    assert_eq!(s.get("/settings/scenes", Some(&member)).await.0, 403);
    assert_eq!(go(&s, &member, json!({"scenario": "party"})).await.0, 403);
    assert_eq!(s.get("/settings/scenes", None).await.0, 401);
    assert_eq!(
        s.call(reqwest::Method::PATCH, "/me", Some(&owner), json!({"pin": "432100"})).await.0,
        200
    );
    let file = s.dir.join("settings.json");
    for id in ["friends", "party", "console", "server", "personal", "party"] {
        let all = s.get("/settings/scenes", Some(&owner)).await.1;
        assert_eq!(all["scenes"].as_array().unwrap().len(), 5);
        let want = &scene(&all, id)["settings"];
        let before = s.get("/settings", Some(&owner)).await.1;
        let (st, now) = go(&s, &owner, json!({"scenario": id})).await;
        assert_eq!((st, &now["scenario"]), (200, &json!(id)), "{now}");
        let after = s.get("/settings/scenes", Some(&owner)).await.1;
        assert_eq!((&after["current"], &scene(&after, id)["settings"]), (&json!(id), want));
        // Nothing outside the list was touched, and the file and response agree.
        for (p, keys) in [
            ("/audio", &["engine", "monitor"][..]),
            ("/party", &["fair_queue", "max_per_person", "autoplay", "show_result_ms"]),
            ("/network", &["lan", "https"]),
            (
                "/features",
                &[
                    "microphone",
                    "phone_remote",
                    "guests",
                    "approve_accounts",
                    "online_rooms",
                    "public_api",
                ],
            ),
            ("/models", &[]),
            ("/import", &[]),
        ] {
            let cut = |v: &Value| {
                let mut x = v.pointer(p).unwrap().clone();
                for k in keys {
                    x.as_object_mut().unwrap().remove(*k);
                }
                x
            };
            assert_eq!(cut(&before), cut(&now), "{id} {p}");
        }
        let saved: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        assert_eq!(
            (&saved["scenario"], &saved["features"], &saved["scenes"]),
            (&now["scenario"], &now["features"], &now["scenes"])
        );
    }
    // The scenario and home page are told only to the owner.
    assert_eq!(s.get("/info", Some(&owner)).await.1["scenario"], "party");
    assert!(s.get("/info", Some(&member)).await.1["scenario"].is_null());
    s.stop().await;
}

#[tokio::test]
async fn changes_come_back_with_the_scene() {
    let s = start(Opts::default()).await;
    let owner = s.owner().await.0;
    let first = s.get("/settings", Some(&owner)).await.1;
    s.call(
        reqwest::Method::PATCH,
        "/settings",
        Some(&owner),
        json!({"party": {"show_result_ms": 3000}}),
    )
    .await;
    let (st, v) = go(
        &s,
        &owner,
        json!({"scenario": "friends", "adjust": {"show_result_ms": 5000, "start": "songs"}}),
    )
    .await;
    assert_eq!(
        (st, &v["party"]["show_result_ms"], &v["start"], &v["features"]["online_rooms"]),
        (200, &json!(5000), &json!("songs"), &json!(true)),
        "{v}"
    );
    let back = first["scenario"].as_str().unwrap();
    let (_, v) = go(&s, &owner, json!({"scenario": back})).await;
    assert_eq!(v["party"]["show_result_ms"], 3000);
    assert_eq!(scene(&s.get("/settings/scenes", Some(&owner)).await.1, "friends")["used"], true);
    let (_, v) = go(&s, &owner, json!({"scenario": "friends", "reset": true})).await;
    assert_eq!(v["start"], "room");
    // Mistyped fields and invalid values never apply halfway.
    for bad in [
        json!({"scenario": "party", "adjust": {"lann": true}}),
        json!({"scenario": "party", "adjust": {"max_per_person": 0}}),
        json!({"scenario": "karaoke"}),
        json!({"scenario": "party", "what": 1}),
    ] {
        assert_eq!(go(&s, &owner, bad.clone()).await.0, 400, "{bad}");
    }
    assert_eq!(s.get("/settings", Some(&owner)).await.1["scenario"], "friends");
    assert_eq!(
        s.call(reqwest::Method::PATCH, "/settings", Some(&owner), json!({"scenes": {}})).await.0,
        400
    );
    s.stop().await;
}

#[tokio::test]
async fn opening_the_network_still_needs_a_long_pin() {
    let s = start(Opts { patch: json!({"network": {"lan": false}}), ..Default::default() }).await;
    let owner = s.owner().await.0;
    assert_eq!(go(&s, &owner, json!({"scenario": "party"})).await.0, 400, "no PIN");
    s.call(reqwest::Method::PATCH, "/me", Some(&owner), json!({"pin": "1234"})).await;
    let (st, v) = go(&s, &owner, json!({"scenario": "party"})).await;
    assert_eq!((st, v["code"].as_str()), (400, Some("pin_too_short")));
    assert_ne!(s.get("/settings", Some(&owner)).await.1["scenario"], "party");
    // Not needed when the network is not opened.
    assert_eq!(go(&s, &owner, json!({"scenario": "party", "adjust": {"lan": false}})).await.0, 200);
    s.stop().await;
}

#[tokio::test]
async fn old_files_and_leaving_friends() {
    let old = json!({"scenario": "console", "setup_done": true, "party": {"show_result_ms": 9000}});
    let dir = temp();
    std::fs::write(dir.join("settings.json"), old.to_string()).unwrap();
    let a = kara_server::settings::load(&kara_server::ServerConfig::new(&dir)).unwrap();
    assert_eq!(
        (a.scenario, a.start, a.party.show_result_ms, a.scenes.len(), a.network.lan),
        (Scenario::Console, StartPage::Songs, 9000, 0, true)
    );
    // Online rooms close when leaving "friends".
    let s = start(Opts::default()).await;
    let owner = s.owner().await.0;
    go(&s, &owner, json!({"scenario": "friends"})).await;
    let (st, r) = s.post("/rooms", Some(&owner), json!({"name": "R"})).await;
    assert_eq!(st, 201, "{r}");
    go(&s, &owner, json!({"scenario": "personal", "adjust": {"lan": false}})).await;
    assert!(s.app().rooms.all().iter().all(|r| r.is_local));
    s.stop().await;
}
