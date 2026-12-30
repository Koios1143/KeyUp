//! Connects the pipeline to kara-media, kara-lyrics and kara-ml.

use crate::{Library, Pipeline, PipelineConfig, PipelineError, Result, ports::*};
use async_trait::async_trait;
use kara_core::{
    AppSettings, ErrorCode, GuessSource, ImportSettings, Lang, Line, LyricCandidate, LyricOrigin,
    NeededItem, Platform, SongGuess, Token,
};
use kara_lyrics::{
    AnnotateOptions, Cancel, ChineseScript, LyricsConfig, LyricsError, LyricsService, RawLyrics,
    Reason, SongQuery, SyncLevel, VerifyOptions, annotate_with, romaji, service::user_lyrics, sung,
};
use kara_media::{
    FetchOptions, FetchPhase, MediaCache, MediaError, MediaInfo, SourceConfig, Sources, Tool,
    Tools, ToolsOptions, decode, sources::servers,
};
use kara_ml::{
    GateConfig, GpuGate, HeardSegment, MlEngine, MlError, ModelStore, Router, TaskCtx, TaskEvent,
    TitleQuestion, ToolProvider, worker::WorkerPaths,
};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, RwLock},
    time::Duration,
};
use tokio_util::sync::CancellationToken;

impl From<MediaError> for PipelineError {
    fn from(e: MediaError) -> Self {
        Self::new(e.code, e.message)
    }
}
impl From<LyricsError> for PipelineError {
    fn from(e: LyricsError) -> Self {
        Self::new(e.code(), e.to_string())
    }
}

// ---- tools ----

/// uv and ffmpeg for the models, from the same place as the ones for media.
#[derive(Clone)]
pub struct MediaTools(pub Tools);
impl MediaTools {
    async fn get(&self, tool: Tool, ctx: &TaskCtx) -> kara_ml::Result<PathBuf> {
        let c = ctx.clone();
        let step = format!("install:{}", tool.id());
        let report = move |p: kara_media::tools::ToolProgress| {
            c.emit(TaskEvent::Preparing {
                step: step.clone(),
                value: p.total.filter(|t| *t > 0).map_or(0.0, |t| p.done as f32 / t as f32),
            })
        };
        // uv comes with the Python environment, which the user agreed to. FFmpeg is there since the
        // import began.
        let got = if tool == Tool::Uv {
            self.0.ensure(tool, &report, &ctx.cancel).await
        } else {
            self.0.ready(tool, &ctx.cancel).await
        };
        got.map(|t| t.path).map_err(|e| match e.code {
            ErrorCode::Cancelled => MlError::Cancelled,
            ErrorCode::DiskFull => MlError::DiskFull(e.message),
            ErrorCode::Offline => MlError::Offline(e.message),
            _ => MlError::Worker(e.message),
        })
    }
}
#[async_trait]
impl ToolProvider for MediaTools {
    async fn uv(&self, ctx: &TaskCtx) -> kara_ml::Result<PathBuf> {
        self.get(Tool::Uv, ctx).await
    }
    async fn ffmpeg(&self, ctx: &TaskCtx) -> kara_ml::Result<PathBuf> {
        self.get(Tool::Ffmpeg, ctx).await
    }
}

// ---- media ----

/// The connected music servers with their sign-ins, in the data folder.
pub const MUSIC_SERVERS: &str = "music-servers.json";

type SourceKey = (Option<String>, Option<String>);
/// Sites and local files through kara-media.
pub struct Media {
    tools: Tools,
    cache: MediaCache,
    cookies: Option<PathBuf>,
    servers: Option<PathBuf>,
    sources: RwLock<Option<(SourceKey, Arc<Sources>)>>,
}
impl Media {
    pub fn new(tools: Tools, cache: MediaCache) -> Self {
        Self { tools, cache, cookies: None, servers: None, sources: RwLock::new(None) }
    }
    /// See [`SourceConfig::cookies_dir`].
    pub fn cookies(self, dir: PathBuf) -> Self {
        Self { cookies: Some(dir), ..self }
    }
    /// See [`SourceConfig::servers_file`].
    pub fn servers(self, file: PathBuf) -> Self {
        Self { servers: Some(file), ..self }
    }
    /// Rebuilt when cookies or proxy change.
    pub fn sources(&self, s: &ImportSettings) -> Result<Arc<Sources>> {
        let key = (s.cookies_file.clone(), s.proxy.clone());
        if let Some((k, v)) = &*self.sources.read().unwrap_or_else(|e| e.into_inner())
            && *k == key
        {
            return Ok(v.clone());
        }
        let v = Arc::new(Sources::new(
            self.tools.clone(),
            self.cache.clone(),
            SourceConfig {
                cookies_dir: self.cookies.clone(),
                servers_file: self.servers.clone(),
                ..SourceConfig::from(s)
            },
        )?);
        *self.sources.write().unwrap_or_else(|e| e.into_inner()) = Some((key, v.clone()));
        Ok(v)
    }
}

