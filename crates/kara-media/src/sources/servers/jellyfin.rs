//! Jellyfin, by its OpenAPI description (<https://api.jellyfin.org>).

use super::{Credential, Listing, Lrc, Track, http, text};
use crate::error::{MediaError, Result};
use kara_core::{ErrorCode, SongListKind};
use reqwest::{Client, RequestBuilder, Url};
use serde_json::{Value, json};

pub(super) struct Jellyfin<'a> {
    pub http: &'a Client,
    pub base: Url,
    /// Identifies this program to the server, so it shows up as one device.
    pub device: &'a str,
    pub token: Option<&'a str>,
    pub user: &'a str,
}

pub(super) struct Found {
    pub identity: String,
    pub name: Option<String>,
}

/// What kind of server this is, asked without any sign-in.
pub(super) fn recognise(v: &Value) -> Option<Found> {
    v["ProductName"].as_str().filter(|p| p.contains("Jellyfin"))?;
    Some(Found { identity: text(&v["Id"])?, name: text(&v["ServerName"]) })
}

impl Jellyfin<'_> {
    fn sign(&self, req: RequestBuilder) -> RequestBuilder {
        let mut h = format!(
            r#"MediaBrowser Client="KeyUp", Device="KeyUp", DeviceId="{}", Version="{}""#,
            self.device,
            env!("CARGO_PKG_VERSION")
        );
        if let Some(t) = self.token {
            h.push_str(&format!(r#", Token="{t}""#));
        }
        let mut h = reqwest::header::HeaderValue::from_str(&h)
            .unwrap_or_else(|_| reqwest::header::HeaderValue::from_static(""));
        h.set_sensitive(true);
        req.header(reqwest::header::AUTHORIZATION, h)
    }

    fn get(&self, path: &[&str], query: &[(&str, &str)]) -> Result<RequestBuilder> {
        Ok(self.sign(self.http.get(http::at(&self.base, path, query)?)))
    }

    /// The token is a session of its own, which the user can end in Jellyfin's dashboard.
    pub async fn sign_in(&self, name: &str, password: &str) -> Result<Credential> {
        let url = http::at(&self.base, &["Users", "AuthenticateByName"], &[])?;
        let req = self.sign(self.http.post(url)).json(&json!({ "Username": name, "Pw": password }));
        let v = http::json(req).await.map_err(|e| match e.code {
            // Locked accounts and ones that may not sign in from outside.
            ErrorCode::MusicServerDenied => MediaError::new(ErrorCode::MusicServerLogin, e.message),
            _ => e,
        })?;
        let (Some(token), Some(user)) = (text(&v["AccessToken"]), text(&v["User"]["Id"])) else {
            return Err(MediaError::new(ErrorCode::MusicServerLogin, "music server: no token"));
        };
        Ok(Credential::Jellyfin { token, user, session: true })
    }

    /// An API key belongs to no account, but searching needs one.
    pub async fn with_key(&self, key: &str, name: Option<&str>) -> Result<(Credential, String)> {
        let me = Jellyfin { token: Some(key), http: self.http, base: self.base.clone(), ..*self };
        let v = http::json(me.get(&["Users"], &[])?).await?;
        let users = v.as_array().map(Vec::as_slice).unwrap_or_default();
        let user = match name.map(str::trim).filter(|n| !n.is_empty()) {
            Some(n) => users
                .iter()
                .find(|u| u["Name"].as_str().is_some_and(|x| x.to_lowercase() == n.to_lowercase())),
            None => users.iter().find(|u| u["Policy"]["IsAdministrator"] == true).or(users.first()),
        };
        let (Some(id), Some(name)) =
            (user.and_then(|u| text(&u["Id"])), user.and_then(|u| text(&u["Name"])))
        else {
            return Err(MediaError::new(
                ErrorCode::MusicServerLogin,
                "music server: no such account",
            ));
        };
        Ok((Credential::Jellyfin { token: key.into(), user: id, session: false }, name))
    }

    pub async fn sign_out(&self) -> Result<()> {
        let url = http::at(&self.base, &["Sessions", "Logout"], &[])?;
        http::send(self.sign(self.http.post(url)).timeout(std::time::Duration::from_secs(5)))
            .await
            .map(drop)
    }

    pub async fn check(&self) -> Result<()> {
        let v = self.get(&["Items"], &[("userId", self.user), ("limit", "1")])?;
        http::json(v).await.map(drop)
    }

    pub async fn search(&self, q: &str, songs: usize, lists: usize) -> Result<Vec<Listing>> {
        let ask = |types: &'static str, limit: usize| async move {
            let limit = limit.to_string();
            let q = [
                ("userId", self.user),
                ("recursive", "true"),
                ("searchTerm", q),
                ("includeItemTypes", types),
                ("fields", "ChildCount"),
                ("limit", &limit),
            ];
            http::json(self.get(&["Items"], &q)?).await
        };
        let (songs, lists) =
            tokio::try_join!(ask("Audio", songs), ask("MusicAlbum,Playlist", lists))?;
        let mut out = vec![Listing::songs(items(&songs).filter_map(track).collect())];
        out.extend(items(&lists).filter_map(|i| {
            let kind = match i["Type"].as_str()? {
                "MusicAlbum" => SongListKind::Album,
                "Playlist" if i["MediaType"] != "Video" => SongListKind::Playlist,
                _ => return None,
            };
            Some(Listing {
                kind: Some(kind),
                id: text(&i["Id"])?,
                title: text(&i["Name"])?,
                artist: text(&i["AlbumArtist"]),
                total: i["ChildCount"].as_u64().map(|n| n as usize).filter(|n| *n > 0),
                cover: cover(i),
                ..Default::default()
            })
        }));
        Ok(out)
    }

    pub async fn song(&self, id: &str) -> Result<Track> {
        let q = [("userId", self.user), ("fields", "MediaSources")];
        let v = http::json(self.get(&["Items", id], &q)?).await?;
        track(&v).ok_or_else(|| MediaError::new(ErrorCode::NotFound, "music server: not a song"))
    }

    pub async fn list(
        &self,
        kind: SongListKind,
        id: &str,
        from: usize,
        n: usize,
    ) -> Result<Listing> {
        let (from_s, n) = (from.to_string(), n.to_string());
        let page = [("userId", self.user), ("startIndex", &from_s), ("limit", &n)];
        let songs = match kind {
            SongListKind::Playlist => self.get(&["Playlists", id, "Items"], &page)?,
            SongListKind::Album => {
                let mut q = page.to_vec();
                q.extend([
                    ("parentId", id),
                    ("recursive", "true"),
                    ("includeItemTypes", "Audio"),
                    ("sortBy", "ParentIndexNumber,IndexNumber,SortName"),
                ]);
                self.get(&["Items"], &q)?
            }
        };
        let head = async {
            if from > 0 {
                return Ok(Value::Null);
            }
            http::json(self.get(&["Items", id], &[("userId", self.user)])?).await
        };
        let (head, songs) = tokio::try_join!(head, http::json(songs))?;
        let all: Vec<_> = items(&songs).collect();
        Ok(Listing {
            kind: Some(kind),
            id: id.into(),
            title: text(&head["Name"]).unwrap_or_default(),
            total: songs["TotalRecordCount"].as_u64().map(|n| n as usize),
            read: all.len(),
            tracks: all.into_iter().filter_map(track).collect(),
            ..Default::default()
        })
    }

    pub async fn lyrics(&self, id: &str) -> Result<Option<Lrc>> {
        let v = http::json(self.get(&["Audio", id, "Lyrics"], &[])?).await?;
        let lines = v["Lyrics"].as_array().map(Vec::as_slice).unwrap_or_default();
        Ok(Lrc::new(
            lines.iter().filter_map(|l| {
                Some((l["Start"].as_f64().map(|t| t / 10_000.0), l["Text"].as_str()?))
            }),
            None,
        ))
    }

    /// The file itself; accounts without the download right may still play it unchanged.
    pub fn files(&self, id: &str) -> Result<Vec<RequestBuilder>> {
        Ok(vec![
            self.get(&["Items", id, "Download"], &[])?,
            self.get(&["Audio", id, "stream"], &[("static", "true")])?,
        ])
    }

    pub fn cover(&self, id: &str) -> Result<RequestBuilder> {
        let q = [("maxWidth", "1000"), ("maxHeight", "1000"), ("quality", "90")];
        self.get(&["Items", id, "Images", "Primary"], &q)
    }
}

