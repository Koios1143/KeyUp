//! Where songs come from: YouTube, Bilibili, other sites yt-dlp supports, the user's own music
//! servers, and local files.

pub mod bilibili;
pub mod formats;
pub mod generic;
pub mod local;
pub mod resolve;
pub mod servers;
pub mod youtube;
pub mod ytdlp;

use crate::cache::MediaCache;
use crate::error::{MediaError, Result};
use crate::guard::Guard;
use crate::net::HostGate;
use crate::title::TitleGuess;
use crate::tools::Tools;
use async_trait::async_trait;
use kara_core::{ImportSettings, Platform, SearchHit};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;

pub use bilibili::BilibiliSource;
pub use generic::GenericSource;
pub use local::{LocalSource, LyricFile, LyricFormat};
pub use resolve::{
    LinkReport, ListRef, ResolveEvent, ResolveFn, ResolveOptions, Resolved, find_links,
};
pub use servers::{Connector, MusicServers, ServerBook, StoredServer};
pub use youtube::YoutubeSource;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VideoFormat {
    pub width: u32,
    pub height: u32,
    pub fps: f32,
    /// "h264", "vp9", "av1", "hevc" or the site's own name.
    pub codec: String,
    pub bytes: Option<u64>,
}

impl VideoFormat {
    /// The "1080" in 1080p: the short side, so portrait videos compare correctly.
    pub fn quality(&self) -> u32 {
        if self.width == 0 { self.height } else { self.width.min(self.height) }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioFormat {
    pub codec: String,
    pub kbps: f32,
    pub bytes: Option<u64>,
}

/// What is known before downloading.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MediaInfo {
    pub platform: Platform,
    pub external_id: String,
    pub url: String,
    pub title: String,
    pub uploader: String,
    pub duration_ms: Option<u32>,
    pub thumbnail: Option<String>,
    pub views: Option<f64>,
    /// Song data stated by the site or by file tags. More reliable than `guess`.
    pub track: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub year: Option<u16>,
    /// Read from the title.
    pub guess: TitleGuess,
    pub license: Option<String>,
    /// Every distinct quality on offer, best first.
    pub videos: Vec<VideoFormat>,
    pub audios: Vec<AudioFormat>,
    /// Lyrics next to or inside a local file.
    pub lyrics: Vec<LyricFile>,
    /// What the uploader wrote, cut to a few paragraphs.
    #[serde(default)]
    pub description: Option<String>,
}

impl MediaInfo {
    pub(crate) fn empty(platform: Platform) -> Self {
        Self {
            platform,
            external_id: String::new(),
            url: String::new(),
            title: String::new(),
            uploader: String::new(),
            duration_ms: None,
            thumbnail: None,
            views: None,
            track: None,
            artist: None,
            album: None,
            year: None,
            guess: TitleGuess::default(),
            license: None,
            videos: Vec::new(),
            audios: Vec::new(),
            lyrics: Vec::new(),
            description: None,
        }
    }

