//! llama-server as a child process: this machine only, a key per start, never longer than needed.

use crate::{
    GpuPermit, MlError, Result,
    hardware::{in_background, quiet},
    process::{Leash, die_with_us},
};
use async_trait::async_trait;
use kara_core::held;
use serde_json::Value;
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::{Child, Command},
    time::Instant,
};

/// Reading 1.3 GB from a slow disk takes a while.
const START: Duration = Duration::from_secs(40);
const CONTEXT: u32 = 4096;

/// Starts servers. Replaced in tests.
#[async_trait]
pub trait Runtime: Send + Sync {
    async fn start(&self, exe: &Path, model: &Path, gpu: bool) -> Result<Box<dyn Server>>;
}

/// Dropping it ends the process.
#[async_trait]
pub trait Server: Send + Sync {
    async fn chat(&self, body: &Value) -> Result<Value>;
    fn alive(&mut self) -> bool;
    async fn stop(self: Box<Self>);
}

pub(super) struct Live {
    pub server: Box<dyn Server>,
    /** Held as long as the model is in VRAM. */
    pub gpu: Option<GpuPermit>,
    pub used: Instant,
}

pub struct LlamaRuntime;
#[async_trait]
impl Runtime for LlamaRuntime {
    async fn start(&self, exe: &Path, model: &Path, gpu: bool) -> Result<Box<dyn Server>> {
        let mut last = None;
        // Another program may take the free port first.
        for _ in 0..3 {
            match Llama::start(exe, model, gpu).await {
                Ok(s) => return Ok(Box::new(s)),
                Err(e @ MlError::Held(_)) => return Err(e),
                Err(e) => last = Some(e),
            }
        }
        Err(last.unwrap_or_else(|| MlError::Internal("not started".into())))
    }
}

struct Llama {
    child: Child,
    _leash: Leash,
    port: u16,
    key: String,
    http: reqwest::Client,
    tail: Arc<Mutex<VecDeque<String>>>,
}

/// Playback on the same machine goes first: at most half of the physical cores, at low priority.
fn threads() -> usize {
    half(
        sysinfo::System::physical_core_count(),
        std::thread::available_parallelism().map_or(1, usize::from),
    )
}
/// Unknown physical cores: most processors run two threads on each.
fn half(physical: Option<usize>, logical: usize) -> usize {
    (physical.unwrap_or(logical / 2).min(logical) / 2).clamp(1, 8)
}

fn args(model: &Path, port: u16, gpu: bool) -> Vec<String> {
    let mut a: Vec<String> = [
        "--host",
        "127.0.0.1",
        "--cors-origins",
        "localhost",
        "--no-ui",
        "--no-slots",
        "--offline",
        "--no-mmproj",
        "--jinja",
        "--parallel",
        "1",
        "--prio",
        "-1",
        "--poll",
        "0",
        "--cache-ram",
        "0",
    ]
    .map(String::from)
    .to_vec();
    let threads = threads();
    a.extend([
        "--port".into(),
        port.to_string(),
        "--ctx-size".into(),
        CONTEXT.to_string(),
        "--threads".into(),
        threads.to_string(),
    ]);
    // `none` also keeps the working memory off the GPU; zero layers alone would not.
    a.extend(if gpu { ["--gpu-layers", "all"] } else { ["--device", "none"] }.map(String::from));
    a.extend(["--model".into(), model.display().to_string()]);
    a
}

