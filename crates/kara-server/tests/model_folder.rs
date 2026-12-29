//! Moving the models to another folder, with the real importer. No model downloads and no network.
mod common;
use common::*;
use kara_core::{ModelTier, Role};
use kara_server::{ServerConfig, demo, util::write_atomic};
use reqwest::Method;
use serde_json::{Value, json};
use std::{path::Path, time::Duration};

async fn open(dir: &Path, given: Option<&Path>) -> Server {
    let file = dir.join("settings.json");
    if !file.exists() {
        let mut s = demo::settings(dir.join("library").to_string_lossy().into(), false);
        s.models.tier = ModelTier::Off;
        s.audio.engine = kara_core::AudioEngine::Browser;
        write_atomic(&file, serde_json::to_string(&s).unwrap().as_bytes()).unwrap();
    }
    let mut cfg = ServerConfig::new(dir);
    (cfg.port, cfg.https_port, cfg.mdns) = (Some(0), Some(0), false);
    if let Some(m) = given {
        cfg.models_dir = m.into();
    }
    let handle = kara_server::run(cfg).await.unwrap();
    let port = handle.addr().unwrap().port();
    Server {
        handle: Some(handle),
        base: format!("http://localhost:{port}/api/v1"),
        port,
        dir: dir.into(),
        http: reqwest::Client::builder().no_proxy().build().unwrap(),
    }
}
fn put(p: std::path::PathBuf) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, b"12345").unwrap()
}
async fn change(s: &Server, who: &str, path: Value) -> (u16, Value) {
    let b = json!({ "path": path });
    let (st, v) = send(s.req(Method::PUT, "/models/folder").bearer_auth(who).json(&b)).await;
    (st.into(), v)
}
async fn moved(s: &Server, who: &str) -> Value {
    for _ in 0..200 {
        let v = s.get("/models/folder", Some(who)).await.1;
        if v["moving"].is_null() {
            return v;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("still moving")
}

#[tokio::test(flavor = "multi_thread")]
async fn models_move_to_another_folder_and_stay_there() {
    let dir = temp();
    let big = temp().join("big");
    put(dir.join("models/some/weights.bin"));
    put(dir.join("worker-env/Lib/x.py"));
    let s = open(&dir, None).await;
    let (owner, _) = s.owner().await;
    let (member, _) = s.account("U", Role::Member).await;

    let v = s.get("/models/folder", Some(&owner)).await.1;
    assert_eq!(v["path"], v["default_path"]);
    assert_eq!((&v["fixed"], &v["missing"]), (&json!(false), &json!(false)));
    let to = json!(big.to_string_lossy());
    assert_eq!(s.get("/models/folder", Some(&member)).await.0, 403);
    assert_eq!(change(&s, &member, to.clone()).await.0, 403);
    let look = s.post("/models/folder/check", Some(&owner), json!({ "path": to })).await.1;
    assert_eq!((&look["path"], &look["fits"]), (&to, &json!(true)));
    assert!(look["bytes"].as_f64().unwrap() >= 10.0 && !big.exists());
    let (st, v) = change(&s, &owner, json!("models")).await;
    assert_eq!((st, &v["code"]), (400, &json!("invalid_input")));

    let (st, v) = change(&s, &owner, to.clone()).await;
    assert_eq!(st, 202, "{v}");
    let v = moved(&s, &owner).await;
    assert_eq!((&v["path"], &v["error"]), (&to, &Value::Null));
    assert!(big.join("models/some/weights.bin").is_file());
    assert!(big.join("worker-env/Lib/x.py").is_file());
    assert!(!dir.join("models/some").exists() && !dir.join("worker-env").exists());
    // Everything that uses the models works on, in the new folder.
    assert!(!s.get("/models", Some(&owner)).await.1.as_array().unwrap().is_empty());
    assert_eq!(s.post("/models/plan", Some(&owner), json!({})).await.0, 200);
    let use_ = s.get("/storage", Some(&owner)).await.1;
    let of = |id: &str| {
        let c = use_["categories"].as_array().unwrap().iter().find(|c| c["id"] == id).unwrap();
        c["bytes"].as_f64().unwrap()
    };
    assert!(of("models") >= 5.0 && of("worker") == 5.0);
    drop(s);

    let s = open(&dir, None).await;
    let (owner, _) = s.account("V", Role::Owner).await;
    assert_eq!(s.get("/models/folder", Some(&owner)).await.1["path"], to);
    assert_eq!(change(&s, &owner, Value::Null).await.0, 202);
    let v = moved(&s, &owner).await;
    assert_eq!(v["path"], v["default_path"]);
    assert!(dir.join("models/some/weights.bin").is_file() && !big.exists());
}
#[tokio::test(flavor = "multi_thread")]
async fn a_folder_given_at_the_start_cannot_be_changed() {
    let (dir, given) = (temp(), temp());
    let s = open(&dir, Some(&given)).await;
    let (owner, _) = s.owner().await;
    let v = s.get("/models/folder", Some(&owner)).await.1;
    assert_eq!((&v["path"], &v["fixed"]), (&json!(given.to_string_lossy()), &json!(true)));
    let (_, v) = change(&s, &owner, json!(temp().to_string_lossy())).await;
    assert_eq!(v["code"], "feature_disabled");
}
