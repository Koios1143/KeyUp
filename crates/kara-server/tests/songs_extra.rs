//! Melody contour and beats for the song selection screen.
mod common;
use common::*;
use reqwest::{Method, header};
use serde_json::{Value, json};
use std::time::Duration;

fn edit(p: &std::path::Path, f: impl FnOnce(&mut Value)) {
    let mut v: Value = serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap();
    f(&mut v);
    std::fs::write(p, v.to_string()).unwrap();
}

/// Songs imported earlier get contours filled in at startup; a hand-set difficulty is unchanged and
/// gets no reasons.
#[tokio::test]
async fn old_songs_get_a_contour_once() {
    let dir = temp();
    let lib = dir.join("library");
    fixtures(&lib);
    let chart: kara_core::Chart =
        serde_json::from_slice(&std::fs::read(lib.join("song-0/chart.json")).unwrap()).unwrap();
    let own = kara_dsp::estimate_difficulty(&chart);
    edit(&lib.join("song-0/song.json"), |v| v["difficulty"] = json!(own));
    edit(&lib.join("song-2/song.json"), |v| v["readiness"]["melody"] = json!(false));
    let s = start(Opts { dir: Some(dir), ..Default::default() }).await;
    let song = async |i: u8| s.get(&format!("/songs/song-{i}"), None).await.1;
    let (o, _) = s.owner().await;
    let _ = o;
    for _ in 0..200 {
        if song(1).await["contour"].is_string() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let (a, b, c) = (song(0).await, song(1).await, song(2).await);
    let line = a["contour"].as_str().unwrap();
    assert_eq!(line.len(), 64);
    assert!(
        line.contains('0')
            && line.contains('z')
            && line.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'z' | b'.')),
        "{line}"
    );
    assert!(
        a["difficulty_parts"].is_object()
            && (a["difficulty"].as_f64().unwrap() - own as f64).abs() < 1e-4,
        "{a}"
    );
    assert_eq!(
        (b["contour"].is_string(), &b["difficulty"], &b["difficulty_parts"]),
        (true, &json!(3.0), &Value::Null),
        "a difficulty set by hand has no reasons"
    );
    assert_eq!(c["contour"], Value::Null);
    // Written into the song package, so the next startup need not compute it again
    let on_disk: Value =
        serde_json::from_slice(&std::fs::read(s.dir.join("library/song-0/song.json")).unwrap())
            .unwrap();
    assert_eq!(on_disk["contour"], a["contour"]);
    s.stop().await;
}

#[tokio::test]
async fn beats_are_served_without_the_offset() {
    let s = start(Opts::default()).await;
    let (o, _) = s.owner().await;
    let get = async |etag: Option<&str>| {
        let mut r = s.req(Method::GET, "/songs/song-0/beats").bearer_auth(&o);
        if let Some(e) = etag {
            r = r.header(header::IF_NONE_MATCH, e);
        }
        r.send().await.unwrap()
    };
    let r = get(None).await;
    assert_eq!(r.status(), 200);
    assert!(r.headers()[header::CACHE_CONTROL].to_str().unwrap().contains("max-age"));
    let tag = r.headers()[header::ETAG].to_str().unwrap().to_string();
    let v: Value = r.json().await.unwrap();
    let (beats, down) = (v["beats_ms"].as_array().unwrap(), v["downbeats_ms"].as_array().unwrap());
    assert!(beats.len() > 8 && down.iter().eq(beats.iter().step_by(4)), "{v}");
    assert_eq!(v.as_object().unwrap().len(), 2);
    assert_eq!(get(Some(&tag)).await.status(), 304);
    // The editor does not know about bar lines, but they are kept after saving; an offset does not
    // affect beats
    let mut ch = s.get("/songs/song-0/chart", Some(&o)).await.1;
    ch.as_object_mut().unwrap().remove("downbeats_ms");
    ch["offset_ms"] = json!(250);
    assert_eq!(s.call(Method::PUT, "/songs/song-0/chart", Some(&o), ch.clone()).await.0, 200);
    assert_eq!(get(Some(&tag)).await.json::<Value>().await.unwrap(), v);
    // The beats changed, so the old bar lines cannot be used
    ch["beats_ms"] = json!([0, 500]);
    assert_eq!(s.call(Method::PUT, "/songs/song-0/chart", Some(&o), ch).await.0, 200);
    assert_eq!(
        get(None).await.json::<Value>().await.unwrap(),
        json!({"beats_ms": [0, 500], "downbeats_ms": []})
    );
    // Songs imported earlier have no bar lines, and songs without a chart are empty
    edit(&s.dir.join("library/song-1/chart.json"), |v| {
        v.as_object_mut().unwrap().remove("downbeats_ms");
    });
    assert_eq!(s.get("/songs/song-1/beats", Some(&o)).await.1["downbeats_ms"], json!([]));
    std::fs::remove_file(s.dir.join("library/song-2/chart.json")).unwrap();
    assert_eq!(
        s.get("/songs/song-2/beats", Some(&o)).await,
        (reqwest::StatusCode::OK, json!({"beats_ms": [], "downbeats_ms": []}))
    );
    assert_eq!(s.get("/songs/none/beats", Some(&o)).await.0, 404);
    assert_eq!(
        send(s.req(Method::GET, "/songs/song-0/beats").header(LAN.0, LAN.1)).await.0,
        s.req(Method::GET, "/songs/song-0").header(LAN.0, LAN.1).send().await.unwrap().status()
    );
    s.stop().await;
}
