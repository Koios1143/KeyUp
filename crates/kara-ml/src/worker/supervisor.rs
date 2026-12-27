//! Keeps one worker process alive while there is work: lazy start, restart with backoff, idle
//! shutdown.

use super::client::{CallError, Connection, Timeouts};
use crate::{MlError, Result, TaskCtx};
use async_trait::async_trait;
use serde_json::Value;
use std::{
    sync::{Arc, Mutex as StdMutex},
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncWrite},
    sync::Mutex,
    time::Instant,
};

pub type Stdin = Box<dyn AsyncWrite + Send + Unpin>;
pub type Stdout = Box<dyn AsyncRead + Send + Unpin>;

/// A started process. Dropping it must kill the process.
#[async_trait]
pub trait Process: Send {
    /// Waits up to `grace` for a voluntary exit, then kills.
    async fn stop(&mut self, grace: Duration);
    /// Last lines of stderr, for error messages in the log.
    fn stderr_tail(&self) -> String {
        String::new()
    }
}
pub struct Launched {
    pub stdin: Stdin,
    pub stdout: Stdout,
    pub process: Box<dyn Process>,
}

#[async_trait]
pub trait Launcher: Send + Sync {
    async fn launch(&self) -> Result<Launched>;
}

#[derive(Debug, Clone)]
pub struct SupervisorConfig {
    pub timeouts: Timeouts,
    /// The process exits after this long without work, which frees all its RAM and VRAM.
    pub idle: Duration,
    /// First retry delay; doubles per consecutive failure up to `backoff_max`.
    pub backoff: Duration,
    pub backoff_max: Duration,
    /// Start attempts per call before giving up.
    pub start_attempts: u32,
    /// How often a request is sent again after the process died under it.
    pub crash_retries: u32,
}
impl Default for SupervisorConfig {
    fn default() -> Self {
        Self {
            timeouts: Timeouts::default(),
            idle: Duration::from_secs(180),
            backoff: Duration::from_secs(1),
            backoff_max: Duration::from_secs(60),
            start_attempts: 3,
            crash_retries: 1,
        }
    }
}

struct Live {
    conn: Arc<Connection>,
    process: Box<dyn Process>,
}
#[derive(Default)]
struct State {
    live: Option<Live>,
    failures: u32,
    retry_at: Option<Instant>,
}

pub struct Supervisor {
    launcher: Arc<dyn Launcher>,
    cfg: SupervisorConfig,
    state: Mutex<State>,
    last_used: StdMutex<Instant>,
    users: std::sync::atomic::AtomicUsize,
}

const EXIT_GRACE: Duration = Duration::from_secs(5);

