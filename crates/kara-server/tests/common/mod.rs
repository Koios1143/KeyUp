#![allow(dead_code)]
//! Tests over real HTTP and WebSocket. Each test has its own folder and ports.
use futures_util::{SinkExt, StreamExt};
use kara_core::*;
use kara_server::{
    ServerConfig, ServerHandle,
    demo::{self, audio::DemoAudio, fakes::*},
    library,
    services::*,
    util::write_atomic,
};
use reqwest::{Method, RequestBuilder, StatusCode};
use serde_json::{Value, json};
use std::{path::PathBuf, sync::Arc, time::Duration};
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream,
    tungstenite::{Message, client::IntoClientRequest},
};

pub struct Server {
    pub handle: Option<ServerHandle>,
    pub base: String,
    pub port: u16,
    pub dir: PathBuf,
    pub http: reqwest::Client,
}
pub struct Opts {
    pub link: Option<Arc<dyn LinkService>>,
    pub audio: Option<Arc<dyn NativeAudio>>,
    pub takes: Option<Arc<dyn Takes>>,
    pub search: Option<Arc<dyn MediaSearch>>,
    pub plex_tv: Option<String>,
    pub setup: bool,
    pub native: bool,
    pub dir: Option<PathBuf>,
    pub patch: Value,
    pub https: bool,
    pub tunnel: bool,
    pub disk_free: Option<fn(&std::path::Path) -> Option<u64>>,
    /** Milliseconds per small step of the demo import */
    pub step: u64,
}
impl Default for Opts {
    fn default() -> Self {
        Self {
            link: None,
            audio: None,
            takes: None,
            search: None,
            plex_tv: None,
            setup: false,
            native: false,
            dir: None,
            patch: json!({}),
            https: false,
            tunnel: false,
            disk_free: None,
            step: 5,
        }
    }
}

