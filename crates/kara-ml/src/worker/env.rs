//! Installs the Python environment with uv and starts the worker in it.

use super::supervisor::{Launched, Launcher, Process};
use crate::{MlError, Result, TaskCtx, TaskEvent, ToolProvider, embedded, hardware::quiet};
use async_trait::async_trait;
use kara_core::{NeededItem, held};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, VecDeque},
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::Command,
};
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Accelerator {
    Cuda,
    /// The GPU of a Mac with Apple silicon.
    Mps,
    Cpu,
}

#[derive(Debug, Clone)]
pub struct WorkerPaths {
    /// Holds `worker/` (extracted sources).
    pub data_dir: PathBuf,
    /// Holds `worker-env/` and the cache of uv. The data folder unless [`Self::runtime_in`] says
    /// otherwise.
    pub runtime_dir: PathBuf,
    pub models_dir: PathBuf,
    /// Development: run the sources from here instead of the embedded copy.
    pub source_override: Option<PathBuf>,
    /// Use this Python as is and never install. For tests and hand-made environments.
    pub python_override: Option<PathBuf>,
}
impl WorkerPaths {
    /// Honours `KARAOKE_WORKER_DIR` and `KARAOKE_WORKER_PYTHON`.
    pub fn new(data_dir: impl Into<PathBuf>, models_dir: impl Into<PathBuf>) -> Self {
        let var = |k| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
        let data_dir = data_dir.into();
        Self {
            runtime_dir: data_dir.clone(),
            data_dir,
            models_dir: models_dir.into(),
            source_override: var("KARAOKE_WORKER_DIR"),
            python_override: var("KARAOKE_WORKER_PYTHON"),
        }
    }
    pub fn runtime_in(mut self, dir: impl Into<PathBuf>) -> Self {
        self.runtime_dir = dir.into();
        self
    }
    pub fn source_dir(&self) -> PathBuf {
        self.source_override.clone().unwrap_or_else(|| self.data_dir.join("worker"))
    }
    pub fn env_dir(&self) -> PathBuf {
        self.runtime_dir.join("worker-env")
    }
    fn venv_python(&self) -> PathBuf {
        if cfg!(windows) {
            self.env_dir().join("Scripts/python.exe")
        } else {
            self.env_dir().join("bin/python")
        }
    }
    fn python(&self) -> PathBuf {
        self.python_override.clone().unwrap_or_else(|| self.venv_python())
    }
    /// uv links to the Pythons it installs, which exFAT cannot do; then they go to the user's own
    /// folder.
    fn python_dir(&self) -> PathBuf {
        let near = self.data_dir.join("tools/python");
        if crate::hardware::supports_links(&self.data_dir) {
            return near;
        }
        let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
        let own = if cfg!(windows) {
            var("LOCALAPPDATA")
        } else if cfg!(target_os = "macos") {
            var("HOME").map(|h| h.join("Library/Application Support"))
        } else {
            var("XDG_DATA_HOME").or_else(|| var("HOME").map(|h| h.join(".local/share")))
        };
        own.map_or(near, |d| d.join("karaoke/python"))
    }
    fn stamp(&self) -> PathBuf {
        self.env_dir().join(".kara-installed")
    }
    /// Exists if the environment has to be installed anew.
    fn broken(&self) -> PathBuf {
        self.env_dir().join(".kara-broken")
    }
}

pub struct WorkerEnv {
    pub paths: WorkerPaths,
    tools: Arc<dyn ToolProvider>,
    accel: Mutex<Accelerator>,
    /** It was marked as damaged by us, not by the user. */
    gave_up: AtomicBool,
    /** See [`Self::is_held`]. */
    held: AtomicBool,
}

/// One installation at a time for each folder: the server and the engines have a [`WorkerEnv`] each
/// for the same one.
fn install_lock(dir: PathBuf) -> Arc<tokio::sync::Mutex<()>> {
    static ALL: Mutex<BTreeMap<PathBuf, Arc<tokio::sync::Mutex<()>>>> = Mutex::new(BTreeMap::new());
    ALL.lock().unwrap_or_else(|e| e.into_inner()).entry(dir).or_default().clone()
}

