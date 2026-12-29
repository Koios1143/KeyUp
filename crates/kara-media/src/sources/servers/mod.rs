//! The user's own music servers: Jellyfin, everything with the Subsonic API (Navidrome and others)
//! and Plex.
//!
//! A song has the address `library://<server>/<song>`, an album or playlist
//! `library://<server>/album/<id>` or `…/playlist/<id>`. Neither contains the location of the
//! server or a sign-in, so both may be stored and shown. Addresses at home are allowed here, unlike
//! for links, because only the owner can add a server and requests go to nowhere else.

mod http;
mod jellyfin;
mod plex;
mod subsonic;

use super::resolve::Sink;
use super::{
    FetchOptions, FetchPhase, FetchProgress, FetchProgressFn, FetchedMedia, LocalSource, LyricFile,
    LyricFormat, MediaInfo, MediaSource, Shared,
};
use crate::cache::NewEntry;
use crate::error::{MediaError, Result};
use crate::fsx::ensure_space;
use crate::title::parse_title;
use async_trait::async_trait;
use futures_util::StreamExt;
use kara_core::{
    ConnectMusicServer, ErrorCode, LyricOrigin, MusicServer, MusicServerKind, Platform,
    PlexMachine, SearchHit, SongList, SongListKind,
};
use reqwest::{Client, RequestBuilder, Url, header};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::AsyncWriteExt;

const SCHEME: &str = "library://";
const MAX_FILE: u64 = 2 << 30;
const MAX_COVER: usize = 12 << 20;
const DOWNLOAD_TIME: Duration = Duration::from_secs(3600);
/// Albums and playlists of each kind in one search.
const LISTS: usize = 6;
const PAGE: usize = 100;

// ---- addresses ----

/// What a `library://` address names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Address {
    pub server: String,
    /// `None` for a single song.
    pub list: Option<SongListKind>,
    pub item: String,
}

pub fn is_address(url: &str) -> bool {
    url.starts_with(SCHEME)
}

impl Address {
    pub fn parse(url: &str) -> Result<Self> {
        let odd = || MediaError::invalid("malformed library address");
        let mut parts = url.trim().strip_prefix(SCHEME).ok_or_else(odd)?.split('/');
        let server = parts.next().filter(|s| is_server_id(s)).ok_or_else(odd)?.to_owned();
        let (list, item) = match (parts.next(), parts.next(), parts.next()) {
            (Some(i), None, None) => (None, i),
            (Some("album"), Some(i), None) => (Some(SongListKind::Album), i),
            (Some("playlist"), Some(i), None) => (Some(SongListKind::Playlist), i),
            _ => return Err(odd()),
        };
        Ok(Self { server, list, item: decode_id(item).ok_or_else(odd)? })
    }
}

impl std::fmt::Display for Address {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let list = match self.list {
            None => "",
            Some(SongListKind::Album) => "album/",
            Some(SongListKind::Playlist) => "playlist/",
        };
        write!(f, "{SCHEME}{}/{list}{}", self.server, encode_id(&self.item))
    }
}

fn is_server_id(s: &str) -> bool {
    s.len() == 12 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Ids are any text the server likes.
fn is_item_id(s: &str) -> bool {
    !s.is_empty() && s.len() <= 200 && s != "." && s != ".." && !s.chars().any(char::is_control)
}

fn encode_id(s: &str) -> String {
    use std::fmt::Write;
    s.bytes().fold(String::with_capacity(s.len()), |mut out, b| {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            let _ = write!(out, "%{b:02X}");
        }
        out
    })
}

fn decode_id(s: &str) -> Option<String> {
    String::from_utf8(crate::net::percent_decode(s)).ok().filter(|s| is_item_id(s))
}

// ---- configured servers ----

/// Everything needed to sign in again. Never shown, not even in debug output.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Credential {
    /// `session` is false for an API key, which must outlive the connection.
    Jellyfin {
        token: String,
        user: String,
        session: bool,
    },
    Subsonic {
        token: String,
        salt: String,
    },
    Plex {
        token: String,
    },
}

