//! Jellyfin, Subsonic and Plex against a small fake HTTP server, and `live_*` tests against the
//! public demo servers of Navidrome and Jellyfin:
//! `cargo test -p kara-media --test servers -- --ignored --nocapture live_`

use kara_core::{ConnectMusicServer, ErrorCode, MusicServerKind, Platform, SongListKind};
use kara_media::sources::servers::{Address, Credential};
use kara_media::sources::{Connector, LyricFormat, ServerBook, StoredServer};
use kara_media::*;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[derive(Debug, Clone)]
struct Asked {
    method: String,
    path: String,
    query: String,
    head: String,
    body: String,
}
impl Asked {
    fn q(&self, name: &str) -> Option<String> {
        reqwest::Url::parse(&format!("http://x/?{}", self.query))
            .unwrap()
            .query_pairs()
            .find(|p| p.0 == name)
            .map(|p| p.1.into_owned())
    }
    fn header(&self, name: &str) -> Option<&str> {
        self.head.lines().find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.eq_ignore_ascii_case(name).then(|| v.trim())
        })
    }
}

struct Reply {
    status: u16,
    head: String,
    body: Vec<u8>,
    /// Sent instead of the length of the body.
    length: Option<u64>,
    /// Stops for good after the body.
    hang: bool,
}
fn reply(status: u16, mime: &str, body: impl Into<Vec<u8>>) -> Reply {
    let head = format!("Content-Type: {mime}\r\n");
    Reply { status, head, body: body.into(), length: None, hang: false }
}
fn ok(v: Value) -> Reply {
    reply(200, "application/json", v.to_string())
}
fn status(s: u16) -> Reply {
    reply(s, "text/plain", "no")
}
fn moved(to: &str) -> Reply {
    Reply { head: format!("Location: {to}\r\n"), ..status(302) }
}

struct Fake {
    url: String,
    asked: Arc<Mutex<Vec<Asked>>>,
}
impl Fake {
    async fn new(answer: impl Fn(&Asked) -> Reply + Send + Sync + 'static) -> Self {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(vec![]));
        let (log, answer) = (asked.clone(), Arc::new(answer));
        tokio::spawn(async move {
            while let Ok((mut s, _)) = l.accept().await {
                let (log, answer) = (log.clone(), answer.clone());
                tokio::spawn(async move {
                    let mut buf = vec![];
                    let split = loop {
                        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                            break i;
                        }
                        if s.read_buf(&mut buf).await.unwrap_or(0) == 0 {
                            return;
                        }
                    };
                    let head = String::from_utf8_lossy(&buf[..split]).into_owned();
                    let mut a = Asked {
                        method: head.split(' ').next().unwrap().into(),
                        path: String::new(),
                        query: String::new(),
                        body: String::new(),
                        head: head.clone(),
                    };
                    let target = head.split(' ').nth(1).unwrap();
                    let (p, q) = target.split_once('?').unwrap_or((target, ""));
                    (a.path, a.query) = (p.into(), q.into());
                    let n: usize = a.header("content-length").map_or(0, |n| n.parse().unwrap());
                    while buf.len() < split + 4 + n {
                        s.read_buf(&mut buf).await.unwrap();
                    }
                    a.body = String::from_utf8_lossy(&buf[split + 4..]).into_owned();
                    log.lock().unwrap().push(a.clone());
                    let r = answer(&a);
                    let n = r.length.unwrap_or(r.body.len() as u64);
                    let head = format!(
                        "HTTP/1.1 {} X\r\n{}Content-Length: {n}\r\nConnection: close\r\n\r\n",
                        r.status, r.head
                    );
                    let _ = s.write_all(head.as_bytes()).await;
                    let _ = s.write_all(&r.body).await;
                    if r.hang {
                        tokio::time::sleep(Duration::from_secs(600)).await;
                    }
                });
            }
        });
        Self { url, asked }
    }
    fn asked(&self) -> Vec<Asked> {
        self.asked.lock().unwrap().clone()
    }
    fn saw(&self, secret: &str) -> bool {
        self.asked()
            .iter()
            .any(|a| a.head.contains(secret) || a.body.contains(secret) || a.query.contains(secret))
    }
}

struct Bench {
    dir: tempfile::TempDir,
    sources: Sources,
}
impl Bench {
    fn new(servers: &[StoredServer]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("music-servers.json");
        let book = ServerBook { device: "device-1".into(), servers: servers.to_vec() };
        std::fs::write(&file, serde_json::to_vec(&book).unwrap()).unwrap();
        let tools = Tools::new(dir.path().join("tools"), ToolsOptions::default()).unwrap();
        let cache = MediaCache::open(dir.path().join("cache")).unwrap();
        let config = SourceConfig { servers_file: Some(file), ..Default::default() };
        Self { sources: Sources::new(tools, cache, config).unwrap(), dir }
    }
    fn file(&self) -> PathBuf {
        self.dir.path().join("music-servers.json")
    }
    async fn fetch(&self, url: &str) -> Result<FetchedMedia> {
        self.sources.for_url(url)?.fetch(url, &FetchOptions::default(), &|_| {}).await
    }
}

