//! Endpoints of the compute host. The first half is for paired computers (credential), the second
//! half for the owner of this machine (normal sign-in).
use super::{Body, Q, imports, reviews, uploads};
use crate::{
    compute::{
        self as shared, MAX_HOPS, PairRequest, Paired, SharedPlaylist, SongList, SongRef, Stored,
        client::{Host, unreachable},
        pool::MAX_HOSTS,
        share::{self, Client},
    },
    error::{ApiResult, AppError},
    files::{self, Content},
    playlists as lists,
    security::{Auth, Peer},
    services::{Download, ImportEvent, active},
    state::{App, AppState},
};
use axum::{
    Json,
    body::Body as Raw,
    extract::{FromRequestParts, Path, State},
    http::{HeaderMap, Method, StatusCode, request::Parts},
    response::{
        IntoResponse, Response,
        sse::{Event, KeepAlive, Sse},
    },
};
use kara_core::*;
use std::time::Duration;
use tokio::sync::broadcast::error::RecvError;

/// Only the connection source, without looking at sign-in.
pub struct From(Peer);
impl FromRequestParts<AppState> for From {
    type Rejection = std::convert::Infallible;
    async fn from_request_parts(p: &mut Parts, app: &AppState) -> Result<Self, Self::Rejection> {
        Ok(Self(app.cfg.peer(p)))
    }
}

pub async fn pair(
    State(app): State<AppState>,
    From(peer): From,
    Body(b): Body<PairRequest>,
) -> ApiResult<(StatusCode, Json<Paired>)> {
    Ok((
        StatusCode::CREATED,
        Json(Paired { token: share::pair(&app, &peer, &b.code, &b.name).await? }),
    ))
}
/// The other side disconnects on its own initiative.
pub async fn unpair(State(app): State<AppState>, me: Client) -> ApiResult<StatusCode> {
    share::revoke(&app, &me.id).await?;
    Ok(StatusCode::NO_CONTENT)
}
#[derive(serde::Deserialize)]
pub struct Hops {
    #[serde(default)]
    hops: usize,
}
pub async fn status(
    State(app): State<AppState>,
    me: Client,
    Q(h): Q<Hops>,
) -> ApiResult<Json<ComputeStatus>> {
    let hw = app.services.models.hardware().await.ok();
    let (parallel, tier) = app.remote.capacity(hw.as_ref().map(|h| h.recommended_tier)).await;
    let gpu = hw.and_then(|h| h.gpus.into_iter().next()).map(|g| g.name);
    let jobs: Vec<ImportJob> =
        app.services.imports.jobs().await.into_iter().filter(active).collect();
    let busy = Some(
        jobs.iter()
            .filter(|j| j.state != JobState::WaitingForModels && j.library_song.is_none())
            .count() as u32,
    );
    let id = app.db.write(shared::server_id).await?;
    let mut path = vec![ComputeHop { id, name: host_name(), gpu: gpu.clone() }];
    // When this machine also hands new songs to another, ask all the way down to the one that
    // actually processes them.
    let s = app.settings();
    let mut hosts: Vec<ComputeHop> = vec![];
    if h.hops + 1 < MAX_HOPS {
        let all = &s.models.compute_hosts;
        for (c, n) in all.iter().zip(
            futures_util::future::join_all(all.iter().map(|c| app.remote.ask_host(c, h.hops + 1)))
                .await,
        ) {
            let n = n.unwrap_or_else(|_| {
                let mut n = unreachable(c, AppError::not_found("host").0);
                n.path = vec![ComputeHop { id: c.id.clone(), name: c.name.clone(), gpu: None }];
                n
            });
            // With only one the order is fixed; when spread over several there is no order.
            if all.len() == 1 {
                path.extend(n.path.iter().cloned());
            }
            for x in n.path.into_iter().chain(n.hosts) {
                if x.id.is_empty() || !hosts.iter().any(|o| o.id == x.id) {
                    hosts.push(x);
                }
            }
        }
        path.truncate(MAX_HOPS);
        hosts.truncate(MAX_HOSTS * MAX_HOPS);
    }
    let process = me.config.process
        && (s.models.tier != ModelTier::Off || !s.models.compute_hosts.is_empty());
    let songs = if me.config.library {
        Some(
            app.db
                .read(|c| {
                    Ok(c.query_row(
                        "SELECT COUNT(*) FROM songs WHERE temporary=0 AND confirmed=1 AND away=0",
                        [],
                        |r| r.get(0),
                    )?)
                })
                .await?,
        )
    } else {
        None
    };
    Ok(Json(ComputeStatus {
        online: true,
        name: host_name(),
        version: env!("CARGO_PKG_VERSION").into(),
        gpu,
        queued: jobs.len() as u32,
        error: None,
        process,
        songs,
        path,
        hosts,
        busy,
        parallel,
        tier,
    }))
}
fn host_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| PRODUCT_NAME.into())
}