pub(crate) fn same_artist(a: &str, b: &str) -> bool {
    !a.trim().is_empty()
        && !b.trim().is_empty()
        && kara_lyrics::rank::artist_similarity(&[a.to_string()], b) >= 0.7
}
pub(crate) fn title_fit(a: &str, b: &str) -> f32 {
    use kara_lyrics::rank::{TitleKey, title_similarity};
    title_similarity(&[TitleKey::new(a)], &TitleKey::new(b))
}

pub(crate) fn meta(mut i: MediaInfo, file: Option<&Path>) -> MediaMeta {
    use crate::names::without_site;
    let (mut title, mut artist) = i.song_names();
    let local = i.platform == Platform::Local;
    // Rippers write "Track 01" into the tags of files with proper names.
    let stem = file
        .and_then(|f| f.file_stem())
        .map(|s| s.to_string_lossy().replace('_', " "))
        .unwrap_or_default();
    // Without a tag, the title is the file name, perhaps less a track number.
    let mut from_file_name = local && i.artist.is_none() && stem.trim().ends_with(i.title.as_str());
    let stem = if local {
        // Download sites sign the files they give away.
        title = without_site(&title);
        i.title = without_site(&i.title);
        for v in [&mut artist, &mut i.artist, &mut i.track, &mut i.album] {
            *v = v.take().map(|v| without_site(&v)).filter(|v| !v.is_empty())
        }
        i.lyrics.retain(|l| l.text.lines().any(|l| !without_site(l).is_empty()));
        without_site(&stem)
    } else {
        stem
    };
    artist = artist.filter(|a| crate::names::is_artist(a));
    if local
        && !crate::names::known(&title, artist.as_deref().unwrap_or_default())
        && crate::names::meaningful(&stem)
    {
        let g = kara_media::parse_title(&stem, None);
        (title, artist, from_file_name) = (g.title, artist.or(g.artist), true);
    }
    let stated = i.track.is_some() && i.artist.is_some() && !from_file_name;
    let about = (!stated).then(|| {
        TitleQuestion {
            title: i.title.clone(),
            uploader: Some(i.uploader.clone()),
            file_name: Some(stem.trim().to_string()).filter(|s| *s != i.title),
            tags: [("artist", &i.artist), ("album", &i.album)]
                .into_iter()
                .filter_map(|(k, v)| Some((k.to_string(), v.clone()?)))
                .collect(),
            description: i.description.clone(),
        }
        .limited()
    });
    let aliases = i
        .guess
        .alternatives
        .iter()
        .map(|a| (a.title.clone(), a.artist.clone().unwrap_or_default()))
        .collect();
    MediaMeta {
        platform: i.platform,
        external_id: Some(i.external_id).filter(|x| !x.is_empty()),
        // A path on this machine is nobody else's business.
        url: (!local).then_some(i.url),
        title,
        artist: artist.unwrap_or_default(),
        from_file_name,
        uploader: Some(i.uploader).filter(|u| !u.is_empty()),
        album: i.album,
        year: i.year,
        duration_ms: i.duration_ms,
        // Pictures of music servers come through this program.
        thumbnail: i
            .thumbnail
            .filter(|t| ["https://", "http://", servers::COVERS].iter().any(|s| t.starts_with(s))),
        lyrics: i.lyrics.into_iter().map(|l| l.text).collect(),
        aliases,
        about,
    }
}
async fn or_cancel<T>(
    cancel: &CancellationToken,
    f: impl Future<Output = Result<T, MediaError>>,
) -> Result<T> {
    tokio::select! { _ = cancel.cancelled() => Err(PipelineError::cancelled()), r = f => Ok(r?) }
}
fn local(p: &Path) -> Result<String> {
    Ok(std::path::absolute(p)?.to_string_lossy().into_owned())
}