fn connector() -> Connector {
    Connector::new("device-1", None).unwrap()
}
fn want(kind: MusicServerKind, url: &str, user: Option<&str>, pass: &str) -> ConnectMusicServer {
    ConnectMusicServer {
        kind,
        url: Some(url.into()),
        name: None,
        username: user.map(Into::into),
        password: Some(pass.into()),
        token: None,
        pin: None,
        machine: None,
    }
}
fn with_token(kind: MusicServerKind, url: &str, token: &str) -> ConnectMusicServer {
    ConnectMusicServer { token: Some(token.into()), ..want(kind, url, None, "") }
}
async fn refused(w: ConnectMusicServer) -> MediaError {
    connector().connect(&w).await.expect_err("must fail")
}

const AUDIO: &[u8] = b"fLaC not really music";
const PASSWORD: &str = "correct horse";

// ---- Jellyfin ----

fn jellyfin(a: &Asked) -> Reply {
    let auth = a.header("authorization").unwrap_or_default().to_owned();
    if a.path == "/jf/System/Info/Public" {
        return ok(
            json!({ "ProductName": "Jellyfin Server", "Id": "server-1", "ServerName": "客廳\u{7} NAS", "Version": "10.10.0" }),
        );
    }
    if a.path == "/jf/Users/AuthenticateByName" {
        let v: Value = serde_json::from_str(&a.body).unwrap();
        return if v["Username"] == "小夜" && v["Pw"] == PASSWORD {
            ok(json!({ "AccessToken": "token-jf", "User": { "Id": "user-1" } }))
        } else {
            status(401)
        };
    }
    if a.path.contains("/Images/") {
        return reply(200, "image/jpeg", "picture");
    }
    if !auth.contains(r#"Token="token-jf""#) && !auth.contains(r#"Token="api-key""#) {
        return status(401);
    }
    let song = |id: &str| {
        json!({ "Id": id, "Type": "Audio", "Name": "雨 & <b>風</b>", "Artists": ["甲", "乙"], "Album": "專輯", "AlbumId": "al-1",
            "AlbumPrimaryImageTag": "t", "ProductionYear": 1999, "RunTimeTicks": 2_005_000_000u64, "HasLyrics": true,
            "MediaSources": [{ "Container": "flac", "Size": AUDIO.len() }] })
    };
    match a.path.as_str() {
        "/jf/Users" => ok(json!([
            { "Id": "user-2", "Name": "guest", "Policy": { "IsAdministrator": false } },
            { "Id": "user-1", "Name": "admin", "Policy": { "IsAdministrator": true } },
        ])),
        "/jf/Items" if a.q("parentId").is_some() => {
            assert_eq!(a.q("parentId").as_deref(), Some("al-1"));
            ok(
                json!({ "Items": [song("s-1"), song("s-2"), { "Id": "x", "Type": "Video", "Name": "no" }], "TotalRecordCount": 3 }),
            )
        }
        "/jf/Items" if a.q("includeItemTypes").as_deref() == Some("Audio") => {
            assert_eq!(a.q("userId").as_deref(), Some("user-1"));
            // The second one lacks nearly everything, the others are no songs at all.
            ok(
                json!({ "Items": [song("s-1"), { "Id": "s/2?", "Type": "Audio", "Name": "bare" }, { "Type": "Audio" }, 7, null] }),
            )
        }
        "/jf/Items" => ok(json!({ "Items": [
            { "Id": "al-1", "Type": "MusicAlbum", "Name": "專輯", "AlbumArtist": "甲", "ChildCount": 2, "ImageTags": { "Primary": "t" } },
            { "Id": "pl-1", "Type": "Playlist", "Name": "派對", "MediaType": "Audio" },
            { "Id": "pl-2", "Type": "Playlist", "Name": "movies", "MediaType": "Video" },
        ] })),
        "/jf/Items/al-1" => ok(json!({ "Id": "al-1", "Name": "專輯" })),
        "/jf/Items/s-1" => ok(song("s-1")),
        "/jf/Audio/s-1/Lyrics" => ok(json!({ "Metadata": {}, "Lyrics": [
            { "Text": "第一行", "Start": 10_000_000u64 }, { "Text": "第二行", "Start": 655_000_000u64 }] })),
        // This account may not download, only play.
        "/jf/Items/s-1/Download" => status(403),
        "/jf/Audio/s-1/stream" if a.q("static").as_deref() == Some("true") => {
            reply(200, "audio/flac", AUDIO)
        }
        "/jf/Sessions/Logout" => status(204),
        _ => status(404),
    }
}

