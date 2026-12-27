#![cfg(feature = "audio")]
//! Phone microphones: real WebSockets and the real engine code, just without a sound card.
mod common;
use common::*;
use futures_util::{SinkExt, StreamExt};
use kara_audio::{Capture, ExternalMic, OfflineConfig, OfflineEngine};
use kara_core::*;
use kara_server::{demo::audio::DemoAudio, services::*};
use serde_json::{Value, json};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    time::Duration,
};
use tokio::sync::broadcast;
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream,
    tungstenite::{Message, client::IntoClientRequest},
};

/// Only remembers whether any audio arrived, for testing the connection rules.
struct Deaf;
impl PhoneMicFeed for Deaf {
    fn clock_ms(&self) -> f64 {
        kara_audio::clock_ns() as f64 / 1e6
    }
    fn push(&mut self, _: &[f32], _: u32, _: u64, _: Option<f64>) {}
    fn quality(&self) -> PhoneMicQuality {
        PhoneMicQuality { latency_ms: 30.0, ..Default::default() }
    }
    fn attached(&self) -> bool {
        true
    }
}

/// A thread drives the engine in real time and records the sound the speakers would play.
struct Stage {
    demo: DemoAudio,
    engine: Option<Arc<Mutex<OfflineEngine>>>,
    out: Arc<Mutex<Vec<f32>>>,
    /** How many nanoseconds the engine clock is ahead of the real clock */
    ahead: i64,
    stop: Arc<AtomicBool>,
    speakers: Mutex<Vec<(String, bool)>>,
    mics: Mutex<Vec<MicConfig>>,
}
impl Stage {
    fn silent() -> Arc<Self> {
        Arc::new(Self {
            demo: DemoAudio::new(true),
            engine: None,
            out: Default::default(),
            ahead: 0,
            stop: Default::default(),
            speakers: Default::default(),
            mics: Default::default(),
        })
    }
    fn running() -> Arc<Self> {
        let engine = OfflineEngine::new(OfflineConfig {
            monitor: MonitorMode::Software,
            scoring: false,
            ..Default::default()
        });
        let ahead = engine.clock_ns() as i64 - kara_audio::clock_ns() as i64;
        let me = Arc::new(Self {
            demo: DemoAudio::new(true),
            engine: Some(Arc::new(Mutex::new(engine))),
            out: Default::default(),
            ahead,
            stop: Default::default(),
            speakers: Default::default(),
            mics: Default::default(),
        });
        let (e, out, stop) = (me.engine.clone().unwrap(), me.out.clone(), me.stop.clone());
        std::thread::spawn(move || {
            while !stop.load(Relaxed) {
                {
                    let mut e = e.lock().unwrap();
                    while (e.clock_ns() as i64) < kara_audio::clock_ns() as i64 + ahead {
                        let x = e.render(64, |_, _| 0.0).unwrap();
                        out.lock().unwrap().extend(x.iter().step_by(2));
                    }
                }
                std::thread::sleep(Duration::from_millis(1));
            }
        });
        me
    }
}
struct Feed {
    mic: ExternalMic,
    stage: Arc<Mutex<OfflineEngine>>,
    ahead: i64,
}
impl PhoneMicFeed for Feed {
    fn clock_ms(&self) -> f64 {
        kara_audio::clock_ns() as f64 / 1e6
    }
    fn push(&mut self, s: &[f32], rate: u32, index: u64, at_ms: Option<f64>) {
        let to = |ns: i64| (ns + self.ahead) as u64;
        self.mic
            .push_at(
                s,
                rate,
                Capture { index, at_ns: at_ms.map(|t| to((t * 1e6) as i64)) },
                to(kara_audio::clock_ns() as i64),
            )
            .unwrap();
    }
    fn quality(&self) -> PhoneMicQuality {
        let s = self.mic.status();
        PhoneMicQuality {
            latency_ms: s.latency_ms,
            jitter_ms: s.jitter_ms,
            concealed_ms: s.concealed_ms,
        }
    }
    fn attached(&self) -> bool {
        true
    }
}
impl Drop for Feed {
    fn drop(&mut self) {
        let id = self.mic.id().to_owned();
        self.stage.lock().unwrap().remove_external_mic(&id);
    }
}
struct Audio(Arc<Stage>);
#[async_trait::async_trait]
impl NativeAudio for Audio {
    fn available(&self) -> bool {
        true
    }
    async fn devices(&self) -> SvcResult<Vec<AudioDevice>> {
        self.0.demo.devices().await
    }
    async fn calibrate(&self, a: AudioSettings, m: Option<String>) -> SvcResult<Calibration> {
        self.0.demo.calibrate(a, m).await
    }
    async fn configure(&self, _: &AudioSettings) -> SvcResult<()> {
        Ok(())
    }
    async fn load(&self, s: StageLoad) -> SvcResult<()> {
        self.0.demo.load(s).await
    }
    fn set_transport(&self, t: &Transport) {
        self.0.demo.set_transport(t)
    }
    fn set_mics(&self, m: &[MicConfig]) {
        *self.0.mics.lock().unwrap() = m.to_vec();
    }
    fn add_phone_mic(&self, mic: &str, _: &str) -> SvcResult<Box<dyn PhoneMicFeed>> {
        let Some(e) = &self.0.engine else { return Ok(Box::new(Deaf)) };
        let m = e.lock().unwrap().add_external_mic(mic, None, &FxPreset::Off.fx())?;
        Ok(Box::new(Feed { mic: m, stage: e.clone(), ahead: self.0.ahead }))
    }
    fn set_mic_speaker(&self, mic: &str, on: bool) -> SvcResult<()> {
        self.0.speakers.lock().unwrap().push((mic.into(), on));
        // Before it is added, only record it, the same as the real engine interface.
        if let Some(e) = &self.0.engine {
            let _ = e.lock().unwrap().set_mic_speaker(mic, on.then_some(0.0));
        }
        Ok(())
    }
    fn stop(&self) {
        self.0.demo.stop()
    }
    fn subscribe(&self) -> broadcast::Receiver<AudioEvent> {
        self.0.demo.subscribe()
    }
}