/// On one of the user's music servers, which needs no yt-dlp.
fn on_server(i: &MediaInput) -> bool {
    matches!(i, MediaInput::Url(u) if servers::is_address(u))
}

#[async_trait]
impl MediaPort for Media {
    async fn missing(&self, input: &MediaInput) -> Vec<NeededItem> {
        let need: &[Tool] = match input {
            MediaInput::Url(_) if !on_server(input) => &Tool::ONLINE,
            _ => &[Tool::Ffmpeg],
        };
        self.tools.missing(need).await
    }
    async fn probe(
        &self,
        input: &MediaInput,
        settings: &ImportSettings,
        cancel: &CancellationToken,
    ) -> Result<MediaMeta> {
        use kara_media::MediaSource;
        let s = self.sources(settings)?;
        // The user has agreed to these, see `missing`. Some formats work without a JavaScript
        // runtime.
        self.tools.ensure(Tool::Ffmpeg, &|_| {}, cancel).await?;
        if matches!(input, MediaInput::Url(_)) && !on_server(input) {
            self.tools.ensure(Tool::YtDlp, &|_| {}, cancel).await?;
            if let Err(e) = self.tools.ensure(Tool::JsRuntime, &|_| {}, cancel).await {
                if cancel.is_cancelled() {
                    return Err(PipelineError::cancelled());
                }
                tracing::warn!(error = %e, "no JavaScript runtime for yt-dlp")
            }
        }
        let info = match input {
            MediaInput::Url(u) => or_cancel(cancel, s.for_url(u)?.probe(u)).await?,
            MediaInput::File(p) => or_cancel(cancel, s.local().probe(&local(p)?)).await?,
        };
        if info.duration_ms.is_some_and(|d| d > decode::MAX_LENGTH_MS) {
            return Err(PipelineError::new(ErrorCode::SongTooLong, "longer than 30 minutes"));
        }
        Ok(meta(
            info,
            match input {
                MediaInput::File(p) => Some(p),
                MediaInput::Url(_) => None,
            },
        ))
    }

    async fn fetch(
        &self,
        plan: &FetchPlan,
        mut known: MediaMeta,
        progress: Progress,
        cancel: &CancellationToken,
    ) -> Result<Fetched> {
        use kara_media::MediaSource;
        let s = self.sources(&plan.settings)?;
        let opts = FetchOptions {
            video: plan.video,
            max_height: plan.settings.max_video_height,
            max_duration_ms: Some(decode::MAX_LENGTH_MS),
            cancel: cancel.clone(),
        };
        let share = if matches!(plan.input, MediaInput::Url(_)) { 0.7 } else { 0.05 };
        let p = progress.clone();
        let report = move |f: kara_media::FetchProgress| {
            if f.phase != FetchPhase::Preparing {
                p(f.value * share)
            }
        };
        let got = match &plan.input {
            MediaInput::Url(u) => or_cancel(cancel, s.for_url(u)?.fetch(u, &opts, &report)).await?,
            MediaInput::File(f) => {
                or_cancel(cancel, s.local().fetch(&local(f)?, &opts, &report)).await?
            }
        };
        if let Some(e) = &got.video_error {
            tracing::warn!(error = %e, "continuing without video")
        }
        // The file may contain lyrics that the music server did not mention.
        if on_server(&plan.input) && known.lyrics.is_empty() {
            known.lyrics = got.info.lyrics.iter().map(|l| l.text.clone()).collect();
        }
        let ff = self.tools.ffmpeg().await?;

        // Video first: its first picture decides where the audio starts.
        let mut video = None;
        if let Some(v) = got.video.as_deref().filter(|_| plan.video) {
            let p = progress.clone();
            let at = move |v: f32| p(share + (0.85 - share) * v);
            match decode::remux_video(
                &ff,
                v,
                &plan.dir.join("video.mp4"),
                plan.settings.max_video_height,
                &at,
                cancel,
            )
            .await
            {
                Ok(o) => video = Some(o),
                Err(e) if matches!(e.code, ErrorCode::Cancelled | ErrorCode::DiskFull) => {
                    return Err(e.into());
                }
                Err(e) => {
                    tracing::warn!(error = %e, "the video cannot be used, continuing without it")
                }
            }
        }
        let p = progress.clone();
        let audio = decode::decode_to_flac(
            &ff,
            &got.audio,
            &plan.dir.join("original.flac"),
            video.as_ref().map(|v| v.zero_s),
            &move |v| p(0.85 + 0.08 * v),
            cancel,
        )
        .await?;
        let gain_db = match decode::loudness(&ff, &audio.path, cancel).await {
            Ok(l) => l.gain_db,
            Err(e) if e.code == ErrorCode::Cancelled => return Err(e.into()),
            Err(e) => {
                tracing::warn!(error = %e, "loudness is unknown");
                0.0
            }
        };
        progress(0.97);
        let picture = self
            .picture(
                &s,
                plan,
                &got,
                video.as_ref().map(|v| v.path.as_path()),
                audio.duration_ms,
                &ff,
                cancel,
            )
            .await;
        let made = match picture {
            Some(b) => kara_media::make_cover(b, &plan.dir.join("cover.jpg"))
                .await
                .inspect_err(|e| tracing::warn!(error = %e, "the cover cannot be used"))
                .ok(),
            None => None,
        };
        Ok(Fetched {
            meta: known,
            audio: "original.flac".into(),
            duration_ms: audio.duration_ms,
            gain_db,
            video: video.map(|_| "video.mp4".into()),
            cover: made.as_ref().map(|_| "cover.jpg".into()),
            color: made.and_then(|c| c.color),
        })
    }