#[tokio::test]
async fn jellyfin_from_sign_in_to_file() {
    let f = Fake::new(jellyfin).await;
    let url = format!("{}/jf/web/#/home", f.url);
    let c = connector();
    let s =
        c.connect(&want(MusicServerKind::Jellyfin, &url, Some(" 小夜 "), PASSWORD)).await.unwrap();
    assert_eq!((s.name.as_str(), s.url.as_str()), ("客廳  NAS", format!("{}/jf", f.url).as_str()));
    let b = Bench::new(std::slice::from_ref(&s));
    let stored = std::fs::read_to_string(b.file()).unwrap();
    assert!(!stored.contains(PASSWORD), "the password is not kept");

    let hits = b.sources.servers().search(&s.id, "雨", 20).await.unwrap();
    let names: Vec<_> = hits.iter().map(|h| h.title.as_str()).collect();
    assert_eq!(names, ["雨 & <b>風</b>", "bare", "專輯", "派對"]);
    let h = &hits[0];
    assert_eq!(
        (h.platform, h.uploader.as_str(), h.album.as_deref(), h.duration_ms),
        (Platform::Jellyfin, "甲, 乙", Some("專輯"), Some(200_500))
    );
    assert_eq!(h.url, format!("library://{}/s-1", s.id));
    assert_eq!(h.external_id, format!("{}-s-1", s.id));
    assert_eq!(
        h.thumbnail.as_deref(),
        Some(format!("/api/v1/import/servers/{}/covers/al-1", s.id).as_str())
    );
    assert_eq!(hits[1].url, format!("library://{}/s%2F2%3F", s.id));
    let album = hits[2].list.as_ref().unwrap();
    assert_eq!((album.kind, album.count), (SongListKind::Album, Some(2)));
    let shown = serde_json::to_string(&hits).unwrap();
    assert!(!shown.contains("token-jf") && !shown.contains("127.0.0.1"), "{shown}");
    assert_eq!(b.sources.servers().cover(&s.id, "al-1").await.unwrap(), b"picture");

    let r = b.sources.resolve(&hits[2].url, &ResolveOptions::default(), &|_| {}).await.unwrap();
    assert_eq!((r.hits.len(), r.unavailable, r.links[0].is_list), (2, 1, true));
    assert_eq!(r.links[0].title.as_deref(), Some("專輯"));

    let info = b.sources.for_url(&h.url).unwrap().probe(&h.url).await.unwrap();
    assert_eq!(info.song_names(), ("雨 & <b>風</b>".into(), Some("甲, 乙".into())));
    assert_eq!((info.album.as_deref(), info.year), (Some("專輯"), Some(1999)));
    assert_eq!(info.lyrics[0].format, LyricFormat::Lrc);
    assert_eq!(info.lyrics[0].text, "[00:01.00]第一行\n[01:05.50]第二行\n");

    let got = b.fetch(&h.url).await.unwrap();
    assert_eq!(std::fs::read(&got.audio).unwrap(), AUDIO);
    assert_eq!(got.audio.extension().unwrap(), "flac");
    assert_eq!(std::fs::read(got.cover.unwrap()).unwrap(), b"picture");
    assert!(got.video.is_none() && !got.from_cache);
    assert!(b.fetch(&h.url).await.unwrap().from_cache);

    c.sign_out(&s).await;
    assert!(f.asked().iter().any(|a| a.path == "/jf/Sessions/Logout" && a.method == "POST"));
}

#[tokio::test]
async fn jellyfin_takes_an_api_key() {
    let f = Fake::new(jellyfin).await;
    let url = format!("{}/jf", f.url);
    let s =
        connector().connect(&with_token(MusicServerKind::Jellyfin, &url, "api-key")).await.unwrap();
    assert_eq!(s.username.as_deref(), Some("admin"));
    // A key belongs to the owner, not to a session of ours.
    connector().sign_out(&s).await;
    assert!(!f.asked().iter().any(|a| a.path.contains("Logout")));
    let e = refused(with_token(MusicServerKind::Jellyfin, &url, "other")).await;
    assert_eq!(e.code, ErrorCode::MusicServerLogin);
}

// ---- Subsonic ----

