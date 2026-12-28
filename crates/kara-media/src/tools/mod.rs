//! Locates, installs, updates and checks the external programs.
//!
//! Each version lives in its own folder and `manifest.json` points at the current one, so an update
//! is one atomic file replace, works while the old version is running, and can be rolled back.

mod archive;
pub mod release;
pub mod version;

use crate::error::{MediaError, Result};
use crate::fsx::{TempDir, ensure_space, safe_name, write_atomic};
use crate::process::{RunOptions, command, run};
use crate::{net, tools::release::Origins};
use kara_core::{ErrorCode, NeededItem, held};
use release::{Platform, Release, Resolver};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant, SystemTime};
use tokio_util::sync::CancellationToken;

/// In the folder of a version once everything is unpacked; holds the checksum of the download.
const COMPLETE: &str = ".complete";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tool {
    YtDlp,
    /// ffmpeg together with ffprobe.
    Ffmpeg,
    /// Node 22+ or Deno, needed by yt-dlp for YouTube. Installs Deno.
    JsRuntime,
    Uv,
    /// Makes the public link for online rooms. Installed only when the owner asks for a link.
    Cloudflared,
}

impl Tool {
    /// What an import from the web uses.
    pub const ONLINE: [Self; 3] = [Self::YtDlp, Self::JsRuntime, Self::Ffmpeg];
    pub const ALL: [Self; 5] =
        [Self::YtDlp, Self::Ffmpeg, Self::JsRuntime, Self::Uv, Self::Cloudflared];
    pub fn id(self) -> &'static str {
        match self {
            Self::YtDlp => "yt-dlp",
            Self::Ffmpeg => "ffmpeg",
            Self::JsRuntime => "js-runtime",
            Self::Uv => "uv",
            Self::Cloudflared => "cloudflared",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::YtDlp => "yt-dlp",
            Self::Ffmpeg => "FFmpeg",
            Self::JsRuntime => "Deno",
            Self::Uv => "uv",
            Self::Cloudflared => "cloudflared",
        }
    }
    /// Size of the download in December 2026.
    pub fn download_bytes(self) -> f64 {
        let (win, mac) = (cfg!(windows), cfg!(target_os = "macos"));
        1e6 * match self {
            Self::YtDlp => {
                if win {
                    24.0
                } else if mac {
                    56.0
                } else {
                    42.0
                }
            }
            Self::Ffmpeg => {
                if win {
                    83.0
                } else {
                    50.0
                }
            }
            Self::JsRuntime => 44.0,
            Self::Uv => 16.0,
            Self::Cloudflared => release::cloudflared_megabytes(),
        }
    }
    /// File names searched on PATH, best first.
    fn names(self) -> &'static [&'static str] {
        match self {
            Self::YtDlp => &["yt-dlp"],
            Self::Ffmpeg => &["ffmpeg"],
            Self::JsRuntime => &["deno", "node"],
            Self::Uv => &["uv"],
            Self::Cloudflared => &["cloudflared"],
        }
    }
    /// Where installers put it although an app started from the desktop does not have that folder
    /// on PATH.
    fn places(self) -> &'static [&'static str] {
        match self {
            Self::Cloudflared if cfg!(windows) => &[
                "C:/Program Files (x86)/cloudflared/cloudflared.exe",
                "C:/Program Files/cloudflared/cloudflared.exe",
            ],
            Self::Cloudflared => &[
                "/opt/homebrew/bin/cloudflared",
                "/usr/local/bin/cloudflared",
                "/usr/bin/cloudflared",
            ],
            _ => &[],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolOrigin {
    /// In `<data>/tools`, updated by us.
    Managed,
    /// Found on PATH, never modified.
    System,
    /// Path given by the user.
    Custom,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ToolPath {
    pub tool: Tool,
    pub path: PathBuf,
    pub version: String,
    pub origin: ToolOrigin,
    /// Works, but is older than recommended.
    pub outdated: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolState {
    Ready,
    Outdated,
    Missing,
    Broken,
}

#[derive(Debug, Clone, Serialize)]
pub struct ToolStatus {
    pub tool: Tool,
    pub state: ToolState,
    pub version: Option<String>,
    pub path: Option<PathBuf>,
    pub origin: Option<ToolOrigin>,
    pub pinned: Option<String>,
    /// Version that [`Tools::rollback`] would return to.
    pub previous: Option<String>,
    pub detail: Option<String>,
}

impl ToolStatus {
    /// Nothing has to be downloaded first. Same rule as [`Tools::missing`]: an old copy of the
    /// system does not count, because ours has to be downloaded instead.
    pub fn usable(&self) -> bool {
        match self.state {
            ToolState::Ready => true,
            ToolState::Outdated => self.origin != Some(ToolOrigin::System),
            _ => false,
        }
    }
}

#[cfg(test)]
mod usable_tests {
    use super::*;
    #[test]
    fn an_old_system_copy_has_to_be_downloaded() {
        let s = |state, origin| {
            ToolStatus {
                tool: Tool::YtDlp,
                state,
                version: None,
                path: None,
                origin,
                pinned: None,
                previous: None,
                detail: None,
            }
            .usable()
        };
        assert!(s(ToolState::Ready, Some(ToolOrigin::System)));
        assert!(!s(ToolState::Outdated, Some(ToolOrigin::System)));
        assert!(s(ToolState::Outdated, Some(ToolOrigin::Managed)));
        assert!(!s(ToolState::Missing, None));
        assert!(!s(ToolState::Broken, Some(ToolOrigin::Managed)));
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolPhase {
    Resolving,
    Downloading,
    Installing,
    /// Another program, usually a virus scanner, holds the new files.
    Checking,
    Done,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct ToolProgress {
    pub tool: Tool,
    pub phase: ToolPhase,
    pub done: u64,
    pub total: Option<u64>,
}

pub type ToolProgressFn<'a> = dyn Fn(ToolProgress) + Send + Sync + 'a;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Manifest {
    tools: HashMap<String, Entry>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Entry {
    current: Option<Installed>,
    previous: Option<Installed>,
    pinned: Option<String>,
    /// Version the user rolled back from; automatic updates skip it.
    rejected: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Installed {
    version: String,
    /// Relative to the tools folder, '/' separated.
    path: String,
    sha256: String,
}

#[derive(Debug, Clone)]
struct Probe {
    version: String,
    outdated: bool,
}

#[derive(Debug, Clone)]
pub struct ToolsOptions {
    pub prefer_system: bool,
    pub proxy: Option<String>,
    pub origins: Origins,
    /// Absolute paths chosen by the user; they win over everything else.
    pub custom: HashMap<Tool, PathBuf>,
}

impl Default for ToolsOptions {
    fn default() -> Self {
        Self {
            prefer_system: true,
            proxy: None,
            origins: Origins::default(),
            custom: HashMap::new(),
        }
    }
}

type ProbeCache = HashMap<PathBuf, (Option<SystemTime>, Result<Probe>)>;

struct Inner {
    dir: PathBuf,
    opts: ToolsOptions,
    http: reqwest::Client,
    manifest: RwLock<Manifest>,
    save: tokio::sync::Mutex<()>,
    install: HashMap<Tool, tokio::sync::Mutex<()>>,
    probes: Mutex<ProbeCache>,
    /// Last automatic update attempt, so a dead network is not asked again for every song.
    tried: Mutex<HashMap<Tool, Instant>>,
}

#[derive(Clone)]
pub struct Tools(Arc<Inner>);

/// Bilibili refuses every download of older releases (403 or 567), although its pages still read.
const MIN_YTDLP: (i64, i64, i64) = (2026, 12, 12);
const MAX_YTDLP_AGE_DAYS: i64 = 60;
const AUTO_UPDATE_EVERY: Duration = Duration::from_secs(6 * 3600);

impl Tools {
    /// `dir` is `<data>/tools`; it is created on demand.
    pub fn new(dir: impl Into<PathBuf>, opts: ToolsOptions) -> Result<Self> {
        let dir = std::path::absolute(dir.into())?;
        std::fs::create_dir_all(&dir)?;
        let manifest = match std::fs::read(dir.join("manifest.json")) {
            Ok(b) => serde_json::from_slice(&b).unwrap_or_else(|e| {
                tracing::warn!("tools manifest unreadable, starting over: {e}");
                Manifest::default()
            }),
            Err(_) => Manifest::default(),
        };
        // Left over from an install that was interrupted by a crash.
        let _ = std::fs::remove_dir_all(dir.join(".tmp"));
        Ok(Self(Arc::new(Inner {
            http: net::client(opts.proxy.as_deref())?,
            dir,
            opts,
            manifest: RwLock::new(manifest),
            save: tokio::sync::Mutex::new(()),
            install: Tool::ALL.into_iter().map(|t| (t, tokio::sync::Mutex::new(()))).collect(),
            probes: Mutex::default(),
            tried: Mutex::default(),
        })))
    }

    pub fn dir(&self) -> &Path {
        &self.0.dir
    }

    fn entry(&self, tool: Tool) -> Entry {
        self.0
            .manifest
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .tools
            .get(tool.id())
            .cloned()
            .unwrap_or_default()
    }

    async fn update_entry(&self, tool: Tool, change: impl FnOnce(&mut Entry)) -> Result<()> {
        let _guard = self.0.save.lock().await;
        let mut next = self.0.manifest.read().unwrap_or_else(|e| e.into_inner()).clone();
        change(next.tools.entry(tool.id().to_owned()).or_default());
        write_atomic(&self.0.dir.join("manifest.json"), &serde_json::to_vec_pretty(&next)?).await?;
        *self.0.manifest.write().unwrap_or_else(|e| e.into_inner()) = next;
        Ok(())
    }

    /// Runs the program once and judges its version. Cached until the file changes.
    async fn probe(
        &self,
        tool: Tool,
        path: &Path,
        ours: bool,
        waiting: &(dyn Fn(bool) + Send + Sync),
    ) -> Result<Probe> {
        let stamp = std::fs::metadata(path).and_then(|m| m.modified()).ok();
        if let Some((s, p)) = self.0.probes.lock().unwrap_or_else(|e| e.into_inner()).get(path)
            && *s == stamp
            && stamp.is_some()
        {
            return p.clone();
        }
        let r = probe_program(tool, path, ours, waiting).await;
        if r.as_ref().is_err_and(|e| e.code == ErrorCode::FileHeld) {
            return r;
        }
        self.0
            .probes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(path.to_owned(), (stamp, r.clone()));
        r
    }

    async fn found(&self, tool: Tool, path: PathBuf, origin: ToolOrigin) -> Result<ToolPath> {
        let p = self.probe(tool, &path, origin == ToolOrigin::Managed, &|_| {}).await?;
        Ok(ToolPath { tool, path, version: p.version, origin, outdated: p.outdated })
    }

    async fn system(&self, tool: Tool) -> Option<ToolPath> {
        let mut fallback = None;
        for name in tool.names() {
            for path in which::which_all(name)
                .into_iter()
                .flatten()
                .take(6)
                .chain(tool.places().iter().map(PathBuf::from).filter(|p| p.is_file()))
            {
                // Never pick up our own copy or a program from the current directory.
                if !path.is_absolute() || path.starts_with(&self.0.dir) {
                    continue;
                }
                match self.found(tool, path.clone(), ToolOrigin::System).await {
                    Ok(t) if !t.outdated => return Some(t),
                    Ok(t) => fallback = fallback.or(Some(t)),
                    Err(e) => tracing::debug!("skipping {}: {e}", path.display()),
                }
            }
        }
        fallback
    }

    /// Our own copy. It was test-run when installed, so it is not started again here:
    /// on a busy machine that alone can take seconds.
    fn managed(&self, tool: Tool) -> Option<Result<ToolPath>> {
        let cur = self.entry(tool).current?;
        let path = self.0.dir.join(&cur.path);
        if !path.is_file() {
            return Some(Err(MediaError::internal(format!(
                "{} is missing from the tools folder",
                tool.id()
            ))));
        }
        Some(Ok(ToolPath {
            tool,
            path,
            outdated: tool == Tool::YtDlp && !ytdlp_is_fresh(&cur.version),
            version: cur.version,
            origin: ToolOrigin::Managed,
        }))
    }

    /// Starts the tool that would be used and reports whether it runs.
    pub async fn check(&self, tool: Tool) -> Result<ToolPath> {
        let t = self.locate(tool).await?;
        self.0.probes.lock().unwrap_or_else(|e| e.into_inner()).remove(&t.path);
        self.found(tool, t.path, t.origin).await
    }

    /// Best usable copy on this machine. Does not touch the network.
    pub async fn locate(&self, tool: Tool) -> Result<ToolPath> {
        if let Some(p) = self.0.opts.custom.get(&tool) {
            return self.found(tool, p.clone(), ToolOrigin::Custom).await;
        }
        let managed = self.managed(tool);
        // Our own copy exists only because the system one was missing, old or unwanted.
        if let Some(Ok(m)) = &managed
            && (!m.outdated || self.entry(tool).pinned.is_some())
        {
            return Ok(m.clone());
        }
        let system = self.system(tool).await;
        let usable = |t: &ToolPath| self.0.opts.prefer_system && !t.outdated;
        match (managed, system) {
            (_, Some(s)) if usable(&s) => Ok(s),
            (Some(Ok(m)), _) => Ok(m),
            (_, Some(s)) => Ok(s),
            (Some(Err(e)), None) => Err(e),
            (None, None) => {
                Err(MediaError::new(ErrorCode::NotFound, format!("{} is not installed", tool.id())))
            }
        }
    }

    /// Like [`locate`](Self::locate), but installs or updates when missing, broken or outdated.
    /// An outdated copy is still returned when the update is not possible right now.
    pub async fn ensure(
        &self,
        tool: Tool,
        progress: &ToolProgressFn<'_>,
        cancel: &CancellationToken,
    ) -> Result<ToolPath> {
        let have = self.locate(tool).await;
        if let Ok(t) = &have
            && (!t.outdated || t.origin == ToolOrigin::Custom || self.entry(tool).pinned.is_some())
            && (self.0.opts.prefer_system || t.origin != ToolOrigin::System)
        {
            return have;
        }
        if self.0.opts.custom.contains_key(&tool) {
            return have;
        }
        if !matches!(&have, Ok(t) if t.origin == ToolOrigin::Managed) {
            self.0.tried.lock().unwrap_or_else(|e| e.into_inner()).insert(tool, Instant::now());
        }
        if matches!(&have, Ok(t) if t.origin == ToolOrigin::Managed) && !self.may_auto_update(tool)
        {
            return have;
        }
        match self.install(tool, None, progress, cancel).await {
            Ok(t) => Ok(t),
            Err(e) if e.code == ErrorCode::Cancelled => Err(e),
            Err(e) => match have {
                Ok(t) => {
                    tracing::warn!(
                        "{} {} is outdated and could not be updated: {e}",
                        tool.id(),
                        t.version
                    );
                    Ok(t)
                }
                Err(_) => Err(e.context(&format!("installing {}", tool.id()))),
            },
        }
    }

    /// There is a copy to work with. One from the system that is too old does not count: ours would
    /// be a first download.
    async fn has(&self, tool: Tool) -> Result<bool> {
        match self.locate(tool).await {
            Ok(t) => {
                Ok(t.origin != ToolOrigin::System || (self.0.opts.prefer_system && !t.outdated))
            }
            Err(e) if e.code == ErrorCode::NotFound => Ok(false),
            Err(e) => Err(e),
        }
    }

    /// Those of `wanted` that have to be downloaded first.
    pub async fn missing(&self, wanted: &[Tool]) -> Vec<NeededItem> {
        let mut out = Vec::new();
        for t in wanted {
            if !self.has(*t).await.unwrap_or(false) {
                out.push(NeededItem {
                    id: t.id().into(),
                    name: t.label().into(),
                    bytes: t.download_bytes(),
                });
            }
        }
        out
    }

    /// An install was attempted in this run.
    pub(crate) fn attempted(&self, tool: Tool) -> bool {
        self.0.tried.lock().unwrap_or_else(|e| e.into_inner()).contains_key(&tool)
    }

    /// The copy on this machine, kept up to date. Never installs one for the first time: that needs
    /// the user's consent, so it fails with `ToolsMissing` and names everything that online sources
    /// need.
    pub async fn ready(&self, tool: Tool, cancel: &CancellationToken) -> Result<ToolPath> {
        // An attempt that failed leaves an old copy of the system as the best there is.
        if self.has(tool).await.is_ok_and(|h| !h)
            && !(self.attempted(tool) && self.locate(tool).await.is_ok())
        {
            let all = if Tool::ONLINE.contains(&tool) { &Tool::ONLINE[..] } else { &[tool] };
            return Err(MediaError {
                items: self.missing(all).await,
                ..MediaError::new(
                    ErrorCode::ToolsMissing,
                    format!("{} is not installed yet", tool.label()),
                )
            });
        }
        self.ensure(tool, &|_| {}, cancel).await
    }

    fn may_auto_update(&self, tool: Tool) -> bool {
        let mut tried = self.0.tried.lock().unwrap_or_else(|e| e.into_inner());
        if tried.get(&tool).is_some_and(|t| t.elapsed() < AUTO_UPDATE_EVERY) {
            return false;
        }
        tried.insert(tool, Instant::now());
        true
    }

    /// Called after a site broke the current yt-dlp. Returns true when a different version is now
    /// in use.
    pub(crate) async fn refresh_after_failure(
        &self,
        tool: Tool,
        used: &ToolPath,
        cancel: &CancellationToken,
    ) -> bool {
        if used.origin != ToolOrigin::Managed
            || self.entry(tool).pinned.is_some()
            || !self.may_auto_update(tool)
        {
            return false;
        }
        match self.install(tool, None, &|_| {}, cancel).await {
            Ok(t) => t.version != used.version,
            Err(e) => {
                tracing::warn!("updating {}: {e}", tool.id());
                false
            }
        }
    }

    /// Newest published version when it is newer than what is in use.
    pub async fn check_update(&self, tool: Tool) -> Result<Option<String>> {
        let latest = self.resolver()?.resolve(tool, None).await?.version;
        let current = self.locate(tool).await.ok().map(|t| t.version);
        let newer = match &current {
            // Node is fine as it is; Deno releases are not comparable with it.
            Some(c) if tool == Tool::JsRuntime && c.starts_with("node") => false,
            Some(c) => version::numbers(&latest) > version::numbers(c),
            None => true,
        };
        Ok((newer && self.entry(tool).rejected.as_ref() != Some(&latest)).then_some(latest))
    }

    /// Installs the newest version and keeps the old one for rollback. Respects a pin.
    pub async fn update(
        &self,
        tool: Tool,
        progress: &ToolProgressFn<'_>,
        cancel: &CancellationToken,
    ) -> Result<ToolPath> {
        self.install(tool, None, progress, cancel).await
    }

    /// Keeps the tool at `version` (installing it if needed), or releases the pin with `None`.
    pub async fn pin(
        &self,
        tool: Tool,
        version: Option<&str>,
        progress: &ToolProgressFn<'_>,
        cancel: &CancellationToken,
    ) -> Result<()> {
        if let Some(v) = version
            && self.entry(tool).current.is_none_or(|c| c.version != v)
        {
            self.install(tool, Some(v), progress, cancel).await?;
        }
        self.update_entry(tool, |e| e.pinned = version.map(str::to_owned)).await
    }

    /// Returns to the previously installed version.
    pub async fn rollback(&self, tool: Tool) -> Result<ToolPath> {
        let _guard = self.0.install[&tool].lock().await;
        let e = self.entry(tool);
        let prev = e.previous.ok_or_else(|| {
            MediaError::new(ErrorCode::NotFound, format!("no earlier {} to return to", tool.id()))
        })?;
        let found = self.found(tool, self.0.dir.join(&prev.path), ToolOrigin::Managed).await?;
        self.update_entry(tool, |e| {
            e.rejected = e.current.as_ref().map(|c| c.version.clone());
            e.previous = e.current.take();
            e.current = Some(prev);
        })
        .await?;
        Ok(found)
    }

    fn resolver(&self) -> Result<Resolver<'_>> {
        Ok(Resolver {
            http: &self.0.http,
            origins: &self.0.opts.origins,
            platform: Platform::current()?,
        })
    }

    /// Downloads, verifies, test-runs and then switches to a version (`None`: pinned or newest).
    pub async fn install(
        &self,
        tool: Tool,
        version: Option<&str>,
        progress: &ToolProgressFn<'_>,
        cancel: &CancellationToken,
    ) -> Result<ToolPath> {
        let _guard = self.0.install[&tool].lock().await;
        let report = |phase, done, total| progress(ToolProgress { tool, phase, done, total });
        report(ToolPhase::Resolving, 0, None);
        let entry = self.entry(tool);
        let wanted = version.or(entry.pinned.as_deref());
        let work = self.fetch_release(tool, wanted, &entry, &report, cancel);
        let (release, installed) = tokio::select! {
            r = work => r?,
            () = cancel.cancelled() => return Err(MediaError::cancelled()),
        };
        let found = self.found(tool, self.0.dir.join(&installed.path), ToolOrigin::Managed).await?;
        self.update_entry(tool, |e| {
            if e.current.as_ref() != Some(&installed) {
                e.previous = e.current.replace(installed);
            }
            if e.rejected.as_ref() == Some(&release.version) {
                e.rejected = None;
            }
        })
        .await?;
        self.remove_unused(tool).await;
        report(ToolPhase::Done, 1, Some(1));
        tracing::info!("{} {} installed", tool.id(), found.version);
        Ok(found)
    }

    async fn fetch_release(
        &self,
        tool: Tool,
        wanted: Option<&str>,
        entry: &Entry,
        report: &(impl Fn(ToolPhase, u64, Option<u64>) + Sync),
        cancel: &CancellationToken,
    ) -> Result<(Release, Installed)> {
        // BtbN replaces files in place once a day, so checksum list and file can disagree for a
        // moment.
        let mut attempt = 0;
        loop {
            let release = self.resolver()?.resolve(tool, wanted).await?;
            let sha = release.files.iter().map(|f| f.sha256.as_str()).collect::<Vec<_>>().join("+");
            for old in [&entry.current, &entry.previous].into_iter().flatten() {
                if old.version == release.version
                    && (old.sha256 == sha || tool == Tool::Ffmpeg)
                    && self
                        .found(tool, self.0.dir.join(&old.path), ToolOrigin::Managed)
                        .await
                        .is_ok()
                {
                    return Ok((release, old.clone()));
                }
            }
            match self.unpack_release(tool, &release, &sha, report, cancel).await {
                Ok(i) => return Ok((release, i)),
                Err(e)
                    if attempt < 2
                        && matches!(e.code, ErrorCode::Offline | ErrorCode::SourceUnavailable) =>
                {
                    tracing::warn!("{}: {e}; trying again", tool.id());
                    attempt += 1;
                    tokio::time::sleep(Duration::from_millis(500 << attempt)).await;
                }
                Err(e) => return Err(e),
            }
        }
    }

    async fn unpack_release(
        &self,
        tool: Tool,
        release: &Release,
        sha: &str,
        report: &(impl Fn(ToolPhase, u64, Option<u64>) + Sync),
        cancel: &CancellationToken,
    ) -> Result<Installed> {
        let parent = self.0.dir.join(tool.id());
        let mut home = parent.join(safe_name(&release.version));
        let waiting =
            |w| report(if w { ToolPhase::Checking } else { ToolPhase::Installing }, 0, None);
        let installed = |program: &Path| {
            let path = program
                .strip_prefix(&self.0.dir)
                .unwrap_or(program)
                .to_string_lossy()
                .replace('\\', "/");
            Installed { version: release.version.clone(), path, sha256: sha.to_owned() }
        };
        // Complete, but a virus scanner did not let go of it in time: no second download.
        if tokio::fs::read_to_string(home.join(COMPLETE)).await.is_ok_and(|s| s == sha)
            && let Some(program) = find_program(tool, &home)
        {
            match self.probe(tool, &program, true, &waiting).await {
                Ok(_) => return Ok(installed(&program)),
                Err(e) if e.code == ErrorCode::FileHeld => return Err(e),
                Err(_) => drop(tokio::fs::remove_dir_all(&home).await),
            }
        }
        ensure_space(&self.0.dir, 400 << 20)?;
        if home.exists() {
            home = parent.join(format!(
                "{}-{}",
                safe_name(&release.version),
                &uuid::Uuid::now_v7().simple().to_string()[20..]
            ));
        }
        let tmp = TempDir::new_in(&self.0.dir.join(".tmp"))?;
        // Unpacked where it stays: a folder with a new program in it cannot be renamed while a
        // scanner reads it.
        let files = TempDir::at(home.clone())?;
        for f in &release.files {
            let file = tmp.path().join("download");
            let got = net::download(&self.0.http, &f.url, &file, cancel, |d, t| {
                report(ToolPhase::Downloading, d, t)
            })
            .await?;
            if got != f.sha256 {
                return Err(MediaError::new(
                    ErrorCode::SourceUnavailable,
                    format!("{}: checksum mismatch", f.name),
                ));
            }
            report(ToolPhase::Installing, 0, None);
            held::retry(cancel, held::SCAN, waiting, || tokio::fs::File::open(&file)).await?;
            let (name, stage) = (f.name.clone(), home.clone());
            tokio::task::spawn_blocking(move || {
                archive::unpack(&file, &name, &stage, |p| match tool {
                    // Programs, their libraries and the licence; no documentation or headers.
                    Tool::Ffmpeg => {
                        let base = p.rsplit('/').next().unwrap_or(p);
                        base.starts_with("LICENSE")
                            || (base.starts_with("ffmpeg") && !base.contains('.'))
                            || (base.starts_with("ffprobe") && !base.contains('.'))
                            || base == "ffmpeg.exe"
                            || base == "ffprobe.exe"
                            || base.ends_with(".dll")
                    }
                    Tool::Uv => p.rsplit('/').next().is_some_and(|b| b == "uv" || b == "uv.exe"),
                    _ => true,
                })
            })
            .await
            .map_err(|e| MediaError::internal(e.to_string()))??;
        }
        let program = find_program(tool, &home).ok_or_else(|| {
            MediaError::internal(format!("{}: program missing from download", tool.id()))
        })?;
        tokio::fs::write(home.join(COMPLETE), sha).await?;
        match self.probe(tool, &program, true, &waiting).await {
            Ok(_) => files.keep(),
            Err(e) if e.code == ErrorCode::FileHeld => {
                files.keep();
                return Err(e);
            }
            Err(e) => {
                return Err(MediaError::new(
                    ErrorCode::Internal,
                    format!("{} {} does not run on this machine: {e}", tool.id(), release.version),
                ));
            }
        }
        Ok(installed(&program))
    }

    /// Deletes versions other than the current and previous one. Files in use stay until next time.
    async fn remove_unused(&self, tool: Tool) {
        let e = self.entry(tool);
        let keep: Vec<_> = [&e.current, &e.previous]
            .into_iter()
            .flatten()
            .filter_map(|i| i.path.split('/').nth(1).map(str::to_owned))
            .collect();
        let Ok(dir) = std::fs::read_dir(self.0.dir.join(tool.id())) else { return };
        for d in dir.flatten() {
            if !keep.iter().any(|k| d.file_name() == k.as_str()) {
                let _ = tokio::fs::remove_dir_all(d.path()).await;
            }
        }
    }

    pub async fn status(&self, tool: Tool) -> ToolStatus {
        let e = self.entry(tool);
        let base = ToolStatus {
            tool,
            state: ToolState::Missing,
            version: None,
            path: None,
            origin: None,
            pinned: e.pinned,
            previous: e.previous.map(|p| p.version),
            detail: None,
        };
        let checked = match self.locate(tool).await {
            Ok(t) if t.origin == ToolOrigin::Managed => self.check(tool).await,
            r => r,
        };
        match checked {
            Ok(t) => ToolStatus {
                state: if t.outdated { ToolState::Outdated } else { ToolState::Ready },
                version: Some(t.version),
                path: Some(t.path),
                origin: Some(t.origin),
                ..base
            },
            Err(err) if err.code == ErrorCode::NotFound && e.current.is_none() => {
                ToolStatus { detail: Some(err.message), ..base }
            }
            Err(err) => ToolStatus { state: ToolState::Broken, detail: Some(err.message), ..base },
        }
    }

    pub async fn status_all(&self) -> Vec<ToolStatus> {
        futures_util::future::join_all(Tool::ALL.map(|t| self.status(t))).await
    }

    /// Paths of (ffmpeg, ffprobe).
    pub async fn ffmpeg(&self) -> Result<Ffmpeg> {
        let t = self.ready(Tool::Ffmpeg, &CancellationToken::new()).await?;
        Ok(Ffmpeg { ffprobe: ffprobe_for(&t.path)?, ffmpeg: t.path })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ffmpeg {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
}

fn exe(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}

fn ffprobe_for(ffmpeg: &Path) -> Result<PathBuf> {
    let near = ffmpeg.with_file_name(exe("ffprobe"));
    if near.is_file() {
        return Ok(near);
    }
    which::which("ffprobe").map_err(|_| MediaError::new(ErrorCode::NotFound, "ffprobe is missing"))
}

fn find_program(tool: Tool, dir: &Path) -> Option<PathBuf> {
    let matches = |name: &str| match tool {
        // "yt-dlp.exe", "yt-dlp_linux_aarch64", "yt-dlp_macos" …
        Tool::YtDlp => name.starts_with("yt-dlp") && !name.ends_with(".md"),
        Tool::Ffmpeg => name == exe("ffmpeg"),
        Tool::JsRuntime => name == exe("deno"),
        Tool::Uv => name == exe("uv"),
        Tool::Cloudflared => name == exe("cloudflared"),
    };
    let mut queue = std::collections::VecDeque::from([dir.to_owned()]);
    while let Some(d) = queue.pop_front() {
        for e in std::fs::read_dir(d).ok()?.flatten() {
            let p = e.path();
            if p.is_dir() {
                queue.push_back(p);
            } else if e.file_name().to_str().is_some_and(&matches) {
                return Some(p);
            }
        }
    }
    None
}

fn ytdlp_is_fresh(v: &str) -> bool {
    let (y, m, d) = MIN_YTDLP;
    version::ytdlp_day(v).is_some_and(|day| {
        day >= version::days(y, m, d) && version::today() - day <= MAX_YTDLP_AGE_DAYS
    })
}

async fn probe_program(
    tool: Tool,
    path: &Path,
    ours: bool,
    waiting: &(dyn Fn(bool) + Send + Sync),
) -> Result<Probe> {
    if !path.is_file() {
        return Err(MediaError::new(
            ErrorCode::NotFound,
            format!("{} does not exist", path.display()),
        ));
    }
    let mut cmd = command(path, false);
    match tool {
        // Without a URL this prints version and components, then exits with an error.
        Tool::YtDlp => cmd.args(["--ignore-config", "--verbose"]).env("PYTHONUTF8", "1"),
        Tool::Ffmpeg => cmd.arg("-version"),
        _ => cmd.arg("--version"),
    };
    let out = run(
        cmd,
        RunOptions {
            timeout: Some(Duration::from_secs(60)),
            impatient: !ours,
            waiting: Some(waiting),
            ..Default::default()
        },
    )
    .await?;
    let text = format!("{}\n{}", String::from_utf8_lossy(&out.stdout), out.stderr);
    let unreadable =
        || MediaError::internal(format!("{}: unexpected version output", path.display()));
    match tool {
        Tool::YtDlp => {
            let v = text
                .lines()
                .find_map(|l| l.split("yt-dlp version ").nth(1))
                .and_then(|r| r.split_whitespace().next())
                .map(|v| v.rsplit('@').next().unwrap_or(v).to_owned())
                .ok_or_else(unreadable)?;
            // YouTube needs the solver scripts; pip installs without the "default" extra lack them.
            let solver = text.contains("yt_dlp_ejs");
            Ok(Probe { outdated: !ytdlp_is_fresh(&v) || !solver, version: v })
        }
        Tool::Ffmpeg => {
            let v = version::ffmpeg_token(&text).ok_or_else(unreadable)?;
            ffprobe_for(path)?;
            Ok(Probe { outdated: !version::ffmpeg_is_recent(&v), version: v })
        }
        Tool::JsRuntime => {
            let n = version::numbers(&text);
            let kind = js_kind(path);
            if n.is_empty() {
                return Err(unreadable());
            }
            let min: &[u32] = if kind == "node" { &[22] } else { &[2, 3] };
            let v = n.iter().map(u32::to_string).collect::<Vec<_>>().join(".");
            Ok(Probe {
                version: if kind == "node" { format!("node {v}") } else { v },
                outdated: n.as_slice() < min,
            })
        }
        Tool::Uv => {
            let n = version::numbers(&text);
            if n.is_empty() || !text.contains("uv") {
                return Err(unreadable());
            }
            Ok(Probe {
                version: n.iter().map(u32::to_string).collect::<Vec<_>>().join("."),
                outdated: n.as_slice() < [0, 9].as_slice(),
            })
        }
        Tool::Cloudflared => {
            // "cloudflared version 2025.1.0 (built 2025-01-07-1218 UTC)"
            let n = text
                .lines()
                .find_map(|l| l.split("cloudflared version ").nth(1))
                .map(version::numbers)
                .filter(|n| !n.is_empty())
                .ok_or_else(unreadable)?;
            Ok(Probe {
                version: n.iter().map(u32::to_string).collect::<Vec<_>>().join("."),
                outdated: n.as_slice() < [2025].as_slice(),
            })
        }
    }
}

/// Runtime name as yt-dlp's `--js-runtimes` expects it.
pub fn js_kind(path: &Path) -> &'static str {
    match path.file_stem().and_then(|s| s.to_str()) {
        Some(s) if s.eq_ignore_ascii_case("node") => "node",
        _ => "deno",
    }
}