type Socket = WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>;
async fn open(s: &Server, client: &str, from: (&'static str, &str)) -> Socket {
    let mut r = format!("ws://localhost:{}/api/v1/mic?client={client}", s.port)
        .into_client_request()
        .unwrap();
    r.headers_mut().insert(from.0, from.1.parse().unwrap());
    let mut m = tokio_tungstenite::connect_async(r).await.unwrap().0;
    m.send(Message::text(json!({"type": "hello", "version": 1}).to_string())).await.unwrap();
    m
}
async fn next(m: &mut Socket) -> Value {
    loop {
        match tokio::time::timeout(Duration::from_secs(8), m.next()).await.expect("mic timeout") {
            Some(Ok(Message::Text(t))) => return serde_json::from_str(&t).unwrap(),
            Some(Ok(Message::Close(_)) | Err(_)) | None => return Value::Null,
            _ => {}
        }
    }
}
async fn refusal(m: &mut Socket) -> String {
    loop {
        let v = next(m).await;
        if v["type"] == "error" {
            return v["code"].as_str().unwrap().into();
        }
        assert!(!v.is_null(), "closed without a reason");
    }
}
fn packet(rate: u32, index: u64, at_ms: f64, s: &[f32]) -> Message {
    let mut b = vec![];
    b.extend(1u16.to_le_bytes());
    b.extend((s.len() as u16).to_le_bytes());
    b.extend(rate.to_le_bytes());
    b.extend((index as f64).to_le_bytes());
    b.extend(at_ms.to_le_bytes());
    b.extend(s.iter().flat_map(|v| ((v * 32767.0) as i16).to_le_bytes()));
    Message::binary(b)
}
const KEY: &str = "phone-client-key-1";

#[tokio::test]
async fn only_members_nearby_with_native_audio() {
    let stage = Stage::silent();
    let s = start(Opts {
        native: true,
        audio: Some(Arc::new(Audio(stage.clone()))),
        ..Default::default()
    })
    .await;
    assert_eq!(refusal(&mut open(&s, KEY, LAN).await).await, "unauthorized");
    let mut phone = s.ws_as(json!({"kind": "remote", "name": "Ann"}), Some(KEY), &[LAN]).await;
    assert_eq!(refusal(&mut open(&s, KEY, WAN).await).await, "not_local");
    assert_eq!(refusal(&mut open(&s, "someone-elses-key", LAN).await).await, "unauthorized");
    // The same person opening again replaces the old one; there is still only one microphone.
    let mut a = open(&s, KEY, LAN).await;
    let id = next(&mut a).await["mic_id"].as_str().unwrap().to_owned();
    let mut b = open(&s, KEY, LAN).await;
    assert_eq!(next(&mut b).await["type"], "ready");
    assert_eq!(refusal(&mut a).await, "replaced");
    let r = phone.room("mic", |r| r["phone_mics"].as_array().is_some_and(|p| p.len() == 1)).await;
    assert_eq!(
        (&r["phone_mics"][0]["mic_id"], &r["phone_mics"][0]["speaker"]),
        (&json!(id), &json!(false))
    );
    tokio::time::sleep(Duration::from_millis(1200)).await;
    assert!(
        s.app().rooms.local().lock().room.phone_mics.len() == 1,
        "the replaced connection must not take the microphone away"
    );
    // A malformed packet disconnects, and the microphone is taken away too.
    b.send(Message::binary(vec![1u8; 40])).await.unwrap();
    assert_eq!(refusal(&mut b).await, "invalid");
    phone
        .room("no mic", |r| {
            r["phone_mics"].as_array().is_some_and(|p| p.is_empty())
                && !r["mics"].to_string().contains("phone-")
        })
        .await;
    // The speaker switch follows the room: applied after reconnecting, and back to off after
    // leaving the room.
    phone
        .send(json!({"type": "set_phone_mic", "mic_id": id, "speaker": true, "muted": null}))
        .await;
    assert_eq!(phone.error().await, "not_found");
    let mut e = open(&s, KEY, LAN).await;
    assert_eq!(next(&mut e).await["type"], "ready");
    phone
        .send(json!({"type": "set_phone_mic", "mic_id": id, "speaker": true, "muted": null}))
        .await;
    phone.room("speaker", |r| r["phone_mics"][0]["speaker"] == true).await;
    e.close(None).await.unwrap();
    phone.room("no mic", |r| r["phone_mics"].as_array().is_some_and(|p| p.is_empty())).await;
    // Quiet for too long (for example, the screen locked).
    let mut c = open(&s, KEY, LAN).await;
    assert_eq!(next(&mut c).await["type"], "ready");
    assert_eq!(stage.speakers.lock().unwrap().last().unwrap(), &(id.clone(), true));
    assert_eq!(refusal(&mut c).await, "idle");
    // After the main connection leaves, the audio stops too.
    let mut d = open(&s, KEY, LAN).await;
    assert_eq!(next(&mut d).await["type"], "ready");
    s.app().rooms.local().lock().detach_phone(&phone.id);
    assert_eq!(refusal(&mut d).await, "unauthorized");
    s.stop().await;

    let s = start(Opts::default()).await;
    let _phone = s.ws_as(json!({"kind": "remote", "name": "Ann"}), Some(KEY), &[LAN]).await;
    assert_eq!(refusal(&mut open(&s, KEY, LAN).await).await, "audio_device_unavailable");
    s.stop().await;
}

/// The real latency from capture to the mixer: one short beep per second, then find its position in
/// the speaker output. The engine has to keep up with real time, so it must be optimized:
/// `cargo --config 'profile.dev.package.kara-audio.opt-level=2' --config 'profile.dev.package.kara-dsp.opt-level=3' test -p kara-server --test phone_mics -- --ignored --nocapture`
#[ignore = "needs an optimised engine"]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn sound_reaches_the_mixer_quickly_and_is_reported() {
    let stage = Stage::running();
    let s = start(Opts {
        native: true,
        audio: Some(Arc::new(Audio(stage.clone()))),
        ..Default::default()
    })
    .await;
    let mut host = s.ws(json!({"kind": "stage"})).await;
    let mut phone = s.ws_as(json!({"kind": "remote", "name": "Ann"}), Some(KEY), &[LAN]).await;
    let mut m = open(&s, KEY, LAN).await;
    let ready = next(&mut m).await;
    let id = ready["mic_id"].as_str().unwrap().to_owned();
    // The speaker is off by default. Only the host can change mute.
    phone
        .send(json!({"type": "set_phone_mic", "mic_id": id, "speaker": null, "muted": true}))
        .await;
    assert_eq!(phone.error().await, "forbidden");
    phone
        .send(json!({"type": "set_phone_mic", "mic_id": id, "speaker": true, "muted": null}))
        .await;
    host.room("speaker", |r| r["phone_mics"][0]["speaker"] == true).await;
    assert_eq!(*stage.speakers.lock().unwrap(), [(id.clone(), false), (id.clone(), true)]);

    let zero = ready["server_ms"].as_f64().unwrap();
    let begun = std::time::Instant::now();
    let sound = |n: u64| if n % 48_000 < 480 { (n as f32 * 0.4).sin() * 0.8 } else { 0.0 };
    let (mut tx, mut rx) = m.split();
    let send = async {
        let mut n = 0u64;
        while n < 48_000 * 8 {
            let due = Duration::from_secs_f64((n + 384) as f64 / 48_000.0);
            tokio::time::sleep_until((begun + due).into()).await;
            // Drop one tenth of the packets from the 5th second on.
            if n < 48_000 * 5 || !(n / 384).is_multiple_of(10) {
                tx.send(packet(
                    48_000,
                    n,
                    zero + n as f64 / 48.0,
                    &(0..384).map(|i| sound(n + i)).collect::<Vec<_>>(),
                ))
                .await
                .unwrap();
            }
            if n.is_multiple_of(38_400) {
                tx.send(Message::text(json!({"type": "ping", "t": 1.5}).to_string()))
                    .await
                    .unwrap();
            }
            n += 384;
        }
    };
    let states = Mutex::new(vec![]);
    let read = async {
        while let Some(Ok(v)) = rx.next().await {
            if let Message::Text(t) = v {
                states.lock().unwrap().push(serde_json::from_str::<Value>(&t).unwrap());
            }
        }
    };
    tokio::select! { _ = send => {} _ = read => panic!("closed") }
    let out = stage.out.lock().unwrap().clone();
    let states = states.into_inner().unwrap();
    assert!(states.iter().any(|v| v["type"] == "pong" && v["t"] == 1.5));
    let status: Vec<_> = states.iter().filter(|v| v["type"] == "status").collect();
    let reported = status[4]["latency_ms"].as_f64().unwrap();
    // The engine clock starts at 10 seconds, and so does output frame 0.
    let start = (zero * 1e6 + stage.ahead as f64 - 10e9) * 48e-6;
    let true_ms: Vec<f64> = (1..5)
        .map(|k| {
            let t = (start + k as f64 * 48_000.0) as usize;
            out[t..t + 24_000].iter().position(|v| v.abs() > 0.1).unwrap() as f64 / 48.0
        })
        .collect();
    println!(
        "mouth to mixer over a real socket: {true_ms:.1?} ms, reported {reported:.1} ms, jitter {:.1} ms, limiter adds 1 ms",
        status[4]["jitter_ms"].as_f64().unwrap()
    );
    assert!(
        true_ms[1..].iter().all(|t| (t - reported).abs() < 6.0),
        "reported {reported}, measured {true_ms:?}"
    );
    assert!(reported < 60.0);
    let last = status.last().unwrap();
    println!("10 % lost: {last}");
    assert!(
        status[4]["weak"] == false
            && last["weak"] == true
            && last["loss_pct"].as_f64().unwrap() > 4.0
    );
    host.room("weak", |r| {
        r["phone_mics"][0]["weak"] == true && r["phone_mics"][0]["latency_ms"].is_number()
    })
    .await;

    host.send(json!({"type": "set_phone_mic", "mic_id": id, "speaker": null, "muted": true})).await;
    host.room("muted", |r| r["phone_mics"][0]["muted"] == true).await;
    for _ in 0..100 {
        if stage.mics.lock().unwrap().iter().any(|m| m.id == id && !m.enabled) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(
        stage.mics.lock().unwrap().iter().any(|m| m.id == id && !m.enabled),
        "the engine hears of it"
    );
    stage.stop.store(true, Relaxed);
    s.stop().await;
}

/// The host used by `web/src/lib/phone-mic/testing/browser.mjs`: wait for the browser to connect,
/// then watch ten seconds of audio. The port is written to KARA_PORT_FILE.
#[ignore = "driven by a browser"]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn host_for_a_browser() {
    let stage = Stage::running();
    let s = start(Opts {
        native: true,
        audio: Some(Arc::new(Audio(stage.clone()))),
        ..Default::default()
    })
    .await;
    std::fs::write(std::env::var("KARA_PORT_FILE").unwrap(), s.port.to_string()).unwrap();
    let phone = || s.app().rooms.local().lock().room.phone_mics.first().cloned();
    for _ in 0..1200 {
        if phone().is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let id = phone().expect("no browser").mic_id;
    s.app().services.audio.set_mic_speaker(&id, true).unwrap();
    tokio::time::sleep(Duration::from_secs(2)).await;
    let from = stage.out.lock().unwrap().len();
    tokio::time::sleep(Duration::from_secs(10)).await;
    let out = stage.out.lock().unwrap()[from..].to_vec();
    let on: Vec<bool> = out.chunks(480).map(|c| c.iter().any(|v| v.abs() > 0.02)).collect();
    let starts: Vec<usize> =
        (1..on.len()).filter(|i| on[*i] && !on[i - 1]).map(|i| i * 10).collect();
    println!(
        "sound starts at {starts:?} ms, loudest {:.2}, {:?}",
        out.iter().fold(0.0f32, |a, v| a.max(v.abs())),
        phone()
    );
    let gone = async {
        while phone().is_some() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    let left = std::time::Instant::now();
    tokio::time::timeout(Duration::from_secs(20), gone)
        .await
        .expect("the microphone stays after closing");
    println!("microphone removed {:.1} s after the measurement", left.elapsed().as_secs_f32());
    stage.stop.store(true, Relaxed);
    s.stop().await;
}