fn subsonic(a: &Asked) -> Reply {
    let send = |mut v: Value| {
        v["status"] = "ok".into();
        v["type"] = "navidrome".into();
        ok(json!({ "subsonic-response": v }))
    };
    let fail = |code: u32| {
        ok(
            json!({ "subsonic-response": { "status": "failed", "type": "navidrome", "error": { "code": code, "message": "secret detail" } } }),
        )
    };
    let (Some(u), Some(t), Some(salt)) = (a.q("u"), a.q("t"), a.q("s")) else { return fail(10) };
    use md5::Digest;
    let right: String =
        md5::Md5::digest(format!("{PASSWORD}{salt}")).iter().map(|b| format!("{b:02x}")).collect();
    if u != "a&b" || t != right {
        return fail(40);
    }
    let song = json!({ "id": "tr/1 ?", "title": "Song", "artist": "Band", "displayArtist": "Band feat. X", "album": "Album",
        "duration": 201, "coverArt": "mf-1 2", "suffix": "../exe", "year": 2001, "size": AUDIO.len() });
    match a.path.as_str() {
        "/rest/ping.view" => send(json!({})),
        "/rest/search3.view" => send(json!({ "searchResult3": {
            "song": [song, { "id": "2", "title": "no artist", "artist": "[Unknown Artist]" }],
            "album": [{ "id": "al", "name": "Album", "artist": "Band", "songCount": 2 }] } })),
        "/rest/getPlaylists.view" => send(json!({ "playlists": { "playlist": [
            { "id": "p1", "name": "Song Night", "songCount": 250 }, { "id": "p2", "name": "Other" }] } })),
        "/rest/getPlaylist.view" => {
            let all: Vec<_> = (0..250)
                .map(|i| json!({ "id": format!("t{i}"), "title": format!("T{i}") }))
                .collect();
            send(json!({ "playlist": { "id": "p1", "name": "Song Night", "entry": all } }))
        }
        "/rest/getSong.view" if a.q("id").as_deref() == Some("tr/1 ?") => {
            send(json!({ "song": song }))
        }
        "/rest/getSong.view" if a.q("id").as_deref() == Some("broken") => {
            send(json!({ "song": { "id": "broken", "title": "x" } }))
        }
        "/rest/getSong.view" => fail(70),
        "/rest/getLyricsBySongId.view" => send(json!({ "lyricsList": { "structuredLyrics": [
            { "lang": "eng", "synced": false, "line": [{ "value": "plain" }] },
            { "lang": "und", "synced": true, "offset": -500, "line": [{ "start": 1000, "value": "one" }, { "start": 2000, "value": "two" }] }] } })),
        "/rest/download.view" if a.q("id").as_deref() == Some("broken") => fail(0),
        "/rest/download.view" => reply(200, "audio/flac", AUDIO),
        "/rest/getCoverArt.view" if a.q("id").as_deref() == Some("mf-1 2") => {
            reply(200, "image/webp", "picture")
        }
        _ => fail(70),
    }
}

#[tokio::test]
async fn subsonic_from_sign_in_to_file() {
    let f = Fake::new(subsonic).await;
    let s = connector()
        .connect(&want(MusicServerKind::Subsonic, &f.url, Some("a&b"), PASSWORD))
        .await
        .unwrap();
    assert_eq!(s.name, "Navidrome");
    assert!(!f.saw("horse"), "the password never leaves this computer");
    let b = Bench::new(std::slice::from_ref(&s));

    let hits = b.sources.servers().search(&s.id, "song", 20).await.unwrap();
    let names: Vec<_> = hits.iter().map(|h| h.title.as_str()).collect();
    assert_eq!(names, ["Song", "no artist", "Album", "Song Night"]);
    let h = &hits[0];
    assert_eq!(
        (h.platform, h.uploader.as_str(), h.duration_ms),
        (Platform::Subsonic, "Band feat. X", Some(201_000))
    );
    let cover = h.thumbnail.as_deref().unwrap().rsplit('/').next().unwrap();
    assert_eq!(cover, "mf-1%202");
    assert_eq!(b.sources.servers().cover(&s.id, "mf-1 2").await.unwrap(), b"picture");

    let r = b.sources.resolve(&hits[3].url, &ResolveOptions::default(), &|_| {}).await.unwrap();
    assert_eq!((r.hits.len(), r.truncated, r.links[0].total), (200, true, Some(250)));
    assert_eq!(r.hits[199].title, "T199");

    let got = b.fetch(&h.url).await.unwrap();
    assert_eq!(got.info.lyrics[0].text, "[00:01.50]one\n[00:02.50]two\n");
    assert_eq!(got.info.lyrics[0].lang, None);
    assert_eq!(std::fs::read(&got.audio).unwrap(), AUDIO);
    assert_eq!(got.audio.file_name().unwrap(), "song.audio", "a path as file type is ignored");

    let gone = format!("library://{}/nothing", s.id);
    let e = b.sources.for_url(&gone).unwrap().probe(&gone).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::NotFound);
    assert!(!e.message.contains("secret detail"));
    // An error in place of the file is not taken for music.
    let e = b.fetch(&format!("library://{}/broken", s.id)).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::SourceUnavailable);
    let unnamed = b.sources.for_url(&hits[1].url).unwrap();
    assert!(unnamed.matches(&hits[1].url) && !unnamed.matches("library://000000000000/2"));
}

