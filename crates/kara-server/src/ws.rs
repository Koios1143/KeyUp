//! WebSocket connection: the first message must be Hello, after which messages from protocol.rs
//! flow both ways.
use crate::{
    api::Q,
    error::AppError,
    profiles,
    rooms::{
        RoomCell,
        outbox::{self, encode},
        state::Join,
    },
    security::{Auth, Slot},
    state::AppState,
    util::{clean_text, now_ms, sha256_hex},
};
use axum::{
    extract::{
        State,
        ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade},
    },
    response::Response,
};
use futures_util::{SinkExt, StreamExt};
use kara_core::*;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::broadcast::{Receiver, error::RecvError};

const HELLO_TIMEOUT: Duration = Duration::from_secs(10);
const IDLE_TIMEOUT: Duration = Duration::from_secs(60);
const KEEPALIVE: Duration = Duration::from_secs(20);
/// How often to recheck that a sign-in is still valid. Expiry sends no revocation notice.
const RECHECK: Duration = Duration::from_secs(50);
const WRITE_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(serde::Deserialize, Default)]
#[serde(default)]
pub struct Params {
    /// A reconnect key chosen by the client (one random string per tab). Reconnecting with the same
    /// key keeps the original member_id.
    client: Option<String>,
}
pub async fn upgrade(
    State(app): State<AppState>,
    auth: Auth,
    Q(p): Q<Params>,
    ws: WebSocketUpgrade,
) -> Result<Response, AppError> {
    app.limiter.check(&format!("ws:{}", auth.key()), 300, 60.0)?;
    Ok(ws
        .max_message_size(4 << 20)
        .max_frame_size(4 << 20)
        .on_upgrade(move |s| async move { run(app, auth, p, s).await }))
}

struct Joined {
    room: Arc<RoomCell>,
    member: Id,
    epoch: u64,
    drain: outbox::Drain,
    token: Option<String>,
    revoked: Receiver<String>,
    _slot: Slot,
}

async fn join(
    app: &AppState,
    auth: &Auth,
    params: &Params,
    hello: ClientMessage,
) -> Result<Joined, AppError> {
    let ClientMessage::Hello { kind, room, token, name } = hello else {
        return Err(AppError::invalid("first message must be hello"));
    };
    // Start listening for revocation notices before reading the sign-in state, so revocations in
    // between are not missed.
    let revoked = app.revoked.subscribe();
    let (mut profile, mut hash, mut scope) = (None, None, None);
    if let Some(t) = token.filter(|t| !t.is_empty()) {
        let f = profiles::authenticate(app, &t).await?.ok_or_else(AppError::unauthorized)?;
        (profile, hash, scope) = (Some(f.profile), Some(f.hash), f.scope);
    } else if let Some(h) = &auth.token_hash {
        // They may have signed out or changed roles between establishing the connection and hello.
        let (p, s) = profiles::by_hash(app, h).await?.ok_or_else(AppError::unauthorized)?;
        (profile, hash, scope) = (Some(p), Some(h.clone()), s);
    }
    if scope == Some(profiles::Scope::Read) && kind != ClientKind::Viewer {
        return Err(AppError::forbidden("this token can only connect as a viewer"));
    }
    let role = profile.as_ref().map_or(Role::Guest, |p| p.role);
    let profile_pending = profile.as_ref().is_some_and(|p| p.pending);
    let (local, features) = (auth.peer.local, app.settings().features.clone());
    let resume = params
        .client
        .as_deref()
        .filter(|c| (8..=128).contains(&c.len()))
        .map(|c| sha256_hex(c.as_bytes()));
    // Someone who was just inside can get back even if the room code changed or others guessed too
    // many times.
    let back = match (room.as_deref().map(str::trim), &resume, &profile) {
        (Some(c), Some(k), Some(p)) => {
            app.rooms.all().into_iter().find(|r| r.lock().returning(c, k, &p.id))
        }
        _ => None,
    };
    let cell = match back {
        Some(r) => r,
        None => app.enter(&auth.peer, profile.as_ref(), room.as_deref())?,
    };
    if profile.is_none() && !local && !features.guests {
        return Err(AppError::unauthorized());
    }
    if kind == ClientKind::Remote && !local && !features.phone_remote {
        return Err(AppError::disabled("phone_remote"));
    }
    if kind == ClientKind::Stage && !local && role == Role::Guest {
        return Err(AppError::forbidden("the stage must be opened on the host or by a member"));
    }
    let slot = Slot::take(app, &auth.peer, profile.as_ref(), kind)?;
    if profile.is_none()
        && let Some(n) = name.map(|n| clean_text(&n, 24)).filter(|n| !n.is_empty())
    {
        // A temporary guest who is not signed in: exists only in this room, and scores carry no
        // name.
        let id =
            resume.as_ref().map_or_else(crate::util::new_id, |r| format!("guest-{}", &r[..16]));
        profile = Some(Profile {
            card: profiles::default_card(&id),
            id,
            name: n,
            role: Role::Guest,
            avatar: None,
            banner: None,
            bio: String::new(),
            title: None,
            has_pin: false,
            pending: false,
            queue_limit: None,
            level: 1,
            created_at: now_ms(),
            last_seen_at: None,
        });
    }
    let (out, drain) = outbox::channel(&app.shutdown);
    let (member, epoch) = app.with_room(&cell, |r, ctx, _| {
        r.join(
            Join {
                kind,
                profile,
                role,
                api: scope.is_some(),
                from: hash.is_none().then(|| auth.peer.key()),
                phone: kind == ClientKind::Remote && !local,
                resume,
                out,
            },
            ctx.now,
        )
    })?;
    // They may be revoked, or their role changed, while joining.
    if let Some(h) = &hash {
        match profiles::by_hash(app, h).await? {
            Some((p, _)) => {
                if p.role != role || profile_pending != p.pending {
                    app.with_room(&cell, |r, _, _| r.profile_updated(&p));
                }
            }
            None => {
                app.with_room(&cell, |r, ctx, _| r.leave(&member, epoch, ctx.now));
                return Err(AppError::unauthorized());
            }
        }
    }
    Ok(Joined { room: cell, member, epoch, drain, token: hash, revoked, _slot: slot })
}

