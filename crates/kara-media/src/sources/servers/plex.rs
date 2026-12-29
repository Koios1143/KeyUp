//! Plex Media Server and the sign-in at plex.tv, by <https://developer.plex.tv/pms/> and
//! <https://forums.plex.tv/t/authenticating-with-plex/609370>.

use super::{Listing, Track, http, text};
use crate::error::{MediaError, Result};
use kara_core::{ErrorCode, SongListKind};
use reqwest::{Client, RequestBuilder, Url};
use serde_json::Value;
use std::time::Duration;

pub(super) struct Plex<'a> {
    pub http: &'a Client,
    pub base: Url,
    /// The same for every request, so that Plex shows one device.
    pub device: &'a str,
    pub token: Option<&'a str>,
}

pub(super) fn recognise(v: &Value) -> Option<String> {
    text(&v["MediaContainer"]["machineIdentifier"])
}

fn sign(req: RequestBuilder, device: &str, token: Option<&str>) -> RequestBuilder {
    let mut req = req
        .header("X-Plex-Client-Identifier", device)
        .header("X-Plex-Product", "KeyUp")
        .header("X-Plex-Device-Name", "KeyUp")
        .header("X-Plex-Version", env!("CARGO_PKG_VERSION"));
    if let Some(mut t) = token.and_then(|t| reqwest::header::HeaderValue::from_str(t).ok()) {
        t.set_sensitive(true);
        req = req.header("X-Plex-Token", t);
    }
    req
}

impl Plex<'_> {
    fn sign(&self, req: RequestBuilder) -> RequestBuilder {
        sign(req, self.device, self.token)
    }
    fn get(&self, path: &[&str], query: &[(&str, &str)]) -> Result<RequestBuilder> {
        Ok(self.sign(self.http.get(http::at(&self.base, path, query)?)))
    }
    async fn ask(&self, path: &[&str], query: &[(&str, &str)]) -> Result<Value> {
        let mut v = http::json(self.get(path, query)?).await?;
        Ok(v["MediaContainer"].take())
    }

    /// Name of the server, which only a valid token may see.
    pub async fn name(&self) -> Result<Option<String>> {
        let v = self.ask(&[""], &[]).await?;
        if !v["machineIdentifier"].is_string() {
            return Err(MediaError::new(ErrorCode::MusicServerKind, "music server: not Plex"));
        }
        Ok(text(&v["friendlyName"]))
    }

    pub async fn search(&self, q: &str, songs: usize, lists: usize) -> Result<Vec<Listing>> {
        let limit = songs.to_string();
        let query = [("query", q), ("limit", limit.as_str()), ("includeCollections", "0")];
        let v = self.ask(&["hubs", "search"], &query).await?;
        let hub = |kind: &'static str| {
            each(&v["Hub"]).filter(move |h| h["type"] == kind).flat_map(|h| each(&h["Metadata"]))
        };
        let mut out = vec![Listing::songs(hub("track").filter_map(track).take(songs).collect())];
        out.extend(hub("album").filter_map(|a| list(a, SongListKind::Album)).take(lists));
        out.extend(hub("playlist").filter_map(|a| list(a, SongListKind::Playlist)).take(lists));
        Ok(out)
    }

    pub async fn song(&self, id: &str) -> Result<Track> {
        let v = self.ask(&["library", "metadata", id], &[]).await?;
        track(&v["Metadata"][0])
            .ok_or_else(|| MediaError::new(ErrorCode::NotFound, "music server: not a song"))
    }

    pub async fn list(
        &self,
        kind: SongListKind,
        id: &str,
        from: usize,
        n: usize,
    ) -> Result<Listing> {
        let (own, songs) = match kind {
            SongListKind::Album => {
                (["library", "metadata", id].to_vec(), vec!["library", "metadata", id, "children"])
            }
            SongListKind::Playlist => (["playlists", id].to_vec(), vec!["playlists", id, "items"]),
        };
        let head = async { if from > 0 { Ok(Value::Null) } else { self.ask(&own, &[]).await } };
        let page = self
            .get(&songs, &[])?
            .header("X-Plex-Container-Start", from)
            .header("X-Plex-Container-Size", n);
        let (head, mut page) = tokio::try_join!(head, http::json(page))?;
        let page = page["MediaContainer"].take();
        let all: Vec<_> = each(&page["Metadata"]).take(n).collect();
        Ok(Listing {
            kind: Some(kind),
            id: id.into(),
            title: text(&head["Metadata"][0]["title"]).unwrap_or_default(),
            total: page["totalSize"].as_u64().or(page["size"].as_u64()).map(|n| n as usize),
            read: all.len(),
            tracks: all.into_iter().filter_map(track).collect(),
            ..Default::default()
        })
    }

    /// The part of a track is a path the server names; servers can forbid downloading but still
    /// let people play the unchanged file.
    pub fn files(&self, part: &str) -> Result<Vec<RequestBuilder>> {
        if !part.starts_with("/library/parts/") {
            return Err(MediaError::new(
                ErrorCode::SourceUnavailable,
                "music server: the song has no file",
            ));
        }
        let url = http::below(&self.base, part)?;
        let mut download = url.clone();
        download.set_query(Some("download=1"));
        Ok([download, url].map(|u| self.sign(self.http.get(u))).into())
    }

    pub fn cover(&self, id: &str) -> Result<RequestBuilder> {
        let odd = || MediaError::new(ErrorCode::NotFound, "music server: no such cover");
        let number = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
        let (list, rest) = id.strip_prefix('p').map_or((false, id), |r| (true, r));
        let (item, at) = rest.split_once('.').ok_or_else(odd)?;
        if !number(item) || !number(at) {
            return Err(odd());
        }
        if list {
            self.get(&["playlists", item, "composite", at], &[])
        } else {
            self.get(&["library", "metadata", item, "thumb", at], &[])
        }
    }
}