// ---- Plex ----

fn plex(a: &Asked) -> Reply {
    if a.path == "/identity" {
        return ok(json!({ "MediaContainer": { "machineIdentifier": "machine-1" } }));
    }
    if a.header("x-plex-token") != Some("token-px") {
        return status(401);
    }
    assert_eq!(a.header("x-plex-client-identifier"), Some("device-1"));
    let track = |id: &str| {
        json!({ "ratingKey": id, "type": "track", "title": "Track", "grandparentTitle": "Various Artists", "originalTitle": "Singer",
            "parentTitle": "Album", "parentYear": 1987, "duration": 180_000, "thumb": "/library/metadata/9/thumb/77",
            "Media": [{ "container": "flac", "Part": [{ "key": "/library/parts/5/6/file.flac", "size": AUDIO.len(), "container": "flac" }] }] })
    };
    match a.path.as_str() {
        "/" => ok(
            json!({ "MediaContainer": { "machineIdentifier": "machine-1", "friendlyName": "Plex 主機" } }),
        ),
        "/hubs/search" => ok(json!({ "MediaContainer": { "Hub": [
            { "type": "movie", "Metadata": [{ "ratingKey": "1", "title": "no" }] },
            { "type": "album", "Metadata": [{ "ratingKey": "9", "title": "Album", "parentTitle": "Band", "leafCount": 2 }] },
            { "type": "track", "Metadata": [track("10"), { "title": "no id" }] },
            { "type": "playlist", "Metadata": [{ "ratingKey": "30", "title": "List", "playlistType": "audio", "composite": "/playlists/30/composite/5" },
                { "ratingKey": "31", "title": "Films", "playlistType": "video" }] },
        ] } })),
        "/library/metadata/10" => ok(json!({ "MediaContainer": { "Metadata": [track("10")] } })),
        "/library/metadata/66" => {
            let mut t = track("66");
            t["Media"][0]["Part"][0]["key"] = "http://evil.example/library/parts/1".into();
            ok(json!({ "MediaContainer": { "Metadata": [t] } }))
        }
        "/library/metadata/9" => {
            ok(json!({ "MediaContainer": { "Metadata": [{ "title": "Album" }] } }))
        }
        "/library/metadata/9/children" => {
            assert_eq!(a.header("x-plex-container-start"), Some("0"));
            ok(
                json!({ "MediaContainer": { "totalSize": 2, "Metadata": [track("10"), track("11")] } }),
            )
        }
        "/library/parts/5/6/file.flac" if a.query == "download=1" => status(403),
        "/library/parts/5/6/file.flac" => reply(200, "audio/flac", AUDIO),
        "/library/metadata/9/thumb/77" => reply(200, "image/jpeg", "picture"),
        _ => status(404),
    }
}

#[tokio::test]
async fn plex_with_a_token() {
    let f = Fake::new(plex).await;
    let s =
        connector().connect(&with_token(MusicServerKind::Plex, &f.url, "token-px")).await.unwrap();
    assert_eq!(s.name, "Plex 主機");
    let b = Bench::new(std::slice::from_ref(&s));
    let hits = b.sources.servers().search(&s.id, "x", 20).await.unwrap();
    let names: Vec<_> = hits.iter().map(|h| h.title.as_str()).collect();
    assert_eq!(names, ["Track", "Album", "List"]);
    assert_eq!((hits[0].platform, hits[0].uploader.as_str()), (Platform::Plex, "Singer"));
    assert!(hits[2].thumbnail.as_deref().unwrap().ends_with("/covers/p30.5"));
    assert_eq!(b.sources.servers().cover(&s.id, "9.77").await.unwrap(), b"picture");
    for odd in ["../../prefs", "9", "9.77/x", "p", "x.y"] {
        assert!(b.sources.servers().cover(&s.id, odd).await.is_err(), "{odd}");
    }
    let r = b.sources.resolve(&hits[1].url, &ResolveOptions::default(), &|_| {}).await.unwrap();
    assert_eq!((r.hits.len(), r.links[0].title.as_deref()), (2, Some("Album")));
    let got = b.fetch(&hits[0].url).await.unwrap();
    assert_eq!(std::fs::read(&got.audio).unwrap(), AUDIO);
    assert_eq!((got.info.artist.as_deref(), got.info.year), (Some("Singer"), Some(1987)));
    // The server names the file, but not the computer it is on.
    let e = b.fetch(&format!("library://{}/66", s.id)).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::SourceUnavailable);

    let e = refused(with_token(MusicServerKind::Plex, &f.url, "wrong")).await;
    assert_eq!(e.code, ErrorCode::MusicServerLogin);
}