impl std::fmt::Debug for Credential {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Credential(…)")
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StoredServer {
    /// Stays the same when the same server is added again, so its songs are found again.
    pub id: String,
    pub kind: MusicServerKind,
    pub name: String,
    pub url: String,
    pub username: Option<String>,
    pub credential: Credential,
}

impl StoredServer {
    fn new(
        kind: MusicServerKind,
        identity: &str,
        name: Option<String>,
        base: &Url,
        username: Option<String>,
        credential: Credential,
    ) -> Self {
        let id = crate::net::sha256_hex(format!("{:?}|{identity}", kind))[..12].to_owned();
        let name = name.map(|n| n.chars().take(60).collect::<String>()).filter(|n| !n.is_empty());
        let host = base.host_str().unwrap_or_default().to_owned();
        Self {
            id,
            kind,
            name: name.unwrap_or(host),
            url: base.as_str().trim_end_matches('/').to_owned(),
            username,
            credential,
        }
    }

    /// Without the sign-in. The location is for the owner only.
    pub fn public(&self, owner: bool) -> MusicServer {
        MusicServer {
            id: self.id.clone(),
            kind: self.kind,
            name: self.name.clone(),
            url: owner.then(|| self.url.clone()),
            username: self.username.clone().filter(|_| owner),
        }
    }
}

/// The contents of the file with all servers. It holds secrets: write it where only this user can
/// read it.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ServerBook {
    /// How this installation introduces itself, random.
    #[serde(default)]
    pub device: String,
    #[serde(default)]
    pub servers: Vec<StoredServer>,
}

impl ServerBook {
    pub fn load(file: &Path) -> Self {
        let mut book = match std::fs::read(file) {
            Ok(b) => serde_json::from_slice(&b).unwrap_or_else(|_| {
                // The parser's message could quote the file.
                tracing::warn!("the list of music servers is damaged");
                Self::default()
            }),
            Err(_) => Self::default(),
        };
        if book.device.is_empty() {
            book.device = uuid::Uuid::new_v4().simple().to_string();
        }
        book
    }

    pub fn get(&self, id: &str) -> Option<&StoredServer> {
        self.servers.iter().find(|s| s.id == id)
    }

    /// Adds a server or replaces the one with the same id.
    pub fn put(&mut self, s: StoredServer) {
        match self.servers.iter_mut().find(|x| x.id == s.id) {
            Some(x) => *x = s,
            None => self.servers.push(s),
        }
    }
}

// ---- what the servers answer ----

#[derive(Debug, Clone, Default, PartialEq)]
struct Track {
    id: String,
    title: String,
    artist: Option<String>,
    album: Option<String>,
    year: Option<u16>,
    duration_ms: Option<u32>,
    cover: Option<String>,
    ext: Option<String>,
    bytes: Option<u64>,
    /// Where the file is, if the server has names for files.
    file: Option<String>,
    /// Lyrics are worth asking for.
    lyrics: bool,
}

/// Songs found by a search (`kind` is `None`), or an album or playlist.
#[derive(Debug, Clone, Default, PartialEq)]
struct Listing {
    kind: Option<SongListKind>,
    id: String,
    title: String,
    artist: Option<String>,
    cover: Option<String>,
    total: Option<usize>,
    tracks: Vec<Track>,
    /// Entries in this page, including those that are no songs.
    read: usize,
}

impl Listing {
    fn songs(tracks: Vec<Track>) -> Self {
        Self { tracks, ..Default::default() }
    }
}

/// Lyrics in the LRC format, or plain ones without times.
#[derive(Debug, PartialEq)]
struct Lrc {
    synced: bool,
    text: String,
    lang: Option<String>,
}

impl Lrc {
    fn new<'a>(
        lines: impl Iterator<Item = (Option<f64>, &'a str)>,
        lang: Option<String>,
    ) -> Option<Self> {
        use std::fmt::Write;
        let lines: Vec<_> = lines
            .take(3000)
            .map(|(at, t)| (at, t.split_whitespace().collect::<Vec<_>>().join(" ")))
            .map(|(at, t)| (at, t.chars().take(500).collect::<String>()))
            .collect();
        if lines.iter().all(|l| l.1.is_empty()) {
            return None;
        }
        let synced = lines.iter().any(|l| l.0.is_some_and(|t| t > 0.0));
        let mut text = String::new();
        for (at, line) in &lines {
            match at.filter(|t| synced && (0.0..86_400_000.0).contains(t)) {
                Some(ms) => {
                    let cs = (ms / 10.0).round() as u64;
                    let _ = writeln!(
                        text,
                        "[{:02}:{:02}.{:02}]{line}",
                        cs / 6000,
                        cs / 100 % 60,
                        cs % 100
                    );
                }
                None if synced => {}
                None => {
                    let _ = writeln!(text, "{line}");
                }
            }
        }
        Some(Self { synced, text, lang })
    }
}

