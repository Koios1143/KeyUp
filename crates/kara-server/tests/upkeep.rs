mod common;
use common::*;
use kara_core::*;
use reqwest::Method;
use serde_json::{Value, json};
use std::time::Duration;

#[tokio::test]
async fn api_tokens_have_limited_rights_and_can_be_revoked() {
    let s = start(Opts { patch: json!({"features": {"public_api": true}}), ..Default::default() })
        .await;
    let (o, oid) = s.owner().await;
    let (g, _) = s.guest("G").await;
    let make = async |name: &str, scope: &str| {
        s.post("/tokens", Some(&o), json!({"name": name, "scope": scope})).await
    };
    assert_eq!(s.post("/tokens", Some(&g), json!({"name": "x", "scope": "read"})).await.0, 403);
    assert_eq!(make("", "read").await.0, 400);
    assert_eq!(make("x", "admin").await.0, 400);
    let (st, read) = make("看板", "read").await;
    assert_eq!(st, 201);
    let (rt, ct) = (
        read["token"].as_str().unwrap().to_string(),
        make("點歌", "control").await.1["token"].as_str().unwrap().to_string(),
    );
    // The list no longer shows tokens; the database has only hashes
    let l = s.get("/tokens", Some(&o)).await.1;
    assert_eq!(l.as_array().unwrap().len(), 2);
    assert!(l[0].get("token").is_none() && !l.to_string().contains(&rt));
    let raw = rt.clone();
    assert!(
        !s.app()
            .db
            .read(move |c| Ok(c
                .prepare("SELECT 1 FROM api_tokens WHERE token_hash=?1")?
                .exists([raw])?))
            .await
            .unwrap()
    );
    // Read-only: can view but not change; the owner's token has no owner permissions either
    let me = s.get("/me", Some(&rt)).await;
    assert_eq!((me.0.as_u16(), &me.1["profile"]["id"]), (200, &json!(oid)));
    assert_eq!(s.post("/playlists", Some(&rt), json!({"name": "a"})).await.0, 403);
    assert_eq!(s.post("/playlists", Some(&ct), json!({"name": "a"})).await.0, 201);
    for t in [&rt, &ct] {
        for p in ["/settings", "/tokens", "/tools", "/storage"] {
            assert_eq!(
                s.req(Method::GET, p)
                    .bearer_auth(t)
                    .header(LAN.0, LAN.1)
                    .send()
                    .await
                    .unwrap()
                    .status(),
                403,
                "{p}"
            );
        }
    }
    assert_eq!(s.call(Method::PATCH, "/me", Some(&ct), json!({"pin": "1234"})).await.0, 403);
    assert_eq!(s.post("/tokens", Some(&ct), json!({"name": "x", "scope": "read"})).await.0, 403);
    // WebSocket: read-only can only watch
    assert_eq!(
        s.ws_as(json!({"kind": "remote", "token": rt}), None, &[LAN]).await.room["error"]["code"],
        "forbidden"
    );
    let mut v = s.ws_as(json!({"kind": "viewer", "token": rt}), None, &[LAN]).await;
    v.send(Ws::enqueue("song-0")).await;
    assert_eq!(v.error().await, "forbidden");
    let mut c = s.ws_as(json!({"kind": "remote", "token": ct}), None, &[LAN]).await;
    c.send(Ws::enqueue("song-0")).await;
    c.until("queued", |m| m["type"] == "room_state").await;
    // After revocation the connection drops and requests are refused
    let id = l.as_array().unwrap().iter().find(|x| x["name"] == "點歌").unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(
        s.call(Method::DELETE, &format!("/tokens/{id}"), Some(&o), Value::Null).await.0,
        204
    );
    while !c.next().await.is_null() {}
    assert_eq!(s.get("/me", Some(&ct)).await.0, 401);
    // Expired
    s.app().db.write(|c| Ok(c.execute("UPDATE api_tokens SET expires_at=1", [])?)).await.unwrap();
    assert_eq!(s.get("/me", Some(&rt)).await.0, 401);
    // All disabled when the public API is turned off
    s.app()
        .db
        .write(|c| Ok(c.execute("UPDATE api_tokens SET expires_at=NULL", [])?))
        .await
        .unwrap();
    assert_eq!(s.get("/me", Some(&rt)).await.0, 200);
    assert_eq!(
        s.call(Method::PATCH, "/settings", Some(&o), json!({"features": {"public_api": false}}))
            .await
            .0,
        200
    );
    assert_eq!(s.get("/me", Some(&rt)).await.1["code"], "feature_disabled");
    assert_eq!(make("y", "read").await.1["code"], "feature_disabled");
    s.stop().await;
}