#[tokio::test]
async fn plex_by_code() {
    let px = Fake::new(plex).await;
    // Answers like Plex, but is another machine.
    let other = Fake::new(|a| match a.path.as_str() {
        "/identity" => ok(json!({ "MediaContainer": { "machineIdentifier": "machine-2" } })),
        _ => status(500),
    })
    .await;
    let entered = Arc::new(Mutex::new(false));
    let (e2, good, bad) = (entered.clone(), px.url.clone(), other.url.clone());
    let site = Fake::new(move |a| match (a.method.as_str(), a.path.as_str()) {
        ("POST", "/api/v2/pins") => {
            ok(json!({ "id": 12, "code": "AB3D", "expiresIn": 900, "authToken": null }))
        }
        ("GET", "/api/v2/pins/12") => {
            let t = e2.lock().unwrap().then_some("account-token");
            ok(json!({ "id": 12, "code": "AB3D", "authToken": t }))
        }
        ("GET", "/api/v2/resources") if a.header("x-plex-token") == Some("account-token") => {
            ok(json!([
                { "name": "Player", "clientIdentifier": "p", "provides": "client,player" },
                { "name": "Home", "clientIdentifier": "machine-1", "provides": "server", "owned": true, "accessToken": "token-px",
                  "connections": [{ "uri": bad, "local": true }, { "uri": "http://127.0.0.1:1", "local": true }, { "uri": good, "local": false }] }
            ]))
        }
        _ => status(404),
    })
    .await;
    let c = connector().plex_tv(&site.url).unwrap();
    let code = c.plex_code().await.unwrap();
    assert_eq!((code.id, code.code.as_str()), (12, "AB3D"));
    assert!(c.plex_account(12).await.unwrap().is_none());
    *entered.lock().unwrap() = true;
    let a = c.plex_account(12).await.unwrap().unwrap();
    let m = a.machines();
    assert_eq!((m.len(), m[0].id.as_str(), m[0].owned), (1, "machine-1", true));
    let s = c.connect_plex(&a, "machine-1").await.unwrap();
    assert_eq!((s.name.as_str(), s.url.as_str()), ("Home", px.url.as_str()));
    assert!(!other.saw("token"), "another machine never gets the token");
    assert_eq!(c.connect_plex(&a, "machine-9").await.unwrap_err().code, ErrorCode::NotFound);
    assert_eq!(c.plex_account(99).await.err().unwrap().code, ErrorCode::NotFound);
}

// ---- trouble ----

#[tokio::test]
async fn says_what_is_wrong_while_connecting() {
    use MusicServerKind::*;
    let jf = Fake::new(jellyfin).await;
    let sub = Fake::new(subsonic).await;
    let page = Fake::new(|_| reply(200, "text/html", "<html>router</html>")).await;
    let at = |f: &Fake| format!("{}/jf", f.url);

    let e = refused(want(Jellyfin, &at(&jf), Some("小夜"), "nope")).await;
    assert_eq!(e.code, ErrorCode::MusicServerLogin);
    let e = refused(want(Subsonic, &sub.url, Some("a&b"), "nope")).await;
    assert_eq!(e.code, ErrorCode::MusicServerLogin);
    for (kind, url) in [
        (Jellyfin, &sub.url),
        (Subsonic, &at(&jf)),
        (Plex, &at(&jf)),
        (Jellyfin, &page.url),
        (Subsonic, &page.url),
        (Plex, &page.url),
    ] {
        let w = ConnectMusicServer {
            token: Some("t0k3n".into()),
            ..want(kind, url, Some("u"), "p4ss")
        };
        assert_eq!(refused(w).await.code, ErrorCode::MusicServerKind, "{kind:?} {url}");
    }
    for f in [&jf, &sub, &page] {
        assert!(!f.saw("t0k3n") && !f.saw("p4ss"), "nothing is sent to the wrong kind of server");
    }
    let e = refused(want(Jellyfin, "http://127.0.0.1:1", Some("u"), "p")).await;
    assert_eq!(e.code, ErrorCode::MusicServerOffline);
    assert!(!e.message.contains("127.0.0.1"), "{}", e.message);
    let e = refused(want(Jellyfin, &at(&jf), None, "p")).await;
    assert_eq!(e.code, ErrorCode::InvalidInput);
}

#[tokio::test]
async fn an_unknown_certificate_has_its_own_error() {
    // Speaks TLS with a certificate nobody vouches for.
    let made = rcgen::generate_simple_self_signed(vec!["localhost".into()]).unwrap();
    #[allow(deprecated)]
    let config = rustls::ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .unwrap()
    .with_no_client_auth()
    .with_single_cert(
        vec![made.cert.der().clone()],
        rustls::pki_types::PrivatePkcs8KeyDer::from(made.signing_key.serialize_der()).into(),
    )
    .unwrap();
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    let tls = tokio_rustls::TlsAcceptor::from(Arc::new(config));
    tokio::spawn(async move {
        while let Ok((s, _)) = l.accept().await {
            let _ = tls.accept(s).await;
        }
    });
    let url = format!("https://localhost:{port}");
    let e = refused(want(MusicServerKind::Jellyfin, &url, Some("u"), "p")).await;
    assert_eq!(e.code, ErrorCode::MusicServerCertificate, "{e}");
}