    /// Best title and artist: stated data first, then the guess.
    pub fn song_names(&self) -> (String, Option<String>) {
        let title = self.track.clone().filter(|t| !t.is_empty()).unwrap_or_else(|| {
            if self.guess.title.is_empty() { self.title.clone() } else { self.guess.title.clone() }
        });
        (title, self.artist.clone().filter(|a| !a.is_empty()).or_else(|| self.guess.artist.clone()))
    }
}

#[derive(Debug, Clone)]
pub struct FetchOptions {
    pub video: bool,
    pub max_height: u32,
    /// Refuses longer items, which are usually mixes or full concerts.
    pub max_duration_ms: Option<u32>,
    pub cancel: CancellationToken,
}

impl Default for FetchOptions {
    fn default() -> Self {
        Self {
            video: true,
            max_height: 1080,
            max_duration_ms: None,
            cancel: CancellationToken::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FetchPhase {
    /// Preparing tools and reading the page.
    Preparing,
    Downloading,
    Finishing,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct FetchProgress {
    pub phase: FetchPhase,
    /// 0–1 over the whole fetch.
    pub value: f32,
    pub done_bytes: u64,
    pub total_bytes: Option<u64>,
    pub bytes_per_s: Option<f64>,
}

pub type FetchProgressFn<'a> = dyn Fn(FetchProgress) + Send + Sync + 'a;

/// Files on disk. Online media live in the cache; local media stay where they are and must not be
/// deleted.
#[derive(Debug, Clone)]
pub struct FetchedMedia {
    pub info: MediaInfo,
    pub audio: PathBuf,
    /// May be the same file as `audio`.
    pub video: Option<PathBuf>,
    /// Original picture as downloaded; pass it to [`crate::picture::make_cover`].
    pub cover: Option<PathBuf>,
    pub from_cache: bool,
    /// The song is usable but its video could not be downloaded.
    pub video_error: Option<MediaError>,
}

/// Dropping any returned future stops the work and kills its child processes.
#[async_trait]
pub trait MediaSource: Send + Sync {
    fn platform(&self) -> Platform;
    fn matches(&self, url: &str) -> bool;
    async fn search(&self, query: &str, limit: usize) -> Result<Vec<SearchHit>>;
    async fn probe(&self, url: &str) -> Result<MediaInfo>;
    async fn fetch(
        &self,
        url: &str,
        opts: &FetchOptions,
        progress: &FetchProgressFn<'_>,
    ) -> Result<FetchedMedia>;
}

#[derive(Debug, Clone, Default)]
pub struct SourceConfig {
    /// Netscape cookies.txt exported by the user. A copy is used; the original is never changed.
    pub cookies_file: Option<PathBuf>,
    /// Folder with one such file per site, `youtube.txt` and `bilibili.txt`. These come before
    /// `cookies_file`.
    pub cookies_dir: Option<PathBuf>,
    /// The connected music servers, a [`ServerBook`].
    pub servers_file: Option<PathBuf>,
    pub proxy: Option<String>,
}

impl From<&ImportSettings> for SourceConfig {
    fn from(s: &ImportSettings) -> Self {
        let set = |v: &Option<String>| v.clone().filter(|v| !v.trim().is_empty());
        Self {
            cookies_file: set(&s.cookies_file).map(PathBuf::from),
            cookies_dir: None,
            servers_file: None,
            proxy: set(&s.proxy),
        }
    }
}
impl SourceConfig {
    /// Read for every call, so a new file counts at once.
    pub(crate) fn cookies(&self, site: Platform) -> Option<PathBuf> {
        let name = match site {
            Platform::Youtube => "youtube.txt",
            Platform::Bilibili => "bilibili.txt",
            _ => "",
        };
        self.cookies_dir
            .as_ref()
            .filter(|_| !name.is_empty())
            .map(|d| d.join(name))
            .filter(|f| f.is_file())
            .or_else(|| self.cookies_file.clone())
    }
}

/// Shared by all online sources.
pub(crate) struct Shared {
    pub tools: Tools,
    pub cache: MediaCache,
    pub config: SourceConfig,
    pub gate: HostGate,
    pub http: reqwest::Client,
    searches: SearchCache,
    guard: tokio::sync::OnceCell<(Guard, reqwest::Client)>,
}

impl Shared {
    /// The way to addresses that nobody has vetted: a proxy for other programs, and a client that
    /// uses it.
    pub async fn guard(&self) -> Result<&(Guard, reqwest::Client)> {
        self.guard
            .get_or_try_init(|| async {
                let g = Guard::start(self.config.proxy.as_deref()).await?;
                let client = crate::net::client(Some(&g.url()))?;
                Ok((g, client))
            })
            .await
    }

    pub fn new(
        tools: Tools,
        cache: MediaCache,
        config: SourceConfig,
        gate: HostGate,
    ) -> Result<Arc<Self>> {
        let http = crate::net::client(config.proxy.as_deref())?;
        Ok(Arc::new(Self {
            tools,
            cache,
            config,
            gate,
            http,
            searches: SearchCache::default(),
            guard: Default::default(),
        }))
    }

    /// Tidies a query and answers repeated ones from memory for ten minutes.
    pub fn recall(&self, platform: Platform, query: &str, limit: usize) -> Result<Recall> {
        let query = query.split_whitespace().collect::<Vec<_>>().join(" ");
        if query.is_empty() || limit == 0 {
            return Ok(Recall::Known(Vec::new()));
        }
        if query.chars().count() > 200 || query.chars().any(char::is_control) {
            return Err(MediaError::invalid("search text is too long"));
        }
        let limit = limit.min(50);
        Ok(match self.searches.get(&(platform, query.to_lowercase()), limit) {
            Some(hits) => Recall::Known(hits),
            None => Recall::Ask(query, limit),
        })
    }

    pub fn remember(&self, platform: Platform, query: &str, limit: usize, hits: &[SearchHit]) {
        self.searches.put((platform, query.to_lowercase()), limit, hits.to_vec());
    }
}

pub(crate) enum Recall {
    Known(Vec<SearchHit>),
    /// Tidied query and limit to send to the site.
    Ask(String, usize),
}

type SearchKey = (Platform, String);
/// When, for how many results, and what came back.
type Remembered = (Instant, usize, Vec<SearchHit>);

#[derive(Default)]
struct SearchCache(Mutex<HashMap<SearchKey, Remembered>>);

impl SearchCache {
    const TTL: Duration = Duration::from_secs(600);
    const MAX: usize = 200;

    fn get(&self, key: &SearchKey, limit: usize) -> Option<Vec<SearchHit>> {
        let map = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let (at, asked, hits) = map.get(key)?;
        (at.elapsed() < Self::TTL && *asked >= limit)
            .then(|| hits.iter().take(limit).cloned().collect())
    }

    fn put(&self, key: SearchKey, limit: usize, hits: Vec<SearchHit>) {
        let mut map = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if map.len() >= Self::MAX {
            map.retain(|_, v| v.0.elapsed() < Self::TTL);
            if map.len() >= Self::MAX
                && let Some(oldest) = map.iter().min_by_key(|(_, v)| v.0).map(|(k, _)| k.clone())
            {
                map.remove(&oldest);
            }
        }
        map.insert(key, (Instant::now(), limit, hits));
    }
}

/// Results of searching several platforms at once.
#[derive(Debug, Default)]
pub struct SearchOutcome {
    /// Platforms take turns, each in its own order of relevance.
    pub hits: Vec<SearchHit>,
    /// If tools are missing, that is the only one and there are no hits: the search is repeated
    /// after the download.
    pub errors: Vec<(Platform, MediaError)>,
}

/// Picks the right source for a link and searches all platforms.
pub struct Sources {
    online: Vec<Arc<dyn MediaSource>>,
    youtube: YoutubeSource,
    bilibili: BilibiliSource,
    generic: Arc<GenericSource>,
    servers: MusicServers,
    local: LocalSource,
}

impl Sources {
    pub fn new(tools: Tools, cache: MediaCache, config: SourceConfig) -> Result<Self> {
        let shared = Shared::new(tools.clone(), cache, config, HostGate::default())?;
        let (youtube, bilibili) =
            (YoutubeSource::with(shared.clone()), BilibiliSource::with(shared.clone()));
        Ok(Self {
            online: vec![Arc::new(youtube.clone()), Arc::new(bilibili.clone())],
            youtube,
            bilibili,
            generic: Arc::new(GenericSource::with(shared.clone())),
            servers: MusicServers::with(shared, LocalSource::new(tools.clone()))?,
            local: LocalSource::new(tools),
        })
    }

    pub fn local(&self) -> &LocalSource {
        &self.local
    }

    pub fn servers(&self) -> &MusicServers {
        &self.servers
    }

    /// Source for a web link or a `library://` address. Local paths are never accepted here, because links may come from
    /// guests.
    pub fn for_url(&self, url: &str) -> Result<Arc<dyn MediaSource>> {
        if servers::is_address(url) {
            return Ok(Arc::new(self.servers.for_url(url)?));
        }
        if let Some(s) = self.online.iter().find(|s| s.matches(url)) {
            return Ok(s.clone());
        }
        crate::net::parse_web_url(url)?;
        Ok(self.generic.clone())
    }

    /// Music servers are asked one by one, with [`MusicServers::search`].
    pub async fn search(
        &self,
        query: &str,
        platform: Option<Platform>,
        limit: usize,
    ) -> SearchOutcome {
        let picked: Vec<_> =
            self.online.iter().filter(|s| platform.is_none_or(|p| p == s.platform())).collect();
        let results =
            futures_util::future::join_all(picked.iter().map(|s| s.search(query, limit))).await;
        let mut out = SearchOutcome::default();
        let mut lists = Vec::new();
        for (s, r) in picked.iter().zip(results) {
            match r {
                Ok(h) => lists.push(h.into_iter()),
                Err(e) => out.errors.push((s.platform(), e)),
            }
        }
        if let Some(i) =
            out.errors.iter().position(|e| e.1.code == kara_core::ErrorCode::ToolsMissing)
        {
            out.errors = vec![out.errors.swap_remove(i)];
            return out;
        }
        while !lists.is_empty() {
            lists.retain_mut(|l| l.next().map(|h| out.hits.push(h)).is_some());
        }
        out
    }
}