impl WorkerEnv {
    pub fn new(paths: WorkerPaths, tools: Arc<dyn ToolProvider>, accel: Accelerator) -> Self {
        Self {
            paths,
            tools,
            accel: Mutex::new(accel),
            gave_up: Default::default(),
            held: Default::default(),
        }
    }
    pub fn accelerator(&self) -> Accelerator {
        *self.accel.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn set_accelerator(&self, a: Accelerator) {
        *self.accel.lock().unwrap_or_else(|e| e.into_inner()) = a
    }

    fn has_sources(&self) -> bool {
        self.paths.source_override.is_some()
            || embedded::WORKER_FILES.iter().any(|(p, _)| p.ends_with("__main__.py"))
    }
    /// Whether [`Self::ensure`] can succeed, without doing anything.
    pub fn availability(&self) -> Result<()> {
        if self.paths.python_override.is_some() || self.is_installed() {
            return Ok(());
        }
        if !self.has_sources() {
            return Err(MlError::Worker("this build does not include the worker sources".into()));
        }
        Ok(())
    }

    /// Changes with the lock file or the accelerator, so upgrades reinstall and code-only changes
    /// do not. Models can run without installing anything.
    pub fn is_ready(&self) -> bool {
        self.paths.python_override.is_some() || self.is_installed()
    }
    /// What the user is shown before [`Self::ensure`] downloads it.
    pub fn item(&self) -> NeededItem {
        let cuda = self.accelerator() == Accelerator::Cuda;
        NeededItem {
            id: PYTHON_ENV.into(),
            name: if cuda { "Python、uv、PyTorch（CUDA）" } else { "Python、uv、PyTorch" }.into(),
            bytes: download_bytes(self.accelerator()),
        }
    }
    fn fingerprint(&self) -> String {
        self.fingerprint_for(self.accelerator())
    }
    fn fingerprint_for(&self, accel: Accelerator) -> String {
        // The same packages: on a Mac there is only one build of PyTorch.
        let accel = if accel == Accelerator::Mps { Accelerator::Cpu } else { accel };
        let mut h = Sha256::new();
        // The CPU build has a list of its own.
        let own = (accel == Accelerator::Cpu).then_some(CPU_TORCH);
        for name in ["pyproject.toml", "uv.lock"].into_iter().chain(own) {
            let bytes = match &self.paths.source_override {
                Some(d) => std::fs::read(d.join(name)).unwrap_or_default(),
                None => embedded::worker_file(name).unwrap_or_default().to_vec(),
            };
            h.update(bytes);
            h.update([0]);
        }
        h.update(format!("{accel:?}"));
        crate::hex(&h.finalize())
    }
    /// A CUDA environment also runs on the CPU, so it is never replaced by the CPU build.
    pub fn is_installed(&self) -> bool {
        if !self.paths.venv_python().is_file() || self.is_broken() {
            return false;
        }
        let Ok(have) = std::fs::read_to_string(self.paths.stamp()) else { return false };
        let want = self.fingerprint();
        have == want
            || (self.accelerator() == Accelerator::Cpu
                && have == self.fingerprint_for(Accelerator::Cuda))
    }

    /// Installed once, but it no longer works.
    pub fn is_broken(&self) -> bool {
        self.paths.python_override.is_none() && self.paths.broken().is_file()
    }
    pub fn is_installing(&self) -> bool {
        install_lock(self.paths.env_dir()).try_lock().is_err()
    }
    /// The worker does not start or lacks packages. Only once per run: if a new installation does
    /// not help, another one will not either, and it is a big download.
    pub(super) fn mark_broken(&self, why: &str) {
        if self.paths.python_override.is_some()
            || !self.is_installed()
            || self.gave_up.swap(true, Relaxed)
        {
            return;
        }
        tracing::error!(why, "the Python environment is damaged and has to be installed again");
        if let Err(e) = std::fs::write(self.paths.broken(), why) {
            tracing::warn!(error = %e, "cannot note the damaged environment");
        }
    }
    /// Makes [`Self::ensure`] start from nothing. Songs, models and settings are elsewhere.
    pub fn request_repair(&self) -> Result<()> {
        if self.paths.python_override.is_some() {
            return Err(MlError::Unsupported(
                "this Python environment is not managed by the program".into(),
            ));
        }
        std::fs::create_dir_all(self.paths.env_dir())?;
        std::fs::write(self.paths.broken(), "repair requested")?;
        self.gave_up.store(false, Relaxed);
        Ok(())
    }
    /// uv only looks at its own records and would keep damaged files. Moving the folder first means
    /// that there is never half an environment that looks whole.
    async fn clear_broken(&self, cancel: &CancellationToken) -> Result<()> {
        let (dir, old) = (self.paths.env_dir(), self.paths.runtime_dir.join("worker-env-old"));
        let gone = async || match tokio::fs::remove_dir_all(&old).await {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
        let waiting = |w| self.held.store(w, Relaxed);
        held::retry(cancel, held::SCAN, waiting, &gone).await?;
        if !self.is_broken() {
            return Ok(());
        }
        held::retry(cancel, held::SCAN, waiting, || tokio::fs::rename(&dir, &old)).await?;
        if let Err(e) = gone().await {
            tracing::warn!(error = %e, "the old Python environment could not be deleted yet")
        }
        Ok(())
    }

    fn extract_sources(&self) -> Result<PathBuf> {
        let dir = self.paths.source_dir();
        if self.paths.source_override.is_some() {
            return Ok(dir);
        }
        for (rel, bytes) in embedded::WORKER_FILES {
            let path = dir.join(rel);
            if std::fs::read(&path).is_ok_and(|old| old == *bytes) {
                continue;
            }
            if let Some(p) = path.parent() {
                std::fs::create_dir_all(p)?
            }
            std::fs::write(&path, bytes)?;
        }
        Ok(dir)
    }

    pub async fn ensure(&self, ctx: &TaskCtx) -> Result<()> {
        if self.paths.python_override.is_some() {
            self.extract_sources()?;
            return Ok(());
        }
        let _one = install_lock(self.paths.env_dir()).lock_owned().await;
        let src = self.extract_sources()?;
        if self.is_installed() {
            return Ok(());
        }
        self.availability()?;
        self.clear_broken(&ctx.cancel).await?;
        let uv = self.tools.uv(ctx).await?;
        const NEED: u64 = 9 << 30;
        if let Some(free) = crate::hardware::disk_free_bytes(&self.paths.runtime_dir)
            && free < NEED
        {
            return Err(MlError::DiskFull(format!(
                "the Python environment needs {} GB, {} GB free",
                NEED >> 30,
                free >> 30
            )));
        }
        std::fs::create_dir_all(self.paths.env_dir())?;
        let accel = self.accelerator();
        let step = |value| ctx.emit(TaskEvent::Preparing { step: "install_worker".into(), value });
        step(0.0);
        // The lock file pins CUDA wheels, which macOS never uses. On a CPU-only machine torch comes
        // from the CPU index instead.
        let cpu_torch = accel == Accelerator::Cpu && !cfg!(target_os = "macos");
        let mut args: Vec<String> =
            ["sync", "--frozen", "--no-dev", "--no-install-project"].map(String::from).to_vec();
        if cpu_torch {
            args.extend(["--no-install-package".into(), "torch".into(), "--inexact".into()])
        }
        self.uv_patient(&uv, &src, &args, ctx, |n| step((n as f32 / 120.0).min(0.85))).await?;
        if cpu_torch {
            self.uv_patient(&uv, &src, &cpu_torch_args(&self.paths.venv_python()), ctx, |_| {
                step(0.9)
            })
            .await?;
        }
        if !self.paths.venv_python().is_file() {
            return Err(MlError::Worker("uv finished without creating Python".into()));
        }
        std::fs::write(self.paths.stamp(), self.fingerprint())?;
        step(1.0);
        Ok(())
    }

    /// Whether a virus scanner is holding up the installation right now.
    pub fn is_held(&self) -> bool {
        self.held.load(std::sync::atomic::Ordering::Relaxed)
    }
    /// A virus scanner may hold uv itself or any of the files it unpacks. What uv has downloaded
    /// stays in its cache, so running it again is cheap.
    async fn uv_patient(
        &self,
        uv: &Path,
        src: &Path,
        args: &[String],
        ctx: &TaskCtx,
        on_line: impl Fn(usize),
    ) -> Result<()> {
        let waiting = |w| self.held.store(w, std::sync::atomic::Ordering::Relaxed);
        let run = || async {
            match self.uv_run(uv, src, args, ctx, &on_line).await {
                Err(MlError::Held(m)) => {
                    tracing::warn!("{m}");
                    Err(std::io::ErrorKind::ExecutableFileBusy.into())
                }
                r => Ok(r),
            }
        };
        held::retry(&ctx.cancel, held::SCAN, waiting, run).await?
    }

    async fn uv_run(
        &self,
        uv: &Path,
        src: &Path,
        args: &[String],
        ctx: &TaskCtx,
        on_line: impl Fn(usize),
    ) -> Result<()> {
        let mut cmd = Command::new(uv);
        // Copying works on every file system; hard links fail when cache and environment are on
        // different volumes or on exFAT.
        quiet(&mut cmd)
            .args(args)
            .current_dir(src)
            .env("UV_PROJECT_ENVIRONMENT", self.paths.env_dir())
            .env("UV_LINK_MODE", "copy")
            .env("NO_COLOR", "1")
            .env_remove("VIRTUAL_ENV")
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        if std::env::var_os("UV_CACHE_DIR").is_none() {
            cmd.env("UV_CACHE_DIR", self.paths.runtime_dir.join("cache/uv"));
        }
        if std::env::var_os("UV_PYTHON_INSTALL_DIR").is_none() {
            cmd.env("UV_PYTHON_INSTALL_DIR", self.paths.python_dir());
        }
        let mut child = cmd.spawn().map_err(|e| {
            if held::is_held(&e) {
                MlError::Held(format!("uv: {e}"))
            } else {
                MlError::Worker(format!("cannot start uv: {e}"))
            }
        })?;
        let mut lines = BufReader::new(
            child.stderr.take().ok_or_else(|| MlError::Internal("no stderr".into()))?,
        )
        .lines();
        let mut tail = VecDeque::new();
        let mut n = 0;
        loop {
            let l = tokio::select! { _ = ctx.cancel.cancelled() => { let _ = child.kill().await; return Err(MlError::Cancelled) } l = lines.next_line() => l };
            let Ok(Some(l)) = l else { break };
            tracing::debug!(target: "kara_ml::uv", "{l}");
            n += 1;
            on_line(n);
            if tail.len() == 15 {
                tail.pop_front();
            }
            tail.push_back(l);
        }
        let status = child.wait().await?;
        if status.success() {
            return Ok(());
        }
        let tail = Vec::from(tail).join("\n");
        let low = tail.to_lowercase();
        Err(
            if cfg!(windows)
                && ["(os error 5)", "(os error 32)", "(os error 33)"]
                    .iter()
                    .any(|e| low.contains(e))
            {
                MlError::Held(tail)
            } else if low.contains("no space left") || low.contains("not enough space") {
                MlError::DiskFull(tail)
            } else if low.contains("dns error")
                || low.contains("failed to fetch")
                || low.contains("connect")
            {
                MlError::Offline(tail)
            } else {
                MlError::Worker(format!("uv failed: {tail}"))
            },
        )
    }
}

const CPU_TORCH: &str = "torch-cpu.txt";
/// Its dependencies come from uv.lock, so everything that is installed has a checksum.
fn cpu_torch_args(python: &Path) -> Vec<String> {
    [
        "pip",
        "install",
        "--no-deps",
        "--require-hashes",
        "--no-config",
        "--index-url",
        "https://download.pytorch.org/whl/cpu",
        "-r",
        CPU_TORCH,
        "--python",
    ]
    .map(String::from)
    .into_iter()
    .chain([python.display().to_string()])
    .collect()
}

pub const PYTHON_ENV: &str = "python-env";
/// Sum of the packages in uv.lock, PyTorch and Python itself, measured in December 2026.
pub fn download_bytes(a: Accelerator) -> f64 {
    let mb = if cfg!(target_os = "macos") {
        300.0
    } else {
        match (cfg!(windows), a == Accelerator::Cuda) {
            (true, true) => 2320.0,
            (true, false) => 450.0,
            (false, true) => 2750.0,
            (false, false) => 500.0,
        }
    };
    mb * 1e6
}

/// Version of a package in uv.lock, without the local part (`2.14.1+cu130` → `2.14.1`).
#[cfg(test)]
fn locked_version(lock: &str, package: &str) -> Option<String> {
    let at = lock
        .find(&format!("name = \"{package}\"\nversion = \""))
        .or_else(|| lock.find(&format!("name = \"{package}\"\r\nversion = \"")))?;
    let v = lock[at..].split("version = \"").nth(1)?.split('"').next()?;
    Some(v.split('+').next().unwrap_or(v).to_string())
}

/// What tells the worker which device to use. It finds the best one itself.
fn device_env(a: Accelerator) -> &'static [(&'static str, &'static str)] {
    match a {
        Accelerator::Cuda => &[],
        // What Metal cannot do yet is computed on the processor.
        Accelerator::Mps => &[("PYTORCH_ENABLE_MPS_FALLBACK", "1")],
        Accelerator::Cpu => &[("CUDA_VISIBLE_DEVICES", "-1"), ("KARAOKE_MPS", "0")],
    }
}

pub struct PythonLauncher(pub Arc<WorkerEnv>);

#[async_trait]
impl Launcher for PythonLauncher {
    async fn launch(&self) -> Result<Launched> {
        let p = &self.0.paths;
        let src = p.source_dir();
        let mut cmd = Command::new(p.python());
        quiet(&mut cmd)
            .args(["-X", "utf8", "-u", "-m", "kara_worker"])
            .current_dir(&src)
            .env("PYTHONPATH", &src)
            .env("PYTHONDONTWRITEBYTECODE", "1")
            .env("KARAOKE_MODELS", &p.models_dir)
            .env("KARAOKE_DATA", &p.data_dir)
            .env("HF_HUB_DISABLE_TELEMETRY", "1")
            .env("HF_HUB_DISABLE_SYMLINKS_WARNING", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if std::env::var_os("HF_HOME").is_none() {
            cmd.env("HF_HOME", p.models_dir.join("hf"));
        }
        // Optional: the worker only needs ffmpeg for formats that libsndfile cannot read.
        if let Ok(f) = self.0.tools.ffmpeg(&TaskCtx::detached()).await {
            cmd.env("KARAOKE_FFMPEG", f);
        }
        cmd.envs(device_env(self.0.accelerator()).iter().copied());
        crate::crt::share(&mut cmd);
        // The caller cancels by dropping this.
        let child = held::retry(
            &Default::default(),
            held::SCAN,
            |_| {},
            || std::future::ready(cmd.spawn()),
        )
        .await;
        let mut child = child.map_err(|e| match e {
            held::Stuck::Io(e) => {
                MlError::Environment(format!("cannot start {}: {e}", p.python().display()))
            }
            e => e.into(),
        })?;
        let (Some(stdin), Some(stdout), Some(stderr)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            return Err(MlError::Internal("missing pipes".into()));
        };
        let tail = Arc::new(Mutex::new(VecDeque::new()));
        let t = tail.clone();
        tokio::spawn(async move {
            let mut reader = BufReader::new(stderr);
            let mut buf = Vec::new();
            while matches!(reader.read_until(b'\n', &mut buf).await, Ok(n) if n > 0) {
                let line = String::from_utf8_lossy(&buf).trim_end().to_string();
                buf.clear();
                tracing::debug!(target: "kara_ml::worker", "{line}");
                let mut t = t.lock().unwrap_or_else(|e| e.into_inner());
                if t.len() == 30 {
                    t.pop_front();
                }
                t.push_back(line);
            }
        });
        Ok(Launched {
            stdin: Box::new(stdin),
            stdout: Box::new(stdout),
            process: Box::new(PythonProcess { child, tail }),
        })
    }
}

struct PythonProcess {
    child: tokio::process::Child,
    tail: Arc<Mutex<VecDeque<String>>>,
}
#[async_trait]
impl Process for PythonProcess {
    async fn stop(&mut self, grace: Duration) {
        if tokio::time::timeout(grace, self.child.wait()).await.is_err() {
            let _ = self.child.kill().await;
        }
    }
    fn stderr_tail(&self) -> String {
        Vec::from(self.tail.lock().unwrap_or_else(|e| e.into_inner()).clone()).join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_cpu_build_of_torch_has_checksums() {
        let text = |n: &str| String::from_utf8(embedded::worker_file(n).unwrap().to_vec()).unwrap();
        let list = text(CPU_TORCH);
        let version = locked_version(&text("uv.lock"), "torch").unwrap();
        assert!(list.contains(&format!("\ntorch=={version}+cpu ")), "{version}");
        // Windows and Linux on x64 and ARM, for both versions of Python that are allowed.
        let hashes: Vec<&str> = list
            .lines()
            .filter_map(|l| l.trim().strip_prefix("--hash=sha256:"))
            .map(|h| h.trim_end_matches(" \\"))
            .collect();
        assert!(
            hashes.len() == 8
                && hashes.iter().all(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit())),
            "{hashes:?}"
        );
        assert!(cpu_torch_args(Path::new("p")).contains(&"--require-hashes".to_string()));
    }

