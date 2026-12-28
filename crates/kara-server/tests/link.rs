//! Invite link: everyone coming through the tunnel is an outsider, and the link opens and closes
//! with the rooms.
mod common;
use async_trait::async_trait;
use common::*;
use futures_util::StreamExt;
use kara_core::*;
use kara_server::{services::*, tunnel::Pace};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU16, AtomicU32, Ordering::SeqCst},
    },
    time::Duration,
};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_util::sync::CancellationToken;

/// A fake tunnel program. `ask` really connects to the tunnel listener, so the host name and answer
/// must both be right.
#[derive(Default)]
struct Fake {
    installed: AtomicBool,
    port: AtomicU16,
    runs: AtomicU32,
    running: AtomicU32,
    /** What happens on each start; once exhausted it works normally */
    script: Mutex<VecDeque<(LinkProblem, &'static str)>>,
    kill: Mutex<Option<CancellationToken>>,
    silent: AtomicBool,
    impostor: AtomicBool,
}
struct Count<'a>(&'a AtomicU32);
impl Drop for Count<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, SeqCst);
    }
}
#[async_trait]
impl LinkService for Fake {
    async fn program(&self) -> Option<PathBuf> {
        self.installed.load(SeqCst).then(|| "fake".into())
    }
    fn tool(&self) -> PlanItem {
        PlanItem {
            id: "cloudflared".into(),
            kind: PlanKind::Tool,
            name: "cloudflared".into(),
            tasks: vec![],
            languages: vec![],
            bytes: 5e7,
            approximate: false,
            license: "Apache-2.0".into(),
            commercial_use: true,
            homepage: "https://example.com".into(),
            state: ModelState::Missing,
            progress: 0.0,
            error: None,
        }
    }
    async fn download(
        &self,
        progress: &(dyn Fn(f32) + Send + Sync),
        _: &CancellationToken,
    ) -> SvcResult<PathBuf> {
        progress(0.5);
        self.installed.store(true, SeqCst);
        Ok("fake".into())
    }
    async fn run(
        &self,
        _: &Path,
        port: u16,
        cancel: &CancellationToken,
        say: &(dyn Fn(LinkEvent) + Send + Sync),
    ) -> SvcResult<()> {
        self.running.fetch_add(1, SeqCst);
        let _count = Count(&self.running);
        self.port.store(port, SeqCst);
        let n = self.runs.fetch_add(1, SeqCst) + 1;
        if let Some((p, d)) = self.script.lock().unwrap().pop_front() {
            say(LinkEvent::Trouble(p, d.into()));
            return Ok(());
        }
        say(LinkEvent::Url(format!("https://test-{n}.trycloudflare.com")));
        say(LinkEvent::Joined);
        let kill = CancellationToken::new();
        *self.kill.lock().unwrap() = Some(kill.clone());
        tokio::select! { () = cancel.cancelled() => {}, () = kill.cancelled() => {} }
        Ok(())
    }
    async fn ask(&self, url: &str, nonce: &str, _: bool) -> Result<String, LinkProblem> {
        if self.silent.load(SeqCst) {
            return Err(LinkProblem::NotAnswering);
        }
        if self.impostor.load(SeqCst) {
            return Ok("0".repeat(64));
        }
        let r = reqwest::Client::builder()
            .no_proxy()
            .build()
            .unwrap()
            .get(format!("http://127.0.0.1:{}/api/v1/ping?n={nonce}", self.port.load(SeqCst)))
            .header("host", url.trim_start_matches("https://").trim_end_matches('/'))
            .send()
            .await
            .map_err(|_| LinkProblem::NotAnswering)?;
        if !r.status().is_success() {
            return Err(LinkProblem::NotAnswering);
        }
        Ok(r.json::<Value>().await.unwrap()["proof"].as_str().unwrap().into())
    }
    fn pace(&self) -> Pace {
        let m = Duration::from_millis;
        Pace {
            announce: m(1500),
            first: m(10),
            settle: m(400),
            retry: m(20),
            watch: m(60),
            rooms: m(50),
            brief: m(300),
            rest: m(20),
        }
    }
}

