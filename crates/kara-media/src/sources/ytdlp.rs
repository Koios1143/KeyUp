//! yt-dlp as a child process. URLs are always passed after `--`, never through a shell, and the
//! user's own yt-dlp configuration and plugins are ignored.

use super::{
    FetchOptions, FetchPhase, FetchProgress, FetchProgressFn, FetchedMedia, MediaInfo, Shared,
    formats,
};
use crate::cache::NewEntry;
use crate::error::{MediaError, Result, says_disk_full};
use crate::fsx::{TempDir, ensure_space};
use crate::net::{ensure_public, get_bytes, parse_web_url};
use crate::process::{RunOptions, command, run, run_lines};
use crate::title::parse_title;
use crate::tools::{Tool, ToolPath, js_kind};
use kara_core::{ErrorCode, Platform};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;
use tokio::process::Command;
use tokio_util::sync::CancellationToken;

/// How one website is approached.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Site {
    pub platform: Platform,
    /// Sent instead of yt-dlp's default.
    pub user_agent: Option<&'static str>,
    /// Extractor arguments tried in turn when a video cannot be read.
    pub variants: &'static [Option<&'static str>],
    pub needs_js: bool,
    /// The address comes from outside and may lead anywhere, so every connection is checked.
    pub guarded: bool,
}

pub(crate) struct YtDlp<'a> {
    shared: &'a Shared,
    site: Site,
    tool: ToolPath,
    js: Option<ToolPath>,
    proxy: Option<String>,
}

const OTHER_CLIENT_MAY_HELP: &[ErrorCode] =
    &[ErrorCode::SourceToolOutdated, ErrorCode::SourceUnavailable, ErrorCode::UnsupportedFormat];

fn is(e: &MediaError, codes: &[ErrorCode]) -> bool {
    codes.contains(&e.code)
}

impl<'a> YtDlp<'a> {
    pub async fn new(shared: &'a Shared, site: Site, cancel: &CancellationToken) -> Result<Self> {
        let tool = shared.tools.ready(Tool::YtDlp, cancel).await?;
        let js = if site.needs_js {
            match shared.tools.ready(Tool::JsRuntime, cancel).await {
                Ok(t) => Some(t),
                Err(e) if e.code == ErrorCode::Cancelled => return Err(e),
                Err(e)
                    if e.code == ErrorCode::ToolsMissing
                        && !shared.tools.attempted(Tool::JsRuntime) =>
                {
                    return Err(e);
                }
                Err(e) => {
                    // Some formats still work without it.
                    tracing::warn!("no JavaScript runtime for yt-dlp: {e}");
                    None
                }
            }
        } else {
            None
        };
        let proxy = if site.guarded {
            Some(shared.guard().await?.0.url())
        } else {
            shared.config.proxy.clone()
        };
        Ok(Self { shared, site, tool, js, proxy })
    }

