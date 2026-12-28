//! The send queue of each connection. A slow client only affects itself:
//! - only the latest room state and playback position are kept
//! - pitch and live scores are dropped when full
//! - a full queue of other messages means the peer can no longer keep up, so it is disconnected to
//!   reconnect and fetch the full state
use axum::extract::ws::Utf8Bytes;
use kara_core::{ErrorCode, ServerMessage};
use std::sync::Mutex;
use tokio::sync::{Notify, mpsc};
use tokio_util::sync::CancellationToken;

const CONTROL: usize = 256;
const LOSSY: usize = 48;

#[derive(Default)]
struct Latest {
    room: Option<Utf8Bytes>,
    transport: Option<Utf8Bytes>,
}
pub struct Outbox {
    latest: Mutex<Latest>,
    wake: Notify,
    control: mpsc::Sender<Utf8Bytes>,
    lossy: mpsc::Sender<Utf8Bytes>,
    pub closed: CancellationToken,
    /** The reason told to the peer when closing the connection */
    reason: Mutex<Option<ErrorCode>>,
}
pub struct Drain {
    out: std::sync::Arc<Outbox>,
    control: mpsc::Receiver<Utf8Bytes>,
    lossy: mpsc::Receiver<Utf8Bytes>,
}

pub fn encode(m: &ServerMessage) -> Utf8Bytes {
    match serde_json::to_string(m) {
        Ok(s) => s.into(),
        Err(e) => {
            tracing::error!("encode server message: {e}");
            Utf8Bytes::from_static(
                r#"{"type":"error","error":{"code":"internal","message":"encode","retryable":false}}"#,
            )
        }
    }
}
pub fn channel(parent: &CancellationToken) -> (std::sync::Arc<Outbox>, Drain) {
    let (control, crx) = mpsc::channel(CONTROL);
    let (lossy, lrx) = mpsc::channel(LOSSY);
    let out = std::sync::Arc::new(Outbox {
        latest: Mutex::default(),
        wake: Notify::new(),
        control,
        lossy,
        closed: parent.child_token(),
        reason: Mutex::default(),
    });
    (out.clone(), Drain { out, control: crx, lossy: lrx })
}
impl Outbox {
    pub fn room(&self, m: Utf8Bytes) {
        // The full state already includes transport, so an older transport must not be queued after
        // it.
        let mut l = self.latest.lock().unwrap_or_else(|e| e.into_inner());
        l.room = Some(m);
        l.transport = None;
        drop(l);
        self.wake.notify_one();
    }
    pub fn transport(&self, m: Utf8Bytes) {
        self.latest.lock().unwrap_or_else(|e| e.into_inner()).transport = Some(m);
        self.wake.notify_one();
    }
    pub fn control(&self, m: Utf8Bytes) {
        if self.control.try_send(m).is_err() {
            self.closed.cancel();
        }
    }
    pub fn lossy(&self, m: Utf8Bytes) {
        let _ = self.lossy.try_send(m);
    }
    pub fn close(&self) {
        self.closed.cancel();
    }
    /// State the reason, then close.
    pub fn dismiss(&self, e: kara_core::ApiError) {
        *self.reason.lock().unwrap_or_else(|x| x.into_inner()) = Some(e.code);
        self.control(encode(&ServerMessage::Error { error: e }));
        self.close();
    }
    /// The WebSocket close code and reason.
    pub fn farewell(&self) -> (u16, String) {
        match *self.reason.lock().unwrap_or_else(|x| x.into_inner()) {
            Some(c) => (close_code(c), crate::db::enum_str(&c)),
            None => (1001, String::new()),
        }
    }
}
/// The client uses this to decide whether to reconnect automatically: 4401 means sign in again,
/// 4403 and 4410 mean do not reconnect.
pub fn close_code(c: ErrorCode) -> u16 {
    match c {
        ErrorCode::Unauthorized => 4401,
        ErrorCode::RemovedFromRoom => 4403,
        ErrorCode::RoomClosed => 4410,
        _ => 4400,
    }
}
impl Drain {
    pub fn farewell(&self) -> (u16, String) {
        self.out.farewell()
    }
    /// The next message to send; returns None when the connection should close.
    pub async fn next(&mut self) -> Option<Utf8Bytes> {
        loop {
            if let Ok(m) = self.control.try_recv() {
                return Some(m);
            }
            {
                let mut l = self.out.latest.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(m) = l.room.take() {
                    return Some(m);
                }
                if let Some(m) = l.transport.take() {
                    return Some(m);
                }
            }
            tokio::select! {
                biased;
                // Explanations queued before closing must be sent out.
                _ = self.out.closed.cancelled() => return self.control.try_recv().ok(),
                m = self.control.recv() => return m,
                _ = self.out.wake.notified() => {}
                m = self.lossy.recv() => return m,
            }
        }
    }
}