#[tokio::test]
async fn owner_can_look_after_the_server() {
    let s = start(Opts::default()).await;
    let (o, _) = s.owner().await;
    let (m, _) = s.account("M", Role::Member).await;
    for (k, p) in [
        (Method::GET, "/tools"),
        (Method::GET, "/storage"),
        (Method::GET, "/import/cookies"),
        (Method::PUT, "/import/cookies/youtube"),
        (Method::DELETE, "/import/cookies/youtube"),
        (Method::POST, "/library/rescan"),
        (Method::POST, "/tools/yt-dlp/update"),
        (Method::DELETE, "/models/demo-align/download"),
    ] {
        assert_eq!(
            s.req(k, p).bearer_auth(&m).header(LAN.0, LAN.1).send().await.unwrap().status(),
            403,
            "{p}"
        );
    }
    // Cookies: only the status is reported, never the content
    let put = async |site: &str, body: &'static str| {
        let r = s
            .req(Method::PUT, &format!("/import/cookies/{site}"))
            .bearer_auth(&o)
            .body(body)
            .send()
            .await
            .unwrap();
        (r.status().as_u16(), r.text().await.unwrap())
    };
    let (st, text) =
        put("youtube", ".youtube.com\tTRUE\t/\tTRUE\t2000000000\tLOGIN_INFO\tnot-a-real-one\n")
            .await;
    assert!(st == 200 && !text.contains("not-a-real-one"), "{text}");
    assert_eq!(
        (put("bilibili", "nothing here").await.0, put("elsewhere", "x").await.0),
        (400, 404)
    );
    let l = s.get("/import/cookies", Some(&o)).await.1;
    assert!(
        l[0]["signed_in"] == true && l[0]["expires_at"] == 2e12 && l[1]["added_at"].is_null(),
        "{l}"
    );
    // Tools: new versions appear only after checking
    let t = s.get("/tools", Some(&o)).await.1;
    assert_eq!((&t[0]["id"], &t[0]["latest"]), (&json!("yt-dlp"), &Value::Null));
    assert!(s.get("/tools?check=true", Some(&o)).await.1[0]["latest"].is_string());
    // Models per tier: none when off, and standard is smaller than highest
    let t = s.get("/models/tiers", Some(&m)).await.1;
    let find = |k: &str| t.as_array().unwrap().iter().find(|x| x["tier"] == k).unwrap().clone();
    assert!(
        find("off")["models"].as_array().unwrap().is_empty()
            && find("max")["bytes"].as_f64() >= find("standard")["bytes"].as_f64()
    );
    // Stop downloading
    let ms = s.get("/models", Some(&o)).await.1;
    let id = ms.as_array().unwrap().iter().find(|x| x["state"] == "failed").unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(s.post(&format!("/models/{id}/download"), Some(&o), Value::Null).await.0, 202);
    assert_eq!(
        s.call(Method::DELETE, &format!("/models/{id}/download"), Some(&o), Value::Null).await.0,
        204
    );
    tokio::time::sleep(Duration::from_millis(700)).await;
    assert_ne!(
        s.get("/models", Some(&o))
            .await
            .1
            .as_array()
            .unwrap()
            .iter()
            .find(|x| x["id"] == json!(id))
            .unwrap()["state"],
        "downloading"
    );
    // Space: each of the three songs has a 200000-byte backing track
    let u = s.get("/storage", Some(&o)).await.1;
    let bytes = |k: &str| {
        u["categories"].as_array().unwrap().iter().find(|x| x["id"] == k).unwrap()["bytes"]
            .as_f64()
            .unwrap()
    };
    assert_eq!(bytes("stems"), 600_000.0);
    assert!(
        bytes("database") > 0.0
            && bytes("song_data") > 0.0
            && u["library_free"].as_f64().unwrap() > 0.0
    );
    assert_eq!(
        u["categories"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x["bytes"].as_f64().unwrap())
            .sum::<f64>(),
        u["total"].as_f64().unwrap()
    );
    // Rescan: songs deleted by hand disappear
    std::fs::remove_dir_all(s.dir.join("library/song-1")).unwrap();
    assert_eq!(s.get("/songs/song-1", Some(&o)).await.0, 200);
    let r = s.post("/library/rescan", Some(&o), Value::Null).await;
    assert_eq!((r.0.as_u16(), &r.1["songs"]), (200, &json!(2)));
    assert_eq!(s.get("/songs/song-1", Some(&o)).await.0, 404);
    s.stop().await;
}