    async fn check(&self, path: &Path, kind: FileKind, cancel: &CancellationToken) -> Result<()> {
        let wrong = |m: &str| {
            PipelineError::invalid(format!(
                "{}: {m}",
                path.file_name().unwrap_or_default().to_string_lossy()
            ))
        };
        if kind == FileKind::Image {
            // Decoding it is the test, with limits against huge pictures.
            let tmp = path.with_extension("check");
            let r = kara_media::make_cover(tokio::fs::read(path).await?, &tmp).await;
            let _ = tokio::fs::remove_file(&tmp).await;
            return r.map(|_| ()).map_err(|e| wrong(&e.message));
        }
        // Importing must work without a network, so the tools are not downloaded for this.
        if self.tools.locate(Tool::Ffmpeg).await.is_err() {
            tracing::warn!("ffmpeg is not installed, media files are only checked superficially");
            return Ok(());
        }
        let p = or_cancel(cancel, async { decode::probe(&self.tools.ffmpeg().await?, path).await })
            .await
            .map_err(|e| if e.is_cancelled() { e } else { wrong(&e.message) })?;
        let ok = match kind {
            FileKind::Audio => p.audio.is_some_and(|a| a.codec == "flac"),
            FileKind::Video => p.video.as_ref().is_some_and(decode::browser_playable),
            _ => true,
        };
        if ok { Ok(()) } else { Err(wrong("unexpected format")) }
    }

    async fn samples(
        &self,
        path: &Path,
        rate: u32,
        cancel: &CancellationToken,
    ) -> Result<Vec<f32>> {
        let ff = self.tools.ffmpeg().await?;
        Ok(kara_ml::native::ffmpeg::decode(
            &ff.ffmpeg,
            path,
            rate,
            1,
            &TaskCtx::new(cancel.clone(), |_| {}),
        )
        .await?)
    }
    async fn move_to_lead(
        &self,
        lead: &Path,
        backing: &Path,
        spans: &[(u32, u32)],
        out: [&Path; 2],
        cancel: &CancellationToken,
    ) -> Result<()> {
        let ff = self.tools.ffmpeg().await?;
        Ok(kara_ml::native::ffmpeg::shift(
            &ff.ffmpeg,
            lead,
            backing,
            spans,
            out,
            &TaskCtx::new(cancel.clone(), |_| {}),
        )
        .await?)
    }
}
impl Media {
    /// Cover from the site or the file, otherwise a frame of the video.
    #[allow(clippy::too_many_arguments)]
    async fn picture(
        &self,
        s: &Sources,
        plan: &FetchPlan,
        got: &kara_media::FetchedMedia,
        video: Option<&Path>,
        duration_ms: u32,
        ff: &kara_media::tools::Ffmpeg,
        cancel: &CancellationToken,
    ) -> Option<Vec<u8>> {
        if let Some(c) = &got.cover
            && let Ok(b) = tokio::fs::read(c).await
        {
            return Some(b);
        }
        if let MediaInput::File(f) = &plan.input
            && let Some(b) = s.local().cover(f).await
        {
            return Some(b);
        }
        if on_server(&plan.input)
            && let Some(b) = s.local().cover(&got.audio).await
        {
            return Some(b);
        }
        let tmp = plan.dir.join("cover.jpg.part");
        let r =
            decode::extract_picture(ff, video?, 0, Some(duration_ms as f64 / 3000.0), &tmp, cancel)
                .await;
        let b = match r {
            Ok(()) => tokio::fs::read(&tmp).await.ok(),
            Err(e) => {
                tracing::debug!(error = %e, "no frame for the cover");
                None
            }
        };
        let _ = tokio::fs::remove_file(&tmp).await;
        b
    }
}