/// A piece of text or a number from an answer, fit for one line.
fn text(v: &Value) -> Option<String> {
    let s = match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => return None,
    };
    let s: String =
        s.chars().map(|c| if c.is_control() { ' ' } else { c }).take(1000).collect::<String>();
    let s = s.trim();
    (!s.is_empty()).then(|| s.to_owned())
}

fn year(v: &Value) -> Option<u16> {
    v.as_u64().and_then(|y| u16::try_from(y).ok()).filter(|y| (1000..3000).contains(y))
}

fn ms(v: Option<f64>) -> Option<u32> {
    v.filter(|t| *t >= 1.0 && *t < f64::from(u32::MAX)).map(|t| t.round() as u32)
}

// ---- one connected server ----

enum Api<'a> {
    Jellyfin(jellyfin::Jellyfin<'a>),
    Subsonic(subsonic::Subsonic<'a>),
    Plex(plex::Plex<'a>),
}

/// Calls the same function on whichever kind it is.
macro_rules! any {
    ($api:expr, $x:ident => $do:expr) => {
        match $api {
            Api::Jellyfin($x) => $do,
            Api::Subsonic($x) => $do,
            Api::Plex($x) => $do,
        }
    };
}

fn api<'a>(s: &'a StoredServer, device: &'a str, http: &'a Client) -> Result<Api<'a>> {
    let base = http::base(&s.url)?;
    Ok(match &s.credential {
        Credential::Jellyfin { token, user, .. } => {
            Api::Jellyfin(jellyfin::Jellyfin { http, base, device, token: Some(token), user })
        }
        Credential::Subsonic { token, salt } => Api::Subsonic(subsonic::Subsonic {
            http,
            base,
            user: s.username.as_deref().unwrap_or_default(),
            token,
            salt,
        }),
        Credential::Plex { token } => {
            Api::Plex(plex::Plex { http, base, device, token: Some(token) })
        }
    })
}

/// Connects servers and checks connections.
pub struct Connector {
    http: Client,
    /// plex.tv is a website, so it goes through the proxy from the settings.
    web: Client,
    plex_tv: Url,
    device: String,
}

/// Who signed in at plex.tv and which servers they can use. Contains tokens.
pub struct PlexAccount(Vec<plex::Machine>);

impl PlexAccount {
    pub fn machines(&self) -> Vec<PlexMachine> {
        self.0
            .iter()
            .map(|m| PlexMachine { id: m.id.clone(), name: m.name.clone(), owned: m.owned })
            .collect()
    }
}

pub struct PlexCode {
    pub id: u64,
    pub code: String,
    pub valid: Duration,
}

impl Connector {
    pub fn new(device: impl Into<String>, proxy: Option<&str>) -> Result<Self> {
        Ok(Self {
            http: http::client()?,
            web: crate::net::client(proxy)?,
            plex_tv: Url::parse("https://plex.tv/")
                .map_err(|e| MediaError::internal(e.to_string()))?,
            device: device.into(),
        })
    }

    /// Another address in place of plex.tv, for tests.
    pub fn plex_tv(mut self, url: &str) -> Result<Self> {
        self.plex_tv = http::base(url)?;
        Ok(self)
    }

    /// Finds out whether the right kind of server is there, before any sign-in is sent.
    async fn find(&self, kind: MusicServerKind, url: &str) -> Result<(Url, Value)> {
        let hello = |base: &Url| match kind {
            MusicServerKind::Jellyfin => http::at(base, &["System", "Info", "Public"], &[]),
            MusicServerKind::Subsonic => subsonic::hello(base),
            MusicServerKind::Plex => http::at(base, &["identity"], &[]),
        };
        let mut base = http::base(url)?;
        let asked = hello(&base)?;
        let first = self
            .http
            .get(asked.clone())
            .timeout(Duration::from_secs(15))
            .send()
            .await
            .map_err(http::failed)?;
        if let Some(b) = http::upgraded(&asked, &base, &first) {
            base = b;
        }
        drop(first);
        let v = http::json(self.http.get(hello(&base)?)).await.map_err(|e| {
            let there = !matches!(
                e.code,
                ErrorCode::MusicServerOffline | ErrorCode::MusicServerCertificate
            );
            if there { MediaError::new(ErrorCode::MusicServerKind, e.message) } else { e }
        })?;
        Ok((base, v))
    }

