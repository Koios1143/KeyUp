//! Phone as microphone (when the host uses native audio): the phone sends uncompressed audio
//! straight here, and it is then handed to the audio engine.
//! Serves only members of the local room who are on the local network, and each may send only their
//! own microphone. See docs/CONTRACTS.md for the message format.
use crate::{api::Q, error::AppError, security::Auth, services::PhoneMicFeed, state::AppState};
use axum::{
    extract::{
        State,
        ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade},
    },
    response::Response,
};
use kara_core::{ErrorCode, Id};
use std::{
    collections::{HashMap, VecDeque},
    sync::{
        LazyLock, Mutex,
        atomic::{AtomicU64, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};
use tokio_util::sync::CancellationToken;

const HELLO_TIMEOUT: Duration = Duration::from_secs(5);
/// The phone sends a ping at least every second; after the screen locks or it goes out of range,
/// the microphone is released quickly.
const IDLE_TIMEOUT: Duration = Duration::from_secs(4);
/// A brief drop of the main connection does not have to interrupt the audio too.
const MEMBER_GRACE: Duration = Duration::from_secs(10);
const WRITE_TIMEOUT: Duration = Duration::from_secs(3);
const HEADER: usize = 24;
const MAX_SAMPLES: usize = 4800;
const MAX_MESSAGE: usize = HEADER + MAX_SAMPLES * 2;
/// The engine accepts at most 8; leave some extra for those reconnecting.
const MAX_SOCKETS: usize = 16;

#[derive(serde::Deserialize, Default)]
#[serde(default)]
pub struct Params {
    client: Option<String>,
}

pub async fn upgrade(
    State(app): State<AppState>,
    auth: Auth,
    Q(p): Q<Params>,
    ws: WebSocketUpgrade,
) -> Result<Response, AppError> {
    app.limiter.check(&format!("mic:{}", auth.key()), 120, 60.0)?;
    Ok(ws.max_message_size(MAX_MESSAGE).max_frame_size(MAX_MESSAGE).on_upgrade(
        move |mut s| async move {
            let why = run(&app, &auth, p, &mut s).await;
            // The browser cannot see why an upgrade failed, so the reason is always explained
            // inside the connection.
            if let Some(code) = why {
                let _ = send(&mut s, serde_json::json!({ "type": "error", "code": code })).await;
                let _ = s
                    .send(Message::Close(Some(CloseFrame { code: 4400, reason: code.into() })))
                    .await;
            }
        },
    ))
}

/// Each member's current connection. A new connection replaces the old one, because when a phone
/// drops, the old connection may not have noticed yet.
static OPEN: LazyLock<Mutex<HashMap<Id, (u64, CancellationToken)>>> = LazyLock::new(Mutex::default);
struct Seat {
    member: Id,
    serial: u64,
    replaced: CancellationToken,
}
impl Seat {
    fn take(member: &str) -> Option<Self> {
        static SERIAL: AtomicU64 = AtomicU64::new(0);
        let mut g = OPEN.lock().unwrap_or_else(|e| e.into_inner());
        if g.len() >= MAX_SOCKETS && !g.contains_key(member) {
            return None;
        }
        let (serial, replaced) = (SERIAL.fetch_add(1, Relaxed), CancellationToken::new());
        if let Some((_, old)) = g.insert(member.into(), (serial, replaced.clone())) {
            old.cancel();
        }
        Some(Self { member: member.into(), serial, replaced })
    }
    /// Only the last one to leave needs to take the microphone away.
    fn leave(&self) -> bool {
        let mut g = OPEN.lock().unwrap_or_else(|e| e.into_inner());
        let mine = g.get(&self.member).is_some_and(|x| x.0 == self.serial);
        if mine {
            g.remove(&self.member);
        }
        mine
    }
}

#[derive(serde::Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum FromPhone {
    Hello { version: u32 },
    Ping { t: f64 },
}

async fn send(s: &mut WebSocket, v: serde_json::Value) -> bool {
    matches!(
        tokio::time::timeout(WRITE_TIMEOUT, s.send(Message::Text(v.to_string().into()))).await,
        Ok(Ok(()))
    )
}

pub struct Packet<'a> {
    pub rate: u32,
    pub index: u64,
    /** Capture time, in milliseconds of the server clock */
    pub at_ms: Option<f64>,
    samples: &'a [u8],
}
impl<'a> Packet<'a> {
    /// Little-endian: u16 version (1), u16 sample count, u32 sample rate, f64 index of the first
    /// sample, f64 capture time (NaN if unknown), i16 samples.
    pub fn parse(b: &'a [u8]) -> Option<Self> {
        let (h, samples) = b.split_at_checked(HEADER)?;
        let u16_at = |i: usize| u16::from_le_bytes([h[i], h[i + 1]]);
        let f64_at = |i: usize| h[i..i + 8].try_into().map(f64::from_le_bytes).ok();
        let (count, rate) = (u16_at(2) as usize, u32::from_le_bytes([h[4], h[5], h[6], h[7]]));
        let (index, at) = (f64_at(8)?, f64_at(16)?);
        let sane = u16_at(0) == 1
            && (1..=MAX_SAMPLES).contains(&count)
            && samples.len() == count * 2
            && (8_000..=48_000).contains(&rate)
            && index >= 0.0
            && index.fract() == 0.0
            && index < (1u64 << 52) as f64;
        sane.then_some(Self {
            rate,
            index: index as u64,
            at_ms: at.is_finite().then_some(at),
            samples,
        })
    }
    pub fn samples(&self) -> impl Iterator<Item = f32> + 'a {
        self.samples.chunks_exact(2).map(|s| i16::from_le_bytes([s[0], s[1]]) as f32 / 32768.0)
    }
}