impl Llama {
    async fn start(exe: &Path, model: &Path, gpu: bool) -> Result<Self> {
        let port = { std::net::TcpListener::bind(("127.0.0.1", 0))?.local_addr()?.port() };
        let mut raw = [0u8; 32];
        getrandom::fill(&mut raw)
            .map_err(|e| MlError::Internal(format!("no random numbers: {e}")))?;
        let key = crate::hex(&raw);
        let mut cmd = Command::new(exe);
        in_background(quiet(&mut cmd));
        die_with_us(&mut cmd);
        crate::crt::share(&mut cmd);
        // Settings that the user made for a llama.cpp of their own are not meant for this one.
        for (k, _) in std::env::vars_os() {
            if k.to_string_lossy().starts_with("LLAMA_") {
                cmd.env_remove(k);
            }
        }
        // Other users of the machine can see arguments, but not the environment.
        cmd.args(args(model, port, gpu))
            .env("LLAMA_API_KEY", &key)
            .current_dir(exe.parent().map(PathBuf::from).unwrap_or_default())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        #[cfg(target_os = "linux")]
        if let Some(d) = exe.parent() {
            cmd.env("LD_LIBRARY_PATH", d);
        }
        // The caller sets the limit.
        let child = held::retry(
            &Default::default(),
            held::SCAN,
            |_| {},
            || std::future::ready(cmd.spawn()),
        )
        .await;
        let mut child = child.map_err(|e| match e {
            held::Stuck::Io(e) => MlError::Worker(format!("cannot start llama-server: {e}")),
            e => e.into(),
        })?;
        let leash = Leash::attach(&child)
            .inspect_err(|e| tracing::warn!(error = %e, "llama-server would outlive a crash"))?;
        let tail = Arc::new(Mutex::new(VecDeque::new()));
        if let Some(e) = child.stderr.take() {
            let t = tail.clone();
            tokio::spawn(async move {
                let mut r = BufReader::new(e);
                let mut buf = vec![];
                while matches!(r.read_until(b'\n', &mut buf).await, Ok(n) if n > 0) {
                    let mut t = t.lock().unwrap_or_else(|e| e.into_inner());
                    if t.len() == 15 {
                        t.pop_front();
                    }
                    t.push_back(String::from_utf8_lossy(&buf).trim_end().to_string());
                    buf.clear();
                }
            });
        }
        // No proxy: the address is this machine.
        let http = reqwest::Client::builder()
            .no_proxy()
            .connect_timeout(Duration::from_secs(2))
            .build()?;
        let mut me = Self { child, _leash: leash, port, key, http, tail };
        let until = Instant::now() + START;
        loop {
            if !me.alive() {
                return Err(MlError::Worker(format!(
                    "llama-server ended at once: {}",
                    me.last_words()
                )));
            }
            // 503 until the model is loaded.
            let r = me
                .http
                .get(format!("http://127.0.0.1:{port}/health"))
                .timeout(Duration::from_secs(2))
                .send()
                .await;
            if r.is_ok_and(|r| r.status().is_success()) && me.alive() {
                return Ok(me);
            }
            if Instant::now() > until {
                return Err(MlError::Timeout(format!(
                    "llama-server did not start: {}",
                    me.last_words()
                )));
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }
    fn last_words(&self) -> String {
        Vec::from(self.tail.lock().unwrap_or_else(|e| e.into_inner()).clone()).join("\n")
    }
}

#[async_trait]
impl Server for Llama {
    async fn chat(&self, body: &Value) -> Result<Value> {
        let r = self
            .http
            .post(format!("http://127.0.0.1:{}/v1/chat/completions", self.port))
            .bearer_auth(&self.key)
            .json(body)
            .send()
            .await?;
        let status = r.status();
        if !status.is_success() {
            return Err(MlError::ModelFailed(format!("llama-server answered {status}")));
        }
        Ok(r.json().await?)
    }
    fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }
    async fn stop(mut self: Box<Self>) {
        let _ = self.child.kill().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn leaves_cores_for_playback() {
        assert_eq!(
            [
                half(Some(8), 16),
                half(Some(4), 4),
                half(Some(1), 2),
                half(None, 12),
                half(Some(64), 128),
                half(Some(8), 2)
            ],
            [4, 2, 1, 3, 8, 1]
        );
    }
    #[test]
    fn listens_only_here() {
        let a = args(Path::new("m.gguf"), 1234, false).join(" ");
        assert!(
            a.contains("--host 127.0.0.1")
                && a.contains("--cors-origins localhost")
                && a.contains("--device none")
                && !a.contains("key"),
            "{a}"
        );
        assert!(args(Path::new("m.gguf"), 1234, true).join(" ").contains("--gpu-layers all"));
    }
}