    pub async fn connect(&self, want: &ConnectMusicServer) -> Result<StoredServer> {
        let given = |v: &Option<String>| {
            v.as_deref().map(str::trim).filter(|v| !v.is_empty()).map(str::to_owned)
        };
        let url = given(&want.url).ok_or_else(|| MediaError::invalid("the address is missing"))?;
        let token = given(&want.token);
        if token.as_ref().is_some_and(|t| t.len() > 500 || !t.bytes().all(|b| b.is_ascii_graphic()))
        {
            return Err(MediaError::new(ErrorCode::MusicServerLogin, "malformed key or token"));
        }
        let (user, password) = (given(&want.username), want.password.as_deref().unwrap_or(""));
        let (base, v) = self.find(want.kind, &url).await?;
        let wrong = || MediaError::new(ErrorCode::MusicServerKind, "another kind of server");
        let missing = || MediaError::invalid("the user name is missing");
        let done = match want.kind {
            MusicServerKind::Jellyfin => {
                let found = jellyfin::recognise(&v).ok_or_else(wrong)?;
                let j = jellyfin::Jellyfin {
                    http: &self.http,
                    base: base.clone(),
                    device: &self.device,
                    token: None,
                    user: "",
                };
                let (credential, user) = match token {
                    Some(k) => j.with_key(&k, user.as_deref()).await?,
                    None => {
                        let user = user.ok_or_else(missing)?;
                        (j.sign_in(&user, password).await?, user)
                    }
                };
                let name = given(&want.name).or(found.name);
                StoredServer::new(want.kind, &found.identity, name, &base, Some(user), credential)
            }
            MusicServerKind::Subsonic => {
                if !subsonic::recognise(&v) {
                    return Err(wrong());
                }
                // These servers have no id of their own.
                let place = format!(
                    "{}:{}{}",
                    base.host_str().unwrap_or_default(),
                    base.port().map(|p| p.to_string()).unwrap_or_default(),
                    base.path().trim_end_matches('/')
                );
                let name = given(&want.name).or_else(|| subsonic::product(&v));
                let user = user.ok_or_else(missing)?;
                let c = subsonic::salted(password);
                StoredServer::new(want.kind, &place, name, &base, Some(user), c)
            }
            MusicServerKind::Plex => {
                let id = plex::recognise(&v).ok_or_else(wrong)?;
                let token = token.ok_or_else(|| MediaError::invalid("the token is missing"))?;
                let c = Credential::Plex { token };
                StoredServer::new(want.kind, &id, given(&want.name), &base, None, c)
            }
        };
        let mut done = done;
        if let Some(name) = self.check(&done).await?
            && given(&want.name).is_none()
        {
            done.name = name.chars().take(60).collect();
        }
        Ok(done)
    }

    /// Fails when the server is away or no longer accepts the sign-in. Plex also tells its name.
    pub async fn check(&self, s: &StoredServer) -> Result<Option<String>> {
        match api(s, &self.device, &self.http)? {
            Api::Jellyfin(j) => j.check().await.map(|()| None),
            Api::Subsonic(x) => x.check().await.map(|()| None),
            Api::Plex(p) => p.name().await,
        }
    }

    /// Ends the session that was opened for a server, where there is one.
    pub async fn sign_out(&self, s: &StoredServer) {
        if let (Ok(Api::Jellyfin(j)), Credential::Jellyfin { session: true, .. }) =
            (api(s, &self.device, &self.http), &s.credential)
            && let Err(e) = j.sign_out().await
        {
            tracing::debug!("signing out: {e}");
        }
    }

    fn account(&self) -> plex::Account<'_> {
        plex::Account { http: &self.web, base: &self.plex_tv, device: &self.device }
    }

    /// A code that the user enters at plex.tv/link.
    pub async fn plex_code(&self) -> Result<PlexCode> {
        let (id, code, valid) = self.account().pin().await.map_err(website)?;
        Ok(PlexCode { id, code, valid })
    }

    /// `None` until the code has been entered.
    pub async fn plex_account(&self, code: u64) -> Result<Option<PlexAccount>> {
        let a = self.account();
        let Some(token) = a.token(code).await.map_err(website)? else { return Ok(None) };
        Ok(Some(PlexAccount(a.machines(&token).await.map_err(website)?)))
    }

    /// Uses the best address of a server that really leads to it. The token is only sent once the
    /// server has said who it is.
    pub async fn connect_plex(&self, a: &PlexAccount, machine: &str) -> Result<StoredServer> {
        let m =
            a.0.iter()
                .find(|m| m.id == machine)
                .ok_or_else(|| MediaError::new(ErrorCode::NotFound, "no such Plex server"))?;
        let tries = m.urls.iter().map(|u| async move {
            let ask = async { http::json(self.http.get(http::at(u, &["identity"], &[])?)).await };
            match tokio::time::timeout(Duration::from_secs(6), ask).await {
                Ok(Ok(v)) if plex::recognise(&v).as_deref() == Some(&m.id) => Some(u),
                _ => None,
            }
        });
        let base = futures_util::future::join_all(tries).await.into_iter().flatten().next();
        let base = base.ok_or_else(|| {
            MediaError::new(ErrorCode::MusicServerOffline, "no address of the Plex server works")
        })?;
        let c = Credential::Plex { token: m.token.clone() };
        let s =
            StoredServer::new(MusicServerKind::Plex, &m.id, Some(m.name.clone()), base, None, c);
        self.check(&s).await?;
        Ok(s)
    }
}