#[tokio::test]
async fn guests_import_only_when_allowed() {
    let s = start(Opts {
        patch: json!({"party": {"can_import": "members", "can_once": "members"}}),
        ..Default::default()
    })
    .await;
    let (o, _) = s.owner().await;
    let (g, _) = s.guest("G").await;
    let url = "https://www.youtube.com/watch?v=abc";
    let all = [
        ("/imports", json!({"source": {"type": "url", "url": url}})),
        ("/imports/batch", json!({"items": [{"source": {"type": "url", "url": url}}]})),
        ("/uploads/resumable", json!({"name": "a.kara", "bytes": 10})),
        ("/import/resolve", json!({"text": url})),
    ];
    for (p, b) in &all {
        let r = s.post(p, Some(&g), b.clone()).await;
        assert_eq!((r.0.as_u16(), &r.1["code"]), (403, &json!("forbidden")), "{p}");
    }
    s.call(Method::PATCH, "/settings", Some(&o), json!({"party": {"guests_can_import": true}}))
        .await;
    assert_eq!(s.post(all[0].0, Some(&g), all[0].1.clone()).await.0, 202);
    s.stop().await;
}

/// The download list varies with language, and only listed items are downloaded.
#[tokio::test]
async fn the_download_list_follows_the_chosen_languages() {
    let s = start(Opts::default()).await;
    let (o, _) = s.owner().await;
    let ids = |p: &Value| {
        p["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["id"].as_str().unwrap().to_string())
            .collect::<Vec<_>>()
    };
    let usual = s.post("/models/plan", Some(&o), json!({})).await;
    assert_eq!(usual.0, 200, "{:?}", usual.1);
    assert_eq!(usual.1["languages"], json!(["zh", "ja", "ko", "en"]));
    assert!(
        !ids(&usual.1).contains(&"demo-asr-nan".into())
            && ids(&usual.1).contains(&"python-env".into())
    );
    let more = s
        .post("/models/plan", Some(&o), json!({"languages": ["zh", "ja", "ko", "en", "nan"]}))
        .await
        .1;
    assert_eq!(ids(&more).len(), ids(&usual.1).len() + 1);
    let zh = s.post("/models/plan", Some(&o), json!({"languages": ["zh"]})).await.1;
    assert!(zh["unused"].as_array().unwrap().contains(&json!("demo-asr-multi")), "{zh}");
    // Querying does not change settings
    assert_eq!(
        s.get("/settings", Some(&o)).await.1["models"]["languages"],
        json!(["zh", "ja", "ko", "en"])
    );
    for bad in [json!({"languages": []}), json!({"languages": ["unknown"]})] {
        assert_eq!(s.post("/models/plan", Some(&o), bad).await.0, 400);
    }
    assert_eq!(
        s.call(Method::PATCH, "/settings", Some(&o), json!({"models": {"languages": []}})).await.0,
        400
    );
    assert_eq!(
        s.call(
            Method::PATCH,
            "/settings",
            Some(&o),
            json!({"models": {"languages": ["ja", "ja", "nan"]}})
        )
        .await
        .1["models"]["languages"],
        json!(["ja", "nan"])
    );
    // Download
    assert_eq!(s.post("/models/install", Some(&o), json!({"ids": ["nothing"]})).await.0, 404);
    assert_eq!(
        s.post("/models/install", Some(&o), json!({"ids": ["demo-asr-nan", "uv"]})).await.0,
        202
    );
    let now = s.post("/models/plan", Some(&o), json!({})).await.1;
    let state = |id: &str| {
        now["items"].as_array().unwrap().iter().find(|i| i["id"] == id).unwrap()["state"].clone()
    };
    assert_eq!(
        (state("demo-asr-nan"), state("uv"), state("python-env")),
        (json!("downloading"), json!("downloading"), json!("missing"))
    );
}

/// Reinstalling the Python environment: owner only, and not while songs are being processed or
/// something is installing.
#[tokio::test]
async fn python_is_reinstalled_only_when_idle() {
    let s = start(Opts::default()).await;
    let (o, _) = s.owner().await;
    let (m, _) = s.account("M", Role::Member).await;
    let path = "/models/python-env/repair";
    assert_eq!(s.post(path, Some(&m), json!({})).await.0, 403);
    s.template();
    for i in 0..12 {
        assert_eq!(s.post("/imports", Some(&o), json!({"source": {"type": "url", "url": format!("https://www.youtube.com/watch?v=busy000000{i}")}})).await.0, 202);
    }
    let jobs = async || {
        s.get("/imports", Some(&o))
            .await
            .1
            .as_array()
            .unwrap()
            .iter()
            .map(|j| j["state"].as_str().unwrap().to_string())
            .collect::<Vec<_>>()
    };
    while !jobs().await.iter().any(|j| j == "running") {
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    let (st, e) = s.post(path, Some(&o), json!({})).await;
    assert_eq!((st.as_u16(), &e["code"]), (409, &json!("conflict")));
    for _ in 0..1000 {
        if jobs().await.iter().all(|j| j == "done") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let (st, plan) = s.post(path, Some(&o), json!({})).await;
    assert_eq!(st, 202, "{plan}");
    let python = |p: &Value| {
        p["items"].as_array().unwrap().iter().find(|i| i["id"] == "python-env").unwrap()["state"]
            .clone()
    };
    assert_eq!(python(&plan), "downloading");
    assert_eq!(s.post(path, Some(&o), json!({})).await.0, 409, "already installing");
    s.stop().await;
}

/// When a model is missing, only the owner can decide on downloading; other choices follow import
/// permissions.
#[tokio::test]
async fn only_the_owner_answers_with_a_download() {
    let s =
        start(Opts { patch: json!({"party": {"can_import": "everyone"}}), ..Default::default() })
            .await;
    let (o, _) = s.owner().await;
    let (m, _) = s.account("M", Role::Member).await;
    let (g, _) = s.guest("G").await;
    let add = async |by: &str, n: u8| {
        s.post("/imports", Some(by), json!({"source": {"type": "url", "url": format!("https://www.youtube.com/watch?v=nomodel000{n}")}})).await.1["id"].as_str().unwrap().to_string()
    };
    let (a, b, c) = (add(&g, 1).await, add(&m, 2).await, add(&o, 3).await);
    for id in [&a, &b, &c] {
        let mut ok = false;
        for _ in 0..200 {
            if s.get(&format!("/imports/{id}"), Some(&o)).await.1["state"] == "waiting_for_models" {
                ok = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(ok, "the job asks");
    }
    let say = async |by: &str, id: &str, body: Value| {
        s.post(&format!("/imports/{id}/models"), Some(by), body).await.0.as_u16()
    };
    // One cannot download even for one's own job; the same for a job that does not exist
    for (by, id) in [(&g, &a), (&m, &b), (&m, &"nothing".to_string())] {
        assert_eq!(say(by, id, json!({"answer": "download"})).await, 403);
        assert_eq!(say(by, id, json!({"answer": "download", "all": true})).await, 403);
    }
    assert_eq!(say(&g, &a, json!({"answer": "lyrics_only", "all": true})).await, 403);
    assert_eq!(say(&g, &b, json!({"answer": "lyrics_only"})).await, 403);
    assert_eq!(say(&o, &a, json!({"answer": "download", "all": true})).await, 400);
    assert_eq!(say(&g, &a, json!({"answer": "use_installed"})).await, 202);
    assert_eq!(say(&g, &a, json!({"answer": "use_installed"})).await, 409);
    assert_eq!(say(&m, &b, json!({"answer": "lyrics_only", "all": true})).await, 202);
    assert_eq!(
        say(&o, &c, json!({"answer": "download"})).await,
        409,
        "answered together with the others"
    );
}

/// When settings change, every connection in every room receives a notice without content; private
/// settings send none.
#[tokio::test]
async fn open_pages_hear_that_shared_settings_changed() {
    let s = start(Opts::default()).await;
    let (o, _) = s.owner().await;
    let (g, _) = s.guest("G").await;
    let (st, room) = s.post("/rooms", Some(&o), json!({"name": "R", "mode": "chain"})).await;
    assert!(st.is_success(), "{room}");
    let mut here = s.ws(json!({"kind": "remote", "token": g})).await;
    let mut there = s.ws(json!({"kind": "remote", "token": o, "room": room["code"]})).await;
    let set =
        async |v: Value| assert_eq!(s.call(Method::PATCH, "/settings", Some(&o), v).await.0, 200);
    // All messages within a period, keeping only notices
    async fn heard(w: &mut common::Ws, ms: u64) -> Vec<Value> {
        let (end, mut out) = (tokio::time::Instant::now() + Duration::from_millis(ms), vec![]);
        while let Ok(m) = tokio::time::timeout_at(end, w.next()).await {
            assert!(!m.is_null(), "closed");
            if m["type"] == "info_changed" {
                out.push(m);
            }
        }
        out
    }
    let one = [json!({"type": "info_changed"})];
    // Consecutive changes merge into one, and the message carries no values
    for v in [
        json!({"features": {"scoring": false}}),
        json!({"features": {"video": false}}),
        json!({"party": {"max_per_person": 2}}),
    ] {
        set(v).await;
    }
    assert_eq!(heard(&mut here, 2500).await, one);
    assert_eq!(heard(&mut there, 300).await, one);
    assert_eq!(s.get("/info", None).await.1["features"]["scoring"], false);
    set(json!({"backgrounds": {"seconds": 31}})).await;
    assert_eq!(heard(&mut here, 2000).await, one);
    // Private settings, and changes that are changed back
    set(json!({"import": {"max_video_height": 720}})).await;
    set(json!({"features": {"scoring": true}})).await;
    set(json!({"features": {"scoring": false}})).await;
    assert!(heard(&mut here, 2500).await.is_empty());
    s.stop().await;
}
