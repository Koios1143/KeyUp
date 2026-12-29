//! The side with a graphics card: pairing codes, credentials, job registration and downloadable
//! playlists.
//!
//! Credentials can only be used on `/api/v1/compute` and are fully separate from user sign-in:
//! ordinary endpoints do not recognize them, so a computer holding a credential cannot see
//! accounts, settings, recordings or songs that are not shared.
use super::{SharedSong, SongList, SongRef, revision};
use crate::{
    db,
    error::{ApiResult, AppError},
    library, playlists,
    security::{Peer, same},
    services::Download,
    state::{App, AppState},
    util::{hex, new_id, now_ms, random_below, random_bytes, sha256_hex},
};
use axum::{
    extract::FromRequestParts,
    http::{header, request::Parts},
};
use kara_core::*;
use rusqlite::{Connection, OptionalExtension, params};
use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};

const CODE_MS: f64 = 600_000.0;
const MAX_WRONG: u32 = 5;
pub const JOB_KEEP_MS: f64 = 86_400_000.0;
/// Number of jobs one computer can have queued at the same time.
const MAX_ACTIVE: usize = 300;
const META: &str = "compute_share";

#[derive(serde::Serialize, serde::Deserialize, Clone)]
#[serde(default)]
pub struct Config {
    pub enabled: bool,
    pub process: bool,
    pub library: bool,
    pub keep: bool,
    pub playlists: Vec<Id>,
}
impl Default for Config {
    fn default() -> Self {
        Self { enabled: false, process: true, library: false, keep: true, playlists: vec![] }
    }
}

struct Code {
    code: String,
    expires: f64,
    wrong: u32,
}
/// A prepared download, and the modification time of song.json at that point; it must be prepared
/// again if the song has changed.
struct Ready {
    file: Download,
    stamp: Option<std::time::SystemTime>,
    etag: String,
    used: Instant,
}
type Modified = [Option<std::time::SystemTime>; 2];
#[derive(Default)]
pub struct Share {
    code: Mutex<Option<Code>>,
    exports: Mutex<HashMap<Id, Ready>>,
    /// The revision of each song, and the modification times of the two files when it was computed.
    revs: Mutex<HashMap<Id, (Modified, String)>>,
    /// Jobs are registered one at a time, so that the same key is not submitted twice.
    pub submitting: tokio::sync::Mutex<()>,
}
fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn config(c: &Connection) -> ApiResult<Config> {
    Ok(db::meta_get(c, META)?.and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default())
}
pub fn set_config(c: &Connection, v: &Config) -> ApiResult<()> {
    db::meta_set(c, META, &serde_json::to_string(v)?)
}
fn clients(c: &Connection) -> ApiResult<Vec<ComputeClient>> {
    Ok(c.prepare(
        "SELECT id,name,created_at,last_seen_at FROM compute_clients ORDER BY created_at",
    )?
    .query_map([], |r| {
        Ok(ComputeClient {
            id: r.get(0)?,
            name: r.get(1)?,
            created_at: r.get(2)?,
            last_seen_at: r.get(3)?,
        })
    })?
    .collect::<Result<_, _>>()?)
}
pub async fn view(app: &App) -> ApiResult<ComputeShare> {
    let (c, clients) = app.db.read(|c| Ok((config(c)?, clients(c)?))).await?;
    let (mut urls, secure) = app.net.urls(&app.settings().network);
    urls.extend(secure);
    urls.retain(|u| !u.contains("//localhost"));
    let mut g = lock(&app.share.code);
    if g.as_ref().is_some_and(|x| x.expires <= now_ms()) || !c.enabled {
        *g = None;
    }
    Ok(ComputeShare {
        enabled: c.enabled,
        process: c.process,
        library: c.library,
        keep: c.keep,
        playlists: c.playlists,
        urls,
        code: g.as_ref().map(|x| x.code.clone()),
        code_expires_at: g.as_ref().map(|x| x.expires),
        clients,
    })
}
/// Generates a new pairing code; the old one becomes invalid immediately.
pub async fn new_code(app: &App) -> ApiResult<()> {
    if !app.db.read(config).await?.enabled {
        return Err(disabled());
    }
    *lock(&app.share.code) = Some(Code {
        code: format!("{:06}", random_below(1_000_000)),
        expires: now_ms() + CODE_MS,
        wrong: 0,
    });
    Ok(())
}
pub fn drop_code(app: &App) {
    *lock(&app.share.code) = None;
}
fn disabled() -> AppError {
    AppError::disabled("compute sharing")
}
/// Accepts only https, the local network or Tailscale, so credentials never cross the internet in
/// plain text.
fn safe_link(p: &Peer) -> ApiResult<()> {
    if p.secure || p.lan || p.ip.is_loopback() {
        Ok(())
    } else {
        Err(AppError::forbidden("use https or a private network"))
    }
}