    /// Command with all common options. Runs inside `dir`, which also receives the cookie copy.
    fn command(&self, dir: &Path, variant: Option<&str>) -> Result<Command> {
        let mut c = command(&self.tool.path, false);
        c.current_dir(dir)
            .env("PYTHONUTF8", "1")
            .env("PYTHONIOENCODING", "utf-8")
            .env("PYTHONUNBUFFERED", "1");
        c.args([
            "--ignore-config",
            "--no-plugin-dirs",
            "--no-update",
            "--encoding",
            "utf-8",
            "--color",
            "never",
            "--no-playlist",
            "--socket-timeout",
            "20",
            "--retries",
            "3",
            "--fragment-retries",
            "5",
            "--extractor-retries",
            "2",
            "--no-mtime",
        ]);
        c.arg("--cache-dir").arg(self.shared.cache.root().join("yt-dlp"));
        c.arg("--no-js-runtimes");
        if let Some(js) = &self.js {
            let mut v = std::ffi::OsString::from(format!("{}:", js_kind(&js.path)));
            v.push(&js.path);
            c.arg("--js-runtimes").arg(v);
        }
        if let Some(ua) = self.site.user_agent {
            c.args(["--user-agent", ua]);
        }
        if let Some(v) = variant {
            c.args(["--extractor-args", v]);
        }
        if let Some(p) = &self.proxy {
            c.args(["--proxy", p]);
        }
        if self.site.guarded {
            // Exceptions from the proxy would be ways around it.
            c.env_remove("NO_PROXY").env_remove("no_proxy");
        }
        if let Some(src) = self.shared.config.cookies(self.site.platform) {
            // yt-dlp writes refreshed cookies back, so it gets a copy.
            let copy = dir.join("cookies.txt");
            std::fs::copy(src, &copy).map_err(|e| {
                MediaError::new(ErrorCode::InvalidInput, format!("cookies file: {e}"))
            })?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&copy, std::fs::Permissions::from_mode(0o600))?;
            }
            c.arg("--cookies").arg(copy);
        }
        Ok(c)
    }

    /// `-J` for a URL or a `ytsearch5:` style target.
    pub async fn json(
        &self,
        target: &str,
        extra: &[&str],
        variant: Option<&str>,
        cancel: &CancellationToken,
    ) -> Result<Value> {
        let dir = self.shared.cache.temp()?;
        let mut c = self.command(dir.path(), variant)?;
        c.args(["-J"]).args(extra).arg("--").arg(target);
        let out = run(
            c,
            RunOptions {
                cancel: Some(cancel),
                timeout: Some(Duration::from_secs(120)),
                ..Default::default()
            },
        )
        .await?;
        if !out.success {
            return Err(classify(&out.stderr));
        }
        let mut v: Value =
            serde_json::from_slice(&out.stdout).map_err(|_| classify(&out.stderr))?;
        if v["_type"] == "playlist" && !extra.contains(&"--flat-playlist") {
            v = v["entries"]
                .as_array_mut()
                .and_then(|e| e.iter_mut().find(|e| !e.is_null()))
                .map(Value::take)
                .ok_or_else(|| MediaError::new(ErrorCode::NotFound, "no video at this address"))?;
        }
        if v.is_null() {
            return Err(classify(&out.stderr));
        }
        Ok(v)
    }

    /// Reads a playlist and hands over each entry as soon as it is known. `count` entries at most.
    pub async fn entries(
        &self,
        url: &str,
        count: usize,
        cancel: &CancellationToken,
        mut on: impl FnMut(Value) + Send,
    ) -> Result<()> {
        let dir = self.shared.cache.temp()?;
        let mut c = self.command(dir.path(), None)?;
        c.args([
            "--flat-playlist",
            "--lazy-playlist",
            "-j",
            "-I",
            &format!("1:{count}"),
            "--",
            url,
        ]);
        let mut any = false;
        let out = run_lines(
            c,
            RunOptions {
                cancel: Some(cancel),
                timeout: Some(Duration::from_secs(300)),
                idle_timeout: Some(Duration::from_secs(90)),
                ..Default::default()
            },
            |line| {
                if let Ok(v) = serde_json::from_str::<Value>(line)
                    && v.is_object()
                {
                    any = true;
                    on(v);
                }
            },
        )
        .await?;
        if out.success || any { Ok(()) } else { Err(classify(&out.stderr)) }
    }

    /// Downloads one format of a probed video to `<dir>/<stem>.<ext>`.
    async fn download(
        &self,
        dir: &Path,
        format: &str,
        stem: &str,
        variant: Option<&str>,
        cancel: &CancellationToken,
        on: impl Fn(u64, Option<u64>, Option<f64>) + Send + Sync,
    ) -> Result<PathBuf> {
        // Each process gets its own folder for cookies and partial files.
        let sub = dir.join(format!("{stem}.dl"));
        let _ = std::fs::remove_dir_all(&sub);
        std::fs::create_dir_all(&sub)?;
        let mut c = self.command(&sub, variant)?;
        c.args(["--quiet", "--progress", "--newline", "--progress-delta", "0.2", "--fixup", "never", "--concurrent-fragments", "4", "--progress-template", "download:KARA|%(progress.downloaded_bytes)s|%(progress.total_bytes)s|%(progress.total_bytes_estimate)s|%(progress.speed)s"]);
        // Relative output: yt-dlp would expand `$` and `%` in an absolute path.
        c.args(["-f", format, "-o", "media.%(ext)s", "--load-info-json"])
            .arg(dir.join("info.json"));
        let run = run_lines(
            c,
            RunOptions {
                cancel: Some(cancel),
                idle_timeout: Some(Duration::from_secs(150)),
                ..Default::default()
            },
            |line| {
                if let Some((done, total, speed)) = parse_progress(line) {
                    on(done, total, speed);
                }
            },
        )
        .await;
        let result = run
            .and_then(|out| if out.success { Ok(()) } else { Err(classify(&out.stderr)) })
            .and_then(|()| {
                let file = std::fs::read_dir(&sub)?.flatten().find(|f| {
                    f.file_name().to_string_lossy().starts_with("media.")
                        && !f.file_name().to_string_lossy().ends_with(".part")
                });
                let file = file.ok_or_else(|| {
                    MediaError::new(ErrorCode::SourceUnavailable, "nothing was downloaded")
                })?;
                if file.metadata()?.len() == 0 {
                    return Err(MediaError::new(
                        ErrorCode::SourceUnavailable,
                        "downloaded file is empty",
                    ));
                }
                let ext = Path::new(&file.file_name())
                    .extension()
                    .and_then(|e| e.to_str())
                    .filter(|e| e.len() <= 5 && e.bytes().all(|b| b.is_ascii_alphanumeric()))
                    .unwrap_or("bin")
                    .to_owned();
                let to = dir.join(format!("{stem}.{ext}"));
                std::fs::rename(file.path(), &to)?;
                Ok(to)
            });
        let _ = std::fs::remove_dir_all(&sub);
        result
    }
}