pub fn temp() -> PathBuf {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(kara_server::util::new_id());
    std::fs::create_dir_all(&d).unwrap();
    d
}
/// Three very short songs whose audio files are arbitrary bytes; only transfer is tested, not
/// playback.
pub fn fixtures(lib: &std::path::Path) {
    for i in 0..3 {
        let id = format!("song-{i}");
        let c = demo::synth::compose(&demo::songs::SONGS[i], &id, i as u64);
        let dir = lib.join(&id);
        library::write_json(&dir.join("chart.json"), &c.chart).unwrap();
        library::write_json(&dir.join("f0.json"), &demo::synth::f0(&c)).unwrap();
        write_atomic(
            &dir.join("instrumental.flac"),
            &(0..200_000u32).map(|x| (x % 251) as u8).collect::<Vec<_>>(),
        )
        .unwrap();
        let s = json!({
            "id": id, "title": demo::songs::SONGS[i].title, "title_reading": demo::songs::SONGS[i].reading, "artist": demo::songs::SONGS[i].artist, "artist_reading": null, "album": null, "year": null, "lang": demo::songs::SONGS[i].lang,
            "duration_ms": c.duration_ms, "bpm": 90.0, "musical_key": null, "tags": [], "source": {"platform": "youtube", "url": null, "external_id": format!("yt{i}"), "uploader": null},
            "stems": {"instrumental": {"path": "instrumental.flac", "mime": "audio/flac", "bytes": 0.0, "gain_db": 0.0}}, "video": null, "cover": null, "color": null, "preview_ms": 0, "sections": [], "range": {"low": 55.0, "high": 74.0, "p10": 58.0, "p90": 70.0},
            "difficulty": 3.0, "parts": 1, "readiness": {"playable": true, "stems": true, "lyrics": true, "timing": true, "melody": true, "video": false},
            "quality": {"lyrics": 1.0, "timing": 1.0, "melody": 1.0, "origin": "user", "needs_review": false, "conflicts": 0}, "added_at": 1000.0 + i as f64, "added_by": null, "play_count": 0, "last_played_at": null
        });
        library::write_json(&dir.join("song.json"), &s).unwrap();
    }
}
pub async fn start(o: Opts) -> Server {
    let dir = o.dir.unwrap_or_else(temp);
    let lib = dir.join("library");
    if !lib.exists() {
        fixtures(&lib);
    }
    let mut s = demo::settings(lib.to_string_lossy().into(), o.setup);
    s.audio.engine = if o.native { AudioEngine::Native } else { AudioEngine::Browser };
    s.network.https = if o.https { HttpsMode::SelfSigned } else { HttpsMode::Off };
    let mut v = serde_json::to_value(&s).unwrap();
    kara_server::settings::merge(&mut v, &o.patch);
    if !dir.join("settings.json").exists() && !o.setup {
        write_atomic(&dir.join("settings.json"), v.to_string().as_bytes()).unwrap();
    }
    let mut c = ServerConfig::new(&dir);
    (c.port, c.https_port, c.mdns) = (Some(0), Some(0), false);
    c.trust_local = !o.tunnel;
    c.plex_tv = o.plex_tv;
    if let Some(f) = o.disk_free {
        c.disk_free = f;
    }
    let archives = kara_server::adapters::LazyArchives::new(
        c.clone(),
        serde_json::from_value(v.clone()).unwrap(),
    );
    let takes = o.takes.unwrap_or_else(|| {
        kara_server::adapters::takes(
            &c,
            &AppSettings::for_scenario(Scenario::Personal, String::new()),
        )
    });
    c.services = Some(Services {
        link: o.link.unwrap_or_else(|| {
            Arc::new(kara_server::adapters::Cloudflared::new(&dir, Arc::new(DemoModels::default())))
        }),
        takes,
        imports: DemoImports::new(lib, Duration::from_millis(o.step)),
        search: o.search.unwrap_or_else(|| Arc::new(DemoSearch)),
        models: Arc::new(DemoModels::default()),
        audio: o.audio.unwrap_or_else(|| Arc::new(DemoAudio::new(o.native))),
        lyrics: Arc::new(BasicLyrics),
        archives,
    });
    let handle = kara_server::run(c).await.unwrap();
    let port = handle.addr().unwrap().port();
    let s = Server {
        handle: Some(handle),
        base: format!("http://localhost:{port}/api/v1"),
        port,
        dir,
        http: reqwest::Client::builder().no_proxy().build().unwrap(),
    };
    // Wait for the background scan to index the test songs
    if !o.setup {
        for _ in 0..200 {
            if s.app().db.read(|c| Ok(library::get(c, "song-2")?.is_some())).await.unwrap() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
    s
}
impl Server {
    pub fn app(&self) -> &kara_server::state::AppState {
        self.handle.as_ref().unwrap().state()
    }
    pub fn req(&self, m: Method, path: &str) -> RequestBuilder {
        self.http.request(m, format!("{}{path}", self.base))
    }
    pub async fn call(
        &self,
        m: Method,
        path: &str,
        token: Option<&str>,
        body: Value,
    ) -> (StatusCode, Value) {
        let mut r = self.req(m, path);
        if let Some(t) = token {
            r = r.bearer_auth(t);
        }
        if !body.is_null() {
            r = r.json(&body);
        }
        send(r).await
    }
    pub async fn get(&self, path: &str, token: Option<&str>) -> (StatusCode, Value) {
        self.call(Method::GET, path, token, Value::Null).await
    }
    pub async fn post(&self, path: &str, token: Option<&str>, body: Value) -> (StatusCode, Value) {
        self.call(Method::POST, path, token, body).await
    }
    /// Create an owner directly in the database and sign in.
    pub async fn owner(&self) -> (String, String) {
        self.account("Owner", Role::Owner).await
    }
    pub async fn account(&self, name: &str, role: Role) -> (String, String) {
        let name = name.to_string();
        self.app()
            .db
            .write(move |c| {
                let p = kara_server::profiles::create(c, &name, role, None)?;
                Ok((kara_server::profiles::issue_token(c, &p)?, p.id))
            })
            .await
            .unwrap()
    }
    /// Simulated imports need a synthesized template.
    pub fn template(&self) {
        let lib = self.dir.join("library");
        let d = lib.join("demo-01");
        std::fs::create_dir_all(&d).unwrap();
        for f in ["song.json", "chart.json", "f0.json"] {
            std::fs::copy(lib.join("song-0").join(f), d.join(f)).unwrap();
        }
        for f in ["original.flac", "instrumental.flac", "lead.flac", "backing.flac", "cover.jpg"] {
            std::fs::write(d.join(f), b"x").unwrap();
        }
    }
    /// The person themselves turns on "Save recordings".
    pub async fn agree(&self, token: &str) {
        assert_eq!(
            self.call(
                Method::PATCH,
                "/me",
                Some(token),
                json!({"singer": {"save_recordings": true}})
            )
            .await
            .0,
            200
        );
    }
    pub async fn guest(&self, name: &str) -> (String, String) {
        let (s, v) = self.post("/auth/guest", None, json!({"name": name})).await;
        assert_eq!(s, 201, "{v}");
        (v["token"].as_str().unwrap().into(), v["me"]["profile"]["id"].as_str().unwrap().into())
    }
    pub async fn ws(&self, hello: Value) -> Ws {
        self.ws_as(hello, None, &[]).await
    }
    pub async fn ws_as(
        &self,
        mut hello: Value,
        client: Option<&str>,
        headers: &[(&'static str, &str)],
    ) -> Ws {
        hello["type"] = json!("hello");
        for k in ["room", "token", "name"] {
            if hello.get(k).is_none() {
                hello[k] = Value::Null;
            }
        }
        let q = client.map(|c| format!("?client={c}")).unwrap_or_default();
        let mut r =
            format!("ws://localhost:{}/api/v1/ws{q}", self.port).into_client_request().unwrap();
        for (k, v) in headers {
            r.headers_mut().insert(*k, v.parse().unwrap());
        }
        let (mut s, _) = tokio_tungstenite::connect_async(r).await.unwrap();
        s.send(Message::text(hello.to_string())).await.unwrap();
        let mut w = Ws { s, id: String::new(), room: Value::Null };
        let m = w.next().await;
        if m["type"] == "welcome" {
            w.id = m["member_id"].as_str().unwrap().into();
            w.room = m["room"].clone();
        } else {
            w.room = m;
        }
        w
    }
    /// Stop and delete the folder; a failed test never gets here, so the data is left for
    /// inspection.
    pub async fn stop(self) {
        let d = self.pause().await;
        for _ in 0..100 {
            if std::fs::remove_dir_all(&d).is_ok() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("{} is still in use after shutdown", d.display())
    }
    /// Stop but keep the data, for testing restarts.
    pub async fn pause(mut self) -> PathBuf {
        self.handle.take().unwrap().shutdown().await;
        self.dir.clone()
    }
}
pub async fn send(mut r: RequestBuilder) -> (StatusCode, Value) {
    // Changing network settings reopens the listener, and it is unreachable for a short while in
    // between.
    let mut left = 40;
    let r = loop {
        let again = r.try_clone();
        match (r.send().await, again) {
            (Err(e), Some(x)) if e.is_connect() && left > 0 => {
                left -= 1;
                r = x;
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            (x, _) => break x.unwrap(),
        }
    };
    let s = r.status();
    let t = r.text().await.unwrap();
    (s, serde_json::from_str(&t).unwrap_or(Value::String(t)))
}
pub struct Ws {
    pub s: WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>,
    pub id: String,
    pub room: Value,
}
impl Ws {
    pub async fn send(&mut self, v: Value) {
        self.s.send(Message::text(v.to_string())).await.unwrap();
    }
    /// The next JSON message; returns null when the connection closes.
    pub async fn next(&mut self) -> Value {
        loop {
            match tokio::time::timeout(Duration::from_secs(10), self.s.next())
                .await
                .expect("ws timeout")
            {
                Some(Ok(Message::Text(t))) => return serde_json::from_str(&t).unwrap(),
                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => return Value::Null,
                _ => {}
            }
        }
    }
    /// Wait for a message that matches.
    pub async fn until(&mut self, what: &str, f: impl Fn(&Value) -> bool) -> Value {
        let end = tokio::time::Instant::now() + Duration::from_secs(12);
        loop {
            let m = self.next().await;
            assert!(!m.is_null(), "closed while waiting for {what}");
            if f(&m) {
                return m;
            }
            assert!(tokio::time::Instant::now() < end, "timeout waiting for {what}");
        }
    }
    pub async fn room(&mut self, what: &str, f: impl Fn(&Value) -> bool) -> Value {
        self.until(what, |m| m["type"] == "room_state" && f(&m["room"])).await["room"].clone()
    }
    pub async fn error(&mut self) -> String {
        self.until("error", |m| m["type"] == "error").await["error"]["code"]
            .as_str()
            .unwrap()
            .into()
    }
    pub fn enqueue(song: &str) -> Value {
        json!({"type": "enqueue", "song_id": song, "key": null, "next": false, "singers": []})
    }
}
pub const LAN: (&str, &str) = ("x-forwarded-for", "192.168.1.50");
pub const WAN: (&str, &str) = ("x-forwarded-for", "203.0.113.9");

/// The queue has `n` songs and all are ready to sing; songs still being prepared also appear in the
/// queue first.
pub fn ready(n: usize) -> impl Fn(&Value) -> bool {
    move |r| {
        let q = r["queue"].as_array().unwrap();
        q.len() == n && q.iter().all(|i| i["job_id"].is_null())
    }
}
pub fn score(total: f64) -> Value {
    let b = json!({"pitch": 96.0, "stability": 80.0, "expression": 80.0, "rhythm": 80.0, "long_tone": 80.0, "technique": 80.0});
    json!({"total": total, "rank": "d", "bonus": 0.0, "breakdown": b, "lines": [], "techniques": [], "max_combo": 0, "coverage": 1.0, "difficulty": "normal", "trace_hop_ms": 20.0, "trace": vec![6000; 1200]})
}
pub fn result(song: &str, part: &str, total: f64) -> Value {
    json!({"id": kara_server::util::new_id(), "song_id": song, "song_title": "", "song_artist": "", "profile_id": null, "part": part, "key": 0, "rate": 1.0, "score": score(total), "recording": null, "room_id": null, "partners": [], "personal_best": false, "sung_at": 0.0})
}