fn each(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}

/// Picture paths such as `/library/metadata/12/thumb/1700000000` as "12.1700000000".
fn cover(v: &Value) -> Option<String> {
    let mut p = v.as_str()?.strip_prefix('/')?.split('/');
    let number = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let (list, item, at) = match (p.next()?, p.next()?) {
        ("library", "metadata") => {
            (false, p.next()?, p.next().filter(|x| *x == "thumb").and(p.next())?)
        }
        ("playlists", id) => (true, id, p.next().filter(|x| *x == "composite").and(p.next())?),
        _ => return None,
    };
    (p.next().is_none() && number(item) && number(at))
        .then(|| format!("{}{item}.{at}", if list { "p" } else { "" }))
}

fn list(a: &Value, kind: SongListKind) -> Option<Listing> {
    if kind == SongListKind::Playlist && a["playlistType"].as_str().is_some_and(|t| t != "audio") {
        return None;
    }
    Some(Listing {
        kind: Some(kind),
        id: text(&a["ratingKey"])?,
        title: text(&a["title"])?,
        artist: text(&a["parentTitle"]),
        total: a["leafCount"].as_u64().map(|n| n as usize),
        cover: cover(&a["thumb"]).or_else(|| cover(&a["composite"])),
        ..Default::default()
    })
}

fn track(t: &Value) -> Option<Track> {
    if t["type"].as_str().is_some_and(|x| x != "track") {
        return None;
    }
    let media = &t["Media"][0];
    let part = &media["Part"][0];
    Some(Track {
        id: text(&t["ratingKey"])?,
        title: text(&t["title"])?,
        // The artist of this track where it is not the artist of the album.
        artist: text(&t["originalTitle"]).or_else(|| text(&t["grandparentTitle"])),
        album: text(&t["parentTitle"]),
        year: super::year(&t["parentYear"]).or_else(|| super::year(&t["year"])),
        duration_ms: super::ms(t["duration"].as_f64()),
        cover: cover(&t["thumb"]).or_else(|| cover(&t["parentThumb"])),
        ext: text(&part["container"]).or_else(|| text(&media["container"])),
        bytes: part["size"].as_u64(),
        file: text(&part["key"]),
        lyrics: false,
    })
}

// ---- plex.tv ----

pub(super) struct Machine {
    pub id: String,
    pub name: String,
    pub owned: bool,
    pub token: String,
    /// Best first.
    pub urls: Vec<Url>,
}

pub(super) struct Account<'a> {
    pub http: &'a Client,
    pub base: &'a Url,
    pub device: &'a str,
}