fn parse_progress(line: &str) -> Option<(u64, Option<u64>, Option<f64>)> {
    let mut p = line
        .trim()
        .strip_prefix("KARA|")?
        .split('|')
        .map(|n| n.trim().parse::<f64>().ok().filter(|n| n.is_finite() && *n >= 0.0));
    let done = p.next()?? as u64;
    let total = p.next()?;
    let estimate = p.next()?;
    Some((done, total.or(estimate).map(|t| t as u64), p.next()?))
}

/// Maps yt-dlp's error text to a stable code. More specific causes are checked first.
pub(crate) fn classify(stderr: &str) -> MediaError {
    let errors: Vec<&str> = stderr.lines().filter(|l| l.contains("ERROR")).collect();
    let text = if errors.is_empty() { stderr.trim().to_owned() } else { errors.join(" ") };
    let t = text.to_lowercase().replace('’', "'");
    let has = |list: &[&str]| list.iter().any(|n| t.contains(n));
    if t.contains(&crate::guard::REFUSED.to_lowercase()) {
        return MediaError::invalid("address is not on the public internet");
    }
    let code = if says_disk_full(&t) {
        ErrorCode::DiskFull
    } else if has(&[
        "http error 429",
        "http error 412",
        "too many requests",
        "rate-limit",
        "rate limit",
        "request was rejected",
        "风控",
        "-352",
    ]) {
        ErrorCode::RateLimited
    } else if has(&[
        "available in your country",
        "geo restrict",
        "geo-restrict",
        "georestrict",
        "from your location",
        "in your region",
        "blocked it in your",
        "地区",
        "地區",
    ]) {
        ErrorCode::SourceGeoBlocked
    } else if has(&[
        "sign in",
        "log in",
        "login",
        "logged in",
        "logged-in",
        "private video",
        "is private",
        "members-only",
        "members only",
        "join this channel",
        "for the authentication",
        "registered users",
        "subscriber",
        "premium",
        "大会员",
        "充电",
        "登录",
        "payment",
        "purchase",
        "rent ",
    ]) {
        ErrorCode::SourceNeedsLogin
    } else if has(&["drm"]) {
        ErrorCode::UnsupportedFormat
    } else if has(&[
        "video unavailable",
        "video is unavailable",
        "has been removed",
        "been terminated",
        "no longer available",
        "does not exist",
        "http error 404",
        "http error 410",
        "not found",
        "is not available",
        "啥都木有",
        "视频不见了",
        "稿件不可见",
    ]) && !has(&["requested format"])
    {
        ErrorCode::NotFound
    } else if has(&[
        "unsupported url",
        "is not a valid url",
        "requested format is not available",
        "premieres in",
        "live event will begin",
    ]) {
        ErrorCode::UnsupportedFormat
    } else if has(&[
        "getaddrinfo",
        "name resolution",
        "timed out",
        "connection refused",
        "connection reset",
        "connection aborted",
        "network is unreachable",
        "no route to host",
        "unable to connect to proxy",
        "certificate verify",
        "ssl:",
        "remotedisconnected",
        "incompleteread",
        "nodename nor servname",
        "failed to resolve",
    ]) {
        ErrorCode::Offline
    } else if t.contains("unable to download video data")
        && has(&["http error 403", "http error 567"])
    {
        // The page was read, only the file was refused: the video is there, but this yt-dlp asks in
        // an old way.
        ErrorCode::SourceToolOutdated
    } else if has(&["http error 5", "http error 403", "forbidden"]) {
        ErrorCode::SourceUnavailable
    } else if has(&[
        "nsig",
        "signature",
        "challenge",
        "no video formats",
        "unable to extract",
        "please report this issue",
        "latest version",
        "failed to parse json",
        "keyerror",
        "no such option",
    ]) {
        ErrorCode::SourceToolOutdated
    } else {
        ErrorCode::SourceUnavailable
    };
    let short: String = text.trim().trim_start_matches("ERROR:").trim().chars().take(400).collect();
    MediaError::new(
        code,
        if short.is_empty() { "yt-dlp failed without a message".to_owned() } else { short },
    )
}

