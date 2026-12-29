//! Navidrome, Gonic, Airsonic and others, by the Subsonic API
//! (<https://www.subsonic.org/pages/api.jsp>) and OpenSubsonic (<https://opensubsonic.netlify.app>).

use super::{Credential, Listing, Lrc, Track, http, text};
use crate::error::{MediaError, Result};
use kara_core::{ErrorCode, SongListKind};
use md5::{Digest, Md5};
use reqwest::{Client, RequestBuilder, Url};
use serde_json::Value;

pub(super) struct Subsonic<'a> {
    pub http: &'a Client,
    pub base: Url,
    pub user: &'a str,
    pub token: &'a str,
    pub salt: &'a str,
}

/// The API lets a client prove the password with `md5(password + salt)`. The pair is as good as
/// the password for this server, but does not reveal it.
pub(super) fn salted(password: &str) -> Credential {
    let salt = uuid::Uuid::new_v4().simple().to_string()[..16].to_owned();
    let token = crate::net::hex(&Md5::digest(format!("{password}{salt}")));
    Credential::Subsonic { token, salt }
}

/// Any answer in the format of the API will do, also the one that a sign-in is missing.
pub(super) fn recognise(v: &Value) -> bool {
    v["subsonic-response"]["status"].is_string()
}

/// "navidrome" → "Navidrome", when the server says what it is.
pub(super) fn product(v: &Value) -> Option<String> {
    let t = text(&v["subsonic-response"]["type"])?;
    let mut c = t.chars();
    Some(c.next()?.to_uppercase().chain(c).collect())
}

pub(super) fn hello(base: &Url) -> Result<Url> {
    http::at(base, &["rest", "ping.view"], &COMMON)
}

const COMMON: [(&str, &str); 3] = [("v", "1.13.0"), ("c", "KeyUp"), ("f", "json")];

impl Subsonic<'_> {
    fn get(&self, method: &str, query: &[(&str, &str)]) -> Result<RequestBuilder> {
        let mut q = vec![("u", self.user), ("t", self.token), ("s", self.salt)];
        q.extend(COMMON);
        q.extend(query);
        Ok(self.http.get(http::at(&self.base, &["rest", &format!("{method}.view")], &q)?))
    }

    async fn ask(&self, method: &str, query: &[(&str, &str)]) -> Result<Value> {
        let mut v = http::json(self.get(method, query)?).await?;
        answer(v["subsonic-response"].take())
    }

    pub async fn check(&self) -> Result<()> {
        self.ask("ping", &[]).await.map(drop)
    }

    pub async fn search(&self, q: &str, songs: usize, lists: usize) -> Result<Vec<Listing>> {
        let (songs, albums) = (songs.to_string(), lists.to_string());
        let query =
            [("query", q), ("songCount", &songs), ("albumCount", &albums), ("artistCount", "0")];
        // The API cannot search playlists, but lists them all.
        let (found, all) = tokio::join!(self.ask("search3", &query), self.ask("getPlaylists", &[]));
        let found = &found?["searchResult3"];
        let mut out = vec![Listing::songs(each(&found["song"]).filter_map(track).collect())];
        out.extend(each(&found["album"]).filter_map(|a| {
            Some(Listing {
                kind: Some(SongListKind::Album),
                id: text(&a["id"])?,
                title: text(&a["name"]).or_else(|| text(&a["title"]))?,
                artist: text(&a["displayArtist"]).or_else(|| text(&a["artist"])),
                total: a["songCount"].as_u64().map(|n| n as usize),
                cover: text(&a["coverArt"]),
                ..Default::default()
            })
        }));
        let words: Vec<String> = q.to_lowercase().split_whitespace().map(str::to_owned).collect();
        let all = all.inspect_err(|e| tracing::debug!("playlists: {e}")).unwrap_or_default();
        out.extend(
            each(&all["playlists"]["playlist"])
                .filter_map(|p| {
                    let title = text(&p["name"])?;
                    let name = title.to_lowercase();
                    words.iter().all(|w| name.contains(w)).then_some(())?;
                    Some(Listing {
                        kind: Some(SongListKind::Playlist),
                        id: text(&p["id"])?,
                        title,
                        total: p["songCount"].as_u64().map(|n| n as usize),
                        cover: text(&p["coverArt"]),
                        ..Default::default()
                    })
                })
                .take(lists),
        );
        Ok(out)
    }

    pub async fn song(&self, id: &str) -> Result<Track> {
        let v = self.ask("getSong", &[("id", id)]).await?;
        track(&v["song"])
            .ok_or_else(|| MediaError::new(ErrorCode::NotFound, "music server: not a song"))
    }

    pub async fn list(
        &self,
        kind: SongListKind,
        id: &str,
        from: usize,
        n: usize,
    ) -> Result<Listing> {
        let (method, at, songs) = match kind {
            SongListKind::Album => ("getAlbum", "album", "song"),
            SongListKind::Playlist => ("getPlaylist", "playlist", "entry"),
        };
        let mut v = self.ask(method, &[("id", id)]).await?;
        let v = v[at].take();
        let all: Vec<_> = each(&v[songs]).collect();
        let page: Vec<_> = all.iter().skip(from).take(n).collect();
        Ok(Listing {
            kind: Some(kind),
            id: id.into(),
            title: text(&v["name"]).unwrap_or_default(),
            total: Some(all.len()),
            read: page.len(),
            tracks: page.into_iter().filter_map(|s| track(s)).collect(),
            ..Default::default()
        })
    }

    /// Only servers with the OpenSubsonic extension "songLyrics" know this; others give an error.
    pub async fn lyrics(&self, id: &str) -> Result<Option<Lrc>> {
        let v = self.ask("getLyricsBySongId", &[("id", id)]).await?;
        let all: Vec<_> = each(&v["lyricsList"]["structuredLyrics"]).collect();
        let Some(l) = all.iter().find(|l| l["synced"] == true).or(all.first()) else {
            return Ok(None);
        };
        // Positive means that the lines appear sooner.
        let offset = l["offset"].as_f64().unwrap_or(0.0);
        let synced = l["synced"] == true;
        Ok(Lrc::new(
            each(&l["line"]).filter_map(|x| {
                let at = x["start"].as_f64().filter(|_| synced).map(|t| (t - offset).max(0.0));
                Some((at, x["value"].as_str()?))
            }),
            text(&l["lang"]).filter(|l| !matches!(l.as_str(), "und" | "xxx")),
        ))
    }

    /// The file itself; accounts without the download right may still play it unchanged.
    pub fn files(&self, id: &str) -> Result<Vec<RequestBuilder>> {
        Ok(vec![
            self.get("download", &[("id", id)])?,
            self.get("stream", &[("id", id), ("format", "raw")])?,
        ])
    }

    pub fn cover(&self, id: &str) -> Result<RequestBuilder> {
        self.get("getCoverArt", &[("id", id), ("size", "1000")])
    }
}