async fn open(fake: &Arc<Fake>, patch: Value) -> (Server, String, String) {
    let mut p = json!({"features": {"online_rooms": true}});
    kara_server::settings::merge(&mut p, &patch);
    let s = start(Opts { link: Some(fake.clone()), patch: p, ..Default::default() }).await;
    let owner = s.owner().await.0;
    let (st, room) = s.post("/rooms", Some(&owner), json!({"name": "R"})).await;
    assert_eq!(st, 201, "{room}");
    (s, owner, room["code"].as_str().unwrap().into())
}
async fn wait(s: &Server, owner: &str, state: &str) -> Value {
    let mut v = Value::Null;
    for _ in 0..300 {
        v = s.get("/link", Some(owner)).await.1;
        if v["state"] == state {
            return v;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("never {state}: {v}");
}
fn ready() -> Arc<Fake> {
    let f = Arc::new(Fake::default());
    f.installed.store(true, SeqCst);
    f
}
/// A request coming in through the tunnel.
fn via(s: &Server, f: &Fake, m: Method, path: &str, from: &str) -> reqwest::RequestBuilder {
    s.http
        .request(m, format!("http://127.0.0.1:{}{path}", f.port.load(SeqCst)))
        .header("host", format!("test-{}.trycloudflare.com", f.runs.load(SeqCst)))
        .header("cf-connecting-ip", from)
        .header("x-forwarded-for", from)
        .header("x-forwarded-proto", "https")
}

#[tokio::test]
async fn a_link_needs_a_room_and_consent() {
    let f = Arc::new(Fake::default());
    let (s, owner, code) = open(&f, json!({})).await;
    let member = s.account("M", Role::Member).await.0;
    for (m, p) in [
        (Method::GET, "/link"),
        (Method::POST, "/link"),
        (Method::DELETE, "/link"),
        (Method::POST, "/link/check"),
    ] {
        assert_eq!(s.call(m.clone(), p, Some(&member), Value::Null).await.0, 403, "{m} {p}");
        assert_eq!(s.call(m.clone(), p, None, Value::Null).await.0, 401, "{m} {p}");
    }
    assert_eq!(s.get("/link", Some(&owner)).await.1["state"], "off", "never on by itself");
    let (st, v) = s.post("/link", Some(&owner), Value::Null).await;
    assert_eq!((st.as_u16(), v["state"].as_str()), (200, Some("needs_download")), "{v}");
    assert_eq!(
        (v["tool"]["bytes"].as_f64(), v["tool"]["homepage"].as_str()),
        (Some(5e7), Some("https://example.com"))
    );
    assert_eq!(f.runs.load(SeqCst), 0, "nothing starts before the owner agrees");
    s.post("/link", Some(&owner), json!({"download": true})).await;
    let v = wait(&s, &owner, "ready").await;
    assert_eq!(v["url"], "https://test-1.trycloudflare.com");
    assert_eq!(s.get("/info", None).await.1["link"], v["url"]);
    // Pressing again does not open another one.
    s.post("/link", Some(&owner), Value::Null).await;
    assert_eq!(f.runs.load(SeqCst), 1);
    // Closing the last room closes the link too.
    assert_eq!(
        s.call(Method::DELETE, &format!("/rooms/{code}"), Some(&owner), Value::Null).await.0,
        204
    );
    wait(&s, &owner, "off").await;
    assert_eq!((f.running.load(SeqCst), s.get("/info", None).await.1["link"].is_null()), (0, true));
    assert_eq!(s.post("/link", Some(&owner), Value::Null).await.0, 409);
    s.stop().await;
}

#[tokio::test]
async fn turning_it_off_closes_the_door() {
    let f = ready();
    let (s, owner, _) = open(&f, json!({})).await;
    s.post("/link", Some(&owner), Value::Null).await;
    wait(&s, &owner, "ready").await;
    assert_eq!(
        via(&s, &f, Method::GET, "/api/v1/info", "203.0.113.9").send().await.unwrap().status(),
        200
    );
    assert_eq!(s.call(Method::DELETE, "/link", Some(&owner), Value::Null).await.0, 204);
    let port = f.port.load(SeqCst);
    let mut up = true;
    for _ in 0..150 {
        up = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.is_ok();
        if !up {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(!up);
    assert_eq!(f.running.load(SeqCst), 0);
    // Turning off "online rooms" does the same.
    s.post("/link", Some(&owner), Value::Null).await;
    wait(&s, &owner, "ready").await;
    assert_eq!(
        s.call(
            Method::PATCH,
            "/settings",
            Some(&owner),
            json!({"features": {"online_rooms": false}})
        )
        .await
        .0,
        200
    );
    wait(&s, &owner, "off").await;
    s.stop().await;
    // Nothing is left behind when the program exits either.
    let f = ready();
    let (s, owner, _) = open(&f, json!({})).await;
    s.post("/link", Some(&owner), Value::Null).await;
    wait(&s, &owner, "ready").await;
    s.stop().await;
    assert_eq!(f.running.load(SeqCst), 0);
}

#[tokio::test]
async fn people_from_the_link_are_always_outside() {
    let f = ready();
    let (s, owner, code) = open(&f, json!({"network": {"lan": true}})).await;
    s.post("/link", Some(&owner), Value::Null).await;
    wait(&s, &owner, "ready").await;
    // Pretending to be home, the host or a proxy does not work.
    for from in ["203.0.113.9", "192.168.1.5", "127.0.0.1", "::1", "not an address"] {
        let r = via(&s, &f, Method::GET, "/api/v1/info", from)
            .header("x-real-ip", "127.0.0.1")
            .header("forwarded", "for=127.0.0.1")
            .send()
            .await
            .unwrap();
        assert!(
            r.headers().contains_key("strict-transport-security")
                && r.headers()["x-robots-tag"].to_str().unwrap().contains("noindex")
        );
        let v: Value = r.json().await.unwrap();
        assert_eq!(
            (
                v["outside"].as_bool(),
                v["urls"].as_array().map(Vec::len),
                v["secure_urls"].as_array().map(Vec::len)
            ),
            (Some(true), Some(0), Some(0)),
            "{from}"
        );
        assert_eq!(
            via(&s, &f, Method::GET, "/api/v1/songs", from).send().await.unwrap().status(),
            401,
            "{from}"
        );
        assert_eq!(
            via(&s, &f, Method::GET, "/api/v1/rooms", from).send().await.unwrap().status(),
            401
        );
        assert_eq!(
            via(&s, &f, Method::GET, "/api/v1/settings", from).send().await.unwrap().status(),
            401
        );
        let v: Value = via(&s, &f, Method::GET, "/api/v1/setup", from)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(
            (v["allowed"].as_bool(), v["code"].is_null(), v["library_path"].is_null()),
            (Some(false), true, true)
        );
        assert_eq!(
            via(&s, &f, Method::POST, "/api/v1/setup", from)
                .json(&json!({"scenario": "personal", "owner": {"name": "X"}}))
                .send()
                .await
                .unwrap()
                .status(),
            403
        );
    }
    assert!(
        !s.req(Method::GET, "/info")
            .send()
            .await
            .unwrap()
            .headers()
            .contains_key("strict-transport-security")
    );
    // Only the current name can get in; another program connecting to this port cannot pose as this
    // machine either.
    for h in [
        "localhost",
        "127.0.0.1",
        "other.trycloudflare.com",
        "test-1.trycloudflare.com.evil.example",
    ] {
        let r = s
            .http
            .get(format!("http://127.0.0.1:{}/api/v1/info", f.port.load(SeqCst)))
            .header("host", h)
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 403, "{h}");
    }
    // The normal ports do not accept that name just because the link is open.
    assert_eq!(
        s.req(Method::GET, "/info")
            .header("host", "test-1.trycloudflare.com")
            .send()
            .await
            .unwrap()
            .status(),
        403
    );

    let guest = |room: Option<&str>, from: &str| {
        via(&s, &f, Method::POST, "/api/v1/auth/guest", from)
            .json(&json!({"name": "G", "room": room}))
            .send()
    };
    assert_eq!(guest(None, "203.0.113.9").await.unwrap().status(), 403);
    let r = guest(Some(&code), "203.0.113.9").await.unwrap();
    assert_eq!(r.status(), 201);
    for c in r.headers().get_all("set-cookie") {
        let c = c.to_str().unwrap();
        assert!(
            c.contains("Secure") && c.contains("HttpOnly") && c.contains("SameSite=Lax"),
            "{c}"
        );
    }
    let token = r.json::<Value>().await.unwrap()["token"].as_str().unwrap().to_string();
    assert_eq!(
        via(&s, &f, Method::GET, "/api/v1/songs", "203.0.113.9")
            .bearer_auth(&token)
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
    // Guests cannot see the settings or open and close the link.
    for (m, p) in [
        (Method::GET, "/api/v1/settings"),
        (Method::DELETE, "/api/v1/link"),
        (Method::GET, "/api/v1/audio/devices"),
    ] {
        assert_eq!(
            via(&s, &f, m, p, "203.0.113.9").bearer_auth(&token).send().await.unwrap().status(),
            403,
            "{p}"
        );
    }
    // An owner without a PIN cannot sign in from outside.
    let id = s.get("/me", Some(&owner)).await.1["profile"]["id"].clone();
    assert_eq!(
        via(&s, &f, Method::POST, "/api/v1/auth/login", "203.0.113.9")
            .json(&json!({"profile_id": id, "room": code}))
            .send()
            .await
            .unwrap()
            .status(),
        403
    );
    s.stop().await;
}

#[tokio::test]
async fn sockets_check_the_page_and_the_address() {
    let f = ready();
    let (s, owner, code) = open(&f, json!({"features": {"phone_mic": true}})).await;
    s.post("/link", Some(&owner), Value::Null).await;
    wait(&s, &owner, "ready").await;
    let connect = |path: &str, origin: &'static str| {
        let mut r = format!("ws://127.0.0.1:{}/api/v1{path}", f.port.load(SeqCst))
            .into_client_request()
            .unwrap();
        for (k, v) in [
            ("host", "test-1.trycloudflare.com"),
            ("origin", origin),
            ("cf-connecting-ip", "192.168.1.7"),
        ] {
            r.headers_mut().insert(k, v.parse().unwrap());
        }
        tokio_tungstenite::connect_async(r)
    };
    for bad in [
        "https://evil.example",
        "http://test-1.trycloudflare.com",
        "http://localhost",
        "https://test-2.trycloudflare.com",
        "null",
    ] {
        assert!(connect("/ws", bad).await.is_err(), "{bad}");
    }
    let token = via(&s, &f, Method::POST, "/api/v1/auth/guest", "203.0.113.9")
        .header("origin", "https://test-1.trycloudflare.com")
        .json(&json!({"name": "G", "room": code}))
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap()["token"]
        .as_str()
        .unwrap()
        .to_string();
    let (mut ws, _) = connect("/ws", "https://test-1.trycloudflare.com").await.unwrap();
    futures_util::SinkExt::send(
        &mut ws,
        tokio_tungstenite::tungstenite::Message::text(
            json!({"type": "hello", "kind": "remote", "room": code, "token": token, "name": null})
                .to_string(),
        ),
    )
    .await
    .unwrap();
    let m =
        tokio::time::timeout(Duration::from_secs(5), ws.next()).await.unwrap().unwrap().unwrap();
    assert!(m.to_text().unwrap().contains("\"welcome\""), "{m}");
    // Phone microphones are only for the same network, even for an address that looks like the LAN.
    let (mut mic, _) = connect("/mic?client=x", "https://test-1.trycloudflare.com").await.unwrap();
    futures_util::SinkExt::send(
        &mut mic,
        tokio_tungstenite::tungstenite::Message::text(
            json!({"type": "hello", "version": 1}).to_string(),
        ),
    )
    .await
    .unwrap();
    let m =
        tokio::time::timeout(Duration::from_secs(5), mic.next()).await.unwrap().unwrap().unwrap();
    assert!(m.to_string().contains("not_local"), "{m}");
    s.stop().await;
}

#[tokio::test]
async fn limits_count_the_real_address() {
    let f = ready();
    let (s, owner, _) = open(&f, json!({})).await;
    s.post("/link", Some(&owner), Value::Null).await;
    wait(&s, &owner, "ready").await;
    let speed = async |from: &str| {
        via(&s, &f, Method::GET, "/api/v1/speed?bytes=1000", from)
            .header("x-forwarded-for", "198.51.100.1")
            .send()
            .await
            .unwrap()
            .status()
    };
    for _ in 0..10 {
        assert_eq!(speed("203.0.113.1").await, 200);
    }
    assert_eq!(speed("203.0.113.1").await, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(speed("203.0.113.2").await, 200, "another visitor has an own limit");
    // When connecting directly to the normal port, a self-supplied address does not count, however
    // many are tried it is the same person.
    let mut last = StatusCode::OK;
    for i in 0..11 {
        last = s
            .req(Method::GET, "/speed?bytes=1000")
            .header("cf-connecting-ip", format!("203.0.113.{}", 100 + i))
            .send()
            .await
            .unwrap()
            .status();
    }
    assert_eq!(last, 429);
    s.stop().await;
}

#[tokio::test]
async fn a_lost_tunnel_comes_back_with_a_new_address() {
    let f = ready();
    let (s, owner, _) = open(&f, json!({})).await;
    s.post("/link", Some(&owner), Value::Null).await;
    assert_eq!(wait(&s, &owner, "ready").await["changed"], false);
    f.kill.lock().unwrap().take().unwrap().cancel();
    let mut v = Value::Null;
    for _ in 0..200 {
        v = s.get("/link", Some(&owner)).await.1;
        if v["url"] == "https://test-2.trycloudflare.com" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(
        (v["url"].as_str(), v["changed"].as_bool()),
        (Some("https://test-2.trycloudflare.com"), Some(true))
    );
    // The old name is no longer valid.
    assert_eq!(
        s.http
            .get(format!("http://127.0.0.1:{}/api/v1/info", f.port.load(SeqCst)))
            .header("host", "test-1.trycloudflare.com")
            .send()
            .await
            .unwrap()
            .status(),
        403
    );
    // Temporarily unresponsive: explain why but keep the URL, and keep using it once it recovers.
    f.silent.store(true, SeqCst);
    let v = wait(&s, &owner, "failed").await;
    assert_eq!(
        (v["problem"].as_str(), v["url"].as_str()),
        (Some("not_answering"), Some("https://test-2.trycloudflare.com"))
    );
    f.silent.store(false, SeqCst);
    wait(&s, &owner, "ready").await;
    assert_eq!(f.runs.load(SeqCst), 2);
    s.stop().await;
}

#[tokio::test]
async fn failures_say_why() {
    for (script, silent, impostor, want, runs) in [
        (vec![(LinkProblem::Busy, "429")], false, false, "busy", 1),
        (vec![(LinkProblem::NoInternet, "no such host"); 4], false, false, "no_internet", 4),
        (vec![], true, false, "not_answering", 1),
        // It cannot report success when the name leads to someone else's server.
        (vec![], false, true, "not_answering", 1),
    ] {
        let f = ready();
        *f.script.lock().unwrap() = script.into();
        f.silent.store(silent, SeqCst);
        f.impostor.store(impostor, SeqCst);
        let (s, owner, _) = open(&f, json!({})).await;
        s.post("/link", Some(&owner), Value::Null).await;
        let v = wait(&s, &owner, "failed").await;
        assert_eq!((v["problem"].as_str(), v["url"].is_null()), (Some(want), true), "{v}");
        assert_eq!(f.runs.load(SeqCst), runs);
        assert!(s.get("/info", None).await.1["link"].is_null());
        s.stop().await;
    }
}

#[tokio::test]
async fn a_short_pin_is_not_enough() {
    let f = ready();
    let (s, owner, _) = open(&f, json!({"network": {"lan": false}})).await;
    let pin = |p: &'static str| json!({"pin": p});
    assert_eq!(s.call(Method::PATCH, "/me", Some(&owner), pin("1234")).await.0, 200);
    let (st, v) = s.post("/link", Some(&owner), Value::Null).await;
    assert_eq!((st.as_u16(), v["code"].as_str()), (400, Some("pin_too_short")), "{v}");
    assert_eq!(f.runs.load(SeqCst), 0);
    s.stop().await;
}

#[tokio::test]
async fn the_own_address_is_checked_too() {
    let f = ready();
    let (s, owner, _) = open(&f, json!({})).await;
    assert_eq!(s.post("/link/check", Some(&owner), Value::Null).await.0, 404);
    assert_eq!(
        s.call(
            Method::PATCH,
            "/settings",
            Some(&owner),
            json!({"network": {"public_url": "https://sing.example.com/"}})
        )
        .await
        .0,
        200
    );
    assert_eq!(s.get("/info", None).await.1["own_url"], "https://sing.example.com");
    f.impostor.store(true, SeqCst);
    assert_eq!(
        s.post("/link/check", Some(&owner), Value::Null).await.1["problem"],
        "not_this_server"
    );
    f.impostor.store(false, SeqCst);
    f.port.store(s.port, SeqCst);
    let v = s.post("/link/check", Some(&owner), Value::Null).await.1;
    assert!(v["problem"].is_null(), "{v}");
    s.stop().await;
}

#[tokio::test]
async fn measuring_is_small_and_plain() {
    let s = start(Opts::default()).await;
    assert_eq!(s.get("/ping?n=", None).await.0, 400);
    assert_eq!(s.get("/ping?n=../x", None).await.0, 400);
    let (a, b) = (s.get("/ping?n=abc", None).await.1, s.get("/ping?n=abd", None).await.1);
    assert!(a["proof"].as_str().unwrap().len() == 64 && a != b);
    let r = s.req(Method::GET, "/speed?bytes=100000").send().await.unwrap();
    assert_eq!(
        (
            r.headers()["content-length"].to_str().unwrap(),
            r.headers()["cache-control"].to_str().unwrap()
        ),
        ("100000", "no-store")
    );
    assert_eq!(r.bytes().await.unwrap().len(), 100_000);
    assert_eq!(
        s.req(Method::GET, "/speed?bytes=999999999")
            .send()
            .await
            .unwrap()
            .bytes()
            .await
            .unwrap()
            .len(),
        4_000_000
    );
    s.stop().await;
}