    #[test]
    fn reads_locked_version() {
        let lock = "[[package]]\nname = \"numpy\"\nversion = \"2.2.0\"\n\n[[package]]\nname = \"torch\"\nversion = \"2.14.1+cu130\"\n";
        assert_eq!(locked_version(lock, "torch").as_deref(), Some("2.14.1"));
        assert_eq!(locked_version(lock, "nope"), None);
    }
    #[test]
    fn stamp_tracks_lock_and_accelerator() {
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("src");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("uv.lock"), "a").unwrap();
        let mut paths = WorkerPaths::new(d.path(), d.path().join("models"));
        paths.source_override = Some(src.clone());
        paths.python_override = None;
        let env = WorkerEnv::new(paths, Arc::new(crate::StaticTools::default()), Accelerator::Cuda);
        assert!(!env.is_installed());
        std::fs::create_dir_all(env.paths.venv_python().parent().unwrap()).unwrap();
        std::fs::write(env.paths.venv_python(), "").unwrap();
        std::fs::write(env.paths.stamp(), env.fingerprint()).unwrap();
        assert!(env.is_installed());
        env.set_accelerator(Accelerator::Cpu);
        assert!(env.is_installed(), "a CUDA environment also serves the CPU");
        std::fs::write(src.join("uv.lock"), "b").unwrap();
        assert!(!env.is_installed());
        // Macs have installed the packages for the CPU so far, and need nothing else for the GPU.
        std::fs::write(env.paths.stamp(), env.fingerprint()).unwrap();
        env.set_accelerator(Accelerator::Mps);
        assert!(env.is_installed() && env.item().name == "Python、uv、PyTorch");
        assert_eq!(download_bytes(Accelerator::Mps), download_bytes(Accelerator::Cpu));
        std::fs::write(env.paths.stamp(), env.fingerprint()).unwrap();
        env.set_accelerator(Accelerator::Cpu);
        assert!(env.is_installed());
    }
    #[test]
    fn the_worker_is_kept_off_the_gpu() {
        let has = |a, k: &str| device_env(a).iter().any(|e| e.0 == k);
        assert!(
            has(Accelerator::Cpu, "KARAOKE_MPS") && has(Accelerator::Cpu, "CUDA_VISIBLE_DEVICES")
        );
        assert!(!has(Accelerator::Mps, "KARAOKE_MPS") && device_env(Accelerator::Cuda).is_empty());
    }
    #[tokio::test]
    async fn a_damaged_environment_is_installed_from_nothing() {
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("src");
        std::fs::create_dir_all(&src).unwrap();
        let mut paths = WorkerPaths::new(d.path(), d.path().join("models"));
        (paths.source_override, paths.python_override) = (Some(src), None);
        let env = WorkerEnv::new(paths, Arc::new(crate::StaticTools::default()), Accelerator::Cuda);
        let install = || {
            std::fs::create_dir_all(env.paths.venv_python().parent().unwrap()).unwrap();
            std::fs::write(env.paths.venv_python(), "").unwrap();
            std::fs::write(env.paths.stamp(), env.fingerprint()).unwrap()
        };
        install();
        // An installation that works is left alone.
        env.ensure(&TaskCtx::detached()).await.unwrap();
        assert!(env.is_installed());
        env.mark_broken("no torch");
        assert!(env.is_broken() && !env.is_ready() && env.item().id == PYTHON_ENV);
        // There is no uv here, so it stops after the old files are gone.
        assert!(env.ensure(&TaskCtx::detached()).await.is_err());
        assert!(
            !env.paths.venv_python().exists()
                && !env.is_broken()
                && !d.path().join("worker-env-old").exists()
        );
        // If a new one is no better, installing goes on only when the user asks for it.
        install();
        env.mark_broken("no torch");
        assert!(env.is_ready() && !env.is_broken());
        env.request_repair().unwrap();
        assert!(env.is_broken() && !env.is_ready());
    }
}