/// Exchanges a pairing code for a credential.
pub async fn pair(app: &App, peer: &Peer, given: &str, name: &str) -> ApiResult<String> {
    if !app.db.read(config).await?.enabled {
        return Err(disabled());
    }
    safe_link(peer)?;
    app.limiter.check(&format!("pair:{}", peer.key()), 10, 600.0)?;
    {
        let mut g = lock(&app.share.code);
        let wrong = || AppError::forbidden("wrong or expired pairing code");
        let Some(c) = g.as_mut().filter(|c| c.expires > now_ms()) else { return Err(wrong()) };
        if !same(given.trim().as_bytes(), c.code.as_bytes()) {
            c.wrong += 1;
            if c.wrong >= MAX_WRONG {
                tracing::warn!("pairing code dropped after {MAX_WRONG} wrong attempts");
                *g = None;
            }
            return Err(wrong());
        }
        // Can be used only once.
        *g = None;
    }
    let token = hex(&random_bytes::<32>());
    let hash = sha256_hex(token.as_bytes());
    let name = Some(crate::util::clean_text(name, 60))
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "?".into());
    app.db.write(move |c| Ok(c.execute("INSERT INTO compute_clients(id,name,token_hash,created_at,last_seen_at) VALUES(?1,?2,?3,?4,?4)", params![new_id(), name, hash, now_ms()])?)).await?;
    Ok(token)
}
/// Revokes a credential and immediately disconnects the progress it is watching. Queued jobs are
/// cancelled with it.
pub async fn revoke(app: &App, id: &str) -> ApiResult<()> {
    let id = id.to_string();
    let (hash, jobs) = app
        .db
        .write(move |c| {
            let hash: String = c
                .query_row("SELECT token_hash FROM compute_clients WHERE id=?1", [&id], |r| {
                    r.get(0)
                })
                .optional()?
                .ok_or_else(|| AppError::not_found("client"))?;
            let jobs = c
                .prepare("SELECT id FROM compute_jobs WHERE client=?1")?
                .query_map([&id], |r| r.get::<_, Id>(0))?
                .collect::<Result<Vec<_>, _>>()?;
            c.execute("DELETE FROM compute_clients WHERE id=?1", [&id])?;
            Ok((hash, jobs))
        })
        .await?;
    let _ = app.revoked.send(hash);
    for j in jobs {
        let _ = app.services.imports.cancel(&j).await;
    }
    Ok(())
}
pub async fn hashes(app: &App) -> ApiResult<Vec<String>> {
    app.db
        .read(|c| {
            Ok(c.prepare("SELECT token_hash FROM compute_clients")?
                .query_map([], |r| r.get(0))?
                .collect::<Result<_, _>>()?)
        })
        .await
}