/// The API reports errors with HTTP 200.
fn answer(v: Value) -> Result<Value> {
    if v["status"] == "ok" {
        return Ok(v);
    }
    let Some(n) = v["error"]["code"].as_i64().or_else(|| v["error"]["code"].as_str()?.parse().ok())
    else {
        return Err(MediaError::new(ErrorCode::MusicServerKind, "music server: not Subsonic"));
    };
    let code = match n {
        40..=44 => ErrorCode::MusicServerLogin,
        50 => ErrorCode::MusicServerDenied,
        70 => ErrorCode::NotFound,
        20 | 30 => ErrorCode::MusicServerKind,
        _ => ErrorCode::SourceUnavailable,
    };
    Err(MediaError::new(code, format!("music server: Subsonic error {n}")))
}

/// An error in place of a file.
pub(super) fn error_in(body: &[u8]) -> MediaError {
    serde_json::from_slice::<Value>(body)
        .ok()
        .and_then(|mut v| answer(v["subsonic-response"].take()).err())
        .unwrap_or_else(|| {
            MediaError::new(ErrorCode::SourceUnavailable, "music server: sent no audio")
        })
}

/// Some servers send a single entry without a list around it.
fn each(v: &Value) -> impl Iterator<Item = &Value> {
    let (one, many) = match v {
        Value::Array(a) => (None, a.as_slice()),
        Value::Object(_) => (Some(v), &[][..]),
        _ => (None, &[][..]),
    };
    one.into_iter().chain(many)
}

fn track(s: &Value) -> Option<Track> {
    if s["isDir"] == true || s["isVideo"] == true {
        return None;
    }
    Some(Track {
        id: text(&s["id"])?,
        title: text(&s["title"])?,
        artist: text(&s["displayArtist"]).or_else(|| text(&s["artist"])),
        album: text(&s["album"]),
        year: super::year(&s["year"]),
        duration_ms: super::ms(s["duration"].as_f64().map(|t| t * 1000.0)),
        cover: text(&s["coverArt"]),
        ext: text(&s["suffix"]),
        bytes: s["size"].as_u64(),
        file: None,
        lyrics: true,
    })
}
