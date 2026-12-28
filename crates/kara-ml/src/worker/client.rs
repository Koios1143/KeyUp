//! JSON Lines over stdio: request multiplexing, progress, cancellation, stall detection.

use crate::{MlError, Result, TaskCtx, TaskEvent};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader},
    sync::{mpsc, oneshot},
};
use tokio_util::sync::CancellationToken;

pub const PROTOCOL_VERSION: u32 = 1;

#[derive(Debug, Clone)]
pub struct Timeouts {
    /// From process start to `ready`. Importing torch from a cold disk is slow.
    pub ready: Duration,
    /// A request without any message for this long counts as hung.
    pub stall: Duration,
    /// After `cancel`, how long to wait for the worker to confirm.
    pub cancel: Duration,
}
impl Default for Timeouts {
    fn default() -> Self {
        Self {
            ready: Duration::from_secs(180),
            stall: Duration::from_secs(900),
            cancel: Duration::from_secs(20),
        }
    }
}

#[derive(Deserialize)]
struct Message {
    id: Option<u64>,
    event: Option<String>,
    version: Option<u32>,
    value: Option<f32>,
    done: Option<u32>,
    total: Option<u32>,
    needed_mb: Option<u32>,
    free_mb: Option<u32>,
    result: Option<Value>,
    error: Option<WireError>,
}
#[derive(Deserialize)]
struct WireError {
    #[serde(default)]
    code: String,
    #[serde(default)]
    message: String,
}

struct Pending {
    /** The worker said that it waits for VRAM. */
    waiting: bool,
    ctx: TaskCtx,
    done: oneshot::Sender<Result<Value>>,
    activity: mpsc::UnboundedSender<()>,
}
type PendingMap = Arc<Mutex<HashMap<u64, Pending>>>;

/// One live worker process. Dead for good once `closed` is set.
pub struct Connection {
    next: AtomicU64,
    out: mpsc::UnboundedSender<String>,
    pending: PendingMap,
    closed: CancellationToken,
    timeouts: Timeouts,
}

/// Outcome of a call that did not produce a worker reply.
#[derive(Debug)]
pub enum CallError {
    /// The process died or closed its output while the call was running.
    Died,
    /// The process is alive but hung; the caller should kill it.
    Hung(MlError),
    Task(MlError),
}

impl Connection {
    /// Waits for `ready`. The caller owns the process and must kill it when this fails.
    pub async fn open(
        stdin: impl AsyncWrite + Send + Unpin + 'static,
        stdout: impl AsyncRead + Send + Unpin + 'static,
        timeouts: Timeouts,
    ) -> Result<Arc<Self>> {
        let (out, mut out_rx) = mpsc::unbounded_channel::<String>();
        let pending: PendingMap = Default::default();
        let closed = CancellationToken::new();
        let (ready_tx, ready_rx) = oneshot::channel::<u32>();

        let c = closed.clone();
        tokio::spawn(async move {
            let mut stdin = stdin;
            loop {
                let line = tokio::select! { _ = c.cancelled() => break, l = out_rx.recv() => match l { Some(l) => l, None => break } };
                if stdin.write_all(line.as_bytes()).await.is_err() || stdin.flush().await.is_err() {
                    break;
                }
            }
            // Closing stdin asks the worker to exit.
            c.cancel();
        });

        let (p, c) = (pending.clone(), closed.clone());
        tokio::spawn(async move {
            let mut ready_tx = Some(ready_tx);
            let mut reader = BufReader::new(stdout);
            let mut buf = Vec::new();
            loop {
                buf.clear();
                let n = tokio::select! { _ = c.cancelled() => break, r = reader.read_until(b'\n', &mut buf) => r };
                if !matches!(n, Ok(n) if n > 0) {
                    break;
                }
                let text = String::from_utf8_lossy(&buf);
                let text = text.trim();
                if text.is_empty() {
                    continue;
                }
                match serde_json::from_str::<Message>(text) {
                    Ok(m) => dispatch(m, &p, &mut ready_tx),
                    Err(_) => {
                        tracing::warn!(line = %text.chars().take(200).collect::<String>(), "worker wrote a non-protocol line to stdout")
                    }
                }
            }
            c.cancel();
            // Dropping the senders wakes every waiting call with `Died`.
            p.lock().unwrap_or_else(|e| e.into_inner()).clear();
        });

        let conn = Arc::new(Self { next: AtomicU64::new(1), out, pending, closed, timeouts });
        match tokio::time::timeout(conn.timeouts.ready, ready_rx).await {
            Ok(Ok(PROTOCOL_VERSION)) => Ok(conn),
            Ok(Ok(v)) => {
                conn.close();
                Err(MlError::Worker(format!("protocol version {v}, expected {PROTOCOL_VERSION}")))
            }
            Ok(Err(_)) => {
                conn.close();
                Err(MlError::Environment("the worker ended before it was ready".into()))
            }
            Err(_) => {
                conn.close();
                Err(MlError::Timeout("worker did not become ready".into()))
            }
        }
    }