/// A paired computer. All credential endpoints get the identity from here, and everything is
/// refused when sharing is off.
pub struct Client {
    pub id: Id,
    pub token_hash: String,
    pub config: Config,
}
impl Client {
    /// Owner name of upload files, never the same as a user id.
    pub fn owner(&self) -> String {
        format!("compute:{}", self.id)
    }
}
impl FromRequestParts<AppState> for Client {
    type Rejection = AppError;
    async fn from_request_parts(parts: &mut Parts, app: &AppState) -> Result<Self, AppError> {
        safe_link(&app.cfg.peer(parts))?;
        let token = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .map(|t| sha256_hex(t.trim().as_bytes()));
        let h = token.clone();
        let (config, found) = app
            .db
            .read(move |c| {
                let found = match &h {
                    Some(h) => c
                        .prepare_cached(
                            "SELECT id,last_seen_at FROM compute_clients WHERE token_hash=?1",
                        )?
                        .query_row([h], |r| Ok((r.get::<_, Id>(0)?, r.get::<_, Option<f64>>(1)?)))
                        .optional()?,
                    None => None,
                };
                Ok((config(c)?, found))
            })
            .await?;
        if !config.enabled {
            return Err(disabled());
        }
        let (Some((id, seen)), Some(token_hash)) = (found, token) else {
            return Err(AppError::unauthorized());
        };
        if seen.is_none_or(|t| now_ms() - t > 60_000.0) {
            let i = id.clone();
            app.db
                .write(move |c| {
                    Ok(c.execute(
                        "UPDATE compute_clients SET last_seen_at=?2 WHERE id=?1",
                        params![i, now_ms()],
                    )?)
                })
                .await?;
        }
        Ok(Self { id, token_hash, config })
    }
}