impl Supervisor {
    pub fn new(launcher: Arc<dyn Launcher>, cfg: SupervisorConfig) -> Arc<Self> {
        let s = Arc::new(Self {
            launcher,
            cfg,
            state: Default::default(),
            last_used: StdMutex::new(Instant::now()),
            users: Default::default(),
        });
        let weak = Arc::downgrade(&s);
        let tick = (s.cfg.idle / 4).clamp(Duration::from_millis(10), Duration::from_secs(15));
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(tick).await;
                let Some(s) = weak.upgrade() else { return };
                s.reap_idle().await;
            }
        });
        s
    }

    fn touch(&self) {
        *self.last_used.lock().unwrap_or_else(|e| e.into_inner()) = Instant::now()
    }

    async fn reap_idle(&self) {
        let mut st = self.state.lock().await;
        let idle = self.last_used.lock().unwrap_or_else(|e| e.into_inner()).elapsed();
        // `users` rises before the state lock is taken in `call`, so no request can slip in
        // between.
        if idle < self.cfg.idle || self.users.load(std::sync::atomic::Ordering::SeqCst) > 0 {
            return;
        }
        if let Some(mut l) = st.live.take() {
            tracing::info!(idle_s = idle.as_secs(), "stopping idle ML worker");
            l.conn.close();
            l.process.stop(EXIT_GRACE).await;
        }
    }

    /// `false` while the process is starting.
    pub fn is_running(&self) -> bool {
        self.state.try_lock().is_ok_and(|s| s.live.as_ref().is_some_and(|l| !l.conn.is_closed()))
    }

    /// Whether a request is waiting or running.
    pub fn is_busy(&self) -> bool {
        self.users.load(std::sync::atomic::Ordering::SeqCst) > 0
    }

    /// Stops the process now. In-flight calls end with an error.
    pub async fn shutdown(&self) {
        if let Some(mut l) = self.state.lock().await.live.take() {
            l.conn.close();
            l.process.stop(EXIT_GRACE).await
        }
    }

    fn failed(&self, st: &mut State) {
        let delay =
            self.cfg.backoff.saturating_mul(1 << st.failures.min(16)).min(self.cfg.backoff_max);
        st.failures += 1;
        st.retry_at = Some(Instant::now() + delay);
    }

    async fn connection(&self, ctx: &TaskCtx) -> Result<Arc<Connection>> {
        let mut attempts = 0;
        loop {
            let mut st = self.state.lock().await;
            if let Some(l) = st.live.as_mut() {
                if !l.conn.is_closed() {
                    return Ok(l.conn.clone());
                }
                l.process.stop(Duration::ZERO).await;
                tracing::warn!(stderr = %l.process.stderr_tail(), "ML worker died");
                st.live = None;
                self.failed(&mut st);
            }
            if let Some(at) = st.retry_at
                && at > Instant::now()
            {
                drop(st);
                tokio::select! { _ = ctx.cancel.cancelled() => return Err(MlError::Cancelled), _ = tokio::time::sleep_until(at) => {} }
                continue;
            }
            attempts += 1;
            let start = async {
                let Launched { stdin, stdout, mut process } = self.launcher.launch().await?;
                match Connection::open(stdin, stdout, self.cfg.timeouts.clone()).await {
                    Ok(conn) => Ok(Live { conn, process }),
                    Err(e) => {
                        process.stop(Duration::ZERO).await;
                        let tail = process.stderr_tail();
                        Err(match e {
                            // It ended by itself instead of starting: Python or a package is
                            // damaged.
                            MlError::Environment(m) => MlError::Environment(format!("{m}\n{tail}")),
                            e if tail.is_empty() => e,
                            e => MlError::Worker(format!("{e}\n{tail}")),
                        })
                    }
                }
            };
            let r = tokio::select! { _ = ctx.cancel.cancelled() => return Err(MlError::Cancelled), r = start => r };
            match r {
                Ok(l) => {
                    let c = l.conn.clone();
                    st.live = Some(l);
                    return Ok(c);
                }
                Err(e) => {
                    tracing::warn!(error = %e, attempts, "ML worker failed to start");
                    self.failed(&mut st);
                    // `Held` already waited for minutes.
                    if attempts >= self.cfg.start_attempts || matches!(e, MlError::Held(_)) {
                        return Err(e);
                    }
                }
            }
        }
    }

    pub async fn call(&self, method: &str, params: Value, ctx: &TaskCtx) -> Result<Value> {
        struct Using<'a>(&'a Supervisor);
        impl Drop for Using<'_> {
            fn drop(&mut self) {
                self.0.touch();
                self.0.users.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
            }
        }
        self.users.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let _using = Using(self);

        let mut crashes = 0;
        loop {
            let conn = self.connection(ctx).await?;
            match conn.call(method, params.clone(), ctx).await {
                Ok(v) => {
                    self.state.lock().await.failures = 0;
                    return Ok(v);
                }
                // The process answered, so it is healthy even though the task failed.
                Err(CallError::Task(e)) => {
                    self.state.lock().await.failures = 0;
                    return Err(e);
                }
                Err(CallError::Hung(e)) => {
                    // Our own process: it ignored the request, so nothing short of ending it helps.
                    let mut st = self.state.lock().await;
                    if st.live.as_ref().is_some_and(|l| Arc::ptr_eq(&l.conn, &conn))
                        && let Some(mut l) = st.live.take()
                    {
                        l.conn.close();
                        l.process.stop(Duration::ZERO).await
                    }
                    return Err(e);
                }
                Err(CallError::Died) => {
                    crashes += 1;
                    ctx.check()?;
                    if crashes > self.cfg.crash_retries {
                        return Err(MlError::Worker(format!(
                            "{method}: the worker died {crashes} times"
                        )));
                    }
                    tracing::warn!(method, "ML worker died during a request, retrying");
                }
            }
        }
    }
}