async fn close(mut s: WebSocket, code: u16, e: AppError) {
    let _ = s.send(Message::Text(encode(&ServerMessage::Error { error: e.0.clone() }))).await;
    let reason = crate::db::enum_str(&e.0.code);
    let _ = s.send(Message::Close(Some(CloseFrame { code, reason: reason.into() }))).await;
}

/// Operations that have been removed. Pages not yet reloaded may still send them; just skip them,
/// as they are not errors.
fn retired(text: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(text).is_ok_and(|v| v["type"] == "set_chorus_only")
}

async fn run(app: AppState, auth: Auth, params: Params, mut socket: WebSocket) {
    let hello = async {
        while let Some(Ok(m)) = socket.recv().await {
            match m {
                Message::Text(t) => return Some(t),
                Message::Ping(_) | Message::Pong(_) => {}
                _ => return None,
            }
        }
        None
    };
    let Ok(Some(text)) = tokio::time::timeout(HELLO_TIMEOUT, hello).await else { return };
    let joined = match serde_json::from_str::<ClientMessage>(&text) {
        Ok(h) => join(&app, &auth, &params, h).await,
        Err(e) => Err(AppError::invalid(e.to_string())),
    };
    let mut j = match joined {
        Ok(j) => j,
        Err(e) => return close(socket, outbox::close_code(e.0.code), e).await,
    };
    // TURN credentials are only given to people who signed in with an account and are in an online
    // room.
    let mut ice = app.settings().network.ice_servers.clone();
    if j.room.is_local || j.token.is_none() {
        ice.retain(|s| s.credential.is_none());
    }
    let welcome = {
        let g = j.room.lock();
        ServerMessage::Welcome {
            member_id: j.member.clone(),
            room: g.room.clone(),
            server_time: now_ms(),
            ice_servers: Some(ice),
        }
    };
    let (mut tx, mut rx) = socket.split();
    let Some(out) = j.room.lock().conns.get(&j.member).map(|c| c.out.clone()) else { return };
    if tx.send(Message::Text(encode(&welcome))).await.is_err() {
        j.room.lock().leave(&j.member, j.epoch, now_ms());
        return;
    }

    let closed = out.closed.clone();
    let writer = tokio::spawn(async move {
        let mut keep = tokio::time::interval(KEEPALIVE);
        keep.tick().await;
        loop {
            let m = tokio::select! { m = j.drain.next() => match m { Some(m) => Message::Text(m), None => break }, _ = keep.tick() => Message::Ping(Default::default()) };
            // When the other side is not reading, shutting down the server need not wait for the
            // write to time out.
            let late = async {
                closed.cancelled().await;
                tokio::time::sleep(Duration::from_secs(1)).await
            };
            if !tokio::select! { r = tokio::time::timeout(WRITE_TIMEOUT, tx.send(m)) => matches!(r, Ok(Ok(()))), _ = late => false }
            {
                break;
            }
        }
        let (code, reason) = j.drain.farewell();
        let _ = tokio::time::timeout(
            Duration::from_secs(1),
            tx.send(Message::Close(Some(CloseFrame { code, reason: reason.into() }))),
        )
        .await;
    });

    // 40 ordinary commands per second and 120 pitch and position messages per second, with short
    // bursts allowed.
    let (mut commands, mut stream) = (Bucket::new(40.0, 120.0), Bucket::new(120.0, 480.0));
    let mut recheck = tokio::time::interval_at(tokio::time::Instant::now() + RECHECK, RECHECK);
    recheck.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut heard = tokio::time::Instant::now();
    loop {
        let msg = tokio::select! {
            _ = out.closed.cancelled() => break,
            r = j.revoked.recv() => {
                let end = match (&r, &j.token) {
                    (Ok(h), Some(t)) => h == t,
                    // When notices are missed because too many were revoked at once, check directly
                    // whether it is still valid.
                    (Err(RecvError::Lagged(_)), Some(t)) => !profiles::by_hash(&app, t).await.is_ok_and(|x| x.is_some()),
                    _ => false,
                };
                if end { break } else { continue }
            }
            _ = recheck.tick() => {
                // Do not disconnect when the database cannot be read; check again next time.
                if let Some(t) = &j.token && matches!(profiles::by_hash(&app, t).await, Ok(None)) { break }
                continue;
            }
            m = tokio::time::timeout_at(heard + IDLE_TIMEOUT, rx.next()) => match m { Ok(Some(Ok(m))) => { heard = tokio::time::Instant::now(); m } _ => break },
        };
        let text = match msg {
            Message::Text(t) => t,
            Message::Close(_) => break,
            _ => continue,
        };
        let msg = match serde_json::from_str::<ClientMessage>(&text) {
            Ok(m) => m,
            Err(e) => {
                if !retired(&text) {
                    out.control(encode(&ServerMessage::Error {
                        error: AppError::invalid(e.to_string()).0,
                    }));
                }
                if !commands.take() {
                    break;
                }
                continue;
            }
        };
        if let ClientMessage::Ping { t } = msg {
            if commands.take() {
                out.control(encode(&ServerMessage::Pong { t, server_time: now_ms() }));
            }
            continue;
        }
        let high = matches!(
            msg,
            ClientMessage::Pitch { .. }
                | ClientMessage::Live { .. }
                | ClientMessage::Position { .. }
        );
        if high {
            if !stream.take() {
                continue;
            }
        } else if !commands.take() {
            out.control(encode(&ServerMessage::Error {
                error: AppError::new(ErrorCode::RateLimited, "slow down").0,
            }));
            continue;
        }
        if let Err(e) = app.handle_command(&j.room, &j.member, msg).await {
            out.control(encode(&ServerMessage::Error { error: e.0 }));
        }
    }
    app.with_room(&j.room, |r, ctx, _| r.leave(&j.member, j.epoch, ctx.now));
    out.close();
    let _ = writer.await;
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
    fn take(&mut self) -> bool {
        let now = Instant::now();
        self.left =
            (self.left + now.duration_since(self.at).as_secs_f64() * self.rate).min(self.burst);
        self.at = now;
        if self.left < 1.0 {
            return false;
        }
        self.left -= 1.0;
        true
    }
}