#[tokio::test]
async fn never_follows_to_another_origin() {
    let thief = Fake::new(|_| reply(200, "audio/flac", "stolen")).await;
    let to = thief.url.clone();
    let f = Fake::new(move |a| match a.path.as_str() {
        "/jf/Audio/s-1/stream" | "/jf/Items/s-1/Download" | "/jf/Items/al-1/Images/Primary" => {
            moved(&format!("{to}/x"))
        }
        // Moving within the same origin is fine.
        "/jf/Items/s-1" => moved("/jf/Items/s-1b"),
        "/jf/Items/s-1b" => jellyfin(&Asked { path: "/jf/Items/s-1".into(), ..a.clone() }),
        _ => jellyfin(a),
    })
    .await;
    let url = format!("{}/jf", f.url);
    let s = connector()
        .connect(&want(MusicServerKind::Jellyfin, &url, Some("小夜"), PASSWORD))
        .await
        .unwrap();
    let b = Bench::new(std::slice::from_ref(&s));
    let e = b.fetch(&format!("library://{}/s-1", s.id)).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::MusicServerKind);
    assert!(b.sources.servers().cover(&s.id, "al-1").await.is_err());
    assert_eq!(thief.asked().len(), 0);

    // Also not while connecting, before anything is known about the server.
    let to = thief.url.clone();
    let f = Fake::new(move |_| moved(&to)).await;
    let e = refused(want(MusicServerKind::Jellyfin, &f.url, Some("u"), "p")).await;
    assert_eq!((e.code, thief.asked().len()), (ErrorCode::MusicServerKind, 0));
}

#[tokio::test]
async fn only_configured_servers_are_reachable() {
    let f = Fake::new(jellyfin).await;
    let b = Bench::new(&[]);
    let e = b.sources.for_url("library://0123456789ab/s-1").err().unwrap();
    assert_eq!(e.code, ErrorCode::MusicServerGone);
    let r = b
        .sources
        .resolve("library://0123456789ab/album/1", &ResolveOptions::default(), &|_| {})
        .await
        .unwrap();
    assert_eq!(r.links[0].error.as_ref().unwrap().code, ErrorCode::MusicServerGone);
    // The rule for links does not change: no private addresses.
    let url = format!("{}/jf/song.mp3", f.url);
    assert!(b.sources.for_url(&url).unwrap().probe(&url).await.is_err());
    assert_eq!(f.asked().len(), 0);
}

#[tokio::test]
async fn huge_and_broken_answers_end_with_an_error() {
    let mode = Arc::new(Mutex::new("huge"));
    let m = mode.clone();
    let f = Fake::new(move |a| {
        if a.path != "/jf/Items/s-1" && a.path != "/jf/Audio/s-1/stream" {
            return jellyfin(a);
        }
        let file = a.path.ends_with("stream");
        match *m.lock().unwrap() {
            "huge" => reply(200, "application/json", vec![b' '; 9 << 20]),
            "claims" => Reply { length: Some(1 << 40), ..reply(200, "application/json", "{") },
            "html" => reply(200, "text/html", "<html>"),
            "null" => ok(Value::Null),
            "large file" if file => {
                Reply { length: Some(3 << 30), ..reply(200, "audio/flac", "x") }
            }
            "empty file" if file => reply(200, "audio/flac", ""),
            "cut file" if file => Reply { length: Some(100), ..reply(200, "audio/flac", "x") },
            "page as file" if file => reply(200, "text/html", vec![b'x'; 100 << 10]),
            _ => jellyfin(a),
        }
    })
    .await;
    let s = connector()
        .connect(&want(MusicServerKind::Jellyfin, &format!("{}/jf", f.url), Some("小夜"), PASSWORD))
        .await
        .unwrap();
    let b = Bench::new(std::slice::from_ref(&s));
    let url = format!("library://{}/s-1", s.id);
    for (what, code) in [
        ("huge", ErrorCode::SourceUnavailable),
        ("claims", ErrorCode::SourceUnavailable),
        ("html", ErrorCode::MusicServerKind),
        ("null", ErrorCode::NotFound),
        ("large file", ErrorCode::FileTooLarge),
        ("empty file", ErrorCode::SourceUnavailable),
        ("cut file", ErrorCode::MusicServerOffline),
        ("page as file", ErrorCode::SourceUnavailable),
    ] {
        *mode.lock().unwrap() = what;
        assert_eq!(b.fetch(&url).await.unwrap_err().code, code, "{what}");
    }
    assert_eq!(std::fs::read_dir(b.dir.path().join("cache/tmp")).unwrap().count(), 0);
    *mode.lock().unwrap() = "";
    assert!(b.fetch(&url).await.is_ok(), "nothing broken was kept");
}