/// Reads yt-dlp's video JSON.
pub(crate) fn media_info(v: &Value, platform: Platform) -> MediaInfo {
    let text = |k: &str| v[k].as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned);
    let title = text("title").or_else(|| text("fulltitle")).unwrap_or_default();
    let uploader = text("uploader").or_else(|| text("channel")).unwrap_or_default();
    let (videos, audios) = formats::describe(&v["formats"]);
    let artists = v["artists"]
        .as_array()
        .map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "))
        .filter(|s| !s.is_empty());
    MediaInfo {
        external_id: text("id").unwrap_or_default(),
        url: text("webpage_url").or_else(|| text("original_url")).unwrap_or_default(),
        duration_ms: v["duration"]
            .as_f64()
            .filter(|d| *d > 0.0)
            .map(|d| (d * 1000.0).min(f64::from(u32::MAX)) as u32),
        thumbnail: text("thumbnail").map(https),
        views: v["view_count"].as_f64(),
        track: text("track"),
        artist: artists.or_else(|| text("artist")),
        album: text("album"),
        year: v["release_year"].as_u64().and_then(|y| u16::try_from(y).ok()),
        guess: parse_title(&title, Some(&uploader)),
        license: text("license"),
        description: text("description").map(|d| d.chars().take(2000).collect()),
        videos,
        audios,
        title,
        uploader,
        ..MediaInfo::empty(platform)
    }
}