/// For errors of plex.tv, which is not the user's server.
fn website(e: MediaError) -> MediaError {
    let code = match e.code {
        ErrorCode::MusicServerOffline | ErrorCode::MusicServerCertificate => ErrorCode::Offline,
        ErrorCode::MusicServerKind | ErrorCode::MusicServerDenied => ErrorCode::SourceUnavailable,
        c => c,
    };
    MediaError { code, ..e }
}

/// All connected servers.
#[derive(Clone)]
pub struct MusicServers {
    file: Option<PathBuf>,
    http: Client,
    shared: Arc<Shared>,
    local: LocalSource,
}

impl MusicServers {
    pub(crate) fn with(shared: Arc<Shared>, local: LocalSource) -> Result<Self> {
        Ok(Self { file: shared.config.servers_file.clone(), http: http::client()?, shared, local })
    }

    /// Read for every call, so changes count at once.
    fn server(&self, id: &str) -> Result<MusicServerSource> {
        let book = self.file.as_deref().map(ServerBook::load).unwrap_or_default();
        let server = book.get(id).cloned().ok_or_else(|| {
            MediaError::new(ErrorCode::MusicServerGone, "this music server is not connected")
        })?;
        Ok(MusicServerSource { server, device: book.device, all: self.clone() })
    }

    pub fn for_url(&self, url: &str) -> Result<MusicServerSource> {
        self.server(&Address::parse(url)?.server)
    }

    /// Songs first, then albums and playlists.
    pub async fn search(&self, server: &str, query: &str, limit: usize) -> Result<Vec<SearchHit>> {
        let query = query.split_whitespace().collect::<Vec<_>>().join(" ");
        if query.is_empty() || limit == 0 {
            return Ok(vec![]);
        }
        if query.chars().count() > 200 || query.chars().any(char::is_control) {
            return Err(MediaError::invalid("search text is too long"));
        }
        let s = self.server(server)?;
        let found = any!(s.api()?, x => x.search(&query, limit.min(50), LISTS).await)?;
        Ok(found
            .iter()
            .flat_map(|l| match l.kind {
                None => l.tracks.iter().filter_map(|t| s.hit(t)).take(limit.min(50)).collect(),
                Some(_) => s.list_hit(l).into_iter().collect::<Vec<_>>(),
            })
            .collect())
    }

    /// The picture behind the last part of a thumbnail address.
    pub async fn cover(&self, server: &str, id: &str) -> Result<Vec<u8>> {
        if !is_item_id(id) {
            return Err(MediaError::invalid("malformed cover id"));
        }
        self.server(server)?.cover(id).await
    }

    pub(crate) async fn open(&self, url: &str, sink: &Sink<'_>) -> Result<()> {
        let a = Address::parse(url)?;
        let s = self.server(&a.server)?;
        let Some(kind) = a.list else {
            sink.add(Some(super::resolve::hit_from_info(s.info(&s.song(&a.item).await?))));
            return Ok(());
        };
        let mut from = 0;
        loop {
            let n = PAGE.min(sink.per_list - from);
            let l = any!(s.api()?, x => x.list(kind, &a.item, from, n).await)?;
            if from == 0 {
                sink.list(Some(&l.title), l.total);
            }
            for t in &l.tracks {
                sink.add(s.hit(t));
            }
            for _ in l.tracks.len()..l.read {
                sink.add(None);
            }
            from += l.read;
            if l.read < n || l.total.is_some_and(|t| from >= t) {
                return Ok(());
            }
            if from >= sink.per_list {
                sink.truncated();
                return Ok(());
            }
        }
    }
}