// ---- lyrics ----

/// Providers, comparison and readings through kara-lyrics.
pub struct Lyrics {
    cache_dir: PathBuf,
    service: RwLock<Option<(Vec<String>, Arc<LyricsService>)>>,
}
impl Lyrics {
    pub fn new(cache_dir: PathBuf) -> Self {
        Self { cache_dir, service: RwLock::new(None) }
    }
    fn service(&self, providers: &[String]) -> Result<Arc<LyricsService>> {
        if let Some((k, v)) = &*self.service.read().unwrap_or_else(|e| e.into_inner())
            && (k == providers || providers.is_empty())
        {
            return Ok(v.clone());
        }
        let sources = if providers.is_empty() {
            LyricsConfig::default().sources
        } else {
            providers
                .iter()
                .filter_map(|p| {
                    serde_json::from_value::<LyricOrigin>(p.as_str().into())
                        .inspect_err(|_| tracing::warn!(provider = %p, "unknown lyrics source"))
                        .ok()
                })
                .collect()
        };
        let v = Arc::new(LyricsService::new(LyricsConfig {
            cache_dir: Some(self.cache_dir.clone()),
            sources,
            ..Default::default()
        })?);
        *self.service.write().unwrap_or_else(|e| e.into_inner()) =
            Some((providers.to_vec(), v.clone()));
        Ok(v)
    }
}
fn raw(s: &Sheet) -> Result<RawLyrics> {
    Ok(serde_json::from_value(s.raw.clone())?)
}
fn raws(s: &[Sheet]) -> Vec<RawLyrics> {
    s.iter().filter_map(|s| raw(s).ok()).collect()
}
fn to_sheet(mut r: RawLyrics, origin: LyricOrigin, id: &str) -> Result<Sheet> {
    r.origin = origin;
    if r.lines.is_empty() && !r.instrumental {
        return Err(PipelineError::new(ErrorCode::LyricsNotFound, "no lines in these lyrics"));
    }
    Ok(Sheet {
        origin,
        external_id: id.into(),
        lang: r.lang.unwrap_or_default(),
        duration_ms: r.duration_ms,
        has_line_sync: r.sync >= SyncLevel::Line,
        has_word_sync: r.sync == SyncLevel::Word,
        text: r.plain_text(),
        same_artist: false,
        raw: serde_json::to_value(&r)?,
    })
}
fn annotate(lines: &mut [Line], lang: Lang, heard: Option<&[Option<String>]>) {
    annotate_with(lines, &AnnotateOptions { lang, heard, ..Default::default() })
}