fn items(v: &Value) -> impl Iterator<Item = &Value> {
    v["Items"].as_array().into_iter().flatten()
}

fn cover(i: &Value) -> Option<String> {
    if i["ImageTags"]["Primary"].is_string() {
        text(&i["Id"])
    } else {
        i["AlbumPrimaryImageTag"].as_str().and(text(&i["AlbumId"]))
    }
}

fn track(i: &Value) -> Option<Track> {
    if i["Type"] != "Audio" {
        return None;
    }
    let artists: Vec<_> =
        i["Artists"].as_array().into_iter().flatten().filter_map(text).take(8).collect();
    let file = &i["MediaSources"][0];
    Some(Track {
        id: text(&i["Id"])?,
        title: text(&i["Name"])?,
        artist: Some(artists.join(", "))
            .filter(|a| !a.is_empty())
            .or_else(|| text(&i["AlbumArtist"])),
        album: text(&i["Album"]),
        year: super::year(&i["ProductionYear"]),
        duration_ms: super::ms(i["RunTimeTicks"].as_f64().map(|t| t / 10_000.0)),
        cover: cover(i),
        ext: text(&file["Container"]),
        bytes: file["Size"].as_u64(),
        file: None,
        // Older servers do not say.
        lyrics: i["HasLyrics"].as_bool().unwrap_or(true),
    })
}