/// One connected server.
#[derive(Clone)]
pub struct MusicServerSource {
    server: StoredServer,
    device: String,
    all: MusicServers,
}

impl MusicServerSource {
    fn api(&self) -> Result<Api<'_>> {
        api(&self.server, &self.device, &self.all.http)
    }

    fn address(&self, list: Option<SongListKind>, item: &str) -> String {
        Address { server: self.server.id.clone(), list, item: item.into() }.to_string()
    }

    /// The browser gets pictures through this program: it cannot sign in to the server.
    fn thumbnail(&self, cover: Option<&String>) -> Option<String> {
        let id = cover.filter(|c| is_item_id(c))?;
        Some(format!("{COVERS}{}/covers/{}", self.server.id, encode_id(id)))
    }

    fn hit(&self, t: &Track) -> Option<SearchHit> {
        is_item_id(&t.id).then(|| super::resolve::hit_from_info(self.info(t)))
    }

    fn list_hit(&self, l: &Listing) -> Option<SearchHit> {
        let kind = l.kind.filter(|_| is_item_id(&l.id))?;
        let url = self.address(Some(kind), &l.id);
        Some(SearchHit {
            platform: self.platform(),
            external_id: url.strip_prefix(SCHEME)?.to_owned(),
            url,
            title: l.title.clone(),
            uploader: l.artist.clone().unwrap_or_default(),
            duration_ms: None,
            thumbnail: self.thumbnail(l.cover.as_ref()),
            views: None,
            song_id: None,
            album: None,
            list: Some(SongList { kind, count: l.total.and_then(|n| u32::try_from(n).ok()) }),
        })
    }

    fn info(&self, t: &Track) -> MediaInfo {
        let nobody = ["unknown artist", "[unknown artist]", "various artists", "unknown"];
        let artist = t.artist.clone().filter(|a| !nobody.contains(&a.to_lowercase().as_str()));
        let mut guess = parse_title(&t.title, None);
        if guess.artist.is_none() {
            guess.artist.clone_from(&artist);
        }
        MediaInfo {
            external_id: format!("{}-{}", self.server.id, encode_id(&t.id)),
            url: self.address(None, &t.id),
            title: t.title.clone(),
            uploader: t.artist.clone().unwrap_or_default(),
            duration_ms: t.duration_ms,
            thumbnail: self.thumbnail(t.cover.as_ref()),
            track: Some(t.title.clone()),
            artist,
            album: t.album.clone().filter(|a| !a.eq_ignore_ascii_case("[unknown album]")),
            year: t.year,
            guess,
            ..MediaInfo::empty(self.platform())
        }
    }

    async fn song(&self, id: &str) -> Result<Track> {
        let t = any!(self.api()?, x => x.song(id).await)?;
        // Nothing else could be found again later.
        if t.id == id {
            Ok(t)
        } else {
            Err(MediaError::new(ErrorCode::SourceUnavailable, "music server: another song"))
        }
    }

    async fn cover(&self, id: &str) -> Result<Vec<u8>> {
        http::bytes(any!(self.api()?, x => x.cover(id))?, MAX_COVER).await
    }

    /// Lyrics are a bonus, so errors only go to the log.
    async fn lyrics(&self, t: &Track) -> Option<LyricFile> {
        if !t.lyrics {
            return None;
        }
        let got = match self.api().ok()? {
            Api::Jellyfin(j) => j.lyrics(&t.id).await,
            Api::Subsonic(s) => s.lyrics(&t.id).await,
            // Not part of the documented API.
            Api::Plex(_) => Ok(None),
        };
        let l = got.inspect_err(|e| tracing::debug!("no lyrics: {e}")).ok()??;
        Some(LyricFile {
            origin: LyricOrigin::Embedded,
            format: if l.synced { LyricFormat::Lrc } else { LyricFormat::Plain },
            text: l.text,
            name: self.server.name.clone(),
            lang: l.lang,
        })
    }

    async fn known(&self, t: &Track) -> MediaInfo {
        let mut info = self.info(t);
        info.lyrics.extend(self.lyrics(t).await);
        info
    }

    /// The first request that the account may make decides.
    async fn download(
        &self,
        t: &Track,
        dest: &Path,
        opts: &FetchOptions,
        progress: &FetchProgressFn<'_>,
    ) -> Result<()> {
        let files: Vec<RequestBuilder> = match self.api()? {
            Api::Jellyfin(j) => j.files(&t.id)?,
            Api::Subsonic(s) => s.files(&t.id)?,
            Api::Plex(p) => p.files(t.file.as_deref().unwrap_or_default())?,
        };
        let mut last = MediaError::new(ErrorCode::MusicServerDenied, "music server: no file");
        for req in files {
            let got = tokio::select! {
                r = tokio::time::timeout(DOWNLOAD_TIME, self.save(req, t, dest, progress)) => {
                    r.unwrap_or_else(|_| {
                        Err(MediaError::new(ErrorCode::MusicServerOffline, "music server: too slow"))
                    })
                }
                () = opts.cancel.cancelled() => Err(MediaError::cancelled()),
            };
            match got {
                Err(e) if matches!(e.code, ErrorCode::MusicServerDenied | ErrorCode::NotFound) => {
                    last = e;
                }
                other => return other,
            }
        }
        Err(last)
    }

    async fn save(
        &self,
        req: RequestBuilder,
        t: &Track,
        dest: &Path,
        progress: &FetchProgressFn<'_>,
    ) -> Result<()> {
        // Compression would only hide the size.
        let res = http::send(req.header(header::ACCEPT_ENCODING, "identity")).await?;
        let mime = res
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let page = mime.starts_with("text/") || mime.contains("json") || mime.contains("xml");
        let total = res.content_length().or(t.bytes);
        let big =
            || MediaError::new(ErrorCode::FileTooLarge, "music server: the file is too large");
        let limit = if page { 64 << 10 } else { MAX_FILE };
        if !page {
            if res.content_length().is_some_and(|n| n > MAX_FILE) {
                return Err(big());
            }
            ensure_space(dest.parent().unwrap_or(dest), res.content_length().unwrap_or(0))?;
        }
        let mut body = res.bytes_stream();
        let mut head = Vec::new();
        let mut done = 0u64;
        let mut file = tokio::fs::File::create(dest).await?;
        let begun = std::time::Instant::now();
        while let Some(chunk) = body.next().await {
            let chunk = chunk.map_err(http::failed)?;
            done += chunk.len() as u64;
            if done > limit {
                return Err(if page { subsonic::error_in(&[]) } else { big() });
            }
            if page {
                head.extend_from_slice(&chunk);
                continue;
            }
            file.write_all(&chunk).await?;
            let share = total.filter(|t| *t > 0).map_or(0.5, |t| (done as f32 / t as f32).min(1.0));
            progress(FetchProgress {
                phase: FetchPhase::Downloading,
                value: 0.05 + 0.9 * share,
                done_bytes: done,
                total_bytes: total,
                bytes_per_s: Some(done as f64 / begun.elapsed().as_secs_f64().max(0.001)),
            });
        }
        if page {
            return Err(subsonic::error_in(&head));
        }
        file.flush().await?;
        if done == 0 {
            return Err(MediaError::new(
                ErrorCode::SourceUnavailable,
                "music server: the file is empty",
            ));
        }
        Ok(())
    }
}

