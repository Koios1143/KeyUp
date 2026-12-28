//! The automatic alignment endpoint.
mod common;
use common::*;
use reqwest::Method;
use serde_json::{Value, json};

/// Mono 16-bit.
fn wav(x: &[f32]) -> Vec<u8> {
    let (rate, bytes) = (48_000u32, x.len() as u32 * 2);
    let mut w = b"RIFF".to_vec();
    w.extend((36 + bytes).to_le_bytes());
    w.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    w.extend(rate.to_le_bytes());
    w.extend((rate * 2).to_le_bytes());
    w.extend(b"\x02\0\x10\0data");
    w.extend(bytes.to_le_bytes());
    w.extend(x.iter().flat_map(|s| ((s * 32767.0) as i16).to_le_bytes()));
    w
}
fn noise(n: usize) -> Vec<f32> {
    let mut s = 1u64;
    (0..n)
        .map(|_| {
            s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((s >> 40) as f32 / 8388608.0 - 1.0) * 0.3
        })
        .collect()
}
#[tokio::test]
async fn a_recording_finds_its_place() {
    let dir = temp();
    let song = dir.join("library/song-0");
    fixtures(&dir.join("library"));
    let mut v: Value =
        serde_json::from_slice(&std::fs::read(song.join("song.json")).unwrap()).unwrap();
    let music = noise(30 * 48_000);
    std::fs::write(song.join("instrumental.wav"), wav(&music)).unwrap();
    v["stems"]["instrumental"] =
        json!({"path": "instrumental.wav", "mime": "audio/wav", "bytes": 0.0, "gain_db": 0.0});
    std::fs::write(song.join("song.json"), v.to_string()).unwrap();
    let s = start(Opts { dir: Some(dir), patch: json!({"features": {"recording": true}, "party": {"autoplay": false, "show_result_ms": 60000}}), ..Default::default() }).await;
    let (o, _) = s.owner().await;
    let mut stage = s.ws(json!({"kind": "stage", "token": o})).await;
    s.agree(&o).await;
    stage.send(Ws::enqueue("song-0")).await;
    stage.send(json!({"type": "play"})).await;
    stage.room("singing", |r| r["phase"] == "singing").await;
    stage.send(json!({"type": "finished", "result": [result("song-0", "a", 80.0)]})).await;
    let r = stage.until("result", |m| m["type"] == "result").await;
    let path = format!("/performances/{}", r["performances"][0]["id"].as_str().unwrap());
    let delay = format!("{path}/delay");
    assert_eq!(s.get(&delay, Some(&o)).await.0, 404, "nothing was recorded");
    let tone = |i: usize| (i as f32 * 330.0 / 48_000.0 * std::f32::consts::TAU).sin() * 0.3;
    let alone: Vec<f32> = (0..music.len()).map(tone).collect();
    // The speaker sound reaches the microphone 100 ms late
    let room: Vec<f32> = (0..music.len())
        .map(|i| tone(i) + if i < 4800 { 0.0 } else { music[i - 4800] * 0.03 })
        .collect();
    for (voice, want) in [
        (alone, json!({"delay_ms": null, "sure": false, "by": null})),
        (room, json!({"delay_ms": -100.0, "sure": true, "by": "speaker"})),
    ] {
        let (st, v) = send(
            s.req(Method::PUT, &format!("{path}/recording"))
                .query(&[("meta", json!({"rate": 1.0, "keys": [], "fx": null}).to_string())])
                .bearer_auth(&o)
                .header("content-type", "audio/wav")
                .body(wav(&voice)),
        )
        .await;
        assert_eq!(st, 200, "{v}");
        assert_eq!(s.get(&delay, Some(&o)).await, (reqwest::StatusCode::OK, want));
    }
    assert_eq!(s.get(&delay, None).await.0, 401);
    s.stop().await;
}