impl Account<'_> {
    fn url(&self, path: &[&str], query: &[(&str, &str)]) -> Result<Url> {
        http::at(self.base, &[&["api", "v2"], path].concat(), query)
    }

    /// Id, the code to enter, and how long it is valid.
    pub async fn pin(&self) -> Result<(u64, String, Duration)> {
        let req = sign(self.http.post(self.url(&["pins"], &[])?), self.device, None);
        let v = http::json(req).await?;
        match (v["id"].as_u64(), text(&v["code"])) {
            (Some(id), Some(code)) if code.chars().all(|c| c.is_ascii_alphanumeric()) => {
                let left = v["expiresIn"].as_u64().unwrap_or(900).clamp(60, 1800);
                Ok((id, code, Duration::from_secs(left)))
            }
            _ => Err(MediaError::new(ErrorCode::SourceUnavailable, "plex.tv: no code")),
        }
    }

    /// The token once the code has been entered.
    pub async fn token(&self, pin: u64) -> Result<Option<String>> {
        let url = self.url(&["pins", &pin.to_string()], &[])?;
        let v = http::json(sign(self.http.get(url), self.device, None)).await?;
        Ok(text(&v["authToken"]))
    }

    pub async fn machines(&self, token: &str) -> Result<Vec<Machine>> {
        let q = [("includeHttps", "1"), ("includeRelay", "1"), ("includeIPv6", "1")];
        let req = sign(self.http.get(self.url(&["resources"], &q)?), self.device, Some(token));
        let v = http::json(req).await?;
        Ok(each(&v)
            .filter(|r| {
                r["provides"].as_str().is_some_and(|p| p.split(',').any(|p| p.trim() == "server"))
            })
            .filter_map(|r| {
                Some(Machine {
                    id: text(&r["clientIdentifier"])?,
                    name: text(&r["name"])?,
                    owned: r["owned"] == true,
                    token: text(&r["accessToken"])?,
                    urls: addresses(r),
                })
            })
            .take(50)
            .collect())
    }
}

/// Addresses at home come first, Plex's relay last. Some routers do not resolve the names that
/// Plex's certificates need, so the bare address follows unless the server insists on https.
fn addresses(r: &Value) -> Vec<Url> {
    let mut all: Vec<(u8, Url)> = Vec::new();
    for c in each(&r["connections"]).take(20) {
        let (local, relay) = (c["local"] == true, c["relay"] == true);
        if let Some(u) = c["uri"].as_str().and_then(|u| http::base(u).ok()) {
            all.push((
                if relay {
                    3
                } else if local {
                    0
                } else {
                    2
                },
                u,
            ));
        }
        if local
            && r["httpsRequired"] != true
            && let (Some(a), Some(p)) = (c["address"].as_str(), c["port"].as_u64())
            && let Ok(ip) = a.parse::<std::net::IpAddr>()
            && let Ok(u) = http::base(&if ip.is_ipv6() {
                format!("http://[{ip}]:{p}")
            } else {
                format!("http://{ip}:{p}")
            })
        {
            all.push((1, u));
        }
    }
    all.sort_by_key(|a| a.0);
    let mut out: Vec<Url> = Vec::new();
    for (_, u) in all {
        if !out.contains(&u) {
            out.push(u);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn covers_are_only_pictures() {
        let c = |s: &str| cover(&json!(s));
        assert_eq!(c("/library/metadata/12/thumb/17").as_deref(), Some("12.17"));
        assert_eq!(c("/playlists/5/composite/9").as_deref(), Some("p5.9"));
        for bad in [
            "/library/sections/1",
            "/library/metadata/12/thumb/17/x",
            "http://x/y",
            "/:/prefs",
            "/library/metadata/../thumb/1",
        ] {
            assert_eq!(c(bad), None, "{bad}");
        }
    }

    #[test]
    fn tries_home_first_and_the_relay_last() {
        let urls = addresses(&json!({ "connections": [
            { "uri": "https://relay.plex.direct:8443", "relay": true, "local": false },
            { "uri": "https://1-2-3-4.x.plex.direct:32400", "relay": false, "local": false },
            { "uri": "https://10-0-0-2.x.plex.direct:32400", "address": "10.0.0.2", "port": 32400, "local": true, "relay": false },
            { "uri": "javascript:alert(1)", "local": true },
        ]}));
        let urls: Vec<_> = urls.iter().map(Url::as_str).collect();
        assert_eq!(
            urls,
            [
                "https://10-0-0-2.x.plex.direct:32400/",
                "http://10.0.0.2:32400/",
                "https://1-2-3-4.x.plex.direct:32400/",
                "https://relay.plex.direct:8443/",
            ]
        );
    }
}