/// Submits or recovers a job. The same `key` means the other side did not receive the last
/// response, so the same job is returned.
pub async fn submit(
    app: &AppState,
    me: &Client,
    key: String,
    via: Vec<Id>,
    r: ImportRequest,
    upload: Option<Id>,
) -> ApiResult<ImportJob> {
    if key.is_empty() || key.len() > 80 {
        return Err(AppError::invalid("key must be 1-80 characters"));
    }
    let _one = app.share.submitting.lock().await;
    let (client, k) = (me.id.clone(), key.clone());
    let (have, mine): (Option<Id>, Vec<Id>) = app
        .db
        .read(move |c| {
            Ok((
                c.query_row(
                    "SELECT id FROM compute_jobs WHERE client=?1 AND key=?2",
                    [&client, &k],
                    |r| r.get(0),
                )
                .optional()?,
                c.prepare("SELECT id FROM compute_jobs WHERE client=?1")?
                    .query_map([&client], |r| r.get(0))?
                    .collect::<Result<_, _>>()?,
            ))
        })
        .await?;
    let jobs = app.services.imports.jobs().await;
    if let Some(j) = have.and_then(|h| jobs.iter().find(|j| j.id == h).cloned()) {
        return Ok(j);
    }
    if jobs.iter().filter(|j| crate::services::active(j) && mine.contains(&j.id)).count()
        >= MAX_ACTIVE
    {
        return Err(AppError::new(ErrorCode::RateLimited, "too many jobs"));
    }
    // This machine may hand it to yet another to process. `via` records the hosts passed through,
    // to avoid loops.
    let job = app.remote.submit_for(r, via).await?;
    register(app, me, &job.id, &key, upload).await?;
    Ok(job)
}
pub async fn register(
    app: &App,
    me: &Client,
    job: &str,
    key: &str,
    upload: Option<Id>,
) -> ApiResult<()> {
    let (job, client, key) = (job.to_string(), me.id.clone(), key.to_string());
    let id = job.clone();
    app.db.write(move |c| Ok(c.execute("INSERT OR REPLACE INTO compute_jobs(id,client,key,upload,created_at) VALUES(?1,?2,?3,?4,?5)", params![id, client, key, upload, now_ms()])?)).await?;
    // A job that finished before it was recorded produces no more events.
    if app.services.imports.jobs().await.iter().any(|j| j.id == job && !crate::services::active(j))
    {
        app.db.write(move |c| finished(c, &job)).await?;
    }
    Ok(())
}
/// Finds a job by the key used when submitting.
pub async fn by_key(app: &App, me: &Client, key: String) -> ApiResult<Option<Id>> {
    let client = me.id.clone();
    // The other side may still be submitting; wait until it is registered.
    let _one = app.share.submitting.lock().await;
    app.db
        .read(move |c| {
            Ok(c.query_row(
                "SELECT id FROM compute_jobs WHERE client=?1 AND key=?2",
                [client, key],
                |r| r.get(0),
            )
            .optional()?)
        })
        .await
}
/// A job sent by this computer; other people's are always treated as nonexistent.
pub async fn job(app: &App, me: &Client, id: &str) -> ApiResult<ImportJob> {
    let (client, i) = (me.id.clone(), id.to_string());
    let mine = app
        .db
        .read(move |c| {
            Ok(c.prepare_cached("SELECT 1 FROM compute_jobs WHERE client=?1 AND id=?2")?
                .exists([client, i])?)
        })
        .await?;
    let j = if mine {
        app.services.imports.jobs().await.into_iter().find(|j| j.id == id)
    } else {
        None
    };
    j.ok_or_else(|| AppError::not_found("job"))
}
pub fn playlists(c: &Connection, me: &Config) -> ApiResult<Vec<Playlist>> {
    let mut v = vec![];
    for id in &me.playlists {
        match playlists::get(c, id) {
            Ok(l) => v.push(l),
            Err(e) if e.0.code == ErrorCode::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    Ok(v)
}
pub fn songs(l: &Playlist) -> Vec<SongRef> {
    l.items
        .iter()
        .filter_map(|i| i.song.as_ref())
        .filter(|s| s.readiness.playable)
        .map(SongRef::of)
        .collect()
}
/// The whole library. `known` is the revision the other side received last time.
pub async fn library(app: &App, me: &Client, known: String) -> ApiResult<SongList> {
    if !me.config.library {
        return Err(AppError::disabled("library sharing"));
    }
    let busy: Vec<Id> = app
        .services
        .imports
        .jobs()
        .await
        .into_iter()
        .filter(crate::services::active)
        .filter_map(|j| j.song_id)
        .collect();
    let root = app.library();
    let all = app
        .db
        .read(|c| {
            Ok(c.prepare(
                "SELECT json FROM songs WHERE temporary=0 AND confirmed=1 AND away=0 ORDER BY id",
            )?
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?)
        })
        .await?;
    let mut songs = vec![];
    // The first time, every song's chart has to be read, so it runs on a background thread;
    // afterwards only changed ones are read.
    let mut cache = std::mem::take(&mut *lock(&app.share.revs));
    let skip: std::collections::HashSet<Id> = busy.iter().cloned().collect();
    let (songs_out, cache) = tokio::task::spawn_blocking(move || {
        for j in all {
            let Ok(mut s) = serde_json::from_str::<Song>(&j) else { continue };
            if !s.readiness.playable || skip.contains(&s.id) {
                continue;
            }
            let Ok(d) = library::dir(&root, &s.id) else { continue };
            let at = ["song.json", "chart.json"]
                .map(|f| std::fs::metadata(d.join(f)).and_then(|m| m.modified()).ok());
            let rev = match cache.get(&s.id).filter(|c| c.0 == at) {
                Some(c) => c.1.clone(),
                None => {
                    let Ok(r) = revision(&d) else { continue };
                    cache.insert(s.id.clone(), (at, r.clone()));
                    r
                }
            };
            let bytes = SongRef::of(&s).bytes;
            (s.added_by, s.last_played_at, s.play_count) = (None, None, 0);
            s.source = s.source.shared();
            songs.push(SharedSong { song: s, rev, bytes });
        }
        (songs, cache)
    })
    .await
    .map_err(AppError::internal)?;
    lock(&app.share.revs).extend(cache);
    let mut key =
        songs_out.iter().map(|s| format!("{} {}\n", s.song.id, s.rev)).collect::<String>();
    key.extend(busy.iter().map(String::as_str));
    let rev = sha256_hex(key.as_bytes())[..16].to_string();
    Ok(SongList { songs: (rev != known).then_some(songs_out), rev, busy })
}
/// The song is in a shared playlist, or the whole library is shared.
pub async fn may_download(app: &App, me: &Client, song: &str) -> ApiResult<()> {
    if me.config.library {
        let id = song.to_string();
        if app
            .db
            .read(move |c| {
                Ok(c.prepare_cached(
                    "SELECT 1 FROM songs WHERE id=?1 AND temporary=0 AND confirmed=1 AND away=0",
                )?
                .exists([id])?)
            })
            .await?
        {
            return Ok(());
        }
    }
    let (lists, song) = (me.config.playlists.clone(), song.to_string());
    let ok = app
        .db
        .read(move |c| {
            let mut q = c.prepare_cached(
                "SELECT 1 FROM playlist_items WHERE playlist_id=?1 AND song_id=?2",
            )?;
            for l in &lists {
                if q.exists([l, &song])? {
                    return Ok(true);
                }
            }
            Ok(false)
        })
        .await?;
    if ok { Ok(()) } else { Err(AppError::not_found("song")) }
}
/// Prepares the `.kara` of a song. The same copy is reused, so that a disconnected download can
/// resume midway.
pub async fn archive(app: &App, song: &str) -> ApiResult<(Download, String)> {
    let file = library::dir(&app.library(), song)?.join("song.json");
    let stamp = || std::fs::metadata(&file).and_then(|m| m.modified()).ok();
    let hit = |g: &mut HashMap<Id, Ready>| {
        g.get_mut(song).filter(|r| r.stamp == stamp()).map(|r| {
            r.used = Instant::now();
            (r.file.clone(), r.etag.clone())
        })
    };
    if let Some(x) = hit(&mut lock(&app.share.exports)) {
        return Ok(x);
    }
    let _one = app.exporting.acquire().await.map_err(AppError::internal)?;
    if let Some(x) = hit(&mut lock(&app.share.exports)) {
        return Ok(x);
    }
    let at = stamp();
    let d = app
        .services
        .archives
        .export(
            ExportOptions {
                song_ids: vec![song.into()],
                playlist_id: None,
                video: true,
                original: true,
            },
            None,
        )
        .await?;
    if let Some((_, e)) = d.skipped.first() {
        return Err(AppError(e.clone()));
    }
    let etag = format!("\"{}\"", hex(&random_bytes::<12>()));
    let mut g = lock(&app.share.exports);
    g.retain(|_, r| r.used.elapsed() < Duration::from_secs(6 * 3600));
    g.insert(
        song.into(),
        Ready { file: d.clone(), stamp: at, etag: etag.clone(), used: Instant::now() },
    );
    Ok((d, etag))
}
/// Clears job registrations completed a day ago and returns the upload files that can be deleted.
/// Songs not kept in the library are one-time and are deleted together with library cleanup.
pub fn purge(c: &Connection, now: f64) -> ApiResult<Vec<Id>> {
    let old = "finished_at<?1 OR created_at<?2";
    let at = [now - JOB_KEEP_MS, now - 7.0 * JOB_KEEP_MS];
    let v = c
        .prepare(&format!("SELECT upload FROM compute_jobs WHERE upload IS NOT NULL AND ({old})"))?
        .query_map(at, |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    c.execute(&format!("DELETE FROM compute_jobs WHERE {old}"), at)?;
    Ok(v)
}
pub fn finished(c: &Connection, id: &str) -> ApiResult<()> {
    c.execute(
        "UPDATE compute_jobs SET finished_at=?2 WHERE id=?1 AND finished_at IS NULL",
        params![id, now_ms()],
    )?;
    Ok(())
}