pub(crate) fn https(url: String) -> String {
    if let Some(rest) = url.strip_prefix("http://") {
        format!("https://{rest}")
    } else if url.starts_with("//") {
        format!("https:{url}")
    } else {
        url
    }
}

fn check_wanted(v: &Value, info: &MediaInfo, opts: &FetchOptions) -> Result<()> {
    if v["is_live"].as_bool() == Some(true)
        || matches!(v["live_status"].as_str(), Some("is_live" | "is_upcoming"))
    {
        return Err(MediaError::unsupported("live streams cannot be imported"));
    }
    if let (Some(d), Some(max)) = (info.duration_ms, opts.max_duration_ms)
        && d > max
    {
        return Err(MediaError::invalid(format!(
            "item is {} min long, the limit is {} min",
            d / 60_000,
            max / 60_000
        )));
    }
    Ok(())
}

impl Shared {
    fn host<'u>(&self, url: &'u str) -> &'u str {
        url.split("://").nth(1).unwrap_or(url).split(['/', '?', ':']).next().unwrap_or("unknown")
    }

    /// Reads a page, trying the site's variants and one tool update before giving up.
    pub async fn probe_json(
        &self,
        site: Site,
        url: &str,
        cancel: &CancellationToken,
    ) -> Result<(Value, Option<&'static str>)> {
        let host = self.host(url);
        let mut updated = false;
        loop {
            let y = YtDlp::new(self, site, cancel).await?;
            let mut last = None;
            for variant in site.variants {
                match self.gate.run(host, |_| y.json(url, &[], *variant, cancel)).await {
                    Ok(v)
                        if formats::choose(&v["formats"], false, 0).is_some()
                            || v["is_live"] == true
                            || v["live_status"] == "is_upcoming" =>
                    {
                        return Ok((v, *variant));
                    }
                    Ok(_) => {
                        last = Some(MediaError::new(
                            ErrorCode::SourceToolOutdated,
                            "no playable formats were found",
                        ))
                    }
                    Err(e) if is(&e, OTHER_CLIENT_MAY_HELP) => last = Some(e),
                    Err(e) => return Err(e),
                }
            }
            let e = last.unwrap_or_else(|| MediaError::internal("no variants"));
            if updated || !self.tools.refresh_after_failure(Tool::YtDlp, &y.tool, cancel).await {
                return Err(e);
            }
            updated = true;
        }
    }

    /// Returns cached media or downloads audio and video. `id` skips the page when already cached.
    pub async fn fetch_online(
        &self,
        site: Site,
        url: &str,
        id: Option<String>,
        opts: &FetchOptions,
        progress: &FetchProgressFn<'_>,
    ) -> Result<FetchedMedia> {
        let cancel = &opts.cancel;
        let step = |phase, value| {
            progress(FetchProgress {
                phase,
                value,
                done_bytes: 0,
                total_bytes: None,
                bytes_per_s: None,
            })
        };
        let mut guard = None;
        if let Some(id) = &id {
            guard = Some(self.cache.lock(site.platform, id).await);
            if let Some(m) = self.cache.get(site.platform, id, opts.video, opts.max_height) {
                step(FetchPhase::Finishing, 1.0);
                return Ok(m);
            }
        }
        step(FetchPhase::Preparing, 0.0);
        let (json, first) = self.probe_json(site, url, cancel).await?;
        let mut info = media_info(&json, site.platform);
        if let Some(id) = id {
            info.external_id = id;
        }
        if info.external_id.is_empty() {
            return Err(MediaError::new(ErrorCode::SourceUnavailable, "the site gave no id"));
        }
        check_wanted(&json, &info, opts)?;
        if guard.is_none() {
            guard = Some(self.cache.lock(site.platform, &info.external_id).await);
            if let Some(m) =
                self.cache.get(site.platform, &info.external_id, opts.video, opts.max_height)
            {
                step(FetchPhase::Finishing, 1.0);
                return Ok(m);
            }
        }
        let tmp = self.cache.temp()?;
        step(FetchPhase::Preparing, 0.03);

        let mut y = YtDlp::new(self, site, cancel).await?;
        let (mut json, mut first) = (json, first);
        let mut updated = false;
        let (mut audio, mut video): (Option<PathBuf>, Option<PathBuf>) = (None, None);
        let mut video_error = None;
        let mut last;
        loop {
            let start = site.variants.iter().position(|v| *v == first).unwrap_or(0);
            last = MediaError::new(ErrorCode::SourceUnavailable, "download failed");
            for (n, variant) in site.variants.iter().enumerate().skip(start) {
                if n > start {
                    match self
                        .gate
                        .run(self.host(url), |_| y.json(url, &[], *variant, cancel))
                        .await
                    {
                        Ok(v) => json = v,
                        Err(e)
                            if is(
                                &e,
                                &[
                                    ErrorCode::Cancelled,
                                    ErrorCode::DiskFull,
                                    ErrorCode::RateLimited,
                                ],
                            ) =>
                        {
                            return Err(e);
                        }
                        Err(_) => continue,
                    }
                }
                let Some(choice) = formats::choose(&json["formats"], opts.video, opts.max_height)
                else {
                    last = MediaError::unsupported("no format with sound");
                    continue;
                };
                ensure_space(
                    tmp.path(),
                    choice.audio_bytes.unwrap_or(0) + choice.video_bytes.unwrap_or(0),
                )?;
                tokio::fs::write(tmp.path().join("info.json"), serde_json::to_vec(&json)?).await?;

                let meter = Meter::new(progress, choice.audio_bytes, choice.video_bytes);
                let get_audio = async {
                    if audio.is_some() {
                        return Ok(None);
                    }
                    y.download(tmp.path(), &choice.audio, "audio", *variant, cancel, |d, t, s| {
                        meter.update(0, d, t, s)
                    })
                    .await
                    .map(Some)
                };
                let get_video = async {
                    match &choice.video {
                        Some(f) if video.is_none() => y
                            .download(tmp.path(), f, "video", *variant, cancel, |d, t, s| {
                                meter.update(1, d, t, s)
                            })
                            .await
                            .map(Some),
                        _ => Ok(None),
                    }
                };
                let (a, v) = tokio::join!(get_audio, get_video);
                for r in [&a, &v] {
                    if let Err(e) = r
                        && is(e, &[ErrorCode::Cancelled, ErrorCode::DiskFull])
                    {
                        return Err(e.clone());
                    }
                }
                match a {
                    Ok(Some(p)) => {
                        if choice.muxed && choice.video.is_none() && opts.video {
                            video = Some(p.clone());
                        }
                        audio = Some(p);
                    }
                    Ok(None) => {}
                    // Another client is for broken formats only, not for getting around a refusal.
                    Err(e) if !is(&e, OTHER_CLIENT_MAY_HELP) => return Err(e),
                    Err(e) => last = e,
                }
                match v {
                    Ok(Some(p)) => {
                        video = Some(p);
                        video_error = None;
                    }
                    Ok(None) => {}
                    Err(e) => video_error = Some(e),
                }
                if audio.is_some()
                    && video_error.as_ref().is_none_or(|e| !is(e, OTHER_CLIENT_MAY_HELP))
                {
                    break;
                }
            }
            // Sites also change how files are served, so a page that reads well does not mean that
            // yt-dlp still works.
            let broken = if audio.is_none() {
                is(&last, OTHER_CLIENT_MAY_HELP)
            } else {
                video_error.as_ref().is_some_and(|e| is(e, OTHER_CLIENT_MAY_HELP))
            };
            if !broken
                || updated
                || !self.tools.refresh_after_failure(Tool::YtDlp, &y.tool, cancel).await
            {
                break;
            }
            updated = true;
            match self.probe_json(site, url, cancel).await {
                Ok(p) => (json, first) = p,
                Err(e) if e.code == ErrorCode::Cancelled => return Err(e),
                Err(_) => break,
            }
            y = YtDlp::new(self, site, cancel).await?;
        }
        let audio = audio.ok_or(last)?;
        step(FetchPhase::Finishing, 0.97);
        let cover = tokio::select! {
            c = self.cover(&info, &tmp) => c,
            () = cancel.cancelled() => return Err(MediaError::cancelled()),
        };
        let mut m = if video_error.is_some() {
            // Stored without video; `get` will not serve it when video is wanted, so the next
            // import tries again.
            tracing::warn!("video of {} is missing: {video_error:?}", info.external_id);
            self.cache
                .store(
                    tmp,
                    NewEntry {
                        info: &info,
                        audio: &audio,
                        video: None,
                        cover: cover.as_deref(),
                        max_height: opts.max_height,
                    },
                )
                .await?
        } else {
            self.cache
                .store(
                    tmp,
                    NewEntry {
                        info: &info,
                        audio: &audio,
                        video: video.as_deref(),
                        cover: cover.as_deref(),
                        max_height: opts.max_height,
                    },
                )
                .await?
        };
        m.video_error = video_error;
        drop(guard);
        step(FetchPhase::Finishing, 1.0);
        Ok(m)
    }

    /// Cover art is optional, so problems are only logged.
    async fn cover(&self, info: &MediaInfo, tmp: &TempDir) -> Option<PathBuf> {
        let url = info.thumbnail.as_deref()?;
        let get = async {
            let u = parse_web_url(url)?;
            ensure_public(&u, self.config.proxy.is_none()).await?;
            // The picture may be a redirect as well.
            let bytes =
                get_bytes(self.guard().await?.1.get(u).timeout(Duration::from_secs(20)), 12 << 20)
                    .await?;
            image::guess_format(&bytes).map_err(|e| MediaError::unsupported(e.to_string()))?;
            let p = tmp.path().join("cover.img");
            tokio::fs::write(&p, bytes).await?;
            Ok::<_, MediaError>(p)
        };
        get.await.inspect_err(|e| tracing::debug!("cover: {e}")).ok()
    }
}