#[async_trait]
impl LyricsPort for Lyrics {
    async fn search_each(&self, q: &LyricQuery, cancel: &CancellationToken) -> Result<Found> {
        let s = self.service(&q.providers)?;
        let (title_aliases, artist_aliases): (Vec<_>, Vec<_>) = q.aliases.iter().cloned().unzip();
        let query = SongQuery {
            album: q.album.clone(),
            lang: Some(q.lang).filter(|l| *l != Lang::Unknown),
            title_aliases,
            artist_aliases: artist_aliases.into_iter().filter(|a| !a.is_empty()).collect(),
            duration_ms: Some(q.duration_ms).filter(|d| *d > 0),
            exact: q.exact,
            ..SongQuery::new(&q.title, &q.artist)
        };
        let r = tokio::select! { _ = cancel.cancelled() => return Err(PipelineError::cancelled()), r = s.search_some(&query, &q.only) => r };
        let all_failed = !r.providers.is_empty() && r.providers.iter().all(|p| p.error.is_some());
        let errors =
            r.providers.iter().filter_map(|p| Some((p.origin, p.error.as_ref()?.code))).collect();
        // Two per source are enough to compare; the rest stays available for choosing by hand.
        let mut per = std::collections::HashMap::new();
        let (good, rest): (Vec<_>, Vec<_>) = r.hits.into_iter().partition(|h| {
            h.rank >= 0.5 && {
                let n = per.entry(h.candidate.origin).or_insert(0);
                *n += 1;
                *n <= 2
            }
        });
        Ok(Found {
            errors,
            all_failed,
            promising: good.len(),
            candidates: good.into_iter().chain(rest).map(|h| h.candidate).collect(),
        })
    }
    async fn fetch(&self, c: &LyricCandidate, cancel: &CancellationToken) -> Result<Sheet> {
        let s = self.service(&[])?;
        let r = tokio::select! { _ = cancel.cancelled() => return Err(PipelineError::cancelled()), r = s.fetch(c) => r? };
        to_sheet(r, c.origin, &c.external_id)
    }
    async fn identify(
        &self,
        heard: &[HeardSegment],
        lang: Lang,
        duration_ms: u32,
        providers: &[String],
        cancel: &CancellationToken,
    ) -> Result<Vec<Named>> {
        let s = self.service(providers)?;
        let heard = heard.to_vec();
        // A task of its own: comparing whole lyrics between the requests keeps a thread busy.
        let mut task =
            tokio::spawn(async move { s.identify(&heard, lang, Some(duration_ms)).await });
        let r = tokio::select! { _ = cancel.cancelled() => { task.abort(); return Err(PipelineError::cancelled()) } r = &mut task => r.map_err(|e| PipelineError::internal(format!("task failed: {e}")))? };
        if r.guesses.is_empty()
            && let Some((_, e)) = r.errors.into_iter().next()
        {
            return Err(PipelineError::new(e.code, e.message));
        }
        Ok(r.guesses
            .into_iter()
            .map(|g| Named {
                sheet: (g.confidence >= kara_lyrics::IDENTIFIED)
                    .then(|| to_sheet(g.lyrics, g.origin, &g.candidate.external_id).ok())
                    .flatten(),
                only_singer: !g.artist_uncertain,
                guess: SongGuess {
                    title: g.title,
                    artist: g.artist,
                    source: GuessSource::Heard,
                    confidence: g.confidence,
                    origin: Some(g.origin),
                },
            })
            .collect())
    }
    fn same_artist(&self, a: &str, b: &str) -> bool {
        same_artist(a, b)
    }
    fn title_fit(&self, a: &str, b: &str) -> f32 {
        title_fit(a, b)
    }
    fn parse(&self, text: &str, origin: LyricOrigin) -> Result<Sheet> {
        to_sheet(user_lyrics(text)?, origin, "")
    }
    fn verify(
        &self,
        s: &Sheet,
        heard: &[HeardSegment],
        lang: Lang,
        duration_ms: u32,
        cancel: &CancellationToken,
    ) -> Result<Verified> {
        let c = cancel.clone();
        let mut v = kara_lyrics::verify_with(
            &raw(s)?,
            heard,
            lang,
            &VerifyOptions {
                duration_ms: Some(duration_ms),
                cancel: Cancel::when(move || c.is_cancelled()),
                ..Default::default()
            },
        );
        // Says nothing about the lyrics.
        if v.reason == Reason::Cancelled {
            return Err(PipelineError::cancelled());
        }
        annotate(&mut v.lines, lang, Some(&v.heard));
        let verdict = match v.verdict {
            kara_lyrics::Verdict::Accept => Verdict::Accept,
            kara_lyrics::Verdict::Patch => Verdict::Patch,
            kara_lyrics::Verdict::Reject => Verdict::Reject,
        };
        Ok(Verified {
            verdict,
            score: v.score,
            fit: v.fit,
            cut: v.is_cut(),
            unsure: v.reason == Reason::WeakRecognition,
            lines: v.lines,
            conflicts: v.conflicts,
        })
    }
    fn lines(&self, s: &Sheet, lang: Lang) -> Result<Vec<Line>> {
        let r = raw(s)?;
        let mut lines = r.to_lines();
        // Times from the source are plausible, not proven.
        let sure = match r.sync {
            SyncLevel::Word => 0.6,
            SyncLevel::Line => 0.3,
            SyncLevel::None => 0.0,
        };
        for l in &mut lines {
            l.confidence = sure;
            for t in &mut l.tokens {
                t.confidence = sure
            }
        }
        annotate(&mut lines, lang, None);
        Ok(lines)
    }
    fn heard_lines(&self, heard: &[HeardSegment], lang: Lang) -> Result<Vec<Line>> {
        let mut l = kara_lyrics::from_heard(heard, lang);
        annotate(&mut l, lang, None);
        Ok(l)
    }
    fn retext(&self, line: &mut Line, text: &str, lang: Lang) {
        line.tokens = vec![Token {
            text: text.trim().into(),
            start_ms: line.start_ms,
            end_ms: line.end_ms,
            ruby: None,
            roman: None,
            confidence: 0.5,
        }];
        annotate(std::slice::from_mut(line), lang, None);
    }
    fn detect_lang(&self, text: &str) -> Lang {
        kara_lyrics::detect_language(text).lang
    }
    fn unusual(&self, line: &Line, lang: Lang) -> Option<Vec<Option<String>>> {
        sung::unusual(line, lang)
    }
    fn sound(&self, line: &Line) -> Vec<Option<String>> {
        sung::kana(line)
    }
    fn choices(
        &self,
        lines: &[Line],
        lang: Lang,
        kept: &[(usize, usize, usize)],
        sheets: &[Sheet],
    ) -> Vec<ReadingChoice> {
        sung::choices(lines, lang, kept, &romaji::suggested(lines, lang, &raws(sheets)))
    }
    fn given(&self, sheet: &Sheet, lines: &[Line]) -> Vec<(usize, usize, usize)> {
        raw(sheet).map(|r| sung::given(&r, lines)).unwrap_or_default()
    }
    fn mistyped(&self, s: &Sheet, lang: Lang) -> bool {
        lang == Lang::Ja && romaji::mistyped(&s.text)
    }
    fn romanised(
        &self,
        sheets: &[Sheet],
        lines: &[Line],
        lang: Lang,
    ) -> Vec<(usize, usize, usize)> {
        romaji::known(lines, lang, &raws(sheets))
    }
    fn read_from(&self, lines: &mut [Line], lang: Lang, sheets: &[Sheet]) -> usize {
        romaji::read_from(lines, lang, &raws(sheets))
    }
    fn choose(
        &self,
        lines: &mut [Line],
        lang: Lang,
        choices: &[ReadingChoice],
        by: &[Vec<Judged>],
    ) -> usize {
        let decided = sung::decide_all(choices, by);
        for ((c, by), d) in choices.iter().zip(by).zip(&decided) {
            let of = |i: usize| {
                let s: Vec<_> = by
                    .iter()
                    .filter_map(|j| Some((j.scores.get(i)? - j.scores.first()?, *j.fit.get(i)?)))
                    .collect();
                (c.readings[i].kana.as_str(), s)
            };
            let sum = |i: &usize| of(*i).1.iter().map(|s| s.0).sum::<f32>();
            let best = (1..c.readings.len()).max_by(|a, b| sum(a).total_cmp(&sum(b)));
            tracing::debug!(
                line = c.line,
                word = c.surface,
                now = c.readings[0].kana,
                best = ?best.map(of),
                picked = d.is_some(),
                "readings"
            );
        }
        let picks: Vec<_> =
            choices.iter().zip(decided).filter_map(|(c, d)| Some((c, d?))).collect();
        sung::apply(lines, lang, &picks);
        picks.len()
    }
}