/// Whether the connection is good enough: how much audio had to be filled in over the last five
/// seconds.
#[derive(Default)]
struct Quality {
    seen: VecDeque<(Instant, f64)>,
    weak: bool,
    loss: f64,
}
impl Quality {
    fn update(&mut self, now: Instant, concealed_ms: f64, latency_ms: f32) {
        self.seen.push_back((now, concealed_ms));
        while self.seen.len() > 2 && now - self.seen[0].0 > Duration::from_millis(5500) {
            self.seen.pop_front();
        }
        let (t, c) = self.seen[0];
        let span = (now - t).as_secs_f64() * 1000.0;
        if span < 900.0 {
            return;
        }
        self.loss = ((concealed_ms - c) / span * 100.0).clamp(0.0, 100.0);
        self.weak = if self.weak {
            self.loss > 1.0 || latency_ms > 130.0
        } else {
            self.loss > 4.0 || latency_ms > 160.0
        };
    }
}

async fn run(app: &AppState, auth: &Auth, p: Params, s: &mut WebSocket) -> Option<&'static str> {
    let client = p.client.unwrap_or_default();
    let hello = async {
        loop {
            match s.recv().await {
                Some(Ok(Message::Text(t))) => return Some(t),
                Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
                _ => return None,
            }
        }
    };
    let hello = tokio::time::timeout(HELLO_TIMEOUT, hello).await.ok().flatten()?;
    if !matches!(serde_json::from_str(&hello), Ok(FromPhone::Hello { version: 1 })) {
        return Some("invalid");
    }
    // Uncompressed audio only travels over the local network.
    if !auth.peer.lan && !auth.peer.local {
        return Some("not_local");
    }
    let Some(me) = app.phone_mic_member(&client) else { return Some("unauthorized") };
    if !app.phone_mics_on(false) {
        return Some("feature_disabled");
    }
    if !app.native_active() {
        return Some("audio_device_unavailable");
    }
    let Some(seat) = Seat::take(&me.member_id) else { return Some("too_many_microphones") };
    let why = match app.attach_phone_mic(&me.member_id) {
        Ok(mic) => {
            let (audio, id, name) = (app.services.audio.clone(), mic.id.clone(), me.name.clone());
            // The room state is authoritative: the engine may still remember the previous setting
            // for the same phone.
            let speaker = app
                .rooms
                .local()
                .lock()
                .room
                .phone_mics
                .iter()
                .any(|p| p.mic_id == mic.id && p.speaker);
            if let Err(e) = audio.set_mic_speaker(&id, speaker) {
                tracing::warn!("phone microphone: {e}");
            }
            // The engine may need to open a device first.
            match tokio::task::spawn_blocking(move || audio.add_phone_mic(&id, &name)).await {
                Ok(Ok(feed)) => serve(app, &client, &seat, &mic.id, feed, s).await,
                Ok(Err(e)) => {
                    tracing::warn!("phone microphone: {e}");
                    Some(if e.code == ErrorCode::Conflict {
                        "too_many_microphones"
                    } else {
                        "audio_device_unavailable"
                    })
                }
                Err(_) => Some("audio_device_unavailable"),
            }
        }
        Err(e) => {
            tracing::info!("phone microphone: {}", e.0);
            Some("unauthorized")
        }
    };
    if seat.leave() {
        app.detach_phone_mic(&seat.member);
    }
    why
}