/// Where the server of this program answers with the pictures of music servers.
pub const COVERS: &str = "/api/v1/import/servers/";

#[async_trait]
impl MediaSource for MusicServerSource {
    fn platform(&self) -> Platform {
        self.server.kind.platform()
    }

    fn matches(&self, url: &str) -> bool {
        Address::parse(url).is_ok_and(|a| a.server == self.server.id)
    }

    async fn search(&self, query: &str, limit: usize) -> Result<Vec<SearchHit>> {
        self.all.search(&self.server.id, query, limit).await
    }

    async fn probe(&self, url: &str) -> Result<MediaInfo> {
        Ok(self.known(&self.song(&song_id(url)?).await?).await)
    }

    async fn fetch(
        &self,
        url: &str,
        opts: &FetchOptions,
        progress: &FetchProgressFn<'_>,
    ) -> Result<FetchedMedia> {
        let step = |phase, value| {
            progress(FetchProgress {
                phase,
                value,
                done_bytes: 0,
                total_bytes: None,
                bytes_per_s: None,
            })
        };
        let id = song_id(url)?;
        let key = format!("{}-{}", self.server.id, encode_id(&id));
        let cache = &self.all.shared.cache;
        let _guard = cache.lock(self.platform(), &key).await;
        if let Some(m) = cache.get(self.platform(), &key, false, opts.max_height) {
            step(FetchPhase::Finishing, 1.0);
            return Ok(m);
        }
        step(FetchPhase::Preparing, 0.0);
        let t = self.song(&id).await?;
        if let (Some(d), Some(max)) = (t.duration_ms, opts.max_duration_ms)
            && d > max
        {
            return Err(MediaError::invalid(format!(
                "item is {} min long, the limit is {} min",
                d / 60_000,
                max / 60_000
            )));
        }
        let tmp = cache.temp()?;
        let ext: String = t
            .ext
            .as_deref()
            .unwrap_or_default()
            .chars()
            .take_while(char::is_ascii_alphanumeric)
            .take(5)
            .collect();
        let ext = if ext.is_empty() { "audio".into() } else { ext.to_ascii_lowercase() };
        let audio = tmp.path().join(format!("song.{ext}"));
        self.download(&t, &audio, opts, progress).await?;
        step(FetchPhase::Finishing, 0.96);

        let mut info = self.known(&t).await;
        // The file has its own tags, which some servers do not pass on.
        if info.lyrics.is_empty()
            && let Ok(file) = self.all.local.probe(&audio.to_string_lossy()).await
        {
            info.lyrics = file.lyrics;
        }
        let mut cover = None;
        if let Some(id) = &t.cover {
            match self.cover(id).await {
                Ok(b) => {
                    let p = tmp.path().join("cover.img");
                    tokio::fs::write(&p, b).await?;
                    cover = Some(p);
                }
                Err(e) => tracing::debug!("no cover: {e}"),
            }
        }
        let entry = NewEntry {
            info: &info,
            audio: &audio,
            video: None,
            cover: cover.as_deref(),
            max_height: opts.max_height,
        };
        let done = cache.store(tmp, entry).await?;
        step(FetchPhase::Finishing, 1.0);
        Ok(done)
    }
}