    pub fn is_closed(&self) -> bool {
        self.closed.is_cancelled()
    }
    pub fn close(&self) {
        self.closed.cancel()
    }

    fn send(&self, v: Value) -> bool {
        self.out.send(format!("{v}\n")).is_ok()
    }

    pub async fn call(
        &self,
        method: &str,
        params: Value,
        ctx: &TaskCtx,
    ) -> Result<Value, CallError> {
        ctx.check().map_err(CallError::Task)?;
        if self.is_closed() {
            return Err(CallError::Died);
        }
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (done, mut done_rx) = oneshot::channel();
        let (activity, mut activity_rx) = mpsc::unbounded_channel();
        self.pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id, Pending { waiting: false, ctx: ctx.clone(), done, activity });
        let _guard = Remove(&self.pending, id);
        // The reader clears the map after setting `closed`; checking again closes that race.
        if !self.send(json!({ "id": id, "method": method, "params": params })) || self.is_closed() {
            return Err(CallError::Died);
        }

        let reply = |r: Result<Result<Value>, oneshot::error::RecvError>| match r {
            Ok(r) => r.map_err(CallError::Task),
            Err(_) => Err(CallError::Died),
        };
        loop {
            tokio::select! {
                biased;
                r = &mut done_rx => return reply(r),
                _ = ctx.cancel.cancelled() => break,
                Some(()) = activity_rx.recv() => {}
                _ = tokio::time::sleep(self.timeouts.stall) => return Err(CallError::Hung(MlError::Timeout(format!("{method}: no response for {} s", self.timeouts.stall.as_secs())))),
            }
        }
        let cancel_id = self.next.fetch_add(1, Ordering::Relaxed);
        self.send(json!({ "id": cancel_id, "method": "cancel", "params": { "target": id } }));
        match tokio::time::timeout(self.timeouts.cancel, done_rx).await {
            Ok(_) => Err(CallError::Task(MlError::Cancelled)),
            Err(_) => Err(CallError::Hung(MlError::Cancelled)),
        }
    }
}
impl Drop for Connection {
    fn drop(&mut self) {
        self.closed.cancel()
    }
}

struct Remove<'a>(&'a PendingMap, u64);
impl Drop for Remove<'_> {
    fn drop(&mut self) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).remove(&self.1);
    }
}

fn dispatch(m: Message, pending: &PendingMap, ready: &mut Option<oneshot::Sender<u32>>) {
    if m.event.as_deref() == Some("ready") {
        if let Some(tx) = ready.take() {
            let _ = tx.send(m.version.unwrap_or(0));
        }
        return;
    }
    let Some(id) = m.id else { return };
    let mut map = pending.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(e) = m.error {
        if let Some(p) = map.remove(&id) {
            let _ = p.done.send(Err(MlError::from_wire(&e.code, e.message)));
        }
    } else if m.event.is_some() {
        let Some(p) = map.get_mut(&id) else { return };
        let _ = p.activity.send(());
        let ctx = p.ctx.clone();
        let waits = m.event.as_deref() == Some("waiting_for_gpu");
        let resumed = std::mem::replace(&mut p.waiting, waits) && !waits;
        drop(map); // The sink is foreign code; never call it with the lock held.
        if waits {
            return ctx.emit(TaskEvent::WaitingForGpu {
                needed_mb: m.needed_mb.unwrap_or(0),
                free_mb: m.free_mb.unwrap_or(0),
                smaller: false,
            });
        }
        if resumed {
            ctx.emit(TaskEvent::GpuAcquired)
        }
        if let Some(value) = m.value {
            ctx.emit(TaskEvent::Progress {
                value: value.clamp(0.0, 1.0),
                done: m.done,
                total: m.total,
            })
        }
    } else if let Some(p) = map.remove(&id) {
        let _ = p.done.send(Ok(m.result.unwrap_or(Value::Null)));
    }
}