/// Removes content related to this machine before sending it out. What needs checking is answered
/// by the other side's users; this machine only relays it.
async fn shown(app: &App, mut j: ImportJob) -> ImportJob {
    (j.requested_by, j.host) = (None, None);
    j.review = app.services.imports.review(&j.id).await;
    j
}
#[derive(serde::Deserialize)]
pub struct Key {
    key: String,
    /** Hosts passed through, comma-separated. */
    #[serde(default)]
    via: String,
}
pub async fn submit(
    State(app): State<AppState>,
    me: Client,
    Q(k): Q<Key>,
    Body(mut r): Body<ImportRequest>,
) -> ApiResult<(StatusCode, Json<ImportJob>)> {
    if !me.config.process {
        return Err(AppError::disabled("processing for other computers"));
    }
    let via: Vec<Id> = k
        .via
        .split(',')
        .filter(|v| crate::util::is_id(v))
        .take(MAX_HOPS)
        .map(str::to_string)
        .collect();
    let mut upload = None;
    match &r.source {
        // The same as for guests of this machine: only known websites, so it cannot be used to
        // reach this machine's internal network.
        ImportSource::Url { url } => {
            if !app.settings().features.online_import {
                return Err(AppError::disabled("online_import"));
            }
            imports::check_url(url)?;
            if !imports::known_site(url) {
                return Err(AppError::forbidden("only known video sites are allowed"));
            }
        }
        ImportSource::File { .. } | ImportSource::Library { .. } => {
            return Err(AppError::forbidden("files on this computer cannot be imported"));
        }
        ImportSource::Upload { upload_id } => {
            uploads::open(&app, &me.owner(), upload_id)?;
            let p = uploads::find(&app, upload_id, false)?;
            upload = Some(upload_id.clone());
            r.source = ImportSource::File { path: p.to_string_lossy().into_owned() };
        }
    }
    imports::tidy(&mut r)?;
    (r.enqueue_room, r.playlist_id) = (None, None);
    // One-time songs do not appear in the library and are deleted by library cleanup.
    // A song that is only processed again stays where it came from.
    r.temporary = r.temporary || r.again || !(me.config.keep || me.config.library);
    let j = share::submit(&app, &me, k.key, via, r, upload).await?;
    Ok((StatusCode::ACCEPTED, Json(shown(&app, j).await)))
}
/// The other side's user has checked it.
pub async fn confirm(
    State(app): State<AppState>,
    me: Client,
    Path(id): Path<String>,
    Body(c): Body<ConfirmRequest>,
) -> ApiResult<(StatusCode, Json<ImportJob>)> {
    share::job(&app, &me, &id).await?;
    let j = reviews::apply(&app, &id, c).await?;
    if j.id != id {
        share::register(&app, &me, &j.id, &j.id, None).await?;
    }
    Ok((StatusCode::ACCEPTED, Json(shown(&app, j).await)))
}
pub async fn search(
    State(app): State<AppState>,
    me: Client,
    Path(id): Path<String>,
    Body(s): Body<LyricSearch>,
) -> ApiResult<Json<LyricSearchResult>> {
    share::job(&app, &me, &id).await?;
    app.limiter.check(&format!("lyrics:{}", me.id), 60, 60.0)?;
    Ok(Json(reviews::look_up(&app, &id, s).await?))
}
pub async fn job(
    State(app): State<AppState>,
    me: Client,
    Path(id): Path<String>,
) -> ApiResult<Json<ImportJob>> {
    let j = share::job(&app, &me, &id).await?;
    Ok(Json(shown(&app, j).await))
}
pub async fn cancel(
    State(app): State<AppState>,
    me: Client,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    if active(&share::job(&app, &me, &id).await?) {
        app.services.imports.cancel(&id).await?;
    }
    Ok(StatusCode::NO_CONTENT)
}
#[derive(serde::Deserialize)]
pub struct Sent {
    key: String,
}
/// The other side did not receive the id, but the job may already have started.
pub async fn cancel_key(
    State(app): State<AppState>,
    me: Client,
    Q(k): Q<Sent>,
) -> ApiResult<StatusCode> {
    if let Some(id) = share::by_key(&app, &me, k.key).await?
        && share::job(&app, &me, &id).await.is_ok_and(|j| active(&j))
    {
        app.services.imports.cancel(&id).await?;
    }
    Ok(StatusCode::NO_CONTENT)
}
pub async fn info(
    State(app): State<AppState>,
    me: Client,
    Path(id): Path<String>,
    Body(b): Body<imports::Info>,
) -> ApiResult<(StatusCode, Json<ImportJob>)> {
    share::job(&app, &me, &id).await?;
    let j = app.services.imports.set_info(&id, b.check()?).await?;
    // A finished song gets a separate job to redo its lyrics, which also belongs to this computer.
    if j.id != id {
        share::register(&app, &me, &j.id, &j.id, None).await?;
    }
    Ok((StatusCode::ACCEPTED, Json(shown(&app, j).await)))
}
/// What to do when models are missing. A paired computer cannot make this machine download things.
pub async fn answer_models(
    State(app): State<AppState>,
    me: Client,
    Path(id): Path<String>,
    Body(b): Body<imports::Models>,
) -> ApiResult<(StatusCode, Json<ImportJob>)> {
    share::job(&app, &me, &id).await?;
    if b.answer == ModelAnswer::Download || b.all {
        return Err(AppError::forbidden("models on this computer are installed by its owner"));
    }
    let j = app.services.imports.answer_models(&id, b.answer, false).await?;
    Ok((StatusCode::ACCEPTED, Json(shown(&app, j).await)))
}
/// Progress. Every connection first sends the current full state, so reconnecting after a drop
/// picks up where it left off.
pub async fn events(
    State(app): State<AppState>,
    me: Client,
    Path(id): Path<String>,
) -> ApiResult<Response> {
    // Subscribe before reading the state, so that changes in between are not missed.
    let (mut rx, mut revoked) = (app.services.imports.subscribe(), app.revoked.subscribe());
    let first = share::job(&app, &me, &id).await?;
    let (tx, out) = tokio::sync::mpsc::channel::<ImportJob>(16);
    let a = app.clone();
    app.spawn(async move {
        let mut now = first;
        loop {
            let end = !active(&now);
            if tx.send(shown(&a, now).await).await.is_err() || end { return; }
            now = loop {
                tokio::select! {
                    // When unpairing, drop the connection first, so that the other side does not
                    // take the jobs cancelled along with it as someone having pressed cancel.
                    biased;
                    _ = a.shutdown.cancelled() => return,
                    _ = tx.closed() => return,
                    r = revoked.recv() => if !matches!(&r, Ok(h) if *h != me.token_hash) { return },
                    e = rx.recv() => match e {
                        Ok(ImportEvent::Job(j)) if j.id == id => break *j,
                        Ok(_) => {}
                        Err(RecvError::Lagged(_)) => match share::job(&a, &me, &id).await { Ok(j) => break j, Err(_) => return },
                        Err(RecvError::Closed) => return,
                    }
                }
            };
        }
    });
    let s = futures_util::stream::unfold(out, |mut out| async move {
        let j = out.recv().await?;
        Some((Event::default().json_data(&j), out))
    });
    Ok(Sse::new(s).keep_alive(KeepAlive::new().interval(Duration::from_secs(15))).into_response())
}
fn send((f, etag): (Download, String), method: &Method, headers: &HeaderMap) -> Response {
    let c = Content {
        len: f.bytes,
        etag,
        modified: None,
        mime: "application/octet-stream",
        cache: "private, no-cache",
        download: Some(&f.name),
    };
    match files::plan(method, headers, c) {
        Ok((status, h, start, size)) => {
            (status, h, Raw::from_stream((f.open)(start, start + size))).into_response()
        }
        Err(r) => r,
    }
}
pub async fn job_archive(
    State(app): State<AppState>,
    me: Client,
    Path(id): Path<String>,
    method: Method,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let j = share::job(&app, &me, &id).await?;
    let song = j
        .song_id
        .filter(|_| j.state == JobState::Done)
        .ok_or_else(|| AppError::conflict("import is not finished"))?;
    Ok(send(share::archive(&app, &song).await?, &method, &headers))
}
pub async fn song_archive(
    State(app): State<AppState>,
    me: Client,
    Path(id): Path<String>,
    method: Method,
    headers: HeaderMap,
) -> ApiResult<Response> {
    share::may_download(&app, &me, &id).await?;
    Ok(send(share::archive(&app, &id).await?, &method, &headers))
}
#[derive(serde::Deserialize)]
pub struct Known {
    #[serde(default)]
    known: String,
}
pub async fn songs(
    State(app): State<AppState>,
    me: Client,
    Q(k): Q<Known>,
) -> ApiResult<Json<SongList>> {
    Ok(Json(share::library(&app, &me, k.known).await?))
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Store {
    upload_id: Id,
}
/// A paired computer saves a new song into this machine's library. If the same song already exists,
/// the existing one is kept.
pub async fn store(
    State(app): State<AppState>,
    me: Client,
    Body(b): Body<Store>,
) -> ApiResult<(StatusCode, Json<Stored>)> {
    if !me.config.library {
        return Err(AppError::disabled("library sharing"));
    }
    let (path, folder) =
        (uploads::own(&app, &me.owner(), &b.upload_id, true)?, uploads::dir(&app, &b.upload_id)?);
    let a = app.clone();
    // It finishes even if the other side disconnects midway, and a resend is recognized as the same
    // song.
    let work = tokio::spawn(async move {
        let r = a.services.archives.import(path, vec![], OnDuplicate::Skip, None).await;
        let _ = tokio::fs::remove_dir_all(folder).await;
        let r = r?;
        let Some(id) = r.songs.into_iter().next() else {
            return Err(r
                .failed
                .into_iter()
                .next()
                .map_or_else(|| AppError::invalid("the archive is empty"), |f| AppError(f.1)));
        };
        if let Some(s) = crate::library::reindex(&a.db, &a.library(), &id).await? {
            a.song_changed(&s);
        }
        let dir = crate::library::dir(&a.library(), &id)?;
        Ok(Stored {
            rev: tokio::task::spawn_blocking(move || shared::revision(&dir))
                .await
                .map_err(AppError::internal)??,
            id,
        })
    });
    Ok((StatusCode::CREATED, Json(work.await.map_err(AppError::internal)??)))
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Checked {
    title: String,
    artist: String,
}
/// A song this machine processed for the other side, which the other side has checked. What this
/// machine has already checked itself stays as it is.
pub async fn song_confirm(
    State(app): State<AppState>,
    me: Client,
    Path(id): Path<String>,
    Body(b): Body<Checked>,
) -> ApiResult<Json<Stored>> {
    if !me.config.library {
        return Err(AppError::disabled("library sharing"));
    }
    let i = id.clone();
    let s = app.db.read(move |c| crate::library::need(c, &i)).await?;
    if s.away || s.temporary {
        return Err(AppError::not_found("song"));
    }
    if !s.confirmed {
        app.services
            .imports
            .confirm(
                &id,
                ConfirmRequest {
                    title: Some(crate::util::clean_text(&b.title, 300)),
                    artist: Some(crate::util::clean_text(&b.artist, 300)),
                    ..Default::default()
                },
            )
            .await?;
        if let Some(s) = crate::library::reindex(&app.db, &app.library(), &id).await? {
            app.song_changed(&s);
        }
    }
    let dir = crate::library::dir(&app.library(), &id)?;
    Ok(Json(Stored {
        rev: tokio::task::spawn_blocking(move || shared::revision(&dir))
            .await
            .map_err(AppError::internal)??,
        id,
    }))
}
pub async fn song_cover(
    State(app): State<AppState>,
    me: Client,
    Path(id): Path<String>,
    method: Method,
    headers: HeaderMap,
) -> ApiResult<Response> {
    share::may_download(&app, &me, &id).await?;
    let i = id.clone();
    let c = app
        .db
        .read(move |c| crate::library::need(c, &i))
        .await?
        .cover
        .ok_or_else(|| AppError::not_found("file"))?;
    let mime = files::media_mime(&c.path).ok_or_else(|| AppError::not_found("file"))?;
    files::serve(
        &crate::library::dir(&app.library(), &id)?.join(&c.path),
        &method,
        &headers,
        mime,
        "private, no-cache",
    )
    .await
}
pub async fn playlists(
    State(app): State<AppState>,
    me: Client,
) -> ApiResult<Json<Vec<SharedPlaylist>>> {
    let v = app.db.read(move |c| share::playlists(c, &me.config)).await?;
    Ok(Json(
        v.into_iter()
            .map(|l| SharedPlaylist {
                count: share::songs(&l).len() as u32,
                id: l.id,
                name: l.name,
            })
            .collect(),
    ))
}
pub async fn playlist_songs(
    State(app): State<AppState>,
    me: Client,
    Path(id): Path<String>,
) -> ApiResult<Json<Vec<SongRef>>> {
    if !me.config.playlists.contains(&id) {
        return Err(AppError::not_found("playlist"));
    }
    Ok(Json(share::songs(&app.db.read(move |c| lists::get(c, &id)).await?)))
}
pub async fn new_upload(
    State(app): State<AppState>,
    me: Client,
    Body(b): Body<uploads::New>,
) -> ApiResult<(StatusCode, Json<uploads::Status>)> {
    app.limiter.check(&format!("upload:{}", me.id), 300, 600.0)?;
    if uploads::is_archive(b.name.as_ref()) && !me.config.library {
        return Err(AppError::invalid("audio or video files only"));
    }
    Ok((StatusCode::CREATED, Json(uploads::begin(&app, me.owner(), Role::Member, b)?)))
}
pub async fn get_upload(
    State(app): State<AppState>,
    me: Client,
    Path(id): Path<String>,
) -> ApiResult<Json<uploads::Status>> {
    Ok(Json(uploads::state(&app, &me.owner(), &id)?))
}
pub async fn put_upload(
    State(app): State<AppState>,
    me: Client,
    Path(id): Path<String>,
    Q(at): Q<uploads::At>,
    body: Raw,
) -> ApiResult<Json<uploads::Status>> {
    Ok(Json(uploads::write(&app, &me.owner(), &id, at, body).await?))
}

// ── Owner: this machine hands processing to others ──

/// What another host does for this machine.
#[derive(serde::Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Job {
    Process,
    Library,
}
fn processing() -> Vec<Job> {
    vec![Job::Process]
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PairWith {
    url: String,
    /** Not needed when already paired with the same machine. */
    #[serde(default)]
    code: Option<String>,
    #[serde(default = "processing", rename = "for")]
    jobs: Vec<Job>,
    #[serde(default)]
    download: LibraryDownload,
}
pub async fn connect(
    State(app): State<AppState>,
    auth: Auth,
    Body(b): Body<PairWith>,
) -> ApiResult<Json<ComputeStatus>> {
    let me = auth.owner()?;
    app.limiter.check(&format!("compute:{}", me.id), 20, 600.0)?;
    if b.jobs.is_empty() {
        return Err(AppError::invalid("choose what the other computer does"));
    }
    let place = crate::compute::client::origin(&b.url)?;
    let full = |s: &AppSettings, url: &str| {
        b.jobs.contains(&Job::Process)
            && s.models.compute_hosts.len() >= MAX_HOSTS
            && !s.models.compute_hosts.iter().any(|h| h.url == url)
    };
    if full(&app.settings(), &place) {
        return Err(AppError::invalid(format!("at most {MAX_HOSTS} compute hosts")));
    }
    let have = tokens(&app.settings()).into_iter().find(|t| t.0 == place);
    let (url, token, paired) = match (b.code.as_deref().filter(|c| !c.trim().is_empty()), have) {
        (Some(c), _) => {
            let (u, t) = Host::pair(&b.url, c, &host_name()).await?;
            (u, t, true)
        }
        (None, Some((u, t))) => (u, t, false),
        (None, None) => return Err(AppError::invalid("a pairing code is needed")),
    };
    let new = Host::open(&url, &token).await?;
    let saved: ApiResult<_> = async {
        let st: ComputeStatus = new.get("/status").await?;
        let id = app.db.write(shared::server_id).await?;
        if st.path.first().is_some_and(|h| h.id == id) {
            return Err(AppError::invalid("this is the same computer"));
        }
        if b.jobs.contains(&Job::Process) && !st.path.is_empty() {
            if !st.process {
                return Err(AppError::disabled("processing for other computers"));
            }
            if st.path.iter().chain(&st.hosts).any(|h| h.id == id) {
                return Err(AppError::conflict(
                    "that computer already hands new songs to this one",
                ));
            }
        }
        if b.jobs.contains(&Job::Library) && st.songs.is_none() {
            return Err(AppError::disabled("library sharing"));
        }
        let _guard = app.settings_lock.lock().await;
        app.save_mics();
        let mut s = (*app.settings()).clone();
        let (old, name) = (tokens(&s), crate::util::clean_text(&st.name, 60));
        if b.jobs.contains(&Job::Process) {
            let id = st.path.first().map(|h| h.id.clone()).unwrap_or_default();
            let all = &mut s.models.compute_hosts;
            if all.is_empty() {
                s.models.prefer_hosts = true;
            }
            let new = ComputeHost {
                id: id.clone(),
                url: url.clone(),
                name: name.clone(),
                token: token.clone(),
            };
            // When the same machine changes its URL, replace the old entry; it must not count as
            // two.
            let same = |h: &ComputeHost| {
                h.url == url
                    || !id.is_empty()
                        && (h.id == id || app.remote.seen_id(&h.url).as_ref() == Some(&id))
            };
            match all.iter().position(same) {
                Some(i) => all[i] = new,
                None => all.push(new),
            }
            let mut first = true;
            all.retain(|h| !same(h) || std::mem::take(&mut first));
            if all.len() > MAX_HOSTS {
                return Err(AppError::invalid(format!("at most {MAX_HOSTS} compute hosts")));
            }
        }
        if b.jobs.contains(&Job::Library) {
            // New connections keep 20 GB by default; ones already in use keep their settings.
            let (since, keep_gb) = s
                .library_host
                .as_ref()
                .filter(|h| h.url == url)
                .map_or_else(|| (crate::util::now_ms(), Some(20.0)), |h| (h.since, h.keep_gb));
            s.library_host = Some(LibraryHost {
                url: url.clone(),
                name: name.clone(),
                download: b.download,
                keep_gb,
                since,
                token: token.clone(),
            });
        }
        // Keep only one credential per machine.
        for h in s.models.compute_hosts.iter_mut().filter(|h| h.url == url) {
            h.token = token.clone();
        }
        if let Some(h) = s.library_host.as_mut().filter(|h| h.url == url) {
            h.token = token.clone();
        }
        app.apply_settings(s).await?;
        Ok((st, old))
    }
    .await;
    match saved {
        Ok((st, old)) => {
            forget_unused(&app, old);
            Ok(Json(st))
        }
        // Do not leave a credential that was not saved on the other side.
        Err(e) => {
            if paired {
                let _ = new.unpair().await;
            }
            Err(e)
        }
    }
}
/// URLs and credentials currently in use.
fn tokens(s: &AppSettings) -> Vec<(String, String)> {
    s.models
        .compute_hosts
        .iter()
        .map(|h| (h.url.clone(), h.token.clone()))
        .chain(s.library_host.iter().map(|h| (h.url.clone(), h.token.clone())))
        .collect()
}
/// Revokes unused credentials in the background; if unreachable, never mind, the other side can
/// still revoke them itself.
fn forget_unused(app: &AppState, old: Vec<(String, String)>) {
    let now = tokens(&app.settings());
    let mut gone: Vec<_> = old.into_iter().filter(|o| !now.contains(o)).collect();
    gone.dedup();
    for (url, token) in gone {
        app.spawn(async move {
            if let Ok(c) = Host::open(&url, &token).await {
                let _ = c.unpair().await;
            }
        });
    }
}
pub async fn host(
    State(app): State<AppState>,
    auth: Auth,
) -> ApiResult<Json<Option<ComputeStatus>>> {
    auth.owner()?;
    let Some(h) = app.remote.hosts().into_iter().next() else { return Ok(Json(None)) };
    Ok(Json(Some(app.remote.ask_host(&h, 0).await.unwrap_or_else(|e| unreachable(&h, e)))))
}
pub async fn hosts(
    State(app): State<AppState>,
    auth: Auth,
) -> ApiResult<Json<Vec<ComputeHostState>>> {
    auth.owner()?;
    Ok(Json(app.remote.host_states().await))
}
async fn stop_using(app: &AppState, f: impl FnOnce(&mut AppSettings)) -> ApiResult<StatusCode> {
    let _guard = app.settings_lock.lock().await;
    app.save_mics();
    let mut s = (*app.settings()).clone();
    let old = tokens(&s);
    f(&mut s);
    app.apply_settings(s).await?;
    forget_unused(app, old);
    Ok(StatusCode::NO_CONTENT)
}
#[derive(serde::Deserialize)]
pub struct Which {
    url: Option<String>,
}
/// Stops using a processing host; disconnects all when none is specified.
pub async fn disconnect(
    State(app): State<AppState>,
    auth: Auth,
    Q(w): Q<Which>,
) -> ApiResult<StatusCode> {
    auth.owner()?;
    if let Some(u) = &w.url
        && !app.settings().models.compute_hosts.iter().any(|h| &h.url == u)
    {
        return Err(AppError::not_found("compute host"));
    }
    stop_using(&app, |s| match &w.url {
        Some(u) => s.models.compute_hosts.retain(|h| &h.url != u),
        None => s.models.compute_hosts.clear(),
    })
    .await
}
/// The state between this machine and the song library host.
pub async fn library(
    State(app): State<AppState>,
    auth: Auth,
) -> ApiResult<Json<Option<ComputeLibrary>>> {
    auth.owner()?;
    Ok(Json(app.remote.library_view().await?))
}
/// Stops using the song library. Downloaded songs stay on this machine.
pub async fn leave_library(State(app): State<AppState>, auth: Auth) -> ApiResult<StatusCode> {
    auth.owner()?;
    stop_using(&app, |s| s.library_host = None).await
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SyncNow {
    /** Also send the songs this machine already had to the song library. */
    #[serde(default)]
    older: bool,
}
/// Retry immediately.
pub async fn sync_library(
    State(app): State<AppState>,
    auth: Auth,
    Body(b): Body<SyncNow>,
) -> ApiResult<Json<Option<ComputeLibrary>>> {
    auth.owner()?;
    if b.older {
        let _guard = app.settings_lock.lock().await;
        let mut s = (*app.settings()).clone();
        s.library_host.as_mut().ok_or_else(|| AppError::not_found("library host"))?.since = 0.0;
        app.apply_settings(s).await?;
    }
    app.remote.retry_library();
    Ok(Json(app.remote.library_view().await?))
}
pub async fn host_playlists(
    State(app): State<AppState>,
    auth: Auth,
) -> ApiResult<Json<Vec<ComputePlaylist>>> {
    auth.owner()?;
    Ok(Json(app.remote.host_playlists().await?))
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Choose {
    playlist_ids: Vec<Id>,
}
pub async fn start_sync(
    State(app): State<AppState>,
    auth: Auth,
    Body(b): Body<Choose>,
) -> ApiResult<(StatusCode, Json<ComputeSync>)> {
    let me = auth.owner()?.id.clone();
    Ok((StatusCode::ACCEPTED, Json(app.remote.start_sync(b.playlist_ids, me).await?)))
}
pub async fn sync(State(app): State<AppState>, auth: Auth) -> ApiResult<Json<Option<ComputeSync>>> {
    auth.owner()?;
    Ok(Json(app.remote.sync_state()))
}
pub async fn stop_sync(State(app): State<AppState>, auth: Auth) -> ApiResult<StatusCode> {
    auth.owner()?;
    app.remote.stop_sync().await;
    Ok(StatusCode::NO_CONTENT)
}

// ── Owner: this machine processes for others ──

pub async fn share(State(app): State<AppState>, auth: Auth) -> ApiResult<Json<ComputeShare>> {
    auth.owner()?;
    Ok(Json(share::view(&app).await?))
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SharePatch {
    enabled: Option<bool>,
    process: Option<bool>,
    library: Option<bool>,
    keep: Option<bool>,
    playlists: Option<Vec<Id>>,
}
pub async fn patch_share(
    State(app): State<AppState>,
    auth: Auth,
    Body(p): Body<SharePatch>,
) -> ApiResult<Json<ComputeShare>> {
    let me = auth.owner()?.clone();
    let off = p.enabled == Some(false);
    app.db
        .write(move |c| {
            let mut v = share::config(c)?;
            if let Some(e) = p.enabled {
                v.enabled = e;
            }
            if let Some(x) = p.process {
                v.process = x;
            }
            if let Some(x) = p.library {
                v.library = x;
            }
            if let Some(k) = p.keep {
                v.keep = k;
            }
            if let Some(l) = p.playlists {
                if l.len() > 200 {
                    return Err(AppError::invalid("too many playlists"));
                }
                // Other people's private playlists cannot be shared.
                for id in &l {
                    if !lists::can_view(&lists::get_head(c, id)?, Some(&me)) {
                        return Err(AppError::not_found("playlist"));
                    }
                }
                v.playlists = l;
            }
            share::set_config(c, &v)
        })
        .await?;
    if off {
        share::drop_code(&app);
        for h in share::hashes(&app).await? {
            let _ = app.revoked.send(h);
        }
    }
    view(&app).await
}
async fn view(app: &App) -> ApiResult<Json<ComputeShare>> {
    Ok(Json(share::view(app).await?))
}
pub async fn new_code(State(app): State<AppState>, auth: Auth) -> ApiResult<Json<ComputeShare>> {
    auth.owner()?;
    share::new_code(&app).await?;
    view(&app).await
}
pub async fn revoke(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
) -> ApiResult<Json<ComputeShare>> {
    auth.owner()?;
    share::revoke(&app, &id).await?;
    view(&app).await
}