// ---- everything together ----

/// Library, models and pipeline, set up from the application settings.
pub struct Stack {
    pub tools: Tools,
    pub media: Arc<Media>,
    pub models: Arc<ModelStore>,
    pub engine: Arc<Router>,
    pub pipeline: Arc<Pipeline>,
}
impl Stack {
    /// Must run inside a Tokio runtime. Downloads nothing; tools and models arrive when first
    /// needed. `engine` replaces the models, for tests.
    pub async fn open(data_dir: &Path, models_dir: &Path, settings: &AppSettings) -> Result<Self> {
        Self::open_at(WorkerPaths::new(data_dir, models_dir), settings).await
    }
    pub async fn open_at(paths: WorkerPaths, settings: &AppSettings) -> Result<Self> {
        let data_dir = &paths.data_dir.clone();
        let tools = Tools::new(
            data_dir.join("tools"),
            ToolsOptions { proxy: settings.import.proxy.clone(), ..Default::default() },
        )?;
        let root = if settings.library_path.trim().is_empty() {
            data_dir.join("library")
        } else {
            std::path::absolute(settings.library_path.trim())?
        };
        let library = tokio::task::spawn_blocking(move || Library::open(root))
            .await
            .map_err(|e| PipelineError::internal(e.to_string()))??;
        let (models, engine) = Self::engines(paths, settings, &tools).await?;
        let media = Arc::new(
            Media::new(tools.clone(), MediaCache::open(data_dir.join("cache"))?)
                .cookies(data_dir.join("cookies"))
                .servers(data_dir.join(MUSIC_SERVERS)),
        );
        let cfg = PipelineConfig {
            data_dir: data_dir.into(),
            import: settings.import_plan(),
            parallel: settings.models.parallel_jobs,
            uploads: crate::uploads_in(data_dir.join("uploads")),
        };
        let pipeline = Pipeline::open(
            cfg,
            library,
            media.clone(),
            Arc::new(Lyrics::new(data_dir.join("cache/lyrics"))),
            engine.clone(),
        )?;
        Ok(Self { tools, media, models, engine, pipeline })
    }
    /// Loads nothing yet.
    pub async fn engines(
        paths: WorkerPaths,
        settings: &AppSettings,
        tools: &Tools,
    ) -> Result<(Arc<ModelStore>, Arc<Router>)> {
        let provider = Arc::new(MediaTools(tools.clone()));
        let hw = kara_ml::detect_hardware(&paths.models_dir).await;
        let models = ModelStore::open(&paths.models_dir)?;
        let native = Self::native(&models, &provider);
        let gate = GpuGate::new(GateConfig::default());
        let engine =
            Router::new(&settings.models, hw, paths, models.clone(), gate, provider, native);
        Ok((models, Arc::new(engine)))
    }
    #[cfg(feature = "native")]
    fn native(models: &Arc<ModelStore>, tools: &Arc<MediaTools>) -> Option<Arc<dyn MlEngine>> {
        let simple = Arc::new(|c: char| {
            let mut b = [0; 4];
            kara_lyrics::text::convert_chinese(c.encode_utf8(&mut b), ChineseScript::Simplified)
                .chars()
                .next()
                .unwrap_or(c)
        });
        Some(Arc::new(
            kara_ml::native::NativeEngine::new(models.clone(), tools.clone())
                .with_char_variant(simple),
        ))
    }
    #[cfg(not(feature = "native"))]
    fn native(_: &Arc<ModelStore>, _: &Arc<MediaTools>) -> Option<Arc<dyn MlEngine>> {
        None
    }
    /// Applies changed settings. The number of parallel jobs changes on the next start.
    pub fn configure(&self, s: &AppSettings) {
        self.engine.configure(&s.models);
        self.pipeline.configure(s.import_plan())
    }
    /// Unfinished imports continue on the next start.
    pub async fn shutdown(&self) {
        self.pipeline.shutdown().await;
        let _ = tokio::time::timeout(Duration::from_secs(15), self.engine.shutdown()).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn songs_from_a_music_server_keep_what_it_says() {
        let url = "library://0123456789ab/7";
        assert!(on_server(&MediaInput::Url(url.into())));
        assert!(!on_server(&MediaInput::Url("https://a.org/library://x".into())));
        let info: MediaInfo = serde_json::from_value(serde_json::json!({
            "platform": "subsonic", "external_id": "0123456789ab-7", "url": url,
            "title": "夜曲 - 現場 (Live)", "uploader": "樂團", "duration_ms": 1000,
            "thumbnail": format!("{}0123456789ab/covers/7", servers::COVERS), "views": null,
            "track": "夜曲 - 現場 (Live)", "artist": "樂團", "album": "專輯", "year": 2001,
            "guess": kara_media::parse_title("夜曲 - 現場 (Live)", None), "license": null,
            "videos": [], "audios": [], "lyrics": [],
        }))
        .unwrap();
        let m = meta(info.clone(), None);
        // The title is not taken apart like the title of a video, and no model is asked.
        assert_eq!((m.title.as_str(), m.artist.as_str()), ("夜曲 - 現場 (Live)", "樂團"));
        assert!(m.about.is_none() && !m.from_file_name);
        assert_eq!((m.album.as_deref(), m.url.as_deref()), (Some("專輯"), Some(url)));
        assert!(m.thumbnail.is_some());
        let odd = MediaInfo { thumbnail: Some("/api/v1/me".into()), ..info };
        assert_eq!(meta(odd, None).thumbnail, None);
    }
}