async fn serve(
    app: &AppState,
    client: &str,
    seat: &Seat,
    mic: &str,
    mut feed: Box<dyn PhoneMicFeed>,
    s: &mut WebSocket,
) -> Option<&'static str> {
    if !send(s, serde_json::json!({ "type": "ready", "mic_id": mic, "server_ms": feed.clock_ms() }))
        .await
    {
        return None;
    }
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let (mut present, mut heard) = (Instant::now(), Instant::now());
    let (mut quality, mut reported) = (Quality::default(), None);
    // Samples are metered in real time and can make up a one-second stall; the message count is
    // limited separately.
    let (mut samples, mut messages) = (Bucket::new(1.05, 1.5), Bucket::new(400.0, 800.0));
    let mut buf = Vec::with_capacity(MAX_SAMPLES);
    loop {
        let m = tokio::select! {
            _ = app.shutdown.cancelled() => return Some("restart"),
            _ = seat.replaced.cancelled() => return Some("replaced"),
            m = s.recv() => match m { Some(Ok(m)) => m, _ => return None },
            _ = tick.tick() => {
                let now = Instant::now();
                if now - heard > IDLE_TIMEOUT { return Some("idle"); }
                if app.phone_mic_member(client).is_some_and(|m| m.member_id == seat.member) { present = now; }
                if now - present > MEMBER_GRACE { return Some("unauthorized"); }
                if !app.phone_mics_on(true) { return Some("feature_disabled"); }
                if !app.native_active() { return Some("audio_device_unavailable"); }
                if !feed.attached() { return Some("restart"); }
                // The room takes the microphone away when its owner leaves the room.
                let Some(state) = app.rooms.local().lock().room.phone_mics.iter().find(|p| p.mic_id == mic).cloned() else { return Some("unauthorized") };
                let q = feed.quality();
                quality.update(now, q.concealed_ms, q.latency_ms);
                let latency = (q.latency_ms / 5.0).round() * 5.0;
                if reported.is_none_or(|(l, w): (f32, bool)| (q.latency_ms - l).abs() > 6.0 || w != quality.weak) && q.latency_ms > 0.0 {
                    app.report_phone_mic(&seat.member, latency, quality.weak);
                    reported = Some((latency, quality.weak));
                }
                let status = serde_json::json!({ "type": "status", "latency_ms": (q.latency_ms > 0.0).then_some(q.latency_ms), "jitter_ms": q.jitter_ms, "loss_pct": quality.loss, "weak": quality.weak, "speaker": state.speaker, "muted": state.muted });
                if !send(s, status).await { return None; }
                continue;
            }
        };
        if !messages.take(1.0) {
            return Some("invalid");
        }
        match m {
            Message::Binary(b) => {
                let Some(p) = Packet::parse(&b) else { return Some("invalid") };
                heard = Instant::now();
                // Audio arriving faster than real time was not captured by a microphone.
                if !samples.take(p.samples.len() as f64 / 2.0 / p.rate as f64) {
                    continue;
                }
                buf.clear();
                buf.extend(p.samples());
                feed.push(&buf, p.rate, p.index, p.at_ms);
            }
            Message::Text(t) => {
                match serde_json::from_str(&t) {
                    Ok(FromPhone::Ping { t }) if t.is_finite() => {
                        heard = Instant::now();
                        if !send(s, serde_json::json!({ "type": "pong", "t": t, "server_ms": feed.clock_ms() })).await { return None; }
                    }
                    _ => return Some("invalid"),
                }
            }
            Message::Close(_) => return None,
            _ => {}
        }
    }
}

struct Bucket {
    rate: f64,
    burst: f64,
    left: f64,
    at: Instant,
}
impl Bucket {
    fn new(rate: f64, burst: f64) -> Self {
        Self { rate, burst, left: burst, at: Instant::now() }
    }
    fn take(&mut self, n: f64) -> bool {
        let now = Instant::now();
        self.left = (self.left + (now - self.at).as_secs_f64() * self.rate).min(self.burst);
        self.at = now;
        let ok = self.left >= n;
        if ok {
            self.left -= n;
        }
        ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn packet(version: u16, count: u16, rate: u32, index: f64, samples: usize) -> Vec<u8> {
        let mut b = vec![];
        b.extend(version.to_le_bytes());
        b.extend(count.to_le_bytes());
        b.extend(rate.to_le_bytes());
        b.extend(index.to_le_bytes());
        b.extend(f64::NAN.to_le_bytes());
        for i in 0..samples {
            b.extend(((i % 2) as i16 * -16384).to_le_bytes());
        }
        b
    }
    #[test]
    fn packets_are_checked() {
        let b = packet(1, 2, 48_000, 7.0, 2);
        let p = Packet::parse(&b).unwrap();
        assert_eq!(
            (p.rate, p.index, p.at_ms, p.samples().collect::<Vec<_>>()),
            (48_000, 7, None, vec![0.0, -0.5])
        );
        for bad in [
            packet(2, 2, 48_000, 0.0, 2),
            packet(1, 3, 48_000, 0.0, 2),
            packet(1, 0, 48_000, 0.0, 0),
            packet(1, 2, 96_000, 0.0, 2),
            packet(1, 2, 48_000, -1.0, 2),
            packet(1, 2, 48_000, 0.5, 2),
            packet(1, 2, 48_000, f64::INFINITY, 2),
            packet(1, 4801, 48_000, 0.0, 4801),
            vec![1, 0, 3],
        ] {
            assert!(Packet::parse(&bad).is_none());
        }
    }
    #[test]
    fn quality_has_hysteresis() {
        let (mut q, t) = (Quality::default(), Instant::now());
        let mut made_up = 0.0;
        let mut second = |q: &mut Quality, s: u64, ms: f64| {
            made_up += ms;
            q.update(t + Duration::from_secs(s), made_up, 30.0);
            q.weak
        };
        assert!((0..6).all(|s| !second(&mut q, s, 5.0)));
        assert!((6..12).map(|s| second(&mut q, s, 100.0)).last().unwrap());
        assert!(second(&mut q, 12, 20.0));
        assert!(!(13..20).map(|s| second(&mut q, s, 5.0)).last().unwrap());
    }
}