fn song_id(url: &str) -> Result<String> {
    let a = Address::parse(url)?;
    if a.list.is_some() {
        return Err(MediaError::unsupported("this is a list, not a song"));
    }
    Ok(a.item)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_survive_any_id() {
        for item in ["42", "Ab_c-1.2", "a/b c?d#e%f", "音樂", "track:12;x", "…"] {
            for list in [None, Some(SongListKind::Album), Some(SongListKind::Playlist)] {
                let a = Address { server: "0123456789ab".into(), list, item: item.into() };
                let url = a.to_string();
                assert!(
                    url.is_ascii() && !url[10..].contains([' ', '?', '#', '%']) || item.len() > 2
                );
                assert_eq!(Address::parse(&url).unwrap(), a, "{url}");
                // Links are found again in pasted text.
                assert_eq!(super::super::find_links(&format!("聽{url}，好")), [url]);
            }
        }
        // A song may have the id "album".
        assert_eq!(Address::parse("library://0123456789ab/album").unwrap().list, None);
        for bad in [
            "library://",
            "library://0123456789ab",
            "library://0123456789ab/",
            "library://0123456789ab/..",
            "library://0123456789ab/%2e%2e",
            "library://0123456789ab/a%00",
            "library://0123456789ab/%ff",
            "library://0123456789ab/artist/1",
            "library://0123456789ab/album/1/2",
            "library://0123456789AB/1",
            "library://evil.example/1",
            "https://0123456789ab/1",
        ] {
            assert!(Address::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn lyrics_become_lrc() {
        let l = Lrc::new([(Some(0.0), "a"), (Some(83_456.0), "b\nc")].into_iter(), None).unwrap();
        assert_eq!((l.synced, l.text.as_str()), (true, "[00:00.00]a\n[01:23.46]b c\n"));
        let l = Lrc::new([(None, "a"), (None, ""), (None, "b")].into_iter(), None).unwrap();
        assert_eq!((l.synced, l.text.as_str()), (false, "a\n\nb\n"));
        assert_eq!(Lrc::new([(Some(5.0), " ")].into_iter(), None), None);
    }

    #[test]
    fn secrets_stay_out_of_debug_output() {
        let c = subsonic::salted("sesame");
        let Credential::Subsonic { token, salt } = &c else { panic!() };
        // From the Subsonic documentation: the token is md5(password + salt) in lowercase hex.
        assert_eq!(token.len(), 32);
        let base = http::base("http://nas:4533").unwrap();
        let s = StoredServer::new(
            MusicServerKind::Subsonic,
            "nas",
            None,
            &base,
            Some("u".into()),
            c.clone(),
        );
        let shown = format!("{s:?} {:?} {}", c, serde_json::to_string(&s.public(true)).unwrap());
        assert!(!shown.contains(token.as_str()) && !shown.contains(salt.as_str()), "{shown}");
        let guest = s.public(false);
        assert_eq!((guest.url, guest.username), (None, None));
    }
}