/// Merges the progress of the audio and video downloads.
struct Meter<'a> {
    out: &'a FetchProgressFn<'a>,
    state: Mutex<MeterState>,
}

#[derive(Default)]
struct MeterState {
    parts: [(u64, Option<u64>, Option<f64>); 2],
    shown: f32,
}

impl<'a> Meter<'a> {
    fn new(out: &'a FetchProgressFn<'a>, audio: Option<u64>, video: Option<u64>) -> Self {
        Self {
            out,
            state: Mutex::new(MeterState {
                parts: [(0, audio, None), (0, video, None)],
                shown: 0.03,
            }),
        }
    }

    fn update(&self, i: usize, done: u64, total: Option<u64>, speed: Option<f64>) {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        s.parts[i] = (done, total.or(s.parts[i].1), speed);
        let done: u64 = s.parts.iter().map(|p| p.0).sum();
        let total: u64 = s.parts.iter().map(|p| p.1.unwrap_or(p.0)).sum();
        if total > 0 {
            s.shown = s.shown.max(0.03 + 0.92 * (done as f32 / total as f32).min(1.0));
        }
        let speed: f64 = s.parts.iter().filter_map(|p| p.2).sum();
        let p = FetchProgress {
            phase: FetchPhase::Downloading,
            value: s.shown,
            done_bytes: done,
            total_bytes: (total > 0).then_some(total),
            bytes_per_s: (speed > 0.0).then_some(speed),
        };
        drop(s);
        (self.out)(p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_texts_map_to_codes() {
        use ErrorCode::*;
        for (text, code) in [
            (
                "ERROR: [youtube] abc: Sign in to confirm you’re not a bot. Use --cookies-from-browser or --cookies for the authentication.",
                SourceNeedsLogin,
            ),
            (
                "ERROR: [youtube] abc: Sign in to confirm your age. This video may be inappropriate for some users.",
                SourceNeedsLogin,
            ),
            (
                "ERROR: [youtube] abc: Private video. Sign in if you've been granted access to this video",
                SourceNeedsLogin,
            ),
            (
                "ERROR: [youtube] abc: Join this channel to get access to members-only content like this video",
                SourceNeedsLogin,
            ),
            (
                "ERROR: [youtube] abc: The uploader has not made this video available in your country",
                SourceGeoBlocked,
            ),
            (
                "ERROR: [BiliBili] 1Fb: Unable to download webpage: HTTP Error 412: Precondition Failed (caused by <HTTPError 412: Precondition Failed>)",
                RateLimited,
            ),
            (
                "ERROR: unable to download video data: HTTP Error 429: Too Many Requests",
                RateLimited,
            ),
            ("ERROR: [youtube] aaaaaaaaaaa: This video is unavailable", NotFound),
            (
                "ERROR: [BiliBili] 0000000000: Unable to download webpage: HTTP Error 404: Not Found (caused by <HTTPError 404: Not Found>)",
                NotFound,
            ),
            (
                "ERROR: [youtube] abc: Requested format is not available. Use --list-formats for a list of available formats",
                UnsupportedFormat,
            ),
            ("ERROR: Unsupported URL: https://example.com/", UnsupportedFormat),
            (
                "ERROR: [youtube] abc: nsig extraction failed: Some formats may be missing",
                SourceToolOutdated,
            ),
            (
                "ERROR: [youtube] abc: Unable to extract initial data; please report this issue on https://github.com/yt-dlp/yt-dlp/issues",
                SourceToolOutdated,
            ),
            ("ERROR: unable to download video data: HTTP Error 403: Forbidden", SourceToolOutdated),
            (
                "ERROR: unable to download video data: HTTP Error 567: Unknown Status",
                SourceToolOutdated,
            ),
            (
                "ERROR: [x] 1: Unable to download webpage: HTTP Error 403: Forbidden",
                SourceUnavailable,
            ),
            (
                "ERROR: [generic] Unable to download webpage: <urlopen error [Errno 11001] getaddrinfo failed>",
                Offline,
            ),
            ("ERROR: unable to write data: [Errno 28] No space left on device", DiskFull),
            ("", SourceUnavailable),
        ] {
            assert_eq!(classify(text).code, code, "{text}");
        }
        // A warning about something else must not decide the outcome.
        assert_eq!(classify("WARNING: please sign in for more formats\nERROR: [youtube] abc: This video is unavailable").code, NotFound);
    }

    #[test]
    fn progress_lines() {
        assert_eq!(
            parse_progress("KARA|1024|2048|NA|512.5"),
            Some((1024, Some(2048), Some(512.5)))
        );
        assert_eq!(parse_progress("KARA|10|NA|100.7|NA"), Some((10, Some(100), None)));
        assert_eq!(parse_progress("KARA|NA|NA|NA|NA"), None);
        assert_eq!(parse_progress("[download] 5%"), None);
    }

    #[test]
    fn merged_progress_never_goes_back() {
        let seen = Mutex::new(Vec::new());
        let out = |p: FetchProgress| seen.lock().unwrap().push(p.value);
        let m = Meter::new(&out, Some(100), Some(900));
        for (i, d, t) in
            [(0, 100, Some(100)), (1, 450, Some(900)), (1, 500, Some(2000)), (1, 900, Some(900))]
        {
            m.update(i, d, t, None);
        }
        let v = seen.lock().unwrap().clone();
        assert!(v.windows(2).all(|w| w[0] <= w[1]), "{v:?}");
        assert!((v[3] - 0.95).abs() < 0.001);
    }
}