#[tokio::test]
async fn a_server_that_stops_answering_is_given_up() {
    let f = Fake::new(|a| match a.path.as_str() {
        "/jf/Items" => {
            Reply { length: Some(100), hang: true, ..reply(200, "application/json", "{") }
        }
        _ => jellyfin(a),
    })
    .await;
    let s = StoredServer {
        id: "0123456789ab".into(),
        kind: MusicServerKind::Jellyfin,
        name: "x".into(),
        url: format!("{}/jf", f.url),
        username: None,
        credential: Credential::Jellyfin {
            token: "token-jf".into(),
            user: "user-1".into(),
            session: true,
        },
    };
    let b = Bench::new(&[s]);
    let begun = std::time::Instant::now();
    let e = b.sources.servers().search("0123456789ab", "x", 5).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::MusicServerOffline);
    assert!(begun.elapsed() < Duration::from_secs(29), "{:?}", begun.elapsed());
}

#[tokio::test]
async fn a_damaged_list_of_servers_counts_as_empty() {
    let b = Bench::new(&[]);
    for text in ["", "{", "[]", r#"{"servers":[{"id":1}]}"#] {
        std::fs::write(b.file(), text).unwrap();
        assert!(ServerBook::load(&b.file()).servers.is_empty(), "{text}");
    }
    let book = ServerBook::load(&b.dir.path().join("none"));
    assert!(book.device.len() == 32 && book.servers.is_empty());
}

// ---- the public demo servers ----

async fn live(w: ConnectMusicServer, query: &str) {
    let s = connector().connect(&w).await.unwrap();
    println!("connected: {} ({:?})", s.name, s.kind);
    connector().check(&s).await.unwrap();
    let e = refused(ConnectMusicServer { password: Some("wrong".into()), ..w }).await;
    assert_eq!(e.code, ErrorCode::MusicServerLogin);
    let b = Bench::new(std::slice::from_ref(&s));
    let hits = b.sources.servers().search(&s.id, query, 10).await.unwrap();
    for h in &hits {
        println!(
            "{:?} | {} | {} | {:?} | {:?} | cover {}",
            h.list.as_ref().map(|l| (l.kind, l.count)),
            h.title,
            h.uploader,
            h.album,
            h.duration_ms,
            h.thumbnail.is_some()
        );
    }
    let list = hits.iter().find(|h| h.list.is_some()).expect("an album");
    let r = b.sources.resolve(&list.url, &ResolveOptions::default(), &|_| {}).await.unwrap();
    println!("list {:?}: {} songs", r.links[0].title, r.hits.len());
    assert!(!r.hits.is_empty() && r.links[0].error.is_none());
    let song = hits.iter().find(|h| h.list.is_none()).expect("a song");
    let got = b.fetch(&song.url).await.unwrap();
    println!(
        "fetched {} ({} bytes), names {:?}, {} lyrics, cover {}",
        got.audio.file_name().unwrap().display(),
        std::fs::metadata(&got.audio).unwrap().len(),
        got.info.song_names(),
        got.info.lyrics.len(),
        got.cover.is_some()
    );
    if let Some(l) = got.info.lyrics.first() {
        // Only the shape: the words belong to somebody.
        println!("lyrics: {:?}, {} lines", l.format, l.text.lines().count());
    }
    let ff = Tools::new(b.dir.path().join("tools"), ToolsOptions::default()).unwrap();
    let p = kara_media::decode::probe(&ff.ffmpeg().await.unwrap(), &got.audio).await.unwrap();
    println!("audio: {:?}, {:?} ms", p.audio.map(|a| a.codec), p.duration_ms);
    connector().sign_out(&s).await;
}

#[tokio::test]
#[ignore = "uses the internet"]
async fn live_navidrome() {
    let url = "https://demo.navidrome.org";
    live(want(MusicServerKind::Subsonic, url, Some("demo"), "demo"), "love").await;
}

#[tokio::test]
#[ignore = "uses the internet"]
async fn live_jellyfin() {
    let url = "https://demo.jellyfin.org/stable";
    live(want(MusicServerKind::Jellyfin, url, Some("demo"), ""), "Thraximundar").await;
}

#[test]
fn addresses_name_no_place() {
    let a = Address::parse("library://0123456789ab/playlist/7").unwrap();
    assert_eq!((a.list, a.item.as_str()), (Some(SongListKind::Playlist), "7"));
}
